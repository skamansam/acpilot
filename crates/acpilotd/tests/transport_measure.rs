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

    println!("handshake: {handshake:?}");
    println!("round trip (median of 10): {round_trip:?}");
    println!("stall detected after: {detection:?}");
    println!("connected again after: {recovery:?}");
    println!(
        "stall cost over a round trip: {:?}",
        detection.saturating_sub(round_trip)
    );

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
}
