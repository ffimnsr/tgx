//! Raw TL adapters for QR login (`auth.exportLoginToken` / `auth.importLoginToken`)
//! and required-email verification (`account.sendVerifyEmailCode` / `account.verifyEmail`).

use std::time::Duration;

use anyhow::{bail, Context, Result};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use grammers_client::client::PasswordToken;
use grammers_client::sender::SenderPoolHandle;
use grammers_client::{tl, Client};
use grammers_session::Session;

use crate::model::AccountId;
use crate::timeout::run_request;

/// Normalized result of one `auth.exportLoginToken` / `auth.importLoginToken` call.
#[derive(Debug)]
pub enum QrExportOutcome {
    Token { url: String, expires_unix: i64 },
    Authorized { account_id: AccountId },
    PasswordRequired(Box<PasswordToken>),
}

/// Normalized result of `account.sendVerifyEmailCode`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmailCodeSent {
    pub email_pattern: String,
    pub length: usize,
}

/// Normalized result of `account.verifyEmail`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmailVerifyOutcome {
    pub email: String,
}

/// Format a raw Telegram login token into the canonical `tg://login?token=...` URI.
pub fn format_qr_login_url(token: &[u8]) -> String {
    format!("tg://login?token={}", URL_SAFE_NO_PAD.encode(token))
}

/// Request or poll a Telegram QR login token, handling cross-DC migration and 2FA.
pub async fn export_login_token<S: Session>(
    client: &Client,
    session: &S,
    sender: &SenderPoolHandle,
    api_id: i32,
    api_hash: &str,
    timeout: Option<Duration>,
) -> Result<QrExportOutcome> {
    let call = tl::functions::auth::ExportLoginToken {
        api_id,
        api_hash: api_hash.to_string(),
        except_ids: Vec::new(),
    };
    let response = match run_request(
        timeout,
        "QR login token request timed out",
        client.invoke(&call),
    )
    .await
    .context("Failed to request QR login token")?
    {
        Ok(resp) => resp,
        Err(error) if is_session_password_needed(&error.to_string()) => {
            return Ok(QrExportOutcome::PasswordRequired(Box::new(
                fetch_password_token(client, timeout).await?,
            )));
        }
        Err(error) => return Err(error).context("QR login token RPC failed"),
    };

    handle_login_token_response(client, session, sender, response, timeout).await
}

async fn handle_login_token_response<S: Session>(
    client: &Client,
    session: &S,
    sender: &SenderPoolHandle,
    response: tl::enums::auth::LoginToken,
    timeout: Option<Duration>,
) -> Result<QrExportOutcome> {
    match response {
        tl::enums::auth::LoginToken::Token(tok) => Ok(QrExportOutcome::Token {
            url: format_qr_login_url(&tok.token),
            expires_unix: i64::from(tok.expires),
        }),
        tl::enums::auth::LoginToken::MigrateTo(mig) => {
            switch_home_dc(session, sender, mig.dc_id).await;
            let import = tl::functions::auth::ImportLoginToken { token: mig.token };
            let migrated = match run_request(
                timeout,
                "QR login DC migration timed out",
                client.invoke(&import),
            )
            .await
            .context("Failed to migrate QR login token")?
            {
                Ok(resp) => resp,
                Err(error) if is_session_password_needed(&error.to_string()) => {
                    return Ok(QrExportOutcome::PasswordRequired(Box::new(
                        fetch_password_token(client, timeout).await?,
                    )));
                }
                Err(error) => return Err(error).context("QR login token migration failed"),
            };
            match migrated {
                tl::enums::auth::LoginToken::Token(tok) => Ok(QrExportOutcome::Token {
                    url: format_qr_login_url(&tok.token),
                    expires_unix: i64::from(tok.expires),
                }),
                tl::enums::auth::LoginToken::Success(success) => {
                    extract_authorized_account(success.authorization)
                }
                tl::enums::auth::LoginToken::MigrateTo(_) => {
                    bail!("Telegram requested unexpected recursive DC migration for QR login")
                }
            }
        }
        tl::enums::auth::LoginToken::Success(success) => {
            extract_authorized_account(success.authorization)
        }
    }
}

fn extract_authorized_account(
    authorization: tl::enums::auth::Authorization,
) -> Result<QrExportOutcome> {
    match authorization {
        tl::enums::auth::Authorization::Authorization(auth) => {
            let user_id = match auth.user {
                tl::enums::User::User(user) => user.id,
                tl::enums::User::Empty(user) => user.id,
            };
            Ok(QrExportOutcome::Authorized {
                account_id: AccountId(user_id.to_string()),
            })
        }
        tl::enums::auth::Authorization::SignUpRequired(_) => {
            bail!("SIGN_UP_REQUIRED")
        }
    }
}

async fn switch_home_dc<S: Session>(session: &S, sender: &SenderPoolHandle, dc_id: i32) {
    let Ok(old_dc) = session.home_dc_id() else {
        return;
    };
    if old_dc != dc_id {
        sender.disconnect_from_dc(old_dc);
        let _ = session.set_home_dc_id(dc_id).await;
    }
}

async fn fetch_password_token(client: &Client, timeout: Option<Duration>) -> Result<PasswordToken> {
    let resp = run_request(
        timeout,
        "2FA password info timed out",
        client.invoke(&tl::functions::account::GetPassword {}),
    )
    .await
    .context("Failed to request 2FA password info")??;
    let tl::enums::account::Password::Password(pw) = resp;
    Ok(PasswordToken::new(pw))
}

fn is_session_password_needed(message: &str) -> bool {
    message
        .to_ascii_lowercase()
        .contains("session_password_needed")
}

/// Request a login-setup email verification code from Telegram.
pub async fn send_verify_email_code(
    client: &Client,
    phone_number: &str,
    phone_code_hash: &str,
    email: &str,
    timeout: Option<Duration>,
) -> Result<EmailCodeSent> {
    let purpose = if !phone_number.is_empty() && !phone_code_hash.is_empty() {
        tl::enums::EmailVerifyPurpose::LoginSetup(tl::types::EmailVerifyPurposeLoginSetup {
            phone_number: phone_number.to_string(),
            phone_code_hash: phone_code_hash.to_string(),
        })
    } else {
        tl::enums::EmailVerifyPurpose::LoginChange
    };
    let response = run_request(
        timeout,
        "Email verification code request timed out",
        client.invoke(&tl::functions::account::SendVerifyEmailCode {
            purpose,
            email: email.trim().to_string(),
        }),
    )
    .await
    .context("Failed to request email verification code")??;

    let tl::enums::account::SentEmailCode::Code(sent) = response;
    Ok(EmailCodeSent {
        email_pattern: sent.email_pattern,
        length: sent.length.max(1) as usize,
    })
}

/// Verify an email code for the active login-setup or login-change flow.
pub async fn verify_email_code(
    client: &Client,
    phone_number: &str,
    phone_code_hash: &str,
    code: &str,
    timeout: Option<Duration>,
) -> Result<EmailVerifyOutcome> {
    let purpose = if !phone_number.is_empty() && !phone_code_hash.is_empty() {
        tl::enums::EmailVerifyPurpose::LoginSetup(tl::types::EmailVerifyPurposeLoginSetup {
            phone_number: phone_number.to_string(),
            phone_code_hash: phone_code_hash.to_string(),
        })
    } else {
        tl::enums::EmailVerifyPurpose::LoginChange
    };
    let response = run_request(
        timeout,
        "Email verification timed out",
        client.invoke(&tl::functions::account::VerifyEmail {
            purpose,
            verification: tl::enums::EmailVerification::Code(tl::types::EmailVerificationCode {
                code: code.trim().to_string(),
            }),
        }),
    )
    .await
    .context("Failed to verify email code")??;

    Ok(EmailVerifyOutcome {
        email: response.email(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_qr_login_url_uses_url_safe_base64_without_padding() {
        let token = [0xfb, 0xff, 0x10, 0x20, 0x30];
        let url = format_qr_login_url(&token);
        let token_part = url
            .strip_prefix("tg://login?token=")
            .expect("qr login prefix");
        assert!(!token_part.contains('='));
        assert!(!token_part.contains('+'));
        assert!(!token_part.contains('/'));
    }

    #[tokio::test]
    async fn qr_migration_switches_home_dc() {
        use grammers_client::SenderPool;
        use grammers_session::storages::MemorySession;
        use std::sync::Arc;

        let session = Arc::new(MemorySession::default());
        let pool = SenderPool::new(Arc::clone(&session), 1);
        let sender = pool.handle.thin.clone();
        assert_eq!(session.home_dc_id().unwrap(), 2);

        switch_home_dc(session.as_ref(), &sender, 4).await;
        assert_eq!(session.home_dc_id().unwrap(), 4);
        switch_home_dc(session.as_ref(), &sender, 4).await;
        assert_eq!(session.home_dc_id().unwrap(), 4);
    }
}
