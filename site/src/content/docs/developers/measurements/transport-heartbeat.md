---
type: "Measurement"
title: "The transport heartbeat: detection and recovery (P19-2)"
description: "How long an idle host that stops takes to show degraded, and how long a continued helper takes to show connected."
tags: [measurements, transport]
sources:
  - id: measure
    resource: "https://github.com/skamansam/acpilot/blob/main/crates/acpilotd/tests/transport_measure.rs"
    title: "The test that produced these numbers"
  - id: code
    resource: "https://github.com/skamansam/acpilot/blob/main/crates/acpilotd/src/helper.rs"
    title: "The heartbeat in crates/acpilotd/src/helper.rs"
generated:
  by: "codebuff/deepseek-v4.1-flash"
  at: "2026-12-15T00:00:00Z"
---

Measured 2026-12-15 on Linux under WSL2 (kernel
6.18.58.1-microsoft-standard-WSL2, x86_64), on `Sam-Redshred`, an Intel Core
Ultra 9 275HX with 24 CPUs, in a debug build.

The instrument is `crates/acpilotd/tests/transport_measure.rs`. It starts a
stand-in helper with POSIX `sh`, writes the shell's pid to a file, and answers
`hello` and `ping`. The test sends `SIGSTOP` to that pid and then `SIGCONT`. The
daemon side is a `Connections` registry with `start_heartbeat` running on the
production constants: a ping every 500 ms and the one-second probe ceiling.

```bash
cargo test -p acpilotd --test transport_measure -- --ignored --nocapture
```

| What it measures | Time |
| --- | --- |
| Handshake with the helper | 2.4 ms |
| Call round trip, median of 10 | 1.5 ms |
| A call that gives up, so the host is `degraded` | 20.000 s |
| The next call after the host answers again, so `connected` | 4.0 ms |
| Heartbeat names a stopped helper `degraded` | 1.501 s |
| Heartbeat sees a continued helper `connected` | 0.505 s |

## What the numbers mean

**An idle host is watched without a call.** The monitor pings every live
connection every 500 ms. A stopped helper writes no pong, so its ping spends the
one-second ceiling and the host is marked `degraded`. The measured 1.501 s is
that interval plus that ceiling, inside the three seconds the design note names.

**Continue is one ping.** After `SIGCONT` the helper reads the queued ping lines
and answers. The next tick sends another ping, and the pong returns the host to
`connected`. The measured 0.505 s is the wait for the next tick; a queued pong
cannot be the answer, because a reply to an earlier id is skipped as a
straggler.

**A call in flight still pays the call budget.** The monitor skips a tick while
a call holds the connection, because the call is already exercising the
transport. A helper that stops during a call is named `degraded` when that call
spends its twenty-second budget. The 20.000 s row above is that budget.

## What these numbers do not support

The design note (`/developers/architecture/resilient-transport/`) also writes a
45 s threshold for `disconnected`. That threshold does not exist in this build,
so this note does not measure it. A stopped helper stays `degraded` until a call
finds the pipe ended. The three-second detection claim covers an idle host, not
a call in flight.

The heartbeat runs on the JSON lines protocol, not on length-prefixed lanes, so
P19-1 still waits on D30. The WSL2 kernel is a real Linux kernel with a real
pipe, so these are Linux pipe numbers. No run exercised ConPTY or SSH.
