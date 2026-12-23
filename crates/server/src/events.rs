use std::convert::Infallible;
use std::time::Duration;

use axum::extract::State;
use axum::response::sse::{Event, KeepAlive, Sse};
use bia_core::sync::ServerEvent;
use futures_util::{Stream, StreamExt};
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::{broadcast, watch};

use crate::app::AppState;
use crate::auth::CurrentStaff;

const CHANNEL_CAPACITY: usize = 64;
const KEEP_ALIVE_INTERVAL: Duration = Duration::from_secs(15);

#[derive(Clone)]
pub struct EventHub {
    sender: broadcast::Sender<ServerEvent>,
    closed: watch::Sender<bool>,
}

impl Default for EventHub {
    fn default() -> EventHub {
        EventHub {
            sender: broadcast::Sender::new(CHANNEL_CAPACITY),
            closed: watch::Sender::new(false),
        }
    }
}

impl EventHub {
    pub fn publish(&self, event: ServerEvent) {
        let _ = self.sender.send(event);
    }

    pub fn subscribe(&self) -> broadcast::Receiver<ServerEvent> {
        self.sender.subscribe()
    }

    // Graceful shutdown waits for every open connection, and an event stream never ends on its
    // own, so closing the hub is what lets the server stop.
    pub fn close(&self) {
        self.closed.send_replace(true);
    }

    pub fn stream(&self) -> impl Stream<Item = ServerEvent> + Send + use<> {
        let receiver = self.subscribe();
        let closed = self.closed.subscribe();
        futures_util::stream::unfold(
            (receiver, closed),
            |(mut receiver, mut closed)| async move {
                loop {
                    let received = tokio::select! {
                        biased;
                        _ = closed.wait_for(|is_closed| *is_closed) => return None,
                        received = receiver.recv() => received,
                    };
                    match received {
                        Ok(event) => return Some((event, (receiver, closed))),
                        Err(RecvError::Lagged(_)) => continue,
                        Err(RecvError::Closed) => return None,
                    }
                }
            },
        )
    }
}

pub async fn stream_events(
    _staff: CurrentStaff,
    State(state): State<AppState>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let events = state
        .events
        .stream()
        .map(|event| Ok(server_event_to_sse(&event)));
    Sse::new(events).keep_alive(KeepAlive::new().interval(KEEP_ALIVE_INTERVAL))
}

fn server_event_to_sse(event: &ServerEvent) -> Event {
    Event::default().json_data(event).unwrap_or_else(|error| {
        tracing::error!("Cannot encode a server event: {error}");
        Event::default()
    })
}

#[cfg(test)]
mod tests {
    use bia_core::sync::event_kinds;

    use super::*;

    fn ops_event(seq: i64) -> ServerEvent {
        ServerEvent {
            seq,
            catalog_version: 1,
            kind: String::from(event_kinds::OPS),
        }
    }

    async fn events_until_close(hub: EventHub) -> Vec<ServerEvent> {
        let stream = hub.stream();
        hub.publish(ops_event(1));
        hub.publish(ops_event(2));
        let collected = tokio::spawn(stream.collect::<Vec<_>>());
        tokio::task::yield_now().await;
        hub.close();
        collected.await.unwrap()
    }

    async fn events_after_close() -> Vec<ServerEvent> {
        let hub = EventHub::default();
        hub.close();
        hub.publish(ops_event(1));
        hub.stream().collect().await
    }

    fn publish_without_listeners() -> usize {
        let hub = EventHub::default();
        hub.publish(ops_event(1));
        hub.subscribe().len()
    }

    #[tokio::test]
    async fn a_stream_yields_each_published_event_until_the_hub_closes() {
        assert_eq!(
            events_until_close(EventHub::default()).await,
            vec![ops_event(1), ops_event(2)]
        );
    }

    #[tokio::test]
    async fn a_stream_opened_after_close_ends_at_once() {
        assert_eq!(events_after_close().await, Vec::new());
    }

    #[test]
    fn publishing_with_nobody_listening_is_fine() {
        assert_eq!(publish_without_listeners(), 0);
    }
}
