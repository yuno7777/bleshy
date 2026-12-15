//! Cooperative cancellation primitive for long-running geometry, baking, and render jobs.

use crate::error::{BleshyError, BleshyResult};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Thread-safe cooperative cancellation token.
#[derive(Debug, Clone, Default)]
pub struct CancellationToken {
    cancelled: Arc<AtomicBool>,
}

impl CancellationToken {
    /// Create a fresh non-cancelled token.
    pub fn new() -> Self {
        Self::default()
    }

    /// Signal cancellation to all clones of this token.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }

    /// Check whether cancellation has been requested.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }

    /// Return `Err(ErrorCode::Cancelled)` if cancelled.
    pub fn check(&self) -> BleshyResult<()> {
        if self.is_cancelled() {
            Err(BleshyError::cancelled())
        } else {
            Ok(())
        }
    }
}
