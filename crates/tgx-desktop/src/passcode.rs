//! Passcode lock state machine and encrypted settings metadata.
//!
//! App-owned settings and media cache payloads are encrypted with an
//! Argon2id-derived XChaCha20-Poly1305 key. The grammers session database is
//! deliberately excluded and relies on OS permissions/disk encryption; see
//! `docs/adr/0010-passcode-lock.md`.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::crypto::{
    decode_base64, derive_key, encode_base64, encrypt_payload, is_encrypted_envelope, random_bytes,
    CryptoError, KeyCipher, CACHE_AAD, KEY_LEN, SALT_LEN, SETTINGS_AAD, VERIFIER_AAD,
};
use crate::i18n::MessageKey;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

pub const PASSCODE_MIN_LEN: usize = 4;
pub const PASSCODE_MAX_LEN: usize = 128;
pub const DEFAULT_IDLE_SECONDS: u64 = 300;
pub const MIN_IDLE_SECONDS: u64 = 30;
pub const MAX_IDLE_SECONDS: u64 = 3600;
pub const MAX_FAILED_ATTEMPTS: u32 = 5;
pub const LOCKOUT_SECONDS: u64 = 30;
const VERIFIER_MARKER: &[u8] = b"tgx-passcode-ok-v1";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PasscodeRecord {
    pub version: u32,
    pub enabled: bool,
    pub idle_timeout_secs: u64,
    pub salt_b64: String,
    pub verifier_b64: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PasscodeError {
    InvalidPasscode,
    AlreadyConfigured,
    NotConfigured,
    WrongPasscode { remaining_attempts: u32 },
    LockedOut { seconds_remaining: u64 },
    Corrupt,
    Io(String),
    Crypto(CryptoError),
}

impl std::fmt::Display for PasscodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidPasscode => write!(
                f,
                "passcode must be between {PASSCODE_MIN_LEN} and {PASSCODE_MAX_LEN} characters"
            ),
            Self::AlreadyConfigured => write!(f, "passcode lock is already enabled"),
            Self::NotConfigured => write!(f, "passcode lock is not enabled"),
            Self::WrongPasscode { remaining_attempts } => write!(
                f,
                "wrong passcode ({remaining_attempts} attempts remaining)"
            ),
            Self::LockedOut { seconds_remaining } => {
                write!(f, "passcode entry is locked out for {seconds_remaining}s")
            }
            Self::Corrupt => write!(f, "passcode record is corrupt"),
            Self::Io(error) => write!(f, "passcode storage error: {error}"),
            Self::Crypto(error) => write!(f, "passcode crypto error: {error}"),
        }
    }
}

impl std::error::Error for PasscodeError {}

impl From<CryptoError> for PasscodeError {
    fn from(error: CryptoError) -> Self {
        Self::Crypto(error)
    }
}

impl From<std::io::Error> for PasscodeError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error.to_string())
    }
}

impl From<serde_json::Error> for PasscodeError {
    fn from(error: serde_json::Error) -> Self {
        Self::Io(error.to_string())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnlockOutcome {
    Unlocked,
    WrongPasscode { remaining_attempts: u32 },
    LockedOut { seconds_remaining: u64 },
}

pub struct PasscodeState {
    path: PathBuf,
    record: Option<PasscodeRecord>,
    key: Option<Zeroizing<[u8; KEY_LEN]>>,
    pub locked: bool,
    pub entry: String,
    pub failed_attempts: u32,
    pub lockout_until: Option<Instant>,
    pub last_activity: Option<Instant>,
    pub error: Option<MessageKey>,
    idle_timeout: Duration,
    corrupt: bool,
}

impl std::fmt::Debug for PasscodeState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PasscodeState")
            .field("path", &self.path)
            .field("configured", &self.is_configured())
            .field("locked", &self.locked)
            .field("failed_attempts", &self.failed_attempts)
            .field("entry", &"<redacted>")
            .finish()
    }
}

impl PasscodeState {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            record: None,
            key: None,
            locked: false,
            entry: String::new(),
            failed_attempts: 0,
            lockout_until: None,
            last_activity: None,
            error: None,
            idle_timeout: Duration::from_secs(DEFAULT_IDLE_SECONDS),
            corrupt: false,
        }
    }

    pub fn load(path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        let mut state = Self::new(path.clone());
        if !path.exists() {
            return state;
        }
        let raw = match fs::read_to_string(&path) {
            Ok(raw) => raw,
            Err(_) => {
                state.corrupt = true;
                state.locked = true;
                state.error = Some(MessageKey::MainErrorTitle);
                return state;
            }
        };
        match serde_json::from_str::<PasscodeRecord>(&raw) {
            Ok(record) => {
                let enabled = record.enabled;
                let secs = record
                    .idle_timeout_secs
                    .clamp(MIN_IDLE_SECONDS, MAX_IDLE_SECONDS);
                state.idle_timeout = Duration::from_secs(secs);
                state.record = Some(record);
                state.locked = enabled;
            }
            Err(_) => {
                state.corrupt = true;
                state.locked = true;
                state.error = Some(MessageKey::MainErrorTitle);
            }
        }
        state
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn is_configured(&self) -> bool {
        self.corrupt || self.record.as_ref().is_some_and(|record| record.enabled)
    }

    pub fn is_locked(&self) -> bool {
        self.locked
    }

    pub fn is_corrupt(&self) -> bool {
        self.corrupt
    }

    pub fn idle_timeout(&self) -> Duration {
        self.idle_timeout
    }

    pub fn idle_timeout_secs(&self) -> u64 {
        self.idle_timeout.as_secs()
    }

    pub fn has_active_key(&self) -> bool {
        self.key.is_some()
    }

    /// Cipher bound to the unlocked key for settings/cache payloads.
    pub fn settings_cipher(&self) -> Option<KeyCipher> {
        self.key
            .as_ref()
            .map(|key| KeyCipher::new(key.clone(), SETTINGS_AAD))
    }

    /// Cipher bound to the unlocked key for media cache payloads.
    pub fn cache_cipher(&self) -> Option<KeyCipher> {
        self.key
            .as_ref()
            .map(|key| KeyCipher::new(key.clone(), CACHE_AAD))
    }

    pub fn encrypt_settings(&self, plaintext: &[u8]) -> Result<Vec<u8>, PasscodeError> {
        let cipher = self.settings_cipher().ok_or(PasscodeError::Corrupt)?;
        cipher.encrypt(plaintext).map_err(PasscodeError::Crypto)
    }

    pub fn decrypt_settings(&self, envelope: &[u8]) -> Result<Vec<u8>, PasscodeError> {
        let cipher = self.settings_cipher().ok_or(PasscodeError::Corrupt)?;
        cipher
            .decrypt(envelope)
            .map(|plain| plain.to_vec())
            .map_err(PasscodeError::Crypto)
    }

    pub fn validate_passcode(passcode: &str) -> Result<(), PasscodeError> {
        let len = passcode.chars().count();
        if !(PASSCODE_MIN_LEN..=PASSCODE_MAX_LEN).contains(&len)
            || passcode.chars().any(char::is_control)
        {
            return Err(PasscodeError::InvalidPasscode);
        }
        Ok(())
    }

    pub fn enable(
        &mut self,
        passcode: &str,
        idle_timeout_secs: u64,
        now: Instant,
    ) -> Result<(), PasscodeError> {
        if self.is_configured() {
            return Err(PasscodeError::AlreadyConfigured);
        }
        Self::validate_passcode(passcode)?;
        let secs = idle_timeout_secs.clamp(MIN_IDLE_SECONDS, MAX_IDLE_SECONDS);
        let salt = random_bytes::<SALT_LEN>()?;
        let key = derive_key(passcode, &salt)?;
        let verifier = encrypt_payload(&key, VERIFIER_MARKER, VERIFIER_AAD)?;
        let record = PasscodeRecord {
            version: 1,
            enabled: true,
            idle_timeout_secs: secs,
            salt_b64: encode_base64(&salt),
            verifier_b64: encode_base64(&verifier),
            created_at: tgx_core::session::unix_timestamp() as i64,
        };
        write_private_file(
            &self.path,
            serde_json::to_string_pretty(&record)?.as_bytes(),
        )?;
        self.record = Some(record);
        self.key = Some(key);
        self.locked = false;
        self.corrupt = false;
        self.idle_timeout = Duration::from_secs(secs);
        self.last_activity = Some(now);
        self.failed_attempts = 0;
        self.lockout_until = None;
        self.error = None;
        self.entry.clear();
        Ok(())
    }

    pub fn disable(&mut self, passcode: &str, _now: Instant) -> Result<(), PasscodeError> {
        if !self.is_configured() {
            return Ok(());
        }
        if self.corrupt {
            return Err(PasscodeError::Corrupt);
        }
        let _key = self.verify_key(passcode)?;
        if self.path.exists() {
            fs::remove_file(&self.path)?;
        }
        self.record = None;
        self.key = None;
        self.locked = false;
        self.failed_attempts = 0;
        self.lockout_until = None;
        self.last_activity = None;
        self.error = None;
        self.entry.clear();
        Ok(())
    }

    pub fn set_idle_timeout(&mut self, idle_timeout_secs: u64) -> Result<(), PasscodeError> {
        let secs = idle_timeout_secs.clamp(MIN_IDLE_SECONDS, MAX_IDLE_SECONDS);
        self.idle_timeout = Duration::from_secs(secs);
        if let Some(record) = &mut self.record {
            record.idle_timeout_secs = secs;
            if record.enabled {
                write_private_file(&self.path, serde_json::to_string_pretty(record)?.as_bytes())?;
            }
        }
        Ok(())
    }

    fn verify_key(&self, passcode: &str) -> Result<Zeroizing<[u8; KEY_LEN]>, PasscodeError> {
        if self.corrupt {
            return Err(PasscodeError::Corrupt);
        }
        let record = self.record.as_ref().ok_or(PasscodeError::NotConfigured)?;
        let salt = decode_base64(&record.salt_b64)?;
        let verifier = decode_base64(&record.verifier_b64)?;
        let key = derive_key(passcode, &salt)?;
        let plaintext = crate::crypto::decrypt_payload(&key, &verifier, VERIFIER_AAD)?;
        if plaintext.as_slice() != VERIFIER_MARKER {
            return Err(PasscodeError::WrongPasscode {
                remaining_attempts: MAX_FAILED_ATTEMPTS,
            });
        }
        Ok(key)
    }

    pub fn unlock(&mut self, passcode: &str, now: Instant) -> Result<UnlockOutcome, PasscodeError> {
        if !self.is_configured() {
            self.locked = false;
            return Ok(UnlockOutcome::Unlocked);
        }
        if self.corrupt {
            return Err(PasscodeError::Corrupt);
        }
        if let Some(until) = self.lockout_until {
            if now < until {
                let seconds_remaining = until.saturating_duration_since(now).as_secs().max(1);
                return Ok(UnlockOutcome::LockedOut { seconds_remaining });
            }
            self.lockout_until = None;
            self.failed_attempts = 0;
        }
        match self.verify_key(passcode) {
            Ok(key) => {
                self.key = Some(key);
                self.locked = false;
                self.failed_attempts = 0;
                self.lockout_until = None;
                self.last_activity = Some(now);
                self.error = None;
                self.entry.clear();
                Ok(UnlockOutcome::Unlocked)
            }
            Err(PasscodeError::WrongPasscode { .. }) | Err(PasscodeError::Crypto(_)) => {
                self.failed_attempts = self.failed_attempts.saturating_add(1);
                let remaining = MAX_FAILED_ATTEMPTS.saturating_sub(self.failed_attempts);
                if remaining == 0 {
                    self.lockout_until = Some(now + Duration::from_secs(LOCKOUT_SECONDS));
                    self.error = Some(MessageKey::PasswordWrong);
                    Ok(UnlockOutcome::LockedOut {
                        seconds_remaining: LOCKOUT_SECONDS,
                    })
                } else {
                    self.error = Some(MessageKey::PasswordWrong);
                    Ok(UnlockOutcome::WrongPasscode {
                        remaining_attempts: remaining,
                    })
                }
            }
            Err(error) => Err(error),
        }
    }

    pub fn unlock_entry(&mut self, now: Instant) -> Result<UnlockOutcome, PasscodeError> {
        let entry = std::mem::take(&mut self.entry);
        self.unlock(&entry, now)
    }

    pub fn lock(&mut self, _now: Instant) {
        if self.is_configured() {
            self.locked = true;
            self.key = None;
            self.entry.clear();
        }
    }

    pub fn on_minimize(&mut self, now: Instant) -> bool {
        if self.is_configured() && !self.locked {
            self.lock(now);
            true
        } else {
            false
        }
    }

    pub fn record_activity(&mut self, now: Instant) {
        if self.is_configured() && !self.locked {
            self.last_activity = Some(now);
        }
    }

    /// Lock after the configured idle timeout. Returns true when this tick
    /// transitioned the app into the locked state.
    pub fn tick(&mut self, now: Instant) -> bool {
        if !self.is_configured() || self.locked || self.idle_timeout.is_zero() {
            return false;
        }
        let Some(last) = self.last_activity else {
            self.lock(now);
            return true;
        };
        if now.saturating_duration_since(last) >= self.idle_timeout {
            self.lock(now);
            return true;
        }
        false
    }

    pub fn push_char(&mut self, ch: char) {
        if self.entry.chars().count() < PASSCODE_MAX_LEN {
            self.entry.push(ch);
        }
    }

    pub fn backspace(&mut self) {
        self.entry.pop();
    }

    pub fn clear_entry(&mut self) {
        self.entry.clear();
    }
}

/// Read an app-owned payload, decrypting it when it starts with the envelope
/// magic. Plaintext legacy payloads remain readable for migration.
pub fn read_settings_payload(
    path: &Path,
    passcode: &PasscodeState,
) -> Result<Option<Vec<u8>>, PasscodeError> {
    if !path.exists() {
        return Ok(None);
    }
    let bytes = fs::read(path)?;
    if is_encrypted_envelope(&bytes) {
        passcode.decrypt_settings(&bytes).map(Some)
    } else {
        Ok(Some(bytes))
    }
}

pub fn write_private_file(path: &Path, bytes: &[u8]) -> Result<(), PasscodeError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let counter = TEMP_COUNTER.fetch_add(1, Ordering::SeqCst);
    let temp = path.with_extension(format!("tmp-{}-{counter}", std::process::id()));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&temp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    fs::rename(&temp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn enable_disable_wrong_passcode_and_restart_lock() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("passcode.json");
        let t0 = Instant::now();
        let mut state = PasscodeState::new(&path);
        assert!(!state.is_configured());
        assert!(state.enable("abc", 300, t0).is_err());
        state.enable("correct-pass", 300, t0).unwrap();
        assert!(state.is_configured());
        assert!(!state.is_locked());
        assert!(state.has_active_key());
        assert!(state.enable("other-pass", 300, t0).is_err());

        let mut restarted = PasscodeState::load(&path);
        assert!(restarted.is_configured());
        assert!(restarted.is_locked());
        assert!(!restarted.has_active_key());

        let t1 = t0 + Duration::from_secs(1);
        assert_eq!(
            restarted.unlock("wrong", t1).unwrap(),
            UnlockOutcome::WrongPasscode {
                remaining_attempts: MAX_FAILED_ATTEMPTS - 1
            }
        );
        assert_eq!(
            restarted.unlock("correct-pass", t1).unwrap(),
            UnlockOutcome::Unlocked
        );
        assert!(!restarted.is_locked());
        assert!(restarted.has_active_key());
        restarted.disable("wrong", t1).unwrap_err();
        restarted.disable("correct-pass", t1).unwrap();
        assert!(!restarted.is_configured());
        assert!(!path.exists());
    }

    #[test]
    fn idle_timeout_minimize_and_lockout_are_enforced() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("passcode.json");
        let t0 = Instant::now();
        let mut state = PasscodeState::new(&path);
        state.enable("1234", 30, t0).unwrap();
        assert!(!state.tick(t0 + Duration::from_secs(29)));
        assert!(state.tick(t0 + Duration::from_secs(30)));
        assert!(state.is_locked());
        assert!(!state.has_active_key());

        state.unlock("1234", t0 + Duration::from_secs(31)).unwrap();
        assert!(state.on_minimize(t0 + Duration::from_secs(32)));
        assert!(state.is_locked());
        state.unlock("1234", t0 + Duration::from_secs(33)).unwrap();

        for attempt in 1..=MAX_FAILED_ATTEMPTS {
            let now = t0 + Duration::from_secs(40 + u64::from(attempt));
            let outcome = state.unlock("nope", now).unwrap();
            if attempt < MAX_FAILED_ATTEMPTS {
                assert_eq!(
                    outcome,
                    UnlockOutcome::WrongPasscode {
                        remaining_attempts: MAX_FAILED_ATTEMPTS - attempt
                    }
                );
            } else {
                assert_eq!(
                    outcome,
                    UnlockOutcome::LockedOut {
                        seconds_remaining: LOCKOUT_SECONDS
                    }
                );
            }
        }
        assert_eq!(
            state.unlock("1234", t0 + Duration::from_secs(45)).unwrap(),
            UnlockOutcome::LockedOut {
                seconds_remaining: LOCKOUT_SECONDS
            }
        );
        assert_eq!(
            state
                .unlock("1234", t0 + Duration::from_secs(40 + 5 + LOCKOUT_SECONDS))
                .unwrap(),
            UnlockOutcome::Unlocked
        );
    }

    #[test]
    fn settings_payload_encrypts_and_plaintext_legacy_recovers() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("passcode.json");
        let t0 = Instant::now();
        let mut state = PasscodeState::new(&path);
        state.enable("pass-1234", 60, t0).unwrap();
        let encrypted = state.encrypt_settings(b"{\"theme\":\"dark\"}").unwrap();
        assert!(is_encrypted_envelope(&encrypted));
        assert_eq!(
            state.decrypt_settings(&encrypted).unwrap(),
            b"{\"theme\":\"dark\"}"
        );

        let settings_path = dir.path().join("ui-settings.json");
        fs::write(&settings_path, &encrypted).unwrap();
        assert_eq!(
            read_settings_payload(&settings_path, &state)
                .unwrap()
                .unwrap(),
            b"{\"theme\":\"dark\"}"
        );
        fs::write(&settings_path, b"{\"theme\":\"light\"}").unwrap();
        assert_eq!(
            read_settings_payload(&settings_path, &state)
                .unwrap()
                .unwrap(),
            b"{\"theme\":\"light\"}"
        );

        // A locked state cannot decrypt until unlocked again.
        let mut restarted = PasscodeState::load(&path);
        assert!(restarted.decrypt_settings(&encrypted).is_err());
        restarted
            .unlock("pass-1234", t0 + Duration::from_secs(1))
            .unwrap();
        assert_eq!(
            restarted.decrypt_settings(&encrypted).unwrap(),
            b"{\"theme\":\"dark\"}"
        );
    }
}
