---
type: "Reference"
title: "Measurements"
description: "The notes that hold numbers, and the question each one measured."
tags: [measurements, notes, performance]
sources:
  - id: notes
    resource: "https://github.com/skamansam/acpilot/tree/main/docs/notes/"
    title: "The measurement notes"
  - id: agents
    resource: "https://github.com/skamansam/acpilot/blob/main/AGENTS.md"
    title: "Notes for coding agents"
generated:
  by: "codebuff/deepseek-v4.1-flash"
  at: "2026-12-05T10:20:00Z"
---

A note under `docs/notes/` holds a measurement and the machine it came from. A
change that contradicts one needs a new number rather than an adjective, and the
probe that produced the number goes with it.[^agents]

| Note | The question it measured |
| --- | --- |
| `acp-transcripts` | Two real agents through one ACP client |
| `branch-retirement-tui-shell-menus-themes` | What the retired branch held, file by file |
| `chat-relay-2026-11-21` | The chat relay, and the trust model presence inherits |
| `decision-refinement-2026-11-21` | A refinement pass over open decisions |
| `gui-bench` | gpui against iced, on a GPU |
| `handoff-2026-10-21` | A handoff state, with nothing committed |
| `lsp-servers` | What three real language servers do |
| `presence-follow-2026-11-21` | The protocol design for presence and follow |
| `pty-agents` | Three TUIs under one PTY driver |
| `ratcn` | Theming, and what adopting it would cost |
| `release-download` | A release download that stops early |
| `resources` | Every program's CPU and memory |
| `ssh-agent` | ACP over an SSH channel, and a PTY beside it |
| `stale-branch-audit` | What `main` held at the audit |
| `tui-shell` | A design pass over the TUI shell |
| `wsl-helper` | The WSL helper round trip, from Windows |

Several notes supply numbers that the code quotes. The note is the evidence a
reader checks when a constant looks arbitrary.[^notes]

[^notes]: The measurement notes
[^agents]: Notes for coding agents
