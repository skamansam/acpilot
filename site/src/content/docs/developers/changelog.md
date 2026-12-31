---
type: "Change Record"
title: "Bundle history"
description: "What changed in this bundle, newest date first, and which document each copy came from."
tags: [history, changelog]
generated:
  by: "codebuff/deepseek-v4.1-flash"
  at: "2026-12-23T00:00:00Z"
---

A concept's `generated.at` says when its meaning last changed. This page says which
concepts changed together, and which document a copy came from.

## 2026-12-31

- **Changed** the Forge pin to the gpui-forge release tag `v1.10.0`. The
  workspace now uses a `tag` git spec instead of a commit hash. `deny.toml`
  requires a tag spec for git dependencies.
- **Changed** the TUI overlay cards to native Forge layers. About, TransportLog,
  AgentPin, AgentPicker, SkillPicker, TerminalPicker, KeyHints, Palette,
  Snippets, Grep, Held, Permission, Review, FirstRun and Toast leave the
  `acpilot-tui` catalog. `ui::Card` supplies the rect, title, border, lines and
  caret to both the hand-drawn and Forge paths. The parity tests compare each
  native card against the hand-drawn frame.
- **Changed** the TUI document and architecture note for Forge 1.10.0 and the
  smaller custom element catalog.

## 2026-12-27

- **Added** the three transport choices to every client (P19-7): Retry, Keep
  editing offline and Inspect logs. Retry tests the worst stalled host through
  `POST /v1/hosts/{id}/test`. Keep editing offline keeps the workspace open and
  names the outbox. Inspect logs shows the daemon log through `GET /v1/logs`.
  The TUI uses a Transport menu, the desktop puts the choices in the header and
  palette, and the browser opens them from the badge. The browser badge now
  polls every 3 s.
- **Changed** `deny.toml` to ignore RUSTSEC-2026-0724 for `zbus` 5.19.0.
  `keyring` 4.2.0 keeps `zbus` 5, and no safe upgrade exists yet.
- **Added** `measurements/resilient-transport.md` for P19-8. It gathers the
  shipped numbers for stall detection, typing latency, dropped bytes and
  recovery time from a named machine.
- **Changed** the resilient transport design note to cite that measurement at
  its 3 s and 45 s thresholds. It now marks both thresholds as proposed.
- **Added** "The transport badge" to the hosts page. It names the four states
  and says what to do for each. The three client choices remain undrawn (P19-7).

## 2026-12-24

- **Changed** Linux builds to link with `mold` through `scripts/mold-linker.sh`
  when the machine has it, with a fallback to `cc`. Development and test builds
  now keep line tables only for smaller debug artifacts and faster links.
- **Changed** the TUI language badge (LSB) from the tab strip to the right end of
  the status line. A click opens a language-server picker for the open file's
  language. `Enter` selects an installed server or downloads a missing one from
  the signed catalog and then selects it. The daemon gains
  `GET /v1/lsp/catalog`, `POST /v1/lsp/install` and
  `POST /v1/lsp/servers/{language}/select`, and shares
  `acpilot-lsp::install` with the CLI.
- **Changed** the language-server trust card and the new language-server picker
  to native Forge `Clear`, `Block` and `Text` layers. `LspPin` leaves the
  `acpilot-tui` catalog.
- **Added** preview editor tabs for the file manager and source control
  panels. A single click opens a view-only preview tab whose name is italic.
  Single clicks reuse one preview tab. The first edit, a double click on the
  file or tab, or `Ctrl-Enter` promotes the preview to a normal tab. Every tab
  has a close button, and `Ctrl-W` closes the active tab.

## 2026-12-23

- **Changed** the TUI source-control view into a docked panel like the file
  manager. It lists changed files by file name, with a nested tree view and a
  flat view. A button at the top or `t` switches the views. A click or `Enter`
  opens the diff in a new editor tab and leaves the panel open.
- **Changed** the Forge pin to gpui-forge 1.8.0 at `1bd4559`. The TUI build
  enables only the `base-ratatui` and `ratatui-diff` features. AGPL and
  source-available widgets stay out of the graph.
- **Added** changed-file diff tabs. The git panel lists the changed paths. A
  click or `Enter` opens the chosen file in an editor tab with the native Forge
  `Diff` viewer. A button and `m` switch between split and unified view.
- **Changed** the Rust toolchain and MSRV to 1.99. `ratatui-diff` 0.1.0, compiled
  by Forge's `ratatui-diff` feature, requires Rust 1.98. The workspace floor is
  therefore 1.99.

## 2026-12-20

- **Changed** the TUI Forge document to draw the status line, the stats bar and
  the tab strip with native `HStack` and `Text` elements. Those three elements
  leave the `acpilot-tui` catalog. The document reads `$status.spans`,
  `$stats.spans` and `$tab_strip.spans` state.
- **Recorded** the widgets the pinned Forge ratatui base does not have. The
  architecture note lists the rich paragraph, square block border, styled list
  row, terminal grid, editor buffer and diff view needs. The remaining pane and
  overlay elements stay in the `acpilot-tui` catalog.

## 2026-12-19

- **Changed** the TUI Forge document to draw the menu bar and open menu with
  native ratatui-base elements. The `Menubar` and `MenuList` elements leave the
  `acpilot-tui` catalog. The document reads `$menubar.spans` and `$menu` state,
  and its root control block gives each overlay layer the full frame. The open
  menu card now uses rounded borders in both shells.

## 2026-12-18

- **Changed** the Forge pin to gpui-forge 1.1.9 at `266892f`. That release
  resolves a state binding in a style number. The TUI document now reads the
  dynamic column widths from `$layout` state.
- **Changed** the TUI document to own its panes and tab strip. The body names
  `Files`, `Outline`, `References`, `ProjectMap`, `Agents`, `TabStrip`, `Editor`
  and `Terminal` elements. The old `PaneFrame` element is gone.
- **Changed** the TUI default to the Forge document. The `forge` feature is on by
  default, and `--no-default-features` keeps the hand-drawn fallback. The TUI
  page and architecture note describe the change.
- **Changed** `measurements/tui-shell.md` to record the 1.1.9 Forge frame budget.
  Mean was 0.544 ms, p95 0.738 ms and worst 0.961 ms at 200×60.
- **Changed** `deny.toml` for Forge's ratatui widgets. The file adds per-crate
  licence exceptions for `tui-globe` and `libfuzzer-sys`, clarifies
  `ratatui-markdown` under Apache-2.0, and ignores the unmaintained `paste`
  advisory. README §14 carries the SySL notice.

## 2026-12-16

- **Added** the TUI Forge host behind `acpilot-tui`'s `forge` feature (P17-5, ADR
  0018). `acpilot.tui.forge.yaml` composes the shell and overlay order on the
  ratatui base. `ForgeHost` and `TuiLibrary` render it, and the parity tests hold
  the Forge frame to the hand-drawn frame. The workspace aligns tree-sitter and
  tree-sitter-highlight at 0.26 so `ratatui-code-editor` can link. The new
  concept `architecture/tui-on-forge-document.md` records the shape.
- **Changed** the frame budget and the showcase to cover the Forge path. The
  frame example takes `--forge`, and CI's frame-budget job runs both shells.
  `acpilot-showcase` has a `forge` feature whose drift test captures all seven
  screens through `ForgeHost`. `cargo xtask forge-check` runs the showcase test.
- **Changed** `measurements/tui-shell.md` to record the Forge frame budget:
  mean 0.483 ms, p95 0.695 ms and worst 1.016 ms at 200×60. The architecture note
  also records that upstream main has the same literal `style_num` rule, so the
  pane and tab move waits on gpui-forge issue #156.

## 2026-12-15

- **Added** ADR 0018: Forge's ratatui base hosts the TUI. gpui-forge 1.1.2 at
  the pinned rev closes the seven gaps ADR 0016 listed. The TUI moves to a
  Forge document on the `base: ratatui` renderer (P17-5, issue #449). The ADR
  supersedes ADR 0016's TUI-stays-hand-drawn constraint.

- **Added** hover and completion routes (P19-4). `POST /v1/files/hover` and
  `POST /v1/files/completion` ask a language server at the caret. A newer request
  for the same document cancels the request in flight. `reference/api.md` and
  `measurements/terminal-coalescing.md` describe the change.

- **Added** terminal output coalescing (P19-4). The daemon and helper merge reads
  into frames at most once per 20 ms and at most 64 KiB. Queues hold at most 1 MiB
  and drop the oldest chunks. A `frame` notice now carries an optional `skipped`
  count for dropped bytes. `measurements/terminal-coalescing.md` holds the 100 MB
  numbers, and `reference/api.md` describes the field. LSP sessions skip an
  unchanged `didChange` and send `$/cancelRequest` when a request times out.

- **Added** the terminal adoption guide. `guides/forge-terminal.md` maps what
  `forge-term` and `forge-term-pty` replace in `acpilot-agent`, `acpilot-tui`,
  `acpilotd` and `acpilot-gui`, after the pin moves. The note moved out of
  `docs/notes/`, which stays historical.

- **Added** the transport heartbeat (P19-2). The daemon pings every live helper
  every 500 ms while idle. A stopped host is `degraded` within 1.5 s. A continued
  one is `connected` again on its next ping.
  `measurements/transport-heartbeat.md` holds the numbers, and `reference/api.md`
  and the design page describe the two detection paths.

## 2026-12-14

- **Recorded** the terminal route upstream added. `forge-term-pty` and
  `forge_term::view::TermHost` are newer than the pin, so a gui pane that wants them
  needs a pin bump and the gpui move first. The design page and `TERMINAL.md` say so.

- **Recorded** why the window cannot load the document yet. The window builds on
  `gpui` 0.2.2, and `gpui-kit` 0.8.1 draws on the crate `gpui-pre` 0.3.10, so a
  `ForgeView` cannot be an element in this window. ADR 0016 §5 already asked for the
  version move first. The note is in the design page and in `TERMINAL.md`.

## 2026-12-13

- **Added** the design note for the window's move onto `ForgeView`. It names the parts
  of the shell that still have no catalog element, and the order that keeps the window
  working at each step.
- **Changed** the acpilot catalog for the rest of the shell. `Header`, `Footer`,
  `About` and `Composer` declare the title strip, the footer, the build facts and the
  commit message. `AcpilotLibrary` now draws `Profiles`, `Palette`, `Source` and
  `Stats` instead of the placeholder.
- **Added** the desktop document at `crates/acpilot-gui/acpilot.forge.yaml`. It names
  the transcript and `forge.Preview#term` in stream mode, and `terminal::frame_value`
  writes the slot that pane paints from.
- **Changed** the acpilot catalog. `Profiles`, `Palette`, `Source` and `Stats` declare
  the props and events the desktop shell draws. `crates/acpilot-widgets/tests/forge_catalog.rs`
  pins them through Forge's own parser.

## 2026-12-12

- **Added** ADR 0017: Forge 1.1.2 carries Apache-2.0 on every crate, so the pin is
  a `rev` and the `skamansam` git org joins the allow-list. Forge's own schema types
  now parse the catalog, and `acpilot-widgets`' `forge` feature carries the
  `ForgeLibrary` that draws `acpilot.Transcript`. CI's new `forge` job runs
  `cargo xtask forge-check`.

- **Changed** `reference/api.md` for the resumable terminal attach (P19-5). The
  attach takes `?since=`, `attached` names the sequence the replay accounts for, and
  a `frame` notice names each live chunk.
- **Added** ADR 0016, which records the UI foundation review's answer: Forge owns
  the shell's mechanisms and acpilot owns the semantics a document renders. The
  existing pin rule in ADR 0009 still applies to the window's move.
- **Added** `acpilot-widgets`: the transcript row fold (P17-2) and the terminal
  attach relay with its duplicate and gap rules (P17-3). It also carries the live
  theme bridge from `AppliedTheme` to Forge colour keys (P17-4). Its catalog is at
  `catalogs/acpilot-widgets.catalog.yaml`.

## 2026-12-10

- **Changed** `TODO.md` for P19-3. A refused save now opens a diff card in the TUI and
  in the web editor. Both cards offer to discard the held text and to write the merge
  the daemon worked out. The outbox also queues per buffer, so two windows on one file
  keep two texts. `base_text` joined the queue request, and `merged` joined the
  conflict answer.

## 2026-12-09

- **Added** `measurements/transport.md`: the stall detection and recovery numbers,
  measured on 2026-12-09, and what they do not support.
- **Changed** `architecture/resilient-transport.md` to name that measurement and to
  say that the shipped detector uses the call budget, not a 3 s pong.
- **Recorded** the edit outbox (P19-3), the TUI transport badge (P19-7, one of three
  surfaces) and the measurement (P19-8) in `TODO.md`.

## 2026-12-08

- **Added** `architecture/`, five concepts, and a section in the root index that
  lists them: `goal-assessment`, `formation`, `project-identity`, `agent-hangar`
  and `resilient-transport`. All five are `draft` and none claims a verification.
- **Added** tickets for what the assessment found missing: P13-8 and P13-9 in the chat
  phase.
- **Added** a project identity phase (P18) and a resilient transport phase (P19).
- **Added** open decisions D27 to D30 in `TODO.md`.
- **Changed** `architecture/resilient-transport.md` and `architecture/goal-assessment.md`
  to record what shipped from issue #405 ahead of the phase. The four-state `transport`
  field on the host row, the helper's `ping`, the one-second liveness probe and the
  bounded remote-terminal queue are all in. `reference/api.md` documents the field.

## 2026-12-05

- **Added** `reference/api.md`, the working copy of `docs/api.md`. Every reference to
  that file now names this concept.
- **Rewrote** `workflow/branches-and-prs.md` as the full copy of `docs/git-howto.md`.
  The page was a summary before this change.
- **Marked** `docs/` historical with `docs/index.md`. The directory stays as the
  record each concept came from.
- **Created** the section: `orientation/`, `workflow/`, `releases/`, `reference/`,
  `reference/decisions/` and `reference/measurements/`.
