//! Pure validation/formatting helpers shared by boot and auth screens.

use tgx_core::config::AppConfig;

use crate::i18n::MessageKey;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Country {
    pub iso: &'static str,
    pub name: &'static str,
    pub dial_code: &'static str,
}

pub const COUNTRIES: &[Country] = &[
    Country {
        iso: "US",
        name: "United States",
        dial_code: "1",
    },
    Country {
        iso: "GB",
        name: "United Kingdom",
        dial_code: "44",
    },
    Country {
        iso: "PH",
        name: "Philippines",
        dial_code: "63",
    },
    Country {
        iso: "DE",
        name: "Germany",
        dial_code: "49",
    },
    Country {
        iso: "IN",
        name: "India",
        dial_code: "91",
    },
    Country {
        iso: "ID",
        name: "Indonesia",
        dial_code: "62",
    },
    Country {
        iso: "FR",
        name: "France",
        dial_code: "33",
    },
    Country {
        iso: "JP",
        name: "Japan",
        dial_code: "81",
    },
    Country {
        iso: "BR",
        name: "Brazil",
        dial_code: "55",
    },
    Country {
        iso: "NG",
        name: "Nigeria",
        dial_code: "234",
    },
];

pub fn default_country() -> Country {
    COUNTRIES[0]
}

pub fn countries() -> &'static [Country] {
    COUNTRIES
}

pub fn find_country(iso: &str) -> Option<Country> {
    COUNTRIES
        .iter()
        .copied()
        .find(|country| country.iso.eq_ignore_ascii_case(iso))
}

pub fn find_country_by_dial_code(dial_code: &str) -> Option<Country> {
    COUNTRIES
        .iter()
        .copied()
        .find(|country| country.dial_code == dial_code)
}

/// Strip formatting and normalize to E.164 (`+<digits>`).
pub fn normalize_phone(country: Country, input: &str) -> String {
    let trimmed = input.trim();
    let digits: String = trimmed.chars().filter(|ch| ch.is_ascii_digit()).collect();
    if trimmed.starts_with('+') {
        return format!("+{digits}");
    }
    let national = digits.trim_start_matches('0');
    format!("+{}{national}", country.dial_code)
}

/// Validate phone input; returns normalized E.164 value.
pub fn validate_phone(country: Country, input: &str) -> Result<String, MessageKey> {
    let normalized = normalize_phone(country, input);
    let digits = normalized.trim_start_matches('+');
    if digits.is_empty() || !digits.chars().all(|ch| ch.is_ascii_digit()) {
        return Err(MessageKey::PhoneInvalid);
    }
    if !(7..=15).contains(&digits.len()) {
        return Err(MessageKey::PhoneInvalid);
    }
    Ok(normalized)
}

/// Keep only digits (IME-safe code input/paste).
pub fn sanitize_code_input(input: &str) -> String {
    input
        .chars()
        .filter(|ch| ch.is_ascii_digit())
        .take(12)
        .collect()
}

pub fn code_is_complete(code: &str, expected_len: usize) -> bool {
    code.len() == expected_len && code.chars().all(|ch| ch.is_ascii_digit())
}

pub fn validate_code(code: &str, expected_len: usize) -> Result<String, MessageKey> {
    let sanitized = sanitize_code_input(code);
    if !code_is_complete(&sanitized, expected_len) {
        return Err(MessageKey::CodeInvalid);
    }
    Ok(sanitized)
}

pub fn validate_password(password: &str) -> Result<(), MessageKey> {
    if password.is_empty() {
        Err(MessageKey::PasswordWrong)
    } else {
        Ok(())
    }
}

pub fn validate_signup(first_name: &str, last_name: &str) -> Result<(String, String), MessageKey> {
    let first = first_name.trim();
    if first.is_empty() {
        return Err(MessageKey::SignupUnsupported);
    }
    Ok((first.to_string(), last_name.trim().to_string()))
}

pub fn validate_api_credentials(api_id: &str, api_hash: &str) -> Result<AppConfig, MessageKey> {
    let api_id_value: i32 = api_id
        .trim()
        .parse()
        .map_err(|_| MessageKey::ConfigInvalidApiId)?;
    if api_id_value <= 0 {
        return Err(MessageKey::ConfigInvalidApiId);
    }
    let hash = api_hash.trim().to_ascii_lowercase();
    if hash.len() != 32 || !hash.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return Err(MessageKey::ConfigInvalidApiHash);
    }
    Ok(AppConfig {
        telegram_api_id: api_id_value,
        telegram_api_hash: hash,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phone_normalization_and_validation() {
        let us = default_country();
        assert_eq!(
            validate_phone(us, "(555) 123-4567").unwrap(),
            "+15551234567"
        );
        assert_eq!(
            validate_phone(us, "+44 20 7946 0958").unwrap(),
            "+442079460958"
        );
        assert_eq!(validate_phone(us, "123"), Err(MessageKey::PhoneInvalid));
        assert_eq!(validate_phone(us, "abc"), Err(MessageKey::PhoneInvalid));
        let ph = find_country("PH").unwrap();
        assert_eq!(
            validate_phone(ph, "0917 123 4567").unwrap(),
            "+639171234567"
        );
    }

    #[test]
    fn code_paste_is_ime_safe_and_length_checked() {
        assert_eq!(sanitize_code_input(" 12-345 "), "12345");
        assert!(code_is_complete("12345", 5));
        assert_eq!(validate_code("12345", 5).unwrap(), "12345");
        assert_eq!(validate_code("1234", 5), Err(MessageKey::CodeInvalid));
        assert_eq!(validate_code("12a45", 5), Err(MessageKey::CodeInvalid));
    }

    #[test]
    fn config_credentials_validation() {
        let hash = "0123456789abcdef0123456789abcdef";
        let config = validate_api_credentials("12345", hash).unwrap();
        assert_eq!(config.telegram_api_id, 12345);
        assert_eq!(config.telegram_api_hash, hash);
        assert_eq!(
            validate_api_credentials("0", hash),
            Err(MessageKey::ConfigInvalidApiId)
        );
        assert_eq!(
            validate_api_credentials("123", "not-a-hash"),
            Err(MessageKey::ConfigInvalidApiHash)
        );
    }
}
