//! The daemon's JSON log, tailed for a client's Inspect logs choice.
//!
//! The route reads the file the daemon's logging setup already writes. It
//! returns the newest lines rather than the whole file, because a log can be
//! large and a client panel only shows the end of it. A missing file is an
//! empty tail with the path, not an error: a daemon started with
//! `--foreground` writes no file, and a client that saw a failure would hide
//! the path that explains why.

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use acpilot_proto::log::LogTail;
use axum::Json;
use axum::Router;
use axum::extract::{Query, State};
use axum::routing::get;
use serde::Deserialize;

use crate::AppState;

/// Lines returned when a caller names no count.
pub const DEFAULT_LINES: usize = 200;
/// Most lines a caller may ask for.
pub const MAX_LINES: usize = 500;
/// Most bytes read from the end of the log.
const TAIL_BYTES: u64 = 1 << 20;

#[derive(Debug, Deserialize)]
struct LogQuery {
    lines: Option<usize>,
}

/// The log route.
pub fn routes() -> Router<AppState> {
    Router::new().route("/v1/logs", get(logs))
}

/// `GET /v1/logs?lines=` — the newest lines of the daemon's JSON log.
async fn logs(State(state): State<AppState>, Query(query): Query<LogQuery>) -> Json<LogTail> {
    let path = state.log_path();
    let lines = query.lines.unwrap_or(DEFAULT_LINES).clamp(1, MAX_LINES);
    Json(tail(&path, lines))
}

/// The newest `lines` lines of a log file.
///
/// Reads at most [`TAIL_BYTES`] from the end of the file. A read that starts
/// inside the file drops its first partial line, because half a JSON record is
/// not a line a person can read. `truncated` says whether anything does not fit
/// in the tail, either because the byte window began late or because there were
/// more lines than asked for.
#[must_use]
pub fn tail(path: &Path, lines: usize) -> LogTail {
    let shown = path.display().to_string();
    let empty = |truncated: bool| LogTail {
        path: shown.clone(),
        lines: Vec::new(),
        truncated,
    };
    let Ok(metadata) = std::fs::metadata(path) else {
        return empty(false);
    };
    let length = metadata.len();
    let start = length.saturating_sub(TAIL_BYTES);
    let mut file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(_) => return empty(false),
    };
    if start > 0 && file.seek(SeekFrom::Start(start)).is_err() {
        return empty(false);
    }
    let mut bytes = Vec::new();
    if file.read_to_end(&mut bytes).is_err() {
        return empty(false);
    }
    let text = String::from_utf8_lossy(&bytes);
    let body = if start > 0 {
        text.split_once('\n').map_or("", |(_, rest)| rest)
    } else {
        text.as_ref()
    };
    let all: Vec<&str> = body.lines().collect();
    let take = lines.max(1);
    let from = all.len().saturating_sub(take);
    LogTail {
        path: shown,
        lines: all[from..].iter().map(|line| (*line).to_owned()).collect(),
        truncated: start > 0 || from > 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tail_is_the_newest_lines_oldest_first() {
        let directory = tempfile::tempdir().expect("temp dir");
        let path = directory.path().join("acpilotd.jsonl");
        std::fs::write(&path, "one\ntwo\nthree\n").expect("write log");
        let answer = tail(&path, 2);
        assert_eq!(answer.lines, ["two", "three"]);
        assert!(answer.truncated, "older lines were left out");
        assert_eq!(answer.path, path.display().to_string());
    }

    #[test]
    fn a_short_log_is_not_truncated_and_a_missing_file_is_an_empty_tail() {
        let directory = tempfile::tempdir().expect("temp dir");
        let path = directory.path().join("acpilotd.jsonl");
        std::fs::write(&path, "one\n").expect("write log");
        let answer = tail(&path, 5);
        assert_eq!(answer.lines, ["one"]);
        assert!(!answer.truncated);

        let missing = tail(&directory.path().join("absent.jsonl"), 5);
        assert!(missing.lines.is_empty());
        assert!(!missing.truncated);
        assert!(missing.path.ends_with("absent.jsonl"));
    }
}
