use std::path::PathBuf;
use std::time::Duration;

pub use tgx_core::retry::RetryConfig;
pub use tgx_core::timeout::TimeoutConfig;

/// Options for the `download` command.
pub struct DownloadArgs {
    pub link: Option<String>,
    pub peer: Option<String>,
    pub msg_id: Option<i32>,
    pub include_comments: bool,
    pub no_album: bool,
    pub out_dir: PathBuf,
    pub file_list: Option<PathBuf>,
    pub collision: CollisionPolicy,
    pub retry: RetryConfig,
    pub jobs: usize,
    pub input_format: BatchInputFormat,
    pub failure_mode: BatchFailureMode,
    pub continue_on_error: bool,
    pub max_failures: Option<usize>,
    pub from_line: Option<usize>,
    pub to_line: Option<usize>,
    pub checkpoint: Option<PathBuf>,
    pub dry_run: bool,
    pub retry_from: Option<PathBuf>,
    pub log_file: Option<PathBuf>,
    pub success_hook: Option<String>,
    pub failure_hook: Option<String>,
    pub archive_path: Option<PathBuf>,
    pub media_variant: MediaVariant,
    pub name_template: Option<String>,
    pub output_layout: OutputLayout,
    pub metadata_sidecar: bool,
    pub caption_sidecar: Option<CaptionSidecarFormat>,
    pub hash: bool,
    pub redownload_on_mismatch: bool,
    pub print_path_only: bool,
    pub parallel_chunks: usize,
    pub keep_partial: bool,
    pub request_timeout: Option<Duration>,
    pub item_timeout: Option<Duration>,
    pub batch_timeout: Option<Duration>,
}

/// Options for the `inspect` command.
pub struct InspectArgs {
    pub link: Option<String>,
    pub peer: Option<String>,
    pub msg_id: Option<i32>,
    pub no_album: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatchInputFormat {
    Auto,
    Text,
    Csv,
    Jsonl,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatchFailureMode {
    ContinueOnError,
    FailFast,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CollisionPolicy {
    Error,
    SkipExisting,
    Overwrite,
    Resume,
    SuffixExisting,
}

impl CollisionPolicy {
    pub fn from_flags(
        skip_existing: bool,
        overwrite: bool,
        resume: bool,
        suffix_existing: bool,
    ) -> Self {
        if skip_existing {
            Self::SkipExisting
        } else if overwrite {
            Self::Overwrite
        } else if resume {
            Self::Resume
        } else if suffix_existing {
            Self::SuffixExisting
        } else {
            Self::Error
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaVariant {
    Auto,
    LargestPhoto,
    OriginalDocument,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputLayout {
    Flat,
    Chat,
    Date,
    MediaType,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptionSidecarFormat {
    Txt,
    Json,
}

impl DownloadArgs {
    pub(crate) fn timeouts(&self) -> TimeoutConfig {
        TimeoutConfig {
            request_timeout: self.request_timeout,
            item_timeout: self.item_timeout,
            batch_timeout: self.batch_timeout,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_collision_policy_from_flags() {
        assert_eq!(
            CollisionPolicy::from_flags(true, false, false, false),
            CollisionPolicy::SkipExisting
        );
        assert_eq!(
            CollisionPolicy::from_flags(false, true, false, false),
            CollisionPolicy::Overwrite
        );
        assert_eq!(
            CollisionPolicy::from_flags(false, false, true, false),
            CollisionPolicy::Resume
        );
        assert_eq!(
            CollisionPolicy::from_flags(false, false, false, true),
            CollisionPolicy::SuffixExisting
        );
        assert_eq!(
            CollisionPolicy::from_flags(false, false, false, false),
            CollisionPolicy::Error
        );
    }

    #[test]
    fn test_retry_delay_validation() {
        assert!(RetryConfig::new(3, Duration::ZERO, Duration::from_secs(1)).is_err());
        assert!(RetryConfig::new(3, Duration::from_secs(2), Duration::from_secs(1)).is_err());
    }
}
