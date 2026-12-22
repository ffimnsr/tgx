//! Phase 0 login harness: exercises the existing `AppClient` outside the CLI.
//!
//! Run with `cargo run --bin phase0_login` and these environment variables:
//! `TGX_API_ID`, `TGX_API_HASH`, `TGX_SESSION_PATH`, plus `TGX_PHONE` and
//! `TGX_CODE` for an unauthorized session, and optional `TGX_PASSWORD` when 2FA
//! is required. Secrets are never printed.

use anyhow::{anyhow, Context, Result};
use grammers_client::SignInError;
use std::path::{Path, PathBuf};
use tgx::auth::{build_client, AppClient, SessionOptions};

struct HarnessConfig {
    api_id: i32,
    api_hash: String,
    session_path: PathBuf,
    phone: Option<String>,
    code: Option<String>,
    password: Option<String>,
}

fn parse_config<F>(get: F) -> std::result::Result<HarnessConfig, String>
where
    F: Fn(&str) -> Option<String>,
{
    let api_id_raw = get("TGX_API_ID")
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .ok_or_else(|| "missing TGX_API_ID".to_string())?;
    let api_id = api_id_raw
        .parse::<i32>()
        .map_err(|_| "TGX_API_ID must be an integer".to_string())?;
    if api_id <= 0 {
        return Err("TGX_API_ID must be positive".to_string());
    }

    let api_hash = get("TGX_API_HASH")
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .ok_or_else(|| "missing TGX_API_HASH".to_string())?;

    let session_path = get("TGX_SESSION_PATH")
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| "missing TGX_SESSION_PATH".to_string())?;

    let phone = get("TGX_PHONE")
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty());
    let code = get("TGX_CODE")
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty());
    let password = get("TGX_PASSWORD").filter(|v| !v.is_empty());

    Ok(HarnessConfig {
        api_id,
        api_hash,
        session_path,
        phone,
        code,
        password,
    })
}

async fn report_session(client: &AppClient, session_path: &Path) -> Result<()> {
    let me = client
        .get_me()
        .await
        .context("fetching current user failed")?;
    println!(
        "authorized: id={} username={}",
        me.id().bot_api_dialog_id().unwrap_or_default(),
        me.username().unwrap_or("none")
    );
    println!("session: {}", session_path.display());
    Ok(())
}

async fn run() -> Result<()> {
    let config = parse_config(|key| std::env::var(key).ok()).map_err(|m| anyhow!(m))?;

    let client = build_client(
        config.api_id,
        &config.session_path,
        SessionOptions::default(),
    )
    .await
    .context("building Telegram client failed")?;

    if client
        .is_authorized()
        .await
        .context("checking authorization failed")?
    {
        return report_session(&client, &config.session_path).await;
    }

    let phone = config
        .phone
        .as_deref()
        .ok_or_else(|| anyhow!("TGX_PHONE is required for an unauthorized session"))?;
    let code = config
        .code
        .as_deref()
        .ok_or_else(|| anyhow!("TGX_CODE is required for an unauthorized session"))?;

    let token = client
        .request_login_code(phone, &config.api_hash)
        .await
        .context("requesting login code failed")?;

    let user = match client.sign_in(&token, code).await {
        Ok(user) => user,
        Err(SignInError::PasswordRequired(password_token)) => {
            let hint = password_token.hint().unwrap_or("none").to_string();
            let password = config
                .password
                .as_deref()
                .ok_or_else(|| anyhow!("2FA password required (hint: {hint}); set TGX_PASSWORD"))?;
            match client.check_password(password_token, password).await {
                Ok(user) => user,
                Err(SignInError::InvalidPassword(_)) => {
                    return Err(anyhow!("2FA password rejected (hint: {hint})"));
                }
                Err(err) => return Err(anyhow!("2FA check failed: {err}")),
            }
        }
        Err(SignInError::SignUpRequired) => {
            return Err(anyhow!(
                "sign-up required; third-party clients cannot register new accounts; use the official Telegram client"
            ));
        }
        Err(SignInError::InvalidCode) => return Err(anyhow!("login code was rejected")),
        Err(SignInError::InvalidPassword(_)) => {
            return Err(anyhow!("unexpected password error during sign-in"));
        }
        Err(SignInError::Other(err)) => return Err(anyhow!("sign-in failed: {err}")),
    };

    println!(
        "signed in: id={} username={}",
        user.id().bot_api_dialog_id().unwrap_or_default(),
        user.username().unwrap_or("none")
    );

    if !client
        .is_authorized()
        .await
        .context("checking authorization after sign-in failed")?
    {
        return Err(anyhow!("login completed but session is not authorized"));
    }

    report_session(&client, &config.session_path).await
}

#[tokio::main]
async fn main() {
    if let Err(err) = run().await {
        eprintln!("phase0_login: {err:#}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_base_env_is_reported() {
        let err = parse_config(|_| None).err().expect("expected error");
        assert_eq!(err, "missing TGX_API_ID");
    }

    #[test]
    fn parses_required_and_optional_values() {
        let config = parse_config(|key| match key {
            "TGX_API_ID" => Some(" 12345 ".to_string()),
            "TGX_API_HASH" => Some(" hash ".to_string()),
            "TGX_SESSION_PATH" => Some(" /tmp/tgx-session ".to_string()),
            "TGX_PHONE" => Some(" +15550001234 ".to_string()),
            "TGX_CODE" => Some(" 424242 ".to_string()),
            "TGX_PASSWORD" => Some("pass with spaces".to_string()),
            _ => None,
        })
        .unwrap();

        assert_eq!(config.api_id, 12345);
        assert_eq!(config.api_hash, "hash");
        assert_eq!(config.session_path, PathBuf::from("/tmp/tgx-session"));
        assert_eq!(config.phone.as_deref(), Some("+15550001234"));
        assert_eq!(config.code.as_deref(), Some("424242"));
        assert_eq!(config.password.as_deref(), Some("pass with spaces"));
    }

    #[test]
    fn rejects_non_integer_and_non_positive_api_id() {
        let err = parse_config(|key| match key {
            "TGX_API_ID" => Some("abc".to_string()),
            "TGX_API_HASH" => Some("hash".to_string()),
            "TGX_SESSION_PATH" => Some("/tmp/session".to_string()),
            _ => None,
        })
        .err()
        .expect("expected error");
        assert_eq!(err, "TGX_API_ID must be an integer");

        let err = parse_config(|key| match key {
            "TGX_API_ID" => Some("0".to_string()),
            "TGX_API_HASH" => Some("hash".to_string()),
            "TGX_SESSION_PATH" => Some("/tmp/session".to_string()),
            _ => None,
        })
        .err()
        .expect("expected error");
        assert_eq!(err, "TGX_API_ID must be positive");
    }
}
