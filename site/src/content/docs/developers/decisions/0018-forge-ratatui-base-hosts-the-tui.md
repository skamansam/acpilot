---
type: "Decision"
title: "ADR 0018: Forge's ratatui base hosts the TUI"
description: "ADR 0018: Forge's ratatui base hosts the TUI."
tags: [decisions, adr, forge, tui]
sources:
  - id: history
    resource: "https://github.com/skamansam/acpilot/blob/main/docs/adr/0018-forge-ratatui-base-hosts-the-tui.md"
    title: "The historical copy in docs/"
  - id: runtime
    resource: "https://github.com/skamansam/gpui-forge/blob/6e73c7a3682313491f77d3fc4ef5aa9ad5dd0e61/crates/gpui-forge-runtime/Cargo.toml"
    title: "gpui-forge-runtime 1.1.2 at the pinned rev"
  - id: renderer
    resource: "https://github.com/skamansam/gpui-forge/blob/6e73c7a3682313491f77d3fc4ef5aa9ad5dd0e61/crates/gpui-forge-runtime/src/render/ratatui.rs"
    title: "The ratatui renderer at the pinned rev"
  - id: issue156
    resource: "https://github.com/skamansam/gpui-forge/issues/156"
    title: "gpui-forge#156: ratatui base support"
  - id: issue449
    resource: "https://github.com/skamansam/acpilot/issues/449"
    title: "P17-5: move the TUI onto Forge's ratatui base"
generated:
  by: "codebuff/deepseek-v4.1-flash"
  at: "2026-12-15T18:00:00Z"
---
- **Status:** accepted
- **Date:** 2026-12-15
- **Deciders:** project maintainers
- **Supersedes:** ADR 0016 §Context and §Consequences for the TUI's hand-drawn shell
- **Relates to:** ADR 0009, ADR 0016, ADR 0017, gpui-forge#156, acpilot#332, acpilot#435, acpilot#436, acpilot#437, acpilot#449

## Context

ADR 0016 gave Forge the shell mechanisms and acpilot the semantics. It kept the
TUI shell hand-drawn on ratatui. It said the ratatui base was a scaffold. It
named seven gaps: control flow, layout constraints, mouse input, overlays,
theme resolution, a `render()` method and ratatui 0.30.

The pinned gpui-forge 1.1.2 rev `6e73c7a` closes those gaps in the ratatui base.
The `base-ratatui` feature draws documents into a ratatui 0.30 frame. It supports
`if`/`for`/`match`, `fixed`/`min`/`max`/`flex` constraints, `on_mouse` hit
testing, `{$theme.*}` colours from `HostMsg::Theme`, popup overlays and a
`ForgeLibrary::render` hook that receives `&mut Frame`. `base-ratatui` and
`base-gpui-kit` are mutually exclusive in one build. acpilot already pins
ratatui 0.30, so the versions match.

gpui-forge issue #156 tracks remaining ratatui-base gaps.

## Decision

### 1. The TUI moves onto a Forge document with `base: ratatui`

The shell chrome is a Forge document. A host in `acpilot-tui` registers the
acpilot library and renders the document into the client's ratatui frame.
`App` stays the state machine. It owns focus, modes, selection, copy mode, the
keymap contexts and the requests. The host writes the renderable subset of the
state into Forge state each frame.

### 2. Custom panes draw through `ForgeLibrary::render`

The editor pane, terminal grid, transcript rows, file tree and diff review stay
in Rust. The ratatui library implements them through `ForgeLibrary::render`.
The GPUI library keeps its own arms for the desktop window. Both renderers read
the same domain types and folding rules from `acpilot-widgets`.

### 3. The hand-drawn shell stays until the document matches it

The migration is P17-5 (#449). The hand-drawn shell remains the fallback until
the Forge document draws the same screen. `TestBackend` snapshots, the 200×60
frame budget and `cargo xtask showcase` guard the move. The old drawing goes
only after the snapshot comparison matches.

### 4. The pin rule still applies

Both renderers use the same gpui-forge rev. The `base-ratatui` feature adds
ratatui 0.30 and no GPUI stack. The `skamansam` allow-list in `deny.toml` stays.

## Consequences

- The TUI and the desktop window share one document vocabulary and one domain
  layer. A pane edit does not drift between two hand-written shells.
- `acpilot-tui` gains a Forge runtime dependency behind its feature. The default
  workspace gate still compiles no graphics stack.
- A ratatui-base gap goes to gpui-forge#156 before it blocks a pane.
- ADR 0016 keeps its record for the semantics split. Its TUI-stays-hand-drawn
  constraint no longer binds.

## Alternatives considered

- **Keep the TUI hand-drawn.** Rejected: the ratatui base carries the mechanisms,
  and two hand-written shells drift when a pane changes in one of them.
- **Move only the chrome and keep every pane out of the document.** Rejected:
  the `ForgeLibrary::render` hook is the contract an acpilot pane needs.
- **Wait for the desktop window's Forge move.** Rejected: the ratatui base does
  not need the GPUI pin move. It works at the current pin.
