use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use tokio::sync::{mpsc, oneshot, Mutex};
use tokio::task::JoinHandle;

use tgx_core::api::{ApiError, Command, CommandEnvelope, Event, RequestId};
use tgx_core::model::AccountId;

/// Internal messages accepted by a runtime actor.
pub(crate) enum RuntimeMessage {
    Command(CommandEnvelope),
    CancelRequest(RequestId),
    Barrier(oneshot::Sender<()>),
    Shutdown(oneshot::Sender<Result<(), ApiError>>),
}

/// Cloneable handle used by UI/service layers to talk to one account runtime.
#[derive(Clone)]
pub struct RuntimeHandle {
    account_id: AccountId,
    command_tx: mpsc::Sender<RuntimeMessage>,
    event_rx: Arc<Mutex<Option<mpsc::Receiver<Event>>>>,
    next_request_id: Arc<AtomicU64>,
    join: Arc<Mutex<Option<JoinHandle<()>>>>,
}

impl RuntimeHandle {
    pub(crate) fn new(
        account_id: AccountId,
        command_tx: mpsc::Sender<RuntimeMessage>,
        event_rx: mpsc::Receiver<Event>,
        join: JoinHandle<()>,
    ) -> Self {
        Self {
            account_id,
            command_tx,
            event_rx: Arc::new(Mutex::new(Some(event_rx))),
            next_request_id: Arc::new(AtomicU64::new(1)),
            join: Arc::new(Mutex::new(Some(join))),
        }
    }

    pub fn account_id(&self) -> &AccountId {
        &self.account_id
    }

    /// Stable runtime identity suitable for subscription deduplication.
    pub fn subscription_id(&self) -> usize {
        Arc::as_ptr(&self.event_rx) as usize
    }

    pub fn is_closed(&self) -> bool {
        self.command_tx.is_closed()
    }

    /// Reserve the next correlation id so callers can record it before the
    /// command reaches the runtime.
    pub fn reserve_request_id(&self) -> RequestId {
        RequestId(self.next_request_id.fetch_add(1, Ordering::SeqCst))
    }

    /// Enqueue a command that already owns a reserved request id without
    /// blocking.
    pub fn try_send_with_id(
        &self,
        request_id: RequestId,
        command: Command,
    ) -> Result<(), ApiError> {
        self.command_tx
            .try_send(RuntimeMessage::Command(CommandEnvelope {
                request_id,
                command,
            }))
            .map_err(|error| match error {
                mpsc::error::TrySendError::Full(_) => {
                    ApiError::Internal("runtime command queue is full".to_string())
                }
                mpsc::error::TrySendError::Closed(_) => {
                    ApiError::Internal("runtime actor is closed".to_string())
                }
            })
    }

    /// Allocate the next request id and enqueue a command without blocking.
    pub fn try_send(&self, command: Command) -> Result<RequestId, ApiError> {
        let request_id = self.reserve_request_id();
        self.try_send_with_id(request_id, command)?;
        Ok(request_id)
    }

    /// Allocate the next request id and enqueue a command.
    pub async fn send(&self, command: Command) -> Result<RequestId, ApiError> {
        let request_id = RequestId(self.next_request_id.fetch_add(1, Ordering::SeqCst));
        self.send_with_id(request_id, command).await?;
        Ok(request_id)
    }

    /// Send a command with an explicit correlation id.
    pub async fn send_with_id(
        &self,
        request_id: RequestId,
        command: Command,
    ) -> Result<(), ApiError> {
        self.command_tx
            .send(RuntimeMessage::Command(CommandEnvelope {
                request_id,
                command,
            }))
            .await
            .map_err(|_| ApiError::Internal("runtime actor is closed".to_string()))
    }

    /// Wait until the actor has processed every command queued before this call.
    pub async fn barrier(&self) -> Result<(), ApiError> {
        let (tx, rx) = oneshot::channel();
        self.command_tx
            .send(RuntimeMessage::Barrier(tx))
            .await
            .map_err(|_| ApiError::Internal("runtime actor is closed".to_string()))?;
        rx.await
            .map_err(|_| ApiError::Internal("runtime actor dropped barrier".to_string()))
    }

    /// Cancel an in-flight request by correlation id.
    pub async fn cancel_request(&self, request_id: RequestId) -> Result<(), ApiError> {
        self.command_tx
            .send(RuntimeMessage::CancelRequest(request_id))
            .await
            .map_err(|_| ApiError::Internal("runtime actor is closed".to_string()))
    }

    /// Receive the next event from the bounded event channel.
    pub async fn recv_event(&self) -> Result<Event, ApiError> {
        let mut guard = self.event_rx.lock().await;
        let rx = guard
            .as_mut()
            .ok_or_else(|| ApiError::Internal("event receiver is not available".to_string()))?;
        rx.recv()
            .await
            .ok_or_else(|| ApiError::Internal("runtime event channel is closed".to_string()))
    }

    /// Wait for the next event and drain up to `max_batch` immediately ready
    /// events so push-driven UI loops coalesce bursts into a single render.
    pub async fn recv_event_batch(&self, max_batch: usize) -> Result<Vec<Event>, ApiError> {
        let limit = max_batch.max(1);
        let mut guard = self.event_rx.lock().await;
        let rx = guard
            .as_mut()
            .ok_or_else(|| ApiError::Internal("event receiver is not available".to_string()))?;
        let first = rx
            .recv()
            .await
            .ok_or_else(|| ApiError::Internal("runtime event channel is closed".to_string()))?;
        let mut batch = Vec::with_capacity(limit.min(32));
        batch.push(first);
        while batch.len() < limit {
            match rx.try_recv() {
                Ok(event) => batch.push(event),
                Err(_) => break,
            }
        }
        Ok(batch)
    }

    /// Non-blocking event receive used by tests and coalescing UI loops.
    pub async fn try_recv_event(&self) -> Result<Option<Event>, ApiError> {
        let mut guard = self.event_rx.lock().await;
        let rx = guard
            .as_mut()
            .ok_or_else(|| ApiError::Internal("event receiver is not available".to_string()))?;
        match rx.try_recv() {
            Ok(event) => Ok(Some(event)),
            Err(mpsc::error::TryRecvError::Empty) => Ok(None),
            Err(mpsc::error::TryRecvError::Disconnected) => Ok(None),
        }
    }

    /// Gracefully stop the actor and wait for it to finish cleanup.
    pub async fn shutdown(&self) -> Result<(), ApiError> {
        let (tx, rx) = oneshot::channel();
        self.command_tx
            .send(RuntimeMessage::Shutdown(tx))
            .await
            .map_err(|_| ApiError::Internal("runtime actor is closed".to_string()))?;
        let result = rx
            .await
            .map_err(|_| ApiError::Internal("runtime actor dropped shutdown reply".to_string()))?;
        let mut join_guard = self.join.lock().await;
        if let Some(join) = join_guard.take() {
            let _ = join.await;
        }
        result
    }
}
