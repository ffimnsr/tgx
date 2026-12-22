//! Passcode-derived encryption for app-owned settings and cache payloads.
//!
//! Uses Argon2id for key derivation and XChaCha20-Poly1305 for authenticated
//! encryption. The Telegram session database owned by grammers is not covered
//! here; see `docs/adr/0010-passcode-lock.md`.

use std::sync::Arc;

use argon2::{Algorithm, Argon2, Params, Version};
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use tgx_store::crypto::PasscodeCipher;
use zeroize::Zeroizing;

pub const SALT_LEN: usize = 16;
pub const KEY_LEN: usize = 32;
pub const NONCE_LEN: usize = 24;
pub const ENVELOPE_MAGIC: &[u8; 4] = b"TGXE";
pub const VERIFIER_AAD: &[u8] = b"tgx-passcode-verifier-v1";
pub const SETTINGS_AAD: &[u8] = b"tgx-ui-settings-v1";
pub const CACHE_AAD: &[u8] = b"tgx-media-cache-v1";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CryptoError {
    InvalidParameters(String),
    Random(String),
    InvalidEnvelope,
    EncryptFailed,
    DecryptFailed,
}

impl std::fmt::Display for CryptoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidParameters(message) => write!(f, "invalid crypto parameters: {message}"),
            Self::Random(message) => write!(f, "failed to read OS randomness: {message}"),
            Self::InvalidEnvelope => write!(f, "encrypted payload is malformed"),
            Self::EncryptFailed => write!(f, "encryption failed"),
            Self::DecryptFailed => write!(f, "decryption failed or payload was tampered with"),
        }
    }
}

impl std::error::Error for CryptoError {}

pub fn encode_base64(bytes: &[u8]) -> String {
    BASE64.encode(bytes)
}

pub fn decode_base64(value: &str) -> Result<Vec<u8>, CryptoError> {
    BASE64
        .decode(value)
        .map_err(|_| CryptoError::InvalidEnvelope)
}

/// Derive a 256-bit key from a passcode using Argon2id (v19, 19 MiB, 2 passes).
pub fn derive_key(passcode: &str, salt: &[u8]) -> Result<Zeroizing<[u8; KEY_LEN]>, CryptoError> {
    if salt.len() < SALT_LEN {
        return Err(CryptoError::InvalidParameters(
            "salt must be at least 16 bytes".into(),
        ));
    }
    let params = Params::new(19 * 1024, 2, 1, Some(KEY_LEN))
        .map_err(|error| CryptoError::InvalidParameters(error.to_string()))?;
    let argon = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut key = Zeroizing::new([0u8; KEY_LEN]);
    argon
        .hash_password_into(passcode.as_bytes(), salt, &mut key[..])
        .map_err(|error| CryptoError::InvalidParameters(error.to_string()))?;
    Ok(key)
}

pub fn random_bytes<const N: usize>() -> Result<[u8; N], CryptoError> {
    let mut bytes = [0u8; N];
    getrandom::fill(&mut bytes).map_err(|error| CryptoError::Random(error.to_string()))?;
    Ok(bytes)
}

/// Encrypt `plaintext` into `TGXE || nonce || ciphertext+tag`.
pub fn encrypt_payload(
    key: &[u8; KEY_LEN],
    plaintext: &[u8],
    aad: &[u8],
) -> Result<Vec<u8>, CryptoError> {
    let cipher = XChaCha20Poly1305::new(key.into());
    let nonce_bytes = random_bytes::<NONCE_LEN>()?;
    let nonce = XNonce::from_slice(&nonce_bytes);
    let ciphertext = cipher
        .encrypt(
            nonce,
            Payload {
                msg: plaintext,
                aad,
            },
        )
        .map_err(|_| CryptoError::EncryptFailed)?;
    let mut out = Vec::with_capacity(ENVELOPE_MAGIC.len() + NONCE_LEN + ciphertext.len());
    out.extend_from_slice(ENVELOPE_MAGIC);
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

/// Decrypt a payload produced by [`encrypt_payload`].
pub fn decrypt_payload(
    key: &[u8; KEY_LEN],
    envelope: &[u8],
    aad: &[u8],
) -> Result<Zeroizing<Vec<u8>>, CryptoError> {
    if !is_encrypted_envelope(envelope) || envelope.len() < ENVELOPE_MAGIC.len() + NONCE_LEN + 16 {
        return Err(CryptoError::InvalidEnvelope);
    }
    let nonce_start = ENVELOPE_MAGIC.len();
    let nonce = XNonce::from_slice(&envelope[nonce_start..nonce_start + NONCE_LEN]);
    let ciphertext = &envelope[nonce_start + NONCE_LEN..];
    let cipher = XChaCha20Poly1305::new(key.into());
    let plaintext = cipher
        .decrypt(
            nonce,
            Payload {
                msg: ciphertext,
                aad,
            },
        )
        .map_err(|_| CryptoError::DecryptFailed)?;
    Ok(Zeroizing::new(plaintext))
}

pub fn is_encrypted_envelope(bytes: &[u8]) -> bool {
    bytes.len() >= ENVELOPE_MAGIC.len() && bytes.starts_with(ENVELOPE_MAGIC)
}

/// Cloneable cipher bound to a passcode-derived key and AAD.
#[derive(Clone)]
pub struct KeyCipher {
    key: Arc<Zeroizing<[u8; KEY_LEN]>>,
    aad: Arc<Vec<u8>>,
}

impl KeyCipher {
    pub fn new(key: Zeroizing<[u8; KEY_LEN]>, aad: &[u8]) -> Self {
        Self {
            key: Arc::new(key),
            aad: Arc::new(aad.to_vec()),
        }
    }

    pub fn encrypt(&self, plaintext: &[u8]) -> Result<Vec<u8>, CryptoError> {
        encrypt_payload(&self.key, plaintext, &self.aad)
    }

    pub fn decrypt(&self, envelope: &[u8]) -> Result<Zeroizing<Vec<u8>>, CryptoError> {
        decrypt_payload(&self.key, envelope, &self.aad)
    }
}

impl std::fmt::Debug for KeyCipher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeyCipher")
            .field("key", &"<redacted>")
            .field("aad_len", &self.aad.len())
            .finish()
    }
}

impl PasscodeCipher for KeyCipher {
    fn encrypt(&self, plaintext: &[u8]) -> tgx_store::error::StoreResult<Vec<u8>> {
        KeyCipher::encrypt(self, plaintext)
            .map_err(|error| tgx_store::error::StoreError::Encryption(error.to_string()))
    }

    fn decrypt(&self, ciphertext: &[u8]) -> tgx_store::error::StoreResult<Vec<u8>> {
        KeyCipher::decrypt(self, ciphertext)
            .map(|plaintext| plaintext.to_vec())
            .map_err(|error| tgx_store::error::StoreError::Encryption(error.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_derivation_is_deterministic_and_encryption_roundtrips() {
        let salt = [7u8; SALT_LEN];
        let first = derive_key("correct horse battery staple", &salt).unwrap();
        let second = derive_key("correct horse battery staple", &salt).unwrap();
        assert_eq!(&first[..], &second[..]);
        let other = derive_key("wrong", &salt).unwrap();
        assert_ne!(&first[..], &other[..]);

        let envelope = encrypt_payload(&first, b"secret settings", SETTINGS_AAD).unwrap();
        assert!(is_encrypted_envelope(&envelope));
        assert!(!envelope.windows(7).any(|window| window == b"secret "));
        let plain = decrypt_payload(&first, &envelope, SETTINGS_AAD).unwrap();
        assert_eq!(&plain[..], b"secret settings");

        // Wrong key and tampered ciphertext fail closed.
        assert!(decrypt_payload(&other, &envelope, SETTINGS_AAD).is_err());
        let mut tampered = envelope.clone();
        let last = tampered.len() - 1;
        tampered[last] ^= 0x01;
        assert!(decrypt_payload(&first, &tampered, SETTINGS_AAD).is_err());
        assert!(decrypt_payload(&first, &envelope, b"other-aad").is_err());
    }

    #[test]
    fn key_cipher_implements_store_hook() {
        let key = Zeroizing::new([9u8; KEY_LEN]);
        let cipher = KeyCipher::new(key, b"cache");
        let encrypted = PasscodeCipher::encrypt(&cipher, b"payload").unwrap();
        assert_ne!(encrypted, b"payload");
        let plain = PasscodeCipher::decrypt(&cipher, &encrypted).unwrap();
        assert_eq!(plain, b"payload");
        assert!(!format!("{cipher:?}").contains("payload"));
    }
}
