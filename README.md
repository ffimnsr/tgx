# tgx (Telegram Web Downloader)

`tgx` is a Rust CLI for downloading Telegram media through MTProto.

It signs in as your normal Telegram account and can download media from chats, channels, and groups your account can already access. It does not bypass Telegram permissions or restrictions.

## What It Does

- Downloads media from Telegram message links
- Supports public links like `https://t.me/channel/123`
- Supports private/supergroup links like `https://t.me/c/1234567890/123`
- Supports direct targeting with `--peer` and `--msg`
- Supports batch downloads from text, CSV, or JSONL input via `--file` or stdin
- Supports resumable partial downloads with `--resume`
- Supports collision policies with `--skip-existing`, `--overwrite`, and `--resume`
- Supports retry/backoff for transient network failures
- Supports configurable request, per-item, and batch timeouts
- Supports adaptive pacing after flood-wait/rate-limit responses
- Supports concurrent batch jobs with `--jobs`
- Supports checkpoint manifests for large batch runs
- Supports manifest export/import for checkpoints and batch results
- Supports grouped-message and album downloads
- Supports optional reply/comment-thread media downloads with `--include-comments`
- Desktop app shows channel post comment counts and opens the linked comment thread with media previews, paging, and media viewing/download
- Desktop composer respects Telegram posting permissions: broadcast channels are read-only unless the account can post, and groups honor membership and send restrictions
- Supports media selection with `--media-variant`
- Supports templated filenames and output subdirectories
- Supports metadata, caption, and hashing sidecars for downloaded files
- Supports `--print-path-only` for scripting-friendly download output
- Supports `--keep-partial` to preserve `.part` files after failed or timed-out downloads
- Supports cached peer/message metadata lookups for faster repeated batch downloads
- Supports optional parallel chunk downloads for large files with `--parallel-chunks`
- Supports structured JSON logs with `--log-file`
- Supports per-item success and failure hooks for automation
- Supports JSONL archives for downloaded item metadata
- Supports shell completion generation for Bash, Zsh, Fish, and PowerShell
- Emits stable schema-tagged JSON envelopes for scripting
- Exposes reusable logic as a `tgx` library crate
- Shows transfer throughput, retry count, and backoff state in progress output
- Supports stale session-lock expiry and manual recovery with `--force-unlock`
- Supports metadata inspection without downloading via `inspect`
- Supports diagnostics via `doctor`
- Stores your login session locally so you only need to sign in once
- Loads Telegram API credentials from `.env` automatically

## Quick Start

```bash
git clone https://github.com/ffimnsr/tgx
cd tgx
cargo build --release

cp .env.example .env
# edit .env and fill in your Telegram API credentials

./target/release/tgx login
./target/release/tgx download https://t.me/channelname/123
./target/release/tgx download --include-comments https://t.me/channelname/123

# Desktop app (iced UI shell)
cargo run -p tgx-desktop --bin tgx-desktop
```

## Requirements

- A Telegram account
- Telegram API credentials from <https://my.telegram.org/apps>
- Rust 1.70+ if building from source

## Workspace Layout

`tgx` is a Cargo workspace; the CLI package lives in `crates/tgx-cli` and
builds the `tgx` binary with the `tgx` compatibility library crate.

| Path | Purpose |
|------|---------|
| `crates/tgx-cli` | `tgx-cli` CLI (binary `tgx`, library `tgx`) and compatibility library surface |
| `crates/tgx-core` | Shared config, session paths/lock, link parsing, auth/client lifecycle, errors, retry/pacing/timeouts, model types, command/event API, raw TL boundary |
| `crates/tgx-store` | SQLite persistence (WAL), migrations, account/chat/message/draft/download/media repositories, single-writer actor, settings, cache cleanup, recovery, maintenance, passcode hooks |
| `crates/tgx-runtime` | Per-account runtime actor, command/event channels, grammers + fake backends, update ingestion/gap reconciliation, reconnect/flood/auth handling, account manager |
| `crates/tgx-desktop` | `tgx-desktop` iced application shell plus headless boot/auth/main-shell state machines, validation, Fluent message keys/fallback catalog, view models, accessibility model, and virtualized-list widget prototype |

Build and validate from the workspace root:

```bash
cargo build --release
cargo build -p tgx-desktop --bin tgx-desktop
cargo test --quiet --workspace
cargo check --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
```

See [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md), [`docs/adr/0004-store-sqlite.md`](docs/adr/0004-store-sqlite.md),
and [`docs/DEPENDENCIES.md`](docs/DEPENDENCIES.md) for module ownership, store
design, and the dependency/license/audit baseline. Existing CLI behavior, config
paths, session files, and JSON output are unchanged.

Additional docs:

- [`docs/DEVELOPER.md`](docs/DEVELOPER.md) — build, test, workspace map
- [`docs/TROUBLESHOOTING.md`](docs/TROUBLESHOOTING.md) — login, download, desktop, build issues
- [`docs/PATHS.md`](docs/PATHS.md) — config/data/cache/session paths and migration
- [`docs/RELEASE.md`](docs/RELEASE.md) and [`docs/RELEASE_CHECKLIST.md`](docs/RELEASE_CHECKLIST.md) — release process and checks
- [`docs/phase-10/security-audit.md`](docs/phase-10/security-audit.md) — threat model, hardening, residuals
- [`CHANGELOG.md`](CHANGELOG.md)

## Installation

Build a release binary:

```bash
cargo build --release
```

The compiled binary will be available at:

```bash
./target/release/tgx
```

Optional global install:

```bash
cargo install --path crates/tgx-cli --locked
```

`--locked` is currently required because the `grammers` dependency chain resolves
through a yanked `glass_pumpkin` release during fresh dependency resolution.
This repository's checked-in `Cargo.lock` still installs correctly.

### Upgrading from `tw-dl`

`tgx` is a rename of `tw-dl`, including the binary name, default state
directory, and hook environment variables. Existing installations keep files in
the old directory until they migrate them manually:

```bash
# Linux/macOS
mv ~/.config/tw-dl ~/.config/tgx

# Windows (PowerShell)
Move-Item "$env:APPDATA\tw-dl" "$env:APPDATA\tgx"
```

Moving the directory carries over `config.toml`, the authenticated `session` database,
and any adjacent lock file. If `--session-path` was used with a custom location, no
change is needed for that file.

Hooks must replace the old `TW_DL_*` variables with `TGX_COMMAND`, `TGX_EVENT`,
`TGX_SCHEMA_VERSION`, and `TGX_EVENT_JSON`.

## Configuration

### 1. Get Telegram API Credentials

Go to <https://my.telegram.org/apps> and create an application. Telegram will give you:

- `api_id`
- `api_hash`

Treat these like secrets.

### 2. Create a `.env` File

`tgx` loads `.env` automatically with `dotenvy`.

```env
TELEGRAM_API_ID=12345678
TELEGRAM_API_HASH=abcdef1234567890abcdef1234567890
```

You can start from the included example:

```bash
cp .env.example .env
```

Shell environment variables also work and take precedence over `.env` values if both are set.

Linux/macOS:

```bash
export TELEGRAM_API_ID=12345678
export TELEGRAM_API_HASH=abcdef1234567890abcdef1234567890
```

Windows PowerShell:

```powershell
$env:TELEGRAM_API_ID="12345678"
$env:TELEGRAM_API_HASH="abcdef1234567890abcdef1234567890"
```

## First Login

Authenticate once and `tgx` will save your session locally.

```bash
tgx login
```

You will be prompted for:

1. Your phone number in international format
2. The login code sent by Telegram
3. Your 2FA password, if enabled

Example:

```bash
$ tgx login
Phone number (international format, e.g. +15550001234): +15550001234
Enter the code you received: 12345
Signed in as Alice (id: 123456789)
Session saved to '/Users/alice/.config/tgx/session'.
```

## Command Overview

Top-level help:

```text
Usage: tgx [OPTIONS] <COMMAND>
```

Commands:

- `init` - create `~/.config/tgx/config.toml` interactively
- `login` - authenticate and save a session
- `logout` - remove the saved session
- `session repair` - refresh cached per-datacenter session keys (no re-login needed)
- `whoami` - print the authenticated user as JSON
- `list-chats` - list accessible chats as JSON
- `resolve` - resolve a link, username, or numeric id as JSON
- `download` - download media from one or more Telegram messages
- `inspect` - inspect a message and print metadata as JSON
- `doctor` - validate config, session, and authorization state
- `completions` - generate shell completion scripts
- `manifest` - import or export checkpoint and manifest files

Global options:

- `--session-path <FILE>`: use a custom session file
- `--yes`: assume yes for confirmation prompts
- `--force-unlock`: remove an existing session lock before opening the session
- `--stale-lock-age-secs <SECS>`: treat session locks older than this as stale
- `--log-file <FILE>`: append structured JSON logs to this file
- `--json`: emit machine-readable JSON output
- `--human`: emit human-readable output
- `--quiet`: reduce non-essential stderr output
- `--no-progress`: disable progress bars during downloads
- `-h, --help`: show help
- `-V, --version`: show version

## Commands

### `init`

Create `~/.config/tgx/config.toml` interactively.

```bash
tgx init
```

Options:

- `--force`: overwrite an existing config file
- `--yes`: skip overwrite confirmation when `--force` is used

Examples:

```bash
tgx init
tgx init --force
```

### `login`

Authenticate interactively and save your session.

```bash
tgx login
```

Options:

- `--session-path <FILE>`: path to the session file
- `--yes`: skip session removal confirmation

Examples:

```bash
tgx login
tgx --session-path ~/.config/tgx/work.session login
```

### `logout`

Remove the saved Telegram session file.

```bash
tgx logout
```

Options:

- `--session-path <FILE>`: path to the session file

### `session repair`

Drop cached per-datacenter auth keys so `tgx` re-exports them on the next
media request. The account authorization is kept intact, so no login code is
required.

```bash
tgx session repair
tgx --json session repair
```

Use this when downloads fail with `401: SESSION_REVOKED` after Telegram revoked
a session, while `tgx whoami` still works.

Options:

- `--session-path <FILE>`: path to the session file
- `--json`: emit the repair result as JSON

### `whoami`

Print the currently authenticated user as JSON.

```bash
tgx whoami
```

Options:

- `--session-path <FILE>`: path to the session file

Example output:

```json
{
  "first_name": "Alice",
  "id": 123456789,
  "last_name": null,
  "phone": "+15550001234",
  "username": "alice"
}
```

### `download`

Download media from a Telegram message.

```bash
tgx download [OPTIONS] [LINK]
```

Arguments:

- `[LINK]`: Telegram message link such as `https://t.me/...` or `https://t.me/c/...`

Options:

- `--peer <USERNAME_OR_ID>`: peer username or numeric channel ID
- `--msg <ID>`: message ID used together with `--peer`
- `-f, --file <FILE>`: file containing one Telegram link per line for batch download
- `-o, --out <DIR>`: output directory
- `--skip-existing`: skip downloads if the final output file already exists
- `--overwrite`: overwrite existing output files or partial files
- `--resume`: resume from an existing `.part` file when possible
- `--retries <N>`: retry transient failures up to `N` times
- `--retry-delay-ms <MS>`: initial retry delay in milliseconds
- `--max-retry-delay-ms <MS>`: maximum retry delay in milliseconds
- `--jobs <N>`: number of concurrent jobs in batch mode
- `--input-format <auto|text|csv|jsonl>`: batch input format for `--file` or stdin
- `--continue-on-error`: continue scheduling remaining batch items after failures
- `--fail-fast`: stop scheduling new batch items after the first failure
- `--max-failures <N>`: stop scheduling new batch items after `N` failures
- `--from-line <N>`: start processing at this 1-based input line number
- `--to-line <N>`: stop processing after this 1-based input line number
- `--checkpoint <FILE>`: JSONL checkpoint manifest for batch mode
- `--dry-run`: preview what would be downloaded without writing files
- `--retry-from <FILE>`: replay only failed links from a previous manifest/checkpoint
- `--success-hook <COMMAND>`: run a shell command after each successful item
- `--failure-hook <COMMAND>`: run a shell command after each failed item
- `--archive <FILE>`: append processed item metadata to a JSONL archive
- `--media-variant <auto|largest-photo|original-document>`: choose which Telegram media variant to download when supported
- `--name-template <TEMPLATE>`: customize output names, for example `{chat}_{msg_id}_{filename}`
- `--output-layout <flat|chat|date|media-type>`: place downloads into layout-specific subdirectories
- `--suffix-existing`: keep existing files and choose a suffixed destination name
- `--metadata-sidecar`: write a JSON metadata sidecar next to each downloaded file
- `--caption-sidecar <txt|json>`: write caption text to a sidecar file when present
- `--hash`: compute a SHA-256 digest for each completed download
- `--redownload-on-mismatch`: retry from scratch if the final file size does not match Telegram's reported size
- `--print-path-only`: print only resolved output path(s) for successful or planned items
- `--parallel-chunks <N>`: number of parallel chunk workers for large-file downloads
- `--keep-partial`: keep `.part` files after download errors or timeouts
- `--request-timeout-ms <MS>`: timeout for individual network requests
- `--item-timeout-ms <MS>`: timeout for a single download item
- `--batch-timeout-ms <MS>`: timeout for the entire batch run
- `--session-path <FILE>`: path to the session file
- `--yes`: reserved for future confirmation flows and non-interactive usage

Notes:

- `--file` conflicts with `LINK`, `--peer`, and `--msg`
- `--retry-from` conflicts with `LINK`, `--peer`, `--msg`, and `--file`
- default output directory is `./downloads`
- `--skip-existing`, `--overwrite`, `--resume`, and `--suffix-existing` are mutually exclusive
- `--checkpoint` is valid with `--file`, stdin batch input, and `--retry-from`
- `--continue-on-error` is the default batch behavior; `--fail-fast` makes the stop condition explicit
- `--from-line` and `--to-line` apply to physical input lines and are valid with `--file` or stdin batch input
- `--file -` or piping to `tgx download` reads batch input from stdin
- hooks receive JSON in `TGX_EVENT_JSON` and on stdin, with `TGX_COMMAND`, `TGX_EVENT`, and `TGX_SCHEMA_VERSION` also set
- `--archive` writes one JSONL record per processed item using the same stable schema version as stdout
- grouped Telegram messages and albums are downloaded as multiple output items when media is available
- `--name-template` supports `{chat}`, `{chat_id}`, `{msg_id}`, `{filename}`, `{media_type}`, and `{date}`
- `--output-layout chat` uses a chat-derived directory name; `date` uses `YYYY-MM-DD`; `media-type` uses values such as `photo` or `document`
- `--metadata-sidecar` writes a `.json` file with message, chat, sender, caption, mime type, and source-link metadata
- `--caption-sidecar txt` writes `<filename>.txt`; `--caption-sidecar json` writes `<filename>.caption.json`
- `--hash` adds a SHA-256 digest to the output payload after the file is written
- size verification runs after download; `--redownload-on-mismatch` retries once from scratch on a truncated or mismatched file
- `--print-path-only` suppresses structured stdout and prints only file paths, one per line
- `--parallel-chunks` is most useful for large fresh downloads; resumed partial files continue with the sequential resume path
- `--keep-partial` is useful with `--item-timeout-ms` or aggressive retry settings when you want to inspect or resume partial results later
- bare numeric `--peer` values are accepted but less safe than full Telegram links or `@username` targets

### `list-chats`

List accessible chats, groups, channels, and their latest message summary as JSON.

```bash
tgx list-chats
```

### `resolve`

Resolve a Telegram message link, username, or numeric chat id and print what `tgx` can infer about it.

```bash
tgx resolve https://t.me/mychannel/42
tgx resolve mychannel
tgx resolve @mychannel
tgx resolve 1234567890
```

### `inspect`

Inspect a Telegram message and print metadata as JSON without downloading media.

```bash
tgx inspect [OPTIONS] [LINK]
```

Arguments:

- `[LINK]`: Telegram message link such as `https://t.me/...` or `https://t.me/c/...`

Options:

- `--peer <USERNAME_OR_ID>`: peer username or numeric channel ID
- `--msg <ID>`: message ID used together with `--peer`
- `--session-path <FILE>`: path to the session file

### `doctor`

Validate local configuration, session state, and whether the saved session is authorized.

```bash
tgx doctor
```

Options:

- `--session-path <FILE>`: path to the session file

### `completions`

Generate shell completion scripts.

```bash
tgx completions bash
tgx completions zsh
tgx completions fish
tgx completions powershell
```

### `manifest`

Import or export checkpoint and manifest files.

```bash
tgx manifest export --input ./links.checkpoint.jsonl --output ./links.checkpoint.json
tgx manifest import --input ./links.checkpoint.json --output ./links.imported.jsonl
```

## Download Examples

Download from a public channel:

```bash
tgx download https://t.me/mychannel/42
```

Download from a private channel or supergroup:

```bash
tgx download https://t.me/c/1234567890/10
```

Download using a username and message ID:

```bash
tgx download --peer mychannel --msg 42
```

Download using a numeric channel ID:

```bash
tgx download --peer 1234567890 --msg 42
```

Use a profile-like named session for work vs personal accounts:

```bash
tgx --session-path ~/.config/tgx/work.session login
tgx --session-path ~/.config/tgx/work.session download https://t.me/mychannel/42
```

Download to a specific directory:

```bash
tgx download https://t.me/mychannel/42 --out ./media
```

Batch download from a file:

```bash
tgx download --file links.txt --out ./media
```

Batch download with retries, concurrency, and a checkpoint manifest:

```bash
tgx download \
  --file links.txt \
  --out ./media \
  --jobs 4 \
  --parallel-chunks 4 \
  --resume \
  --retries 5 \
  --retry-delay-ms 1000 \
  --max-retry-delay-ms 30000 \
  --checkpoint ./links.checkpoint.jsonl
```

Batch download with explicit timeouts and preserved partials:

```bash
tgx download \
  --file links.txt \
  --jobs 4 \
  --resume \
  --keep-partial \
  --request-timeout-ms 15000 \
  --item-timeout-ms 300000 \
  --batch-timeout-ms 7200000
```

Batch download with structured logs, hooks, and an archive:

```bash
tgx download \
  --file links.txt \
  --log-file ./tgx.log.jsonl \
  --archive ./downloads.archive.jsonl \
  --success-hook 'jq -r .data.file >/dev/null' \
  --failure-hook 'cat >/dev/stderr'
```

Batch download with fail-fast behavior and a failure cap:

```bash
tgx download \
  --file links.txt \
  --jobs 4 \
  --fail-fast \
  --max-failures 1
```

Process only a slice of a large batch file:

```bash
tgx download --file links.txt --from-line 1001 --to-line 1500 --resume
```

Read batch input from stdin:

```bash
cat links.txt | tgx download --resume --jobs 4
cat links.csv | tgx download --input-format csv --checkpoint ./stdin.checkpoint.jsonl
```

Skip existing completed files:

```bash
tgx download --file links.txt --skip-existing
```

Overwrite existing outputs:

```bash
tgx download https://t.me/mychannel/42 --overwrite
```

Resume an interrupted download:

```bash
tgx download https://t.me/mychannel/42 --resume
```

Preview what would happen without downloading:

```bash
tgx download https://t.me/mychannel/42 --dry-run
tgx download --file links.txt --dry-run --jobs 4
```

Replay only failed links from a previous manifest:

```bash
tgx download --retry-from ./links.checkpoint.jsonl --resume --jobs 4 --parallel-chunks 4
```

Use a dedicated checkpoint file for a private-link batch:

```bash
tgx download \
  --file private-links.txt \
  --checkpoint ./private-links.checkpoint.jsonl \
  --resume \
  --retries 5
```

Use parallel chunk downloading for large files:

```bash
tgx download https://t.me/mychannel/42 --parallel-chunks 4
```

Example `links.txt`:

```text
# one Telegram link per line
https://t.me/channelname/101
https://t.me/channelname/102
https://t.me/c/1234567890/15
```

Example `links.csv`:

```csv
link,label
https://t.me/channelname/101,first
https://t.me/channelname/102,second
```

Example `links.jsonl`:

```jsonl
"https://t.me/channelname/101"
{"link":"https://t.me/channelname/102"}
```

Use a custom session:

```bash
tgx --session-path ~/.config/tgx/work.session download https://t.me/channel/123
```

Recover from a stale session lock:

```bash
tgx --force-unlock whoami
tgx --stale-lock-age-secs 300 doctor
```

Inspect a message without downloading:

```bash
tgx inspect https://t.me/mychannel/42
tgx inspect --peer mychannel --msg 42
```

Run diagnostics:

```bash
tgx doctor
```

Skip confirmation prompts in automation:

```bash
tgx --yes init --force
tgx --yes logout
```

List accessible chats:

```bash
tgx list-chats
```

Resolve a link or peer input:

```bash
tgx resolve https://t.me/mychannel/42
tgx resolve @mychannel
tgx resolve 1234567890
```

## Supported Media

`tgx` downloads media Telegram exposes as downloadable documents or photos, including common:

- videos
- audio files
- documents
- archives
- photos

If a message has no downloadable media, the command will fail with a clear error.

## Progress and Output

During downloads, progress is shown on stderr.

The progress display includes:

- transfer throughput
- message id of the item being downloaded
- ETA for sized downloads
- total retry count
- current backoff delay when a retry is pending
- whether parallel chunk mode is enabled

Successful downloads print JSON to stdout, for example:

```json
{
  "command": "download",
  "data": {
    "canonical_source_link": "https://t.me/mychannel/42",
    "file": "downloads/video.mp4",
    "filename": "video.mp4",
    "message_id": 42,
    "mime_type": "video/mp4",
    "peer_id": -1001234567890,
    "resumed": false,
    "size": 104857600,
    "status": "downloaded"
  },
  "schema_version": 1
}
```

This makes the tool easy to use both interactively and from scripts.

Batch runs also print one JSON object per processed item to stdout and append progress records to the checkpoint JSONL file when `--file` is used.
Dry runs also print JSON, but with `"status": "planned"` and a collision preview instead of downloading files.
Structured logs and archives are written as JSONL with the same schema version so automation can reuse one parser across stdout, logs, and archive files.

Stable JSON envelope:

- `schema_version`: current machine-readable schema version
- `command`: logical command or event producer such as `download` or `inspect`
- `data`: command-specific payload

For scripting, `tgx` now returns different non-zero exit codes for common failure classes:

- `1`: general runtime failure
- `2`: usage/input error
- `3`: auth/session failure
- `4`: access/permission failure
- `5`: file collision or local output-state failure

`inspect` prints message metadata as JSON, for example:

```json
{
  "command": "inspect",
  "data": {
    "canonical_source_link": "https://t.me/mychannel/42",
    "date": "2026-04-16T08:54:31+00:00",
    "has_media": true,
    "id": 42,
    "media": {
      "filename": "video.mp4",
      "id": 1234567890123456789,
      "mime_type": "video/mp4",
      "size": 104857600,
      "type": "document"
    },
    "peer": {
      "id": -1001234567890,
      "name": "My Channel",
      "type": "channel",
      "username": "mychannel",
      "usernames": [
        "mychannel"
      ]
    },
    "peer_id": -1001234567890,
    "sender": null,
    "text": "Episode 42"
  },
  "schema_version": 1
}
```

## Session Storage

Session files are stored as SQLite databases.

Default session locations:

- Linux/macOS: `~/.config/tgx/session`
- Windows: `%APPDATA%\tgx\session`

Security notes:

- session files authenticate your Telegram account
- do not commit them to version control
- do not share them
- restrict file permissions where possible

To sign out, delete the session file and log in again later if needed.
You can also run:

```bash
tgx logout
```

## Finding Telegram Message Links

For public channels and groups:

1. Open the message in Telegram
2. Open the message menu
3. Copy the message link

Example format:

```text
https://t.me/channelname/123
```

For private channels or supergroups, the format usually looks like:

```text
https://t.me/c/1234567890/123
```

## Troubleshooting

### `TELEGRAM_API_ID environment variable is not set`

Create a `.env` file or export the variable in your shell.

### `Not logged in. Run tgx login first.`

Run:

```bash
tgx login
```

### `SESSION_REVOKED` (401)

Telegram invalidated the session, for example after logging out on another
device or after contacting support. The account authorization may still work on
the home datacenter while the cached per-datacenter media keys are dead, so
`tgx whoami` succeeds but downloads fail.

Repair the cached keys without signing in again:

```bash
tgx session repair
```

If the account session itself is no longer authorized, `session repair` tells
you to run `tgx login`.

### `FILE_REFERENCE_EXPIRED` (400)

Telegram's per-file references expire, which can happen during long transfers.
`tgx` automatically re-fetches the message with a fresh reference and resumes
from the `.part` file, up to 5 times per item. If it still fails, rerun the same
command with `--resume` to continue from the partial download.

### `Username '...' not found`

- check the username
- make sure the chat exists
- make sure your account can access it
- use a numeric channel ID if the chat is private

### `Could not find a chat with id=... in your dialogs`

Your account likely has not joined that chat, or the numeric ID is wrong.
Prefer a full Telegram message link or `@username` when possible, because bare numeric peer ids are easier to misuse.

### `This message does not contain downloadable media`

The target message exists, but it does not have downloadable photo/document media attached.

### Access denied / not a member of this channel

If the error mentions a private channel, admin requirement, invite request, or access denial, the account you logged in with cannot currently access that chat or message. Join the chat first or switch to an account that already has access.

### `Temporary download file '...' already exists`

The previous download was interrupted. Re-run with `--resume` to continue from the `.part` file, or `--overwrite` to discard it and restart.

### Batch download stopped partway through

If you used `--file`, re-run the same command with the same checkpoint file. Completed items recorded as `"downloaded"` in the checkpoint manifest will be skipped automatically.

### Session lock exists

If `doctor` reports that the session lock file exists, make sure another `tgx` process is not still running. If it is stale, remove the `.lock` file next to the session file.

## Roadmap

Planned feature work is tracked in [ISSUES.md](ISSUES.md).

## License

MIT. See [LICENSE](LICENSE).
