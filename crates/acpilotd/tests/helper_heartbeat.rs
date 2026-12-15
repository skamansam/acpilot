#![cfg(unix)]

//! A helper that a signal stops, and the heartbeat that names it and sees it return.
//!
//! This is the real stopped-process shape from the P19-2 definition of done:
//! `SIGSTOP` silences the helper without ending its pipe, and `SIGCONT` lets it
//! answer again. The cross-platform unit test in `helper.rs` covers the same state
//! with a marker file, because MSYS `sh` accepts `kill -STOP` without stopping the
//! Windows process behind it.

use std::sync::Arc;
use std::time::{Duration, Instant};

use acpilot_proto::host::TransportState;
use acpilotd::helper::Connections;

/// A stand-in helper that answers `hello` and `ping`, and writes its pid to `$1`.
const BEATING: &str = r#"echo $$ > "$1"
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
"#;

fn signal(signal: &str, pid: &str) {
    let status = std::process::Command::new("sh")
        .args(["-c", &format!("kill -{signal} {pid}")])
        .status()
        .expect("kill runs");
    assert!(status.success(), "kill -{signal} {pid} failed");
}

#[test]
fn a_stopped_helper_is_named_degraded_by_the_heartbeat_and_returns_on_continue() {
    let can_run = std::process::Command::new("sh")
        .args(["-c", "command -v sed >/dev/null"])
        .status()
        .is_ok_and(|status| status.success());
    if !can_run {
        return;
    }

    let directory = tempfile::tempdir().expect("temp dir");
    let script = directory.path().join("beating.sh");
    let pid_file = directory.path().join("helper.pid");
    std::fs::write(&script, BEATING).expect("the beating helper");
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

    signal("STOP", &pid);
    let started = Instant::now();
    while connections.transport("beat") != Some(TransportState::Degraded) {
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "the heartbeat did not name a stopped helper within 3 s"
        );
        std::thread::sleep(Duration::from_millis(10));
    }

    signal("CONT", &pid);
    let started = Instant::now();
    while connections.transport("beat") != Some(TransportState::Connected) {
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "the heartbeat did not see the helper answer a ping within 3 s"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}
