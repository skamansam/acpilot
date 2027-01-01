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
  at: "2026-12-31T00:00:00Z"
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
and right columns name `acpilot.Files`, `acpilot.SourceControl`,
`acpilot.Outline`, `acpilot.References`, `acpilot.ProjectMap` and
`acpilot.Agents`. The centre names the native tab strip,
then `acpilot.Editor` or the active diff (`acpilot.DiffToolbar` with the native
`Diff`), and `acpilot.Terminal`. The document reads the column widths
from the `$layout` state bindings. gpui-forge 1.10.0 resolves a binding in a
style number, so the widths stay in the document.

The status line, the stats bar and the tab strip are native `HStack` rows of
`Text` runs. They read `$status.spans`, `$stats.spans` and `$tab_strip.spans`.
The status line ends with the language badge from `ui::lsb_runs`. The tabs no
longer carry the language detail. The `Status`, `Stats` and `TabStrip` elements
leave the `acpilot-tui` catalog.

The next two layers draw the open menu when `$menu.open` is true. A native
`Clear` clears the card, then a native `Block` draws the border and title around
a `for` list of native `HStack` rows. Spacer stacks place the card at `$menu.x`
and `$menu.y` with `$menu.width` and `$menu.height`. The rows read `$menu.rows`,
so the menu bar and the open menu are both native ratatui-base widgets.

The next four layers draw the language-server trust card and the language-server
picker when their flags are true. Each card has a native `Clear` layer and a
native `Block` layer with `Text` rows. `ui::lsp_pin_card` and
`ui::lsp_picker_card` give the hand-drawn shell and the Forge projection the same
geometry, title and rows.

The remaining overlays follow in draw order, each behind an `if:` condition. The
order is the panel cards and the other pickers. Then come the palette, the review
cards, the permission card and the review. The composer, the lab, the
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
functions. They also share `ui::lsp_pin_card` and `ui::lsp_picker_card` for the
language-server cards. The two therefore cannot drift apart. The `if:` and
`width:` bindings in the document read that state.

`TuiLibrary` implements `ForgeLibrary` for the `acpilot` alias. Its `render`
method dispatches each remaining custom element name into
`ui::draw_forge_element`.[^ui] The dispatch calls the drawing functions the
hand-drawn shell uses. The two paths therefore share one implementation for every
pane. The entry point in `acpilot-tui` picks `ForgeHost` by default. With
`--no-default-features` it picks `ui::draw`.

The event loop holds the `App` in an `Rc<RefCell<App>>`, so the host and the loop
can share it without borrowing the app across a draw.

## Widgets the Forge base does not have

The document first ran on gpui-forge 1.1.9. That release had no rich paragraph,
no square border, no styled list row, no diff view and no cursor binding. The
pin is now gpui-forge 1.10.0 at the release tag `v1.10.0`. Cargo pins it by tag,
not by commit hash, and `deny.toml` requires a tag spec for a git dependency.
The release adds:

- `Text` and `Title` `spans`, `trim` and `offset`
- `Block`, `Paper` and `Card` `border-type`, `title-style` and `title-spans`
- `List`, `Select` and `Menu` span rows, `selected-style` and `offset`
- a `Diff` element with a unified or split view
- a `cursor` prop on any element
- `TermGrid` and `Buffer` elements
- per-crate widget features

The TUI build enables only `base-ratatui` and `ratatui-diff`. AGPL and
source-available widgets stay out of the graph (gpui-forge#209). The changed
file tabs use the native `Diff` element. The source control panel is a column
panel like the file manager. It lists the changed files by file name in a flat
list or a nested tree. A button at the top or `t` switches the two views. A
click or `Enter` opens the chosen file in the preview tab and leaves the panel
open. A double click or `Ctrl-Enter` opens a normal diff tab. The
`acpilot.DiffToolbar` element draws a mode button, and `m` toggles split and
unified view. The tab strip reads `$tab_strip.spans`, and `$diff` holds the
active patch, mode and scroll offset. A preview tab draws its name in italic.
Every tab ends with a close button.

The remaining custom panes are the terminal grid and the editor buffer. Their
native replacements (`TermGrid` and `Buffer`) exist in Forge, but the document
has not moved to them yet.

Most overlay cards are native Forge layers now. `ui::Card` holds a card's rect,
title, border, styled lines, wrap rule and caret. Its card functions build one
`Card` for each overlay. The hand-drawn path calls `ui::draw_card`, which paints
it with ratatui widgets. `forge.rs` sends the same lines to native `Clear`,
`Block` and `Text` elements as Forge span maps. `card_spans` ends each line's
last run with a newline, so the runtime splits the flat runs back into lines
with their exact styles. A card that clips its lines sets `wrap: false`. The
permission card keeps `wrap: true` and `trim: false`.

The native overlay cards are About, TransportLog, AgentPin, AgentPicker,
SkillPicker, LspPin, LspPicker, TerminalPicker, KeyHints, Palette, Snippets,
Grep, Held, Permission, Review, FirstRun and Toast. `acpilot.CommitComposer`
and `acpilot.Lab` stay custom.

`acpilot.Files`, `acpilot.Outline`, `acpilot.References`, `acpilot.ProjectMap`,
`acpilot.Agents`, `acpilot.Editor`, `acpilot.Terminal`, `acpilot.SourceControl`,
`acpilot.DiffToolbar`, `acpilot.CommitComposer` and `acpilot.Lab` remain in the
`acpilot-tui` catalog until they move to native elements.

## Overlays in the pinned runtime

The pinned ratatui base has no stacking container inside a `VStack`. A `VStack`
splits its area into non-overlapping chunks. The root control block works
around that: each child becomes a root, and each root gets the full frame
area. Document order therefore fixes z-order. The shell is the first
root, the menu card's `Clear` and `Block` are the next roots, and the other
overlays follow. Each native overlay card adds a `Clear` root and a `Block`
root in its draw order.

## The tree-sitter alignment

Forge 1.4.0's ratatui base pulled `ratatui-code-editor`, which required
`tree-sitter ~0.26`. `acpilot-text` used `tree-sitter 0.27`. Both crates link
the native `tree-sitter` library, so one build could not hold both versions.
The workspace pins `tree-sitter` and `tree-sitter-highlight` at 0.26. The only
source change is the `QueryMatch` capture access in `acpilot-text`, from the
0.27 method to the 0.26 field. Forge's `base-ratatui` feature no longer
compiles `ratatui-code-editor`. The pin stays at 0.26.

## What the tests prove

`crates/acpilot-tui/tests/forge_document.rs` validates the document against the
ratatui base and the `acpilot-tui` catalog.[^tests] It also validates the native
menu, status, stats, tab strip and overlay elements. It renders the
seeded world through `ForgeHost` and through `ui::draw` into `TestBackend`
buffers. The test asserts the two buffers match cell for cell, styles included.
It repeats the comparison with an open menu, with the command palette open and
with the key-hints overlay open. Another test opens each native overlay card in
turn, including the wrapping permission card and the padded held and review
cards. It also compares several window sizes, moved panels, resized columns and
an empty editor. One test opens a changed file through the native `Diff` and
toggles split and unified view.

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
