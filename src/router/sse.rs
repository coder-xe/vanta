use axum::response::{
    IntoResponse, Response,
    sse::{Event, KeepAlive, Sse},
};
use futures_core::Stream;
use serde::Serialize;
use std::{
    collections::VecDeque,
    convert::Infallible,
    pin::Pin,
    task::{Context, Poll},
};
use tokio::sync::mpsc;

/// Wraps a channel-backed SSE stream for streaming endpoint handlers.
pub struct SseStream {
    rx: mpsc::Receiver<Result<Event, Infallible>>,
}

impl Stream for SseStream {
    type Item = Result<Event, Infallible>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.rx.poll_recv(cx)
    }
}

/// Creates a live SSE channel `(sender, Axum Response)` for streaming events asynchronously.
pub fn sse_channel(buffer: usize) -> (SseSender, Response) {
    let (tx, rx) = mpsc::channel(buffer);
    let response = Sse::new(SseStream { rx })
        .keep_alive(KeepAlive::default())
        .into_response();
    (SseSender { tx }, response)
}

#[derive(Clone)]
pub struct SseSender {
    tx: mpsc::Sender<Result<Event, Infallible>>,
}

impl SseSender {
    pub async fn send_json<T: Serialize>(&self, event_name: Option<&str>, data: &T) -> bool {
        let Ok(mut ev) = Event::default().json_data(data) else {
            return false;
        };
        if let Some(name) = event_name {
            ev = ev.event(name);
        }
        self.tx.send(Ok(ev)).await.is_ok()
    }

    pub async fn send_text(&self, event_name: Option<&str>, data: impl Into<String>) -> bool {
        let mut ev = Event::default().data(data.into());
        if let Some(name) = event_name {
            ev = ev.event(name);
        }
        self.tx.send(Ok(ev)).await.is_ok()
    }
}

struct VecEventStream(VecDeque<Result<Event, Infallible>>);

impl Stream for VecEventStream {
    type Item = Result<Event, Infallible>;

    fn poll_next(mut self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        Poll::Ready(self.0.pop_front())
    }
}

/// Converts a finite list of `(Option<event_name>, data)` entries into an `axum::response::Sse` response.
pub fn sse_events<T: Serialize>(events: impl IntoIterator<Item = (Option<String>, T)>) -> Response {
    let queue: VecDeque<Result<Event, Infallible>> = events
        .into_iter()
        .filter_map(|(name, data)| {
            let mut ev = Event::default().json_data(data).ok()?;
            if let Some(n) = name {
                ev = ev.event(n);
            }
            Some(Ok(ev))
        })
        .collect();
    Sse::new(VecEventStream(queue))
        .keep_alive(KeepAlive::default())
        .into_response()
}
