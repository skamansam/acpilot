---
type: "Measurement"
title: "Transport stall detection and recovery (P19-8)"
description: "How long a stalled host takes to be named, and how long it takes to come back."
tags: [measurements, transport]
sources:
  - id: measure
    resource: "https://github.com/skamansam/acpilot/blob/main/crates/acpilotd/tests/transport_measure.rs"
    title: "The test that produced these numbers"
generated:
  by: "codebuff/deepseek-v4.1-flash"
  at: "2026-12-09T00:00:00Z"
---

> **Followed by** [the heartbeat note](../transport-heartbeat/) (2026-12-15).
> The daemon now pings idle hosts in the background, so the "no background
> heartbeat" statement below describes the call path that still applies while a
> call is in flight. The numbers in this note were not changed.

Measured 2026-12-09 on Linux under WSL2 (kernel
6.18.58.1-microsoft-standard-WSL2, x86_64), on `Sam-Redshred`, an Intel Core
Ultra 9 275HX with 24 CPUs, in a debug build.

The instrument is `crates/acpilotd/tests/transport_measure.rs`. It starts a
stand-in helper with POSIX `sh`, which answers the handshake and the liveness
probe, and goes silent on `fs.read` while a marker file exists. That is a live
host that is too busy to answer. The test prints the numbers below and asserts
the two claims they exist to support.

```bash
cargo test -p acpilotd --test transport_measure -- --ignored --nocapture
```

| What it measures | Time |
| --- | --- |
| Handshake with the helper | 2.5 ms |
| Call round trip, median of 10 | 1.6 ms |
| A call that gives up, so the host is `degraded` | 20.000 s |
| The next call after the host answers again, so `connected` | 3.8 ms |
| Cost of the stall above one round trip | 19.998 s |

## What the numbers mean

**Detection is the call budget.** A call to a helper gets twenty seconds. When
that runs out the daemon marks the host `degraded` and keeps the connection. The
measured 20.000 s is that budget and nothing else. The daemon has no background
heartbeat, so no cheaper answer exists while nothing calls the host.

**Recovery is a probe, not a second budget.** Before the next call spends the
budget, the daemon sends a degraded host `ping` with a one second ceiling. The
measured 3.8 ms is one pong plus the call. The one second is a ceiling. An
answered pong costs milliseconds, and a silent host shows up within a second
rather than in twenty.

**The stall costs a person twenty seconds, once.** A read of a saturated host
waits the full budget before the state changes. Nothing in this build shortens
that. The edit outbox (P19-3) exists so the wait does not also cost the buffer.

## What these numbers do not support

The design note (`/developers/architecture/resilient-transport/`) writes a 3 s
threshold for a missed lane-0 pong and 45 s for giving up. **Neither exists in
this build, so this note measures neither.** The 3 s figure needs the length-
prefixed framing of P19-1. P19-1 waits because the daemon opens one helper per
terminal. Until framing lands, the numbers above are the transport this build
has. A later note replaces this one rather than editing it.

The WSL2 kernel is a real Linux kernel with a real pipe, so these are Linux pipe
numbers. No run exercised ConPTY or SSH. No run used a host whose process table
other work saturated. The stand-in stalls on one method. That is the shape of the
failure, not its whole cause.
