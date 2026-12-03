use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_CONTEXT_ID: AtomicU64 = AtomicU64::new(1);

/// Provider and controller instantiation lifetime policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Scope {
    /// Single shared instance across the application lifetime (default).
    #[default]
    Default,
    /// Dedicated instance created per incoming request and disposed when it finishes.
    Request,
    /// Fresh instance created every time the provider is resolved/injected.
    Transient,
}

/// Unique context identifier assigned to an individual request or manual `resolve()` scope.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ContextId(u64);

/// Static singleton context id (`STATIC_CONTEXT`).
pub const STATIC_CONTEXT: ContextId = ContextId(0);

impl ContextId {
    /// Allocates a fresh non-static `ContextId` for a request or isolated resolution scope.
    pub fn next() -> Self {
        Self(NEXT_CONTEXT_ID.fetch_add(1, Ordering::Relaxed))
    }

    pub fn is_static(self) -> bool {
        self.0 == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn context_id_distinguishes_static_from_dynamic() {
        assert!(STATIC_CONTEXT.is_static());
        let first = ContextId::next();
        let second = ContextId::next();
        assert!(!first.is_static());
        assert!(!second.is_static());
        assert_ne!(first, second);
    }
}
