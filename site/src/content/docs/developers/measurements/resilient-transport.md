---
type: "Measurement"
title: "Resilient transport: thresholds and shipped numbers (P19-8)"
description: "The numbers behind the transport states: stall detection, typing during a flood, dropped bytes and recovery."
tags: [measurements, transport]
sources:
  - id: call
    resource: "https://github.com/skamansam/acpilot/blob/main/site/src/content/docs/developers/measurements/transport.md"
    title: "Stall detection and recovery on the call path"
  - id: heartbeat
    resource: "https://github.com/skamansam/acpilot/blob/main/site/src/content/docs/developers/measurements/transport-heartbeat.md"
    title: "The transport heartbeat: detection and recovery (P19-2)"
  - id: coalescing
    resource: "https://github.com/skamansam/acpilot/blob/main/site/src/content/docs/developers/measurements/terminal-coalescing.md"
    title: "Terminal coalescing and typing during a flood (P19-4)"
  - id: design
    resource: "https://github.com/skamansam/acpilot/blob/main/site/src/content/docs/developers/architecture/resilient-transport.md"
    title: "Resilient transport: a loaded host is not a dead one"
generated:
  by: "codebuff/deepseek-v4.1-flash"
  at: "2026-12-27T00:00:00Z"
---

Measured 2026-12-15 on Linux under WSL2 (kernel
6.18.58.1-microsoft-standard-WSL2, x86_64), on `Sam-Redshred`, an Intel Core
Ultra 9 275HX with 24 CPUs, in a debug build.

This note gathers the shipped numbers behind the four transport states. The
instruments and full runs are in the three notes below. No number here is new.
Each row cites the note that measured it.

| What it measures | Value | Note |
| --- | --- | --- |
| An idle host named `degraded` after `SIGSTOP` | 1.501 s | [heartbeat](../transport-heartbeat/) |
| A call in flight named `degraded` at its budget | 20.000 s | [call path](../transport/) |
| An idle host named `connected` after `SIGCONT` | 0.505 s | [heartbeat](../transport-heartbeat/) |
| A host on the call path named `connected` after an answer | 4.0 ms | [call path](../transport/) |
| Typing write latency during a 100 MB flood, median of 200 | 2.8 µs | [coalescing](../terminal-coalescing/) |
| Typing write latency during a 100 MB flood, p99 | 19.9 µs | [coalescing](../terminal-coalescing/) |
| Typing write latency during a 100 MB flood, max | 0.450 ms | [coalescing](../terminal-coalescing/) |
| Frames the pump drew for 100 MB | 35 | [coalescing](../terminal-coalescing/) |
| Bytes the queue dropped under coalescing | 104,364,096 | [coalescing](../terminal-coalescing/) |

## The thresholds in the design note

The design note (`/developers/architecture/resilient-transport/`) writes a 3 s
threshold for a missed lane-0 pong and a 45 s threshold for `disconnected`.
Neither threshold is the shipped detector.

**The 3 s figure is a proposal.** It waits on the length-prefixed lane transport
in P19-1. The shipped heartbeat uses a 500 ms ping and a 1 s probe ceiling. It
names an idle stopped helper `degraded` at 1.501 s, inside the 3 s figure. A call
in flight still spends its 20 s budget before the host is named `degraded`.

**The 45 s figure is a proposal.** This build does not implement it. A dead pipe,
a child exit or a user abort names the host `disconnected`. A stopped helper
stays `degraded` until a call finds the pipe ended.

## What these numbers do not support

The heartbeat runs on the JSON lines protocol, not on length-prefixed lanes. The
WSL2 kernel is a real Linux kernel with a real pipe, so these are Linux pipe
numbers. No run exercised ConPTY or SSH.

Typing latency is the daemon's input write path. It is not the time for a
program to read the byte and echo it. A remote terminal keeps two 1 MiB queues,
so its memory bound is 2 MiB rather than the local 1 MiB.

The design note is a draft. Its remaining open decisions are D30 and the
unframed thresholds above.
