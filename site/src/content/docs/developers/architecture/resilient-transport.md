---
type: "Design Note"
title: "Resilient transport: a loaded host is not a dead one"
description: "Lanes, four transport states, an edit outbox and a resumable attach, so a stalled host costs time rather than a workspace."
tags: [architecture, transport, wsl, resilience]
status: draft
sources:
  - id: issue405
    resource: "https://github.com/skamansam/acpilot/issues/405"
    title: "RFC: Resilient WSL/Remote Transport, Backpressure, and Reconnection"
  - id: readme
    resource: "https://github.com/skamansam/acpilot/blob/main/README.md"
    title: "Acpilot README, sections 3 and 5.6"
  - id: api
    resource: "https://github.com/skamansam/acpilot/blob/main/site/src/content/docs/developers/reference/api.md"
    title: "The v1 API, frozen: streams, heartbeats and resync"
  - id: helper
    resource: "https://github.com/skamansam/acpilot/blob/main/crates/acpilotd-helper/src/main.rs"
    title: "crates/acpilotd-helper: the stdio shim"
  - id: wsl
    resource: "https://github.com/skamansam/acpilot/blob/main/site/src/content/docs/developers/measurements/wsl-helper.md"
    title: "The WSL helper round trip, from Windows"
  - id: todo
    resource: "https://github.com/skamansam/acpilot/blob/main/TODO.md"
    title: "The plan text, phases P3, P8 and P19"
  - id: measure
    resource: "https://github.com/skamansam/acpilot/blob/main/site/src/content/docs/developers/measurements/resilient-transport.md"
    title: "Resilient transport: thresholds and shipped numbers (P19-8)"
generated:
  by: "codebuff/deepseek-v4.1-flash"
  at: "2026-12-27T00:00:00Z"
---

A WSL host under `cargo build` is not disconnected. It is busy. The pipe stalls,
the 9P mount stalls, and a client that cannot tell a stall from an exit reloads
the window. That reload throws the workspace away.[^issue405] This page proposes
the mechanism that separates the two, and says what it costs.

It is a draft, and one part of it is a protocol break, which is the expensive
kind. It names no route path.

**What shipped on 2026-12-08**, ahead of the phase:

- a `ping` method on the helper,
- `transport` on the host row, with the four states,
- a one-second liveness probe on the retry path,
- straggler skipping, so one stalled call cannot misattribute an answer to the next,
- a bounded one-megabyte queue per remote terminal, which drops the oldest chunks
  and counts them.

A background heartbeat followed on 2026-12-15. It marks an idle helper
`degraded` within 1.5 s when the helper stops. It marks the helper `connected`
again on its next ping after it continues. Framing still waits on D30, and P19
records each remaining piece.

## What already works

The architecture is not the problem. Three properties are already right:

- A client owns its buffer and applies edits optimistically, so no keystroke waits
  on a socket.[^readme]
- A session stream replays from the transcript after a drop, and answers an id it
  cannot replay with `resync` rather than silence.[^api]
- A terminal attach replays a tail, then follows, and a remote terminal already
  replays its last screen after a reconnect.[^todo]

What is missing is the *state* around them. A stream that stops producing frames
looks identical whether the host is busy or the process exited. The client
cannot say which, so it guesses, and its guess is fatal.

## Part one: the wire

The helper speaks JSON lines over stdio.[^helper] One stream carries everything,
so a verbose build on a PTY queues ahead of a cancel. A cancel that arrives after
the build is a cancel that did nothing.

The proposal is framing: a length prefix, then a body, with three fields in the
header.

```
frame  = length:u32 | lane:u8 | seq:u64 | kind:u8 | body
lane 0 = control: ping, pong, cancel, dirty-buffer notice, permission answer
lane 1 = RPC and buffer sync: file reads that a person is waiting for, LSP, saves
lane 2 = bulk: PTY output, search results, large file reads
```

Lane 0 has a reserved ring that lane 2 cannot consume. A heartbeat on lane 0 is
therefore a fact about the transport, not about the build. That is the whole
point: the daemon measures liveness on a lane that bulk traffic cannot starve.

Backpressure has a bound and loses data in one direction only. A full lane 2 drops
the oldest frame and sets `skipped_bytes`, so a build cannot OOM the daemon through
a slow consumer. Lanes 0 and 1 never drop. They apply pressure instead.

**The cost, stated plainly.** Framing is a new protocol between the daemon and the
helper. The daemon uploads the helper to a host, so it will meet a helper it did
not write. The handshake must therefore carry a protocol number, refuse an
unknown one by name, and re-upload rather than half-speak. Both sides ship
together, and a remote host that cannot be re-uploaded keeps the old lines
protocol until it can. That is a fallback, not a silent downgrade.

## Part two: the state model

Framing waits on D30, so the shipped detector does not watch a lane-0 pong. Two
paths name a stalled host. The daemon pings every live helper every 500 ms while
nothing calls it, and marks a host `degraded` when a ping spends the one-second
probe ceiling. A pong returns the host to `connected`. A call in flight still
spends its twenty-second budget. Only then does the host become `degraded`. The
next call probes a degraded host with the same one-second `ping`. The phase
measurement holds the shipped numbers. The call path names a stalled host at its
20 s budget. The idle heartbeat names one at 1.5 s. The 3 s and 45 s figures
below are proposals. They describe the framed transport in this note, not the
one this build runs.[^measure]

Four states, and only one of them is fatal:

```
            no lane-0 pong for 3 s (proposed)
connected ─────────────────────────▶ degraded
    ▲                                   │
    │        any frame received          │
    └───────────────────────────────────┘
                                        │ EOF, child exit, or a user abort
                                        ▼
                                  disconnected ──▶ reconciling ──▶ connected
```

| State | What the client does |
| --- | --- |
| connected | normal |
| degraded | keeps accepting local edits, pauses background work (indexing, prefetch, speculative LSP), shows a non-modal badge. Does not close a buffer, a terminal or a session |
| disconnected | freezes remote sync, keeps the workspace open, offers Retry, Keep editing offline, Inspect logs |
| reconciling | replays the missed sequence, then flushes the outbox, then returns to connected |

The state is daemon state, exposed as data, so the TUI, the desktop app and the
browser render the same badge from the same fact. A client that computes its own
timeout produces a second opinion, and the two disagree exactly when it matters.

The shipped heartbeat uses the probe ceiling: one unanswered ping after the
500 ms interval names a host `degraded`, measured at 1.5 s or less. That is
inside the three seconds diagrammed above. Forty-five seconds as `disconnected`
is still a proposal. This build does not implement it. A dead pipe or a stopped
helper stays `degraded` until a call finds the pipe ended. The phase measurement
records both thresholds.

## Part three: what the client does with the gap

An event log with a monotonic sequence means a reconnect is a replay, not a
reset.[^api] Two things still need care.

**Buffers.** Each open buffer carries `base_hash` and a local revision. On
reconcile, compare `base_hash` with the file:

- unchanged on disk: flush the outbox in order, clear it, keep the local buffer.
- changed on disk: show an inline diff. Never overwrite. The person chooses, and
  the file's `etag` decides which side is stale.

That comparison is the difference between "your edits survived the freeze" and
"the window reloaded and your work is gone". It is also cheap, because the file
route already returns an `etag`.

**Terminals.** A reconnect must resume, not restart. The attach takes a cursor:
the last sequence and the byte offset the client drew. The daemon answers
from its screen model, so a build that ran during the gap shows its current screen
and the scrollback it produced. Without a screen model this is impossible for a
program that writes escape sequences, which is every program.

## What the daemon keeps

| State | Lifetime | Why the daemon and not the client |
| --- | --- | --- |
| Transport health per host | in memory | one fact, many windows |
| Terminal screen per terminal | while attached | a second viewer and a resumed attach need it |
| Outbox per buffer | per client connection state, mirrored for the pane | so a second window can see the edits waiting to send |
| Event sequence | already persisted | replay is already the contract |

None of it is a new database. Transport health is a field, and a terminal screen
is memory bounded by the scrollback the route already keeps.

## Tests that would have caught this

The suite is the feature, because the failure only appears under load:

1. `kill -STOP` the helper during typing and during a streaming build. The editor
   still accepts keys, the badge says degraded, no buffer is lost, and `CONT`
   returns to connected with the edits flushed.
2. `stress-ng` inside WSL while a build runs. The same assertions, on the platform
   that motivated the work.[^wsl]
3. Drop an SSH server's connection. The session survives, the terminal resumes
   from its screen, and the reconnect names the attempt count.
4. Restart the daemon. The transcript replays from its sequence, and the daemon
   reports the outbox as unsent. A turn that ended during the gap arrives as state,
   not as a replayed stream.
5. A single consumer that reads nothing for ten seconds. The daemon drops lane-2
   frames, reports `skipped_bytes`, and the heartbeat still arrives.

## Deliberately not in this design

- **No offline editing of remote files beyond the outbox.** A disconnected client
  queues what a person types. It does not claim a lease on the file.
- **No CRDT and no merge.** Two writers resolve with an `etag` and a diff.
- **No automatic retry of a permission answer.** Idempotency is the broker's, and
  a retry after a reconnect is the same request with the same id.[^api]
- **No second transport.** The lanes go inside the existing helper protocol. A
  socket, a second port or a side channel is a new trust boundary for one feature.

## The decision this needs

D30 records the framing decision: length-prefixed framing with three lanes versus
JSON lines with client-side priority queues. The second keeps both ends
compatible and cannot prove liveness under load, which is the entire goal. The
first is the recommendation, and it is why P19-1 is the largest ticket.

[^issue405]: RFC: Resilient WSL/Remote Transport

[^readme]: Acpilot README

[^api]: The v1 API, frozen

[^helper]: crates/acpilotd-helper

[^wsl]: The WSL helper round trip

[^todo]: The plan text

[^measure]: Resilient transport: thresholds and shipped numbers (P19-8)
