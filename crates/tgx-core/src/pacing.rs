use std::time::Duration;

/// Adaptive pacing state shared by download and desktop runtimes.
///
/// `wait` sleeps until the currently recorded pacing deadline (if any) has
/// elapsed. `apply` extends the deadline without shortening an existing one.
#[derive(Default)]
pub struct Pacer {
    until: tokio::sync::Mutex<Option<tokio::time::Instant>>,
}

impl Pacer {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn wait(&self) {
        let until = *self.until.lock().await;
        if let Some(until) = until {
            let now = tokio::time::Instant::now();
            if until > now {
                tokio::time::sleep_until(until).await;
            }
        }
    }

    pub async fn apply(&self, delay: Duration) {
        let until = tokio::time::Instant::now() + delay;
        let mut guard = self.until.lock().await;
        match *guard {
            Some(existing) if existing > until => {}
            _ => *guard = Some(until),
        }
    }

    pub async fn clear_if_elapsed(&self) {
        let now = tokio::time::Instant::now();
        let mut guard = self.until.lock().await;
        if guard.is_some_and(|until| until <= now) {
            *guard = None;
        }
    }

    pub async fn deadline(&self) -> Option<tokio::time::Instant> {
        *self.until.lock().await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn test_pacing_extends_and_clears() {
        let pacer = Pacer::new();
        assert!(pacer.deadline().await.is_none());

        pacer.apply(Duration::from_secs(5)).await;
        let first = pacer.deadline().await.unwrap();

        pacer.apply(Duration::from_secs(1)).await;
        assert_eq!(pacer.deadline().await.unwrap(), first);

        tokio::time::advance(Duration::from_secs(6)).await;
        pacer.clear_if_elapsed().await;
        assert!(pacer.deadline().await.is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn test_pacing_wait_blocks_until_deadline() {
        let pacer = Pacer::new();
        pacer.apply(Duration::from_secs(3)).await;

        let waiter = tokio::spawn({
            let pacer = std::sync::Arc::new(pacer);
            let inner = pacer.clone();
            async move {
                inner.wait().await;
                tokio::time::Instant::now()
            }
        });

        tokio::task::yield_now().await;
        tokio::time::advance(Duration::from_secs(3)).await;
        let completed_at = waiter.await.unwrap();
        assert!(completed_at >= tokio::time::Instant::now());
    }
}
