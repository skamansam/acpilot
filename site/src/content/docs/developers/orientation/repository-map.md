---
type: "Reference"
title: "The repository map"
description: "Which crate holds what, and how to pick the crate a change belongs to."
tags: [orientation, crates, layout]
sources:
  - id: agents
    resource: "https://github.com/skamansam/acpilot/blob/main/AGENTS.md"
    title: "Notes for coding agents"
  - id: readme
    resource: "https://github.com/skamansam/acpilot/blob/main/README.md"
    title: "Acpilot README"
  - id: architecture
    resource: "https://github.com/skamansam/acpilot/blob/main/site/src/content/docs/systems/architecture.md"
    title: "Architecture"
generated:
  by: "codebuff/deepseek-v4.1-flash"
  at: "2026-12-05T10:20:00Z"
---

Acpilot is one daemon and a set of thin clients. The daemon owns sessions, agent
processes, permissions, terminals, language servers, profiles and history. A client
is a view of that state, not a second copy of it.[^architecture]

That shape decides where code goes. A rule that decides what the product does
belongs in the daemon or in a shared crate. A rule that decides how a pixel moves
belongs in a client.

## Crates

| Crate | What a change to it is |
| --- | --- |
| `acpilot-proto` | A wire shape, a field, an enum variant |
| `acpilot-core` | A domain rule, an error class |
| `acpilot-agent` | Agent behaviour, an ACP session, a PTY adapter, permissions |
| `acpilot-host` | Filesystem, processes, PTYs, SSH, WSL |
| `acpilotd` | Routes, SSE, sessions, persistence, language servers |
| `acpilot-cli`, `acpilot-tui`, `acpilot-gui`, `web/` | Anything a person sees |
| `acpilot-client` | The contract a client reads |

The table repeats the rule in `AGENTS.md`. The README's crate list says the same
thing from the other side.[^agents][^readme] Domain logic does not go in a UI
crate. A UI concern does not go in the daemon.

## The parity rule

If the TUI cannot do something, the GUI must not be able to do it either. The two
surfaces read the same API. A capability on one surface and not the other is
therefore a decision that nobody recorded.[^agents]

## A wire change

A wire change also moves the OpenAPI snapshot. Regenerate it with
`INSTA_UPDATE=always cargo test -p acpilot-proto` and review the diff.
`crates/acpilot-proto/tests/wire_contract.rs` is a contract rather than coverage,
so a change that weakens it is the wrong change.[^agents]

[^agents]: Notes for coding agents
[^readme]: Acpilot README
[^architecture]: Architecture
