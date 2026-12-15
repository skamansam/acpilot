//! A deliberately small LSP client: spawn, request, notify, listen.
//!
//! The design phase's task P0-7 exists to find out what real servers do before the language-intelligence phase (P7) commits to a loop.
//! `async-lsp` is the candidate library. This module is the control group, small
//! enough to read in one sitting and generic enough that the language-intelligence phase (P7) can keep it if the
//! library's transport abstraction turns out to cost more than it saves.
//!
//! It does not implement document sync or progress bookkeeping. It cancels a
//! request whose deadline passes by sending `$/cancelRequest`, so the server can
//! stop work nobody is waiting for. It does answer server-to-client requests instead
//! of ignoring them, because a server blocked on `client/registerCapability` never
//! answers `initialize` and the resulting hang looks like a slow index.

use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::{Mutex as AsyncMutex, mpsc, oneshot};

use crate::wire::{self, FramingError};

/// How many stderr lines are retained for a failure report.
const STDERR_TAIL: usize = 200;

/// Client failures. A protocol error from the server is distinct from a broken
/// transport: one is an answer, the other is a dead process.
#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    /// The server binary could not be started.
    #[error("could not start the language server: {0}")]
    Spawn(#[source] std::io::Error),
    /// The transport failed.
    #[error(transparent)]
    Framing(#[from] FramingError),
    /// The server exited with this request still outstanding.
    #[error("the server exited while {0} was pending")]
    Closed(String),
    /// The server returned a JSON-RPC error.
    #[error("server error for {method}: {message} ({code})")]
    Server {
        /// Method that failed.
        method: String,
        /// JSON-RPC error code.
        code: i64,
        /// Server-supplied message.
        message: String,
    },
    /// No answer within the deadline. A wedged server is a status-line warning,
    /// not an editor that never repaints.
    #[error("{0} did not answer within {1:?}")]
    Timeout(String, Duration),
    /// The caller cancelled the request before the server answered.
    #[error("{0} was cancelled")]
    Cancelled(String),
}

/// A signal that a request is no longer wanted.
///
/// The sender keeps one handle and every waiter clones it. Cancelling wakes all
/// waiters, and a waiter that starts after the signal returns at once.
#[derive(Debug, Clone)]
pub struct CancelToken {
    cancelled: Arc<tokio::sync::watch::Sender<bool>>,
}

impl Default for CancelToken {
    fn default() -> Self {
        let (sender, _receiver) = tokio::sync::watch::channel(false);
        Self {
            cancelled: Arc::new(sender),
        }
    }
}

impl CancelToken {
    /// A fresh token.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Cancel every request waiting on this token.
    pub fn cancel(&self) {
        self.cancelled.send_replace(true);
    }

    /// Whether the signal has already fired.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        *self.cancelled.borrow()
    }

    /// Wait until the token fires, or return at once when it already did.
    pub async fn cancelled(&self) {
        let mut receiver = self.cancelled.subscribe();
        let _ = receiver.wait_for(|cancelled| *cancelled).await;
    }
}

#[derive(Debug, Clone)]
struct RpcError {
    code: i64,
    message: String,
}

type Pending = Arc<Mutex<HashMap<i64, oneshot::Sender<Result<Value, RpcError>>>>>;

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Where a server's bytes go.
///
/// A server this process spawned writes to its `stdin`. A server on another machine
/// writes into a pipe whose other end a bridge carries over a helper. The daemon's
/// transport, not this crate's, because a helper is a JSON-RPC line protocol and this
/// is a byte stream. Everything above this enum is the same code either way.
enum Output {
    Child(ChildStdin),
    Pipe(tokio::io::WriteHalf<tokio::io::DuplexStream>),
}

impl Output {
    async fn write(&mut self, body: &[u8]) -> Result<(), ClientError> {
        match self {
            Self::Child(stdin) => wire::write_message(stdin, body).await?,
            Self::Pipe(writer) => wire::write_message(writer, body).await?,
        }
        Ok(())
    }
}

/// A running language server and its message pump.
pub struct Server {
    child: Option<Child>,
    stdin: Arc<AsyncMutex<Output>>,
    pending: Pending,
    notifications: mpsc::UnboundedReceiver<Value>,
    requests: mpsc::UnboundedReceiver<Value>,
    stderr: Arc<Mutex<VecDeque<String>>>,
    next_id: i64,
}

impl Server {
    /// Start `program` with `args` in `root`, with stdio framed by [`wire`].
    pub fn spawn(program: &str, args: &[String], root: &Path) -> Result<Self, ClientError> {
        let mut child = Command::new(program)
            .args(args)
            .current_dir(root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(ClientError::Spawn)?;

        let stdin = child.stdin.take().expect("stdin is piped");
        let stdout = child.stdout.take().expect("stdout is piped");
        let stderr = child.stderr.take().expect("stderr is piped");

        let stdin = Arc::new(AsyncMutex::new(Output::Child(stdin)));
        let pending: Pending = Arc::new(Mutex::new(HashMap::new()));
        let stderr_tail = Arc::new(Mutex::new(VecDeque::with_capacity(STDERR_TAIL)));
        let (notifications, notification_rx) = mpsc::unbounded_channel();
        let (requests, request_rx) = mpsc::unbounded_channel();

        tokio::spawn(pump(
            BufReader::new(stdout),
            Arc::clone(&stdin),
            Arc::clone(&pending),
            notifications,
            requests,
        ));
        tokio::spawn(collect_stderr(
            BufReader::new(stderr),
            Arc::clone(&stderr_tail),
        ));

        Ok(Self {
            child: Some(child),
            stdin,
            pending,
            notifications: notification_rx,
            requests: request_rx,
            stderr: stderr_tail,
            next_id: 1,
        })
    }

    /// A server whose stdio is somebody else's pipe.
    ///
    /// The caller owns both ends: what it writes into `writer` arrives here as the
    /// server's stdout, and what this client writes comes out of the reader. The
    /// daemon's bridge turns that into a helper's `lsp.write` and back. Which is the
    /// only difference between a server on this machine and one on an SSH host.
    ///
    /// There is no child, so [`Server::try_wait`] answers "still running" and
    /// [`Server::shutdown`] stops at the protocol's own exit. The caller closes its
    /// transport when the session is dropped, and that is what ends the process.
    pub fn attach(
        reader: impl tokio::io::AsyncBufRead + Unpin + Send + 'static,
        writer: tokio::io::WriteHalf<tokio::io::DuplexStream>,
    ) -> Self {
        let stdin = Arc::new(AsyncMutex::new(Output::Pipe(writer)));
        let pending: Pending = Arc::new(Mutex::new(HashMap::new()));
        let stderr_tail = Arc::new(Mutex::new(VecDeque::with_capacity(STDERR_TAIL)));
        let (notifications, notification_rx) = mpsc::unbounded_channel();
        let (requests, request_rx) = mpsc::unbounded_channel();
        tokio::spawn(pump(
            reader,
            Arc::clone(&stdin),
            Arc::clone(&pending),
            notifications,
            requests,
        ));
        Self {
            child: None,
            stdin,
            pending,
            notifications: notification_rx,
            requests: request_rx,
            stderr: stderr_tail,
            next_id: 1,
        }
    }

    /// Send a request and wait for its response.
    pub async fn request(
        &mut self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, ClientError> {
        self.request_when(method, params, timeout, None).await
    }

    /// Send a request that stops when `cancel` fires.
    ///
    /// A cancelled request sends `$/cancelRequest` with its id. The server can
    /// then stop the work nobody is waiting for. The response, if it arrives,
    /// has no pending slot and the pump drops it.
    pub async fn request_cancellable(
        &mut self,
        method: &str,
        params: Value,
        timeout: Duration,
        cancel: &CancelToken,
    ) -> Result<Value, ClientError> {
        self.request_when(method, params, timeout, Some(cancel))
            .await
    }

    async fn request_when(
        &mut self,
        method: &str,
        params: Value,
        timeout: Duration,
        cancel: Option<&CancelToken>,
    ) -> Result<Value, ClientError> {
        if cancel.is_some_and(CancelToken::is_cancelled) {
            return Err(ClientError::Cancelled(method.to_owned()));
        }
        let id = self.next_id;
        self.next_id += 1;

        let (sender, receiver) = oneshot::channel();
        lock(&self.pending).insert(id, sender);

        let message = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        if let Err(error) = send(&self.stdin, &message).await {
            lock(&self.pending).remove(&id);
            return Err(error);
        }

        let answered = async { tokio::time::timeout(timeout, receiver).await };
        tokio::pin!(answered);
        let outcome = match cancel {
            Some(cancel) => {
                tokio::select! {
                    biased;
                    () = cancel.cancelled() => None,
                    result = &mut answered => Some(result),
                }
            }
            None => Some(answered.await),
        };
        match outcome {
            None => {
                lock(&self.pending).remove(&id);
                send_cancel(&self.stdin, id).await;
                Err(ClientError::Cancelled(method.to_owned()))
            }
            Some(Err(_)) => {
                lock(&self.pending).remove(&id);
                send_cancel(&self.stdin, id).await;
                Err(ClientError::Timeout(method.to_owned(), timeout))
            }
            Some(Ok(Err(_))) => Err(ClientError::Closed(method.to_owned())),
            Some(Ok(Ok(Ok(result)))) => Ok(result),
            Some(Ok(Ok(Err(error)))) => Err(ClientError::Server {
                method: method.to_owned(),
                code: error.code,
                message: error.message,
            }),
        }
    }

    /// Poll for a notification without awaiting one.
    pub fn try_next_notification(&mut self) -> Option<Value> {
        self.notifications.try_recv().ok()
    }

    /// Poll for an auto-answered server request without awaiting one.
    pub fn try_next_server_request(&mut self) -> Option<Value> {
        self.requests.try_recv().ok()
    }

    /// Send a notification. There is no response to wait for.
    pub async fn notify(&mut self, method: &str, params: Value) -> Result<(), ClientError> {
        send(
            &self.stdin,
            &json!({"jsonrpc": "2.0", "method": method, "params": params}),
        )
        .await
    }

    /// The next server-to-client notification, or `None` once the pump stops.
    pub async fn next_notification(&mut self) -> Option<Value> {
        self.notifications.recv().await
    }

    /// Server-to-client requests that were answered automatically (and logged).
    pub async fn next_server_request(&mut self) -> Option<Value> {
        self.requests.recv().await
    }

    /// The last [`STDERR_TAIL`] stderr lines, oldest first.
    #[must_use]
    pub fn stderr_tail(&self) -> Vec<String> {
        lock(&self.stderr).iter().cloned().collect()
    }

    /// Whether the server process has exited.
    ///
    /// A server on another machine is not this process's child. There is nothing to
    /// wait on: its end arrives as EOF from the pipe, which the pump reports.
    pub fn try_wait(&mut self) -> std::io::Result<Option<std::process::ExitStatus>> {
        match &mut self.child {
            Some(child) => child.try_wait(),
            None => Ok(None),
        }
    }

    /// Ask the server to shut down, then insist.
    ///
    /// The protocol's exit is two messages: `shutdown` (a request) and `exit` (a
    /// notification). A server that ignores both gets killed, because a probe
    /// that cannot exit is a probe that cannot be run in a loop.
    pub async fn shutdown(&mut self) {
        let _ = self
            .request("shutdown", Value::Null, Duration::from_secs(5))
            .await;
        let _ = self.notify("exit", Value::Null).await;

        let Some(child) = &mut self.child else {
            // The far side's owner closes the transport, which ends the process. This
            // half did what the protocol asks and has nothing left to kill.
            return;
        };
        match tokio::time::timeout(Duration::from_secs(3), child.wait()).await {
            Ok(Ok(_)) => {}
            _ => {
                let _ = child.kill().await;
            }
        }
    }
}

async fn send(stdin: &AsyncMutex<Output>, message: &Value) -> Result<(), ClientError> {
    let body = serde_json::to_vec(message).expect("a serde_json::Value is always serialisable");
    let mut stdin = stdin.lock().await;
    stdin.write(&body).await?;
    Ok(())
}

/// Tell the server that nobody is waiting for request `id`.
async fn send_cancel(stdin: &AsyncMutex<Output>, id: i64) {
    let cancel = json!({
        "jsonrpc": "2.0",
        "method": "$/cancelRequest",
        "params": { "id": id },
    });
    if let Err(error) = send(stdin, &cancel).await {
        eprintln!("acpilot-lsp: failed to send $/cancelRequest: {error}");
    }
}

/// Read framed messages and route them until the server closes stdout.
async fn pump<R>(
    mut reader: R,
    stdin: Arc<AsyncMutex<Output>>,
    pending: Pending,
    notifications: mpsc::UnboundedSender<Value>,
    requests: mpsc::UnboundedSender<Value>,
) where
    R: tokio::io::AsyncBufRead + Unpin + Send + 'static,
{
    loop {
        match wire::read_message(&mut reader).await {
            Ok(Some(body)) => {
                let Ok(message) = serde_json::from_slice::<Value>(&body) else {
                    eprintln!(
                        "acpilot-lsp: dropping a message that is not JSON ({} bytes)",
                        body.len()
                    );
                    continue;
                };
                match (message.get("method"), message.get("id")) {
                    (Some(method), Some(id)) => {
                        let method = method.as_str().unwrap_or_default();
                        let _ = requests.send(message.clone());
                        let response = answer(method, id, message.get("params"));
                        if let Err(error) = send(&stdin, &response).await {
                            eprintln!("acpilot-lsp: failed to answer {method}: {error}");
                            break;
                        }
                    }
                    (Some(_), None) => {
                        // A closed UI is allowed to stop listening. The server
                        // is not allowed to block on it.
                        let _ = notifications.send(message);
                    }
                    (None, Some(id)) => {
                        let Some(id) = id.as_i64() else { continue };
                        let Some(sender) = lock(&pending).remove(&id) else {
                            continue;
                        };
                        let outcome = if let Some(error) = message.get("error") {
                            Err(RpcError {
                                code: error.get("code").and_then(Value::as_i64).unwrap_or(0),
                                message: error
                                    .get("message")
                                    .and_then(Value::as_str)
                                    .unwrap_or("no message")
                                    .to_owned(),
                            })
                        } else {
                            Ok(message.get("result").cloned().unwrap_or(Value::Null))
                        };
                        let _ = sender.send(outcome);
                    }
                    (None, None) => {}
                }
            }
            Ok(None) => break,
            Err(error) => {
                eprintln!("acpilot-lsp: framing failed: {error}");
                break;
            }
        }
    }

    for (_, sender) in lock(&pending).drain() {
        let _ = sender.send(Err(RpcError {
            code: 0,
            message: "the server closed the connection".to_owned(),
        }));
    }
}

/// Answer the handful of requests every server sends during startup.
///
/// Returning `MethodNotFound` is the correct answer to anything else: it tells
/// the server what we cannot do, rather than leaving it waiting.
fn answer(method: &str, id: &Value, params: Option<&Value>) -> Value {
    let result = match method {
        "workspace/configuration" => {
            let count = params
                .and_then(|params| params.get("items"))
                .and_then(Value::as_array)
                .map_or(0, Vec::len);
            Value::Array(vec![Value::Null; count])
        }
        "client/registerCapability"
        | "client/unregisterCapability"
        | "window/workDoneProgress/create"
        | "window/showMessageRequest" => Value::Null,
        _ => {
            return json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": {"code": -32601, "message": format!("{method} is not supported")}
            });
        }
    };
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

async fn collect_stderr<R>(mut stderr: R, tail: Arc<Mutex<VecDeque<String>>>)
where
    R: tokio::io::AsyncBufRead + Unpin,
{
    let mut line = String::new();
    loop {
        line.clear();
        match stderr.read_line(&mut line).await {
            Ok(0) | Err(_) => break,
            Ok(_) => {
                let mut tail = lock(&tail);
                if tail.len() == STDERR_TAIL {
                    tail.pop_front();
                }
                tail.push_back(line.trim_end().to_owned());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_configuration_with_one_null_per_item() {
        let response = answer(
            "workspace/configuration",
            &json!(7),
            Some(&json!({"items": [{"section": "a"}, {"section": "b"}]})),
        );
        assert_eq!(response["id"], 7);
        assert_eq!(response["result"], json!([null, null]));
    }

    #[test]
    fn refuses_unknown_server_requests() {
        let response = answer("window/showDocument", &json!("x"), None);
        assert_eq!(response["error"]["code"], -32601);
    }

    #[test]
    fn registration_is_acknowledged() {
        let response = answer("client/registerCapability", &json!(1), None);
        assert_eq!(response["result"], Value::Null);
    }

    async fn request_and_cancel(
        timeout: Duration,
        cancel_after: Option<Duration>,
    ) -> (Result<Value, ClientError>, Value, Value) {
        let (client_side, server_in) = tokio::io::duplex(4096);
        let (_client_read, client_writer) = tokio::io::split(client_side);
        let (_server_out, client_in) = tokio::io::duplex(4096);
        let reader = tokio::io::BufReader::new(client_in);
        let mut client = Server::attach(reader, client_writer);
        let task = tokio::spawn(async move {
            let mut reader = tokio::io::BufReader::new(server_in);
            let request = crate::wire::read_message(&mut reader)
                .await
                .expect("a framed request")
                .expect("a request");
            let cancel = crate::wire::read_message(&mut reader)
                .await
                .expect("a framed cancel")
                .expect("a cancel");
            (
                serde_json::from_slice::<Value>(&request).expect("json"),
                serde_json::from_slice::<Value>(&cancel).expect("json"),
            )
        });
        let token = CancelToken::new();
        let canceller = token.clone();
        if let Some(after) = cancel_after {
            tokio::spawn(async move {
                tokio::time::sleep(after).await;
                canceller.cancel();
            });
        }
        let outcome = client
            .request_cancellable("textDocument/hover", json!({}), timeout, &token)
            .await;
        let (request, cancel) = task.await.expect("the stand-in finishes");
        (outcome, request, cancel)
    }

    #[tokio::test]
    async fn a_timed_out_request_asks_the_server_to_cancel_it() {
        let (outcome, request, cancel) = request_and_cancel(Duration::from_millis(50), None).await;
        let error = outcome.expect_err("the server never answers");
        assert!(matches!(error, ClientError::Timeout(..)), "{error:?}");
        assert_eq!(request["method"], "textDocument/hover");
        assert_eq!(cancel["method"], "$/cancelRequest");
        assert_eq!(cancel["params"]["id"], request["id"]);
    }

    #[tokio::test]
    async fn a_cancelled_request_asks_the_server_to_cancel_it_at_once() {
        let (outcome, request, cancel) =
            request_and_cancel(Duration::from_secs(30), Some(Duration::from_millis(50))).await;
        let error = outcome.expect_err("the token cancelled the request");
        assert!(matches!(error, ClientError::Cancelled(..)), "{error:?}");
        assert_eq!(request["method"], "textDocument/hover");
        assert_eq!(cancel["method"], "$/cancelRequest");
        assert_eq!(cancel["params"]["id"], request["id"]);
    }

    #[tokio::test]
    async fn a_token_cancelled_before_sending_sends_nothing() {
        let (client_side, server_in) = tokio::io::duplex(4096);
        let (_client_read, client_writer) = tokio::io::split(client_side);
        let (_server_out, client_in) = tokio::io::duplex(4096);
        let reader = tokio::io::BufReader::new(client_in);
        let mut client = Server::attach(reader, client_writer);
        let token = CancelToken::new();
        token.cancel();
        let error = client
            .request_cancellable(
                "textDocument/completion",
                json!({}),
                Duration::from_secs(1),
                &token,
            )
            .await
            .expect_err("already cancelled");
        assert!(matches!(error, ClientError::Cancelled(..)), "{error:?}");
        let mut reader = tokio::io::BufReader::new(server_in);
        let read = tokio::time::timeout(
            Duration::from_millis(100),
            crate::wire::read_message(&mut reader),
        )
        .await;
        assert!(
            read.is_err(),
            "a cancelled request must not reach the server"
        );
    }
}
