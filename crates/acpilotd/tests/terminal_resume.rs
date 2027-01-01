#![cfg(unix)]

//! A pane that drops its socket and comes back.
//!
//! Two halves have to agree for a resume to be right. The daemon has to answer from
//! the sequence the pane drew up to. The pane's relay has to draw neither a frame
//! twice nor a hole. This suite drives the first through a real socket. It drives the
//! second through [`acpilot_widgets::terminal::AttachRelay`], so a change to either
//! side fails here.
//!
//! `cat` is the program on purpose: it echoes what it reads. The test then decides when
//! output happens, rather than waiting for a shell to print on its own schedule.

use std::sync::Arc;
use std::time::{Duration, Instant};

use acpilot_host::ExecCommand;
use acpilot_proto::terminal::{TerminalNotice, TerminalSize};
use acpilot_widgets::terminal::{AttachRelay, Frame, Step};
use acpilotd::{AppState, Output, Terminal};
use futures::StreamExt;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

const TOKEN: &str = "2b7c1f4d9e8a3c5b6d0e1f2a3b4c5d6e7f8091a2b3c4d5e6f708192a3b4c5d6e";

/// The pane every test starts with.
const SIZE: TerminalSize = TerminalSize { cols: 80, rows: 24 };

/// One `/bin/sh` running `script`, as the daemon keeps it.
fn pane(script: &str) -> Arc<Terminal> {
    Terminal::spawn(
        "t1".to_owned(),
        Some("s1".to_owned()),
        ExecCommand::new("/bin/sh").args(["-c", script]),
        SIZE,
    )
    .expect("a pty")
}

/// Wait until the pane published `at_least` chunks.
fn wait_for_seq(terminal: &Terminal, at_least: u64) -> u64 {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let seq = terminal.attach(None).seq;
        if seq >= at_least {
            return seq;
        }
        assert!(
            Instant::now() < deadline,
            "the pane published {seq} chunks, never {at_least}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A token-guarded daemon with one `/bin/sh` in it, its address, and the pane.
async fn serve(
    script: &str,
) -> (
    tempfile::TempDir,
    tempfile::TempDir,
    std::net::SocketAddr,
    Arc<Terminal>,
) {
    let root = tempfile::tempdir().expect("workspace");
    let secret = tempfile::tempdir().expect("token directory");
    let path = secret.path().join("token");
    std::fs::write(&path, format!("{TOKEN}\n")).expect("write");

    let workspace = acpilotd::workspace_at(root.path()).expect("workspace");
    let state = AppState::new().with_workspace(workspace);
    let terminal = pane(script);
    state.terminals().insert(Arc::clone(&terminal));

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let address = listener.local_addr().expect("address");
    let app = acpilotd::protect(acpilotd::router_with(state), &path);
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (root, secret, address, terminal)
}

/// Open `?since=` as a token-bearing client would.
async fn attach(
    address: std::net::SocketAddr,
    query: &str,
) -> Result<
    tokio_tungstenite::WebSocketStream<tokio::net::TcpStream>,
    tokio_tungstenite::tungstenite::Error,
> {
    let mut request = format!("ws://{address}/v1/terminals/t1/attach{query}")
        .into_client_request()
        .expect("request");
    request.headers_mut().insert(
        "authorization",
        format!("Bearer {TOKEN}").parse().expect("a header"),
    );
    let stream = tokio::net::TcpStream::connect(address)
        .await
        .expect("connect");
    tokio_tungstenite::client_async(request, stream)
        .await
        .map(|(socket, _response)| socket)
}

/// The next control frame.
async fn notice(
    socket: &mut tokio_tungstenite::WebSocketStream<tokio::net::TcpStream>,
) -> TerminalNotice {
    let frame = socket.next().await.expect("a frame").expect("a good frame");
    let Message::Text(text) = frame else {
        panic!("expected a notice, got {frame:?}");
    };
    serde_json::from_str(&text).expect("a notice")
}

/// The next binary frame.
async fn bytes(socket: &mut tokio_tungstenite::WebSocketStream<tokio::net::TcpStream>) -> Vec<u8> {
    let frame = socket.next().await.expect("a frame").expect("a good frame");
    let Message::Binary(bytes) = frame else {
        panic!("expected bytes, got {frame:?}");
    };
    bytes.into()
}

#[test]
fn a_reattach_hands_the_relay_the_frames_the_pane_missed() {
    let terminal = pane("cat");
    let first = terminal.attach(None);
    let opened = first.seq;
    // Dropping the attach is what a closed socket does to its receiver.
    drop(first);

    terminal.write(b"alpha\n").expect("the shell takes input");
    let printed = wait_for_seq(&terminal, opened + 1);

    // The pane is away for this one. The screen showing the word is the fact to
    // wait for: coalescing can split one line across frames or merge two.
    terminal
        .write(b"beta\n")
        .expect("a viewer types while it is away");
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let replay = terminal.attach(None).replay.expect("the screen replay");
        if String::from_utf8_lossy(&replay).contains("beta") {
            break;
        }
        assert!(Instant::now() < deadline, "the screen never showed beta");
        std::thread::sleep(Duration::from_millis(20));
    }
    let head = terminal.attach(None).seq;
    assert!(head > printed, "beta published no frame after the cursor");

    let resumed = terminal.attach(Some(printed));
    assert!(
        resumed.replay.is_none(),
        "the daemon still held the bytes, so it sent them instead of the screen"
    );
    assert_eq!(
        resumed.seq, printed,
        "the attach names what it resumed from"
    );
    assert!(
        !resumed.missed.is_empty(),
        "the chunks that arrived while away are still held"
    );
    assert_eq!(
        resumed.missed.first().map(|(seq, _)| *seq),
        Some(printed + 1),
        "the resume starts at the first frame the pane never drew"
    );
    assert_eq!(
        resumed.missed.last().map(|(seq, _)| *seq),
        Some(head),
        "and ends at the newest one"
    );
    let missed: Vec<u8> = resumed
        .missed
        .iter()
        .flat_map(|(_, bytes)| bytes.clone())
        .collect();
    assert!(
        String::from_utf8_lossy(&missed).contains("beta"),
        "the bytes the pane missed: {missed:?}"
    );

    let mut relay = AttachRelay::new();
    relay.attached(resumed.seq);
    for (seq, data) in resumed.missed {
        let frame = Frame {
            seq,
            cols: SIZE.cols,
            rows: SIZE.rows,
            data,
        };
        let step = relay.accept(frame);
        assert!(
            matches!(step, Step::Draw(_)),
            "a resumed frame is drawn once: {step:?}"
        );
    }
    assert_eq!(relay.cursor(), head, "the relay drew every missed frame");

    // And the live frames continue from there, with no hole between them.
    let mut output = resumed.output;
    terminal.write(b"gamma\n").expect("the shell takes input");
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        assert!(Instant::now() < deadline, "the live frame never arrived");
        let Ok(frame) = output.blocking_recv() else {
            continue;
        };
        let Output::Data {
            seq,
            cols,
            rows,
            bytes,
            skipped: _,
        } = frame
        else {
            panic!("the pane was told the program ended");
        };
        let step = relay.accept(Frame {
            seq,
            cols,
            rows,
            data: bytes,
        });
        match &step {
            Step::Draw(delivery) => {
                assert_eq!(seq, head + 1, "the live frame follows the last drawn one");
                assert_eq!(delivery.resized, None, "the grid did not change");
                break;
            }
            other => panic!("a live frame is not a gap or a duplicate: {other:?}"),
        }
    }
}

#[tokio::test]
async fn a_reconnect_names_its_cursor_and_gets_only_what_it_missed() {
    let (_root, _secret, address, terminal) = serve("printf 'ready '; sleep 30").await;
    let deadline = Instant::now() + Duration::from_secs(10);
    while terminal.attach(None).seq == 0 {
        assert!(Instant::now() < deadline, "the program never printed");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    let mut socket = attach(address, "?since=0")
        .await
        .expect("the attach upgrades");
    let TerminalNotice::Attached {
        seq, replay_bytes, ..
    } = notice(&mut socket).await
    else {
        panic!("the first notice is not `attached`");
    };
    assert_eq!(seq, 0, "the cursor is where the pane stopped");
    assert_eq!(
        replay_bytes, 0,
        "the daemon held the bytes, so it sent no screen"
    );

    let TerminalNotice::Frame {
        seq: frame,
        cols,
        rows,
        skipped: _,
    } = notice(&mut socket).await
    else {
        panic!("the frame that resumes the cursor is not named");
    };
    assert_eq!(frame, 1, "the first frame the pane never drew");
    assert_eq!(
        (cols, rows),
        (SIZE.cols, SIZE.rows),
        "the grid it was laid out at"
    );
    let screen = bytes(&mut socket).await;
    assert!(
        String::from_utf8_lossy(&screen).contains("ready"),
        "what the program printed while the pane was away: {screen:?}"
    );
}

#[tokio::test]
async fn a_cursor_the_history_cannot_reach_gets_the_screen_instead() {
    let (_root, _secret, address, terminal) = serve("printf 'ready '; sleep 30").await;
    let deadline = Instant::now() + Duration::from_secs(10);
    while terminal.attach(None).seq == 0 {
        assert!(Instant::now() < deadline, "the program never printed");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    // A cursor ahead of the stream is a pane that came back to a terminal it was
    // never attached to. The screen is the only honest answer: a state, not a road.
    let mut socket = attach(address, "?since=9999")
        .await
        .expect("the attach upgrades");
    let TerminalNotice::Attached {
        seq, replay_bytes, ..
    } = notice(&mut socket).await
    else {
        panic!("the first notice is not `attached`");
    };
    assert!(seq >= 1, "the answer accounts for every chunk there is");
    assert!(replay_bytes > 0, "the screen followed the notice");
    let screen = bytes(&mut socket).await;
    assert!(
        String::from_utf8_lossy(&screen).contains("ready"),
        "the screen as it stands: {screen:?}"
    );
}

#[tokio::test]
async fn a_cursor_that_is_not_a_number_is_a_bad_request() {
    let (_root, _secret, address, _terminal) = serve("sleep 30").await;
    let error = attach(address, "?since=later")
        .await
        .expect_err("a pane that meant to resume is not given the screen");
    match error {
        tokio_tungstenite::tungstenite::Error::Http(response) => {
            assert_eq!(response.status(), 400);
        }
        other => panic!("expected a 400, got {other:?}"),
    }
}
