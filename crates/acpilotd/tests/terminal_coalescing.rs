#![cfg(unix)]

//! A terminal that floods its output: bounded frames, skipped bytes, and a tail.
//!
//! `yes | head` writes a hundred megabytes through a real PTY. The screen pump must
//! drop old output rather than grow, report the dropped bytes, and leave the last
//! line readable on the screen.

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

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_hundred_megabyte_flood_reports_skipped_bytes_and_keeps_the_tail() {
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

    let attachment = terminal.attach(None);
    let mut output = attachment.output;
    std::fs::write(&signal, b"").expect("the signal file");

    let started = Instant::now();
    let mut frames = 0u64;
    let mut skipped = 0u64;
    loop {
        let frame = tokio::time::timeout(Duration::from_secs(60), output.recv())
            .await
            .expect("the flood finished within 60 s")
            .expect("the output channel stays open");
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
    let elapsed = started.elapsed();

    let replay = terminal.attach(None).replay.expect("the screen replay");
    let screen = String::from_utf8_lossy(&replay);
    assert!(
        screen.contains("TAIL-READY"),
        "the tail was not on the screen: {screen:?}"
    );
    assert!(
        skipped > 0,
        "a 100 MB flood on a bounded queue reported no dropped bytes ({frames} frames in {elapsed:?})"
    );
    assert!(
        frames < 1_200,
        "the pump drew {frames} frames for 100 MB, which is not a coalesced rate ({elapsed:?})"
    );
    eprintln!("100 MB: {frames} frames, {skipped} bytes skipped, {elapsed:?}");
}
