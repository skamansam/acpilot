---
type: "Measurement"
title: "Terminal coalescing and typing during a flood (P19-4)"
description: "Frames, dropped bytes and typing latency when a program writes 100 MB through a PTY."
tags: [measurements, terminal, performance]
sources:
  - id: measure
    resource: "https://github.com/skamansam/acpilot/blob/main/crates/acpilotd/tests/terminal_measure.rs"
    title: "The test that produced these numbers"
  - id: code
    resource: "https://github.com/skamansam/acpilot/blob/main/crates/acpilotd/src/terminal_output.rs"
    title: "The coalescing queue in crates/acpilotd/src/terminal_output.rs"
  - id: helper
    resource: "https://github.com/skamansam/acpilot/blob/main/crates/acpilotd-helper/src/coalesce.rs"
    title: "The helper's coalescing queue"
generated:
  by: "codebuff/deepseek-v4.1-flash"
  at: "2026-12-15T00:00:00Z"
---

Measured 2026-12-15 on Linux under WSL2 (kernel
6.18.58.1-microsoft-standard-WSL2, x86_64), on `Sam-Redshred`, an Intel Core
Ultra 9 275HX with 24 CPUs, in a debug build.

The instrument is `crates/acpilotd/tests/terminal_measure.rs`. It starts `/bin/sh`
on a real PTY. The script waits for a marker file, writes 100 MB of lines through
`yes | head -c 104857600`, and prints `TAIL-READY`. The test sends 200 one-byte
keystrokes while the flood runs and records each `Terminal::write` call. It then
waits for the process to end and reads the screen replay.

```bash
cargo test -p acpilotd --test terminal_measure -- --ignored --nocapture
```

| What it measures | Value |
| --- | --- |
| Frames the pump drew for 100 MB | 35 |
| Bytes the queue dropped | 104,364,096 |
| Total wall time | 0.624 s |
| Typing write latency, median of 200 | 2.8 µs |
| Typing write latency, p99 | 19.9 µs |
| Typing write latency, max | 0.450 ms |

## What the numbers mean

**The frame rate is bounded.** The pump draws at most one frame per 20 ms and
each frame carries at most 64 KiB. It drew 35 frames for 100 MB, rather than
12,800 reads of 8 KiB. The screen still showed `TAIL-READY` after the flood.

**The queue loses old output, not memory.** The queue holds at most 1 MiB and drops
whole oldest chunks when it is full. The 104,364,096 skipped bytes are almost the
whole flood. The next frame carries the count so a pane can say it fell behind.
The helper coalesces its own reads the same way and sends its dropped count with
the next `pty.data` notification. The daemon adds both counts before it sends the
frame.

**Typing stays on its own path.** `Terminal::write` takes the driver lock only. The
pump holds the screen lock for one frame of at most 64 KiB. The slowest keystroke
write in this run took 0.450 ms, well inside a 16 ms editor frame. This measures the
daemon's input write path, not the time for a program to read the byte and echo it.

## What these numbers do not support

The agent-terminal path (`pump_agent`) feeds chunks from the agent runtime and does
not use this coalescing queue. That runtime already bounds its own ring and
broadcast channel.

The LSP client sends `$/cancelRequest` when a request spends its deadline or a
cursor move supersedes it. `POST /v1/files/hover` and `POST /v1/files/completion`
cancel the request in flight for that document when a newer request arrives. A
session skips an unchanged `didChange`. A timed debounce needs a document-sync push
channel the daemon does not have.

No run exercised ConPTY, SSH, or a remote helper. A remote terminal keeps a 1 MiB
queue in the remote reader and another 1 MiB queue in the pump, so its memory bound
is 2 MiB rather than the local 1 MiB. The pane does not draw the skipped count yet.
