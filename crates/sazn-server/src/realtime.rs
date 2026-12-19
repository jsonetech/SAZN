//! Postgres `LISTEN`/`NOTIFY` bridge for the realtime endpoints.
//!
//! The migration installs a trigger that notifies `shopping_<list_id>` on
//! every shopping item change. One listener task fans those notifications out
//! to in-process subscribers; HTTP handlers turn them into SSE frames.

use sqlx::postgres::{PgListener, PgNotification};
use sqlx::PgPool;
use tokio::sync::{broadcast, mpsc};

/// One database notification, already routed by channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DbEvent {
    /// Postgres channel (`shopping_<uuid>` for shopping lists).
    pub channel: String,
    /// Raw JSON payload produced by `row_to_json(NEW)`.
    pub payload: String,
}

impl DbEvent {
    /// Builds an event from a notification.
    #[must_use]
    pub fn from_notification(notification: &PgNotification) -> Self {
        Self {
            channel: notification.channel().to_owned(),
            payload: notification.payload().to_owned(),
        }
    }

    /// The shopping list id carried by the channel, when it is one.
    #[must_use]
    pub fn list_id(&self) -> Option<&str> {
        self.channel.strip_prefix("shopping_")
    }

    /// Encodes the event as one SSE frame.
    ///
    /// Newlines in the payload are folded so a payload can never inject
    /// extra SSE fields.
    #[must_use]
    pub fn to_sse_frame(&self) -> String {
        let event = if self.list_id().is_some() {
            "shopping"
        } else {
            "message"
        };
        let data = self.payload.replace(['\n', '\r'], " ");
        format!("event: {event}\ndata: {data}\n\n")
    }
}

/// Realtime bridge failures.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RealtimeError {
    /// No Tokio runtime is running, so the listener task cannot be spawned.
    #[error("no Tokio runtime is running")]
    NoRuntime,
    /// The listener task is gone.
    #[error("listener task is gone")]
    ListenerGone,
}

/// Fan-out handle shared by handlers and the listener task.
#[derive(Clone)]
pub struct Notifier {
    events: broadcast::Sender<DbEvent>,
    listen_commands: Option<mpsc::Sender<String>>,
}

impl Notifier {
    /// Builds a notifier without a database listener (used by tests and by
    /// deployments that do not need realtime).
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        let (events, _) = broadcast::channel(capacity.max(1));
        Self {
            events,
            listen_commands: None,
        }
    }

    /// Builds a notifier and spawns the `LISTEN` loop on the current runtime.
    ///
    /// # Errors
    ///
    /// Returns [`RealtimeError::NoRuntime`] when called outside a Tokio
    /// runtime.
    pub fn with_listener(pool: PgPool, capacity: usize) -> Result<Self, RealtimeError> {
        let handle = tokio::runtime::Handle::try_current().map_err(|_| RealtimeError::NoRuntime)?;
        let (events, _) = broadcast::channel(capacity.max(1));
        let (commands, command_rx) = mpsc::channel(64);
        let listener_events = events.clone();
        handle.spawn(async move {
            if let Err(error) = run_listener(pool, command_rx, listener_events).await {
                tracing::error!(%error, "postgres listener stopped");
            }
        });
        Ok(Self {
            events,
            listen_commands: Some(commands),
        })
    }

    /// Subscribes to every event fanned out by the listener.
    #[must_use]
    pub fn subscribe(&self) -> broadcast::Receiver<DbEvent> {
        self.events.subscribe()
    }

    /// Asks the listener to `LISTEN` on `channel`. A no-op without a listener.
    ///
    /// # Errors
    ///
    /// Returns [`RealtimeError::ListenerGone`] when the listener task ended.
    pub async fn listen(&self, channel: &str) -> Result<(), RealtimeError> {
        match &self.listen_commands {
            None => Ok(()),
            Some(commands) => commands
                .send(channel.to_owned())
                .await
                .map_err(|_| RealtimeError::ListenerGone),
        }
    }

    /// Publishes an event locally. Returns the number of active subscribers.
    #[must_use]
    pub fn publish(&self, event: DbEvent) -> usize {
        self.events.send(event).unwrap_or(0)
    }
}

/// Runs the `LISTEN` loop until the command channel closes.
///
/// # Errors
///
/// Returns [`sqlx::Error`] when the listener connection fails or Postgres
/// reports an error while listening.
pub async fn run_listener(
    pool: PgPool,
    mut commands: mpsc::Receiver<String>,
    events: broadcast::Sender<DbEvent>,
) -> Result<(), sqlx::Error> {
    let mut listener = PgListener::connect_with(&pool).await?;
    loop {
        tokio::select! {
            command = commands.recv() => match command {
                Some(channel) => listener.listen(&channel).await?,
                None => break,
            },
            notification = listener.recv() => {
                let notification = notification?;
                let _ = events.send(DbEvent::from_notification(&notification));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::time::Duration;

    use super::{DbEvent, Notifier};

    #[test]
    fn sse_frame_is_single_line_per_field() {
        let event = DbEvent {
            channel: "shopping_8f14e45f-ceea-467f-8d1a-1b2c3d4e5f60".to_owned(),
            payload: "{\"name\":\"salt\"}\nX-Injected: 1".to_owned(),
        };
        let frame = event.to_sse_frame();
        assert!(frame.starts_with("event: shopping\n"));
        assert!(!frame.contains("\nX-Injected"));
        assert!(frame.ends_with("\n\n"));
    }

    #[test]
    fn list_id_is_read_from_the_channel() {
        let event = DbEvent {
            channel: "shopping_abc".to_owned(),
            payload: String::new(),
        };
        assert_eq!(event.list_id(), Some("abc"));
        let other = DbEvent {
            channel: "cookalong_abc".to_owned(),
            payload: String::new(),
        };
        assert_eq!(other.list_id(), None);
        assert!(other.to_sse_frame().starts_with("event: message\n"));
    }

    #[tokio::test]
    async fn publish_reaches_subscribers() -> Result<(), Box<dyn Error>> {
        let notifier = Notifier::new(8);
        let mut receiver = notifier.subscribe();
        let event = DbEvent {
            channel: "shopping_abc".to_owned(),
            payload: "{\"rev\":2}".to_owned(),
        };
        assert_eq!(notifier.publish(event.clone()), 1);
        let delivered = receiver.recv().await?;
        assert_eq!(delivered, event);
        // Without a listener the LISTEN request is a no-op.
        notifier.listen("shopping_abc").await?;
        Ok(())
    }

    #[tokio::test]
    async fn lagged_subscriber_is_told() -> Result<(), Box<dyn Error>> {
        let notifier = Notifier::new(1);
        let mut receiver = notifier.subscribe();
        for rev in 0..3 {
            let _ = notifier.publish(DbEvent {
                channel: "shopping_abc".to_owned(),
                payload: format!("{{\"rev\":{rev}}}"),
            });
        }
        // The first receive reports the lag, the next delivers the newest event.
        match receiver.recv().await {
            Err(tokio::sync::broadcast::error::RecvError::Lagged(skipped)) => {
                assert!(skipped >= 1);
            }
            other => return Err(format!("expected lag, got {other:?}").into()),
        }
        tokio::time::timeout(Duration::from_millis(100), receiver.recv()).await??;
        Ok(())
    }
}
