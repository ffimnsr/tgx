//! Deterministic auth state machine shared by the future iced views and tests.

use tgx_core::api::{ApiError, Command, RequestId};

use crate::i18n::MessageKey;
use crate::validation::{
    code_is_complete, countries, default_country, find_country, normalize_phone,
    sanitize_code_input, validate_code, validate_password, validate_phone, validate_signup,
    Country,
};

pub const CODE_LENGTH: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthScreen {
    Phone,
    Code,
    Password,
    Signup,
    Email,
    Qr,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackOutcome {
    CancelledRequest {
        request_id: Option<RequestId>,
        screen: AuthScreen,
    },
    ExitAuth {
        request_id: Option<RequestId>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusTarget {
    Country,
    Phone,
    Submit,
    Code,
    Resend,
    Call,
    Password,
    Hint,
    SignupFirst,
    SignupLast,
    Back,
    Cancel,
}

impl FocusTarget {
    pub fn label_key(self) -> MessageKey {
        match self {
            Self::Country => MessageKey::PhoneCountry,
            Self::Phone => MessageKey::PhoneLabel,
            Self::Submit => MessageKey::PhoneContinue,
            Self::Code => MessageKey::CodeLabel,
            Self::Resend => MessageKey::CodeResend,
            Self::Call => MessageKey::CodeCall,
            Self::Password => MessageKey::PasswordLabel,
            Self::Hint => MessageKey::PasswordHint,
            Self::SignupFirst => MessageKey::SignupFirstName,
            Self::SignupLast => MessageKey::SignupLastName,
            Self::Back => MessageKey::Back,
            Self::Cancel => MessageKey::Cancel,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccessibilityChecklist {
    pub labels_present: bool,
    pub focus_order_nonempty: bool,
    pub keyboard_submit: bool,
    pub keyboard_back: bool,
    pub code_paste: bool,
    pub ime_safe_input: bool,
}

impl AccessibilityChecklist {
    pub fn passed(&self) -> bool {
        self.labels_present
            && self.focus_order_nonempty
            && self.keyboard_submit
            && self.keyboard_back
            && self.code_paste
            && self.ime_safe_input
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QrTickAction {
    None,
    Poll,
    RefreshExpired,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthFlow {
    pub screen: AuthScreen,
    pub back_stack: Vec<AuthScreen>,
    pub busy: bool,
    pub request_id: Option<RequestId>,
    pub country: Country,
    pub phone_input: String,
    pub normalized_phone: Option<String>,
    pub code: String,
    pub password: String,
    pub hint: Option<String>,
    pub error: Option<MessageKey>,
    pub error_detail: Option<String>,
    pub error_args: Vec<(String, String)>,
    pub flood_seconds: Option<u64>,
    pub signup_first: String,
    pub signup_last: String,
    pub signup_unsupported: bool,
    pub qr_deferred: bool,
    pub qr_url: Option<String>,
    pub qr_expires_unix: Option<i64>,
    pub qr_remaining_secs: u64,
    pub qr_poll_ticks: u32,
    pub email_deferred: bool,
    pub email_input: String,
    pub email_code: String,
    pub email_pattern: Option<String>,
    pub email_code_sent: bool,
    pub email_verified: Option<String>,
    pub existing_account: Option<i64>,
    pub resend_available: bool,
    pub call_available: bool,
    pub attempts: u32,
}

impl Default for AuthFlow {
    fn default() -> Self {
        Self::new()
    }
}

impl AuthFlow {
    pub fn new() -> Self {
        Self {
            screen: AuthScreen::Phone,
            back_stack: Vec::new(),
            busy: false,
            request_id: None,
            country: default_country(),
            phone_input: String::new(),
            normalized_phone: None,
            code: String::new(),
            password: String::new(),
            hint: None,
            error: None,
            error_detail: None,
            error_args: Vec::new(),
            flood_seconds: None,
            signup_first: String::new(),
            signup_last: String::new(),
            signup_unsupported: false,
            qr_deferred: false,
            qr_url: None,
            qr_expires_unix: None,
            qr_remaining_secs: 0,
            qr_poll_ticks: 0,
            email_deferred: false,
            email_input: String::new(),
            email_code: String::new(),
            email_pattern: None,
            email_code_sent: false,
            email_verified: None,
            existing_account: None,
            resend_available: false,
            call_available: false,
            attempts: 0,
        }
    }

    pub fn set_country(&mut self, iso: &str) -> bool {
        if let Some(country) = find_country(iso) {
            self.country = country;
            true
        } else {
            false
        }
    }

    pub fn cycle_country(&mut self) {
        let all = countries();
        if all.is_empty() {
            return;
        }
        let current = all
            .iter()
            .position(|country| country.iso == self.country.iso)
            .unwrap_or(0);
        self.country = all[(current + 1) % all.len()];
    }

    pub fn set_phone_input(&mut self, input: impl Into<String>) {
        self.phone_input = input.into();
        let trimmed = self.phone_input.trim();
        if let Some(rest) = trimmed.strip_prefix('+') {
            let digits: String = rest.chars().filter(|ch| ch.is_ascii_digit()).collect();
            if let Some(matched) = countries()
                .iter()
                .filter(|country| digits.starts_with(country.dial_code))
                .max_by_key(|country| country.dial_code.len())
            {
                self.country = *matched;
            }
        }
        self.error = None;
        self.error_detail = None;
        self.error_args.clear();
    }

    pub fn formatted_phone(&self) -> String {
        normalize_phone(self.country, &self.phone_input)
    }

    fn go_to(&mut self, screen: AuthScreen) {
        if self.screen != screen {
            self.back_stack.push(self.screen);
            self.screen = screen;
        }
        self.error = None;
        self.error_detail = None;
        self.error_args.clear();
    }

    /// Go back one screen, clearing busy/token state and returning any
    /// in-flight request that the caller should cancel.
    pub fn back(&mut self) -> BackOutcome {
        let cancelled = self.request_id.take();
        self.busy = false;
        self.code.clear();
        self.password.clear();
        self.qr_url = None;
        self.qr_expires_unix = None;
        self.qr_remaining_secs = 0;
        self.qr_poll_ticks = 0;
        self.email_code.clear();
        self.error = None;
        self.error_detail = None;
        self.error_args.clear();
        self.flood_seconds = None;
        match self.back_stack.pop() {
            Some(previous) => {
                self.screen = previous;
                BackOutcome::CancelledRequest {
                    request_id: cancelled,
                    screen: previous,
                }
            }
            None if self.screen == AuthScreen::Phone && cancelled.is_some() => {
                BackOutcome::CancelledRequest {
                    request_id: cancelled,
                    screen: AuthScreen::Phone,
                }
            }
            None if self.screen == AuthScreen::Phone => BackOutcome::ExitAuth {
                request_id: cancelled,
            },
            None if self.screen == AuthScreen::Qr => BackOutcome::ExitAuth {
                request_id: cancelled,
            },
            None => {
                self.screen = AuthScreen::Phone;
                BackOutcome::CancelledRequest {
                    request_id: cancelled,
                    screen: AuthScreen::Phone,
                }
            }
        }
    }

    pub fn begin_request(&mut self, request_id: RequestId) {
        self.busy = true;
        self.request_id = Some(request_id);
        self.error = None;
        self.error_args.clear();
    }

    pub fn submit_phone_command(&mut self) -> Result<Command, MessageKey> {
        let phone = validate_phone(self.country, &self.phone_input)?;
        self.normalized_phone = Some(phone.clone());
        self.error = None;
        self.error_args.clear();
        Ok(Command::RequestLoginCode { phone })
    }

    pub fn resend_command(&mut self) -> Result<Command, MessageKey> {
        let phone = self
            .normalized_phone
            .clone()
            .ok_or(MessageKey::PhoneInvalid)?;
        Ok(Command::RequestLoginCode { phone })
    }

    pub fn push_code_char(&mut self, ch: char) -> bool {
        if !ch.is_ascii_digit() {
            return false;
        }
        if self.code.len() < CODE_LENGTH {
            self.code.push(ch);
        }
        code_is_complete(&self.code, CODE_LENGTH)
    }

    pub fn paste_code(&mut self, input: &str) -> bool {
        self.code = sanitize_code_input(input);
        if self.code.len() > CODE_LENGTH {
            self.code.truncate(CODE_LENGTH);
        }
        code_is_complete(&self.code, CODE_LENGTH)
    }

    pub fn backspace_code(&mut self) {
        self.code.pop();
    }

    pub fn submit_code_command(&mut self) -> Result<Command, MessageKey> {
        let code = validate_code(&self.code, CODE_LENGTH)?;
        self.code = code.clone();
        self.error = None;
        self.error_args.clear();
        Ok(Command::SubmitLoginCode { code })
    }

    pub fn submit_password_command(&mut self) -> Result<Command, MessageKey> {
        validate_password(&self.password)?;
        let password = std::mem::take(&mut self.password);
        self.error = None;
        self.error_args.clear();
        Ok(Command::CheckPassword { password })
    }

    pub fn start_signup(&mut self) {
        self.signup_unsupported = false;
        self.go_to(AuthScreen::Signup);
    }

    pub fn submit_signup_command(&mut self) -> Result<Command, MessageKey> {
        let (first_name, last_name) = validate_signup(&self.signup_first, &self.signup_last)?;
        Ok(Command::SignUp {
            first_name,
            last_name,
        })
    }

    /// Required-email verification is supported when Telegram requests it
    /// during sign-in.
    pub fn email_available(&self) -> bool {
        !self.email_deferred
    }

    pub fn start_qr(&mut self) -> Command {
        self.qr_url = None;
        self.qr_expires_unix = None;
        self.qr_remaining_secs = 0;
        self.qr_poll_ticks = 0;
        self.qr_deferred = false;
        // QR is entered directly from Intro, so it is a root auth screen.
        self.back_stack.clear();
        self.screen = AuthScreen::Qr;
        self.error = None;
        self.error_detail = None;
        self.error_args.clear();
        self.busy = true;
        Command::RequestQrLogin
    }

    pub fn on_qr_token(&mut self, url: String, expires_unix: i64, now_unix: i64) {
        self.busy = false;
        self.request_id = None;
        self.error = None;
        self.error_detail = None;
        self.qr_url = Some(url);
        self.qr_expires_unix = Some(expires_unix);
        self.qr_remaining_secs = expires_unix.saturating_sub(now_unix).max(0) as u64;
        self.qr_poll_ticks = 0;
        if self.screen != AuthScreen::Qr {
            self.go_to(AuthScreen::Qr);
        }
    }

    /// Advance QR countdown and determine whether the UI should poll or refresh.
    pub fn tick_qr(&mut self, now_unix: i64) -> QrTickAction {
        if self.screen != AuthScreen::Qr || self.busy {
            return QrTickAction::None;
        }
        let Some(expires) = self.qr_expires_unix else {
            return QrTickAction::None;
        };
        let remaining = expires.saturating_sub(now_unix).max(0) as u64;
        self.qr_remaining_secs = remaining;
        if remaining == 0 {
            self.qr_poll_ticks = 0;
            return QrTickAction::RefreshExpired;
        }
        self.qr_poll_ticks = self.qr_poll_ticks.saturating_add(1);
        // Tick runs at 50ms -> 40 ticks ~= 2 seconds between polls.
        if self.qr_poll_ticks >= 40 {
            self.qr_poll_ticks = 0;
            return QrTickAction::Poll;
        }
        QrTickAction::None
    }

    pub fn on_email_required(&mut self, email_pattern: Option<String>) {
        self.busy = false;
        self.request_id = None;
        self.email_pattern = email_pattern;
        self.email_code_sent = false;
        self.email_code.clear();
        self.email_deferred = false;
        self.go_to(AuthScreen::Email);
    }

    pub fn set_email_input(&mut self, value: impl Into<String>) {
        self.email_input = value.into();
        self.error = None;
        self.error_detail = None;
    }

    pub fn set_email_code(&mut self, value: impl Into<String>) {
        let value = value.into();
        self.email_code = sanitize_code_input(&value);
        self.error = None;
        self.error_detail = None;
    }

    pub fn submit_email_command(&mut self) -> Result<Command, MessageKey> {
        if self.email_code_sent {
            if self.email_code.len() < 4 {
                self.error = Some(MessageKey::CodeInvalid);
                return Err(MessageKey::CodeInvalid);
            }
            let code = self.email_code.clone();
            self.busy = true;
            Ok(Command::SubmitEmailCode { code })
        } else {
            let trimmed = self.email_input.trim();
            if !trimmed.contains('@') || !trimmed.contains('.') || trimmed.len() < 5 {
                self.error = Some(MessageKey::MainErrorTitle);
                self.error_detail = Some("Enter a valid email address.".to_string());
                return Err(MessageKey::MainErrorTitle);
            }
            self.busy = true;
            Ok(Command::RequestEmailCode {
                email: trimmed.to_string(),
            })
        }
    }

    pub fn on_email_code_sent(&mut self, email_pattern: String) {
        self.busy = false;
        self.request_id = None;
        self.email_pattern = Some(email_pattern);
        self.email_code_sent = true;
        self.email_code.clear();
        self.error = None;
        self.error_detail = None;
    }

    pub fn on_email_verified(&mut self, email: String) {
        self.busy = false;
        self.request_id = None;
        self.email_verified = Some(email);
        self.email_code_sent = false;
        self.email_code.clear();
        self.error = None;
        self.error_detail = None;
        self.go_to(AuthScreen::Phone);
    }

    pub fn email_decision(&self) -> MessageKey {
        MessageKey::EmailDeferred
    }

    pub fn on_code_sent(&mut self, phone: String) {
        self.busy = false;
        self.request_id = None;
        self.normalized_phone = Some(phone);
        self.code.clear();
        self.resend_available = true;
        self.call_available = true;
        self.go_to(AuthScreen::Code);
    }

    pub fn on_password_required(&mut self, hint: Option<String>) {
        self.busy = false;
        self.request_id = None;
        self.hint = hint;
        self.password.clear();
        self.go_to(AuthScreen::Password);
    }

    pub fn on_login_completed(&mut self) {
        self.busy = false;
        self.request_id = None;
        self.code.clear();
        self.password.clear();
        self.hint = None;
        self.error = None;
        self.error_detail = None;
        self.error_args.clear();
        self.flood_seconds = None;
        self.signup_unsupported = false;
    }

    pub fn on_auth_failed(&mut self, error: &ApiError) {
        self.busy = false;
        self.request_id = None;
        self.password.clear();
        self.attempts += 1;
        let (key, args) = map_auth_error(self.screen, error);
        if key == MessageKey::SignupUnsupported {
            self.signup_unsupported = true;
        }
        if key == MessageKey::QrDeferred {
            self.qr_deferred = true;
        }
        if matches!(key, MessageKey::CodeInvalid | MessageKey::CodeExpired) {
            self.code.clear();
        }
        let detail = error.to_string();
        self.error_detail = (!detail.trim().is_empty()).then_some(detail);
        self.error = Some(key);
        self.error_args = args;
    }

    pub fn on_flood_wait(&mut self, seconds: u64) {
        self.busy = false;
        self.request_id = None;
        self.flood_seconds = Some(seconds);
        self.error = Some(MessageKey::CodeFloodWait);
        self.error_args = vec![("seconds".to_string(), seconds.to_string())];
    }

    pub fn tick_flood(&mut self) {
        if let Some(seconds) = self.flood_seconds {
            if seconds > 1 {
                self.flood_seconds = Some(seconds - 1);
                self.error_args = vec![("seconds".to_string(), (seconds - 1).to_string())];
            } else {
                self.flood_seconds = None;
            }
        }
    }

    pub fn reset_for_relogin(&mut self) {
        *self = Self::new();
    }

    pub fn focus_order(&self) -> Vec<FocusTarget> {
        match self.screen {
            AuthScreen::Phone => vec![
                FocusTarget::Country,
                FocusTarget::Phone,
                FocusTarget::Submit,
                FocusTarget::Back,
            ],
            AuthScreen::Code => vec![
                FocusTarget::Code,
                FocusTarget::Resend,
                FocusTarget::Call,
                FocusTarget::Submit,
                FocusTarget::Back,
            ],
            AuthScreen::Password => {
                vec![
                    FocusTarget::Hint,
                    FocusTarget::Password,
                    FocusTarget::Submit,
                    FocusTarget::Back,
                ]
            }
            AuthScreen::Signup => vec![
                FocusTarget::SignupFirst,
                FocusTarget::SignupLast,
                FocusTarget::Submit,
                FocusTarget::Back,
            ],
            AuthScreen::Email => vec![FocusTarget::Back],
            AuthScreen::Qr => vec![FocusTarget::Submit, FocusTarget::Back],
        }
    }

    pub fn accessibility_checklist(&self) -> AccessibilityChecklist {
        let focus = self.focus_order();
        AccessibilityChecklist {
            labels_present: focus
                .iter()
                .all(|target| !target.label_key().id().is_empty()),
            focus_order_nonempty: !focus.is_empty(),
            keyboard_submit: matches!(
                self.screen,
                AuthScreen::Phone | AuthScreen::Code | AuthScreen::Password | AuthScreen::Signup
            ),
            keyboard_back: true,
            code_paste: {
                let mut probe = Self::new();
                probe.screen = AuthScreen::Code;
                probe.paste_code(" 12-345 ")
            },
            ime_safe_input: sanitize_code_input(" 12-345 ") == "12345",
        }
    }
}

fn map_auth_error(screen: AuthScreen, error: &ApiError) -> (MessageKey, Vec<(String, String)>) {
    let text = error.to_string();
    if let Some(seconds) = tgx_core::retry::flood_wait_seconds(&text) {
        return (
            MessageKey::CodeFloodWait,
            vec![("seconds".to_string(), seconds.to_string())],
        );
    }
    match error {
        ApiError::Auth(code) => {
            let lower = code.to_ascii_lowercase();
            if lower.contains("phone_code_invalid") {
                (MessageKey::CodeInvalid, Vec::new())
            } else if lower.contains("phone_code_expired") {
                (MessageKey::CodeExpired, Vec::new())
            } else if lower.contains("password_hash_invalid") {
                (MessageKey::PasswordWrong, Vec::new())
            } else if lower.contains("sign_up_required") {
                (MessageKey::SignupUnsupported, Vec::new())
            } else if lower.contains("phone_number_invalid") {
                (MessageKey::PhoneInvalid, Vec::new())
            } else {
                match screen {
                    AuthScreen::Phone => (MessageKey::PhoneInvalid, Vec::new()),
                    AuthScreen::Password => (MessageKey::PasswordWrong, Vec::new()),
                    AuthScreen::Signup => (MessageKey::SignupUnsupported, Vec::new()),
                    _ => (MessageKey::CodeInvalid, Vec::new()),
                }
            }
        }
        ApiError::Unsupported(_) => match screen {
            AuthScreen::Signup => (MessageKey::SignupUnsupported, Vec::new()),
            AuthScreen::Qr => (MessageKey::QrDeferred, Vec::new()),
            _ => (MessageKey::QrDeferred, Vec::new()),
        },
        ApiError::Network(_) => (MessageKey::Offline, Vec::new()),
        ApiError::Internal(_) | ApiError::Storage(_) => (MessageKey::MainErrorTitle, Vec::new()),
        ApiError::Permission(_) | ApiError::NotFound(_) | ApiError::Media(_) => match screen {
            AuthScreen::Phone => (MessageKey::PhoneInvalid, Vec::new()),
            AuthScreen::Password => (MessageKey::PasswordWrong, Vec::new()),
            AuthScreen::Signup => (MessageKey::SignupUnsupported, Vec::new()),
            _ => (MessageKey::CodeInvalid, Vec::new()),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn back_cancel_clears_busy_and_tokens() {
        let mut flow = AuthFlow::new();
        flow.set_phone_input("5551234567");
        flow.submit_phone_command().unwrap();
        flow.begin_request(RequestId(7));
        flow.on_code_sent("+15551234567".to_string());
        flow.push_code_char('1');
        flow.begin_request(RequestId(8));
        let outcome = flow.back();
        assert_eq!(
            outcome,
            BackOutcome::CancelledRequest {
                request_id: Some(RequestId(8)),
                screen: AuthScreen::Phone,
            }
        );
        assert!(!flow.busy);
        assert_eq!(flow.request_id, None);
        assert!(flow.code.is_empty());
        assert_eq!(flow.back(), BackOutcome::ExitAuth { request_id: None });
    }

    #[test]
    fn qr_back_is_root_and_cancels_pending_request() {
        let mut flow = AuthFlow::new();
        assert_eq!(flow.start_qr(), Command::RequestQrLogin);
        assert_eq!(flow.screen, AuthScreen::Qr);
        assert!(flow.back_stack.is_empty());
        flow.begin_request(RequestId(9));
        assert_eq!(
            flow.back(),
            BackOutcome::ExitAuth {
                request_id: Some(RequestId(9))
            }
        );
        assert!(!flow.busy);
        assert_eq!(flow.request_id, None);
        assert!(flow.qr_url.is_none());

        assert_eq!(flow.start_qr(), Command::RequestQrLogin);
        flow.on_qr_token("tg://login?token=AQID".to_string(), 1000, 900);
        assert_eq!(flow.back(), BackOutcome::ExitAuth { request_id: None });
        assert!(!flow.busy);
        assert!(flow.back_stack.is_empty());
    }

    #[test]
    fn password_clears_immediately_on_submit() {
        let mut flow = AuthFlow::new();
        flow.screen = AuthScreen::Password;
        flow.password = "secret".to_string();
        let command = flow.submit_password_command().unwrap();
        assert!(flow.password.is_empty());
        assert_eq!(
            command,
            Command::CheckPassword {
                password: "secret".to_string()
            }
        );
    }

    #[test]
    fn flood_countdown_ticks_down() {
        let mut flow = AuthFlow::new();
        flow.on_flood_wait(2);
        assert_eq!(flow.flood_seconds, Some(2));
        flow.tick_flood();
        assert_eq!(flow.flood_seconds, Some(1));
        flow.tick_flood();
        assert_eq!(flow.flood_seconds, None);
    }

    #[test]
    fn accessibility_checklist_passes() {
        let flow = AuthFlow::new();
        assert!(flow.accessibility_checklist().passed());
        let mut flow = AuthFlow::new();
        flow.screen = AuthScreen::Password;
        assert!(flow.accessibility_checklist().passed());
    }

    #[test]
    fn phone_prefix_detects_country_and_auth_errors_keep_detail() {
        let mut flow = AuthFlow::new();
        flow.set_phone_input("+639171234567");
        assert_eq!(flow.country.iso, "PH");
        assert_eq!(flow.formatted_phone(), "+639171234567");

        flow.on_auth_failed(&ApiError::Internal("API_ID_INVALID".to_string()));
        assert_eq!(flow.error, Some(MessageKey::MainErrorTitle));
        assert!(flow
            .error_detail
            .as_deref()
            .is_some_and(|d| d.contains("API_ID_INVALID")));

        flow.on_auth_failed(&ApiError::Auth("RPC 400: PHONE_NUMBER_INVALID".to_string()));
        assert_eq!(flow.error, Some(MessageKey::PhoneInvalid));
    }
}
