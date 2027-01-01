//! The bounded, coalescing hand-off between a terminal's reader and its screen.
//!
//! A program that prints as fast as the host can write would otherwise feed the
//! parser one read at a time and hold the screen lock for each. This queue keeps a
//! fixed byte budget, drops the oldest whole chunks when it is full, and counts
//! every dropped byte. The screen pump draws at most one frame per
//! [`FRAME_WINDOW`], and one frame never carries more than [`FRAME_BYTES`].
//!
//! # Why the queue is lossy
//!
//! A bounded queue has two choices when it is full: block the reader or drop old
//! bytes. Blocking the reader stops the PTY drain, so the program blocks on its own
//! output and a keystroke waits behind it. Dropping old whole chunks leaves the
//! newest output for the screen, counts every byte it dropped, and keeps typing
//! responsive. That is the same trade a terminal scrollback makes.

use std::collections::VecDeque;
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// How often the pump may draw a frame.
pub(crate) const FRAME_WINDOW: Duration = Duration::from_millis(20);

/// Most bytes one frame carries.
pub(crate) const FRAME_BYTES: usize = 64 * 1024;

/// Most bytes the queue holds before the oldest chunks go.
pub(crate) const QUEUED_BYTES: usize = 1 << 20;

/// What one [`TailQueue::take_batch`] hands to the screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Batch {
    /// Bytes to draw, at most the requested budget unless one chunk is larger.
    pub bytes: Vec<u8>,
    /// Every byte the queue dropped since it started.
    pub skipped: u64,
    /// The reader closed the queue, and this batch is the last of it.
    pub done: bool,
}

#[derive(Debug, Default)]
struct Pending {
    chunks: VecDeque<Vec<u8>>,
    bytes: usize,
    skipped: u64,
    closed: bool,
}

/// The output a reader produced that waits for the screen pump.
#[derive(Debug, Default)]
pub(crate) struct TailQueue {
    pending: Mutex<Pending>,
    ready: Condvar,
}

impl TailQueue {
    /// An empty, open queue.
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Add one chunk. It drops the oldest chunks when the queue exceeds its byte budget.
    ///
    /// The queue keeps at least one chunk. A single read bigger than the budget is
    /// the frame the consumer is about to draw. Dropping it would lose the screen
    /// and save nothing.
    pub(crate) fn push(&self, chunk: Vec<u8>) {
        let mut pending = self.pending.lock().unwrap_or_else(PoisonError::into_inner);
        if pending.closed {
            return;
        }
        pending.bytes += chunk.len();
        pending.chunks.push_back(chunk);
        while pending.bytes > QUEUED_BYTES && pending.chunks.len() > 1 {
            if let Some(dropped) = pending.chunks.pop_front() {
                pending.bytes -= dropped.len();
                pending.skipped += dropped.len() as u64;
            }
        }
        drop(pending);
        self.ready.notify_all();
    }

    /// No more output will arrive.
    pub(crate) fn close(&self) {
        self.pending
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .closed = true;
        self.ready.notify_all();
    }

    /// Take up to `budget` bytes, waiting for a chunk or for `deadline`.
    ///
    /// `deadline` is the next moment a frame may be drawn. `None` waits without a
    /// frame deadline and returns as soon as a chunk arrives. A closed queue skips
    /// the wait so the tail drains without delay.
    pub(crate) fn take_batch(&self, deadline: Option<Instant>, budget: usize) -> Batch {
        let mut pending = self.pending.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            if pending.closed {
                if pending.chunks.is_empty() {
                    return Batch {
                        bytes: Vec::new(),
                        skipped: pending.skipped,
                        done: true,
                    };
                }
                break;
            }
            if !pending.chunks.is_empty() {
                if let Some(deadline) = deadline {
                    let now = Instant::now();
                    if now < deadline {
                        let (guard, _) = self
                            .ready
                            .wait_timeout(pending, deadline - now)
                            .unwrap_or_else(PoisonError::into_inner);
                        pending = guard;
                        continue;
                    }
                }
                break;
            }
            if let Some(deadline) = deadline {
                let now = Instant::now();
                if now >= deadline {
                    return Batch {
                        bytes: Vec::new(),
                        skipped: pending.skipped,
                        done: false,
                    };
                }
                let (guard, _) = self
                    .ready
                    .wait_timeout(pending, deadline - now)
                    .unwrap_or_else(PoisonError::into_inner);
                pending = guard;
            } else {
                pending = self
                    .ready
                    .wait(pending)
                    .unwrap_or_else(PoisonError::into_inner);
            }
        }

        let mut bytes = Vec::new();
        while let Some(chunk) = pending.chunks.front() {
            if !bytes.is_empty() && bytes.len() + chunk.len() > budget {
                break;
            }
            let chunk = pending.chunks.pop_front().expect("the front chunk exists");
            pending.bytes -= chunk.len();
            let last = bytes.is_empty() && chunk.len() >= budget;
            bytes.extend_from_slice(&chunk);
            if last {
                break;
            }
        }
        Batch {
            bytes,
            skipped: pending.skipped,
            done: pending.closed && pending.chunks.is_empty(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flood_holds_the_bound_and_counts_every_dropped_byte() {
        let queue = TailQueue::new();
        let chunk = vec![b'x'; 8 * 1024];
        let pushes = (QUEUED_BYTES / chunk.len()) + 16;
        for _ in 0..pushes {
            queue.push(chunk.clone());
        }
        let pending = queue.pending.lock().expect("the queue");
        let held = pending.bytes;
        let kept = pending.chunks.len();
        drop(pending);
        assert!(
            held <= QUEUED_BYTES,
            "the queue grew past its budget: {held}"
        );
        assert!(kept > 1, "the queue kept only one chunk");
        assert_eq!(
            held as u64 + queue.take_batch(Some(Instant::now()), 1).skipped,
            pushes as u64 * chunk.len() as u64,
            "dropped bytes were not counted"
        );
    }

    #[test]
    fn one_oversized_chunk_survives_and_a_closed_queue_drains() {
        let queue = TailQueue::new();
        let oversized = vec![b'y'; QUEUED_BYTES + 1];
        queue.push(oversized.clone());
        let batch = queue.take_batch(None, FRAME_BYTES);
        assert_eq!(
            batch.skipped, 0,
            "the only chunk was dropped to save nothing"
        );
        assert_eq!(batch.bytes.len(), oversized.len());
        assert!(!batch.done);

        queue.close();
        let last = queue.take_batch(None, FRAME_BYTES);
        assert!(last.done, "an empty closed queue is done");
        assert!(last.bytes.is_empty());
    }

    #[test]
    fn a_batch_is_never_larger_than_the_frame_budget() {
        let queue = TailQueue::new();
        let chunk = vec![b'z'; 8 * 1024];
        for _ in 0..10 {
            queue.push(chunk.clone());
        }
        let first = queue.take_batch(None, FRAME_BYTES);
        assert_eq!(
            first.bytes.len(),
            FRAME_BYTES,
            "the budget is the frame cap"
        );
        let second = queue.take_batch(None, FRAME_BYTES);
        assert_eq!(second.bytes.len(), 2 * 8 * 1024, "the rest follows");
        assert!(!first.done && !second.done);
    }

    #[test]
    fn a_second_chunk_waits_for_the_frame_deadline() {
        let queue = TailQueue::new();
        queue.push(b"first".to_vec());
        let first = queue.take_batch(None, FRAME_BYTES);
        assert_eq!(first.bytes, b"first");

        queue.push(b"second".to_vec());
        let started = Instant::now();
        let second = queue.take_batch(Some(started + Duration::from_millis(40)), FRAME_BYTES);
        assert!(
            started.elapsed() >= Duration::from_millis(30),
            "the second frame was drawn before its window: {:?}",
            started.elapsed()
        );
        assert_eq!(second.bytes, b"second");
    }

    #[test]
    fn an_idle_queue_returns_without_the_frame_and_waits_for_data() {
        let queue = TailQueue::new();
        let empty = queue.take_batch(Some(Instant::now()), FRAME_BYTES);
        assert!(empty.bytes.is_empty());
        assert!(!empty.done);
        queue.push(b"late".to_vec());
        let batch = queue.take_batch(None, FRAME_BYTES);
        assert_eq!(batch.bytes, b"late");
    }
}
