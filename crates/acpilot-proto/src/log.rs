//! The daemon's own log, as `GET /v1/logs` tails it.
//!
//! Inspect logs is a client choice about the transport, so the daemon answers
//! with the newest lines of the log file it already writes. The path travels
//! with the lines so the client can name the file and a person can read it
//! without guessing where the daemon put it.

use serde::{Deserialize, Serialize};

/// The newest lines of the daemon's JSON log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogTail {
    /// Where the daemon writes its JSON log.
    pub path: String,
    /// The newest lines, oldest first.
    pub lines: Vec<String>,
    /// Whether older lines do not fit in the tail.
    pub truncated: bool,
}
