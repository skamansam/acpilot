---
type: "Design Note"
title: "The window on ForgeView: the root swap, and the gaps"
description: "What moves the desktop window from its hand-written Shell onto a Forge document. The four pane elements the catalog gained, and the parts that still have none."
tags: [architecture, forge, desktop, plan]
status: draft
sources:
  - id: adr0016
    resource: "https://github.com/skamansam/acpilot/blob/main/site/src/content/docs/developers/decisions/0016-forge-shell-and-semantics.md"
    title: "ADR 0016: Forge owns the shell, acpilot owns the semantics"
  - id: adr0017
    resource: "https://github.com/skamansam/acpilot/blob/main/site/src/content/docs/developers/decisions/0017-forge-pin-and-catalog.md"
    title: "ADR 0017: the Forge pin, and what the shim waits for"
  - id: catalog
    resource: "https://github.com/skamansam/acpilot/blob/main/crates/acpilot-widgets/catalogs/acpilot-widgets.catalog.yaml"
    title: "The acpilot-widgets catalog"
  - id: library
    resource: "https://github.com/skamansam/acpilot/blob/main/crates/acpilot-widgets/src/forge_library.rs"
    title: "AcpilotLibrary: the alias, the catalog and the elements it draws"
  - id: gpuikit
    resource: "https://crates.io/crates/gpui-kit/0.8.1"
    title: "gpui-kit 0.8.1: its `gpui` is the package `gpui-pre` 0.3.10"
  - id: guimanifest
    resource: "https://github.com/skamansam/acpilot/blob/main/crates/acpilot-gui/Cargo.toml"
    title: "The window's manifest: `gpui = \"=0.2.2\"`"
  - id: shell
    resource: "https://github.com/skamansam/acpilot/blob/main/crates/acpilot-gui/src/app.rs"
    title: "The desktop shell: the panes, the overlays and the key handlers"
  - id: launch
    resource: "https://github.com/skamansam/acpilot/blob/main/crates/acpilot-gui/src/main.rs"
    title: "The acpilot-gui entry point and its four fan-out polls"
  - id: todo
    resource: "https://github.com/skamansam/acpilot/blob/main/TODO.md"
    title: "The plan text, phase P17 and the UI foundation review"
  - id: issue194
    resource: "https://github.com/skamansam/gpui-forge/issues/194"
    title: "gpui-forge#194: expose the terminal emulator"
generated:
  by: "codebuff/deepseek-v4.1-flash"
  at: "2026-12-13T00:00:00Z"
---

The desktop window opens on `Shell`, a gpui view this repository wrote by hand[^shell].
ADR 0016 gives Forge the mechanisms, and acpilot owns the semantics a document
renders[^adr0016]. ADR 0017 pins Forge's schema crate and puts the renderer behind the
`forge` feature[^adr0017]. The work sits in phase P17 of the plan text[^todo]. The move
is one root change. It is not one change, because the shell draws more than the catalog
offered.

This page is the plan for that swap. It also lists what the catalog still cannot say,
and what of the shell still waits on a host.

## The blocker the compiler found

The window cannot host a `ForgeView` at the current pins. The window builds on
`gpui = "=0.2.2"`[^guimanifest]. `gpui-kit` 0.8.1 draws with the crate `gpui-pre`
0.3.10, which is a second crate named `gpui`[^gpuikit]. Each has its own `App`,
`Context` and `Entity`. A view from one cannot be an element in the other, and the
compiler refuses the first `cx.update` on a `ForgeView`.

ADR 0016 §5 anticipated this: the window changes gpui versions when it changes
roots[^adr0016]. That move is the real first step, and it needs its own ticket. It
touches every file of `app.rs` and re-runs the P0-3 harness.

These parts work until then. The tests cover the catalog, the arms behind the `forge`
feature, the frame writer, the desktop document and its parser. The terminal worker
that feeds the pane needs a window to feed, so it waits with the root.

## What the swap changes

Three things, in one order.

1. A document. `crates/acpilot-gui/acpilot.forge.yaml` names `acpilot.Transcript` and
   `forge.Preview#term`. The catalog declares the four shell parts. The document does
   not place them yet.
2. A library registration. `ForgeView::register_library(AcpilotLibrary)` makes the
   `acpilot.*` elements drawable.
3. A root. `app::open_window` builds `cx.new(|cx| Shell::new(profiles, theme, cx))`
   today.[^launch] It builds a `ForgeView` over the document instead, and the returned
   entity type changes with it.

The third is the smallest edit and the largest consequence. `crates/acpilot-gui/src/main.rs`
keeps `Arc<Mutex<Vec<Entity<Shell>>>>`. On four polls, it calls a setter on every
window: `set_theme`, `set_stats`, `set_transport` and `apply_git`.[^launch] Each of
those becomes a write to the document state, through `update_state` or
`update_state_batch`.

## What the catalog covers now

`acpilot-widgets` declares ten elements.[^catalog] Two came with the shim, four with
the pane work, and four close the shell.

| Element | What it draws | The state behind it |
| --- | --- | --- |
| `Transcript` | One ACP turn as rows | `{rows: [...]}`, read by row key |
| `Terminal` | A PTY pane | a `forge.Preview` pane's frame slot |
| `Profiles` | The profile sidebar | `{name, detail}` per row, and the selected row |
| `Palette` | The query line and its matches | `{label, detail, command}` per match |
| `Source` | The changed paths and their diff | `{path, status}` per path, `{text, heading, hunk}` per line |
| `Stats` | The integration bar | `{id, marker, label, …}` per segment |
| `Header` | The title strip and the transport word | one word: `connected` to `reconnecting` |
| `Footer` | The profile path and the key hints | three strings |
| `About` | The four build facts | `{label, value}` per row |
| `Composer` | The commit message and its state | `text`, `session`, `state`, `staged` |

Five elements draw today: `Transcript`, `Profiles`, `Palette`, `Source` and `Stats`.[^library]
The four shell parts come before their arms on purpose. The compiler refuses a
document that names a prop the catalog lacks. Write the vocabulary first, then the
arm.

`crates/acpilot-widgets/tests/forge_catalog.rs` reads the file through
`forge_spec::catalog::from_yaml` and pins each pane's props, their types and its
events. The same test holds two decisions that a later edit could undo. Every list a
pane draws from state takes a binding, because one state object repaints every pane.
The palette's `choose` payload is the command, not the row, because a filter reorders
rows and the command must not move with them.

## What still has no catalog element

The menu bar, and one rule.

| Part of the shell | What it draws | Why a gpui-kit element is not enough |
| --- | --- | --- |
| The menu bar | About, the palette and quit | gpui 0.2.2 draws a menu bar on macOS only, and a document is not a menu[^shell] |

The overlay order is not an element. The shell draws one panel at a time: composer,
else source, else About, else the palette's empty line. The document has to state that
order, or two panels draw at once.

The catalog now declares `Header`, `Footer`, `About` and `Composer`. Their arms are in
the order of work below.

The terminal is not a catalog gap either. The catalog declares `acpilot.Terminal`, and
a `forge.Preview` pane in stream mode draws a terminal from state today. The emulator
accessor that gpui-forge#194 asks for serves only an arm that owns the grid itself.
Upstream now also ships `forge-term-pty` and `forge_term::view::TermHost`, which a
pane can use after a pin bump. `crates/acpilot-widgets/TERMINAL.md` records the three
routes.[^issue194]

## The order of work

Each step leaves the window working. That is the constraint, not a preference: the
desktop ships today, and `cargo xtask gui-check` gates it.

1. **Declare the panes.** Done. Four elements, six tests.
2. **Draw the panes.** Done. One arm in `AcpilotLibrary::render` each, built from the
   props, so a document stops painting the placeholder.
3. **Declare and draw the four shell parts.** The catalog declares `Header`, `Footer`,
   `About` and `Composer`. Their arms are next, and the overlay order becomes a rule
   the shim enforces.
4. **The terminal pane.** The frame writer and the desktop document are in. The host
   writes `preview.panes.term.frame` from its relay. It waits on the gpui move above.
5. **One state object.** The shell's fields move into the document state. `Shell` keeps
   its behaviour and writes paths, and the four polls in `main.rs` write batches. The
   daemon's answers do not change.
6. **One keymap.** `keymap::DEFAULT` and its four `Context` names become the source for
   the document's contexts, so a key is not bound twice. `Shell` stops folding
   `KeyDownEvent` itself, or the palette keeps its own text entry.
7. **The theme.** `widgets::theme::Bridge` reports a `ForgeTheme` on change. `GuiTheme`
   stays the window's colours until the document owns them, then it goes.
8. **Swap the root.** This step needs the window on `gpui-pre` 0.3.10 first. Then
   `open_window` builds a `ForgeView`, and `main.rs` holds
   `Entity<ForgeView>`. `Shell` stays reachable behind a flag for one release, so a
   regression has a way back that is not a revert.
9. **Delete the second drawing.** The hand-written panes go when the document draws
   them and a screenshot comparison of both roots in one state matches.

## What breaks, and what proves it

- **Text entry.** gpui 0.2.2 has no text input, and the palette folds key events by
  hand.[^shell] A document's `Input` inherits that, or the palette cannot be typed in.
  This is the first thing to prove, because it decides whether step 4 is possible.
- **Focus.** The shell focuses one node and sets one key context per frame. A Forge
  view owns focus for its own elements. Two focus owners draw two cursors.
- **The tests.** `crates/acpilot-gui`'s `drawn` suite drives `Shell` through gpui's
  headless harness. Those tests move to the document state, or they test a view the
  window no longer opens.
- **The gate.** `cargo xtask gui-check` runs the desktop lint, link and tests.
  `cargo xtask forge-check` lints and tests the `forge` feature. Both must pass at
  every step, and the second is the one that compiles the arms.
- **A screenshot.** No test says the two roots draw the same window. One screenshot of
  each, in the same state, is the evidence step 8 needs.

## What this plan does not decide

- Whether the web UI loads the same document. It could, and that is a second client on
  one contract, which is a different ticket.
- Whether we delete `Shell` after one release or keep it as a fallback. That is a
  release decision, and it needs a measurement of what the fallback costs.
- Which terminal route lands first: the preview card, or a small upstream change
  that paints the grid inline.

[^adr0016]: ADR 0016, "Forge owns the shell's mechanisms and acpilot owns the semantics a document renders."
[^adr0017]: ADR 0017, "the pin and the shim" — the `forge` feature and the `forge-check` job.
[^catalog]: `crates/acpilot-widgets/catalogs/acpilot-widgets.catalog.yaml`.
[^library]: `crates/acpilot-widgets/src/forge_library.rs`, `AcpilotLibrary::render`.
[^shell]: `crates/acpilot-gui/src/app.rs`.
[^launch]: `crates/acpilot-gui/src/main.rs`.
[^todo]: `TODO.md`, phase P17.
[^issue194]: gpui-forge#194, "expose the terminal emulator".
