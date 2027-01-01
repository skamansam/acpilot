//! The half of the TUI that talks to the daemon.
//!
//! The UI thread never awaits. A worker thread owns a small Tokio runtime, makes
//! the calls, and turns them into [`Update`]s. The UI turns key presses into
//! [`Request`]s. That split is what keeps a slow daemon from freezing the
//! drawing loop, and it is the same shape a GUI or web client would use, because
//! all of them are clients of the same API.
//!
//! Nothing here decides policy. A prompt goes to the daemon because the daemon
//! runs the turn. A permission answer goes to the daemon because the broker owns
//! the pending list and the audit row. The TUI is a view with a keyboard.

use std::time::Duration;

use acpilot_client::terminal::{Terminal as Attached, TerminalEvent};
use acpilot_client::{Client, ClientError, ModelRunStream, ProfileStream, SessionStream};
use acpilot_proto::agent::AgentSummary;
use acpilot_proto::event::SessionEvent;
use acpilot_proto::permission::{PermissionOption, PermissionRequest};
use acpilot_proto::session::{CreateSessionRequest, SessionSummary};
use acpilot_proto::stats::IntegrationStats;
use acpilot_proto::terminal::{TerminalSize, TerminalSummary};
use futures::StreamExt;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};

use crate::keymap::Keymap;

/// How long the session list waits before asking again.
///
/// Status is not on the event stream. A turn ending changes a summary, not the
/// transcript — so a poll is how a finished turn stops looking busy. One second
/// is faster than a person reads the status line, and the request is tiny.
const POLL: Duration = Duration::from_secs(1);

/// How often a client asks the daemon to write a buffer it is holding.
///
/// The daemon writes only when the file still matches the version the buffer holds.
/// A retry is then a comparison and a write at most. Ten seconds is the same order
/// as the host poll that raises the badge. It is also slow enough that a read-only
/// file costs one request per interval.
const FLUSH_POLL: Duration = Duration::from_secs(10);

/// When this client asks the daemon to write the buffers it holds.
///
/// Two moments. A transport that came back is one, because a buffer queued before
/// this process may be waiting. A buffer the daemon still holds is the other, and
/// it needs a clock: a file that becomes writable again changes no host row.
#[derive(Debug)]
struct OutboxRetry {
    /// Whether the daemon holds a buffer this client handed it.
    held: bool,
    /// The earliest moment the next attempt may happen.
    next: tokio::time::Instant,
}

impl OutboxRetry {
    fn new(now: tokio::time::Instant) -> Self {
        Self {
            held: false,
            next: now,
        }
    }

    /// A save went to the outbox, so the next poll may write it.
    fn queued(&mut self) {
        self.held = true;
    }

    /// Whether this poll asks the daemon, now that every host answered.
    fn due(&self, returned: bool, now: tokio::time::Instant) -> bool {
        (returned || self.held) && now >= self.next
    }

    /// Record what the flush left, and wait one interval before trying again.
    fn settled(&mut self, still_held: bool, now: tokio::time::Instant) {
        self.held = still_held;
        self.next = now + FLUSH_POLL;
    }
}

/// How long to wait before reopening a stream that failed.
const RECONNECT: Duration = Duration::from_secs(2);

/// How long the stats bar waits before asking again.
///
/// Slower than the session poll on purpose: a context window and a balance move
/// over a turn, not over a keystroke. A row that arrives already knowing how
/// old it is (`updated_at`) needs no faster clock to be honest.
const STATS_POLL: Duration = Duration::from_secs(15);

/// What the UI asks for.
///
/// `PartialEq` and not `Eq`: a save carries a recipe, and a recipe carries `f32`
/// sampling knobs. An equality that had to lie about those would be worse than
/// one that says a value can be "not equal" but never equivalent.
#[derive(Debug, Clone, PartialEq)]
pub enum Request {
    /// Re-read sessions, agents and pending permissions.
    Refresh {
        /// Whether the tree is showing the paths an ignore rule hides. The root is
        /// listed again on a refresh, and a refresh that quietly dropped those rows
        /// would leave the toggle claiming they are on screen.
        include_ignored: bool,
    },
    /// Open a session, replaying its transcript from the beginning.
    Select(String),
    /// Send a prompt to the open session.
    Prompt(String),
    /// Cancel the turn in flight.
    Cancel,
    /// Start a session with this agent and open it.
    ///
    /// `skills` is the picker's answer: `None` delivers every visible skill,
    /// and an empty list delivers none. A named subset must exist on the
    /// daemon, which refuses the request rather than dropping a name.
    New {
        /// The agent to run.
        agent: String,
        /// The skills this session receives.
        skills: Option<Vec<String>>,
    },
    /// End a session.
    Delete(String),
    /// Ask the daemon to test one host again, for the Retry choice.
    TestHost {
        /// Which host to test.
        id: String,
    },
    /// Read the daemon's newest log lines, for the Inspect logs choice.
    Logs,
    /// Record that the binary behind this agent is the one a person meant.
    ///
    /// The answer to the pin question, and the only thing that clears an
    /// `untrusted` row: nothing else on this side writes a pin.
    TrustAgent {
        /// The agent whose question was answered.
        id: String,
    },
    /// List a directory of the workspace, by workspace-relative path.
    ///
    /// Empty is the root. The tree asks for a directory when it is opened, rather
    /// than reading the whole workspace. A walk of a large repository is a request
    /// whose cost is the repository's.
    ListDir {
        /// The directory, relative to the workspace root. Empty is the root.
        path: String,
        /// Whether to return the rows an ignore rule hides, marked as hidden.
        include_ignored: bool,
    },
    /// Walk the workspace for paths containing a query, for the files pane's find.
    SearchFiles(String),
    /// Walk the workspace for the `@path` the composer is typing.
    ///
    /// The same walk as [`Request::SearchFiles`], under a different name: one asks
    /// for a list a person reads and the other for a popup beside the caret. An
    /// answer that landed in whichever pane asked last would be a completion in the
    /// file tree.
    CompleteFiles(String),
    /// Search the workspace's file contents for a query, for the jump list.
    Grep(String),
    /// Read the source-control pane: branch state and the whole diff.
    Git,
    /// Put one repository-relative path in the index.
    Stage {
        /// The path selected in the pane.
        path: String,
    },
    /// Put one unstaged hunk of a path in the index.
    StageHunk {
        /// The path selected in the pane.
        path: String,
        /// The zero-based hunk in that path's unstaged diff.
        hunk: usize,
    },
    /// Remove one repository-relative path from the index.
    Unstage {
        /// The path selected in the pane.
        path: String,
    },
    /// Restore one path's working-tree half from the index.
    Discard {
        /// The path selected in the pane.
        path: String,
    },
    /// Restore one path's index and working tree from HEAD.
    Checkout {
        /// The path selected in the pane.
        path: String,
    },
    /// Ask the open session to draft a commit message from the staged index.
    GenerateCommit {
        /// The session whose agent writes it.
        session_id: String,
    },
    /// Commit the staged index with a message the person approved.
    Commit {
        /// The whole message, subject and body.
        message: String,
    },
    /// Find the code uses of an identifier, for the references panel.
    ///
    /// The name *and* the caret: the name is what a parse-tree search needs. The
    /// file and character offset are what a language server needs to resolve that name
    /// to a symbol. The pane sends both, and the daemon uses whichever it can.
    References {
        /// The identifier under the caret.
        name: String,
        /// The file the caret is in, workspace-relative.
        path: String,
        /// The caret's offset in that file, counted in characters.
        offset: usize,
        /// The buffer as the pane holds it. An edit that has not been saved is still
        /// the text the list is about. A use typed a moment ago is missing from the
        /// file on disk. A use removed a moment ago is still in it.
        text: String,
    },
    /// What the daemon's language server says is wrong with a buffer.
    ///
    /// The text travels for the same reason it does with references: an edit that has
    /// not been saved is the file the person is reading. Problems about the saved
    /// version are problems about a line that has moved.
    Diagnostics {
        /// The file, workspace-relative.
        path: String,
        /// The buffer as the pane holds it.
        text: String,
    },
    /// Read what the daemon's language servers are doing.
    ///
    /// A request rather than a local answer. The servers are the daemon's processes.
    /// A window that reported its own guess would be a second opinion about which
    /// servers exist.
    LspStatus,
    /// Read the signed catalog's servers for a language.
    LspCatalog {
        /// LSP language id, or absent for every catalog row.
        language: Option<String>,
    },
    /// Install a catalog server for a language, then select it.
    InstallLspServer {
        /// LSP language id the selection is for.
        language: String,
        /// Catalog id to install.
        id: String,
        /// Version to install, newest when absent.
        version: Option<String>,
    },
    /// Select which server answers a language.
    SelectLspServer {
        /// LSP language id.
        language: String,
        /// Catalog id or daemon row id to select.
        id: String,
    },
    /// Record that a language server's program is the one a person approved.
    ///
    /// The language, not the program: the row the question is about is keyed by
    /// language. The daemon resolves the program so a client cannot name a path
    /// the row does not have.
    TrustLanguageServer {
        /// The LSP language id of the row.
        language: String,
    },
    /// Read the project map the agent wrote under `.acpilot/`.
    ProjectMap,
    /// Read the profile's recipes and the model catalogue for the lab.
    LabLoad,
    /// Read one recipe's runs for the lab.
    LabRuns(String),
    /// Read one run's record, including the files it read.
    LabRecord {
        /// The recipe the run belongs to.
        recipe: String,
        /// The run to read.
        run: String,
    },
    /// Write a recipe back, through the daemon's own validation.
    LabSave(Box<acpilot_proto::model::ModelRecipe>),
    /// Create or replace a `SKILL.md`.
    LabSkillSave(Box<acpilot_proto::skills::SkillDraft>),
    /// Run a recipe and stream its answer.
    LabRun {
        /// The recipe to run.
        recipe: String,
        /// The workspace the corpus selectors resolve against.
        root: String,
        /// The prompt and selectors.
        request: acpilot_proto::model::RunRequest,
    },
    /// Read a file, by workspace-relative path.
    OpenFile(String),
    /// Write a buffer back, with the token the read came with.
    ///
    /// The text and the token travel together because they are one write. A save
    /// without the token could overwrite a change nobody saw.
    SaveFile {
        /// The file, relative to the workspace root.
        path: String,
        /// The whole buffer, as it reads now.
        text: String,
        /// The `etag` the read answered with.
        etag: String,
        /// The text the file had at `etag`, so a refusal can offer a merge.
        base: Option<String>,
        /// Whether to run the daemon's formatter before writing.
        format: bool,
    },
    /// Attach to one of the open session's terminals, by id.
    OpenTerminal {
        /// The terminal to attach to, as the daemon listed it.
        id: String,
    },
    /// Start a shell for the open session and attach to it.
    ///
    /// `workspace` is where the shell runs. It is the session's: a remote
    /// workspace's terminal runs on that workspace's host through its helper, which
    /// is the machine the files are on. The daemon decides that from the id. This
    /// window does not have to know which hosts are remote.
    NewTerminal {
        /// Workspace id from the session. Absent for the daemon's own workspace.
        workspace: Option<String>,
        /// The size to start it at, before the pane's first resize.
        size: TerminalSize,
    },
    /// Bytes for the attached terminal, as if typed.
    TerminalWrite(Vec<u8>),
    /// The pane changed shape. Tell the program.
    TerminalResize(TerminalSize),
    /// Leave the terminal. The program keeps running — a pane is a view.
    CloseTerminal,
    /// Keep the held text for this buffer, over the version on disk.
    ///
    /// The write names the disk version as `if_match`, so a third write that landed
    /// between the conflict and this answer is still refused rather than replaced.
    ///
    /// The text is the answer's: the held buffer for a plain keep, or the merge the
    /// daemon offered when it could combine both sides.
    WriteHeld {
        /// The file, relative to the workspace root.
        path: String,
        /// The text the daemon holds for this buffer.
        text: String,
        /// The etag of the text on disk, from the conflict.
        etag: String,
    },
    /// Drop the held buffer and show the file as it is on disk.
    TakeTheirs {
        /// The file the conflict is about.
        path: String,
    },
    /// Drop the held buffer and keep the pane's own draft.
    DiscardHeld {
        /// The file the conflict is about.
        path: String,
    },
    /// Answer a pending request.
    Resolve {
        /// Request id, as listed.
        id: String,
        /// What to answer.
        option: PermissionOption,
    },
    /// Stop the worker.
    Quit,
}

/// What the worker tells the UI.
#[derive(Debug, Clone, PartialEq)]
pub enum Update {
    /// The daemon answered, and says which version it is.
    Health {
        /// Version string.
        version: String,
    },
    /// The daemon's host rows, for the transport badge on the status line.
    ///
    /// Every host it knows, with the state the daemon observed. The window does not
    /// decide the state: two clients that timed out on their own would disagree with
    /// the daemon and with each other (P19-7).
    Hosts(Vec<acpilot_proto::host::HostSummary>),
    /// The daemon's newest log lines, for Inspect logs.
    Logs(acpilot_proto::log::LogTail),
    /// A held buffer the file no longer matches, with both texts.
    ///
    /// A sentence naming a path is not a decision. The card draws the diff between
    /// the two texts and asks which one survives.
    HeldConflict {
        /// The file both texts are about.
        path: String,
        /// The text on disk, as the flush read it.
        disk: String,
        /// The text the daemon holds for this client's buffer.
        queued: String,
        /// The etag of the text on disk.
        etag: String,
        /// Both sides' changes, when they touched different lines.
        merged: Option<String>,
    },
    /// A person answered a held conflict, or the daemon dropped its entry.
    HeldSettled {
        /// The file it was about.
        path: String,
        /// What happened, for the status line.
        message: String,
    },
    /// The profile's recipes and what the providers reported.
    LabLoaded {
        /// Every recipe, in the daemon's order.
        recipes: Vec<acpilot_proto::model::ModelRecipe>,
        /// Models from every provider that answered.
        models: Vec<acpilot_proto::model::DiscoveredModel>,
        /// Providers that did not answer the model list, and why.
        problems: Vec<acpilot_proto::model::ModelProblem>,
        /// Every skill the workspace and profile provide.
        skills: Vec<acpilot_proto::skills::SkillSummary>,
    },
    /// A recipe was written, and this is the daemon's version of it.
    LabSaved(acpilot_proto::model::ModelRecipe),
    /// A skill was written, and this is the daemon's version of it.
    LabSkillSaved(acpilot_proto::skills::SkillSummary),
    /// One recipe's runs, newest first.
    LabRuns(Vec<acpilot_proto::model::RunSummary>),
    /// One run's record.
    LabRecord(Box<acpilot_proto::model::RunRecordView>),
    /// A run started. Deltas follow.
    LabRunStarted {
        /// The run the frames belong to.
        run_id: String,
    },
    /// Answer text from a run.
    LabRunDelta(String),
    /// The model's thinking, kept apart from the answer.
    LabThought(String),
    /// A run ended, and its record is written.
    LabRunFinished(Box<acpilot_proto::model::RunSummary>),
    /// The lab's last request failed, worded for the status line.
    LabError(String),
    /// The profile's agents.
    Agents(Vec<AgentSummary>),
    /// The skills a new session may choose from.
    Skills(Vec<acpilot_proto::skills::SkillSummary>),
    /// The language servers, when one of them is waiting for an answer.
    ///
    /// A list rather than the usual status line. A row whose program nobody
    /// approved is a question, and a key cannot answer a sentence.
    LspServers(Vec<acpilot_proto::lsp::LspServerSummary>),
    /// The language-server list for the badge, without raising a trust question.
    LspStatusList(Vec<acpilot_proto::lsp::LspServerSummary>),
    /// The catalog rows for a language, for the badge picker.
    LspCatalog {
        /// LSP language id that asked.
        language: String,
        /// Catalog rows, filtered to that language.
        servers: Vec<acpilot_proto::lsp::LspCatalogServer>,
        /// Fetch failure, when the catalog could not be read.
        error: Option<String>,
    },
    /// The workspace root the daemon serves, for the tree's title.
    Workspace(String),
    /// One directory, as the daemon listed it.
    Listing {
        /// The workspace-relative path that was listed. Empty is the root.
        path: String,
        /// Its entries, already sorted by the daemon.
        entries: Vec<acpilot_proto::file::FileEntry>,
    },
    /// A workspace search's answer.
    ///
    /// The query comes back with the rows because a person types faster than a walk
    /// finishes. An answer to the query before this one answers a question nobody is
    /// asking any more. The app can only tell by the words.
    Found {
        /// The query that was asked.
        query: String,
        /// The files whose paths contain it, sorted by the daemon.
        entries: Vec<acpilot_proto::file::FileEntry>,
    },
    /// A content search's answer, tagged with the query that asked for the same
    /// reason [`Update::Found`] is: the words on screen are the newest question.
    Matches {
        /// The query that was asked.
        query: String,
        /// The lines that contain it, sorted by path and line.
        matches: Vec<acpilot_proto::file::GrepMatch>,
    },
    /// The source-control pane's answer: status and both diff halves.
    Git {
        /// Branch state and every changed path.
        status: acpilot_proto::git::GitStatus,
        /// Working tree against the index: the hunks that can still be staged.
        unstaged: acpilot_proto::git::GitDiff,
        /// Index against `HEAD`: the hunks the next commit already holds.
        staged: acpilot_proto::git::GitDiff,
    },
    /// The source-control read failed, with a message the pane can show.
    GitError(String),
    /// A session's draft of a commit message, for the composer to edit.
    CommitDraft(acpilot_proto::git::CommitDraft),
    /// A draft or a commit was refused, with a message the status line can show.
    CommitError(String),
    /// The index was committed.
    Committed(acpilot_proto::git::GitCommit),
    /// The files an `@path` in the composer could mean.
    Completions {
        /// The query that was asked, so an answer about a word the caret has left
        /// can be dropped.
        query: String,
        /// Paths that match, best first.
        rows: Vec<String>,
    },
    /// A references answer, tagged with the name that asked for the same reason the
    /// searches are tagged with their queries.
    References {
        /// The identifier that was asked about.
        name: String,
        /// Its uses in code, sorted by path, line and column.
        hits: Vec<acpilot_proto::file::Reference>,
    },
    /// What a language server said about a buffer.
    Diagnostics {
        /// The file the answer is about.
        path: String,
        /// The problems, and which server found them — absent when none was asked.
        problems: acpilot_proto::file::FileDiagnostics,
    },
    /// Problems a language server pushed about a file without being asked.
    ///
    /// Different from [`Update::Diagnostics`] because it is not an answer: a server
    /// that finishes an index speaks again on its own. A pane that only knew about
    /// the problems it had asked for would keep a stale gutter until somebody typed.
    /// The app applies it to the open buffer when the path matches. It leaves the
    /// question state alone, because the two are about different versions of the text.
    DiagnosticsPushed(acpilot_proto::file::DiagnosticsNotice),
    /// A question about a buffer was asked and nothing answered it.
    ///
    /// Not the same as [`Update::Diagnostics`] naming no server: a server that said
    /// nothing is an answer, and this is the client never getting one. It exists so a
    /// question stops reading as still in flight. A client that never hears back has
    /// to be told that it will not, or the status line would say `checking` for ever.
    DiagnosticsUnanswered {
        /// The file the question was about.
        path: String,
        /// What went wrong, worded the way the status line should say it.
        message: String,
    },
    /// The project map, as the daemon read it.
    ///
    /// The map rather than its text: the daemon parsed it, so a client cannot
    /// disagree with the other one about what the file says.
    ProjectMap(acpilot_proto::project::ProjectMap),
    /// A file's text, for the editor.
    File {
        /// The path the daemon answered with, which is the one to show.
        path: String,
        /// The UTF-8 contents.
        text: String,
        /// The token a save sends back as `if_match`.
        etag: String,
        /// The lines that differ from the last commit, for the gutter.
        marks: Vec<acpilot_proto::file::LineMark>,
    },
    /// A buffer was written back.
    Saved {
        /// The path the daemon answered with.
        path: String,
        /// The token the next save must send, which is the new file's.
        etag: String,
        /// The text the daemon wrote. A flush of an older held buffer answers with
        /// that text. The pane keeps its newer edits on screen when the two differ.
        text: String,
    },
    /// A save the formatter rewrote before writing.
    ///
    /// The text travels because the buffer the person sees is the one that was
    /// written. Marking the old buffer saved would show unsaved changes that are
    /// already on disk.
    FormattedSaved {
        /// The path the daemon answered with.
        path: String,
        /// The formatted text that was written.
        text: String,
        /// The token the next save must send.
        etag: String,
        /// Which server formatted it.
        server: String,
    },
    /// The integrations the bar draws, as the daemon reported them.
    Stats(Vec<IntegrationStats>),
    /// The session list.
    Sessions(Vec<SessionSummary>),
    /// A session was opened. Its transcript starts empty.
    Opened {
        /// Session id.
        id: String,
    },
    /// One event on the open session.
    Event(SessionEvent),
    /// The pending permission list, as the daemon has it now.
    Permissions(Vec<PermissionRequest>),
    /// The panes a person may attach to: the open session's, and the ones no
    /// session owns, as the daemon lists them.
    Terminals(Vec<TerminalSummary>),
    /// The attach succeeded. The screen replay follows as [`Update::TerminalData`].
    TerminalOpened {
        /// The terminal, as the daemon sees it.
        terminal: TerminalSummary,
        /// How many bytes of screen replay follow.
        replay_bytes: usize,
    },
    /// Screen bytes: the replay, then every chunk as it is produced.
    TerminalData(Vec<u8>),
    /// The program ended.
    TerminalExited {
        /// Exit code, when the host reported one.
        code: Option<i32>,
    },
    /// The attach is over — after an exit, or because the socket went away.
    TerminalClosed,
    /// The daemon's preferences, resolved into the theme to draw with.
    ///
    /// Separate from [`Update::Theme`], which is a settings file this client can
    /// read itself: the daemon's answer is the authoritative one. The first of
    /// these takes over from the file watcher rather than racing it.
    DaemonTheme(crate::Theme),
    /// The daemon's preferences, for the panes that are not a theme.
    ///
    /// Sent beside [`Update::DaemonTheme`] from the same frame: the theme is what
    /// the window draws with, and this is what the editor indents with. A client
    /// that only received the theme would keep yesterday's tab width until a
    /// restart.
    Preferences(acpilot_proto::profile::Preferences),
    /// A settings save the daemon could not read, with its explanation.
    PreferencesError(String),
    /// `keymap.toml` changed and parsed.
    Keymap(Keymap),
    /// The profile's active packs changed, and this is their whole grammar set.
    ///
    /// A list rather than one grammar: a deactivated pack has to remove what it
    /// contributed. The client replaces the set instead of adding to it.
    Grammars(Vec<acpilot_extensions::GrammarAsset>),
    /// The profile's active packs changed, and this is their whole snippet set.
    ///
    /// A list rather than one language's set: a deactivated pack has to remove
    /// what it contributed, so the client replaces the set instead of adding.
    Snippets(Vec<acpilot_extensions::SnippetSet>),
    /// A turn was accepted.
    Prompted {
        /// Session id.
        session_id: String,
        /// Sequence the turn's output starts at.
        first_seq: u64,
        /// Identifier for the turn.
        turn_id: String,
    },
    /// Something the user should read, but which is not a transcript event.
    Status(String),
    /// The settings named a different theme, and it resolved.
    ///
    /// Not from the daemon. The watcher in [`crate::watch_theme`] sends this. It
    /// arrives through the same channel as everything else, so a theme change is one
    /// more thing the loop applies. It is not a second path into the state.
    Theme(crate::theme::Theme),
}

/// The worker's handle: where requests go, and the thread running it.
pub struct Worker {
    requests: UnboundedSender<Request>,
}

impl Worker {
    /// Send a request. A closed channel means the worker is gone, which the UI
    /// treats as a failed daemon and shows in the status line.
    pub fn send(&self, request: Request) {
        let _ = self.requests.send(request);
    }
}

/// Start the worker for the daemon at `daemon`, with `token` when it has one.
pub fn spawn(
    daemon: String,
    token: Option<String>,
    terminal: Option<crate::TerminalColours>,
    profile: Option<std::path::PathBuf>,
    updates: UnboundedSender<Update>,
) -> Worker {
    let (requests, receiver) = tokio::sync::mpsc::unbounded_channel();
    std::thread::Builder::new()
        .name("acpilot-tui-client".to_owned())
        .spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build();
            match runtime {
                Ok(runtime) => {
                    let client = match &token {
                        Some(token) => Client::with_token(daemon, token),
                        None => Client::new(daemon),
                    };
                    // The attach needs the token too, and the client keeps it
                    // private: the worker is the one that resolves it. It is
                    // passed along rather than looked up again.
                    runtime.block_on(run(client, token, terminal, profile, receiver, updates))
                }
                Err(error) => {
                    let _ = updates.send(Update::Status(format!(
                        "no runtime for the daemon client: {error}"
                    )));
                }
            }
        })
        .expect("the TUI client thread starts");
    Worker { requests }
}

/// What the worker sends the attach task.
#[derive(Debug)]
enum TerminalCommand {
    /// Bytes to type.
    Write(Vec<u8>),
    /// A new shape for the screen.
    Resize(TerminalSize),
    /// Leave, without ending the program.
    Close,
}

/// The task holding one attach, and the way to talk to it.
struct TerminalLink {
    commands: UnboundedSender<TerminalCommand>,
    task: tokio::task::JoinHandle<()>,
}

/// Start following one terminal, replacing nothing: the caller drops the old link.
fn start_attach(
    endpoint: &str,
    token: Option<String>,
    id: String,
    updates: &UnboundedSender<Update>,
) -> TerminalLink {
    let (commands, receiver) = tokio::sync::mpsc::unbounded_channel();
    let task = tokio::spawn(follow_terminal(
        endpoint.to_owned(),
        token,
        id,
        receiver,
        updates.clone(),
    ));
    TerminalLink { commands, task }
}

/// This client's id for the buffers it queues.
///
/// The daemon keys a held text by buffer, so two windows on one file keep two
/// entries. One process holds one editor, and a pid tells two windows apart.
fn buffer_id() -> String {
    format!("tui-{}", std::process::id())
}

/// The paths whose held text belongs to this client's buffer.
fn own_paths(summary: &acpilot_proto::file::OutboxSummary, buffer: &str) -> Vec<String> {
    summary
        .entries
        .iter()
        .filter(|entry| entry.buffer.as_deref() == Some(buffer))
        .map(|entry| entry.path.clone())
        .collect()
}

/// Write every buffer the daemon holds, and say what happened to them.
///
/// Called when the transports answer again, and on a timer while the daemon still
/// holds something. A conflict is the one answer the status line must carry. The
/// daemon did not write it, and somebody has to decide.
///
/// Answers whether a later flush could still write something. A conflict cannot:
/// it waits for a person.
async fn flush_outbox(client: &Client, updates: &UnboundedSender<Update>) -> bool {
    // Which of the held texts are this pane's own. A flush writes every buffer the
    // daemon holds, and its answer names paths only. Adopting another window's etag
    // would let the next Ctrl-S overwrite that window's text without a merge. When
    // the listing fails, this pane reports no save: a write that is not ours must
    // never become this pane's version.
    let ours = client
        .outbox()
        .await
        .map(|summary| own_paths(&summary, &buffer_id()))
        .unwrap_or_default();
    let Ok(answer) = client.flush_outbox().await else {
        // A flush that could not be made is the next reconnect's work. The badge
        // already says the transport is not there.
        return true;
    };
    for content in answer.written.iter().filter(|c| ours.contains(&c.path)) {
        let _ = updates.send(Update::Saved {
            path: content.path.clone(),
            etag: content.etag.clone(),
            text: content.text.clone(),
        });
    }
    // Only this pane's buffer is a question for this pane. A conflict for another
    // window's buffer belongs to that window, which hears about it on its own retry.
    // A card here would offer to write text nobody in this window typed.
    for conflict in answer
        .conflicts
        .iter()
        .filter(|conflict| ours.contains(&conflict.path))
    {
        let _ = updates.send(Update::HeldConflict {
            path: conflict.path.clone(),
            disk: conflict.text.clone(),
            queued: conflict.queued.clone(),
            etag: conflict.etag.clone(),
            merged: conflict.merged.clone(),
        });
    }
    let theirs: Vec<&str> = answer
        .conflicts
        .iter()
        .map(|conflict| conflict.path.as_str())
        .filter(|path| !ours.contains(&(*path).to_owned()))
        .collect();
    if !theirs.is_empty() {
        // The daemon wrote nothing for these, and this window cannot answer for
        // them. Saying which ones is the help it can give.
        let _ = updates.send(Update::Status(format!(
            "{} changed on disk · another window holds the buffer",
            theirs.join(", ")
        )));
    } else if !answer.written.is_empty() {
        let paths: Vec<&str> = answer
            .written
            .iter()
            .map(|content| content.path.as_str())
            .collect();
        let _ = updates.send(Update::Status(format!(
            "wrote the held buffer · {}",
            paths.join(", ")
        )));
    }
    answer
        .remaining
        .iter()
        .any(|entry| entry.state != acpilot_proto::file::OutboxState::Conflict)
}

async fn run(
    client: Client,
    token: Option<String>,
    terminal: Option<crate::TerminalColours>,
    profile: Option<std::path::PathBuf>,
    mut requests: UnboundedReceiver<Request>,
    updates: UnboundedSender<Update>,
) {
    match client.health().await {
        Ok(health) => {
            if let Some(workspace) = &health.workspace {
                let _ = updates.send(Update::Workspace(workspace.clone()));
            }
            let _ = updates.send(Update::Health {
                version: health.version,
            });
        }
        Err(error) => {
            let _ = updates.send(Update::Status(format!(
                "cannot reach {}: {error}",
                client.base()
            )));
        }
    }
    refresh(&client, false, &updates).await;

    // The profile-wide stream is what raises a permission card without the user
    // pressing anything. What says the settings changed when this client
    // cannot see the daemon's disk itself. It runs for the life of the TUI.
    {
        let client = client.clone();
        let updates = updates.clone();
        tokio::spawn(async move { follow_permissions(client, terminal, profile, updates).await });
    }

    let mut open: Option<(String, tokio::task::JoinHandle<()>)> = None;
    // One attach at a time, like the pane. The task owns the socket. This is how
    // the loop types into it and how it is stopped.
    let mut terminal: Option<TerminalLink> = None;
    // Whether every transport answered at the last poll. A host that comes back is
    // the moment the outbox can be written. The first answer counts as a reconnect,
    // so a TUI started beside a restarted daemon drains the queue too.
    let mut reached = false;
    let mut outbox = OutboxRetry::new(tokio::time::Instant::now());
    let mut poll = tokio::time::interval(POLL);
    poll.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut stats = tokio::time::interval(STATS_POLL);
    stats.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    loop {
        tokio::select! {
            _ = poll.tick() => {
                match client.sessions().await {
                    Ok(sessions) => { let _ = updates.send(Update::Sessions(sessions)); }
                    // A daemon that went away is reported once per poll. The
                    // status line is a line, not a log.
                    Err(error) => { let _ = updates.send(Update::Status(describe(&error))); }
                }
                // The host rows carry the daemon's transport state. Polled with the
                // sessions because a stalled host is the thing a person is waiting to
                // be told about, and the badge is the telling.
                if let Ok(hosts) = client.hosts().await {
                    let worst = acpilot_proto::host::TransportState::worst(
                        hosts.iter().filter_map(|host| host.transport),
                    );
                    let _ = updates.send(Update::Hosts(hosts));
                    if worst == Some(acpilot_proto::host::TransportState::Connected) {
                        let returned = !reached;
                        reached = true;
                        // Ask every FLUSH_POLL while the daemon holds a buffer, not
                        // only on a transition. The cause of a refusal can go away
                        // without a host row changing: a read-only file, or a helper
                        // that was restarting.
                        let now = tokio::time::Instant::now();
                        if outbox.due(returned, now) {
                            let still_held = flush_outbox(&client, &updates).await;
                            outbox.settled(still_held, tokio::time::Instant::now());
                        }
                    } else {
                        reached = false;
                    }
                }
                // The terminal list changes when an agent opens one, which is
                // exactly when a person wants to attach, so it is polled too.
                if let Some((id, _)) = &open {
                    refresh_terminals(&client, id, &updates).await;
                }
            }
            _ = stats.tick() => refresh_stats(&client, &updates).await,
            request = requests.recv() => match request {
                None | Some(Request::Quit) => {
                    if let Some((_, task)) = open.take() {
                        task.abort();
                    }
                    if let Some(link) = terminal.take() {
                        link.task.abort();
                    }
                    return;
                }
                // Which terminal is the app's question, not the worker's. The app
                // has the list on screen and the picker in front of it. A dead
                // terminal still has a screen worth looking at. A
                // closed one attaches the same way.
                Some(Request::OpenTerminal { id }) => {
                    if let Some(link) = terminal.take() {
                        link.task.abort();
                    }
                    terminal = Some(start_attach(client.base(), token.clone(), id, &updates));
                }
                // The daemon starts the shell and answers with it running, so the
                // attach below cannot arrive before there is a screen to attach to.
                Some(Request::NewTerminal { workspace, size }) => {
                    let Some((session, _)) = &open else {
                        let _ = updates.send(Update::Status("no session is open".to_owned()));
                        continue;
                    };
                    let request = acpilot_proto::terminal::CreateTerminalRequest {
                        session_id: Some(session.clone()),
                        workspace,
                        command: None,
                        args: Vec::new(),
                        cwd: None,
                        size,
                    };
                    match client.create_terminal(&request).await {
                        Ok(summary) => {
                            let _ = updates.send(Update::Status(format!(
                                "started {} · attaching",
                                summary.command
                            )));
                            refresh_terminals(&client, session, &updates).await;
                            if let Some(link) = terminal.take() {
                                link.task.abort();
                            }
                            let id = summary.id;
                            terminal = Some(start_attach(client.base(), token.clone(), id, &updates));
                        }
                        Err(error) => {
                            let _ = updates.send(Update::Status(describe(&error)));
                        }
                    }
                }
                Some(Request::TerminalWrite(bytes)) => {
                    if let Some(link) = &terminal {
                        let _ = link.commands.send(TerminalCommand::Write(bytes));
                    }
                }
                Some(Request::TerminalResize(size)) => {
                    if let Some(link) = &terminal {
                        let _ = link.commands.send(TerminalCommand::Resize(size));
                    }
                }
                Some(Request::CloseTerminal) => {
                    if let Some(link) = terminal.take() {
                        let _ = link.commands.send(TerminalCommand::Close);
                    }
                }
                Some(Request::Refresh { include_ignored }) => {
                    refresh(&client, include_ignored, &updates).await;
                }
                Some(Request::TestHost { id }) => match client.test_host(&id).await {
                    Ok(host) => {
                        let state = host
                            .transport
                            .map_or_else(|| "no state".to_owned(), |state| format!("{state:?}").to_lowercase());
                        let _ = updates.send(Update::Status(format!("tested {} · {state}", host.label)));
                        if let Ok(hosts) = client.hosts().await {
                            let _ = updates.send(Update::Hosts(hosts));
                        }
                    }
                    Err(error) => {
                        let _ = updates.send(Update::Status(describe(&error)));
                    }
                },
                Some(Request::Logs) => match client.logs(None).await {
                    Ok(tail) => {
                        let _ = updates.send(Update::Logs(tail));
                    }
                    Err(error) => {
                        let _ = updates.send(Update::Status(describe(&error)));
                    }
                },
                Some(Request::ListDir {
                    path,
                    include_ignored,
                }) => {
                    match client.files(&path, include_ignored).await {
                        Ok(entries) => {
                            let _ = updates.send(Update::Listing { path, entries });
                        }
                        Err(error) => {
                            let _ = updates.send(Update::Status(describe(&error)));
                        }
                    }
                }
                Some(Request::SearchFiles(query)) => {
                    match client.search_files(&query).await {
                        Ok(entries) => {
                            let _ = updates.send(Update::Found { query, entries });
                        }
                        Err(error) => {
                            let _ = updates.send(Update::Status(describe(&error)));
                        }
                    }
                }
                Some(Request::CompleteFiles(query)) => {
                    match client.search_files(&query).await {
                        Ok(entries) => {
                            let rows = entries
                                .into_iter()
                                .take(8)
                                .map(|entry| entry.path)
                                .collect();
                            let _ = updates.send(Update::Completions { query, rows });
                        }
                        Err(error) => {
                            let _ = updates.send(Update::Status(describe(&error)));
                        }
                    }
                }
                Some(Request::SaveFile {
                    path,
                    text,
                    etag,
                    base,
                    format,
                }) => {
                    let (text, formatted) = if format {
                        match client.format_file(&path, &text).await {
                            Ok(answer) if answer.formatted => (answer.text, answer.server),
                            Ok(answer) => {
                                if let Some(reason) = answer.reason {
                                    let _ = updates.send(Update::Status(format!(
                                        "saving unformatted · {reason}"
                                    )));
                                }
                                (answer.text, None)
                            }
                            Err(error) => {
                                let _ = updates.send(Update::Status(format!(
                                    "saving unformatted · {error}"
                                )));
                                (text, None)
                            }
                        }
                    } else {
                        (text, None)
                    };
                    let body = acpilot_proto::file::FileWriteRequest {
                        workspace: None,
                        path: path.clone(),
                        text: text.clone(),
                        if_match: Some(etag.clone()),
                    };
                    match client.write_file(&body).await {
                        Ok(content) => match formatted {
                            Some(server) => {
                                let _ = updates.send(Update::FormattedSaved {
                                    path: content.path,
                                    text,
                                    etag: content.etag,
                                    server,
                                });
                            }
                            None => {
                                let _ = updates.send(Update::Saved {
                                    path: content.path,
                                    etag: content.etag,
                                    text,
                                });
                            }
                        },
                        Err(error) => {
                            // A refused save has nowhere else to go. The daemon holds
                            // the buffer, so the text is not lost while the status line
                            // says why the file did not take it. The flush writes it
                            // when the file and the transport agree.
                            let queued = client
                                .queue_edit(&acpilot_proto::file::OutboxEditRequest {
                                    workspace: None,
                                    buffer: Some(buffer_id()),
                                    path: path.clone(),
                                    text: text.clone(),
                                    base_etag: Some(etag),
                                    base_text: base,
                                })
                                .await;
                            let mut accepted = false;
                            let message = match queued {
                                Ok(entry)
                                    if entry.state
                                        == acpilot_proto::file::OutboxState::Conflict =>
                                {
                                    accepted = true;
                                    format!(
                                        "held {path} · the file changed on disk; the daemon keeps this buffer until it is resolved"
                                    )
                                }
                                Ok(_) => {
                                    accepted = true;
                                    format!("held {path} · the daemon writes it when the file agrees")
                                }
                                Err(_) => describe(&error),
                            };
                            let _ = updates.send(Update::Status(message));
                            if accepted {
                                outbox.queued();
                            }
                        }
                    }
                }
                Some(Request::Grep(query)) => {
                    match client.grep(&query).await {
                        Ok(matches) => {
                            let _ = updates.send(Update::Matches { query, matches });
                        }
                        Err(error) => {
                            let _ = updates.send(Update::Status(describe(&error)));
                        }
                    }
                }
                Some(Request::LabLoad) => {
                    let recipes = client.recipes().await;
                    let models = client.models().await;
                    let skills = client.skills().await;
                    match (recipes, models, skills) {
                        (Ok(recipes), Ok(catalogue), Ok(skills)) => {
                            let _ = updates.send(Update::LabLoaded {
                                recipes,
                                models: catalogue.models,
                                problems: catalogue.problems,
                                skills,
                            });
                        }
                        (Err(error), _, _) | (_, Err(error), _) | (_, _, Err(error)) => {
                            let _ = updates.send(Update::LabError(describe(&error)));
                        }
                    }
                }
                Some(Request::LabRuns(id)) => match client.runs(&id).await {
                    Ok(page) => {
                        let _ = updates.send(Update::LabRuns(page.runs));
                    }
                    Err(error) => {
                        let _ = updates.send(Update::LabError(describe(&error)));
                    }
                },
                Some(Request::LabSkillSave(draft)) => match client.save_skill(&draft).await {
                    Ok(skill) => {
                        let _ = updates.send(Update::LabSkillSaved(skill));
                        refresh_skills(&client, &updates).await;
                    }
                    Err(error) => {
                        let _ = updates.send(Update::LabError(describe(&error)));
                    }
                },
                Some(Request::LabRecord { recipe, run }) => {
                    match client.run_record(&recipe, &run).await {
                        Ok(record) => {
                            let _ = updates.send(Update::LabRecord(Box::new(record)));
                        }
                        Err(error) => {
                            let _ = updates.send(Update::LabError(describe(&error)));
                        }
                    }
                }
                Some(Request::LabSave(recipe)) => {
                    // Every editable field travels: the lab's draft is the whole
                    // recipe it drew. A patch of one field would be a save that
                    // silently dropped the others.
                    let patch = acpilot_proto::model::RecipePatch {
                        label: Some(recipe.label.clone()),
                        provider_id: Some(recipe.provider_id.clone()),
                        model_id: Some(recipe.model_id.clone()),
                        system_prompt: Some(recipe.system_prompt.clone()),
                        sampling: Some(recipe.sampling.clone()),
                        context: Some(recipe.context.clone()),
                        tools: Some(recipe.tools.clone()),
                        skills: Some(recipe.skills.clone()),
                        notes: recipe.notes.clone(),
                    };
                    match client.patch_recipe(&recipe.id, &patch).await {
                        Ok(recipe) => {
                            let _ = updates.send(Update::LabSaved(recipe));
                        }
                        Err(error) => {
                            let _ = updates.send(Update::LabError(describe(&error)));
                        }
                    }
                }
                Some(Request::LabRun {
                    recipe,
                    root,
                    request,
                }) => {
                    // Its own task: a generation is seconds, and the worker's loop
                    // must keep delivering polls, keys and the terminal while it
                    // runs. The run cannot be cancelled yet. Closing the lab leaves
                    // it streaming into a lab nobody draws.
                    let client = client.clone();
                    let updates = updates.clone();
                    tokio::spawn(async move {
                        let root = (!root.is_empty()).then_some(root.as_str());
                        let mut frames = client.run_recipe(&recipe, root, &request);
                        while let Some(frame) = frames.next().await {
                            match frame {
                                Ok(ModelRunStream::Started { run_id }) => {
                                    let _ = updates.send(Update::LabRunStarted { run_id });
                                }
                                Ok(ModelRunStream::Delta { text, .. }) => {
                                    let _ = updates.send(Update::LabRunDelta(text));
                                }
                                Ok(ModelRunStream::Thought { text, .. }) => {
                                    let _ = updates.send(Update::LabThought(text));
                                }
                                Ok(ModelRunStream::Finished(run)) => {
                                    let _ = updates.send(Update::LabRunFinished(run));
                                    break;
                                }
                                Ok(ModelRunStream::Other { .. }) => {}
                                Err(error) => {
                                    let _ = updates.send(Update::LabError(describe(&error)));
                                    break;
                                }
                            }
                        }
                        if let Ok(page) = client.runs(&recipe).await {
                            let _ = updates.send(Update::LabRuns(page.runs));
                        }
                    });
                }
                Some(Request::Git) => match read_source(&client).await {
                    Ok(update) => {
                        let _ = updates.send(update);
                    }
                    Err(error) => {
                        let _ = updates.send(Update::GitError(error));
                    }
                },
                Some(Request::Stage { path }) => {
                    match client.stage(std::slice::from_ref(&path)).await {
                        Ok(_) => match read_source(&client).await {
                            Ok(update) => {
                                let _ = updates.send(update);
                            }
                            Err(error) => {
                                let _ = updates.send(Update::GitError(format!(
                                    "staged {path}, but could not read the index again: {error}"
                                )));
                            }
                        },
                        Err(error) => {
                            let _ = updates.send(Update::GitError(describe(&error)));
                        }
                    }
                }
                Some(Request::StageHunk { path, hunk }) => {
                    match client.stage_hunk(&path, hunk).await {
                        Ok(_) => match read_source(&client).await {
                            Ok(update) => {
                                let _ = updates.send(update);
                            }
                            Err(error) => {
                                let _ = updates.send(Update::GitError(format!(
                                    "staged {path} hunk {}, but could not read the index again: {error}",
                                    hunk + 1
                                )));
                            }
                        },
                        Err(error) => {
                            let _ = updates.send(Update::GitError(describe(&error)));
                        }
                    }
                }
                Some(Request::Unstage { path }) => {
                    match client.unstage(std::slice::from_ref(&path)).await {
                        Ok(_) => match read_source(&client).await {
                            Ok(update) => {
                                let _ = updates.send(update);
                            }
                            Err(error) => {
                                let _ = updates.send(Update::GitError(format!(
                                    "unstaged {path}, but could not read the index again: {error}"
                                )));
                            }
                        },
                        Err(error) => {
                            let _ = updates.send(Update::GitError(describe(&error)));
                        }
                    }
                }
                Some(Request::Discard { path }) => {
                    match client.discard(std::slice::from_ref(&path)).await {
                        Ok(_) => match read_source(&client).await {
                            Ok(update) => {
                                let _ = updates.send(update);
                            }
                            Err(error) => {
                                let _ = updates.send(Update::GitError(format!(
                                    "discarded {path}, but could not read the status again: {error}"
                                )));
                            }
                        },
                        Err(error) => {
                            let _ = updates.send(Update::GitError(describe(&error)));
                        }
                    }
                }
                Some(Request::Checkout { path }) => {
                    match client.checkout(std::slice::from_ref(&path)).await {
                        Ok(_) => match read_source(&client).await {
                            Ok(update) => {
                                let _ = updates.send(update);
                            }
                            Err(error) => {
                                let _ = updates.send(Update::GitError(format!(
                                    "checked out {path}, but could not read the status again: {error}"
                                )));
                            }
                        },
                        Err(error) => {
                            let _ = updates.send(Update::GitError(describe(&error)));
                        }
                    }
                }
                Some(Request::GenerateCommit { session_id }) => {
                    match client.commit_message(&session_id).await {
                        Ok(draft) => {
                            let _ = updates.send(Update::CommitDraft(draft));
                        }
                        Err(error) => {
                            let _ = updates.send(Update::CommitError(describe(&error)));
                        }
                    }
                }
                Some(Request::Commit { message }) => match client.commit(&message).await {
                    Ok(commit) => {
                        let _ = updates.send(Update::Committed(commit));
                    }
                    Err(error) => {
                        let _ = updates.send(Update::CommitError(describe(&error)));
                    }
                },
                Some(Request::References {
                    name,
                    path,
                    offset,
                    text,
                }) => {
                    match client.references(&name, Some((&path, offset, &text))).await {
                        Ok(hits) => {
                            let _ = updates.send(Update::References { name, hits });
                        }
                        Err(error) => {
                            let _ = updates.send(Update::Status(describe(&error)));
                        }
                    }
                }
                Some(Request::Diagnostics { path, text }) => {
                    match client.diagnostics(&path, &text).await {
                        Ok(problems) => {
                            let _ = updates.send(Update::Diagnostics { path, problems });
                        }
                        Err(error) => {
                            let _ = updates.send(Update::DiagnosticsUnanswered {
                                path,
                                message: describe(&error),
                            });
                        }
                    }
                }
                Some(Request::LspStatus) => match client.lsp_servers().await {
                    Ok(servers) => {
                        // A row nobody approved is the one answer that is not a status
                        // line: it has to be answered. The list travels and the UI
                        // asks. Everything else is the glance this command is for.
                        if servers
                            .iter()
                            .any(|server| {
                                server.status == acpilot_proto::lsp::LspServerStatus::Untrusted
                            })
                        {
                            let _ = updates.send(Update::LspServers(servers));
                        } else {
                            let _ = updates.send(Update::LspStatusList(servers.clone()));
                            let _ = updates.send(Update::Status(language_servers_line(&servers)));
                        }
                    }
                    Err(error) => {
                        let _ = updates.send(Update::Status(describe(&error)));
                    }
                },
                Some(Request::LspCatalog { language }) => {
                    match client.lsp_catalog(language.as_deref()).await {
                        Ok(servers) => {
                            let _ = updates.send(Update::LspCatalog {
                                language: language.unwrap_or_default(),
                                servers,
                                error: None,
                            });
                        }
                        Err(error) => {
                            let _ = updates.send(Update::LspCatalog {
                                language: language.unwrap_or_default(),
                                servers: Vec::new(),
                                error: Some(describe(&error)),
                            });
                        }
                    }
                }
                Some(Request::InstallLspServer {
                    language,
                    id,
                    version,
                }) => {
                    let request = acpilot_proto::lsp::LspInstallRequest {
                        id,
                        version,
                        language: Some(language.clone()),
                    };
                    match client.install_lsp_server(&request).await {
                        Ok(server) => {
                            if let Ok(servers) = client.lsp_servers().await {
                                let _ = updates.send(Update::LspStatusList(servers));
                            }
                            let _ = updates.send(Update::Status(format!(
                                "installed {} · selected for {language}",
                                server.name
                            )));
                        }
                        Err(error) => {
                            let _ = updates.send(Update::Status(describe(&error)));
                        }
                    }
                }
                Some(Request::SelectLspServer { language, id }) => {
                    match client.select_language_server(&language, &id).await {
                        Ok(server) => {
                            if let Ok(servers) = client.lsp_servers().await {
                                let _ = updates.send(Update::LspStatusList(servers));
                            }
                            let _ = updates.send(Update::Status(format!(
                                "selected {} for {language}",
                                server.command
                            )));
                        }
                        Err(error) => {
                            let _ = updates.send(Update::Status(describe(&error)));
                        }
                    }
                },
                Some(Request::TrustLanguageServer { language }) => {
                    match client.trust_language_server(&language).await {
                        Ok(server) => {
                            let _ = updates.send(Update::Status(approved_server(&server)));
                        }
                        Err(error) => {
                            let _ = updates.send(Update::Status(describe(&error)));
                        }
                    }
                }
                Some(Request::ProjectMap) => {
                    match client.project_map().await {
                        Ok(map) => {
                            let _ = updates.send(Update::ProjectMap(map));
                        }
                        Err(error) => {
                            let _ = updates.send(Update::Status(describe(&error)));
                        }
                    }
                }
                Some(Request::WriteHeld { path, text, etag }) => {
                    let body = acpilot_proto::file::FileWriteRequest {
                        workspace: None,
                        path: path.clone(),
                        text: text.clone(),
                        if_match: Some(etag),
                    };
                    match client.write_file(&body).await {
                        Ok(content) => {
                            // The write settles the entry. Leaving it would ask the same
                            // question again on the next flush.
                            let _ = client.discard_outbox(&path).await;
                            let message = format!("kept the held buffer for {path}");
                            let _ = updates.send(Update::Saved {
                                path: content.path,
                                etag: content.etag,
                                text,
                            });
                            let _ = updates.send(Update::HeldSettled { path, message });
                        }
                        Err(error) => {
                            let _ = updates.send(Update::HeldSettled {
                                path,
                                message: format!("the held buffer is still queued · {error}"),
                            });
                        }
                    }
                }
                Some(Request::TakeTheirs { path }) => {
                    let discarded = client.discard_outbox(&path).await;
                    match client.file(&path).await {
                        Ok(content) => {
                            let message = match discarded {
                                Ok(()) => format!("{path} shows the disk's version"),
                                Err(error) => format!("{path} shows the disk's version · {error}"),
                            };
                            let _ = updates.send(Update::File {
                                path: content.path,
                                text: content.text,
                                etag: content.etag,
                                marks: content.marks,
                            });
                            let _ = updates.send(Update::HeldSettled { path, message });
                        }
                        Err(error) => {
                            let _ = updates.send(Update::HeldSettled {
                                path,
                                message: describe(&error),
                            });
                        }
                    }
                }
                Some(Request::DiscardHeld { path }) => {
                    let message = match client.discard_outbox(&path).await {
                        Ok(()) => format!("discarded the held buffer for {path}"),
                        Err(error) => format!("the held buffer is still queued · {error}"),
                    };
                    let _ = updates.send(Update::HeldSettled { path, message });
                }
                Some(Request::OpenFile(path)) => {
                    match client.file(&path).await {
                        Ok(content) => {
                            let _ = updates.send(Update::File {
                                path: content.path,
                                text: content.text,
                                etag: content.etag,
                                marks: content.marks,
                            });
                        }
                        Err(error) => {
                            let _ = updates.send(Update::Status(describe(&error)));
                        }
                    }
                }
                Some(Request::Select(id)) => {
                    if let Some((existing, _)) = &open
                        && existing == &id
                    {
                        continue;
                    }
                    if let Some((_, task)) = open.take() {
                        task.abort();
                    }
                    let _ = updates.send(Update::Opened { id: id.clone() });
                    let task = {
                        let client = client.clone();
                        let updates = updates.clone();
                        let id = id.clone();
                        tokio::spawn(async move { follow_session(client, id, updates).await })
                    };
                    refresh_terminals(&client, &id, &updates).await;
                    open = Some((id, task));
                }
                Some(Request::Prompt(text)) => {
                    let Some((id, _)) = &open else {
                        let _ = updates.send(Update::Status("no session is open".to_owned()));
                        continue;
                    };
                    match client.prompt(id, text).await {
                        Ok(accepted) => {
                            let _ = updates.send(Update::Prompted {
                                session_id: accepted.session_id,
                                first_seq: accepted.first_seq,
                                turn_id: accepted.turn_id,
                            });
                            refresh_sessions(&client, &updates).await;
                        }
                        Err(error) => {
                            let _ = updates.send(Update::Status(describe(&error)));
                        }
                    }
                }
                Some(Request::Cancel) => {
                    let Some((id, _)) = &open else { continue };
                    match client.cancel(id).await {
                        Ok(outcome) if outcome.cancelled => {
                            let turn = outcome.turn_id.unwrap_or_default();
                            let _ = updates.send(Update::Status(format!("cancel sent for {turn}")));
                        }
                        Ok(_) => {
                            let _ = updates.send(Update::Status("no turn was running".to_owned()));
                        }
                        Err(error) => { let _ = updates.send(Update::Status(describe(&error))); }
                    }
                }
                Some(Request::New { agent, skills }) => {
                    let request = CreateSessionRequest {
                        // The daemon serves one workspace. An empty id means it.
                        workspace_id: String::new(),
                        agent_id: agent,
                        title: None,
                        skills,
                    };
                    match client.create_session(&request).await {
                        Ok(summary) => {
                            let _ = updates.send(Update::Opened {
                                id: summary.id.clone(),
                            });
                            if let Some((_, task)) = open.take() {
                                task.abort();
                            }
                            let task = {
                                let client = client.clone();
                                let updates = updates.clone();
                                let id = summary.id.clone();
                                tokio::spawn(async move { follow_session(client, id, updates).await })
                            };
                            open = Some((summary.id.clone(), task));
                            refresh_sessions(&client, &updates).await;
                            refresh_terminals(&client, &summary.id, &updates).await;
                        }
                        Err(error) => {
                            let _ = updates.send(Update::Status(describe(&error)));
                        }
                    }
                }
                Some(Request::Delete(id)) => {
                    if let Some((existing, _)) = &open
                        && existing == &id
                        && let Some((_, task)) = open.take()
                    {
                        task.abort();
                    }
                    match client.delete_session(&id).await {
                        Ok(summary) => {
                            let _ = updates.send(Update::Status(format!("ended {}", summary.id)));
                            refresh_sessions(&client, &updates).await;
                        }
                        Err(error) => {
                            let _ = updates.send(Update::Status(describe(&error)));
                        }
                    }
                }
                Some(Request::Resolve { id, option }) => {
                    match client.resolve(&id, option).await {
                        Ok(decision) => {
                            let _ = updates.send(Update::Status(format!(
                                "answered {}: {}",
                                id, decision.decided_by
                            )));
                            refresh_permissions(&client, &updates).await;
                        }
                        Err(error) => {
                            let _ = updates.send(Update::Status(describe(&error)));
                            refresh_permissions(&client, &updates).await;
                        }
                    }
                }
                Some(Request::TrustAgent { id }) => match client.trust_agent(&id).await {
                    Ok(agent) => {
                        let _ = updates.send(Update::Status(approved(&agent)));
                        refresh_agents(&client, &updates).await;
                    }
                    Err(error) => {
                        let _ = updates.send(Update::Status(describe(&error)));
                    }
                },
            }
        }
    }
}

/// The sentence a recorded pin leaves on the status line.
///
/// It names the pack when one contributed the agent, because that is the thing a
/// person just decided about. It says what to do next rather than claiming a
/// session started: approving a binary is not starting one.
fn approved(agent: &AgentSummary) -> String {
    match &agent.extension {
        Some(pack) => format!(
            "approved {} from {pack} · pick it again to run it",
            agent.name
        ),
        None => format!("approved {} · pick it again to run it", agent.name),
    }
}

/// The sentence approving a language server leaves on the status line.
///
/// It names the pack and the program, because that pair is what a person just decided
/// about. It does not claim the server is running: approving a command is not
/// starting one.
fn approved_server(server: &acpilot_proto::lsp::LspServerSummary) -> String {
    let language = server
        .languages
        .first()
        .map_or(server.id.as_str(), String::as_str);
    match &server.extension {
        Some(pack) => format!("approved {language} · {} from {pack}", server.command),
        None => format!("approved {language} · {}", server.command),
    }
}

/// Re-read the roster, so a row that was just approved stops asking.
async fn refresh_agents(client: &Client, updates: &UnboundedSender<Update>) {
    match client.agents().await {
        Ok(agents) => {
            let _ = updates.send(Update::Agents(agents));
        }
        Err(error) => {
            let _ = updates.send(Update::Status(describe(&error)));
        }
    }
}

/// Re-read everything the UI shows at startup.
async fn refresh(client: &Client, include_ignored: bool, updates: &UnboundedSender<Update>) {
    match client.agents().await {
        Ok(agents) => {
            let _ = updates.send(Update::Agents(agents));
        }
        Err(error) => {
            let _ = updates.send(Update::Status(describe(&error)));
        }
    }
    refresh_sessions(client, updates).await;
    refresh_permissions(client, updates).await;
    refresh_stats(client, updates).await;
    refresh_files(client, include_ignored, updates).await;
    refresh_skills(client, updates).await;
    if let Ok(servers) = client.lsp_servers().await {
        let _ = updates.send(Update::LspStatusList(servers));
    }
}

/// Read the skills a new session can choose from.
///
/// A daemon with no workspace answers `409`. That is the same absence the tree
/// reports, and a status line on every start would be noise. Any other failure is
/// worth saying, because the picker would otherwise be empty with no reason.
async fn refresh_skills(client: &Client, updates: &UnboundedSender<Update>) {
    match client.skills().await {
        Ok(skills) => {
            let _ = updates.send(Update::Skills(skills));
        }
        Err(error) if error.code() == Some("conflict") => {}
        Err(error) => {
            let _ = updates.send(Update::Status(describe(&error)));
        }
    }
}

/// Read the workspace root, so the tree has rows before a key is pressed.
///
/// The root only: its children arrive when a directory is opened. A daemon with no
/// workspace answers `409` and the status line says so, which is the honest answer
/// to a tree with nothing behind it.
async fn refresh_files(client: &Client, include_ignored: bool, updates: &UnboundedSender<Update>) {
    match client.files("", include_ignored).await {
        Ok(entries) => {
            let _ = updates.send(Update::Listing {
                path: String::new(),
                entries,
            });
        }
        Err(error) => {
            let _ = updates.send(Update::Status(describe(&error)));
        }
    }
}

async fn refresh_sessions(client: &Client, updates: &UnboundedSender<Update>) {
    match client.sessions().await {
        Ok(sessions) => {
            let _ = updates.send(Update::Sessions(sessions));
        }
        Err(error) => {
            let _ = updates.send(Update::Status(describe(&error)));
        }
    }
}

/// Read the panes a person may attach to: the open session's, and the sessionless
/// ones.
///
/// Sent as soon as a session opens as well as on every poll: an agent's shell is
/// exactly what a person presses `Ctrl-T` for. A list that arrives a second
/// later is a pane that says the session has none.
///
/// One request rather than two. `GET /v1/terminals` with no filter is the only
/// listing that can name both. It names the session's panes and the ones an agent
/// opened whose session this daemon could not map. A pane with no session cannot
/// be listed under one. Filtering the answer here is the only way it is ever
/// found.
async fn refresh_terminals(client: &Client, session: &str, updates: &UnboundedSender<Update>) {
    match client.terminals(None).await {
        Ok(terminals) => {
            let _ = updates.send(Update::Terminals(listed(session, terminals)));
        }
        Err(error) => {
            let _ = updates.send(Update::Status(describe(&error)));
        }
    }
}

/// The panes of `session`, plus the panes no session owns.
///
/// Another session's shell is left out. It is already listed where it belongs.
/// Offering it here would be a pane a person could type into without ever having
/// opened the conversation it belongs to.
fn listed(session: &str, terminals: Vec<TerminalSummary>) -> Vec<TerminalSummary> {
    terminals
        .into_iter()
        .filter(|terminal| {
            terminal
                .session_id
                .as_deref()
                .is_none_or(|id| id == session)
        })
        .collect()
}

/// Read the integrations the stats bar draws.
///
/// A daemon that answers with no rows is a daemon with no roster, which the bar
/// says. A request that fails leaves the last rows on screen rather than blanking a
/// bar a person is reading. The status line already reports the failure.
async fn refresh_stats(client: &Client, updates: &UnboundedSender<Update>) {
    match client.stats().await {
        Ok(stats) => {
            let _ = updates.send(Update::Stats(stats));
        }
        Err(error) => {
            let _ = updates.send(Update::Status(describe(&error)));
        }
    }
}

async fn refresh_permissions(client: &Client, updates: &UnboundedSender<Update>) {
    match client.pending_permissions().await {
        Ok(pending) => {
            let _ = updates.send(Update::Permissions(pending));
        }
        Err(error) => {
            let _ = updates.send(Update::Status(describe(&error)));
        }
    }
}

/// Follow one session, reconnecting with the last sequence seen.
async fn follow_session(client: Client, id: String, updates: UnboundedSender<Update>) {
    let mut after = 0;
    loop {
        let frame = client.session_events(&id, after);
        tokio::pin!(frame);
        while let Some(item) = frame.next().await {
            match item {
                Ok(SessionStream::Event(event)) => {
                    after = event.seq;
                    if updates.send(Update::Event(event)).is_err() {
                        return;
                    }
                }
                Ok(SessionStream::Heartbeat { seq }) => after = after.max(seq),
                Ok(SessionStream::Resync { latest_seq }) => {
                    // The stream cannot replay what it dropped. Asking again
                    // from where it now is is the only honest recovery.
                    after = latest_seq;
                    break;
                }
                Ok(SessionStream::Other { .. }) => {}
                Err(error) => {
                    let _ = updates.send(Update::Status(format!(
                        "event stream: {}",
                        describe(&error)
                    )));
                    break;
                }
            }
        }
        tokio::time::sleep(RECONNECT).await;
        if after == 0 {
            // A first connection that never worked: say so once, then keep
            // trying quietly rather than filling the status line every 2 s.
            let _ = updates.send(Update::Status(format!(
                "waiting for session {id} on the daemon"
            )));
            return;
        }
    }
}

/// Hold one terminal attach: type into it, resize it, and forward its screen.
///
/// A task rather than a branch of the worker's loop. The socket is one more source
/// of frames, and the worker is already selecting over three. Giving the attach
/// its own loop is what keeps a quiet terminal from delaying a keystroke or a
/// poll.
async fn follow_terminal(
    endpoint: String,
    token: Option<String>,
    id: String,
    mut commands: UnboundedReceiver<TerminalCommand>,
    updates: UnboundedSender<Update>,
) {
    let mut terminal = match Attached::open(&endpoint, token.as_deref(), &id).await {
        Ok(terminal) => terminal,
        Err(error) => {
            let _ = updates.send(Update::Status(describe(&error)));
            let _ = updates.send(Update::TerminalClosed);
            return;
        }
    };

    loop {
        tokio::select! {
            command = commands.recv() => match command {
                Some(TerminalCommand::Write(bytes)) => {
                    if let Err(error) = terminal.write(&bytes).await {
                        let _ = updates.send(Update::Status(describe(&error)));
                        break;
                    }
                }
                Some(TerminalCommand::Resize(size)) => {
                    if let Err(error) = terminal.resize(size).await {
                        let _ = updates.send(Update::Status(describe(&error)));
                        break;
                    }
                }
                Some(TerminalCommand::Close) | None => break,
            },
            frame = terminal.next() => match frame {
                Ok(Some(TerminalEvent::Attached {
                    terminal,
                    replay_bytes,
                    ..
                })) => {
                    let _ = updates.send(Update::TerminalOpened {
                        terminal,
                        replay_bytes,
                    });
                }
                // The daemon numbers every frame so a pane that resumes can skip
                // what it already drew. This pane draws what arrives and never
                // resumes, so the number has no use here yet.
                Ok(Some(TerminalEvent::Frame { .. })) => {}
                Ok(Some(TerminalEvent::Data(bytes))) => {
                    let _ = updates.send(Update::TerminalData(bytes));
                }
                Ok(Some(TerminalEvent::Exit { code })) => {
                    // The daemon closes after this, so the exit is the last thing
                    // said. The close below is just the socket agreeing.
                    let _ = updates.send(Update::TerminalExited { code });
                }
                Ok(None) => break,
                Err(error) => {
                    let _ = updates.send(Update::Status(describe(&error)));
                    break;
                }
            },
        }
    }
    let _ = updates.send(Update::TerminalClosed);
}

/// Follow the daemon's permission announcements and its settings.
async fn follow_permissions(
    client: Client,
    terminal: Option<crate::TerminalColours>,
    profile: Option<std::path::PathBuf>,
    updates: UnboundedSender<Update>,
) {
    loop {
        let frames = client.profile_events();
        tokio::pin!(frames);
        while let Some(item) = frames.next().await {
            match item {
                Ok(ProfileStream::Permission(request)) => {
                    let _ = updates.send(Update::Status(format!(
                        "{} wants to {}",
                        request.session_id,
                        request.title.to_lowercase()
                    )));
                }
                // The stream opens with the current preferences. A terminal
                // that shares no filesystem with its daemon still starts with the
                // theme the daemon would draw with. A save arrives as the next
                // one. A theme this build cannot resolve is said out loud rather
                // than ignored: it is a preference, and somebody chose it.
                Ok(ProfileStream::Preferences(preferences)) => {
                    let _ = updates.send(Update::Preferences(preferences.clone()));
                    match crate::theme_for_profile(profile.as_deref(), &preferences, terminal) {
                        Some(theme) => {
                            let _ = updates.send(Update::DaemonTheme(theme));
                        }
                        None => {
                            let _ = updates.send(Update::Status(
                                "the daemon's preferences name a theme this build cannot \
                                 resolve; keeping the colours on screen"
                                    .to_owned(),
                            ));
                        }
                    }
                }
                Ok(ProfileStream::PreferencesError(message)) => {
                    let _ = updates.send(Update::PreferencesError(message));
                }
                Ok(ProfileStream::Diagnostics(notice)) => {
                    let _ = updates.send(Update::DiagnosticsPushed(notice));
                }
                // Somebody answered a question this terminal may be showing. The
                // pending list is state. The answer is to refetch it rather than
                // to guess which dialog was open. A second window resolving a
                // request must not leave this one blocking a turn nobody is in.
                Ok(ProfileStream::Resolved { request_id, .. }) => {
                    let _ = updates.send(Update::Status(format!(
                        "{request_id} was answered elsewhere"
                    )));
                    refresh_permissions(&client, &updates).await;
                }
                Ok(ProfileStream::Resync) | Ok(ProfileStream::Heartbeat) => {
                    let _ = refresh_permissions(&client, &updates).await;
                }
                Ok(ProfileStream::Other { .. }) => {}
                Err(error) => {
                    let _ = updates.send(Update::Status(format!(
                        "permission stream: {}",
                        describe(&error)
                    )));
                    break;
                }
            }
            // The announcement says a request exists. The pending list is the
            // state. Refetching keeps the modal and the list from disagreeing.
            let _ = refresh_permissions(&client, &updates).await;
        }
        tokio::time::sleep(RECONNECT).await;
    }
}

/// Start the design pass's worker: the seeded world instead of a daemon.
///
/// It speaks the same [`Update`] channel the real worker does, so the UI cannot
/// tell the difference. Which is the point of the exercise. What changes is who
/// answers: the fixture replays a stored transcript when a session opens, replies
/// to a prompt from a script. Hands a terminal attach a screen it kept.
/// Everything a pane draws is still the pane's own code.
pub fn spawn_demo(demo: acpilot_demo::Demo, updates: UnboundedSender<Update>) -> Worker {
    let (requests, receiver) = tokio::sync::mpsc::unbounded_channel();
    std::thread::Builder::new()
        .name("acpilot-tui-demo".to_owned())
        .spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build();
            match runtime {
                Ok(runtime) => runtime.block_on(run_demo(demo, receiver, updates)),
                Err(error) => {
                    let _ = updates.send(Update::Status(format!(
                        "no runtime for the seeded world: {error}"
                    )));
                }
            }
        })
        .expect("the demo thread starts");
    Worker { requests }
}

/// How long the seeded transcript takes between events.
///
/// Slow enough to see a chunk arrive, and fast enough that a design review does
/// not wait. The point is that the panes work while events stream, not that the
/// fixture is quick.
const REPLAY: Duration = Duration::from_millis(45);

async fn run_demo(
    demo: acpilot_demo::Demo,
    mut requests: UnboundedReceiver<Request>,
    updates: UnboundedSender<Update>,
) {
    announce(&demo, &updates);
    // Sequences continue past the seeded transcript, so a scripted reply can never
    // collide with a replayed event and be dropped as a duplicate.
    let mut seq = demo
        .sessions
        .iter()
        .flat_map(|fixture| fixture.events.iter().map(|event| event.seq))
        .max()
        .unwrap_or(0);

    while let Some(request) = requests.recv().await {
        match request {
            Request::Quit => return,
            // The design pass has one tree and one file, and says so rather than
            // pretending a fixture is a workspace.
            Request::ListDir { .. } => {
                let _ = updates.send(Update::Status(
                    "design pass · the tree is the fixture's".to_owned(),
                ));
            }
            Request::SearchFiles(query) => {
                let _ = updates.send(Update::Status(format!(
                    "design pass · no workspace to walk for {query}"
                )));
            }
            // The fixture is the design pass's own buffer. It is not a file: a
            // save has nowhere to go. The status line says which world the window
            // is in rather than pretending a write happened.
            Request::SaveFile { path, .. } => {
                let _ = updates.send(Update::Status(format!(
                    "design pass · {path} is the fixture's text"
                )));
            }
            Request::Git => {
                let _ = updates.send(Update::Status(
                    "design pass · the changed file is the fixture's".to_owned(),
                ));
            }
            Request::WriteHeld { .. }
            | Request::TakeTheirs { .. }
            | Request::DiscardHeld { .. } => {
                let _ = updates.send(Update::Status(
                    "design pass · there is no daemon to hold a buffer".to_owned(),
                ));
            }
            Request::Stage { .. } | Request::StageHunk { .. } | Request::Unstage { .. } => {
                let _ = updates.send(Update::Status(
                    "design pass · the index is the fixture's".to_owned(),
                ));
            }
            Request::Discard { .. } | Request::Checkout { .. } => {
                let _ = updates.send(Update::Status(
                    "design pass · the working tree is the fixture's".to_owned(),
                ));
            }
            Request::GenerateCommit { session_id } => {
                // The design pass has a scripted answer so the composer can be
                // reviewed in its generated state. No model ran.
                let _ = updates.send(Update::CommitDraft(acpilot_proto::git::CommitDraft {
                    message: "feat(tui): ✨ draw the source-control pane\n\nThe changed files and the selected diff are read from the daemon; the composer edits a message before anything is committed.".to_owned(),
                    subject: "feat(tui): ✨ draw the source-control pane".to_owned(),
                    body: "The changed files and the selected diff are read from the daemon; the composer edits a message before anything is committed.".to_owned(),
                    kind: "feat".to_owned(),
                    scope: Some("tui".to_owned()),
                    breaking: false,
                    emoji: Some("✨".to_owned()),
                    generator: format!("session:{session_id}"),
                }));
            }
            Request::Commit { .. } => {
                let _ = updates.send(Update::CommitError(
                    "design pass · nothing was committed".to_owned(),
                ));
            }
            Request::Grep(query) => {
                // The design pass has one file, and greps it: enough to review the
                // list without pretending the fixture is a workspace.
                let needle = query.to_lowercase();
                let matches = demo
                    .editor
                    .lines
                    .iter()
                    .enumerate()
                    .filter(|(_, line)| !needle.is_empty() && line.to_lowercase().contains(&needle))
                    .map(|(index, line)| acpilot_proto::file::GrepMatch {
                        path: demo.editor.path.clone(),
                        line: u32::try_from(index + 1).unwrap_or(u32::MAX),
                        text: line.trim_end().to_owned(),
                    })
                    .collect();
                let _ = updates.send(Update::Matches { query, matches });
            }
            Request::References { name, .. } => {
                // The design pass parses its one fixture: the same filter over the text
                // it drew, so the panel can be reviewed without a workspace.
                let text = demo.editor.lines.join("\n");
                let lines: Vec<&str> = text.split('\n').collect();
                let language = acpilot_text::language_for(&demo.editor.path);
                let hits = acpilot_text::references::uses(language, &text, &name)
                    .into_iter()
                    .map(|hit| acpilot_proto::file::Reference {
                        path: demo.editor.path.clone(),
                        line: u32::try_from(hit.line + 1).unwrap_or(u32::MAX),
                        column: u32::try_from(hit.column + 1).unwrap_or(u32::MAX),
                        text: lines
                            .get(hit.line)
                            .map_or_else(String::new, |line| line.trim_end().to_owned()),
                    })
                    .collect();
                let _ = updates.send(Update::References { name, hits });
            }
            Request::Diagnostics { path, .. } => {
                // No daemon, no server. The design pass says which world it is in,
                // rather than drawing a clean file. That clean file would be a check
                // nobody ran. It is an unanswered question rather than a plain status,
                // so the frame stops saying `checking` the way it would after a real answer.
                let _ = updates.send(Update::DiagnosticsUnanswered {
                    path,
                    message: "no language server · the design pass reads its own text".to_owned(),
                });
            }
            Request::LspStatus => {
                // No daemon, no servers: the design pass says which world it is in
                // rather than reporting an empty list as a fact.
                let _ = updates.send(Update::Status(
                    "design pass · there is no daemon to ask".to_owned(),
                ));
            }
            Request::LspCatalog { language } => {
                let _ = updates.send(Update::LspCatalog {
                    language: language.unwrap_or_default(),
                    servers: Vec::new(),
                    error: Some("design pass · there is no daemon to ask".to_owned()),
                });
            }
            Request::InstallLspServer { .. } | Request::SelectLspServer { .. } => {
                let _ = updates.send(Update::Status(
                    "design pass · there is no daemon to install a server".to_owned(),
                ));
            }
            Request::TrustLanguageServer { .. } => {
                // A pin is a promise the daemon keeps, and this pass has no daemon.
                let _ = updates.send(Update::Status(
                    "design pass · there is no daemon to record a pin".to_owned(),
                ));
            }
            Request::ProjectMap => {
                // The design pass has no workspace, so it has no map: the panel is
                // drawn from its empty state, which is a state worth reviewing.
                let _ = updates.send(Update::Status(
                    "design pass · no workspace to map".to_owned(),
                ));
            }
            Request::OpenFile(path) => {
                if path == demo.editor.path {
                    let _ = updates.send(Update::File {
                        path: demo.editor.path.clone(),
                        text: demo.editor.lines.join("\n"),
                        // The fixture is not a file: no version to replace, and the
                        // repository its gutter was designed against is not read here.
                        etag: String::new(),
                        marks: Vec::new(),
                    });
                } else {
                    let _ = updates.send(Update::Status(format!(
                        "design pass · only {} is behind this tree",
                        demo.editor.path
                    )));
                }
            }
            Request::Select(id) => {
                let Some(fixture) = demo
                    .sessions
                    .iter()
                    .find(|fixture| fixture.summary.id == id)
                else {
                    let _ = updates.send(Update::Status(format!(
                        "the design pass has no session {id}"
                    )));
                    continue;
                };
                let _ = updates.send(Update::Opened {
                    id: fixture.summary.id.clone(),
                });
                for event in &fixture.events {
                    let _ = updates.send(Update::Event(event.clone()));
                    tokio::time::sleep(REPLAY).await;
                }
            }
            Request::CompleteFiles(query) => {
                // The fixture's tree is the only workspace the design pass has, so
                // the popup offers what the tree would open.
                let rows = demo
                    .files
                    .iter()
                    .filter(|node| !node.dir && node.path.contains(query.as_str()))
                    .take(8)
                    .map(|node| node.path.clone())
                    .collect();
                let _ = updates.send(Update::Completions {
                    query: query.clone(),
                    rows,
                });
            }
            Request::LabLoad
            | Request::LabRuns(_)
            | Request::LabRecord { .. }
            | Request::LabSave(_)
            | Request::LabSkillSave(_)
            | Request::LabRun { .. } => {
                let _ = updates.send(Update::Status(
                    "design pass · the model lab needs the daemon".to_owned(),
                ));
            }
            Request::Prompt(_) => {
                // The composer works, the turn does not: the reply is a script, so
                // the pane shows what streaming looks like without pretending a
                // model answered.
                let session = demo
                    .sessions
                    .first()
                    .map(|fixture| fixture.summary.id.clone())
                    .unwrap_or_default();
                for event in acpilot_demo::scripted_reply(seq + 1, &session) {
                    seq = event.seq;
                    let _ = updates.send(Update::Event(event));
                    tokio::time::sleep(REPLAY).await;
                }
                let _ = updates.send(Update::Status(
                    "design pass · the reply is scripted; a real turn needs the daemon".to_owned(),
                ));
            }
            Request::OpenTerminal { id } => {
                let terminal = demo
                    .terminals
                    .iter()
                    .find(|terminal| terminal.id == id)
                    .or_else(|| demo.terminals.first());
                let Some(terminal) = terminal.cloned() else {
                    let _ = updates.send(Update::Status(
                        "the design pass has no terminal to attach".to_owned(),
                    ));
                    continue;
                };
                let screen = demo.terminal_screen.clone().into_bytes();
                let _ = updates.send(Update::TerminalOpened {
                    terminal,
                    replay_bytes: screen.len(),
                });
                let _ = updates.send(Update::TerminalData(screen));
            }
            Request::CloseTerminal => {
                let _ = updates.send(Update::TerminalClosed);
            }
            // A shell is a process, and the design pass has none: saying so is the
            // honest answer to a key that asked for one.
            Request::NewTerminal { .. } => {
                let _ = updates.send(Update::Status(
                    "design pass · no daemon to start a shell".to_owned(),
                ));
            }
            Request::Resolve { id, option } => {
                let _ = updates.send(Update::Status(format!(
                    "design pass · answered {id} with {option:?} · nothing was written"
                )));
                let _ = updates.send(Update::Permissions(Vec::new()));
            }
            Request::Refresh { .. } => announce(&demo, &updates),
            Request::TestHost { .. } | Request::Logs => {
                let _ = updates.send(Update::Status(
                    "design pass · there is no daemon host to test or log to read".to_owned(),
                ));
            }
            // A keystroke into the fixture's shell is not answered: the screen it
            // shows is the one it kept. Pretending to run it would be the one
            // thing a design pass must not do.
            Request::TerminalWrite(_) | Request::TerminalResize(_) => {}
            Request::New { .. } | Request::Delete(_) | Request::Cancel => {
                let _ = updates.send(Update::Status(
                    "design pass · there is no daemon to ask".to_owned(),
                ));
            }
            Request::TrustAgent { .. } => {
                let _ = updates.send(Update::Status(
                    "design pass · no pin was written".to_owned(),
                ));
            }
        }
    }
}

/// Tell the UI what the profile has, the way the daemon's first poll would.
fn announce(demo: &acpilot_demo::Demo, updates: &UnboundedSender<Update>) {
    let _ = updates.send(Update::Agents(demo.agents.clone()));
    let _ = updates.send(Update::Sessions(
        demo.sessions
            .iter()
            .map(|fixture| fixture.summary.clone())
            .collect(),
    ));
    let _ = updates.send(Update::Terminals(demo.terminals.clone()));
}

/// The language servers as one status line.
///
/// A line rather than a pane because the question is asked to check something. Is
/// the server running, and is it fast — and a pane would be opened, read and closed
/// for one glance. A language this build has no server for is not a row. That is
/// worth knowing when a references list turned out to be the parse tree's answer.
fn language_servers_line(servers: &[acpilot_proto::lsp::LspServerSummary]) -> String {
    use acpilot_proto::lsp::{LspServerStatus, PositionEncoding};

    if servers.is_empty() {
        return "no language server this build can start".to_owned();
    }
    let rows: Vec<String> = servers
        .iter()
        .map(|server| {
            let state = match server.status {
                LspServerStatus::Starting => "starting",
                LspServerStatus::Ready => "running",
                LspServerStatus::Indexing => "indexing",
                LspServerStatus::Crashed => "crashed",
                LspServerStatus::Stopped => "stopped",
                LspServerStatus::Untrusted => "not approved",
            };
            let encoding = match server.encoding {
                Some(PositionEncoding::Utf8) => " utf-8",
                Some(PositionEncoding::Utf16) => " utf-16",
                None => "",
            };
            let round_trip = server
                .round_trip_ms
                .map_or_else(String::new, |ms| format!(" {ms} ms"));
            let language = server
                .languages
                .first()
                .map_or(server.id.as_str(), String::as_str);
            format!("{language} {state}{encoding}{round_trip}")
        })
        .collect();
    format!("lsp · {}", rows.join(" · "))
}

/// A failure as a status line, with its code when the daemon sent one.
/// Read the source pane's three answers at one moment: status and both halves of
/// the diff. The two diff calls are separate because staging a hunk needs the
/// index-to-working-tree patch, while the pane also shows what is already staged.
async fn read_source(client: &Client) -> Result<Update, String> {
    let status = client
        .git_status()
        .await
        .map_err(|error| describe(&error))?;
    let unstaged = client
        .git_diff("unstaged")
        .await
        .map_err(|error| describe(&error))?;
    let staged = client
        .git_diff("staged")
        .await
        .map_err(|error| describe(&error))?;
    Ok(Update::Git {
        status,
        unstaged,
        staged,
    })
}

fn describe(error: &ClientError) -> String {
    match error.code() {
        Some(code) => format!("{code}: {error}"),
        None => error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::{FLUSH_POLL, OutboxRetry, listed, own_paths};
    use acpilot_proto::terminal::{TerminalSize, TerminalSummary};
    use std::time::Duration;

    #[test]
    fn a_held_buffer_is_retried_after_the_interval() {
        let start = tokio::time::Instant::now();
        let mut retry = OutboxRetry::new(start);
        assert!(
            !retry.due(false, start),
            "nothing is held and no transport came back"
        );

        retry.queued();
        assert!(
            retry.due(false, start),
            "a refused save is attempted on the next poll"
        );

        // The flush left it queued, which is what a read-only file does.
        retry.settled(true, start);
        assert!(
            !retry.due(false, start + Duration::from_secs(5)),
            "the retry waits one interval"
        );
        assert!(
            retry.due(false, start + FLUSH_POLL),
            "and is attempted when the interval is up"
        );

        // This time the file took the write.
        retry.settled(false, start + FLUSH_POLL);
        assert!(
            !retry.due(false, start + FLUSH_POLL + FLUSH_POLL),
            "an empty outbox is not asked again"
        );
    }

    #[test]
    fn only_this_windows_buffer_counts_as_a_save() {
        let entry = |path: &str, buffer: Option<&str>| acpilot_proto::file::OutboxEntry {
            path: path.to_owned(),
            buffer: buffer.map(ToOwned::to_owned),
            base_etag: None,
            text: String::new(),
            revision: 1,
            edits: 1,
            state: acpilot_proto::file::OutboxState::Queued,
        };
        let summary = acpilot_proto::file::OutboxSummary {
            entries: vec![
                entry("mine.md", Some("tui-1")),
                entry("theirs.md", Some("tui-2")),
                entry("legacy.md", None),
            ],
        };
        assert_eq!(own_paths(&summary, "tui-1"), ["mine.md"]);
    }

    #[test]
    fn a_transport_that_came_back_flushes_with_nothing_held() {
        let now = tokio::time::Instant::now();
        let retry = OutboxRetry::new(now);
        assert!(
            retry.due(true, now),
            "the first answer drains a buffer queued by an earlier process"
        );
    }

    fn pane(id: &str, session: Option<&str>) -> TerminalSummary {
        TerminalSummary {
            id: id.to_owned(),
            session_id: session.map(str::to_owned),
            workspace: None,
            host: None,
            size: TerminalSize { cols: 80, rows: 24 },
            alive: true,
            command: "/bin/sh".to_owned(),
        }
    }

    #[test]
    fn the_list_keeps_the_open_sessions_panes_and_the_ones_nobody_owns() {
        let kept = listed(
            "s1",
            vec![
                pane("mine", Some("s1")),
                pane("orphan", None),
                pane("theirs", Some("s2")),
            ],
        );
        let ids: Vec<&str> = kept.iter().map(|terminal| terminal.id.as_str()).collect();
        assert_eq!(ids, ["mine", "orphan"]);
    }
}
