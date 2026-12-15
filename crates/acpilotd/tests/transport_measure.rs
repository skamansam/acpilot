//! How long a stalled host takes to be named, and how long it takes to come back.
//!
//! `#[ignore]`d on purpose: production's twenty-second call budget makes one run
//! take twenty seconds, and a measurement is a thing a person asks for rather than
//! something every suite pays for. Run it with:
//!
//! ```bash
//! cargo test -p acpilotd --test transport_measure -- --ignored --nocapture
//! ```
//!
//! The numbers this prints are the ones in
//! `site/src/content/docs/developers/measurements/transport.md`. They are a fact
//! about the machine that ran it, which is why the note records the machine too.

use std::sync::Arc;
use std::time::{Duration, Instant};

use acpilot_proto::host::TransportState;
use acpilotd::helper::Connections;

/// A stand-in helper that behaves like a loaded host. It answers the handshake and
/// the liveness probe, and it goes silent on a read while a marker file exists.
fn stand_in(directory: &std::path::Path) -> Vec<String> {
    let script = directory.join("helper.sh");
    let stall = directory.join("stall");
    std::fs::write(
        &script,
        format!(
            r#"stall="{stall}"
while IFS= read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
  case "$line" in
    *'"method":"hello"'*)
      printf '{{"jsonrpc":"2.0","id":%s,"result":{{"protocol":1,"methods":["hello","ping","fs.read"]}}}}\n' "$id" ;;
    *'"method":"ping"'*)
      printf '{{"jsonrpc":"2.0","id":%s,"result":{{"pong":true}}}}\n' "$id" ;;
    *'"method":"fs.read"'*)
      if [ -f "$stall" ]; then continue; fi
      printf '{{"jsonrpc":"2.0","id":%s,"result":{{"ok":true}}}}\n' "$id" ;;
    *)
      printf '{{"jsonrpc":"2.0","id":%s,"error":{{"code":-32601,"message":"no such method"}}}}\n' "$id" ;;
  esac
done
"#,
            stall = stall.display()
        ),
    )
    .expect("the stand-in helper");
    vec![script.display().to_string()]
}

#[test]
#[ignore = "a measurement, not a check: one run spends the twenty-second call budget"]
fn measure_stall_detection_and_recovery() {
    let can_run = std::process::Command::new("sh")
        .args(["-c", "command -v sed >/dev/null"])
        .status()
        .is_ok_and(|status| status.success());
    if !can_run {
        eprintln!("no POSIX sh with sed on this machine; nothing measured");
        return;
    }

    let directory = tempfile::tempdir().expect("temp dir");
    let args = stand_in(directory.path());
    let stall = directory.path().join("stall");
    let connections = Connections::new();

    let started = Instant::now();
    connections
        .probe_with("measure", "sh", &args)
        .expect("the stand-in shakes hands");
    let handshake = started.elapsed();
    assert_eq!(
        connections.transport("measure"),
        Some(TransportState::Connected)
    );

    // The ordinary call, so the stall's cost is a difference rather than a figure on
    // its own. Ten calls and the middle one: one call on a busy machine says nothing.
    let mut round_trips: Vec<Duration> = Vec::new();
    for _ in 0..10 {
        let started = Instant::now();
        connections
            .request_with("measure", "sh", &args, "fs.read", serde_json::json!({}))
            .expect("a healthy call answers");
        round_trips.push(started.elapsed());
    }
    round_trips.sort_unstable();
    let round_trip = round_trips[round_trips.len() / 2];

    // The host goes quiet under a call. Detection is the call that gives up.
    std::fs::write(&stall, b"").expect("the stall marker");
    let started = Instant::now();
    let stalled =
        connections.request_with("measure", "sh", &args, "fs.read", serde_json::json!({}));
    let detection = started.elapsed();
    assert!(stalled.is_err(), "a silent helper answered");
    assert_eq!(
        connections.transport("measure"),
        Some(TransportState::Degraded),
        "a live host that ran out of time is degraded"
    );

    // And it answers again. The next call probes first, which is the recovery cost.
    std::fs::remove_file(&stall).expect("the marker goes");
    let started = Instant::now();
    let recovered =
        connections.request_with("measure", "sh", &args, "fs.read", serde_json::json!({}));
    let recovery = started.elapsed();
    assert!(
        recovered.is_ok(),
        "the host answered but the call failed: {recovered:?}"
    );
    assert_eq!(
        connections.transport("measure"),
        Some(TransportState::Connected)
    );

    // P19-2: the background heartbeat names an idle host that stopped, and names
    // it connected again when the helper continues, with no call to prompt either.
    let beat_dir = tempfile::tempdir().expect("temp dir");
    let beat_script = beat_dir.path().join("beat.sh");
    let pid_file = beat_dir.path().join("helper.pid");
    std::fs::write(
        &beat_script,
        r#"echo $$ > "$1"
while IFS= read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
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
    .expect("the heartbeat stand-in");
    let beat_args = vec![
        beat_script.display().to_string(),
        pid_file.display().to_string(),
    ];
    let watched = Arc::new(Connections::new());
    watched.start_heartbeat();
    watched
        .probe_with("beat", "sh", &beat_args)
        .expect("the heartbeat stand-in shakes hands");
    let pid = std::fs::read_to_string(&pid_file)
        .expect("the stand-in wrote its pid")
        .trim()
        .to_owned();
    let signal = |name: &str| {
        let status = std::process::Command::new("sh")
            .args(["-c", &format!("kill -{name} {pid}")])
            .status()
            .expect("kill runs");
        assert!(status.success(), "kill -{name} {pid} failed");
    };

    signal("STOP");
    let started = Instant::now();
    while watched.transport("beat") != Some(TransportState::Degraded) {
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "the heartbeat never named the stopped helper"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let heartbeat_detection = started.elapsed();
    signal("CONT");
    let started = Instant::now();
    while watched.transport("beat") != Some(TransportState::Connected) {
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "the heartbeat never saw the helper continue"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let heartbeat_recovery = started.elapsed();

    println!("handshake: {handshake:?}");
    println!("round trip (median of 10): {round_trip:?}");
    println!("stall detected after: {detection:?}");
    println!("connected again after: {recovery:?}");
    println!(
        "stall cost over a round trip: {:?}",
        detection.saturating_sub(round_trip)
    );
    println!("heartbeat detected a stopped helper after: {heartbeat_detection:?}");
    println!("heartbeat saw a continued helper answer after: {heartbeat_recovery:?}");

    // The point of the numbers. The test asserts them, so a regression fails rather
    // than prints. Detection is the call budget, and recovery is one probe plus one
    // call.
    assert!(
        detection >= Duration::from_secs(15),
        "detection is the call budget, not a guess: {detection:?}"
    );
    assert!(
        recovery < Duration::from_secs(5),
        "recovery is a probe, not a second budget: {recovery:?}"
    );
    assert!(
        heartbeat_detection < Duration::from_secs(3),
        "the heartbeat missed the three-second threshold: {heartbeat_detection:?}"
    );
    assert!(
        heartbeat_recovery < Duration::from_secs(3),
        "the heartbeat took three seconds to see the helper back: {heartbeat_recovery:?}"
    );
}
