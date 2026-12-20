---
type: "Design Note"
title: "The TUI on a Forge document"
description: "How the terminal UI renders its shell from a Forge document on the ratatui base."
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
  at: "2026-12-18T00:00:00Z"
---

ADR 0018 puts the TUI shell on Forge's ratatui base.[^adr0018] The host is
`acpilot-tui`'s default shell. The `forge` feature is on by default, and
`--no-default-features` keeps the hand-drawn fallback.[^cargo] ADR 0018 §3 holds
that fallback until the document draws the same screen. The parity tests now
match at every element, so the document is the default.

## What the document owns

`crates/acpilot-tui/acpilot.tui.forge.yaml` names the shell regions.[^document]
The root is a control block, so each child is a full-frame layer and later
layers draw over earlier ones. The first layer is a `VStack` with the menu bar,
the body columns, the status line and the stats bar. The menu bar is an `HStack`
of native `Text` runs from `$menubar.spans`, so the document defines it without
an `acpilot` element. The body is two `HStack` rows of pane elements. The left
and right columns name `acpilot.Files`, `acpilot.Outline`, `acpilot.References`,
`acpilot.ProjectMap` and `acpilot.Agents`. The centre names the native tab strip,
`acpilot.Editor` and `acpilot.Terminal`. The document reads the column widths
from the `$layout` state bindings. gpui-forge 1.1.9 resolves a binding in a
style number, so the widths stay in the document.

The status line, the stats bar and the tab strip are native `HStack` rows of
`Text` runs. They read `$status.spans`, `$stats.spans` and `$tab_strip.spans`.
The `Status`, `Stats` and `TabStrip` elements leave the `acpilot-tui` catalog.

The next two layers draw the open menu when `$menu.open` is true. A native
`Clear` clears the card, then a native `Block` draws the border and title around
a `for` list of native `HStack` rows. Spacer stacks place the card at `$menu.x`
and `$menu.y` with `$menu.width` and `$menu.height`. The rows read `$menu.rows`,
so the menu bar and the open menu are both native ratatui-base widgets.

The remaining overlays follow in draw order, each behind an `if:` condition. The
order is the panel cards and the pickers. Then come the palette, the source and
review cards, the permission card and the review. The composer, the lab, the
first-run note and the toast follow.

The catalog declares each `acpilot.*` element the document names.[^catalog] The
document imports the library as `acpilot: acpilot-tui`.

## What the host does

`ForgeHost` owns the `App`, the `ForgeView` and the viewports of the last
frame.[^host] Each frame writes Forge state. That state holds the pane plan,
the menu bar runs, the open menu card and the open-overlay flags.
`ui::body_plan` chooses the column widths and the active panes.
`ui::menubar_spans` gives the bar's runs. `ui::menu_card` gives the open card's
geometry and rows. The hand-drawn shell and the projection both call those
functions. The two therefore cannot drift apart. The `if:` and `width:`
bindings in the document read that state.

`TuiLibrary` implements `ForgeLibrary` for the `acpilot` alias. Its `render`
method dispatches each remaining custom element name into
`ui::draw_forge_element`.[^ui] The dispatch calls the drawing functions the
hand-drawn shell uses. The two paths therefore share one implementation for every
pane. The entry point in `acpilot-tui` picks `ForgeHost` by default. With
`--no-default-features` it picks `ui::draw`.

The event loop holds the `App` in an `Rc<RefCell<App>>`, so the host and the loop
can share it without borrowing the app across a draw.

## Widgets the Forge base does not have

The pinned ratatui base has no rich paragraph. `Text` takes one string in one
style. A multi-span line must be an `HStack` of `Text` runs, and that works only
on one row. The remaining panes and overlays need these widgets:

- a paragraph with styled spans, wrapping with `trim: false` and a scroll offset
- a block with square borders and a styled title (Forge `Block` always uses
  rounded borders)
- a list with multi-span styled rows, a styled selection row and a scrolled
  window
- a terminal grid with per-cell styles, cursor, copy selection and scrollback
- an editor buffer with a gutter, git and diagnostic markers, syntax runs and
  selection
- a diff or hunk view with line backgrounds and a chosen hunk
- cursor placement for the editor and prompt fields

`acpilot.Files`, `acpilot.Outline`, `acpilot.References`, `acpilot.ProjectMap`,
`acpilot.Agents`, `acpilot.Editor`, `acpilot.Terminal`, `acpilot.About`,
`acpilot.AgentPin`, `acpilot.AgentPicker`, `acpilot.SkillPicker`, `acpilot.LspPin`,
`acpilot.TerminalPicker`, `acpilot.KeyHints`, `acpilot.Palette`,
`acpilot.Snippets`, `acpilot.Grep`, `acpilot.SourceControl`, `acpilot.Held`,
`acpilot.Permission`, `acpilot.Review`, `acpilot.CommitComposer`, `acpilot.Lab`,
`acpilot.FirstRun` and `acpilot.Toast` remain in the `acpilot-tui` catalog for
that reason.

## Overlays in the pinned runtime

The pinned ratatui base has no stacking container inside a `VStack`. A `VStack`
splits its area into non-overlapping chunks. The root control block works
around that: each child becomes a root, and each root gets the full frame
area. Document order therefore fixes z-order. The shell is the first
root, the menu card's `Clear` and `Block` are the next roots, and the other
overlays follow.

## The tree-sitter alignment

The ratatui base pulls `ratatui-code-editor`, which requires `tree-sitter ~0.26`.
`acpilot-text` used `tree-sitter 0.27`. Both crates link the native `tree-sitter`
library, so one build cannot hold both versions. The workspace now pins
`tree-sitter` and `tree-sitter-highlight` at 0.26. The only source change is the
`QueryMatch` capture access in `acpilot-text`, from the 0.27 method to the 0.26
field.

## What the tests prove

`crates/acpilot-tui/tests/forge_document.rs` validates the document against the
ratatui base and the `acpilot-tui` catalog.[^tests] It also validates the native
menu, status, stats, tab strip and overlay elements. It renders the
seeded world through `ForgeHost` and through `ui::draw` into `TestBackend`
buffers. The test asserts the two buffers match cell for cell, styles included.
It repeats the comparison with an open menu, with the command palette open and
with the key-hints overlay open. It also compares several window sizes, moved
panels, resized columns and an empty editor.

`cargo xtask forge-check` runs these tests and the TUI lint with the `forge`
feature. The default TUI build now includes the ratatui base. That base adds no
GPUI stack. CI's `forge` job still runs the explicit feature path.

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

## The hand-drawn fallback

The hand-drawn `ui::draw` path stays for parity tests, the showcase and a build
with `--no-default-features`. It no longer draws the default shell. Both paths
call the same shared menu and pane functions, so a drawing change lands in one
place.
