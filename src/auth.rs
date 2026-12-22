//! CLI auth commands backed by `tgx_core::auth`.

pub use tgx_core::auth::{build_client, discard_stale_dc_auth_keys, AppClient, SessionOptions};

use anyhow::{Context, Result};
use grammers_client::SignInError;
use std::io::IsTerminal;
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};

/// Interactive `login` command.
///
/// Prompts for phone number and the SMS/app code, handles optional 2FA, and
/// saves the session.
pub async fn cmd_login(
    api_id: i32,
    api_hash: &str,
    session_path: PathBuf,
    session_options: SessionOptions,
) -> Result<()> {
    let client = build_client(api_id, &session_path, session_options).await?;

    if client.is_authorized().await? {
        println!("Already logged in. Use `tgx whoami` to see current user.");
        report_discarded_dc_auth_keys(&client).await;
        return Ok(());
    }

    let phone = prompt("Phone number (international format, e.g. +15550001234): ")?;
    let login_token = client
        .request_login_code(&phone, api_hash)
        .await
        .context("Failed to request login code")?;

    let code = prompt("Enter the code you received: ")?;

    match client.sign_in(&login_token, &code).await {
        Ok(user) => {
            println!("Signed in as {} (id: {})", display_name(&user), user.id());
        }
        Err(SignInError::PasswordRequired(password_token)) => {
            let hint = password_token.hint().unwrap_or("none");
            let password = rpassword::prompt_password(format!(
                "Two-factor authentication password (hint: {}): ",
                hint
            ))
            .context("Failed to read password")?;
            client
                .check_password(password_token, password.trim())
                .await
                .context("Two-factor authentication failed")?;
            println!("Signed in successfully with 2FA.");
        }
        Err(e) => {
            return Err(e).context("Sign-in failed");
        }
    }

    report_discarded_dc_auth_keys(&client).await;
    println!("Session saved to '{}'.", session_path.display());
    Ok(())
}

async fn report_discarded_dc_auth_keys(client: &AppClient) {
    let cleared = discard_stale_dc_auth_keys(client.session().as_ref()).await;
    if cleared > 0 {
        println!(
            "Cleared {} cached datacenter session key(s); they will be re-exported on next use.",
            cleared
        );
    }
}

/// `whoami` command – prints the currently logged-in user's details as JSON.
pub async fn cmd_whoami(
    api_id: i32,
    session_path: PathBuf,
    session_options: SessionOptions,
) -> Result<()> {
    let client = build_client(api_id, &session_path, session_options).await?;

    if !client.is_authorized().await? {
        anyhow::bail!("Not logged in. Run `tgx login` first.");
    }

    let me = client
        .get_me()
        .await
        .context("Failed to fetch current user")?;

    let output = crate::output::command_output(
        "whoami",
        serde_json::json!({
            "id": me.id().bot_api_dialog_id(),
            "username": me.username(),
            "first_name": me.first_name(),
            "last_name": me.last_name(),
            "phone": me.phone(),
        }),
    );

    crate::output::write_command_output("whoami", output["data"].clone())?;
    Ok(())
}

/// `session repair` command – drop cached per-datacenter auth keys while keeping
/// the account authorization intact.
///
/// Useful after Telegram revokes the sessions: the home datacenter may still be
/// authorized while keys cached for media datacenters are dead.
pub async fn cmd_session_repair(
    api_id: i32,
    session_path: PathBuf,
    session_options: SessionOptions,
) -> Result<()> {
    if !session_path.exists() {
        anyhow::bail!(
            "No session found at '{}'. Run `tgx login` first.",
            session_path.display()
        );
    }

    let client = build_client(api_id, &session_path, session_options).await?;

    if !client.is_authorized().await? {
        anyhow::bail!(
            "Session at '{}' is not authorized. Run `tgx login` first.",
            session_path.display()
        );
    }

    let cleared = discard_stale_dc_auth_keys(client.session().as_ref()).await;
    crate::output::write_command_output(
        "session-repair",
        serde_json::json!({
            "authorized": true,
            "cleared_dc_keys": cleared,
            "session_path": session_path.display().to_string(),
        }),
    )?;

    Ok(())
}

pub fn cmd_logout(session_path: &Path, yes: bool) -> Result<()> {
    if (session_path.exists() || session_path.with_extension("lock").exists()) && !yes {
        confirm_action(format!(
            "Remove the saved Telegram session at '{}'?",
            session_path.display()
        ))?;
    }

    if crate::session::clear_session(session_path)? {
        println!("Cleared session at '{}'.", session_path.display());
    } else {
        println!("No session found at '{}'.", session_path.display());
    }

    Ok(())
}

// ── helpers ──────────────────────────────────────────────────────────────────

fn prompt(message: &str) -> Result<String> {
    let stdout = io::stdout();
    let mut handle = stdout.lock();
    write!(handle, "{}", message)?;
    handle.flush()?;

    let stdin = io::stdin();
    let mut line = String::new();
    stdin
        .lock()
        .read_line(&mut line)
        .context("Failed to read input")?;
    Ok(line.trim().to_string())
}

fn confirm_action(message: String) -> Result<()> {
    if !std::io::stdin().is_terminal() {
        anyhow::bail!("Confirmation required. Re-run with `--yes` in non-interactive mode.");
    }

    let answer = prompt(&format!("{} [y/N]: ", message))?;
    if matches!(answer.to_ascii_lowercase().as_str(), "y" | "yes") {
        return Ok(());
    }

    anyhow::bail!("Aborted by user.");
}

fn display_name(user: &grammers_client::peer::User) -> String {
    let first = user.first_name().unwrap_or("");
    let last = user.last_name().unwrap_or("");
    match (first.is_empty(), last.is_empty()) {
        (false, false) => format!("{} {}", first, last),
        (false, true) => first.to_string(),
        (true, false) => last.to_string(),
        (true, true) => user
            .username()
            .map(|u| format!("@{}", u))
            .unwrap_or_else(|| format!("id:{}", user.id().bot_api_dialog_id().unwrap_or_default())),
    }
}
