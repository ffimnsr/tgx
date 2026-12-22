use anyhow::{Context, Result};
use std::future::Future;
use std::time::Duration;

/// Timeout settings shared by CLI downloader and desktop runtime.
#[derive(Clone, Copy, Default, Debug)]
pub struct TimeoutConfig {
    pub request_timeout: Option<Duration>,
    pub item_timeout: Option<Duration>,
    pub batch_timeout: Option<Duration>,
}

/// Run a future with an optional timeout, attaching a user-facing message.
pub async fn run_request<T, F>(
    timeout: Option<Duration>,
    timeout_message: &str,
    future: F,
) -> Result<T>
where
    F: Future<Output = T>,
{
    if let Some(timeout) = timeout {
        tokio::time::timeout(timeout, future)
            .await
            .with_context(|| timeout_message.to_string())
    } else {
        Ok(future.await)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn test_run_request_times_out() {
        let error = run_request(
            Some(Duration::from_millis(10)),
            "operation timed out",
            tokio::time::sleep(Duration::from_secs(5)),
        )
        .await
        .unwrap_err();
        assert!(format!("{:#}", error).contains("operation timed out"));
    }

    #[tokio::test]
    async fn test_run_request_without_timeout() {
        let value = run_request(None, "unused", async { 7 }).await.unwrap();
        assert_eq!(value, 7);
    }
}
