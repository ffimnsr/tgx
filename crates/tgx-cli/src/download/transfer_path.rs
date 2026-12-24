// ── output-path resolution ─────────────────────────────────────────────────────

use anyhow::{Context, Result};
use grammers_client::media::{Document, Media};
use grammers_client::message::Message;
use std::path::{Path, PathBuf};
use tokio::fs;

use super::describe::{canonical_source_link, describe_message};
use super::transfer::{DownloadSource, ResolvedDownloadTarget, SingleDownloadRequest};
use super::types::{CollisionPolicy, MediaVariant, OutputLayout};
#[cfg(test)]
pub(crate) use tgx_core::filename::is_windows_reserved_name;
pub(crate) use tgx_core::filename::{
    mime_to_ext, partial_download_path, safe_output_path, sanitize_filename,
};

pub(crate) async fn resolve_download_target(
    request: &SingleDownloadRequest,
    message: &Message,
) -> Result<Option<(ResolvedDownloadTarget, DownloadSource)>> {
    let Some(source) = resolve_download_source(message, request.media_variant) else {
        return Ok(None);
    };
    let (out_path, filename) = resolve_target_path(request, message, &source).await?;
    let mime_type = source.mime_type();
    let media_type = source.media_type().to_string();
    let expected_size = source.expected_size();
    let canonical_link = canonical_source_link(message);

    Ok(Some((
        ResolvedDownloadTarget {
            out_path,
            filename,
            media_type,
            mime_type,
            expected_size,
            canonical_source_link: canonical_link,
            grouped_id: message.grouped_id(),
            caption: message.text().to_string(),
            metadata: describe_message(message),
        },
        source,
    )))
}

fn resolve_download_source(
    message: &Message,
    media_variant: MediaVariant,
) -> Option<DownloadSource> {
    match message.media()? {
        Media::Document(doc) => {
            if matches!(media_variant, MediaVariant::LargestPhoto) {
                None
            } else {
                Some(DownloadSource::Document(doc.clone()))
            }
        }
        Media::Photo(photo) => {
            if matches!(media_variant, MediaVariant::OriginalDocument) {
                None
            } else {
                Some(DownloadSource::Photo(photo.clone()))
            }
        }
        _ => None,
    }
}

async fn resolve_target_path(
    request: &SingleDownloadRequest,
    message: &Message,
    source: &DownloadSource,
) -> Result<(PathBuf, String)> {
    let media_type = source.media_type();
    let base_dir =
        output_dir_for_layout(&request.out_dir, request.output_layout, message, media_type);
    fs::create_dir_all(&base_dir)
        .await
        .with_context(|| format!("Failed to create output directory '{}'", base_dir.display()))?;

    let base_filename = choose_filename_for_source(source, message);
    let rendered = render_name_template(
        request.name_template.as_deref(),
        &base_filename,
        message,
        media_type,
    );
    let filename = sanitize_filename(&rendered);
    let out_path = safe_output_path(&base_dir, &filename).map_err(anyhow::Error::msg)?;
    if matches!(request.collision, CollisionPolicy::SuffixExisting) {
        let suffixed = choose_suffix_output_path(&out_path).await?;
        return Ok((
            suffixed.clone(),
            suffixed
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or(&filename)
                .to_string(),
        ));
    }

    Ok((out_path, filename))
}

pub(crate) async fn choose_suffix_output_path(base_path: &Path) -> Result<PathBuf> {
    tgx_core::filename::choose_suffix_output_path(base_path, |path| path.exists())
        .map_err(anyhow::Error::msg)
}

fn output_dir_for_layout(
    base: &Path,
    layout: OutputLayout,
    message: &Message,
    media_type: &str,
) -> PathBuf {
    match layout {
        OutputLayout::Flat => base.to_path_buf(),
        OutputLayout::Chat => base.join(sanitize_filename(&peer_label(message))),
        OutputLayout::Date => base.join(message_date_slug(message)),
        OutputLayout::MediaType => base.join(media_type),
    }
}

fn render_name_template(
    template: Option<&str>,
    base_filename: &str,
    message: &Message,
    media_type: &str,
) -> String {
    let Some(template) = template else {
        return base_filename.to_string();
    };
    let rendered = template
        .replace("{chat}", &peer_label(message))
        .replace(
            "{chat_id}",
            &message
                .peer_id()
                .bot_api_dialog_id()
                .unwrap_or_default()
                .to_string(),
        )
        .replace("{msg_id}", &message.id().to_string())
        .replace("{filename}", base_filename)
        .replace("{media_type}", media_type)
        .replace("{date}", &message_date_slug(message));

    if Path::new(&rendered).extension().is_none() {
        if let Some(ext) = Path::new(base_filename)
            .extension()
            .and_then(|ext| ext.to_str())
        {
            return format!("{}.{}", rendered, ext);
        }
    }

    rendered
}

fn choose_filename_for_source(source: &DownloadSource, message: &Message) -> String {
    match source {
        DownloadSource::Document(doc) => choose_filename_document(doc, message),
        DownloadSource::Photo(_) => format!(
            "photo_{}_{}.jpg",
            message.peer_id().bot_api_dialog_id().unwrap_or_default(),
            message.id()
        ),
    }
}

fn choose_filename_document(doc: &Document, message: &Message) -> String {
    if let Some(name) = doc.name() {
        if !name.is_empty() {
            return sanitize_filename(name);
        }
    }

    let ext = mime_to_ext(doc.mime_type().unwrap_or(""));
    format!(
        "file_{}_{}{}",
        message.peer_id().bot_api_dialog_id().unwrap_or_default(),
        message.id(),
        ext
    )
}

fn peer_label(message: &Message) -> String {
    message
        .peer()
        .and_then(|peer| peer.username().map(ToOwned::to_owned))
        .or_else(|| {
            message
                .peer()
                .and_then(|peer| peer.name().map(sanitize_filename))
        })
        .unwrap_or_else(|| {
            message
                .peer_id()
                .bot_api_dialog_id()
                .unwrap_or_default()
                .to_string()
        })
}

fn message_date_slug(message: &Message) -> String {
    message.date().strftime("%Y-%m-%d").to_string()
}

// ── collision detection ────────────────────────────────────────────────────────

pub(crate) async fn inspect_output_collision(
    out_path: &Path,
    collision: CollisionPolicy,
) -> Result<&'static str> {
    let temp_path = partial_download_path(out_path);
    let out_exists = fs::try_exists(out_path)
        .await
        .with_context(|| format!("Failed to inspect '{}'", out_path.display()))?;
    let temp_exists = fs::try_exists(&temp_path)
        .await
        .with_context(|| format!("Failed to inspect '{}'", temp_path.display()))?;

    let result = match (out_exists, temp_exists, collision) {
        (true, _, CollisionPolicy::SkipExisting) => "skip-existing-file",
        (true, _, CollisionPolicy::Resume) => "skip-complete-file",
        (true, _, CollisionPolicy::Overwrite) => "overwrite-file",
        (true, _, CollisionPolicy::SuffixExisting) => "suffix-existing-file",
        (true, _, CollisionPolicy::Error) => "error-existing-file",
        (false, true, CollisionPolicy::SkipExisting) => "skip-partial-file",
        (false, true, CollisionPolicy::Resume) => "resume-partial-file",
        (false, true, CollisionPolicy::Overwrite) => "overwrite-partial-file",
        (false, true, CollisionPolicy::SuffixExisting) => "suffix-partial-file",
        (false, true, CollisionPolicy::Error) => "error-partial-file",
        (false, false, _) => "write-new-file",
    };

    Ok(result)
}

pub(crate) fn collision_policy_name(policy: CollisionPolicy) -> &'static str {
    match policy {
        CollisionPolicy::Error => "error",
        CollisionPolicy::SkipExisting => "skip-existing",
        CollisionPolicy::Overwrite => "overwrite",
        CollisionPolicy::Resume => "resume",
        CollisionPolicy::SuffixExisting => "suffix-existing",
    }
}

// ── filename utilities ─────────────────────────────────────────────────────────
// Sanitization, safe paths, `.part` naming, reserved names, and MIME extensions
// are shared with the desktop media pipeline in `tgx_core::filename`.
