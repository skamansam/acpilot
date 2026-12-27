---
type: "Reference"
title: "Measurements"
description: "Every measurement note, as a concept in this bundle."
tags: [measurements, notes, performance]
sources:
  - id: history
    resource: "https://github.com/skamansam/acpilot/tree/main/docs/notes/"
    title: "The historical copies in docs/notes"
generated:
  by: "codebuff/deepseek-v4.1-flash"
  at: "2026-12-05T11:00:00Z"
---

A note records a measurement and the machine it came from. A change that contradicts one
needs a new number rather than an adjective, and the probe that produced the number goes
with it.

These concepts are the working copies. `docs/notes/` keeps the originals, and each
concept names its original file under `sources`.

| Note | What it measured |
| --- | --- |
| [acp-transcripts](../../measurements/acp-transcripts/) | Design phase's task P0-1 — two real agents through one ACP client |
| [branch-retirement-tui-shell-menus-themes](../../measurements/branch-retirement-tui-shell-menus-themes/) | Retiring `tui-shell-menus-themes`: the file-by-file evidence |
| [chat-relay-2026-11-21](../../measurements/chat-relay-2026-11-21/) | D22 — the chat relay, and the trust model presence inherits |
| [decision-refinement-2026-11-21](../../measurements/decision-refinement-2026-11-21/) | Decision refinement — 2026-11-21 |
| [gui-bench](../../measurements/gui-bench/) | Design phase's task P0-3 — gpui against iced, on a GPU |
| [handoff-2026-10-21](../../measurements/handoff-2026-10-21/) | Handoff — 2026-10-21 (the design phase's task P0-6 frozen, probe checks unified, nothing committed) |
| [lsp-servers](../../measurements/lsp-servers/) | Design phase's task P0-7 — language servers: what three real servers do |
| [presence-follow-2026-11-21](../../measurements/presence-follow-2026-11-21/) | Presence and follow — protocol design |
| [pty-agents](../../measurements/pty-agents/) | Design phase's task P0-2 — a program as an agent: three TUIs under one PTY driver |
| [ratcn](../../measurements/ratcn/) | ratcn: theming, and what adopting it would take |
| [release-download](../../measurements/release-download/) | A release download that stops early |
| [resilient-transport](../../measurements/resilient-transport/) | P19-8 — the thresholds and the numbers the transport states rest on |
| [resources](../../measurements/resources/) | Every program's CPU and memory |
| [ssh-agent](../../measurements/ssh-agent/) | Design phase's task P0-4 — ACP over an SSH channel, and a PTY beside it |
| [stale-branch-audit](../../measurements/stale-branch-audit/) | Stale branch audit: what `main` holds |
| [terminal-coalescing](../../measurements/terminal-coalescing/) | P19-4 — a 100 MB terminal flood, bounded frames and typing |
| [transport](../../measurements/transport/) | P19-8 — stall detection and recovery on the call path |
| [transport-heartbeat](../../measurements/transport-heartbeat/) | P19-2 — an idle helper that stops, and continues |
| [tui-shell](../../measurements/tui-shell/) | The TUI shell: a design pass |
| [wsl-helper](../../measurements/wsl-helper/) | Design phase's task P0-5 — the WSL helper round trip, from Windows |

Several notes supply numbers that the code quotes. The note is the evidence a
reader checks when a constant looks arbitrary.
