#![cfg(unix)]

//! How a 100 MB terminal flood behaves: frame count, dropped bytes, and typing.
//!
//! `#[ignore]`d on purpose so the ordinary suite does not pay for a measurement
//! every run. Run it with:
//!
//! ```bash
//! cargo test -p acpilotd --test terminal_measure -- --ignored --nocapture
//! ```
//!
//! The numbers this prints are the ones in
//! `site/src/content/docs/developers/measurements/terminal-coalescing.md`.

use std::time::{Duration, Instant};

use acpilot_host::ExecCommand;
use acpilot_proto::terminal::TerminalSize;
use acpilotd::{Output, Terminal};

const SIZE: TerminalSize = TerminalSize { cols: 80, rows: 24 };

/// Waits for `$1`, then writes 100 MB of lines and marks the tail.
const FLOOD: &str = r#"
while [ ! -f "$1" ]; do sleep 0.01; done
yes '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef' | head -c 104857600
printf '\nTAIL-READY\n'
"#;

#[test]
#[ignore = "a measurement, not a check: it writes 100 MB through a PTY"]
fn measure_coalescing_and_typing_latency() {
    let directory = tempfile::tempdir().expect("temporary directory");
    let signal = directory.path().join("go");
    let signal_arg = signal.display().to_string();
    let terminal = Terminal::spawn(
        "t1".to_owned(),
        Some("s1".to_owned()),
        ExecCommand::new("/bin/sh").args(["-c", FLOOD, "sh", &signal_arg]),
        SIZE,
    )
    .expect("a pty");
    let mut output = terminal.attach(None).output;

    let started = Instant::now();
    std::fs::write(&signal, b"").expect("the signal file");

    // Keystrokes go in while the flood is running. Each write is one call on the
    // input path a pane uses, so its time is the latency a person would feel.
    let mut latencies = Vec::with_capacity(200);
    for _ in 0..200 {
        let started_write = Instant::now();
        terminal.write(b"k").expect("the pty takes input");
        latencies.push(started_write.elapsed());
        std::thread::sleep(Duration::from_millis(1));
    }

    let deadline = Instant::now() + Duration::from_secs(60);
    while terminal.summary().alive {
        assert!(Instant::now() < deadline, "the flood did not end");
        std::thread::sleep(Duration::from_millis(10));
    }
    let elapsed = started.elapsed();

    let mut frames = 0u64;
    let mut skipped = 0u64;
    while let Ok(frame) = output.try_recv() {
        match frame {
            Output::Data {
                skipped: dropped, ..
            } => {
                frames += 1;
                skipped += dropped;
            }
            Output::Exit { .. } => break,
        }
    }

    let replay = terminal.attach(None).replay.expect("the screen replay");
    let screen = String::from_utf8_lossy(&replay);
    assert!(
        screen.contains("TAIL-READY"),
        "the tail was not on the screen: {screen:?}"
    );

    latencies.sort_unstable();
    let median = latencies[latencies.len() / 2];
    let p99 = latencies[latencies.len() * 99 / 100];
    let max = *latencies.last().expect("a latency");

    println!("100 MB flood:");
    println!("  frames: {frames}");
    println!("  bytes skipped: {skipped}");
    println!("  elapsed: {elapsed:?}");
    println!("typing latency during the flood (200 writes):");
    println!("  median: {median:?}");
    println!("  p99: {p99:?}");
    println!("  max: {max:?}");

    assert!(skipped > 0, "the bounded queue dropped nothing");
    assert!(
        max < Duration::from_millis(100),
        "a keystroke took {max:?} during the flood"
    );
}
