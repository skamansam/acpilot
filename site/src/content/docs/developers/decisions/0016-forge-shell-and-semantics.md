---
type: "Decision"
title: "ADR 0016: Forge builds the shell, acpilot keeps the semantics"
description: "ADR 0016: Forge builds the shell, acpilot keeps the semantics."
tags: [decisions, adr, forge]
sources:
  - id: history
    resource: "https://github.com/skamansam/acpilot/blob/main/docs/adr/0016-forge-shell-and-semantics.md"
    title: "The historical copy in docs/"
generated:
  by: "codebuff/deepseek-v4.1-flash"
  at: "2026-12-12T12:00:00Z"
---
- **Status:** accepted
- **Date:** 2026-12-12
- **Deciders:** project maintainers
- **Resolves:** P17-1 (#332, "UI foundation review")
- **Relates to:** ADR 0001, ADR 0009, gpui-forge#175, acpilot#435, acpilot#436, acpilot#437

## Context

The design phase's P0-3 chose gpui for the desktop window and `ratatui` for the
terminal. ADR 0009 pinned gpui at exactly 0.2.2. The project draws both surfaces
by hand today. That hand drawing is where they drift. The same pane exists twice,
and a theme or a key changes in one of them first.

The UI foundation review (#332) surveyed both trees. It did not find that Forge
can render everything. The finding was narrower. Forge owns the mechanisms a
native client needs. Those mechanisms are:

- a window per profile
- a keymap with modes
- batched state updates
- a list that virtualises row templates
- a terminal element
- a theme block
- a headless harness

acpilot owns the semantics those mechanisms render. Forge-side tickets #176 to #186 closed the mechanisms. The
remaining work is acpilot's domain layer. P17-2, P17-3 and P17-4 name that layer.

Two constraints from the review still bind. A gpui application cannot draw a
terminal, so the TUI stays on `ratatui`. The ratatui base is still a scaffold. It
ignores `if`/`for`/`match`. It draws no mouse path. It has no layout constraints
or z-order. It prints a placeholder for a namespaced element. The cockpit stays
hand-drawn until that base carries the same mechanisms.

## Decision

### 1. A document describes the shell, not the semantics

A Forge document owns the menu bar, the pane frame, the status line, the overlays
and the keymap bindings. The transcript body, the editor surface, the terminal
grid and the diff stay Rust. The domain elements ship as `acpilot-widgets` under
`use: acpilot: acpilot-widgets`. A document names `acpilot.Transcript` and
`acpilot.Terminal`. The crate supplies their props, events and folding rules.

### 2. The transcript folds into rows, keyed by the event that made them

One ACP turn is thousands of updates. The element draws one growing row per turn.
It draws one row per tool call, and that call's patches update the row in place.
It draws one row per plan. It draws a thought as one folded row. The event
sequence that created a row keys it, or the tool call's id does. A patch, a
replay and a scroll therefore address the same row.

### 3. A reattached terminal draws no hole

The relay draws a frame once, in sequence order. A frame at or behind its cursor
is a duplicate, and the relay drops it. A frame past the cursor is a gap. The
pane reattaches and names the sequence it resumed from. It does not feed an
escape sequence whose beginning is missing. The daemon-side cursor is P19-5's
work. The relay takes it from the attach notice when that work lands.

### 4. One theme source, pushed once per change

`AppliedTheme` decides every colour. `acpilot-widgets` maps its ten UI tokens
onto Forge's colour keys. A host receives the map when the resolved
theme changes, not on every frame. A theme file never goes into the Forge
document.

### 5. The pin rule in ADR 0009 still applies

The desktop window moves onto Forge later. At that point both repositories pin
the same gpui-forge release. The release is v1.0.7 today. It carries `gpui-pre`
0.3.10 through `gpui-kit` 0.8.1. The move records the reason here and re-runs the
P0-3 harness. A git `rev` is still the exception that needs a note.

## Consequences

- One crate, `acpilot-widgets`, carries the three P17 elements. The TUI and the
  window can fold a turn, dedupe a terminal frame and name a colour through the
  same code. The second implementation cannot drift.
- The workspace gate does not compile a graphics stack for these types. They hold
  data and rules. A host that draws them adds the renderer.
- The Forge dependency is not in the graph yet. The gpui-forge crates carry no
  licence field, so `cargo deny` cannot clear them. Upstream adds the field
  first. The renderer shim and the pin then land together, with ADR 0009's
  harness.
- The TUI cockpit stays hand-drawn. A Forge document may own its chrome only
  after the ratatui base implements seven things. Those are control flow,
  constraints, mouse input, overlays, theme resolution, a `render()` method and
  ratatui 0.30.
- A second row-model implementation would now be a defect. The window and the
  terminal fold their transcripts with the same function.

## Alternatives considered

- **Keep both clients hand-drawn.** Rejected: it is the state the review was
  asked to end, and every pane is paid for twice.
- **Let each client fold its own transcript.** Rejected: the folding rules belong
  to the product. A patch updates a row. A delta appends to one. Two copies
  disagree the first time somebody fixes one.
- **Draw one row per event.** Rejected: a turn's thousands of deltas scroll the
  answer off the screen. A tool patch would also renumber the list.
- **Copy the theme into the document.** Rejected: the document would then hold a
  second copy of a colour. The theme cascade can change that colour under it.
