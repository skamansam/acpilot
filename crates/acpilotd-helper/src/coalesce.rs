//! The bounded, coalescing hand-off between a PTY reader and the helper's stdout.
//!
//! One `pty.data` notification per 8 KiB read makes a verbose build a stream of
//! small JSON lines and base64 frames. This queue collects reads over a 20 ms window
//! into one frame and bounds the bytes it holds. A full queue drops its oldest
//! chunks. The next notification carries the dropped count.

use std::collections::VecDeque;
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// How often one terminal may publish a frame.
pub(crate) const FRAME_WINDOW: Duration = Duration::from_millis(20);

/// Most bytes one `pty.data` notification carries.
pub(crate) const FRAME_BYTES: usize = 64 * 1024;

/// Most bytes one terminal queues before the oldest chunks go.
pub(crate) const QUEUED_BYTES: usize = 1 << 20;

/// What one [`TailQueue::take_batch`] hands to the sender.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Batch {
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

/// The output a PTY reader produced that the sender has not published yet.
#[derive(Debug, Default)]
pub(crate) struct TailQueue {
    pending: Mutex<Pending>,
    ready: Condvar,
}

impl TailQueue {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Add one chunk. It drops the oldest chunks when the queue exceeds its byte budget.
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
    /// `None` waits without a frame deadline. A closed queue skips the wait so the
    /// tail drains without delay.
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
    fn a_flood_holds_the_bound_and_a_batch_holds_the_budget() {
        let queue = TailQueue::new();
        let chunk = vec![b'q'; 8 * 1024];
        let pushes = (QUEUED_BYTES / chunk.len()) + 4;
        for _ in 0..pushes {
            queue.push(chunk.clone());
        }
        let pending = queue.pending.lock().expect("the queue");
        let held = pending.bytes;
        drop(pending);
        assert!(held <= QUEUED_BYTES, "the queue grew past its budget");
        let batch = queue.take_batch(None, FRAME_BYTES);
        assert_eq!(batch.bytes.len(), FRAME_BYTES);
        assert_eq!(
            held as u64 + batch.skipped,
            pushes as u64 * chunk.len() as u64,
            "dropped bytes were not counted"
        );
    }

    #[test]
    fn a_closed_queue_drains_its_tail() {
        let queue = TailQueue::new();
        queue.push(b"tail".to_vec());
        queue.close();
        let batch = queue.take_batch(None, FRAME_BYTES);
        assert_eq!(batch.bytes, b"tail");
        assert!(batch.done);
        let empty = queue.take_batch(None, FRAME_BYTES);
        assert!(empty.done);
        assert!(empty.bytes.is_empty());
    }
}
