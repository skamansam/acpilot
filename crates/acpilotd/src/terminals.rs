//! Terminals: the PTYs the daemon owns, the ones an agent asks for, and the
//! stream a pane attaches to.
//!
//! A terminal is not a stream of bytes with no memory. A pane that attaches
//! after a command has already printed its output must see that output, and a
//! pane that closes must not end the process — those two rules are what make a
//! terminal something you can come back to rather than something you watch from
//! the start or lose.
//!
//! So each terminal keeps a [`vt100::Parser`] of its screen, fed by the same
//! thread that feeds subscribers. The screen is what an attach replays, and the
//! parser is also what makes a resize meaningful: bytes arriving after a resize
//! are laid out at the new width, not into a buffer that still thinks it is 80
//! columns wide.
//!
//! A terminal an agent asked its client for is the same kind of thing from a
//! pane's side, so it gets the same screen: [`Terminal::adopt`] builds one over
//! the PTY the agent's process already has. The process stays the agent's and the
//! pane ends with it — what a person watches and what an agent polls are the same
//! bytes, which is the point.
//!
//! # Why one lock over the screen and the channel
//!
//! Replay and subscription have to be one step. If a handler took the screen
//! first and subscribed second, output in between would be in neither; subscribed
//! first and replay second, it would be in both and the pane would show a line
//! twice. They are taken together here, and the output thread sends under the
//! same lock, so a subscriber is never late for a byte that is already on the
//! screen and never early for one that is not.
//!
//! # What is deliberately not here
//!
//! No persistence, no scrollback history beyond the visible screen, and no
//! closing of a terminal when its session ends. Each is a task id in `TODO.md`
//! (P2-8 for transcripts, session close for the broker's pending work), not a
//! shortcut taken while wiring the routes.

use std::collections::{HashMap, VecDeque};
use std::io::{self, Read};
use std::num::NonZeroU16;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use acpilot_agent::terminal::TerminalHandle as AgentTerminal;
use acpilot_core::AcpilotError;
use acpilot_host::{ExecCommand, Exit, Host, LocalHost, Pty, Size};
use acpilot_proto::ErrorBody;
use acpilot_proto::session::SessionId;
use acpilot_proto::terminal::{
    CreateTerminalRequest, TerminalControl, TerminalId, TerminalNotice, TerminalSize,
    TerminalSummary,
};
use axum::Json;
use axum::Router;
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade, close_code};
use axum::extract::{Path as ApiPath, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use serde::Deserialize;
use tokio::sync::broadcast;
use utoipa::openapi::path::{HttpMethod, Operation};

use crate::terminal_output::{FRAME_BYTES, FRAME_WINDOW, TailQueue};
use crate::{ApiError, AppState};

/// Frames buffered for one attached pane.
///
/// A pane that falls further behind than this is not slowly catching up, it has
/// stopped reading; it is told so and reattaches, which costs one screen instead
/// of an unbounded queue per terminal.
const OUTPUT_BUFFER: usize = 256;

/// How much is read from the PTY at a time. One read is one frame, which is why
/// it is not smaller: a pane that redraws 40 times for one screenful is a pane
/// that flickers.
const READ: usize = 8192;

/// Rows of scrollback the parser keeps.
///
/// Zero on purpose: an attach replays the visible screen, and a scrollback is
/// memory per terminal with nothing reading it until transcripts persist (P2-8).
const SCROLLBACK: usize = 0;

/// Bytes of output kept so a pane that reconnects gets what it missed, not only the
/// screen.
///
/// The screen is where the bytes left the program. A pane that was away for one
/// build step needs those bytes as well. A pane away longer than this gets the
/// screen, which is a state rather than the road to it.
const HISTORY_BYTES: usize = 1024 * 1024;

/// Chunks kept, whatever they weigh. A program that writes a byte at a time would
/// otherwise hold a megabyte of one-byte chunks.
const HISTORY_FRAMES: usize = 1024;

/// What the output thread publishes.
///
/// `Exit` is a frame rather than a closed channel because the sender lives as
/// long as the terminal does: a pane that attached after the process died must
/// still learn that it died, and how.
#[derive(Debug, Clone)]
pub enum Output {
    /// Bytes exactly as the terminal produced them, with the sequence and the grid
    /// a pane draws them at.
    Data {
        /// The chunk's place in this terminal's stream, from 1.
        seq: u64,
        /// Columns the bytes were laid out at.
        cols: u16,
        /// Rows the bytes were laid out at.
        rows: u16,
        /// The bytes.
        bytes: Vec<u8>,
        /// Bytes dropped before this chunk because the pump fell behind.
        skipped: u64,
    },
    /// The process ended, with its code when the host reported one.
    Exit {
        /// Exit code, if any.
        code: Option<i32>,
    },
}

/// The screen, and the channel that keeps attached panes up to date with it.
///
/// One mutex covers both, for the reason the module docs give. The history is under
/// it too, because the chunks a pane missed have to be read and subscribed in one
/// step. On a second lock, the frame after the gap could arrive before the gap is
/// filled.
struct Screen {
    parser: vt100::Parser,
    output: broadcast::Sender<Output>,
    /// The sequence of the newest chunk, `0` before the program printed anything.
    head: u64,
    /// The chunks a pane that reconnects may still need, oldest first.
    history: VecDeque<(u64, Vec<u8>)>,
    /// Bytes held in `history`, so the bound is about memory rather than frames.
    history_bytes: usize,
}

impl Screen {
    fn new(rows: NonZeroU16, cols: NonZeroU16, output: broadcast::Sender<Output>) -> Self {
        Self {
            parser: vt100::Parser::new(rows, cols, SCROLLBACK),
            output,
            head: 0,
            history: VecDeque::new(),
            history_bytes: 0,
        }
    }

    /// Draw a chunk, remember it for a pane that reconnects, and publish it.
    ///
    /// `skipped` is the number of bytes dropped since the previous frame. The pane
    /// gets it with the bytes so it can say it fell behind rather than draw a gap
    /// with no explanation.
    fn feed(&mut self, bytes: &[u8], skipped: u64) {
        self.parser.process(bytes);
        self.head += 1;
        let (rows, cols) = self.parser.screen().size();
        let chunk = bytes.to_vec();
        self.history_bytes += chunk.len();
        self.history.push_back((self.head, chunk.clone()));
        // A pane that was away for more than this cannot be given every byte. What
        // it gets instead is the screen, so dropping the oldest chunks costs
        // accuracy rather than correctness.
        while self.history_bytes > HISTORY_BYTES || self.history.len() > HISTORY_FRAMES {
            let Some((_, dropped)) = self.history.pop_front() else {
                break;
            };
            self.history_bytes -= dropped.len();
        }
        let _ = self.output.send(Output::Data {
            seq: self.head,
            cols: cols.get(),
            rows: rows.get(),
            bytes: chunk,
            skipped,
        });
    }

    /// The chunks after `cursor`, when the history still reaches them.
    ///
    /// `None` means the daemon cannot rebuild what the pane missed, so the screen is
    /// the only honest answer.
    fn missed_since(&self, cursor: u64) -> Option<Vec<(u64, Vec<u8>)>> {
        if cursor == self.head {
            return Some(Vec::new());
        }
        if cursor > self.head {
            return None;
        }
        if self.history.front()?.0 > cursor + 1 {
            return None;
        }
        Some(
            self.history
                .iter()
                .filter(|(seq, _)| *seq > cursor)
                .map(|(seq, bytes)| (*seq, bytes.clone()))
                .collect(),
        )
    }
}

/// Where a pane's keystrokes go, and where its size is set.
///
/// Two kinds, one shape. A pane the daemon started owns its PTY; a pane of an
/// agent's terminal borrows the one the agent's process already has, and the
/// `Option` is how the borrow ends when the program does — a handle to a dead
/// process would keep its ring and its reader alive for nothing.
enum Driver {
    /// A PTY this daemon started (`POST /v1/terminals`).
    Pty(Mutex<Pty>),
    /// A PTY on another host, driven through that host's helper.
    Remote(Mutex<crate::pty_remote::RemotePty>),
    /// A terminal an agent asked its client for, seen through a pane.
    Agent(Mutex<Option<AgentTerminal>>),
}

impl Driver {
    /// How the program ended, from whoever knows.
    ///
    /// The local PTY reaps its own child. A remote one was told by the host, because the
    /// process table is there and not here. An agent's terminal reports through its own
    /// watch (see `pump_agent`), so it has no answer on this path.
    fn exit_code(&self) -> Option<i32> {
        match self {
            Self::Pty(pty) => match pty
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .try_wait()
            {
                Ok(Some(exit)) => exit.code,
                // No exit status readable: either the child outlived the terminal (it
                // cannot) or the backend cannot report one. Not a reason to withhold the
                // news that it ended.
                Ok(None) | Err(_) => None,
            },
            Self::Remote(remote) => remote
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .exit_code(),
            Self::Agent(_) => None,
        }
    }
}

/// Where a pane runs, so a picker can say it.
///
/// `None` for either half means the daemon's own: the workspace it serves, or the machine
/// it runs on. Both are facts the caller of `POST /v1/terminals` knows and the pane's
/// constructors do not, which is why they arrive after the terminal exists — every
/// constructor would otherwise carry two arguments most of them pass as `None`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Origin {
    /// The workspace the shell starts in, when it is not the daemon's own.
    pub workspace: Option<String>,
    /// The host the bytes come from, when it is not this machine.
    pub host: Option<String>,
}

/// One running terminal.
pub struct Terminal {
    id: TerminalId,
    /// The session that takes this pane with it when it ends, when one does.
    ///
    /// A sessionless terminal is a client's own — a browser tab on a remote
    /// workspace's shell — and ends when its program does or when the daemon does.
    session_id: Option<SessionId>,
    /// The command line, as a person reads it. Never re-parsed.
    command: String,
    /// Where it runs, for a picker. Set by whoever started it; see [`Terminal::set_origin`].
    origin: Mutex<Origin>,
    driver: Driver,
    screen: Mutex<Screen>,
    alive: AtomicBool,
}

impl std::fmt::Debug for Terminal {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Terminal")
            .field("id", &self.id)
            .field("session_id", &self.session_id)
            .field("command", &self.command)
            .field("alive", &self.alive.load(Ordering::Relaxed))
            .finish_non_exhaustive()
    }
}

/// What an attach sends before it starts following the program.
///
/// Two ways to be right, and the cursor picks which one. A pane whose cursor the
/// history still reaches gets the bytes it missed. A pane with no cursor, or one the
/// history no longer holds, gets the screen: a state rather than the road to it.
pub struct Attachment {
    /// The screen to draw first, when the pane has no usable cursor.
    ///
    /// `Some` even for an empty screen. The attach notice's `replay_bytes` says what
    /// follows, and a pane reads it either way.
    pub replay: Option<Vec<u8>>,
    /// The sequence the replay accounts for: live frames start at one past it.
    pub seq: u64,
    /// The chunks the pane missed, in order, when the history still holds them.
    pub missed: Vec<(u64, Vec<u8>)>,
    /// The grid the replay and the missed chunks were laid out at.
    pub size: TerminalSize,
    /// What the terminal publishes from this moment on.
    pub output: broadcast::Receiver<Output>,
}

impl Terminal {
    /// Start `command` on a new PTY and pump its output into `self`.
    ///
    /// # Errors
    ///
    /// A zero dimension, a PTY the host cannot create, or a reader the backend
    /// cannot hand over. The last two are the daemon's host failing rather than
    /// the request being wrong, and both name the command in the message.
    pub fn spawn(
        id: TerminalId,
        session_id: Option<SessionId>,
        command: ExecCommand,
        size: TerminalSize,
    ) -> Result<Arc<Self>, ApiError> {
        let (rows, cols) = dimensions(size)?;
        let command_line = command.command_line();
        let mut pty = LocalHost::new()
            .spawn_pty(&command, Size::new(size.cols, size.rows))
            .map_err(|error| host_failure(&command_line, &error.to_string()))?;
        let reader = pty
            .take_reader()
            .ok_or_else(|| host_failure(&command_line, "the terminal has no output side"))?;

        let (output, _) = broadcast::channel(OUTPUT_BUFFER);
        let terminal = Arc::new(Self {
            id,
            session_id,
            command: command_line,
            origin: Mutex::new(Origin::default()),
            driver: Driver::Pty(Mutex::new(pty)),
            screen: Mutex::new(Screen::new(rows, cols, output)),
            alive: AtomicBool::new(true),
        });

        let pump = Arc::clone(&terminal);
        std::thread::Builder::new()
            .name(format!("acpilot-terminal-{}", terminal.id))
            // One read loop and a parser; the default 2 MiB is more than this
            // needs, and a daemon with a dozen panes is a dozen of them.
            .stack_size(256 * 1024)
            .spawn(move || pump_output(pump, reader, None))
            .map_err(|source| ApiError::new(AcpilotError::Io(source)))?;

        Ok(terminal)
    }

    /// Start `command` on a PTY on the other end of `transport`.
    ///
    /// The same screen, attach and replay as [`Terminal::spawn`]: what changes is where
    /// the bytes come from, and that is the point — a pane on a remote workspace is not
    /// a second kind of pane.
    ///
    /// `command` absent means the host's own shell, which is a fact only the host knows:
    /// this daemon's `SHELL` is about the machine it runs on. `cwd` is the host's
    /// directory, already checked against the workspace root by the caller.
    ///
    /// # Errors
    ///
    /// A zero dimension, a transport that would not start, a helper without a PTY, or a
    /// program the host refused to start. The message names the command and the host's
    /// own words, because "the terminal did not open" helps nobody.
    pub fn spawn_remote(
        id: TerminalId,
        session_id: Option<SessionId>,
        transport: crate::helper::Transport,
        connections: Arc<crate::helper::Connections>,
        command: Option<ExecCommand>,
        cwd: Option<PathBuf>,
        size: TerminalSize,
    ) -> Result<Arc<Self>, ApiError> {
        let (rows, cols) = dimensions(size)?;
        let command_line = command
            .as_ref()
            .map_or_else(|| "the host's shell".to_owned(), ExecCommand::command_line);
        let mut remote = crate::pty_remote::RemotePty::open(
            &connections,
            &transport,
            command.as_ref(),
            cwd.as_deref(),
            Size::new(size.cols, size.rows),
        )
        .map_err(|error| host_failure(&command_line, &error))?;
        let reader = remote
            .take_reader()
            .ok_or_else(|| host_failure(&command_line, "the terminal has no output side"))?;
        // The remote reader drops old output in its own queue before this pump sees
        // it. Its count joins the local queue's count, so one frame reports both.
        let remote_queued = remote.queue();

        let (output, _) = broadcast::channel(OUTPUT_BUFFER);
        let terminal = Arc::new(Self {
            id,
            session_id,
            command: command_line,
            origin: Mutex::new(Origin::default()),
            driver: Driver::Remote(Mutex::new(remote)),
            screen: Mutex::new(Screen::new(rows, cols, output)),
            alive: AtomicBool::new(true),
        });

        let pump = Arc::clone(&terminal);
        std::thread::Builder::new()
            .name(format!("acpilot-terminal-{}", terminal.id))
            .stack_size(256 * 1024)
            .spawn(move || pump_output(pump, reader, Some(remote_queued)))
            .map_err(|source| ApiError::new(AcpilotError::Io(source)))?;

        Ok(terminal)
    }

    /// A pane of an agent's terminal: the same screen and attach machinery, over
    /// a process this daemon did not start.
    ///
    /// The process stays the agent's. Ending the pane does not end it — writing to
    /// the socket never did — and the program ending closes the pane, because a
    /// screen nobody can type into is not a pane any more. The handle is dropped
    /// at that point, so the agent's runtime can forget it.
    ///
    /// `session_id` is the session the pane answers to, or `None` when the daemon
    /// could not map the agent's session to one of its own: the pane is then
    /// nobody's, and a client that lists panes with no session can still find it.
    ///
    /// # Panics
    ///
    /// If there is no tokio runtime: the pump that feeds the screen is a task.
    #[must_use]
    pub fn adopt(session_id: Option<SessionId>, handle: AgentTerminal) -> Arc<Self> {
        let size = handle.size();
        // An agent's PTY always has a size; `vt100` insists on a non-zero one, so
        // a report of zero becomes the smallest screen rather than a panic.
        let rows = NonZeroU16::new(size.rows).unwrap_or(NonZeroU16::MIN);
        let cols = NonZeroU16::new(size.cols).unwrap_or(NonZeroU16::MIN);
        let terminal = Arc::new(Self {
            id: format!("agent-{}", handle.id()),
            session_id,
            command: handle.command().to_owned(),
            // An agent's terminal runs in the workspace this daemon serves, on the
            // machine it runs on: there is nowhere else it could be.
            origin: Mutex::new(Origin::default()),
            driver: Driver::Agent(Mutex::new(Some(handle.clone()))),
            screen: Mutex::new(Screen::new(rows, cols, broadcast::channel(OUTPUT_BUFFER).0)),
            alive: AtomicBool::new(handle.alive()),
        });
        tokio::spawn(pump_agent(Arc::clone(&terminal), handle));
        terminal
    }

    /// The terminal's identifier.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The session that owns it.
    #[must_use]
    pub fn session_id(&self) -> Option<&str> {
        self.session_id.as_deref()
    }

    /// The screen, or the chunks a pane missed, and everything from this moment on.
    ///
    /// One lock covers all three, so the first live frame follows the replay exactly.
    /// Nothing is lost between them and nothing repeats. `since` is the last sequence
    /// the pane drew, and `None` is a pane that has nothing yet.
    #[must_use]
    pub fn attach(&self, since: Option<u64>) -> Attachment {
        let screen = self.screen.lock().unwrap_or_else(PoisonError::into_inner);
        let head = screen.head;
        let output = screen.output.subscribe();
        let (rows, cols) = screen.parser.screen().size();
        let size = TerminalSize {
            cols: cols.get(),
            rows: rows.get(),
        };
        let resumed =
            since.and_then(|cursor| screen.missed_since(cursor).map(|missed| (cursor, missed)));
        if let Some((cursor, missed)) = resumed {
            return Attachment {
                replay: None,
                seq: cursor,
                missed,
                size,
                output,
            };
        }
        // `contents_formatted` is the screen drawn with the escape sequences that
        // reproduce it. That is what a pane needs: it is not a transcript, it is a
        // state.
        Attachment {
            replay: Some(screen.parser.screen().contents_formatted().into_bytes()),
            seq: head,
            missed: Vec::new(),
            size,
            output,
        }
    }

    /// Bytes as if typed. No newline is added: `text` and `text\r` differ.
    ///
    /// # Errors
    ///
    /// The write to the PTY failed, which in practice means the process is gone.
    pub fn write(&self, bytes: &[u8]) -> Result<(), ApiError> {
        match &self.driver {
            Driver::Pty(pty) => pty
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .write_all(bytes)
                .map_err(|source| ApiError::new(AcpilotError::Io(source))),
            Driver::Remote(remote) => remote
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .write_all(bytes)
                .map_err(|source| ApiError::new(AcpilotError::Io(source))),
            // A pane of an agent's terminal: the same bytes, one process further
            // away. `None` is a program that has already ended, which is the same
            // answer `write` on a closed PTY gives.
            Driver::Agent(handle) => {
                let handle = handle.lock().unwrap_or_else(PoisonError::into_inner);
                match handle.as_ref() {
                    Some(handle) => handle
                        .write(bytes)
                        .map_err(|source| ApiError::new(AcpilotError::Io(source))),
                    None => Err(ApiError::new(AcpilotError::Io(io::Error::new(
                        io::ErrorKind::BrokenPipe,
                        format!("{} has ended", self.command),
                    )))),
                }
            }
        }
    }

    /// Tell the program the pane changed shape, and re-lay the screen.
    ///
    /// # Errors
    ///
    /// A zero dimension, or a backend that refused the resize.
    pub fn resize(&self, size: TerminalSize) -> Result<(), ApiError> {
        let (rows, cols) = dimensions(size)?;
        // The terminal first, then the screen: the output pump takes them in the
        // same order when it reports an exit, so these two cannot deadlock.
        match &self.driver {
            Driver::Pty(pty) => pty
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .resize(Size::new(size.cols, size.rows))
                .map_err(|error| host_failure(&self.command, &error.to_string()))?,
            Driver::Remote(remote) => remote
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .resize(Size::new(size.cols, size.rows))
                .map_err(|error| host_failure(&self.command, &error))?,
            Driver::Agent(handle) => {
                // The actor that owns the process sets the size; the pane only
                // relays the shape, because the program is not this socket's.
                if let Some(handle) = handle
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .as_ref()
                {
                    handle
                        .resize(Size::new(size.cols, size.rows))
                        .map_err(|error| host_failure(&self.command, &error.to_string()))?;
                }
            }
        }
        let mut screen = self.screen.lock().unwrap_or_else(PoisonError::into_inner);
        screen.parser.set_size(rows, cols);
        // Bytes laid out at the old width cannot rebuild the screen at the new one, so
        // the history ends here. A pane that resumes after a resize gets the screen,
        // which is the only thing laid out correctly.
        screen.history.clear();
        screen.history_bytes = 0;
        Ok(())
    }

    /// End the program, when this daemon started it.
    ///
    /// A pane of an *agent's* terminal is refused: that process belongs to the
    /// session, and `terminal/kill` over ACP is the way its owner ends it. An HTTP
    /// route that quietly killed an agent's shell would be a second owner.
    ///
    /// # Errors
    ///
    /// The kill failed, or the terminal is the agent's.
    pub fn kill(&self) -> Result<(), ApiError> {
        match &self.driver {
            Driver::Pty(pty) => pty
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .kill()
                .map_err(|source| ApiError::new(AcpilotError::Io(source))),
            Driver::Remote(remote) => remote
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .kill()
                .map_err(|source| ApiError::new(AcpilotError::Io(source))),
            Driver::Agent(_) => Err(ApiError::new(AcpilotError::conflict(format!(
                "{} belongs to an agent; `terminal/kill` is how its session ends it",
                self.command
            )))),
        }
    }

    /// Record where the pane runs, once it exists.
    ///
    /// Called by the route that knows which workspace the request named. A pane that
    /// never gets one is a pane of the daemon's own workspace on this machine, which is
    /// what [`Origin::default`] says.
    pub fn set_origin(&self, origin: Origin) {
        *self.origin.lock().unwrap_or_else(PoisonError::into_inner) = origin;
    }

    /// What the API reports about it.
    #[must_use]
    pub fn summary(&self) -> TerminalSummary {
        let size = match &self.driver {
            Driver::Pty(pty) => pty.lock().unwrap_or_else(PoisonError::into_inner).size(),
            Driver::Remote(remote) => remote.lock().unwrap_or_else(PoisonError::into_inner).size(),
            // The handle knows the PTY's size; once it is gone, the screen is the
            // last thing that knew it, which is still the truth a pane needs.
            Driver::Agent(handle) => match handle
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .as_ref()
            {
                Some(handle) => handle.size(),
                None => {
                    let screen = self.screen.lock().unwrap_or_else(PoisonError::into_inner);
                    let (rows, cols) = screen.parser.screen().size();
                    Size::new(cols.get(), rows.get())
                }
            },
        };
        let origin = self.origin.lock().unwrap_or_else(PoisonError::into_inner);
        TerminalSummary {
            id: self.id.clone(),
            session_id: self.session_id.clone(),
            workspace: origin.workspace.clone(),
            host: origin.host.clone(),
            size: TerminalSize {
                cols: size.cols,
                rows: size.rows,
            },
            alive: self.alive.load(Ordering::Acquire),
            command: self.command.clone(),
        }
    }
}

/// Read the PTY, feed the screen, tell the panes, and report the exit.
///
/// The reader thread only moves bytes into a bounded [`TailQueue`]. This thread
/// draws at most one frame per [`FRAME_WINDOW`]. A verbose build therefore costs a
/// bounded frame rate. The pump holds the screen lock only for one frame.
fn pump_output(
    terminal: Arc<Terminal>,
    mut reader: Box<dyn Read + Send>,
    remote_queued: Option<Arc<crate::pty_remote::ScreenQueue>>,
) {
    let queue = Arc::new(TailQueue::new());
    let feeding = Arc::clone(&queue);
    let reading = std::thread::Builder::new()
        .name(format!("acpilot-terminal-reader-{}", terminal.id))
        .stack_size(128 * 1024)
        .spawn(move || {
            let mut buffer = [0u8; READ];
            loop {
                match reader.read(&mut buffer) {
                    Ok(0) => break,
                    Ok(read) => feeding.push(buffer[..read].to_vec()),
                    // A signal interrupted the read. The terminal is still there.
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                    // `EIO` is how a closed PTY reports EOF on unix. There is no error
                    // worth surfacing: the exit status below is the real answer.
                    Err(_) => break,
                }
            }
            feeding.close();
        });
    let reading = match reading {
        Ok(handle) => Some(handle),
        Err(error) => {
            tracing::warn!(
                terminal = %terminal.id,
                %error,
                "the terminal reader thread did not start"
            );
            queue.close();
            None
        }
    };

    let mut next: Option<Instant> = None;
    let mut reported_skipped = 0u64;
    loop {
        let batch = queue.take_batch(next, FRAME_BYTES);
        if !batch.bytes.is_empty() {
            let remote_skipped = remote_queued.as_ref().map_or(0, |queued| queued.skipped());
            let total = batch.skipped.saturating_add(remote_skipped);
            let skipped = total.saturating_sub(reported_skipped);
            reported_skipped = total;
            let mut screen = terminal
                .screen
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            // A send with no panes attached is not an error: the screen is what
            // a late pane will see.
            screen.feed(&batch.bytes, skipped);
            drop(screen);
            next = Some(Instant::now() + FRAME_WINDOW);
        } else if !batch.done {
            // Nothing arrived before the deadline: there is no frame to pace. The
            // next chunk is drawn as soon as it arrives.
            next = None;
        }
        if batch.done {
            break;
        }
    }
    if let Some(reading) = reading {
        let _ = reading.join();
    }

    terminal.alive.store(false, Ordering::Release);
    // The local PTY has reaped its child by the time `exit_code` runs, so a second
    // call cannot see it; the panes are told from this one.
    let code = terminal.driver.exit_code();
    let screen = terminal
        .screen
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let _ = screen.output.send(Output::Exit { code });
}

/// Feed a pane from an agent's terminal until the program ends.
///
/// The screen is built here rather than in the agent runtime because a screen is a
/// client's idea of a terminal, and the agent already has the bytes: `output` is a
/// ring it polls, not a screen it draws. Bytes are published under the same lock
/// as the parser, for the reason the module docs give — replay and subscription are
/// one step, and a pane must not see a line twice or miss one.
async fn pump_agent(terminal: Arc<Terminal>, handle: AgentTerminal) {
    // Backlog first, then live: the two are one sequence, taken under the reader's
    // lock, so a pane made a second after a command printed its usage still shows
    // the usage.
    let (backlog, mut bytes) = handle.watch();
    let mut exit = handle.exited();
    if !backlog.is_empty() {
        feed(&terminal, &backlog);
    }
    // Checked at the top of every pass, not only when the watch changes: a
    // program that ended before the pane existed already recorded its exit, and
    // waiting for a change to a value that is already there waits forever. The
    // check comes after the subscription, so an exit from here on is a change this
    // receiver still sees.
    while (*exit.borrow()).is_none() {
        tokio::select! {
            chunk = bytes.recv() => match chunk {
                Ok(chunk) => feed(&terminal, &chunk),
                // The pane is behind, not gone: the screen it will be replayed is
                // already ahead of the bytes it missed.
                Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => break,
            },
            // A closed watch is the terminal's handle being gone, which ends the
            // pane the same way an exit does.
            changed = exit.changed() => {
                if changed.is_err() {
                    break;
                }
            }
        }
    }
    // The exit and the last bytes can both be ready, and a `select!` that picks
    // the exit would draw the screen without the program's final line. Its bytes
    // were published before the exit was recorded, so whatever is still queued is
    // the tail of its output: read it before the screen stops changing.
    drain(&terminal, &mut bytes);

    // Drop the handle before saying the pane is over, so "not alive" means there
    // is nowhere left to type: holding it would keep the agent's ring and reader
    // alive for a screen that no longer changes, and a write to a closed PTY can
    // still be buffered rather than refused.
    if let Driver::Agent(slot) = &terminal.driver {
        *slot.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
    terminal.alive.store(false, Ordering::Release);
    let code = (*exit.borrow()).and_then(|exit: Exit| exit.code);
    let screen = terminal
        .screen
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let _ = screen.output.send(Output::Exit { code });
}

/// Everything the pane has been sent but not drawn yet, without waiting.
fn drain(terminal: &Terminal, frames: &mut broadcast::Receiver<Vec<u8>>) {
    loop {
        match frames.try_recv() {
            Ok(chunk) => feed(terminal, &chunk),
            // Behind the program's last moments: what it left on the screen is
            // what the exit is about, and the missed bytes are older than that.
            Err(broadcast::error::TryRecvError::Lagged(_)) => {}
            Err(broadcast::error::TryRecvError::Empty | broadcast::error::TryRecvError::Closed) => {
                return;
            }
        }
    }
}

/// Draw one chunk into the pane's screen and tell whoever is attached.
fn feed(terminal: &Terminal, chunk: &[u8]) {
    let mut screen = terminal
        .screen
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    screen.feed(chunk, 0);
}

/// Every terminal the daemon owns, by id.
#[derive(Debug, Clone, Default)]
pub struct Terminals {
    inner: Arc<Mutex<HashMap<TerminalId, Arc<Terminal>>>>,
}

impl Terminals {
    /// An empty set.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// How many terminals are open.
    #[must_use]
    pub fn len(&self) -> usize {
        self.lock().len()
    }

    /// Whether the daemon has no terminals.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.lock().is_empty()
    }

    /// A pane over a terminal an agent opened, kept in the list.
    ///
    /// The id is the agent's, prefixed: `agent-terminal-1` cannot collide with a
    /// pane the daemon started (`t1`, `t2`), and a client that saw both can tell
    /// which is which without a second field.
    ///
    /// A pane with no session is kept, not dropped: the alternative to an owner
    /// nobody recognises is a shell nobody can see.
    pub fn adopt(&self, session_id: Option<SessionId>, handle: AgentTerminal) -> TerminalSummary {
        let terminal = Terminal::adopt(session_id, handle);
        let summary = terminal.summary();
        self.insert(terminal);
        summary
    }

    /// Keep `terminal`.
    pub fn insert(&self, terminal: Arc<Terminal>) {
        self.lock().insert(terminal.id().to_owned(), terminal);
    }

    /// One terminal, when it exists.
    #[must_use]
    pub fn get(&self, id: &str) -> Option<Arc<Terminal>> {
        self.lock().get(id).cloned()
    }

    /// Forget a terminal, returning whether it was there.
    pub fn remove(&self, id: &str) -> bool {
        self.lock().remove(id).is_some()
    }

    /// End every terminal a session opened, returning how many programs ended.
    ///
    /// Deleting a session has to take its panes with it: a shell a person can no
    /// longer name is a process nobody can find, which is the leak `terminal/release`
    /// being optional creates.
    pub fn close_session(&self, session: &str) -> usize {
        let terminals: Vec<Arc<Terminal>> = self
            .lock()
            .values()
            .filter(|terminal| terminal.session_id.as_deref() == Some(session))
            .cloned()
            .collect();
        let mut ended = 0;
        for terminal in terminals {
            if terminal.kill().is_ok() {
                ended += 1;
            }
            self.remove(terminal.id());
        }
        ended
    }

    /// Every terminal, oldest id first, optionally only one session's.
    ///
    /// The map is copied before anything is summarised: a summary locks the
    /// terminal's PTY, and holding the registry's lock while doing that would
    /// make every list wait on every pane's last write.
    #[must_use]
    pub fn list(&self, session: Option<&str>) -> Vec<TerminalSummary> {
        let terminals: Vec<Arc<Terminal>> = self.lock().values().cloned().collect();
        let mut summaries: Vec<TerminalSummary> = terminals
            .iter()
            .filter(|terminal| session.is_none_or(|id| terminal.session_id.as_deref() == Some(id)))
            .map(|terminal| terminal.summary())
            .collect();
        summaries.sort_by(|a, b| a.id.cmp(&b.id));
        summaries
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<TerminalId, Arc<Terminal>>> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// `POST /v1/terminals`.
///
/// The terminal is started before the route answers, so the id it returns is one
/// a pane can attach to immediately. A command that fails to start is an error
/// here rather than an empty terminal the client discovers later.
///
/// # Errors
///
/// No workspace to start in (`409`), no such session (`404`), a sessionless terminal
/// for the daemon's own workspace (`409`), arguments without a command or a zero
/// dimension (`400`), a directory that is not inside the workspace (`403`) or does not
/// exist (`404`), or a PTY the host could not make (`500`). A named workspace that does not exist is `404`; one on a host nobody has
/// tested, or whose helper has no PTY, is `409`; a remote command the host refused is
/// `500`, naming the host's own words.
pub async fn create(
    state: &AppState,
    request: CreateTerminalRequest,
) -> Result<TerminalSummary, ApiError> {
    // The request is checked before the daemon's state is: a size the parser
    // cannot hold would otherwise fail inside `vt100` after a process was
    // already running, and a body that makes no sense is a `400` whatever this
    // daemon happens to have loaded.
    dimensions(request.size)?;
    if request.command.is_none() && !request.args.is_empty() {
        return Err(
            ApiError::new(AcpilotError::invalid("`args` without `command`"))
                .with_detail("args", "arguments belong to the command they are passed to"),
        );
    }

    // Where the shell runs. A request that names no workspace is the one this daemon
    // serves; a remote one is a workspace row whose host is reached through its helper,
    // which is the same machine the files are on.
    let (root, remote, origin) = match request
        .workspace
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
    {
        None => match state.workspace() {
            Some(workspace) => (workspace.root.clone(), None, Origin::default()),
            None => {
                return Err(ApiError::new(AcpilotError::conflict(
                    "this daemon was started without a workspace, so a terminal has no directory to start in",
                )));
            }
        },
        Some(id) => remote_workspace(state, id)?,
    };
    // The session is what takes the pane with it when it ends, whichever host the shell
    // is on — but a client with no session at all can still ask for one there. Sessions
    // do not run on a host yet (P8-5), so the only honest sessionless terminal is on a
    // host: a shell on this daemon's own machine with no session would be a second,
    // sessionless way to run commands on it, which is the door the session rule closes.
    match &request.session_id {
        Some(id) if state.sessions.get(id).is_none() => {
            return Err(ApiError::new(AcpilotError::not_found(format!(
                "session {id}"
            ))));
        }
        None if remote.is_none() => {
            return Err(ApiError::new(AcpilotError::conflict(
                "a terminal on this daemon's own host needs a session; a sessionless one is for a workspace on another host",
            )));
        }
        _ => {}
    }

    let named = request
        .command
        .map(|program| ExecCommand::new(program).args(request.args));
    let terminal = match remote {
        None => {
            let command = named.unwrap_or_else(acpilot_host::default_shell);
            let cwd = resolve_cwd(&root, request.cwd.as_deref())?;
            Terminal::spawn(
                next_id(state),
                request.session_id,
                command.cwd(cwd),
                request.size,
            )?
        }
        Some(transport) => {
            let cwd = remote_cwd(&root, request.cwd.as_deref())?;
            let command = named.map(|command| command.cwd(PathBuf::from(&cwd)));
            Terminal::spawn_remote(
                next_id(state),
                request.session_id,
                transport,
                Arc::clone(state.hosts().connections()),
                command,
                Some(PathBuf::from(cwd)),
                request.size,
            )?
        }
    };
    terminal.set_origin(origin);
    let summary = terminal.summary();
    state.terminals().insert(terminal);
    Ok(summary)
}

/// The root and transport of a workspace the request named.
///
/// The row is a workspace somebody opened (`POST /v1/workspaces`), so its root was
/// checked on its host then; what this decides is where the shell runs. A local row is
/// a directory on this machine, and a row on an ssh or WSL host is a transport — with
/// the same capability check the workspace route makes, because a helper that cannot
/// start terminals is a host to read files on and not one to open a pane on.
fn remote_workspace(
    state: &AppState,
    id: &str,
) -> Result<(PathBuf, Option<crate::helper::Transport>, Origin), ApiError> {
    let row = state
        .workspaces()
        .list()
        .into_iter()
        .find(|row| row.id == id)
        .ok_or_else(|| ApiError::new(AcpilotError::not_found(format!("workspace {id}"))))?;
    let root = PathBuf::from(&row.root);
    let workspace = Some(row.id.clone());
    if row.host_id == crate::hosts::LOCAL_HOST {
        return Ok((
            root,
            None,
            Origin {
                workspace,
                host: None,
            },
        ));
    }
    let host = state
        .hosts()
        .get(&row.host_id)
        .ok_or_else(|| ApiError::new(AcpilotError::not_found(format!("host {}", row.host_id))))?;
    let capabilities = host.capabilities.ok_or_else(|| {
        ApiError::new(AcpilotError::conflict(format!(
            "host {} has not been tested yet; POST /v1/hosts/{}/test first",
            host.id, host.id
        )))
    })?;
    if !capabilities.pty {
        return Err(ApiError::new(AcpilotError::conflict(format!(
            "the helper on {} does not start terminals",
            host.id
        ))));
    }
    let address = host
        .id
        .split_once(':')
        .map(|(_, address)| address.to_owned())
        .unwrap_or_else(|| host.id.clone());
    let transport = state.hosts().transport(&host.id, host.kind, address);
    Ok((
        root,
        Some(transport),
        Origin {
            workspace,
            host: Some(host.id.clone()),
        },
    ))
}

/// The directory a remote shell starts in, checked by string.
///
/// There is no `canonicalize` across the transport, so this is the guard that can be
/// made here: `..` may not climb out of the root and an absolute path must be inside it.
/// A symlink on the host can still point anywhere, which is why the workspace root is
/// the thing a person chose rather than a sandbox.
fn remote_cwd(root: &Path, requested: Option<&str>) -> Result<String, ApiError> {
    let root = root.to_string_lossy();
    let Some(requested) = requested.map(str::trim).filter(|path| !path.is_empty()) else {
        return Ok(root.into_owned());
    };
    let joined = if requested.starts_with('/') {
        requested.to_owned()
    } else {
        format!("{}/{requested}", root.trim_end_matches('/'))
    };
    let mut parts: Vec<&str> = Vec::new();
    for part in joined.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if parts.pop().is_none() {
                    return Err(ApiError::new(AcpilotError::denied(format!(
                        "cwd {requested} is outside the workspace at {root}"
                    ))));
                }
            }
            other => parts.push(other),
        }
    }
    let resolved = format!("/{}", parts.join("/"));
    let inside = resolved == root.as_ref()
        || resolved.starts_with(&format!("{}/", root.trim_end_matches('/')));
    if !inside {
        return Err(ApiError::new(AcpilotError::denied(format!(
            "cwd {requested} is outside the workspace at {root}"
        ))));
    }
    Ok(resolved)
}

/// `GET /v1/terminals?session=`.
async fn list(
    State(state): State<AppState>,
    Query(query): Query<TerminalQuery>,
) -> Json<Vec<TerminalSummary>> {
    Json(state.terminals().list(query.session.as_deref()))
}

/// The query string of the list route.
#[derive(Debug, Deserialize)]
struct TerminalQuery {
    /// Only this session's terminals.
    session: Option<String>,
}

/// `POST /v1/terminals`.
async fn create_route(
    State(state): State<AppState>,
    body: Result<Json<CreateTerminalRequest>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<TerminalSummary>, ApiError> {
    let Json(request) = body.map_err(|rejection| {
        ApiError::new(AcpilotError::invalid(format!(
            "the body is not a terminal request: {rejection}"
        )))
    })?;
    create(&state, request).await.map(Json)
}

/// `WS /v1/terminals/{id}/attach?since=`.
///
/// An unknown id is a `404` before the upgrade. A pane that attached to a terminal
/// that is gone is told that, rather than shown an empty screen. `since` is the last
/// sequence a reconnecting pane drew. A value that is not a number is a `400`. A pane
/// that meant to resume would believe it lost nothing if it silently received the
/// screen.
async fn attach(
    State(state): State<AppState>,
    ApiPath(id): ApiPath<String>,
    Query(query): Query<AttachQuery>,
    upgrade: WebSocketUpgrade,
) -> Result<Response, ApiError> {
    let since = sequence(query.since.as_deref())?;
    let terminal = state
        .terminals()
        .get(&id)
        .ok_or_else(|| ApiError::new(AcpilotError::not_found(format!("terminal {id}"))))?;
    Ok(upgrade
        // A browser's socket constructor sets no headers, so the page cannot send
        // `Authorization`; it offers the token in the protocol list instead and
        // `auth` accepts it from there. The daemon has to name a protocol it agreed
        // to or the browser fails the handshake, and the name is this one — never the
        // token, which the client already knows and the server has no reason to echo.
        .protocols(["acpilot.v1"])
        .on_upgrade(move |socket| pump(socket, terminal, since))
        .into_response())
}

/// The query string of the attach route.
#[derive(Debug, Deserialize)]
struct AttachQuery {
    /// The last sequence the pane drew. The attach answers from there.
    since: Option<String>,
}

/// `?since=` as a cursor, or `None` for a pane that has nothing yet.
fn sequence(raw: Option<&str>) -> Result<Option<u64>, ApiError> {
    match raw.map(str::trim) {
        None | Some("") => Ok(None),
        Some(raw) => raw.parse::<u64>().map(Some).map_err(|_| {
            ApiError::new(AcpilotError::invalid(format!(
                "`since` is a sequence number, not {raw}"
            )))
            .with_detail("since", "the last sequence the pane drew")
        }),
    }
}

/// One pane's lifetime: replay, then live frames, then the exit.
///
/// Closing this socket never ends the terminal — that is the point of attaching
/// rather than owning. The process ends when it ends, or when something else
/// kills it. `since` is what the pane drew up to. A reconnect then receives the frames
/// it missed.
async fn pump(mut socket: WebSocket, terminal: Arc<Terminal>, since: Option<u64>) {
    let attachment = terminal.attach(since);
    let replay_bytes = attachment.replay.as_ref().map_or(0, Vec::len);
    let attached = TerminalNotice::Attached {
        terminal: terminal.summary(),
        seq: attachment.seq,
        replay_bytes,
    };
    if send_notice(&mut socket, &attached).await.is_err() {
        return;
    }
    if let Some(replay) = attachment.replay
        && socket.send(Message::Binary(replay.into())).await.is_err()
    {
        return;
    }
    // What the pane missed while its socket was down, in the order the program wrote
    // it. Sent before the loop, so no live frame can overtake it.
    let size = attachment.size;
    for (seq, bytes) in attachment.missed {
        if send_frame(&mut socket, seq, size, bytes, 0).await.is_err() {
            return;
        }
    }
    let mut output = attachment.output;

    loop {
        tokio::select! {
            incoming = socket.recv() => {
                let Some(Ok(message)) = incoming else { return };
                match message {
                    Message::Binary(bytes) => {
                        if let Err(error) = terminal.write(&bytes) {
                            close_with(&mut socket, &error.error.to_string()).await;
                            return;
                        }
                    }
                    Message::Text(text) => {
                        match serde_json::from_str::<TerminalControl>(&text) {
                            Ok(TerminalControl::Resize { cols, rows }) => {
                                if let Err(error) = terminal.resize(TerminalSize { cols, rows }) {
                                    close_with(&mut socket, &error.error.to_string()).await;
                                    return;
                                }
                            }
                            Ok(TerminalControl::Detach) => {
                                let _ = socket.send(Message::Close(None)).await;
                                return;
                            }
                            Err(_) => {
                                close_with(
                                    &mut socket,
                                    "a text frame on a terminal must be a control frame",
                                )
                                .await;
                                return;
                            }
                        }
                    }
                    Message::Close(_) => return,
                    // Ping/pong are the transport's; the socket answers them.
                    _ => {}
                }
            }
            frame = output.recv() => match frame {
                Ok(Output::Data {
                    seq,
                    cols,
                    rows,
                    bytes,
                    skipped,
                }) => {
                    let size = TerminalSize { cols, rows };
                    if send_frame(&mut socket, seq, size, bytes, skipped)
                        .await
                        .is_err()
                    {
                        return;
                    }
                }
                Ok(Output::Exit { code }) => {
                    let _ = send_notice(&mut socket, &TerminalNotice::Exit { code }).await;
                    let _ = socket.send(Message::Close(None)).await;
                    return;
                }
                // A pane that stopped reading is told to attach again. Its cursor names
                // where it stopped, so the attach costs it the frames it missed rather
                // than the screen.
                Err(broadcast::error::RecvError::Lagged(_)) => {
                    close_with(&mut socket, "fell behind; attach again with ?since= for what you missed").await;
                    return;
                }
                Err(broadcast::error::RecvError::Closed) => return,
            },
        }
    }
}

/// Send one control frame as JSON text.
async fn send_notice(socket: &mut WebSocket, notice: &TerminalNotice) -> Result<(), ()> {
    let text = serde_json::to_string(notice).map_err(|_| ())?;
    socket
        .send(Message::Text(text.into()))
        .await
        .map_err(|_| ())
}

/// Send one data frame: the notice that names it, then its bytes.
///
/// The notice comes first because the pane numbers frames from it. A byte stream
/// alone cannot reveal a lost frame.
async fn send_frame(
    socket: &mut WebSocket,
    seq: u64,
    size: TerminalSize,
    bytes: Vec<u8>,
    skipped: u64,
) -> Result<(), ()> {
    let notice = TerminalNotice::Frame {
        seq,
        cols: size.cols,
        rows: size.rows,
        skipped,
    };
    send_notice(socket, &notice).await?;
    socket
        .send(Message::Binary(bytes.into()))
        .await
        .map_err(|_| ())
}

/// Close with a reason, ignoring a socket that is already gone.
async fn close_with(socket: &mut WebSocket, reason: &str) {
    let frame = CloseFrame {
        code: close_code::ERROR,
        reason: reason.to_owned().into(),
    };
    let _ = socket.send(Message::Close(Some(frame))).await;
}

/// Rows and columns as `vt100` takes them, or a `400` naming which is wrong.
fn dimensions(size: TerminalSize) -> Result<(NonZeroU16, NonZeroU16), ApiError> {
    match (NonZeroU16::new(size.rows), NonZeroU16::new(size.cols)) {
        (Some(rows), Some(cols)) => Ok((rows, cols)),
        _ => Err(ApiError::new(AcpilotError::invalid(
            "a terminal needs at least one row and one column",
        ))
        .with_detail("size", format!("{}x{}", size.cols, size.rows))),
    }
}

/// The directory the terminal starts in, checked against the workspace.
///
/// A shell can `cd` anywhere once it runs — the check is about what the daemon
/// starts it in, not about what it can reach. Both spellings are accepted: a
/// relative path is joined to the root, an absolute one is checked, and either
/// way the answer is a resolved path so a symlink cannot point the start
/// directory outside the workspace the daemon says it serves.
fn resolve_cwd(root: &Path, requested: Option<&str>) -> Result<PathBuf, ApiError> {
    let Some(requested) = requested else {
        return Ok(root.to_path_buf());
    };
    if requested.trim().is_empty() {
        return Ok(root.to_path_buf());
    }
    let relative = Path::new(requested);
    let candidate = if relative.is_absolute() {
        relative.to_path_buf()
    } else {
        root.join(relative)
    };
    let resolved = std::fs::canonicalize(&candidate)
        .map_err(|_| ApiError::new(AcpilotError::not_found(format!("directory {requested}"))))?;
    if !resolved.starts_with(root) {
        return Err(ApiError::new(AcpilotError::denied(format!(
            "cwd {requested} is outside the workspace at {}",
            root.display()
        ))));
    }
    if !resolved.is_dir() {
        return Err(ApiError::new(AcpilotError::not_found(format!(
            "directory {requested}"
        ))));
    }
    Ok(resolved)
}

/// A terminal id that has not been used.
///
/// The same scheme as sessions' `s1`, `s2`: readable in a log, and a deleted
/// terminal leaves its number behind rather than handing a new process an id a
/// client may still hold a screen for.
fn next_id(state: &AppState) -> TerminalId {
    let id = format!("t{}", state.terminals().len() + 1);
    if state.terminals().get(&id).is_some() {
        return format!("t{}-{}", jiff::Timestamp::now().as_millisecond(), id);
    }
    id
}

/// A failed PTY operation, named with the command it belongs to.
///
/// `Io` is deliberate: the request was well formed and the daemon's host could
/// not do it, which is the same class as a file that could not be written.
fn host_failure(command: &str, message: &str) -> ApiError {
    ApiError::new(AcpilotError::Io(io::Error::other(format!(
        "terminal `{command}`: {message}"
    ))))
}

/// `POST /v1/terminals/{id}/resize` — tell the program the pane changed shape.
///
/// The WS attach frame carries the same control, but a client that is not attached
/// (a pane being restored, a test) still needs to say the size changed.
async fn resize(
    State(state): State<AppState>,
    ApiPath(id): ApiPath<String>,
    body: Result<Json<TerminalSize>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<TerminalSummary>, ApiError> {
    let size = body
        .map_err(|rejection| {
            ApiError::new(AcpilotError::invalid(format!(
                "the body is not a terminal size: {rejection}"
            )))
        })?
        .0;
    let terminal = state
        .terminals()
        .get(&id)
        .ok_or_else(|| ApiError::new(AcpilotError::not_found(format!("terminal {id}"))))?;
    terminal.resize(size)?;
    Ok(Json(terminal.summary()))
}

/// `DELETE /v1/terminals/{id}` — end the program and forget the pane.
///
async fn close(
    State(state): State<AppState>,
    ApiPath(id): ApiPath<String>,
) -> Result<StatusCode, ApiError> {
    let terminal = state
        .terminals()
        .get(&id)
        .ok_or_else(|| ApiError::new(AcpilotError::not_found(format!("terminal {id}"))))?;
    terminal.kill()?;
    state.terminals().remove(&id);
    Ok(StatusCode::NO_CONTENT)
}

/// The terminal routes, ready to merge into the daemon's router.
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/terminals", get(list).post(create_route))
        .route("/v1/terminals/{id}", delete(close))
        .route("/v1/terminals/{id}/resize", post(resize))
        .route("/v1/terminals/{id}/attach", get(attach))
}

#[allow(dead_code)]
#[utoipa::path(
    get,
    operation_id = "list_terminals",
    path = "/v1/terminals",
    tag = "terminals",
    summary = "List terminals",
    params(("session" = Option<String>, Query, description = "Only this session's terminals")),
    responses((status = 200, description = "Every terminal the daemon owns", body = Vec<TerminalSummary>))
)]
fn list_doc() {}

#[allow(dead_code)]
#[utoipa::path(
    post,
    operation_id = "create_terminal",
    path = "/v1/terminals",
    tag = "terminals",
    summary = "Start a terminal",
    request_body = CreateTerminalRequest,
    responses(
        (status = 200, description = "The terminal, with its process running", body = TerminalSummary),
        (status = 400, description = "Arguments without a command, or a zero dimension", body = ErrorBody),
        (status = 403, description = "The starting directory is outside the workspace", body = ErrorBody),
        (status = 404, description = "No such session, or no such directory", body = ErrorBody),
        (status = 409, description = "This daemon has no workspace", body = ErrorBody),
        (status = 500, description = "The host could not start the program on a PTY", body = ErrorBody)
    )
)]
fn create_doc() {}

/// The OpenAPI operations this module adds, so `lib.rs` registers them in one
/// place instead of repeating the path table.
pub fn operations() -> Vec<(&'static str, HttpMethod, Operation)> {
    use utoipa::Path;
    vec![
        (
            "/v1/terminals",
            HttpMethod::Get,
            <__path_list_doc as Path>::operation(),
        ),
        (
            "/v1/terminals",
            HttpMethod::Post,
            <__path_create_doc as Path>::operation(),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_zero_dimension_is_refused() {
        let error = dimensions(TerminalSize { cols: 0, rows: 24 }).expect_err("refused");
        assert_eq!(error.status(), axum::http::StatusCode::BAD_REQUEST);
        assert_eq!(error.details[0].field, "size");
    }

    #[test]
    fn a_control_frame_round_trips() {
        let json = r#"{"type":"resize","cols":100,"rows":30}"#;
        let control: TerminalControl = serde_json::from_str(json).expect("control frame");
        assert_eq!(
            control,
            TerminalControl::Resize {
                cols: 100,
                rows: 30
            }
        );
        assert_eq!(
            serde_json::to_string(&TerminalControl::Detach).expect("json"),
            r#"{"type":"detach"}"#
        );
    }

    #[test]
    fn a_feed_carries_its_skipped_bytes_on_the_published_chunk() {
        let (output, mut receiver) = broadcast::channel(4);
        let mut screen = Screen::new(
            NonZeroU16::new(24).expect("rows"),
            NonZeroU16::new(80).expect("cols"),
            output,
        );
        screen.feed(b"hello", 7);
        match receiver.try_recv().expect("a frame") {
            Output::Data {
                seq,
                bytes,
                skipped,
                ..
            } => {
                assert_eq!(seq, 1);
                assert_eq!(bytes, b"hello");
                assert_eq!(skipped, 7);
            }
            other => panic!("expected data, got {other:?}"),
        }
    }
}
