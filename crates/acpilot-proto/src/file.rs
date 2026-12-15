//! Files: listings and contents, with optimistic concurrency.
//!
//! Edits do not flow through this API on the keystroke path — the editor owns
//! the buffer. These types describe saves and reads, and the ETag that keeps a
//! save from silently overwriting someone else's change.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// One directory entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct FileEntry {
    /// Path relative to the workspace root, using `/` as the separator everywhere.
    pub path: String,
    /// Whether this is a directory.
    pub is_dir: bool,
    /// Size in bytes; zero for directories.
    pub size: u64,
    /// RFC 3339 modification time, when the host reports one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub modified: Option<String>,
    /// Whether an ignore rule hides this entry.
    ///
    /// Never true unless the caller asked for hidden rows (`include_ignored` on the
    /// list route): a tree's "show hidden" toggle is the only thing that asks, and
    /// the flag travels with the row because a pane draws a hidden file as a hidden
    /// one rather than pretending it was never ignored.
    #[serde(default, skip_serializing_if = "is_false")]
    pub ignored: bool,
    /// How this path differs from the last commit, when it does.
    ///
    /// Absent for a clean path, for a workspace that is not a repository, and for a
    /// host with no `git` on it. A tree whose letters are unknowable draws no
    /// letters rather than claiming everything is committed, and the field travels
    /// with the row so a listing is one answer rather than a listing plus a second
    /// question about the same directory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<FileChange>,
}

/// What happened to a path since the last commit.
///
/// One letter per path, not git's two columns: a tree row is a name, and which half
/// of a change is staged is a question for the source-control pane, which reads the
/// index and the working tree separately.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum FileChange {
    /// Tracked, with edits.
    Modified,
    /// In the index and not in the last commit.
    Added,
    /// Not tracked and not ignored.
    Untracked,
    /// Gone from the working tree.
    Deleted,
    /// A merge conflict, which git will not commit through.
    Conflicted,
}

impl FileChange {
    /// The letter a row shows, which is git's own letter for the same state.
    #[must_use]
    pub fn letter(self) -> &'static str {
        match self {
            Self::Modified => "M",
            Self::Added => "A",
            Self::Untracked => "?",
            Self::Deleted => "D",
            Self::Conflicted => "!",
        }
    }
}

/// Serde's `skip_serializing_if` for an absent flag: a listing of ordinary files
/// costs no bytes saying that none of them is hidden.
fn is_false(flag: &bool) -> bool {
    !*flag
}

/// One line a content search matched.
///
/// The line's text travels with the match because a jump list has to be read
/// before it is chosen from: a list of `src/main.rs:12` is a list nobody can pick
/// the right row out of without opening every one of them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct GrepMatch {
    /// Workspace-relative path of the file the line is in.
    pub path: String,
    /// 1-based line number, as an editor counts lines.
    pub line: u32,
    /// The line as it reads, with trailing whitespace removed.
    pub text: String,
}

/// One use of an identifier, for the references panel.
///
/// `column` is a character column rather than a byte offset: a pane places a caret on
/// the glyph, and a byte column drifts left of it the first time a line holds a `日`.
/// The line's text travels with the row for the same reason a content search's does —
/// a list of `src/app.rs:12` cannot be chosen from without opening every one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct Reference {
    /// Workspace-relative path of the file the use is in.
    pub path: String,
    /// 1-based line number, as an editor counts lines.
    pub line: u32,
    /// 1-based character column the name starts at.
    pub column: u32,
    /// The line as it reads, with trailing whitespace removed.
    pub text: String,
}

/// What happened to one line since the last commit, for a gutter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum LineChange {
    /// A line the committed file did not have.
    Added,
    /// A line that replaced something.
    Modified,
    /// The line above a gap: lines were removed here.
    Deleted,
}

/// One marked line, as a gutter counts them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct LineMark {
    /// 1-based line number in the file as it is now.
    pub line: u32,
    /// What changed on it.
    pub change: LineChange,
}

/// File contents plus the token needed to write them back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct FileContent {
    /// Workspace-relative path.
    pub path: String,
    /// UTF-8 contents. Binary files are refused rather than mangled.
    pub text: String,
    /// Opaque validator; send it back as `if_match` to write.
    pub etag: String,
    /// The lines that differ from the last commit, for a gutter.
    ///
    /// With the text rather than behind its own route: a pane opens a file once, and
    /// a gutter that asked a second question about the same file would be a second
    /// round trip whose answer could disagree with the text it is drawn beside. Empty
    /// for a file git does not track, for a workspace that is not a repository, and on
    /// a host with no `git`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub marks: Vec<LineMark>,
}

/// Request body for `POST /v1/files/rename`.
///
/// A move is not a write: it changes the name of a file without touching its text,
/// which is why it carries no `if_match`. The destination is required to be new, so
/// a rename can never replace a file the caller did not name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct FileRenameRequest {
    /// Workspace id, when the client names one. The daemon serves exactly one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<String>,
    /// The file to move, workspace-relative.
    pub path: String,
    /// Its new path, workspace-relative. The destination must not exist.
    pub to: String,
}

/// Request body for `POST /v1/files/references`.
///
/// The query-string form of the same question, plus the buffer the editor is holding.
/// A file edited and not saved is the file the person is reading, so the search has
/// to run over the text that was sent rather than over what the last save left on
/// disk — otherwise a use typed a moment ago is missing from the list and a use
/// deleted a moment ago is still in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct ReferencesRequest {
    /// Workspace id, when the client names one. The daemon serves exactly one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<String>,
    /// The identifier to look for: one word.
    pub q: String,
    /// The file the caret is in, workspace-relative.
    pub path: String,
    /// The caret's offset in that file, counted in characters, which is what a server
    /// resolves a name to a symbol with.
    ///
    /// Characters rather than bytes because a caret is a glyph: the daemon converts to
    /// the server's own unit, and a byte offset would drift left of the caret the first
    /// time a line held a `日`. Absent means no caret: the text is still the version the
    /// search reads, and no server is asked, because resolving a name needs a place.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<usize>,
    /// The buffer as the editor holds it, for the file `path` names.
    ///
    /// Sent for the open file only: the rest of the workspace is read where it is,
    /// because a client for a remote daemon does not have it. Sending it is not a
    /// save — nothing here writes — and the daemon never asks for a second copy of a
    /// file it can read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

/// How bad a problem a language server reported is.
///
/// The protocol's four levels, named rather than numbered: a client that switched on
/// `2` would be a client that changed meaning when a server did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum DiagnosticSeverity {
    /// The code does not compile.
    Error,
    /// It compiles and probably should not.
    Warning,
    /// A remark.
    Information,
    /// A suggestion.
    Hint,
}

/// One problem a language server reported about a file.
///
/// Lines and columns are 1-based here, as everywhere else on this wire, and the
/// columns are counted in characters in [`FileDiagnostics::encoding`] — the daemon
/// converts the server's own numbers once, where the text is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct Diagnostic {
    /// 1-based line the problem starts on.
    pub line: u32,
    /// 1-based character column it starts at.
    pub column: u32,
    /// 1-based line it ends on.
    pub end_line: u32,
    /// 1-based character column it ends at.
    pub end_column: u32,
    /// How bad it is.
    pub severity: DiagnosticSeverity,
    /// What the server said.
    pub message: String,
    /// Who said it, when the server names itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// The server's code for it, when there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
}

/// Request body for `POST /v1/files/format`.
///
/// The text is the buffer the editor holds, not the file on disk: a save is the
/// moment the formatter has to see what the person typed. Nothing here writes —
/// the caller saves the returned text through `PUT /v1/files`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct FileFormatRequest {
    /// Workspace id, when the client names one. The daemon serves exactly one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<String>,
    /// The file to format, workspace-relative.
    pub path: String,
    /// The buffer as the editor holds it.
    pub text: String,
}

/// What a formatter did with a buffer.
///
/// `formatted` is true only when a language server answered. A language with no
/// server, an installed server that refused, or a refusal to start is not a
/// formatting failure the save has to stop for: `text` is the buffer as it
/// arrived, and `reason` says why nothing changed. That lets format-on-save be
/// safe on every file rather than a command that can lose an edit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct FileFormat {
    /// Workspace-relative path that was formatted.
    pub path: String,
    /// The buffer after formatting, or the input when no formatter answered.
    pub text: String,
    /// Whether a language server answered and its edits were applied.
    pub formatted: bool,
    /// The command that formatted, when one did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<String>,
    /// Why the buffer was left alone, when it was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// Request body for `POST /v1/files/diagnostics`.
///
/// The path is the question; the text is the version it is about. A buffer edited and
/// not saved is the text the person is reading, and problems reported about the last
/// save are problems about a file nobody is looking at.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct DiagnosticsRequest {
    /// Workspace id, when the client names one. The daemon serves exactly one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<String>,
    /// The file to ask about, workspace-relative.
    pub path: String,
    /// The buffer as the editor holds it. Absent means the file on disk.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

/// What a language server says is wrong with a file.
///
/// `server` absent means nothing was asked: no server for the language, none
/// installed, or one that would not start. That is deliberately different from an
/// empty `items`, which is a server saying the file is clean — a pane that drew both
/// as "no problems" would be claiming a check that never happened.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct FileDiagnostics {
    /// The command that answered, when one did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<String>,
    /// The encoding the columns are counted in, when a server answered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encoding: Option<crate::lsp::PositionEncoding>,
    /// The problems, in the server's order.
    #[serde(default)]
    pub items: Vec<Diagnostic>,
}

/// What a language server pushed about a file, for a client that never asked.
///
/// The same answer `POST /v1/files/diagnostics` returns, minus the request: a server
/// that finishes an index publishes afterwards, and a pane that only heard about the
/// problems it asked for would draw a stale gutter until somebody typed. `version`
/// travels because the protocol allows a server to say which text a publish is about,
/// and a client that knows its own version can tell a late answer from a current one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct DiagnosticsNotice {
    /// Workspace-relative path the problems are about.
    pub path: String,
    /// The document version the server named, when it named one.
    ///
    /// Absent for the servers that leave it out of the publish, which is most of them;
    /// a client that needs a version asks, and the answer carries none either.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<i64>,
    /// The problems, and the server that found them.
    pub problems: FileDiagnostics,
}

/// Request body for `POST /v1/files/hover` and `POST /v1/files/completion`.
///
/// The path names the file and the offset names the caret in that file. The offset
/// counts characters, because a pane places a caret on a glyph. The text is the
/// open buffer when the client has one. The answer is then about what the person
/// sees, not about the last save.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct PositionRequest {
    /// Workspace id, when the client names one. The daemon serves exactly one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<String>,
    /// The file the caret is in, workspace-relative.
    pub path: String,
    /// The caret's offset in the file, counted in characters.
    pub offset: usize,
    /// The buffer as the editor holds it. Absent means the file on disk.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

/// What the language server says about the token under the caret.
///
/// `server` absent means nothing answered: no server for the language, none
/// installed, a server that would not start, or a request a newer cursor
/// position cancelled. `contents` absent is a server saying it has nothing to
/// show, which is an answer rather than a failure.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct FileHover {
    /// The command that answered, when one did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<String>,
    /// The encoding the server chose, when a server answered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encoding: Option<crate::lsp::PositionEncoding>,
    /// The text to show, when the server has something to show.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contents: Option<String>,
}

/// One completion row a language server offered.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct CompletionItem {
    /// The text a popup lists for this row.
    pub label: String,
    /// Extra information for the row, when the server sends some.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// The protocol's completion kind number, when the server names one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<u32>,
    /// The text an editor inserts, when it differs from the label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub insert_text: Option<String>,
}

/// What a language server offers at the caret.
///
/// `server` absent means nothing answered, for the same reasons as
/// [`FileHover::server`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct FileCompletion {
    /// The command that answered, when one did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<String>,
    /// The encoding the server chose, when a server answered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encoding: Option<crate::lsp::PositionEncoding>,
    /// The rows the server offered, in its order.
    #[serde(default)]
    pub items: Vec<CompletionItem>,
}

/// Request body for `PUT /v1/files`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct FileWriteRequest {
    /// Workspace id, when the client names one.
    ///
    /// Absent is the workspace the daemon was started on, which is the only answer
    /// an older client could ask for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<String>,
    /// Workspace-relative path.
    pub path: String,
    /// New UTF-8 contents.
    pub text: String,
    /// The `etag` the caller last read, or absent to create a new file.
    ///
    /// A mismatch is a `409`, never a silent overwrite.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub if_match: Option<String>,
}

/// Request body for `POST /v1/files/outbox`.
///
/// A save the daemon holds instead of failing. A client that cannot reach its
/// daemon has nowhere to put a buffer it cannot write. A dropped buffer on a
/// transport failure is the one loss this API exists to prevent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct OutboxEditRequest {
    /// Workspace id, when the client names one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<String>,
    /// Workspace-relative path the buffer belongs to.
    pub path: String,
    /// The buffer's text, as the editor holds it.
    pub text: String,
    /// An id the client chooses for this buffer, and repeats for every save of it.
    ///
    /// A path names a file, not an editor. Two windows that open one file hold two
    /// buffers, and each of them is a text nobody else has. This is what keeps the
    /// second window's save from replacing the first window's. Absent means the
    /// caller keeps one buffer for the file, which is all an older client can say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub buffer: Option<String>,
    /// The `etag` the client read the buffer at, absent for a file that does not
    /// exist yet.
    ///
    /// The flush compares the file against this token. An edit made after somebody
    /// else's save becomes a diff rather than an overwrite.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_etag: Option<String>,
    /// The text the client read at `base_etag`.
    ///
    /// A merge needs the version both sides started from, and the client is the only
    /// party that can name it. The daemon stores it and answers a conflict with the
    /// combined text when the two sides touched different lines.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_text: Option<String>,
}

/// Where a queued buffer stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum OutboxState {
    /// Waiting to be written. A flush attempts it.
    Queued,
    /// The file changed since the client read the buffer. A person decides, and a
    /// flush does not touch it.
    Conflict,
    /// Left by a daemon that stopped before it could write. The edit is still here.
    /// Nothing reached the file yet.
    Unsent,
}

/// One buffer the daemon is holding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct OutboxEntry {
    /// Workspace-relative path.
    pub path: String,
    /// The buffer id the client queued this text under, when it named one.
    ///
    /// Two entries with the same path and different buffers are two windows of one
    /// file. A client reads this to find its own buffer among them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub buffer: Option<String>,
    /// The `etag` the client read the buffer at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_etag: Option<String>,
    /// The queued text. A later save of the same buffer replaces it. This is the
    /// newest state of the file, not a replay of every keystroke's save.
    pub text: String,
    /// How many times the client queued the buffer. A second window reads it to
    /// tell a queued edit that is still arriving from one that stopped.
    pub revision: u64,
    /// How many saves the entry took. One is a save made while stalled. More is a
    /// buffer that kept changing.
    pub edits: u32,
    /// Where the entry stands.
    pub state: OutboxState,
}

/// The answer to `GET /v1/files/outbox`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct OutboxSummary {
    /// Every buffer this daemon holds, oldest first.
    pub entries: Vec<OutboxEntry>,
}

/// The query string of `GET` and `DELETE /v1/files/outbox`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct OutboxQuery {
    /// Workspace id. Absent is the one this daemon serves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<String>,
    /// One path, when the caller means one buffer rather than the whole queue.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

/// Request body for `POST /v1/files/outbox/flush`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct OutboxFlushRequest {
    /// Workspace id. Absent is the one this daemon serves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<String>,
    /// One path, when the caller flushes one buffer rather than the queue.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

/// One queued buffer whose file moved while it was waiting.
///
/// It carries both texts because the client draws a diff, and a diff needs the two
/// sides. The daemon has already decided not to write: the disk is the winner until
/// a person says otherwise.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct OutboxConflict {
    /// Workspace-relative path.
    pub path: String,
    /// The `etag` the client read the buffer at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_etag: Option<String>,
    /// The file's current `etag`, which a merged buffer is re-queued against.
    pub etag: String,
    /// What is on disk now.
    pub text: String,
    /// What the buffer holds, and what the flush did not write.
    pub queued: String,
    /// Both sides' changes, when they touched different lines.
    ///
    /// Absent when both sides changed the same line. A program that picked one would
    /// be inventing an intent, so a person reads the diff and writes one text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merged: Option<String>,
}

/// The answer to `POST /v1/files/outbox/flush`.
///
/// An entry left in `remaining` was not written: it is a conflict, or the transport
/// failed and the next flush is the retry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct OutboxFlush {
    /// The files written, as the write route answers them.
    pub written: Vec<FileContent>,
    /// The buffers whose file changed while they waited.
    pub conflicts: Vec<OutboxConflict>,
    /// Every buffer still held after this call.
    pub remaining: Vec<OutboxEntry>,
}
