//! Talking to `acpilotd-helper` on a host this daemon cannot reach directly.
//!
//! The helper is one process per host, spoken to over stdin/stdout as
//! line-delimited JSON-RPC 2.0 (see `crates/acpilotd-helper`). This module owns the
//! daemon's half of that: put the helper on the host, start the transport, shake hands,
//! say what the far side can do, and then ask it things. [`Connections`] keeps the process
//! that answered, so asking a host the same question twice is one connection rather than
//! two — a helper is a session with a protocol, and a daemon that booted a distro per
//! request would be paying the transport's cost for every question.
//!
//! # Why the helper travels inside the daemon
//!
//! A host that has never seen acpilot has no `acpilotd-helper` on it to start. A release
//! build carries the static binary (see `build.rs`), so the first connection writes it to
//! `~/.local/bin` over the transport that is already there and starts *that* — no `scp`,
//! no package manager, and the version on the host is the version this daemon speaks
//! instead of whatever was installed months ago. A developer build carries nothing and
//! asks the host's `PATH`, which is what every stand-in in this crate's tests is: the
//! difference is packaging, not behaviour.
//!
//! # Why the version is checked
//!
//! The helper is uploaded and reused independently of the daemon, so a new daemon
//! beside an old helper is the expected failure. `hello` names the protocol this
//! build speaks and the helper refuses another by number; a handshake that answered
//! something unexpected is reported rather than parsed optimistically.
//!
//! # Why the daemon checks the file
//!
//! The transport authenticates the upload, and the file then belongs to the host. A
//! process that can write `~/.local/bin` can replace the helper between the write and
//! the start. So the daemon asks the host to hash the file and holds the answer to the
//! bytes it carries. A different digest stops the connection. A host with none of the
//! tools that hash gets one warning, and the helper it just wrote runs. A host that
//! tries to hash the file and fails gets no such benefit, because an unreadable copy
//! is exactly what a hostile one looks like.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use acpilot_proto::host::{HostCapabilities, HostKind, TransportState};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::base64::encode_lines;

/// The protocol this daemon speaks.
///
/// Kept in step with `crates/acpilotd-helper/src/main.rs`'s `PROTOCOL`: the two
/// values are the same contract from two sides, and a build that changes one
/// without the other is refused at the handshake instead of failing a call.
pub const PROTOCOL: u64 = 1;

/// The directory an installed helper lives in, relative to the host user's home.
///
/// `~/.local/bin` is the path the design phase's P0-5 measured and the one the WSL and
/// SSH pages tell a person to expect. A relative directory is joined to `$HOME` on the
/// host, so the same constant works on a Linux box, a distro and a Mac.
pub const INSTALL_DIR: &str = ".local/bin";

/// The name the helper is installed under.
pub const INSTALL_NAME: &str = "acpilotd-helper";

/// The helper this build carries, or nothing when it was built without one.
///
/// `build.rs` writes the artifact into `OUT_DIR` and writes an empty file when
/// `ACPILOT_HELPER_BIN` was not set, because `include_bytes!` needs the path to exist at
/// every build. An empty file is not a helper, so it is turned into `None` here rather
/// than offered as a zero-byte program to copy onto a host.
const BUNDLED: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/acpilotd-helper"));

/// The static helper this daemon can put on a host, when a build packaged one.
///
/// A release build carries the musl binary, so a host that has never seen acpilot
/// receives it on first connect. A developer build carries nothing and asks the host for
/// `acpilotd-helper` on its `PATH`, which is what every stand-in in this crate's tests
/// is: the difference is packaging, not behaviour.
#[must_use]
pub fn bundled() -> Option<&'static [u8]> {
    (!BUNDLED.is_empty()).then_some(BUNDLED)
}

/// How long one answer is waited for before the helper is called dead.
///
/// A helper is a process on another machine: one that stopped reading would otherwise
/// be a daemon hung on a pipe with nothing to show for it. The budget is the same as
/// the handshake's in `crates/acpilotd/src/hosts.rs`, because a call and a handshake
/// are the same round trip over the same transport.
pub const CALL_TIMEOUT: Duration = Duration::from_secs(20);

/// How long a liveness probe waits before the daemon calls the host busy.
///
/// A probe is one line each way on a connection that is already up. A second is
/// generous for a host that is merely slow, and too short for one that went away.
/// The point is to be cheaper than the twenty seconds a call would otherwise spend
/// learning the same thing (issue #405).
pub const PROBE_TIMEOUT: Duration = Duration::from_secs(1);

/// How often the monitor pings a live helper when nothing else is calling it.
///
/// A host that goes quiet while idle must not keep the state of its last call.
/// Half a second plus the one-second probe ceiling names a stall in at most
/// 1.5 s. That is inside the three seconds the design note promises (issue #405).
pub const HEARTBEAT_INTERVAL: Duration = Duration::from_millis(500);

/// Why a call to a helper produced no answer.
///
/// Two of these are the distinction #405 is about: a helper under load is still
/// there, and a helper that ended is not. The third is a helper that answered and said
/// something unexpected, which is a protocol fault rather than a transport one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stall {
    /// The helper did not answer inside the budget and the pipe is still open.
    TimedOut,
    /// The pipe ended: the helper exited, or the transport dropped it.
    Ended,
}

/// A call that produced no answer, with the kind of failure it was.
///
/// The message is what a route reports. The stall is what the daemon records, so
/// that the next call can ask whether the host is still there before it waits.
#[derive(Debug)]
pub struct HelperFailure {
    /// `Some` when the transport, rather than the helper's answer, was the problem.
    pub stall: Option<Stall>,
    /// What to tell a person, in the helper's own words where it has any.
    pub message: String,
}

impl HelperFailure {
    /// The helper answered, and the answer was wrong.
    fn protocol(message: impl Into<String>) -> Self {
        Self {
            stall: None,
            message: message.into(),
        }
    }

    /// The transport, not the answer, failed.
    fn stalled(stall: Stall, message: impl Into<String>) -> Self {
        Self {
            stall: Some(stall),
            message: message.into(),
        }
    }
}

impl std::fmt::Display for HelperFailure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

/// A host and the transport command that reaches it.
///
/// The three facts the commands are built from, in one value: a host id is a key, and a
/// key is not a recipe. [`Transport::new`] is what the routes construct from the host
/// they looked up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transport {
    /// Which of the three transports this host speaks.
    pub kind: HostKind,
    /// The far end's address: `user@machine` for ssh, a distribution for wsl.
    pub address: String,
    /// The `ssh` program, which `ACPILOT_SSH` or a test can move.
    pub ssh: String,
    /// This profile's identity override for the host, when it has one.
    pub identity: Option<acpilot_profile::HostIdentity>,
}

impl Transport {
    /// One host, as the commands need it.
    #[must_use]
    pub fn new(kind: HostKind, address: impl Into<String>, ssh: impl Into<String>) -> Self {
        Self::new_with_identity(kind, address, ssh, None)
    }

    /// One host, with the profile's credentials for it.
    #[must_use]
    pub fn new_with_identity(
        kind: HostKind,
        address: impl Into<String>,
        ssh: impl Into<String>,
        identity: Option<acpilot_profile::HostIdentity>,
    ) -> Self {
        Self {
            kind,
            address: address.into(),
            ssh: ssh.into(),
            identity,
        }
    }
}

/// A helper process whose pipes belong to the caller.
///
/// [`Connection`] reads its helper's stdout on a thread and hands one line to one
/// request, which is the wrong shape for a process that also pushes terminal output.
/// This is the raw end: the same install-and-fall-back ladder, then the pipes, and the
/// caller decides how to read them — [`crate::pty_remote`] reads them on a dispatcher
/// that sorts replies from output.
#[derive(Debug)]
pub struct Session {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl Session {
    /// Start `program` with `args`, without saying anything to it yet.
    fn spawn(program: &str, args: &[String]) -> Result<Self, String> {
        let mut child = Command::new(program)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| format!("{program}: {error}"))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| "the helper has no stdin".to_owned())?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "the helper has no stdout".to_owned())?;
        Ok(Self {
            child,
            stdin,
            stdout: BufReader::new(stdout),
        })
    }

    /// Shake hands, and answer with what the helper said it can do.
    ///
    /// The caller checks the list itself: a helper that answers protocol 1 but never
    /// grew a PTY is a host this daemon can read files on and not open a pane on, which
    /// is a message about the host rather than a failed call one at a time.
    ///
    /// # Errors
    ///
    /// The helper answered nothing, answered a line that is not JSON-RPC, answered
    /// another request, or speaks another protocol.
    pub(crate) fn hello(&mut self) -> Result<Value, String> {
        let said = self.request(0, "hello", json!({ "protocol": PROTOCOL }))?;
        let protocol = said
            .get("protocol")
            .and_then(Value::as_u64)
            .ok_or_else(|| format!("the helper did not shake hands: {said}"))?;
        if protocol != PROTOCOL {
            return Err(format!(
                "this daemon speaks protocol {PROTOCOL}, the helper {protocol}"
            ));
        }
        Ok(said)
    }

    /// One call, read on this thread.
    ///
    /// Only for the window before anything is streaming — the handshake and the call
    /// that opens a terminal — because after that the pipe belongs to a reader thread and
    /// two readers would split the lines between them.
    pub(crate) fn request(
        &mut self,
        id: u64,
        method: &str,
        params: Value,
    ) -> Result<Value, String> {
        let request = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        let _ = writeln!(self.stdin, "{request}").and_then(|()| self.stdin.flush());
        loop {
            let mut line = String::new();
            let read = self
                .stdout
                .read_line(&mut line)
                .map_err(|error| format!("{method}: {error}"))?;
            if read == 0 {
                return Err(format!(
                    "{method}: the helper answered nothing and closed its side"
                ));
            }
            let value: Value = serde_json::from_str(&line).map_err(|error| {
                format!("{method}: the helper answered something that is not JSON-RPC: {error}")
            })?;
            if value.get("id") != Some(&json!(id)) {
                continue;
            }
            if let Some(error) = value.get("error") {
                let code = error.get("code").and_then(Value::as_i64).unwrap_or(0);
                let message = error
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("no message");
                return Err(format!("{method}: {message} (code {code})"));
            }
            return value
                .get("result")
                .cloned()
                .ok_or_else(|| format!("{method}: the helper answered neither result nor error"));
        }
    }

    /// End the process, after a failure that would otherwise leave it running.
    pub(crate) fn end(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    /// The pipes, for a caller that will read them from here on.
    pub(crate) fn into_parts(self) -> (Child, ChildStdin, BufReader<ChildStdout>) {
        (self.child, self.stdin, self.stdout)
    }
}

/// One running helper, and the pipes it answers on.
///
/// Dropped when the daemon forgets the host or a call fails: a helper that stopped
/// reading is not a connection worth keeping, and a process left behind would be a
/// leak per failed test.
#[derive(Debug)]
pub struct Connection {
    child: Child,
    stdin: ChildStdin,
    replies: mpsc::Receiver<String>,
    timeout: Duration,
    capabilities: HostCapabilities,
    next_id: u64,
}

impl Connection {
    /// Start `program` with `args` and shake hands with it.
    ///
    /// # Errors
    ///
    /// The program could not start, wrote nothing, answered something that is not a
    /// handshake, or speaks another protocol. The message names what happened; the
    /// caller turns it into a `502` for the host.
    pub fn dial(program: &str, args: &[String]) -> Result<Self, String> {
        Self::dial_within(program, args, CALL_TIMEOUT)
    }

    /// As [`Connection::dial`], waiting `timeout` for each answer.
    ///
    /// # Errors
    ///
    /// As [`Connection::dial`], plus a helper that did not answer inside `timeout`.
    pub fn dial_within(program: &str, args: &[String], timeout: Duration) -> Result<Self, String> {
        Self::from_session(Session::spawn(program, args)?, timeout)
    }

    /// A connection over a helper that has already been started.
    ///
    /// Both ladders — "the program the test named" and "install, else `PATH`" — end
    /// here, because a helper that is running is a helper to talk to and the only
    /// difference is which program was run.
    fn from_session(session: Session, timeout: Duration) -> Result<Self, String> {
        let (child, stdin, stdout) = session.into_parts();
        // Reading happens on a thread because a pipe has no read timeout: waiting on
        // it directly would make a helper that stopped reading a daemon that hung,
        // which is the failure a remote path can least afford. The thread ends when the
        // helper does — EOF, or the kill in `Drop` closing the pipe — and the sender
        // being gone is how a caller learns the far side went with it.
        let (sender, replies) = mpsc::channel();
        std::thread::spawn(move || {
            for line in stdout.lines() {
                let Ok(line) = line else { break };
                if sender.send(line).is_err() {
                    break;
                }
            }
        });
        let mut connection = Self {
            child,
            stdin,
            replies,
            timeout,
            // Filled in by the handshake: the helper names its methods and this is
            // what it says, not what this build expects of it. Nothing is true until
            // it has answered, so a half-finished connection offers nothing.
            capabilities: HostCapabilities {
                filesystem: false,
                pty: false,
                spawn: false,
                lsp: false,
            },
            next_id: 0,
        };
        // A failed handshake drops `connection`, which kills the child: a transport
        // that started and then said nothing is not left running for nobody.
        connection.hello()?;
        Ok(connection)
    }

    /// What this helper can do, as the handshake defined it.
    #[must_use]
    pub fn capabilities(&self) -> HostCapabilities {
        self.capabilities
    }

    /// Ask the helper `method` with `params` and hand back its `result`.
    ///
    /// # Errors
    ///
    /// The helper answered nothing, answered a line that is not JSON-RPC, answered a
    /// different request, refused with an error, or stayed silent past the timeout.
    pub fn request(&mut self, method: &str, params: Value) -> Result<Value, HelperFailure> {
        let id = self.next_id + 1;
        self.next_id = id;
        let request = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        // A program that exited before reading is not a helper, and it answers
        // nothing — which the read below reports as itself. Treating the write's
        // `EPIPE` as the failure instead would name the symptom (a broken pipe) rather
        // than the fact, and would report it twice for one cause.
        let _ = writeln!(self.stdin, "{request}").and_then(|()| self.stdin.flush());
        loop {
            let line = self.read()?;
            let response: Value = serde_json::from_str(&line).map_err(|error| {
                HelperFailure::protocol(format!(
                    "the helper answered something that is not JSON-RPC: {error}"
                ))
            })?;
            // The daemon checks the id rather than assuming it. A reply to another
            // request, taken as this one's, would hand the caller somebody else's file. An answer to an
            // *earlier* request is a straggler, left behind by a call that already ran
            // out of time. Skipping it is what lets one stalled call cost its own
            // twenty seconds instead of every call after it too (issue #405). A reply
            // with a higher id than the request is impossible and stays an error.
            match response.get("id") {
                Some(replied) if *replied == json!(id) => {}
                Some(replied) if replied.as_u64().is_some_and(|answered| answered < id) => continue,
                Some(other) => {
                    return Err(HelperFailure::protocol(format!(
                        "the helper answered request {other}, not {id}"
                    )));
                }
                None => {
                    return Err(HelperFailure::protocol(format!(
                        "the helper answered without saying which request: {}",
                        line.trim()
                    )));
                }
            }
            if let Some(error) = response.get("error") {
                let code = error.get("code").and_then(Value::as_i64).unwrap_or(0);
                let message = error
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("no message");
                return Err(HelperFailure::protocol(format!(
                    "{method}: {message} (code {code})"
                )));
            }
            return response.get("result").cloned().ok_or_else(|| {
                HelperFailure::protocol(format!(
                    "the helper answered {method} with neither result nor error"
                ))
            });
        }
    }

    /// Ask whether the helper is still there, on a budget shorter than a call's.
    ///
    /// This is the probe that separates a loaded host from a dead one. It shares the
    /// connection, so it queues behind nothing that is already waiting: the caller only
    /// probes when no call is outstanding.
    ///
    /// # Errors
    ///
    /// As [`Connection::request`], with `stall` saying whether the time or the pipe was
    /// what ran out.
    pub fn ping_within(&mut self, timeout: Duration) -> Result<(), HelperFailure> {
        let budget = std::mem::replace(&mut self.timeout, timeout);
        let answer = self.request("ping", json!({}));
        self.timeout = budget;
        answer.map(|_| ())
    }

    /// Ask the helper what it is, on the connection it already answered on.
    fn hello(&mut self) -> Result<(), String> {
        let result = self
            .request("hello", json!({ "protocol": PROTOCOL }))
            .map_err(|failure| failure.message)?;
        let protocol = result
            .get("protocol")
            .and_then(Value::as_u64)
            .ok_or_else(|| format!("the helper did not shake hands: {result}"))?;
        if protocol != PROTOCOL {
            return Err(format!(
                "this daemon speaks protocol {PROTOCOL}, the helper {protocol}"
            ));
        }
        self.capabilities = capabilities(&result);
        Ok(())
    }

    /// One line from the helper, or what happened instead of one.
    fn read(&mut self) -> Result<String, HelperFailure> {
        match self.replies.recv_timeout(self.timeout) {
            Ok(line) if line.trim().is_empty() => {
                Err(HelperFailure::protocol("the helper answered nothing"))
            }
            Ok(line) => Ok(line),
            Err(RecvTimeoutError::Timeout) => Err(HelperFailure::stalled(
                Stall::TimedOut,
                format!("the helper did not answer within {:?}", self.timeout),
            )),
            Err(RecvTimeoutError::Disconnected) => Err(HelperFailure::stalled(
                Stall::Ended,
                "the helper answered nothing and closed its side",
            )),
        }
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        // Killing and reaping on drop is what makes "forget this host" and "this
        // transport failed" the same operation: neither a stale process nor a
        // zombie is left for the next test to trip over.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// What the far side said it can do, read out of the handshake's `result`.
///
/// A helper that lists its methods is believed, because the list is its own: a build
/// that grows a PTY offers `pty.*` and the daemon stops guessing, and one without
/// `exec` is not offered as a host to spawn an agent on. The navigator's set is the
/// fallback for a helper from before the list existed — protocol 1 always meant files
/// and programs — and an explicit empty list is not that fallback: a helper that says
/// it can do nothing is not one to hand a workspace to.
fn capabilities(handshake: &Value) -> HostCapabilities {
    let Some(methods) = handshake.get("methods").and_then(Value::as_array) else {
        return HostCapabilities {
            filesystem: true,
            pty: false,
            spawn: true,
            lsp: false,
        };
    };
    let offers = |prefix: &str| {
        methods
            .iter()
            .filter_map(Value::as_str)
            .any(|method| method.starts_with(prefix))
    };
    HostCapabilities {
        filesystem: offers("fs."),
        pty: offers("pty."),
        spawn: offers("exec"),
        lsp: offers("lsp."),
    }
}

/// Ask a helper that is started for this call only, and end it afterwards.
///
/// # Errors
///
/// As [`Connection::dial`].
pub fn probe(program: &str, args: &[String]) -> Result<HostCapabilities, String> {
    Ok(Connection::dial(program, args)?.capabilities())
}

/// The shell script that puts `bytes` at `dir/acpilotd-helper` on a host.
///
/// One `sh -s` (or a `sh -s` behind `ssh`/`wsl.exe`) is the whole transport question:
/// the script arrives on stdin, so nothing has to be quoted for a shell that this
/// daemon cannot see, and the bytes arrive as base64 inside a quoted heredoc, so a
/// binary with a newline in it is not a syntax error.
///
/// The write is to a temporary name and then a rename, so a helper that is running on
/// the host is replaced rather than truncated underneath itself: a half-written
/// executable is a host whose next call fails with `Exec format error`.
fn install_script(dir: &str, bytes: &[u8]) -> String {
    // Only the daemon's own words go in here, but a directory with a quote in it would
    // still end the string early and run the rest as shell.
    let dir = dir.replace('\\', "\\\\").replace('"', "\\\"");
    format!(
        concat!(
            "set -e\n",
            "d=\"{dir}\"\n",
            "mkdir -p \"$d\"\n",
            "base64 -d > \"$d/.{name}.new\" <<'ACPILOT-HELPER'\n",
            "{encoded}\n",
            "ACPILOT-HELPER\n",
            "chmod 755 \"$d/.{name}.new\"\n",
            "mv \"$d/.{name}.new\" \"$d/{name}\"\n",
        ),
        dir = dir,
        name = INSTALL_NAME,
        encoded = encode_lines(bytes),
    )
}

/// Run `program args` — a shell that reads its script from stdin — and wait for it.
///
/// The wait is bounded because the transport is a process on another machine: an `ssh`
/// whose host stopped answering would otherwise be a daemon parked forever in a
/// blocking thread. A failure carries the far side's own stderr, which is the only
/// thing that says *why* (`mkdir: Permission denied` versus `sh: not found`).
fn install_within(
    program: &str,
    args: &[String],
    dir: &str,
    bytes: &[u8],
    timeout: Duration,
) -> Result<(), String> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("{program}: {error}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        // A write that fails is reported by the exit status below, which names the
        // shell's own reason; the pipe's `EPIPE` is the symptom of the same thing.
        let _ = stdin
            .write_all(install_script(dir, bytes).as_bytes())
            .and_then(|()| stdin.flush());
    }
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(()),
            Ok(Some(status)) => {
                let mut said = String::new();
                if let Some(mut stderr) = child.stderr.take() {
                    let _ = stderr.read_to_string(&mut said);
                }
                return Err(format!(
                    "putting {INSTALL_NAME} in {dir} on the host failed ({status}): {}",
                    said.trim()
                ));
            }
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!(
                    "putting {INSTALL_NAME} on the host did not finish within {timeout:?}"
                ));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(error) => return Err(format!("{program}: {error}")),
        }
    }
}

/// What checking the installed helper against this build's bytes found.
enum PinCheck {
    /// The host's copy is the helper this daemon wrote.
    Matches,
    /// The host's copy is not the helper this daemon wrote, and must not run.
    Changed(String),
    /// The host has no tool that hashes, so this build cannot check the file.
    Unchecked(String),
    /// The host tried to hash the file and failed, which is not a reason to run it.
    Failed(String),
}

/// Ask the host to hash the installed helper and hold the answer to this build.
fn pin_check(transport: &Transport, dir: &str, bytes: &[u8]) -> PinCheck {
    let (program, args) = crate::hosts::remote_command_with(
        transport.kind,
        &transport.address,
        &transport.ssh,
        transport.identity.as_ref(),
        crate::hosts::Step::Digest,
        dir,
    );
    let expected = fingerprint(bytes);
    match hash_within(&program, &args, CALL_TIMEOUT) {
        Ok(Some(found)) if found == expected => PinCheck::Matches,
        Ok(Some(found)) => PinCheck::Changed(format!(
            "the helper on the host is not the one this build installs: {found}, not {expected}"
        )),
        Ok(None) => PinCheck::Unchecked("the host has no sha256sum, shasum or openssl".to_owned()),
        // An unreadable file, a missing one or a dead transport. A host that could
        // not hash its copy is not a host whose copy this build may start.
        Err(reason) => PinCheck::Failed(reason),
    }
}

/// The pin for a helper's bytes: `sha256:<hex>`.
fn fingerprint(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("sha256:{}", hex(&hasher.finalize()))
}

/// The digest an answer names, when it names one.
///
/// Three tools write three formats: `sha256sum` and `shasum` put the hex first and
/// `openssl dgst` puts it last. The 64 hex characters are the part they share.
fn digest_in(said: &str) -> Option<String> {
    said.split_whitespace()
        .find(|word| word.len() == 64 && word.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .map(|word| format!("sha256:{}", word.to_ascii_lowercase()))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Run a hashing command on a host and answer with the digest it printed.
///
/// This call waits with a deadline, for the reason [`install_within`] gives. `Ok(None)`
/// is the script's `3` with no output: the host has none of the tools this build knows.
/// Every other failure is an `Err`, because a file the host cannot hash is not a file
/// this build may start.
fn hash_within(
    program: &str,
    args: &[String],
    timeout: Duration,
) -> Result<Option<String>, String> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("{program}: {error}"))?;
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let mut said = String::new();
                if let Some(mut stdout) = child.stdout.take() {
                    let _ = stdout.read_to_string(&mut said);
                }
                if status.success() {
                    return match digest_in(&said) {
                        Some(digest) => Ok(Some(digest)),
                        None => Err(format!(
                            "the host named no sha256 digest for the helper: {}",
                            said.trim()
                        )),
                    };
                }
                if status.code() == Some(3) && said.trim().is_empty() {
                    return Ok(None);
                }
                let mut why = String::new();
                if let Some(mut stderr) = child.stderr.take() {
                    let _ = stderr.read_to_string(&mut why);
                }
                return Err(format!(
                    "the host could not hash the helper ({status}): {}",
                    why.trim()
                ));
            }
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!(
                    "hashing the helper on the host did not finish within {timeout:?}"
                ));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(error) => return Err(format!("{program}: {error}")),
        }
    }
}

/// The helpers this daemon has running, one per host.
///
/// A failed call drops the connection, so the next test dials again rather than
/// reporting the same dead pipe for the rest of the process. The lock is held across
/// the handshake because it *is* the connection: two requests on one helper would
/// interleave two conversations on one pair of pipes.
#[derive(Debug, Default)]
pub struct Connections {
    live: Mutex<HashMap<String, Connection>>,
    /// What was last observed of each host's transport.
    ///
    /// Kept beside the connection rather than inside it, because it outlives one. The
    /// daemon drops a helper after a stall, and a client needs to see that as
    /// `disconnected` and then `reconciling`. A record that died with the pipe would
    /// report neither.
    health: Mutex<HashMap<String, Health>>,
    /// Where an installed helper goes, when a test or a build moves it off `$HOME`.
    dir: Mutex<Option<String>>,
    /// The bytes to install, when a test supplies them instead of the build.
    bundle: Mutex<Option<Vec<u8>>>,
    /// How long the daemon waits for one answer, when a test needs it shorter.
    timeout: Mutex<Option<Duration>>,
    /// Set when a caller asked the monitor to run, so a second call is not a
    /// second thread.
    heartbeat: AtomicBool,
}

/// One host's transport, as last observed.
#[derive(Debug, Clone, Copy)]
struct Health {
    state: TransportState,
    /// How many times the daemon saw this host change state.
    changes: u32,
}

impl Connections {
    /// No connection has been opened yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Start the background monitor that pings idle hosts.
    ///
    /// Without it, a host that goes quiet while idle keeps the state of its last
    /// call. A stopped helper becomes degraded only when someone calls it
    /// (issue #405). The thread holds a weak reference, so dropping the
    /// registry ends the monitor on its next tick.
    pub fn start_heartbeat(self: &Arc<Self>) {
        if self.heartbeat.swap(true, Ordering::SeqCst) {
            return;
        }
        let weak = Arc::downgrade(self);
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(HEARTBEAT_INTERVAL);
                let Some(connections) = weak.upgrade() else {
                    return;
                };
                connections.heartbeat_tick();
            }
        });
    }

    /// One pass of the monitor: ping every connection once, and record what the
    /// answer says.
    ///
    /// A call in flight holds `live` and is already exercising the transport,
    /// so this pass skips while the map is busy rather than queue behind it.
    /// The probe's one-second ceiling bounds how long a stalled host can hold
    /// the lock.
    fn heartbeat_tick(&self) {
        let Ok(mut live) = self.live.try_lock() else {
            return;
        };
        for id in live.keys().cloned().collect::<Vec<_>>() {
            let Some(connection) = live.get_mut(&id) else {
                continue;
            };
            let answer = connection.ping_within(PROBE_TIMEOUT).map(|()| Value::Null);
            self.observe(&id, &answer, &mut live);
        }
    }

    /// Say where a host should put the helper, without touching this process's
    /// environment.
    ///
    /// `ACPILOT_HELPER_DIR` is the daemon's own answer and this is a test's: a suite that
    /// set the variable would be choosing the install directory for every test beside
    /// it, and one that installed into the developer's real `~/.local/bin` would pass
    /// by overwriting the thing it claims to have created.
    pub fn prefer_install_dir(&self, dir: Option<String>) {
        *self.dir.lock().unwrap_or_else(PoisonError::into_inner) = dir;
    }

    /// Say which helper to put on a host, overriding the one this build carries.
    ///
    /// The bundled bytes are compiled in, so a test cannot produce them; this is the
    /// seam that lets the install path be exercised by a build that carries nothing.
    /// `None` means "whatever the build carries", which is also the default.
    pub fn prefer_bundle(&self, bytes: Option<Vec<u8>>) {
        *self.bundle.lock().unwrap_or_else(PoisonError::into_inner) = bytes;
    }

    /// Set how long the daemon waits for an answer, so a test can stall a host for a
    /// moment instead of twenty seconds.
    ///
    /// `None` is [`CALL_TIMEOUT`], which is what a daemon runs with. The same seam as
    /// [`Self::prefer_install_dir`]: the budget is this test's, not the process's.
    pub fn prefer_timeout(&self, timeout: Option<Duration>) {
        *self.timeout.lock().unwrap_or_else(PoisonError::into_inner) = timeout;
    }

    /// The budget one answer gets.
    fn budget(&self) -> Duration {
        self.timeout
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .unwrap_or(CALL_TIMEOUT)
    }

    /// What the daemon last observed of `id`'s transport.
    ///
    /// `None` means it has not reached the host in this process, which is different
    /// from `connected`: one is no news, and the other is a fact.
    #[must_use]
    pub fn transport(&self, id: &str) -> Option<TransportState> {
        self.health
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(id)
            .map(|health| health.state)
    }

    /// Record what was just observed of `id`'s transport.
    fn note(&self, id: &str, state: TransportState) {
        let mut health = self.health.lock().unwrap_or_else(PoisonError::into_inner);
        let entry = health
            .entry(id.to_owned())
            .or_insert(Health { state, changes: 0 });
        if entry.state != state {
            entry.state = state;
            entry.changes += 1;
        }
    }

    /// The directory an installed helper goes in, as a shell spells it.
    fn install_dir(&self) -> String {
        self.dir
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .or_else(|| std::env::var("ACPILOT_HELPER_DIR").ok())
            .unwrap_or_else(|| INSTALL_DIR.to_owned())
    }

    /// The helper bytes to install: a test's, else this build's.
    fn bundle(&self) -> Option<Vec<u8>> {
        self.bundle
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .or_else(|| bundled().map(<[u8]>::to_vec))
    }

    /// Test host `id` through `transport`, reusing the helper it already answered on.
    ///
    /// # Errors
    ///
    /// The install, the transport or the handshake failed on every path this daemon
    /// knows, and the message names each in turn.
    pub fn probe(&self, id: &str, transport: &Transport) -> Result<HostCapabilities, String> {
        let mut live = self.live.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(connection) = live.get_mut(id) {
            match connection.hello() {
                Ok(()) => {
                    let capabilities = connection.capabilities();
                    self.note(id, TransportState::Connected);
                    return Ok(capabilities);
                }
                // The helper died, or the transport dropped it: the next dial is the
                // answer. Keeping a broken pipe would fail every later test of a host
                // that has come back.
                Err(_) => {
                    live.remove(id);
                    self.note(id, TransportState::Disconnected);
                }
            }
        }
        self.note(id, TransportState::Reconciling);
        let connection = self.dial(transport)?;
        let capabilities = connection.capabilities();
        live.insert(id.to_owned(), connection);
        self.note(id, TransportState::Connected);
        Ok(capabilities)
    }

    /// Ask host `id` `method`, dialling first when there is no connection yet.
    ///
    /// # Errors
    ///
    /// The transport would not start, the handshake failed, or the call itself did:
    /// a missing file and a dead helper are both failures here, and the message is
    /// the helper's own words so the route can say which side refused.
    pub fn request(
        &self,
        id: &str,
        transport: &Transport,
        method: &str,
        params: Value,
    ) -> Result<Value, String> {
        let mut live = self.live.lock().unwrap_or_else(PoisonError::into_inner);
        self.revive(id, transport, &mut live)?;
        let Some(connection) = live.get_mut(id) else {
            return Err("the connection went while it was dialling".to_owned());
        };
        let answer = connection.request(method, params);
        self.observe(id, &answer, &mut live);
        answer.map_err(|failure| failure.message)
    }

    /// Make sure there is a connection that is worth a call.
    ///
    /// The daemon asks a host whose last call stalled whether it is still there, on a
    /// one-second budget. A pong means the host is busy and the call may proceed.
    /// Silence or a closed pipe means the connection is gone, and the next dial is the
    /// answer. Without this, a stalled host costs twenty seconds twice (issue #405).
    fn revive(
        &self,
        id: &str,
        transport: &Transport,
        live: &mut HashMap<String, Connection>,
    ) -> Result<(), String> {
        if self.transport(id) == Some(TransportState::Degraded) {
            let alive = live
                .get_mut(id)
                .is_some_and(|connection| connection.ping_within(PROBE_TIMEOUT).is_ok());
            if alive {
                self.note(id, TransportState::Connected);
            } else {
                live.remove(id);
                self.note(id, TransportState::Disconnected);
            }
        }
        if !live.contains_key(id) {
            self.note(id, TransportState::Reconciling);
            let connection = self.dial(transport)?;
            live.insert(id.to_owned(), connection);
            self.note(id, TransportState::Connected);
        }
        Ok(())
    }

    /// Record what one call's outcome says about the transport.
    ///
    /// A refused answer is the host being alive and saying no, which is not a
    /// transport fact at all. A timeout is a live host that is too slow, and a broken
    /// pipe is a dead one. Those are the two states a client must not confuse.
    fn observe(
        &self,
        id: &str,
        answer: &Result<Value, HelperFailure>,
        live: &mut HashMap<String, Connection>,
    ) {
        match answer {
            Ok(_) => self.note(id, TransportState::Connected),
            Err(failure) => match failure.stall {
                Some(Stall::TimedOut) => self.note(id, TransportState::Degraded),
                // A pipe mid-conversation cannot be trusted to resume in step, so the
                // connection goes and the next call dials again.
                Some(Stall::Ended) => {
                    live.remove(id);
                    self.note(id, TransportState::Disconnected);
                }
                None => {}
            },
        }
    }

    /// Test host `id` through a program that is already on the host, installing nothing.
    ///
    /// The seam the transport tests use: they stand `sh` in for a helper, which is not a
    /// program this daemon can upload.
    ///
    /// # Errors
    ///
    /// As [`Connection::dial`].
    pub fn probe_with(
        &self,
        id: &str,
        program: &str,
        args: &[String],
    ) -> Result<HostCapabilities, String> {
        let mut live = self.live.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(connection) = live.get_mut(id) {
            match connection.hello() {
                Ok(()) => {
                    let capabilities = connection.capabilities();
                    self.note(id, TransportState::Connected);
                    return Ok(capabilities);
                }
                Err(_) => {
                    live.remove(id);
                    self.note(id, TransportState::Disconnected);
                }
            }
        }
        self.note(id, TransportState::Reconciling);
        let connection = Connection::dial_within(program, args, self.budget())?;
        let capabilities = connection.capabilities();
        live.insert(id.to_owned(), connection);
        self.note(id, TransportState::Connected);
        Ok(capabilities)
    }

    /// Ask host `id` `method` on a program that is already there.
    ///
    /// # Errors
    ///
    /// As [`Connection::dial`] and [`Connection::request`].
    pub fn request_with(
        &self,
        id: &str,
        program: &str,
        args: &[String],
        method: &str,
        params: Value,
    ) -> Result<Value, String> {
        let mut live = self.live.lock().unwrap_or_else(PoisonError::into_inner);
        // The same stalled-host rule as [`Self::revive`], for the program-based path a
        // test and a stand-in use. One rule, two ways to reach a helper.
        if self.transport(id) == Some(TransportState::Degraded) {
            let alive = live
                .get_mut(id)
                .is_some_and(|connection| connection.ping_within(PROBE_TIMEOUT).is_ok());
            if alive {
                self.note(id, TransportState::Connected);
            } else {
                live.remove(id);
                self.note(id, TransportState::Disconnected);
            }
        }
        if !live.contains_key(id) {
            self.note(id, TransportState::Reconciling);
            match Connection::dial_within(program, args, self.budget()) {
                Ok(connection) => {
                    live.insert(id.to_owned(), connection);
                    self.note(id, TransportState::Connected);
                }
                Err(error) => {
                    // A dial that failed is not "reconciling" for ever: there is nothing
                    // in progress any more.
                    self.note(id, TransportState::Disconnected);
                    return Err(error);
                }
            }
        }
        let Some(connection) = live.get_mut(id) else {
            return Err("the connection went while it was dialling".to_owned());
        };
        // The seam belongs to the call, not to the connection. A test sets it after a
        // handshake, and a connection dialled before the seam would otherwise keep the
        // twenty-second budget for every call after it.
        connection.timeout = self.budget();
        let answer = connection.request(method, params);
        self.observe(id, &answer, &mut live);
        answer.map_err(|failure| failure.message)
    }

    /// Start the helper on a host: install it when this build carries one, else use
    /// the one on the host's `PATH`.
    ///
    /// The install is attempted once per connection, not once per call: `request` and
    /// `probe` only dial when nothing is live, so a helper that answered is not
    /// uploaded over itself. A host that refuses the write — a read-only home, a
    /// sandbox with no `sh` — still gets the `PATH` attempt, because a machine that
    /// was prepared by hand is a machine that works.
    /// A helper whose pipes the caller reads, started by the same ladder.
    pub(crate) fn session(&self, transport: &Transport) -> Result<Session, String> {
        self.start(transport, Ok)
    }

    /// The same helper, with the reply queue a request/response conversation needs.
    fn dial(&self, transport: &Transport) -> Result<Connection, String> {
        let timeout = self.budget();
        self.start(transport, |session| {
            Connection::from_session(session, timeout)
        })
    }

    /// The install-and-fall-back ladder, and what to build from the pipes.
    ///
    /// The handshake happens inside `connect` so that a helper which starts and then
    /// fails to answer is still part of the *ladder's* answer: a host that refuses the
    /// install and then has an old helper on `PATH` has two problems, and reporting only
    /// the second would hide the one somebody has to fix.
    fn start<T>(
        &self,
        transport: &Transport,
        connect: impl Fn(Session) -> Result<T, String>,
    ) -> Result<T, String> {
        let dir = self.install_dir();
        let mut problems = Vec::new();
        if let Some(bytes) = self.bundle() {
            let (program, args) = crate::hosts::remote_command_with(
                transport.kind,
                &transport.address,
                &transport.ssh,
                transport.identity.as_ref(),
                crate::hosts::Step::Install,
                &dir,
            );
            match install_within(&program, &args, &dir, &bytes, CALL_TIMEOUT) {
                Ok(()) => {
                    match pin_check(transport, &dir, &bytes) {
                        PinCheck::Matches => {}
                        // A changed helper is not one to start, and the host's `PATH`
                        // has no bytes to compare: this is a failure, not a fallback.
                        PinCheck::Changed(problem) | PinCheck::Failed(problem) => {
                            return Err(problem);
                        }
                        PinCheck::Unchecked(reason) => {
                            tracing::warn!(%reason, "the helper on the host could not be pinned");
                        }
                    }
                    let (program, args) = crate::hosts::remote_command_with(
                        transport.kind,
                        &transport.address,
                        &transport.ssh,
                        transport.identity.as_ref(),
                        crate::hosts::Step::Installed,
                        &dir,
                    );
                    match Session::spawn(&program, &args).and_then(&connect) {
                        Ok(started) => return Ok(started),
                        Err(error) => problems.push(format!("the installed helper: {error}")),
                    }
                }
                Err(error) => problems.push(error),
            }
        }
        let (program, args) = crate::hosts::remote_command_with(
            transport.kind,
            &transport.address,
            &transport.ssh,
            transport.identity.as_ref(),
            crate::hosts::Step::Path,
            &dir,
        );
        Session::spawn(&program, &args)
            .and_then(&connect)
            .map_err(|error| {
                if problems.is_empty() {
                    return error;
                }
                problems.push(format!("{INSTALL_NAME} on the host's PATH: {error}"));
                problems.join("; ")
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stalled_helper_is_degraded_and_a_dead_one_is_disconnected() {
        use acpilot_proto::host::TransportState;
        use std::time::Duration;

        // The stand-in is POSIX `sh`, because that is what the install path needs and
        // what the existing stand-ins already are. Nothing to assert without one.
        let can_run = std::process::Command::new("sh")
            .args(["-c", "command -v sed >/dev/null"])
            .status()
            .is_ok_and(|status| status.success());
        if !can_run {
            return;
        }

        // A stand-in helper: it answers `hello` and `ping`, ignores the first `fs.read`
        // for longer than the budget, and answers later ones. That is a loaded host.
        let directory = tempfile::tempdir().expect("temp dir");
        let script = directory.path().join("helper.sh");
        std::fs::write(
            &script,
            r#"reads=0
while IFS= read -r line; do
  id=${line#*'"id":'}
  id=${id%%,*}
  id=${id%%\}*}
  case "$line" in
    *'"method":"hello"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"protocol":1,"methods":["hello","ping","fs.read"]}}\n' "$id" ;;
    *'"method":"ping"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"pong":true}}\n' "$id" ;;
    *'"method":"fs.read"'*)
      reads=$((reads + 1))
      # The first read is never answered. The loop stays free, so `ping` still is:
      # a host that is saturated by one request, not a shell that slept through the
      # probe. A sleeping stand-in made the probe fail and measured the sleep.
      if [ "$reads" -eq 1 ]; then continue; fi
      printf '{"jsonrpc":"2.0","id":%s,"result":{"ok":true}}\n' "$id" ;;
    *)
      printf '{"jsonrpc":"2.0","id":%s,"error":{"code":-32601,"message":"no such method"}}\n' "$id" ;;
  esac
done
"#,
        )
        .expect("the stand-in helper");
        let args = vec![script.display().to_string()];

        let connections = Connections::new();
        // Both handshakes run on the real budget. This test does not measure how fast a
        // stand-in starts, and a short budget here failed on a loaded machine.
        connections
            .probe_with("stall", "sh", &args)
            .expect("the stand-in shakes hands");
        assert_eq!(
            connections.transport("stall"),
            Some(TransportState::Connected),
            "a handshake is a fact about the transport"
        );

        // A helper that exits is the other state: the pipe ends, so nothing waits.
        let dying = directory.path().join("dying.sh");
        std::fs::write(
            &dying,
            r#"while IFS= read -r line; do
  id=${line#*'"id":'}
  id=${id%%,*}
  id=${id%%\}*}
  case "$line" in
    *'"method":"hello"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"protocol":1,"methods":["hello","ping","fs.read"]}}\n' "$id" ;;
    *)
      exit 0 ;;
  esac
done
"#,
        )
        .expect("the dying helper");
        let dying_args = vec![dying.display().to_string()];
        connections
            .probe_with("dead", "sh", &dying_args)
            .expect("the second stand-in shakes hands");

        // Longer than any shell loop needs to answer, even with twenty-four test threads
        // sharing the machine, and far shorter than the stand-in's four-second stall. A
        // shorter budget measured the CI runner's load rather than the helper's state,
        // and failed once in a full-suite run for that reason.
        connections.prefer_timeout(Some(Duration::from_millis(1_500)));

        let first = connections.request_with("stall", "sh", &args, "fs.read", json!({}));
        assert!(first.is_err(), "a silent helper answered a call");
        assert_eq!(
            connections.transport("stall"),
            Some(TransportState::Degraded),
            "a live helper that ran out of time is degraded, not disconnected"
        );

        // The next call asks whether the helper is still there before it waits the
        // whole budget on it, and this one answers in time.
        let second = connections.request_with("stall", "sh", &args, "fs.read", json!({}));
        assert!(second.is_ok(), "a revived connection failed: {second:?}");
        assert_eq!(
            connections.transport("stall"),
            Some(TransportState::Connected),
            "an answered call is connected again"
        );

        let gone = connections.request_with("dead", "sh", &dying_args, "fs.read", json!({}));
        assert!(gone.is_err(), "a helper that exited answered a call");
        assert_eq!(
            connections.transport("dead"),
            Some(TransportState::Disconnected),
            "a pipe that ended is disconnected"
        );
    }

    #[test]
    fn a_stopped_helper_is_named_degraded_by_the_heartbeat_and_returns_on_continue() {
        use acpilot_proto::host::TransportState;
        use std::time::{Duration, Instant};

        // Stopping and continuing a process is a POSIX shell fact. A host without
        // one has nothing to stop, so the test returns rather than faking the signal.
        let can_stop = std::process::Command::new("sh")
            .args([
                "-c",
                "sleep 5 & p=$!; if kill -STOP \"$p\" 2>/dev/null && kill -CONT \"$p\" 2>/dev/null; then kill \"$p\" 2>/dev/null; exit 0; fi; kill \"$p\" 2>/dev/null; exit 1",
            ])
            .status()
            .is_ok_and(|status| status.success());
        if !can_stop {
            return;
        }

        let directory = tempfile::tempdir().expect("temp dir");
        let script = directory.path().join("beating.sh");
        let pid_file = directory.path().join("helper.pid");
        // The pid goes to `$1` rather than through `format!`, so the shell's own
        // braces stay as written.
        std::fs::write(
            &script,
            r#"echo $$ > "$1"
while IFS= read -r line; do
  id=${line#*'"id":'}
  id=${id%%,*}
  id=${id%%\}*}
  case "$line" in
    *'"method":"hello"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"protocol":1,"methods":["hello","ping"]}}\n' "$id" ;;
    *'"method":"ping"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"pong":true}}\n' "$id" ;;
    *)
      printf '{"jsonrpc":"2.0","id":%s,"error":{"code":-32601,"message":"no such method"}}\n' "$id" ;;
  esac
done
"#,
        )
        .expect("the beating helper");
        let args = vec![script.display().to_string(), pid_file.display().to_string()];

        let connections = Arc::new(Connections::new());
        connections.start_heartbeat();
        connections
            .probe_with("beat", "sh", &args)
            .expect("the stand-in shakes hands");
        assert_eq!(
            connections.transport("beat"),
            Some(TransportState::Connected),
            "a handshake is a fact about the transport"
        );
        let pid = std::fs::read_to_string(&pid_file)
            .expect("the stand-in wrote its pid")
            .trim()
            .to_owned();

        let stopped = std::process::Command::new("sh")
            .args(["-c", &format!("kill -STOP {pid}")])
            .status()
            .expect("kill runs");
        assert!(stopped.success(), "the stand-in did not stop");
        let started = Instant::now();
        while connections.transport("beat") != Some(TransportState::Degraded) {
            assert!(
                started.elapsed() < Duration::from_secs(3),
                "the heartbeat did not name a stopped helper within 3 s"
            );
            std::thread::sleep(Duration::from_millis(10));
        }

        let continued = std::process::Command::new("sh")
            .args(["-c", &format!("kill -CONT {pid}")])
            .status()
            .expect("kill runs");
        assert!(continued.success(), "the stand-in did not continue");
        let started = Instant::now();
        while connections.transport("beat") != Some(TransportState::Connected) {
            assert!(
                started.elapsed() < Duration::from_secs(3),
                "the heartbeat did not see the helper answer a ping within 3 s"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn the_install_script_writes_exactly_the_bytes_it_was_given() {
        // The install script is POSIX `sh` on purpose — a host this reaches is a unix
        // host — and a build without one carries no helper to install at all. There is
        // nothing to assert where there is no shell to assert it with, and this is a
        // runtime check rather than a `cfg` because the workspace's boundary test says a
        // `cfg` naming an operating system belongs in `src/platform/`.
        if std::process::Command::new("sh")
            .args(["-c", "exit 0"])
            .status()
            .is_err()
        {
            return;
        }
        // Every byte value, so a newline, a NUL and the heredoc's own delimiter are all
        // somewhere in it: the install is a text channel for a binary, and that is the
        // thing that breaks quietly.
        let bytes: Vec<u8> = (0..=255u8).cycle().take(4_000).collect();
        let directory = tempfile::tempdir().expect("temp dir");
        let dir = directory.path().join("bin");
        install_within(
            "sh",
            &["-s".to_owned()],
            &dir.display().to_string(),
            &bytes,
            Duration::from_secs(10),
        )
        .expect("the script runs");
        let written = std::fs::read(dir.join(INSTALL_NAME)).expect("the installed helper");
        // Compared rather than printed: a failing assert_eq on four thousand bytes is a
        // wall of decimals that says nothing about where the two differ.
        let same = written.len() == bytes.len()
            && written
                .iter()
                .zip(&bytes)
                .all(|(written, wanted)| written == wanted);
        assert!(
            same,
            "the install is not byte for byte: wrote {} bytes, expected {}",
            written.len(),
            bytes.len()
        );
    }
}
