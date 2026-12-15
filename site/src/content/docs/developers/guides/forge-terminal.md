---
type: "Playbook"
title: "Using Forge's terminal component in acpilot"
description: "What forge-term and forge-term-pty replace in each acpilot crate, and what stays acpilot's."
tags: [guides, forge, terminal]
sources:
  - id: upstream
    resource: "https://github.com/skamansam/gpui-forge/blob/main/docs/notes/forge-terminal.md"
    title: "The upstream spec in gpui-forge"
  - id: window
    resource: "https://github.com/skamansam/acpilot/blob/main/site/src/content/docs/developers/architecture/window-on-forge-view.md"
    title: "The window on ForgeView: the pin blocker"
generated:
  by: "codebuff/deepseek-v4.1-flash"
  at: "2026-12-15T00:00:00Z"
---

**Audience:** a developer or agent changing `acpilot-tui`, `acpilot-agent`,
`acpilotd` or `acpilot-gui`.
**Task:** adopt `forge-term` and `forge-term-pty` where acpilot hand-rolls
terminal work.
**Scope:** what each piece replaces and what stays acpilot's. The crates' rustdoc
carries the signatures.

**Status:** this guide describes the route after the pin moves. The workspace pin
`6e73c7a` carries `TermView`, not `TermHost` or `forge-term-pty`. See [the window
design note](../../architecture/window-on-forge-view/) for the pin and gpui move.[^window]

Both crates stay Apache-2.0 and free of `unsafe`, so they fit this workspace's
rules.[^upstream]

## The pieces

| Piece | What it is |
| --- | --- |
| `forge_term::Emulator` | Bytes in, styled cell grid out. Pure state. It replaces a `vt100::Screen` where a Forge component or an agent reads the grid. |
| `forge_term::snapshot::GridSnapshot` | A copied viewport plus modes. Read text, colours and cursor without the emulator's lock. |
| `forge_term::input` | Keystroke to escape bytes, mouse to report bytes, and `paste_bytes` for bracketed paste. |
| `forge_term_pty::Session` | A spawned child on `alacritty_terminal`'s PTY and event loop thread, an event stream, and the read API. |
| `forge_term::view::TermHost` | A focusable gpui element. It takes input, drag selection, wheel scrollback and mouse-report forwarding. |

## What each crate changes

**`acpilot-agent`'s `PtyAgent`** drives programs through the `Host` seam because
SSH and WSL need the indirection. `Session` is a local PTY only. Do not swap the
transport. Swap the screen instead: `Emulator` and `GridSnapshot` can replace
`vt100` for `screen_text`, `at_rest` sentinels and transcript reads. The profile
rules in `pty_agent.rs` stay acpilot's.

- Submit with `session.send_text(prompt)` then `send_key("enter", ...)`, with the
  profile's `DEFAULT_SUBMIT_DELAY` between them. `send_text` wraps the text in
  bracketed paste when the child enabled it, so check `session.modes()` first.
- `Session` answers terminal queries itself: `PtyWrite`, `ColorRequest` and
  `TextAreaSizeRequest`. DA1 and kitty-keyboard probes get real answers, so the
  startup hang the probe measured needs no new fix.
- `wait_idle(quiet, timeout)` stays the backstop. The sentinel, which is the input
  row at rest, stays acpilot logic. Read it from `screen_text()` or `snapshot()`
  rows.
- `ChildExit` on `subscribe()` carries the exit status, so acpilot no longer reaps
  the PTY by hand.

**`acpilot-tui`'s terminal pane** keeps its ratatui draw, because ratatui draws
cells and not gpui. The pane's emulator can become `Emulator` with no other
change. Feed the PTY byte stream in and read styled cells out. That gives the pane
and the desktop shell one cell model.

**`acpilotd`'s `terminals.rs`** gains the most. `Session` gives a `SessionEvent`
stream (`Wakeup`, `Title`, `Bell`, `ClipboardStore`, `ClipboardLoad`, `ChildExit`)
to multiplex onto the existing `WS /v1/terminals/{id}/attach` stream. It also
gives `cwd()` and `foreground_process()` for the pane title bar. Every read lives
on `Session`, so a headless terminal for a web client needs no view.

**`acpilot-gui` panes** are the intended consumer of `TermHost`. `Rc<Session>`
implements `TerminalModel`, so:

```rust
let term = TermHost::new(model, style)
    .sink(Rc::new(move |b| session.write(b)))
    .focus(focus_handle.clone());
```

That gives focus, keys, selection copy and scrollback. `metrics_sink` reports the
cell pitch. Divide the pane's pixel bounds by that pitch and call
`session.resize(cols, rows)` from layout.

**The browser** runs the emulator and not the session. `Emulator`, snapshot, input
and the views compile for wasm, because gpui-forge vendors a patched
`alacritty_terminal` that gates `tty` and `event_loop` to non-wasm. The site's
canvas demos replay ANSI frames through it. `Session` stays native, because a
browser PTY is a websocket to a host.

## Limits to design around

- **No OSC 7 or 133.** Stock `alacritty_terminal` 0.26 does not emit them.
  `cwd()` comes from `/proc/<fg-pid>/cwd`, which is Linux only for now. Command
  boundaries come from the sentinel and `wait_idle`, not `last_command()`.
- **`SHLVL` is not stripped.** Stock alacritty's `Options` has no `env_remove`.
  Shells spawn one level deeper than a standalone emulator's. This is harmless,
  but do not assert on it.
- **No search UI, no vi mode, no session reattach.** A rebuild means a respawn.
- **Unix first.** `foreground_process` and `cwd` degrade to the spawn child and
  the spawn directory off Linux. No Forge app exercises ConPTY today.
- **GPL boundary.** The design mirrors Zed. Nobody copied Zed code. Keep it that
  way.

## The read and write loop

```rust
let session = SessionBuilder::program("bash", vec![])
    .cwd("/tmp")
    .spawn()?;
session.write(b"make test\n".to_vec());
if session.wait_idle(Duration::from_millis(500), Duration::from_secs(30)) {
    let screen = session.screen_text();
    let modes = session.modes();
}
session.exit_status();
```

`write`, `wait_idle`, `screen_text` is the whole agent primitive. It is the same
loop `PtyAgent` runs today.

[^upstream]: The upstream spec in gpui-forge
[^window]: The window on ForgeView: the pin blocker
