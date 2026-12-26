//! What stops a replication before its end: a model whose parts pile up
//! without limit, a clock that stops moving, or whoever started the run.

use std::sync::atomic::AtomicBool;

use crate::SimTime;

/// The most parts a model holds at once, unless told otherwise.
pub const MOST_PARTS: u64 = 1_000_000;

/// The most events at one instant: far more than a model with [`MOST_PARTS`]
/// parts needs to move them all at once.
pub(crate) const MOST_AT_ONCE: u64 = 20_000_000;

/// How far a replication may go.
#[derive(Debug, Clone, Copy)]
pub struct Limits<'a> {
    /// The most parts in the model at once.
    pub parts: u64,
    /// Set from outside to stop the run.
    pub cancel: Option<&'a AtomicBool>,
}

impl Default for Limits<'_> {
    fn default() -> Self {
        Limits {
            parts: MOST_PARTS,
            cancel: None,
        }
    }
}

/// Why a replication stopped before its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stopped {
    /// Through [`Limits::cancel`].
    Cancelled,
    /// More parts at once than [`Limits::parts`].
    TooManyParts {
        at: SimTime,
        limit: u64,
        /// The connection holding the most, and how many.
        fullest: Option<(usize, u64)>,
    },
    /// Millions of events went by without the clock moving, as when parts
    /// arrive with no time between them and are lost.
    Stuck { at: SimTime },
}
