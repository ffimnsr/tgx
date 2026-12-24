//! CLI `init` command wrapper over `tgx_core::config`.

pub use tgx_core::config::{load_config, render_config, write_config, AppConfig};

use anyhow::{bail, Context, Result};
use std::io::IsTerminal;
use std::io::{self, BufRead, Write};
use std::path::PathBuf;

pub fn cmd_init(config_path: PathBuf, force: bool, yes: bool) -> Result<()> {
    crate::session::ensure_parent_dir(&config_path)?;

    if config_path.exists() && !force {
        bail!(
            "Config file '{}' already exists. Re-run with --force to overwrite it.",
            config_path.display()
        );
    }

    if config_path.exists() && force && !yes {
        confirm_action(format!(
            "Overwrite existing config at '{}'?",
            config_path.display()
        ))?;
    }

    let api_id = prompt("Telegram API ID: ")?;
    let api_id = api_id
        .parse::<i32>()
        .context("Telegram API ID must be a valid integer")?;

    let api_hash = prompt("Telegram API hash: ")?;
    if api_hash.is_empty() {
        bail!("Telegram API hash cannot be empty");
    }

    let config = AppConfig {
        telegram_api_id: api_id,
        telegram_api_hash: api_hash,
    };
    write_config(&config_path, &config)?;

    println!("Wrote config to '{}'.", config_path.display());
    Ok(())
}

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
        bail!("Confirmation required. Re-run with `--yes` in non-interactive mode.");
    }

    let answer = prompt(&format!("{} [y/N]: ", message))?;
    if matches!(answer.to_ascii_lowercase().as_str(), "y" | "yes") {
        return Ok(());
    }

    bail!("Aborted by user.");
}
