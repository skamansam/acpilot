# How to unblock `acpilot.Terminal`

This note records what blocks the terminal element and how acpilot can remove the
block. Checkout for the line numbers: `gpui-forge` rev `6e73c7a`, the rev in the
workspace `Cargo.toml`.

## The block, as recorded

`AcpilotLibrary::render` returns `None` for `Terminal`. The arm cannot reach the
emulator, because `ForgeView` keeps it in a private map:

```text
term_panes: HashMap<String, (u64, Rc<RefCell<forge_term::Emulator>>)>
```

That line is `crates/gpui-forge-runtime/src/render/gpui_kit.rs:620`. The map has no
public accessor at this rev or at upstream `main`, and gpui-forge#194 asks for one.

The bytes are not the problem. `crates/acpilot-widgets/src/terminal.rs` already
dedupes frames. `ForgeView::feed_term_frame` is public, so the host can feed a pane
today.

## The route the pinned rev already has

A `forge.Preview` pane paints a terminal from state, with no accessor.
`catalogs/forge.catalog.yaml` declares the element, and `gpui_kit.rs:6041` implements
it.

Three facts make it work for acpilot.

1. The pane takes an `id:`. Each pane addresses its own state slot.
2. With `remote:` non-empty, the pane draws a card. `gpui_kit.rs:6079` reads
   `preview.panes.<id>.frame` from state inside that card.
3. The slot holds `{seq, cols, rows, data}`, where `data` is raw terminal bytes. The
   card feeds them to a `forge_term::Emulator` and paints the grid with `TermView`
   (`gpui_kit.rs:6143`).

`pane_state_path(id, "frame")` builds the path, and the runtime exports it. It maps
every character that is not alphanumeric to `_`, so `term-1` becomes `term_1`.

The vendored documentation agrees. `docs/explanation/studio-preview.md` says
`mode: stream` routes a host's `frame` events into `preview.panes.<id>.frame`.

The host passes `gpui_forge_runtime::check::catalogs()` to `ForgeView::new`. That set
includes `forge.catalog.yaml`, so `forge.Preview` resolves in a document.

## Why this is acpilot's work

The pane id, the state write and the frame shape belong to the client. The emulator
stays Forge's. ADR 0016 gives acpilot the semantics and Forge the mechanism, and this
split keeps that.

The document route needs no accessor. Only an `acpilot.Terminal` arm that owns a
`TermView` needs gpui-forge#194.

## The work, in order

1. **The document.** Done. `crates/acpilot-gui/acpilot.forge.yaml` names
   `forge.Preview#term` with `remote:` and `mode: stream`. `remote:` must name
   something. The runtime spawns a `forge-preview-{base}` host for a remote pane, so
   give the document's base when it needs one. The card draws from state whether that
   host reports frames or not.

2. **The state writer.** Done. `terminal::frame_slot` builds the path,
   `terminal::frame_value` builds `{seq, cols, rows, data}`, and
   `forge_library::feed_frame` writes it through `ForgeView::update_state`. The relay's
   sequence is the slot's `seq`, so both sides drop a duplicate the same way.

3. **The resize.** The frame's `cols` and `rows` come from the host's last layout.
   The relay already sends a resize control, so read the grid from there rather than
   from the pane's pixels.

4. **The input.** The card forwards keys through a `pane_key` hook and the mouse
   through `pane_mouse`. A host that registers no hooks gets a read-only pane.
   Register them when typing matters, and send the same control bytes the TUI sends.

5. **The catalog.** `Terminal` keeps its props for a document that wants the acpilot
   spelling. Until the shim can draw a grid, the document names `forge.Preview`
   directly.

6. **The host.** Nothing loads the document yet. The window builds on `gpui` 0.2.2.
   The `gpui-kit` base draws on `gpui-pre` 0.3.10. So a `ForgeView` cannot live in
   this window until the window moves versions (ADR 0016 §5). The relay's frames
   reach `feed_frame` after that move. `TermHost` needs the same move, and a pin
   that carries it.

## What to prove before calling it drawn

- A unit test on the slot value: done. `frame_value` covers a known frame and bytes
  that are not text.
- The slot matches the pane's own path: done, in `tests/forge_rows.rs`. It compares
  `frame_slot` with `pane_state_path` for three ids.
- `forge check` on the document, so the pane and its props compile. The parser test in
  `tests/forge_document.rs` reads it, and the catalog test reads the props.
- One screenshot with a real PTY. A grid that paints nothing looks the same as a
  grid with no process. Still to do, and it needs the host.

## The route upstream added

The pin is behind. The upstream repository now ships `forge-term-pty`, a `Session` on
`alacritty_terminal`'s PTY, and `forge_term::view::TermHost`, a focusable element
with keys, selection and scrollback. Neither exists at rev `6e73c7a`:
`crates/forge-term/src/view.rs` there has `TermView`, which takes an emulator and
paints it.

That route fits a gui pane better than a state slot. A host builds
`TermHost::new(model, style)` over an `Rc<Session>`, and the element takes focus,
keys and the wheel. A document cannot hold a Rust handle, so `forge.Preview` stays
the spelling for a pane a document declares.

Using either costs two things. The pin moves to the release that carries the crates,
which is an ADR 0017 decision. The window also moves to Forge's `gpui`, for the
reason in step 6.

## The alternatives

- **Wait for gpui-forge#194.** The card route needs no accessor, so nobody has to pay
  that wait.
- **Make the inline branch paint the grid.** About twenty lines in the
  `forge.Preview` arm would remove the spawned preview host and the card chrome. It
  is a small upstream change, and it needs a pin bump.
- **Keep an emulator in acpilot.** Rejected. Two emulators would disagree about the
  same PTY, which is the second terminal ADR 0017 §4 rejects.
