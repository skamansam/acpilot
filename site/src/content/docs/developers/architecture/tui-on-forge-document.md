---
type: "Design Note"
title: "The TUI on a Forge document"
description: "How the terminal UI renders its shell from a Forge document on the ratatui base, behind the forge feature."
tags: [architecture, forge, tui]
status: draft
sources:
  - id: adr0018
    resource: "https://github.com/skamansam/acpilot/blob/main/site/src/content/docs/developers/decisions/0018-forge-ratatui-base-hosts-the-tui.md"
    title: "ADR 0018: Forge's ratatui base hosts the TUI"
  - id: document
    resource: "https://github.com/skamansam/acpilot/blob/main/crates/acpilot-tui/acpilot.tui.forge.yaml"
    title: "acpilot.tui.forge.yaml: the TUI shell document"
  - id: catalog
    resource: "https://github.com/skamansam/acpilot/blob/main/crates/acpilot-tui/catalogs/acpilot-tui.catalog.yaml"
    title: "The acpilot-tui element catalog"
  - id: host
    resource: "https://github.com/skamansam/acpilot/blob/main/crates/acpilot-tui/src/forge.rs"
    title: "The ForgeHost and TuiLibrary"
  - id: ui
    resource: "https://github.com/skamansam/acpilot/blob/main/crates/acpilot-tui/src/ui.rs"
    title: "draw_forge_element: the element drawing dispatch"
  - id: tests
    resource: "https://github.com/skamansam/acpilot/blob/main/crates/acpilot-tui/tests/forge_document.rs"
    title: "The Forge document and parity tests"
  - id: cargo
    resource: "https://github.com/skamansam/acpilot/blob/main/crates/acpilot-tui/Cargo.toml"
    title: "acpilot-tui's forge feature and its ratatui-base dependency"
  - id: frame
    resource: "https://github.com/skamansam/acpilot/blob/main/crates/acpilot-tui/examples/frame.rs"
    title: "the frame budget example and its --forge path"
  - id: showcase
    resource: "https://github.com/skamansam/acpilot/blob/main/crates/acpilot-showcase/src/lib.rs"
    title: "the showcase capture and its forge feature"
  - id: measurement
    resource: "https://github.com/skamansam/acpilot/blob/main/site/src/content/docs/developers/measurements/tui-shell.md"
    title: "measurements/tui-shell.md: the TUI shell and its frame budget"
generated:
  by: "codebuff/deepseek-v4.1-flash"
  at: "2026-12-16T00:00:00Z"
---

ADR 0018 puts the TUI shell on Forge's ratatui base.[^adr0018] The host lives
behind `acpilot-tui`'s `forge` feature.[^cargo] The default build keeps the
hand-drawn shell. ADR 0018 §3 holds that fallback until the document draws the
same screen.

## What the document owns

`crates/acpilot-tui/acpilot.tui.forge.yaml` names the shell regions.[^document]
It gives their order: the menu bar, the pane frame, the status line and the
stats bar. It then lists the overlays in draw order. Each overlay sits behind an
`if:` condition. The order is the menu list, the panel cards and the pickers.
Then come the palette, the source and review cards, the permission card and the
review. The composer, the lab, the first-run note and the toast follow.

The catalog declares each `acpilot.*` element the document names.[^catalog] The
document imports the library as `acpilot: acpilot-tui`.

## What the host does

`ForgeHost` owns the `App`, the `ForgeView` and the viewports of the last
frame.[^host] Each frame writes the open-overlay flags into Forge state. The
`if:` conditions in the document read those flags.

`TuiLibrary` implements `ForgeLibrary` for the `acpilot` alias. Its `render`
method dispatches each element name into `ui::draw_forge_element`.[^ui] The
dispatch calls the drawing functions the hand-drawn shell uses. The two paths
therefore share one implementation for every pane. The entry point in
`acpilot-tui` picks `ForgeHost` when `forge` is on. It picks `ui::draw` when
`forge` is off.

The event loop holds the `App` in an `Rc<RefCell<App>>`, so the host and the loop
can share it without borrowing the app across a draw.

## Overlays in the pinned runtime

The pinned ratatui base has no stacking container. A `VStack` splits its area
into non-overlapping chunks. Each overlay element therefore carries
`height: 0`, takes no rows, and draws over the body of the frame. The document
still fixes their order.

## The tree-sitter alignment

The ratatui base pulls `ratatui-code-editor`, which requires `tree-sitter ~0.26`.
`acpilot-text` used `tree-sitter 0.27`. Both crates link the native `tree-sitter`
library, so one build cannot hold both versions. The workspace now pins
`tree-sitter` and `tree-sitter-highlight` at 0.26. The only source change is the
`QueryMatch` capture access in `acpilot-text`, from the 0.27 method to the 0.26
field.

## What the tests prove

`crates/acpilot-tui/tests/forge_document.rs` validates the document against the
ratatui base and the `acpilot-tui` catalog.[^tests] It also validates the
element order and the overlay conditions. It renders the seeded world through `ForgeHost` and
through `ui::draw` into `TestBackend` buffers. The test asserts the two buffers
match cell for cell, styles included. It repeats the comparison with the command
palette open and with the key-hints overlay open.

`cargo xtask forge-check` runs these tests and the TUI lint with the `forge`
feature. The workspace gate still compiles no Forge runtime.

## Frame budget and showcase

`crates/acpilot-tui/examples/frame.rs` takes `--forge` with the `forge` feature.[^frame]
It draws the demo world through `ForgeHost`, measures each frame, and holds the
result to the same 16.7 ms budget. CI's `frame-budget` job runs both paths at
200×60. `measurements/tui-shell.md` records the measured Forge numbers.[^measurement]

`acpilot-showcase` has a `forge` feature. With it, the capture paints each of
the seven scenes through `ForgeHost`.[^showcase] Its drift test compares that
output with the committed `site/src/data/screens.json`. The captured JSON
matches the hand-drawn capture. `cargo xtask forge-check` runs the showcase
test.

## What remains open

The migration is not complete. The pane frame still draws all panes inside one
element. The tab strip and the per-pane elements stay inside that drawing. The
pinned Forge runtime does not resolve a `$state` binding in a style number, so
dynamic pane widths stay in Rust for now. Upstream `main` at `439f2017` has the
same `style_num` rule, so a pin bump alone does not unlock the move. The gap
belongs on gpui-forge issue #156. The Forge path becomes the default after the
document owns those elements.
