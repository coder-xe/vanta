//! WebSocket gateway and room broadcasting primitives for `vanta`.

use std::collections::HashMap;

use tokio::sync::{RwLock, broadcast};

use crate::core::BoxFuture;
use crate::di::{ContextId, Injectable, ModuleRef};
use crate::error::CoreError;
use crate::module::{ModuleBuilder, ModuleDefinition, VantaModule};

/// A WebSocket message routed through [`WsGateway`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WsMessage {
    /// Target room name.
    pub room: String,
    /// Event or message type.
    pub event: String,
    /// JSON or text payload.
    pub payload: String,
}

/// Injectable WebSocket gateway supporting room-based pub/sub broadcasting.
#[derive(Default)]
pub struct WsGateway {
    rooms: RwLock<HashMap<String, broadcast::Sender<WsMessage>>>,
}

impl std::fmt::Debug for WsGateway {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WsGateway").finish_non_exhaustive()
    }
}

impl WsGateway {
    /// Creates a new [`WsGateway`].
    pub fn new() -> Self {
        Self::default()
    }

    /// Subscribes to `room`, returning a broadcast receiver for [`WsMessage`].
    pub async fn join(&self, room: &str) -> broadcast::Receiver<WsMessage> {
        let mut rooms = self.rooms.write().await;
        let tx = rooms
            .entry(room.to_string())
            .or_insert_with(|| broadcast::channel(128).0);
        tx.subscribe()
    }

    /// Broadcasts `message` to all subscribers in `message.room`, returning subscriber count.
    pub async fn broadcast(&self, message: WsMessage) -> usize {
        let rooms = self.rooms.read().await;
        if let Some(tx) = rooms.get(&message.room) {
            tx.send(message).unwrap_or(0)
        } else {
            0
        }
    }

    /// Returns the number of active rooms.
    pub async fn room_count(&self) -> usize {
        self.rooms.read().await.len()
    }
}

impl Injectable for WsGateway {
    fn inject(
        _module_ref: ModuleRef,
        _context_id: ContextId,
    ) -> BoxFuture<'static, Result<Self, CoreError>> {
        Box::pin(async move { Ok(Self::new()) })
    }
}

/// Module that registers [`WsGateway`] as a global provider.
pub struct WsModule;

impl VantaModule for WsModule {
    fn register() -> ModuleDefinition {
        ModuleBuilder::for_module::<Self>()
            .global()
            .provider::<WsGateway>()
            .export::<WsGateway>()
            .build()
    }
}
