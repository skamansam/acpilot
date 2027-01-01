//! The language servers this daemon can ask, and whether one is installed.
//!
//! `GET /v1/files/references` has two sources. A server that is running knows scope —
//! two functions called `new` are two functions — while a parse-tree search knows
//! only spelling. So a references request that names a caret asks the server first,
//! and the grammar search is the fallback for a workspace whose language has no
//! server installed.
//!
//! # Which server
//!
//! Detected, not configured: the ones `site/src/content/docs/developers/measurements/lsp-servers.md` measured, found on
//! `PATH`. That is the same posture the language-servers page states for v0.1 — detect
//! what is installed and do not fetch anything — and it is why nothing here downloads
//! a server, installs a package, or reads a trust database.
//!
//! # One session per language
//!
//! A server indexes a project once and answers from that index. Spawning one per
//! request would pay the index on every keystroke, so a session is started on first
//! use and kept. A session that fails is remembered as absent: a server that will not
//! start must not become a spawn attempt per request, and installing it later asks
//! for a daemon restart, which is the same trade every supervisor in this product
//! makes.
//!
//! # And stopped by the daemon
//!
//! Kept means kept until the process ends, and nothing else ends it: [`Servers::shutdown`]
//! is what the daemon calls on its way out, because a dropped router is not a dead
//! child. A language server with an index is tens of megabytes and holds the source
//! files open; leaving one behind per launch is a leak a person notices in `ps`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use acpilot_lsp::client::{CancelToken, ClientError};
use acpilot_lsp::position::PositionEncoding;
use acpilot_lsp::session::{CompletionItem, Location, Session, SessionError};
use tokio::sync::Mutex;

use crate::helper::{Connections, Transport};

/// The servers this build knows how to start, by language.
///
/// Three fields per entry: the language id LSP uses, the program, and its arguments.
/// The list is deliberately short and every entry was measured end to end in the
/// P0-7 notes; a longer list of guesses would be a longer list of hangs.
/// How many times a cold server is asked before an empty answer is believed.
///
/// Twenty quarter-seconds is five, which is longer than `rust-analyzer` takes to index
/// the fixtures in `site/src/content/docs/developers/measurements/lsp-servers.md` on a warm cache and short enough that a
/// panel waiting on it still feels like a panel. The size of the workspace is the real
/// variable here; a monorepo's first index is minutes, and this is not where that is
/// solved.
const COLD_ATTEMPTS: usize = 20;

/// The pause between those attempts.
const COLD_PAUSE: Duration = Duration::from_millis(250);

/// How long a server may sit without a question before the daemon stops it.
///
/// Kept sessions are what make the second references request one round trip, and an
/// idle one is a process holding its index resident — `rust-analyzer` on this
/// repository is hundreds of megabytes with the source files open. Five minutes is
/// longer than the pause between two passes over the same file and shorter than
/// getting a coffee.
///
/// A constant rather than a preference: a server that starts again on the next ask
/// costs a few seconds, which is a pause, and the number that decides how much RAM a
/// daemon holds should not need a config file to be safe.
pub const IDLE_TIMEOUT: Duration = Duration::from_secs(300);

/// How long a server may take to publish what is wrong with a document.
///
/// A publish is pushed, not answered, and the wait is the index: `rust-analyzer` on
/// this repository answers in well under a second once it is warm and takes tens of
/// seconds on a cold cache. Ten is the point where a panel waiting on it is still a
/// panel rather than a hang, and a file that is genuinely quiet answers empty either
/// way.
pub const DIAGNOSTICS_WAIT: Duration = Duration::from_secs(10);

/// How often the daemon looks for one.
///
/// A tenth of [`IDLE_TIMEOUT`], so a server is stopped between five and five and a
/// half minutes after its last question rather than up to a whole timeout late, and
/// the sweep is one lock and one timestamp comparison per language.
pub const IDLE_SWEEP: Duration = Duration::from_secs(30);

/// How often the daemon looks for a publish nobody asked for.
///
/// A publish is pushed and costs nothing to look for: the transport's pump fills a
/// queue whether or not anybody reads it, so this is one lock and one `try_recv` per
/// running server. A quarter of a second is short enough that a gutter that was
/// waiting on a background index fills in as it finishes rather than at the next
/// keystroke, and long enough that an idle daemon is not busy.
pub const DIAGNOSTICS_POLL: Duration = Duration::from_millis(250);

pub const SERVERS: &[(&str, &str, &[&str])] = &[
    ("rust", "rust-analyzer", &[]),
    ("python", "pyright-langserver", &["--stdio"]),
    ("typescript", "typescript-language-server", &["--stdio"]),
    ("javascript", "typescript-language-server", &["--stdio"]),
];

/// One server this daemon may start: the build's, or an activated extension's.
///
/// Owned rather than `&'static str` because a preset arrives from disk: its command,
/// arguments and languages are read from an `lsp.toml` in a pack, and a table that
/// could only hold constants could not show what a profile activated.
#[derive(Debug, Clone)]
pub struct Entry {
    /// The LSP language id, which is also the key a session is kept under.
    pub language: String,
    /// The program to spawn.
    pub program: String,
    /// Arguments, in order.
    pub args: Vec<String>,
    /// The extension that introduced the row, or `None` for this build's own.
    pub extension: Option<String>,
    /// A managed install whose executable no longer hashes to the digest the
    /// install recorded. It still outranks `PATH`, and it is not started.
    pub untrusted: bool,
}

impl Entry {
    fn built_in(language: &str, program: &str, args: &[&str]) -> Self {
        Self {
            language: language.to_owned(),
            program: program.to_owned(),
            args: args.iter().map(|arg| (*arg).to_owned()).collect(),
            extension: None,
            untrusted: false,
        }
    }
}

/// The build's row for `language`, when it has one.
fn built_in_entry(language: &str) -> Option<Entry> {
    SERVERS
        .iter()
        .find(|(id, _, _)| *id == language)
        .map(|(id, program, args)| Entry::built_in(id, program, args))
}

/// A server `acpilot lsp install` placed under `<data>/lsp`, when it answers
/// `language`.
///
/// Managed installs outrank `PATH` (ADR 0014): a person who asked for a specific
/// checked archive meant that binary, and a different program under the same name
/// on `PATH` would silently replace it. The executable is an absolute path, so the
/// resolver does not search for it at all.
///
/// The newest version directory wins. Version strings are the project's, so this is
/// a lexicographic choice within one id; it is stable and needs no version parser,
/// and a catalog that publishes a version out of order is a review bug.
fn managed_entry(language: &str) -> Option<Entry> {
    managed_entry_for_at(&acpilot_profile::data_dir().join("lsp"), language, None)
}

/// The managed install of one catalog `id` that answers `language`.
fn managed_entry_for(language: &str, id: &str) -> Option<Entry> {
    managed_entry_for_at(&acpilot_profile::data_dir().join("lsp"), language, Some(id))
}

/// [`managed_entry`] against an explicit root, so a test names its own installs.
#[cfg(test)]
fn managed_entry_at(root: &std::path::Path, language: &str) -> Option<Entry> {
    managed_entry_for_at(root, language, None)
}

/// Managed installs under `root`, optionally restricted to one catalog id.
fn managed_entry_for_at(root: &std::path::Path, language: &str, id: Option<&str>) -> Option<Entry> {
    let mut newest: Option<(String, Entry)> = None;
    let servers = std::fs::read_dir(root).ok()?;
    for server in servers.flatten() {
        if id.is_some_and(|id| server.file_name().to_str() != Some(id)) {
            continue;
        }
        let versions = std::fs::read_dir(server.path()).ok();
        for version in versions.into_iter().flatten().flatten() {
            let targets = std::fs::read_dir(version.path()).ok();
            for target in targets.into_iter().flatten().flatten() {
                let manifest = target.path().join("install.json");
                let Ok(text) = std::fs::read_to_string(&manifest) else {
                    continue;
                };
                let Ok(record) = serde_json::from_str::<serde_json::Value>(&text) else {
                    continue;
                };
                let answers = record
                    .get("languages")
                    .and_then(serde_json::Value::as_array)
                    .is_some_and(|languages| {
                        languages
                            .iter()
                            .filter_map(serde_json::Value::as_str)
                            .any(|named| named == language)
                    });
                if !answers {
                    continue;
                }
                let Some(program) = record.get("executable").and_then(serde_json::Value::as_str)
                else {
                    continue;
                };
                let Some(version) = record.get("version").and_then(serde_json::Value::as_str)
                else {
                    continue;
                };
                let args = record
                    .get("args")
                    .and_then(serde_json::Value::as_array)
                    .map(|args| {
                        args.iter()
                            .filter_map(serde_json::Value::as_str)
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default();
                // The install recorded the executable's digest. A file replaced
                // after the install is a different program: the pin is what makes
                // the install an approval of bytes rather than of a path.
                let untrusted = record
                    .get("sha256")
                    .and_then(serde_json::Value::as_str)
                    .is_none_or(|expected| {
                        crate::trust::program_fingerprint(program).as_deref() != Some(expected)
                    });
                let entry = Entry {
                    language: language.to_owned(),
                    program: program.to_owned(),
                    args,
                    extension: None,
                    untrusted,
                };
                if newest
                    .as_ref()
                    .is_none_or(|(known, _)| version > known.as_str())
                {
                    newest = Some((version.to_owned(), entry));
                }
            }
        }
    }
    newest.map(|(_, entry)| entry)
}

/// What a server answered, and the encoding its columns are counted in.
#[derive(Debug)]
pub struct Answer {
    /// The command that answered, for a log line or a status line.
    pub program: String,
    /// The encoding every `character` in [`Answer::locations`] is counted in.
    pub encoding: PositionEncoding,
    /// Where the name is used, in the server's own spelling.
    pub locations: Vec<Location>,
}

/// The style options a formatter is asked to format with.
///
/// A struct rather than two booleans in the call: the pair travels together, and a
/// call site that named only one of them would be a formatter asked with the
/// other's default.
#[derive(Debug, Clone, Copy)]
pub struct FormatOptions {
    /// Columns per tab stop.
    pub tab_width: u8,
    /// Insert spaces rather than tabs.
    pub insert_spaces: bool,
}

/// What a formatter did, and the encoding its edit positions are counted in.
#[derive(Debug)]
pub struct Formatted {
    /// The command that answered.
    pub program: String,
    /// The encoding every position in [`Formatted::edits`] is counted in.
    pub encoding: PositionEncoding,
    /// The edits, in the server's order.
    pub edits: Vec<acpilot_lsp::session::FormatEdit>,
}

/// What a server said is wrong with a document, and the encoding it said it in.
#[derive(Debug)]
pub struct Problems {
    /// The command that answered, for a log line or a status line.
    pub program: String,
    /// The encoding every `character` in [`Problems::items`] is counted in.
    pub encoding: PositionEncoding,
    /// The problems themselves, in the server's order.
    pub items: Vec<acpilot_lsp::session::Problem>,
}

/// What a server said about the token under the caret.
#[derive(Debug)]
pub struct HoverAnswer {
    /// The command that answered, for a log line.
    pub program: String,
    /// The encoding the server chose.
    pub encoding: PositionEncoding,
    /// The text to show, when the server has something.
    pub contents: Option<String>,
}

/// What a server offered for a completion at the caret.
#[derive(Debug)]
pub struct CompletionAnswer {
    /// The command that answered, for a log line.
    pub program: String,
    /// The encoding the server chose.
    pub encoding: PositionEncoding,
    /// The rows the server offered, in its order.
    pub items: Vec<CompletionItem>,
}

/// What a server published about a document without being asked.
///
/// A path rather than a URI, because a workspace root is a path and the comparison
/// that matters is whether the document is inside it — the session was handed the path
/// when it opened the document, so it is the one place the two spellings meet.
#[derive(Debug, Clone)]
pub struct Pushed {
    /// The document, as the daemon opened it.
    pub path: PathBuf,
    /// The version the problems are about, when the server names one.
    pub version: Option<i64>,
    /// The command that published, for the frame's `server` field.
    pub program: String,
    /// The encoding every `character` in [`Pushed::items`] is counted in.
    pub encoding: PositionEncoding,
    /// The problems themselves, in the server's order.
    pub items: Vec<acpilot_lsp::session::Problem>,
}

/// The sessions this daemon has started, one per language.
///
/// `Debug` is written out rather than derived: a [`Session`] owns pipes and a child
/// process, and the only fact worth printing is which languages have one running.
/// Where a session runs: this daemon's machine, or a workspace's host.
#[derive(Debug, Clone)]
pub enum Where {
    /// The daemon's own filesystem.
    Local,
    /// A host reached through its helper.
    Remote {
        /// The transport that reaches it.
        transport: Transport,
        /// The host id, for a key and a message.
        host: String,
    },
}

/// A workspace root and the machine it is on.
///
/// Two spellings of one directory, kept together because they must not be confused: the
/// path a server is started in is the host's, and a `Path` resolved on this daemon is
/// the wrong string to hand a server on another machine.
#[derive(Debug, Clone)]
pub struct Place {
    /// The root, in the spelling of the machine the server runs on.
    pub root: PathBuf,
    /// Which machine that is.
    pub at: Where,
}

impl Place {
    /// The id a session for `language` is kept under.
    ///
    /// A local key is the language alone, so a daemon with no remote workspaces keeps
    /// the one-session-per-language behaviour it had; a remote key names the host and the
    /// root, because two workspaces on one host are two indexes.
    fn key(&self, language: &str) -> String {
        match &self.at {
            Where::Local => language.to_owned(),
            Where::Remote { host, .. } => {
                format!("{host}\u{0}{}\u{0}{language}", self.root.display())
            }
        }
    }
}

/// The in-flight hover and completion request per document.
///
/// A cursor move sends a new position request for the same document. The new
/// request cancels the old one before it waits for the session lock, so the server
/// can stop the work nobody is waiting for.
#[derive(Default)]
struct PositionRequests {
    next: u64,
    in_flight: HashMap<String, (u64, CancelToken)>,
}

impl PositionRequests {
    fn begin(&mut self, document: &str) -> (u64, CancelToken) {
        self.next += 1;
        let id = self.next;
        let token = CancelToken::new();
        if let Some((_, previous)) = self
            .in_flight
            .insert(document.to_owned(), (id, token.clone()))
        {
            previous.cancel();
        }
        (id, token)
    }

    fn finish(&mut self, document: &str, id: u64) {
        if self
            .in_flight
            .get(document)
            .is_some_and(|(current, _)| *current == id)
        {
            self.in_flight.remove(document);
        }
    }
}

#[derive(Default)]
pub struct Servers {
    sessions: Mutex<HashMap<String, Option<Running>>>,
    /// The in-flight position request for each document.
    position_requests: Mutex<PositionRequests>,
    /// Rows the profile's activated extensions contribute, by language.
    ///
    /// Kept apart from [`SERVERS`] rather than merged into it: the build's rows are
    /// constants and a profile's are read from disk, and looking here first is what
    /// makes an activated extension sit above a built-in without rewriting what the
    /// binary shipped. Empty until [`Servers::register`] is called, so a daemon with
    /// no activation behaves as it did.
    activated: Mutex<Vec<Entry>>,
    /// The pins a person recorded, by program.
    ///
    /// Carried beside the rows because the refusal happens where a server starts,
    /// and a pin changes between two questions: approving one has to take effect on
    /// the next request without a restart, and a file that changed under an approved
    /// name has to stop starting one.
    pins: Mutex<HashMap<String, String>>,
    /// The server a person selected for each language in the language-server badge.
    ///
    /// Keyed by language, like the sessions. An id resolves to a managed catalog
    /// install first, then a matching built-in or preset row.
    chosen: Mutex<HashMap<String, String>>,
}

/// A started server and what the daemon knows about its use.
///
/// The clock lives here rather than on [`Session`] because "when was this last
/// asked" is the registry's question: a session answers, and a registry decides that
/// a session nobody has asked is a process to stop.
struct Running {
    session: Session,
    /// The command that runs, for a status line or a log.
    program: String,
    /// The helper process, when this session runs on a host.
    ///
    /// Dropped with the session, which is what closes the far side and ends the
    /// server there; a `Session` on its own has no process to close.
    _remote: Option<crate::lsp_remote::RemoteHandle>,
    last_used: Instant,
    /// The length of the last `textDocument/references` call that answered, without
    /// the retries a cold index needs. What a status line reports is the round trip,
    /// because the index is paid once and the round trip is paid per keystroke.
    round_trip: Option<Duration>,
    /// How many questions this session has answered.
    requests: u64,
}

impl std::fmt::Debug for Servers {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let live = self.sessions.try_lock().ok().map(|sessions| {
            sessions
                .iter()
                .filter(|(_, session)| session.is_some())
                .map(|(language, _)| language.clone())
                .collect::<Vec<_>>()
        });
        formatter
            .debug_struct("Servers")
            .field("running", &live)
            .finish()
    }
}

impl Servers {
    /// A registry that has started nothing yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Replace the rows the profile's activated extensions contribute.
    ///
    /// Replacement, not accumulation: this runs again after a save or a pack is
    /// deactivated, and a row whose pack went away has to disappear as completely as
    /// a newly activated one appears. Callers order the rows by preset id, so a
    /// language two packs name keeps the first — two packs owning one language is a
    /// manifest bug, and the answer must not depend on install order.
    ///
    /// The pins travel with the rows for the same reason: a row without its pin is a
    /// file a person approved that the daemon would start anyway, and a pin without
    /// its row is a hash with nothing to check.
    pub async fn register(&self, entries: Vec<Entry>, pins: HashMap<String, String>) {
        *self.activated.lock().await = entries;
        *self.pins.lock().await = pins;
    }

    /// Remember which server a person selected for `language`.
    pub async fn choose(&self, language: &str, id: &str) {
        self.chosen
            .lock()
            .await
            .insert(language.to_owned(), id.to_owned());
    }

    /// The selected server id for `language`, when one was chosen.
    pub async fn chosen(&self, language: &str) -> Option<String> {
        self.chosen.lock().await.get(language).cloned()
    }

    /// The row for `language`: the selected server, else an activated
    /// extension's, else the newest managed install, else this build's.
    async fn entry(&self, language: &str) -> Option<Entry> {
        let chosen = self.chosen.lock().await.get(language).cloned();
        let activated = self.activated.lock().await;
        if let Some(id) = chosen.as_deref()
            && let Some(entry) = resolved_selection(language, id, &activated)
        {
            return Some(entry);
        }
        if let Some(entry) = activated.iter().find(|entry| entry.language == language) {
            return Some(entry.clone());
        }
        drop(activated);
        managed_entry(language).or_else(|| built_in_entry(language))
    }

    /// Ask the server for `language` where the name at `offset` in `text` is used.
    ///
    /// `None` means no server answered — none is installed, it would not start, or it
    /// failed the question — and the caller falls back to its own search. A failure is
    /// not an error to serve: references are a list, and an empty one with a reason is
    /// worse than the parse tree's answer.
    pub async fn references(
        &self,
        language: &str,
        place: &Place,
        connections: &Arc<Connections>,
        path: &Path,
        text: &str,
        offset: usize,
    ) -> Option<Answer> {
        let entry = self.entry(language).await?;
        let language = entry.language.as_str();
        let program = entry.program.clone();
        let key = place.key(language);
        let mut sessions = self.sessions.lock().await;
        let pins = self.pins.lock().await.clone();
        let running = running(&mut sessions, &entry, place, connections, &pins).await?;
        // Marked used before the question rather than after the answer: the first
        // question is the index, and a sweep that stopped a server in the middle of
        // one would make the next keystroke pay for it a second time.
        running.last_used = Instant::now();
        running.requests += 1;

        // The caret's line and column are the server's encoding, and only the server
        // knows which one it picked: the conversion happens here, once it has. The
        // offset arrives counted in characters, because that is the editor's unit for
        // a caret and the request is about the character under it.
        let encoding = running.session.encoding();
        let index = acpilot_lsp::LineIndex::new(text);
        let position = index.position(text, byte_offset(text, offset), encoding)?;

        if let Err(error) = running.session.open(path, language, text).await {
            tracing::debug!(server = program, %error, "language server lost the document");
            // A session whose transport broke is not reusable: drop it so the next
            // request starts a fresh one rather than failing forever.
            sessions.insert(key.clone(), None);
            return None;
        }

        // A cold server answers `[]` until it has indexed the document it was just
        // handed, so an empty answer is only believed once the session has answered
        // with something or the attempts run out. The first question pays for the
        // index; later ones are one round trip.
        let mut attempts = 0;
        loop {
            attempts += 1;
            let asked = Instant::now();
            match running.session.references(path, position).await {
                Ok(locations) if !locations.is_empty() => {
                    running.session.mark_warm();
                    running.round_trip = Some(asked.elapsed());
                    running.last_used = Instant::now();
                    return Some(Answer {
                        program,
                        encoding,
                        locations,
                    });
                }
                Ok(locations) => {
                    if running.session.warm() || attempts == COLD_ATTEMPTS {
                        running.round_trip = Some(asked.elapsed());
                        running.last_used = Instant::now();
                        return Some(Answer {
                            program: program.clone(),
                            encoding,
                            locations,
                        });
                    }
                    tokio::time::sleep(COLD_PAUSE).await;
                }
                Err(error) => {
                    tracing::debug!(server = program, %error, "references failed");
                    sessions.insert(key.clone(), None);
                    return None;
                }
            }
        }
    }

    /// What the server for `language` says about the token under the caret.
    ///
    /// `None` means no server answered, a server failed the question, or a newer
    /// cursor position cancelled this request. A hover with no contents is `Some`
    /// with `contents` absent, because that is an answer rather than a failure.
    pub async fn hover(
        &self,
        language: &str,
        place: &Place,
        connections: &Arc<Connections>,
        path: &Path,
        text: &str,
        offset: usize,
    ) -> Option<HoverAnswer> {
        let entry = self.entry(language).await?;
        let language = entry.language.as_str();
        let program = entry.program.clone();
        let key = place.key(language);
        let document = format!("{key}\u{0}{}", path.display());
        let (slot, cancel) = self.position_requests.lock().await.begin(&document);
        let mut sessions = self.sessions.lock().await;
        let pins = self.pins.lock().await.clone();
        let Some(running) = running(&mut sessions, &entry, place, connections, &pins).await else {
            self.position_requests.lock().await.finish(&document, slot);
            return None;
        };
        running.last_used = Instant::now();
        running.requests += 1;
        let encoding = running.session.encoding();
        let index = acpilot_lsp::LineIndex::new(text);
        let Some(position) = index.position(text, byte_offset(text, offset), encoding) else {
            self.position_requests.lock().await.finish(&document, slot);
            return None;
        };
        if let Err(error) = running.session.open(path, language, text).await {
            tracing::debug!(server = program, %error, "language server lost the document");
            sessions.insert(key.clone(), None);
            self.position_requests.lock().await.finish(&document, slot);
            return None;
        }
        let answer = match running.session.hover(path, position, &cancel).await {
            Ok(contents) => Some(HoverAnswer {
                program: program.clone(),
                encoding,
                contents,
            }),
            Err(SessionError::Client(ClientError::Cancelled(_))) => None,
            Err(error) => {
                tracing::debug!(server = program, %error, "hover failed");
                sessions.insert(key.clone(), None);
                None
            }
        };
        drop(sessions);
        self.position_requests.lock().await.finish(&document, slot);
        answer
    }

    /// What the server for `language` offers for a completion at the caret.
    ///
    /// `None` means no server answered, a server failed the question, or a newer
    /// cursor position cancelled this request. A completion with no items is
    /// `Some` with an empty list, because that is an answer rather than a failure.
    pub async fn completion(
        &self,
        language: &str,
        place: &Place,
        connections: &Arc<Connections>,
        path: &Path,
        text: &str,
        offset: usize,
    ) -> Option<CompletionAnswer> {
        let entry = self.entry(language).await?;
        let language = entry.language.as_str();
        let program = entry.program.clone();
        let key = place.key(language);
        let document = format!("{key}\u{0}{}", path.display());
        let (slot, cancel) = self.position_requests.lock().await.begin(&document);
        let mut sessions = self.sessions.lock().await;
        let pins = self.pins.lock().await.clone();
        let Some(running) = running(&mut sessions, &entry, place, connections, &pins).await else {
            self.position_requests.lock().await.finish(&document, slot);
            return None;
        };
        running.last_used = Instant::now();
        running.requests += 1;
        let encoding = running.session.encoding();
        let index = acpilot_lsp::LineIndex::new(text);
        let Some(position) = index.position(text, byte_offset(text, offset), encoding) else {
            self.position_requests.lock().await.finish(&document, slot);
            return None;
        };
        if let Err(error) = running.session.open(path, language, text).await {
            tracing::debug!(server = program, %error, "language server lost the document");
            sessions.insert(key.clone(), None);
            self.position_requests.lock().await.finish(&document, slot);
            return None;
        }
        let answer = match running.session.completion(path, position, &cancel).await {
            Ok(items) => Some(CompletionAnswer {
                program: program.clone(),
                encoding,
                items,
            }),
            Err(SessionError::Client(ClientError::Cancelled(_))) => None,
            Err(error) => {
                tracing::debug!(server = program, %error, "completion failed");
                sessions.insert(key.clone(), None);
                None
            }
        };
        drop(sessions);
        self.position_requests.lock().await.finish(&document, slot);
        answer
    }

    /// What the server for `language` says is wrong with `path`.
    ///
    /// `None` means nothing answered — no server for the language, none installed, or
    /// one that failed — which is the same answer [`Servers::references`] gives, and
    /// for the same reason: a clean file and an unasked question both read as no
    /// problems, and a file nobody could check is not a file with none.
    ///
    /// The document is the text that was handed over, not the file on disk: an editor
    /// that has typed half a line wants the problems that half a line has.
    pub async fn diagnostics(
        &self,
        language: &str,
        place: &Place,
        connections: &Arc<Connections>,
        path: &Path,
        text: &str,
    ) -> Option<Problems> {
        let entry = self.entry(language).await?;
        let language = entry.language.as_str();
        let program = entry.program.clone();
        let key = place.key(language);
        let mut sessions = self.sessions.lock().await;
        let pins = self.pins.lock().await.clone();
        let running = running(&mut sessions, &entry, place, connections, &pins).await?;
        running.last_used = Instant::now();
        running.requests += 1;
        let encoding = running.session.encoding();

        if let Err(error) = running.session.open(path, language, text).await {
            tracing::debug!(server = program, %error, "language server lost the document");
            sessions.insert(key.clone(), None);
            return None;
        }
        match running.session.diagnostics(path, DIAGNOSTICS_WAIT).await {
            Ok(items) => {
                running.last_used = Instant::now();
                Some(Problems {
                    program,
                    encoding,
                    items,
                })
            }
            Err(error) => {
                tracing::debug!(server = program, %error, "diagnostics failed");
                sessions.insert(key.clone(), None);
                None
            }
        }
    }

    /// Ask the server for `language` to format a buffer.
    ///
    /// `None` means nothing answered — no server for the language, none installed,
    /// or one that failed — and the caller saves the buffer unchanged. A server that
    /// answered with no edits is `Some`, because "already formatted" is an answer
    /// and "nobody looked" is not.
    pub async fn format(
        &self,
        language: &str,
        place: &Place,
        connections: &Arc<Connections>,
        path: &Path,
        text: &str,
        options: FormatOptions,
    ) -> Option<Formatted> {
        let entry = self.entry(language).await?;
        let language = entry.language.as_str();
        let program = entry.program.clone();
        let key = place.key(language);
        let mut sessions = self.sessions.lock().await;
        let pins = self.pins.lock().await.clone();
        let running = running(&mut sessions, &entry, place, connections, &pins).await?;
        running.last_used = Instant::now();
        running.requests += 1;
        let encoding = running.session.encoding();
        if let Err(error) = running.session.open(path, language, text).await {
            tracing::debug!(server = program, %error, "language server lost the document");
            sessions.insert(key.clone(), None);
            return None;
        }
        match running
            .session
            .format(
                path,
                u32::from(options.tab_width.max(1)),
                options.insert_spaces,
            )
            .await
        {
            Ok(edits) => {
                running.last_used = Instant::now();
                Some(Formatted {
                    program,
                    encoding,
                    edits,
                })
            }
            Err(error) => {
                tracing::debug!(server = program, %error, "formatting failed");
                sessions.insert(key.clone(), None);
                None
            }
        }
    }

    /// Take what the servers published since this was last called.
    ///
    /// The daemon's language server answers a question when it is asked one, and a
    /// server with an index also speaks on its own: `rust-analyzer` publishes again
    /// when a background check finishes, and a pane that only heard about problems it
    /// asked for would keep a stale gutter until the next save. Nothing here asks
    /// anything — it empties the queue the transport has been filling and hands back
    /// what was in it.
    ///
    /// Concurrent calls are fine: they queue on the registry's lock, and a duplicate
    /// drain is a drain that finds nothing.
    pub async fn drain_published(&self) -> Vec<Pushed> {
        let mut sessions = self.sessions.lock().await;
        let mut pushed = Vec::new();
        for slot in sessions.values_mut() {
            let Some(running) = slot.as_mut() else {
                continue;
            };
            let program = running.program.clone();
            let encoding = running.session.encoding();
            for published in running.session.drain_published() {
                pushed.push(Pushed {
                    path: published.path,
                    version: published.version,
                    program: program.clone(),
                    encoding,
                    items: published.problems,
                });
            }
        }
        pushed
    }

    /// Stop every server this daemon started.
    ///
    /// A session outlives its last question on purpose, and nothing else ends it:
    /// dropping the registry when the router goes away looks like it would, and it
    /// does not — the terminal mirror and the settings watch each hold an [`AppState`]
    /// clone in a task that outlives `serve`, so the `Arc<Servers>` never reaches zero
    /// and the child keeps its index resident. Measured on 2026-11-02: every daemon
    /// that had answered a references request left one `rust-analyzer` behind.
    ///
    /// Concurrently, because a stop is a request, a notification and a wait: one
    /// wedged server must not add its timeout to the one queued behind it. A server
    /// that will not stop is killed by [`Session::shutdown`], and a `Session` dropped
    /// without one is killed by the transport's `kill_on_drop`, so this is the polite
    /// path rather than the only one.
    ///
    /// [`AppState`]: crate::AppState
    pub async fn shutdown(&self) {
        let started: Vec<Running> = {
            let mut sessions = self.sessions.lock().await;
            sessions
                .drain()
                .filter_map(|(_, running)| running)
                .collect()
        };
        if started.is_empty() {
            return;
        }
        futures::future::join_all(started.into_iter().map(|mut running| async move {
            running.session.shutdown().await;
            tracing::debug!(server = %running.program, "language server stopped");
            drop(running);
        }))
        .await;
    }

    /// Stop the servers nothing has asked in `idle`.
    ///
    /// A session is kept for the next question, and a person who walks away has no
    /// next question: an idle `rust-analyzer` is its index resident, which is the
    /// difference between a daemon and a leak with a socket. The entry is removed
    /// rather than emptied, so the next request starts a fresh server instead of
    /// finding a hole where one used to be.
    ///
    /// Returns what was stopped, in whatever order the map yielded it: a set, for a
    /// log line and for a test.
    pub async fn stop_idle(&self, idle: Duration) -> Vec<String> {
        let now = Instant::now();
        let stopped: Vec<Running> = {
            let mut sessions = self.sessions.lock().await;
            let idle_now: Vec<String> = sessions
                .iter()
                .filter(|(_, slot)| {
                    slot.as_ref()
                        .is_some_and(|running| now.duration_since(running.last_used) >= idle)
                })
                .map(|(key, _)| key.clone())
                .collect();
            idle_now
                .into_iter()
                .filter_map(|key| sessions.remove(&key).flatten())
                .collect()
        };
        if stopped.is_empty() {
            return Vec::new();
        }
        let languages: Vec<String> = stopped
            .iter()
            .map(|running| running.program.clone())
            .collect();
        futures::future::join_all(stopped.into_iter().map(|mut running| async move {
            running.session.shutdown().await;
            tracing::debug!(server = %running.program, "idle language server stopped");
            drop(running);
        }))
        .await;
        languages
    }

    /// What this daemon knows about its servers, one row per language it can start.
    ///
    /// A language with no session is [`ServerState::running`] `None`, which is a fact
    /// rather than an error: a server that was never started, one an idle sweep
    /// stopped, and one that would not start all look the same from outside, and
    /// `installed` is the one thing that tells the last of those apart.
    pub async fn status(&self) -> Vec<ServerState> {
        let now = Instant::now();
        let activated = self.activated.lock().await;
        let chosen = self.chosen.lock().await;
        let sessions = self.sessions.lock().await;
        let row = |language: &str, program: &str, args: &[&str]| {
            chosen
                .get(language)
                .and_then(|id| resolved_selection(language, id, &activated))
                .or_else(|| {
                    activated
                        .iter()
                        .find(|entry| entry.language == language)
                        .cloned()
                })
                .or_else(|| managed_entry(language))
                .unwrap_or_else(|| Entry::built_in(language, program, args))
        };
        let mut states: Vec<ServerState> = SERVERS
            .iter()
            .map(|(language, program, args)| row(language, program, args))
            .map(|entry| state_of(&sessions, now, entry))
            .collect();
        // A language only an activated extension names: after the build's rows,
        // because the list reads "what this build knows" and then "what the profile
        // added", and a client that knew the first list still finds it at the head.
        states.extend(
            activated
                .iter()
                .filter(|entry| built_in_entry(&entry.language).is_none())
                .cloned()
                .map(|entry| state_of(&sessions, now, entry)),
        );
        states
    }
}

/// Resolve a chosen server id to a managed install, a matching preset, or a
/// matching built-in row.
fn resolved_selection(language: &str, id: &str, activated: &[Entry]) -> Option<Entry> {
    if let Some(entry) = managed_entry_for(language, id) {
        return Some(entry);
    }
    if let Some(entry) = activated
        .iter()
        .find(|entry| entry.language == language && entry.program == id)
    {
        return Some(entry.clone());
    }
    built_in_entry(language).filter(|entry| entry.program == id)
}

/// The server behind `id`, started if it is not running.
///
/// One place rather than one per question, because both questions pay the same index
/// and both have to make the same decisions: whether a server exists for the
/// language, whether its bytes are still the ones a person approved, whether it is
/// installed, and whether a failed one is retried (it is not — see the module note).
async fn running<'a>(
    sessions: &'a mut HashMap<String, Option<Running>>,
    entry: &Entry,
    place: &Place,
    connections: &Arc<Connections>,
    pins: &HashMap<String, String>,
) -> Option<&'a mut Running> {
    let language = entry.language.as_str();
    let program = entry.program.as_str();
    let key = place.key(language);
    if !sessions.contains_key(&key) {
        if entry.untrusted {
            tracing::warn!(
                server = program,
                "refusing to start a managed language server whose bytes changed since the install"
            );
            return None;
        }
        // The pin is the gate, and it is checked here rather than at each question so
        // no route can start a changed program by forgetting to ask. A remote server's
        // bytes are the host's to hash, so the check is local-only.
        let approved = match &place.at {
            Where::Local => pin_allows(program, pins.get(program).map(String::as_str)),
            Where::Remote { .. } => true,
        };
        if !approved {
            tracing::warn!(
                server = program,
                "refusing to start a language server whose bytes changed since it was approved"
            );
            return None;
        }
        let args = entry.args.clone();
        // A local server is only offered when it is installed; a remote one is the
        // host's to have, and the refusal there names the program the host could not run.
        let started = match &place.at {
            Where::Local => {
                if installed(program) {
                    Session::start(program, &args, &place.root)
                        .await
                        .ok()
                        .map(|session| (session, None))
                } else {
                    None
                }
            }
            Where::Remote { transport, .. } => {
                let root = place.root.to_string_lossy().into_owned();
                match crate::lsp_remote::start(
                    Arc::clone(connections),
                    transport.clone(),
                    program,
                    args.clone(),
                    root,
                )
                .await
                {
                    Ok((session, handle)) => Some((session, Some(handle))),
                    Err(error) => {
                        tracing::debug!(server = program, %error, "language server did not start on the host");
                        None
                    }
                }
            }
        };
        match &started {
            Some((session, _)) => {
                tracing::debug!(server = program, encoding = %session.encoding(), "language server ready");
            }
            None => tracing::debug!(server = program, "language server did not start"),
        }
        sessions.insert(
            key.clone(),
            started.map(|(session, remote)| Running {
                session,
                program: entry.program.clone(),
                _remote: remote,
                last_used: Instant::now(),
                round_trip: None,
                requests: 0,
            }),
        );
    }
    sessions.get_mut(&key)?.as_mut()
}

/// Whether the bytes behind `program` are still the ones a person approved.
///
/// No pin is not a refusal: the build's own rows are the daemon's, and a pack's server
/// is reported as `untrusted` before it starts (P4.6-7). A pin exists only after
/// somebody answered that question, and then the file has to still hash to what they
/// approved — otherwise replacing the binary under an approved name would be an
/// upgrade nobody reviewed. The check lives here because all three questions
/// (references, diagnostics, formatting) start a server through [`running`].
fn pin_allows(program: &str, pin: Option<&str>) -> bool {
    match pin {
        None => true,
        Some(pin) => crate::trust::program_fingerprint(program).as_deref() == Some(pin),
    }
}

/// One language this build can start, as `GET /v1/lsp/servers` reports it.
#[derive(Debug, Clone)]
pub struct ServerState {
    /// The LSP language id, which is also the key a session is kept under.
    pub language: String,
    /// The program that would be spawned.
    pub program: String,
    /// The extension that introduced the row, or `None` for this build's own.
    pub extension: Option<String>,
    /// Whether that program is on this machine's `PATH`.
    pub installed: bool,
    /// The session, when one is running.
    pub running: Option<RunningState>,
}

/// One row of [`Servers::status`], with the session kept under its language.
fn state_of(
    sessions: &HashMap<String, Option<Running>>,
    now: Instant,
    entry: Entry,
) -> ServerState {
    let running = sessions
        .get(entry.language.as_str())
        .and_then(|slot| slot.as_ref())
        .map(|running| RunningState {
            encoding: running.session.encoding(),
            idle: now.duration_since(running.last_used),
            round_trip: running.round_trip,
            requests: running.requests,
        });
    ServerState {
        installed: !entry.untrusted && installed(&entry.program),
        language: entry.language,
        program: entry.program,
        extension: entry.extension,
        running,
    }
}

/// A running session, as reported.
#[derive(Debug, Clone)]
pub struct RunningState {
    /// The encoding the server chose, which its columns are counted in.
    pub encoding: PositionEncoding,
    /// How long since it was last asked.
    pub idle: Duration,
    /// The last `textDocument/references` round trip that answered.
    pub round_trip: Option<Duration>,
    /// How many questions it has been asked.
    pub requests: u64,
}

/// The byte offset of character `characters` in `text`, or the end of the text.
///
/// A caret is a character offset in the pane — `identifier_at` counts characters — and
/// a position is a byte offset, so the conversion happens where the text is, once.
fn byte_offset(text: &str, characters: usize) -> usize {
    text.char_indices()
        .nth(characters)
        .map_or(text.len(), |(byte, _)| byte)
}

/// The extensions that name a language, by LSP language id.
///
/// The map is the routing table rather than this build's roster: an activated pack
/// may name a server for a language the binary has none for, and a `.go` file is only
/// reachable if its extension is read here. A language with no row is not refused —
/// the registry answers no server and the parse tree takes the question — so adding
/// a row costs nothing until something can answer for it.
///
/// The ids are the protocol's own (`c`, `cpp`, `csharp`, `bash`), because a server
/// matches them in `initialize`; an extension in two rows would be a document two
/// servers could judge.
pub const LANGUAGES: &[(&str, &[&str])] = &[
    ("rust", &["rs"]),
    ("python", &["py", "pyi"]),
    ("typescript", &["ts", "tsx", "mts", "cts"]),
    ("javascript", &["js", "jsx", "mjs", "cjs"]),
    ("go", &["go"]),
    ("c", &["c", "h"]),
    ("cpp", &["cc", "cpp", "cxx", "hpp", "hh", "hxx"]),
    ("java", &["java"]),
    ("ruby", &["rb"]),
    ("php", &["php"]),
    ("csharp", &["cs"]),
    ("lua", &["lua"]),
    ("kotlin", &["kt", "kts"]),
    ("swift", &["swift"]),
    ("dart", &["dart"]),
    ("zig", &["zig"]),
    ("haskell", &["hs"]),
    ("elixir", &["ex", "exs"]),
    ("html", &["html", "htm"]),
    ("css", &["css", "scss", "less"]),
    ("json", &["json", "jsonc"]),
    ("yaml", &["yaml", "yml"]),
    ("toml", &["toml"]),
    ("sql", &["sql"]),
    ("bash", &["sh", "bash", "zsh"]),
    ("markdown", &["md", "markdown"]),
];

/// The LSP language id for a path.
///
/// The id and the key in [`SERVERS`] are the same string where the build has a row,
/// which is what lets the route name a language and the registry find a session with
/// it; a pack's row is the same key without a built-in behind it. The last extension
/// decides: `a.rs.bak` is no language, because a save file is not a Rust source.
#[must_use]
pub fn language_of(path: &str) -> Option<&'static str> {
    let extension = path.rsplit('.').next()?.to_ascii_lowercase();
    LANGUAGES
        .iter()
        .find(|(_, extensions)| extensions.contains(&extension.as_str()))
        .map(|(language, _)| *language)
}

/// Whether `program` is on this machine's `PATH`.
///
/// A scan rather than a shell-out: `which` is a second process and a second failure
/// mode, and the answer wanted here is "is there a file with this name on the path",
/// not "what does the shell think". The names to look for are the platform's
/// ([`crate::platform`]), because an extension is a platform fact and the workspace's
/// boundary test says so.
///
/// A program that contains a directory is a path, not a name to search for, so it is
/// checked where it points and does not need `PATH` to exist at all. Joining such a
/// name onto every path entry happens to work on Windows but only when the path is
/// absolute and non-empty, and a declaration that names its own executable is a
/// first-class case, not a lucky one.
#[must_use]
pub fn installed(program: &str) -> bool {
    let names = crate::platform::executable_names(program);
    if Path::new(program).components().count() > 1 {
        return names.iter().any(|name| name.is_file());
    }
    let Some(path) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path).any(|directory| {
        names.iter().any(|name| {
            let candidate = directory.join(name);
            candidate.is_file()
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_language_is_read_off_the_extension() {
        assert_eq!(language_of("src/main.rs"), Some("rust"));
        assert_eq!(language_of("crates/a/src/lib.rs"), Some("rust"));
        assert_eq!(language_of("tool.py"), Some("python"));
        assert_eq!(language_of("app.tsx"), Some("typescript"));
        assert_eq!(language_of("app.mjs"), Some("javascript"));
        assert_eq!(language_of("cmd/server.go"), Some("go"));
        assert_eq!(language_of("src/lib.c"), Some("c"));
        assert_eq!(language_of("include/widget.hpp"), Some("cpp"));
        assert_eq!(language_of("Main.java"), Some("java"));
        assert_eq!(language_of("script.tsx"), Some("typescript"));
        assert_eq!(language_of("README.md"), Some("markdown"));
        assert_eq!(language_of("Makefile"), None);
        assert_eq!(language_of("a.rs.bak"), None, "the last extension decides");
        assert_eq!(
            language_of("Makefile.am"),
            None,
            "an unknown extension is no language"
        );
    }

    #[test]
    fn every_built_in_server_has_a_language_row() {
        for (language, _, _) in SERVERS {
            assert!(
                LANGUAGES.iter().any(|(id, _)| id == language),
                "{language} has a server and no extension a request could route"
            );
        }
    }

    #[test]
    fn a_pin_that_no_longer_matches_refuses_the_program() {
        let directory = tempfile::tempdir().expect("temp dir");
        // A path with a directory in it is resolved where it points on every
        // platform, so the fixture needs no name the OS adds a suffix to.
        let program = directory.path().join("server");
        std::fs::write(&program, b"the bytes that were approved").expect("write");
        let program = program.to_str().expect("utf-8 path");
        let approved = crate::trust::program_fingerprint(program).expect("the file hashes");

        assert!(pin_allows(program, None), "no pin refuses nothing");
        assert!(pin_allows(program, Some(&approved)));

        std::fs::write(program, b"bytes nobody approved").expect("write");
        assert!(
            !pin_allows(program, Some(&approved)),
            "a file that changed under an approved name is a different program"
        );
    }

    #[test]
    fn a_managed_install_whose_digest_changed_is_not_started() {
        let directory = tempfile::tempdir().expect("temp dir");
        let target = directory
            .path()
            .join("rust-analyzer")
            .join("2026-11-16")
            .join("test-target");
        std::fs::create_dir_all(&target).expect("install directory");
        let program = target.join("rust-analyzer");
        std::fs::write(&program, b"the bytes the install verified").expect("write");
        let digest = crate::trust::program_fingerprint(program.to_str().expect("utf-8"))
            .expect("the file hashes");
        std::fs::write(
            target.join("install.json"),
            serde_json::json!({
                "schema": 1,
                "id": "rust-analyzer",
                "name": "rust-analyzer",
                "version": "2026-11-16",
                "target": "test-target",
                "executable": program,
                "args": [],
                "languages": ["rust"],
                "sha256": digest,
            })
            .to_string(),
        )
        .expect("manifest");

        let entry =
            managed_entry_at(directory.path(), "rust").expect("the install names the language");
        assert!(!entry.untrusted);

        std::fs::write(&program, b"bytes nobody installed").expect("tamper");
        let entry = managed_entry_at(directory.path(), "rust")
            .expect("the install is still the selected row");
        assert!(entry.untrusted, "a changed executable is not the install");
    }

    #[test]
    fn a_character_offset_becomes_a_byte_offset() {
        let text = "a日b";
        assert_eq!(byte_offset(text, 0), 0);
        assert_eq!(byte_offset(text, 1), 1, "before 日");
        assert_eq!(byte_offset(text, 2), 4, "before b, three bytes later");
        assert_eq!(byte_offset(text, 3), 5, "the end");
        assert_eq!(byte_offset(text, 99), 5, "past the end is the end");
    }

    #[test]
    fn a_program_that_cannot_be_here_is_not_installed() {
        assert!(!installed("acpilot-no-such-language-server"));
    }

    #[test]
    fn a_program_given_as_a_path_is_installed_at_that_path() {
        let program = std::env::current_exe().expect("the test binary has a path");
        assert!(
            installed(program.to_str().expect("utf-8 path")),
            "the file exists; PATH is not part of that answer"
        );
    }

    // "A program that is on PATH is installed" is asserted in `crate::platform`,
    // per platform: the name a program has on `PATH` is the platform's fact, and the
    // workspace's boundary test says a `cfg` naming one may not stand here.

    #[tokio::test]
    async fn a_new_position_cancels_the_previous_request() {
        let mut requests = PositionRequests::default();
        let (first_id, first) = requests.begin("doc");
        let (second_id, second) = requests.begin("doc");
        assert!(
            first.is_cancelled(),
            "a cursor move cancels the old request"
        );
        assert!(!second.is_cancelled());
        requests.finish("doc", first_id);
        assert!(
            !second.is_cancelled(),
            "a late finish must not remove the newer request"
        );
        requests.finish("doc", second_id);
        assert!(requests.in_flight.is_empty());
        assert_ne!(first_id, second_id);
    }

    /// A stand-in language server over two duplex pipes. It answers `initialize`,
    /// leaves the first `method` request unanswered, and answers the second.
    fn position_stand_in(
        method: &'static str,
    ) -> (
        acpilot_lsp::Server,
        tokio::task::JoinHandle<Vec<serde_json::Value>>,
    ) {
        let (client_side, server_in) = tokio::io::duplex(16 * 1024);
        let (_client_read, client_writer) = tokio::io::split(client_side);
        let (mut server_out, client_in) = tokio::io::duplex(16 * 1024);
        let reader = tokio::io::BufReader::new(client_in);
        let server = acpilot_lsp::Server::attach(reader, client_writer);
        let task = tokio::spawn(async move {
            let mut reader = tokio::io::BufReader::new(server_in);
            let mut seen = Vec::new();
            let mut asked = 0;
            while let Ok(Some(body)) = acpilot_lsp::wire::read_message(&mut reader).await {
                let Ok(message) = serde_json::from_slice::<serde_json::Value>(&body) else {
                    continue;
                };
                seen.push(message.clone());
                let Some(current) = message.get("method").and_then(serde_json::Value::as_str)
                else {
                    continue;
                };
                if current == "initialize" {
                    let answer = serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": message.get("id").cloned().unwrap_or(serde_json::Value::Null),
                        "result": { "capabilities": { "positionEncoding": "utf-8" } }
                    });
                    let body = serde_json::to_vec(&answer).expect("json");
                    let _ = acpilot_lsp::wire::write_message(&mut server_out, &body).await;
                } else if current == method {
                    asked += 1;
                    if asked == 2 {
                        let result = if method == "textDocument/hover" {
                            serde_json::json!({ "contents": { "kind": "markdown", "value": "fn moved()" } })
                        } else {
                            serde_json::json!({
                                "isIncomplete": false,
                                "items": [{ "label": "moved", "kind": 3 }]
                            })
                        };
                        let answer = serde_json::json!({
                            "jsonrpc": "2.0",
                            "id": message.get("id").cloned().unwrap_or(serde_json::Value::Null),
                            "result": result
                        });
                        let body = serde_json::to_vec(&answer).expect("json");
                        let _ = acpilot_lsp::wire::write_message(&mut server_out, &body).await;
                        break;
                    }
                }
            }
            seen
        });
        (server, task)
    }

    struct Fixture {
        servers: Servers,
        _directory: tempfile::TempDir,
        path: PathBuf,
        connections: Arc<Connections>,
        place: Place,
        seen: tokio::task::JoinHandle<Vec<serde_json::Value>>,
    }

    async fn fixture(method: &'static str) -> Fixture {
        let servers = Servers::new();
        let directory = tempfile::tempdir().expect("temp dir");
        let root = directory.path().to_path_buf();
        let path = root.join("src/lib.rs");
        servers
            .register(
                vec![Entry {
                    language: "rust".to_owned(),
                    program: "stand-in".to_owned(),
                    args: Vec::new(),
                    extension: Some("test".to_owned()),
                    untrusted: false,
                }],
                HashMap::new(),
            )
            .await;
        let (server, seen) = position_stand_in(method);
        let session = Session::attach(server, "stand-in", &root)
            .await
            .expect("the handshake completes");
        servers.sessions.lock().await.insert(
            "rust".to_owned(),
            Some(Running {
                session,
                program: "stand-in".to_owned(),
                _remote: None,
                last_used: Instant::now(),
                round_trip: None,
                requests: 0,
            }),
        );
        Fixture {
            servers,
            _directory: directory,
            path,
            connections: Arc::new(Connections::new()),
            place: Place {
                root,
                at: Where::Local,
            },
            seen,
        }
    }

    /// Check that a moved cursor cancels the first request and the cancel names it.
    fn assert_moved_cursor_cancels(method: &str, seen: Vec<serde_json::Value>) {
        let first_id = seen
            .iter()
            .find(|message| message["method"] == method)
            .and_then(|message| message.get("id"))
            .cloned();
        let cancel_id = seen
            .iter()
            .find(|message| message["method"] == "$/cancelRequest")
            .and_then(|message| message.get("params"))
            .and_then(|params| params.get("id"))
            .cloned();
        assert_eq!(
            cancel_id, first_id,
            "the server is told which request the moved cursor cancelled"
        );
    }

    #[tokio::test]
    async fn a_moved_cursor_cancels_an_in_flight_hover() {
        let fixture = fixture("textDocument/hover").await;
        let text = "fn moved() {}\n";
        let (first, second) = tokio::join!(
            fixture.servers.hover(
                "rust",
                &fixture.place,
                &fixture.connections,
                &fixture.path,
                text,
                0
            ),
            fixture.servers.hover(
                "rust",
                &fixture.place,
                &fixture.connections,
                &fixture.path,
                text,
                4
            ),
        );
        assert!(first.is_none(), "a cancelled hover has no answer");
        let second = second.expect("the newer hover answers");
        assert_eq!(second.program, "stand-in");
        assert_eq!(second.contents.as_deref(), Some("fn moved()"));
        assert_moved_cursor_cancels(
            "textDocument/hover",
            fixture.seen.await.expect("the stand-in finishes"),
        );
    }

    #[tokio::test]
    async fn a_moved_cursor_cancels_an_in_flight_completion() {
        let fixture = fixture("textDocument/completion").await;
        let text = "fn moved() {}\n";
        let (first, second) = tokio::join!(
            fixture.servers.completion(
                "rust",
                &fixture.place,
                &fixture.connections,
                &fixture.path,
                text,
                0
            ),
            fixture.servers.completion(
                "rust",
                &fixture.place,
                &fixture.connections,
                &fixture.path,
                text,
                4
            ),
        );
        assert!(first.is_none(), "a cancelled completion has no answer");
        let second = second.expect("the newer completion answers");
        assert_eq!(second.program, "stand-in");
        assert_eq!(second.items.len(), 1);
        assert_eq!(second.items[0].label, "moved");
        assert_eq!(second.items[0].kind, Some(3));
        assert_moved_cursor_cancels(
            "textDocument/completion",
            fixture.seen.await.expect("the stand-in finishes"),
        );
    }
}
