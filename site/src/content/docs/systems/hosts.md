---
title: "Hosts: SSH and WSL"
description: Where the code actually lives, and why Windows does not crawl through UNC paths.
---

<span class="pill pill--boarding">boarding</span> &nbsp; Remote hosts phase (P8, SSH) &nbsp;·&nbsp; Windows phase (P9, WSL)

A **host** is a machine with a filesystem and processes. Local is a host. An SSH
box is a host. A WSL distribution is a host. A workspace lives on one, and
everything runs there: files, terminals, agents, and language servers.

## One trait, three implementations

```rust
trait Host {
    async fn read(&self, path: &str) -> Result<Vec<u8>>;
    async fn write(&self, path: &str, bytes: &[u8]) -> Result<()>;
    async fn spawn_pty(&self, cmd: &Command, size: Size) -> Result<Pty>;
    async fn spawn_agent(&self, spec: &AgentSpec) -> Result<Child>;
}
```

The point is not abstraction for its own sake. A remote agent must not get a
second, worse implementation of "read a file". The shadow-write guard, the path
canonicalisation, and the audit log have to apply identically.

## The helper

For SSH and WSL, the daemon uploads a small static binary (`acpilotd-helper`) and
talks JSON-RPC to it over stdio. Filesystem calls, PTYs, and spawns happen on the
far side of the connection. There the latency is zero instead of per-syscall.

The helper travels **inside** `acpilotd`. A release build compiles it for musl
and embeds the bytes. The first connection to a host writes them to
`~/.local/bin/acpilotd-helper` over the transport that is already there. That is
one `sh -s` reading a base64 payload on stdin. There is no `scp`, no package
manager, and no question about which version is on the host. The handshake
refuses a helper whose protocol number is not the daemon's, and the daemon put
the file there, so it knows. The daemon also hashes the file on the host and
compares the answer with the bytes it sent. A different digest stops the
connection, and the replaced helper never starts. A host that already has a helper
on its `PATH` still works. Every test and developer build is that case. A host that
refuses the write falls back to it.

```mermaid
flowchart LR
    daemon["acpilotd<br/>your machine"] -->|ssh exec| helper["acpilotd-helper<br/>on the host"]
    helper --> fs["fs"]
    helper --> pty["pty"]
    helper --> spawn["spawn"]
    helper --> lsp["lsp"]
```

<Aside type="caution" title="The Windows-specific reason">
`\\wsl.localhost\Ubuntu\...` works, and it is how you lose an afternoon. Every
file operation pays a 9P round trip. Talking to a helper inside the distribution
is not a clever workaround. It is the only version that feels like a local
editor.
</Aside>

## A language server over the helper

A workspace on a host gets its language server **there**, not here. `lsp.start`
runs the detected program (`rust-analyzer`, `pyright-langserver`, or
`typescript-language-server`) with pipes rather than a PTY. LSP is already
framed, and a terminal would add echo and CRLF translation the protocol never
asked for. The daemon sends its own `initialize` through `lsp.write` and reads
the answers as `lsp.data`. The protocol above the pipe is therefore the same code
that talks to a server on this machine. The server indexes the root as the host
spells it. That is why a reference in a second file is a line on that machine.
It is also why a workspace this daemon cannot see still gets scoped references.

One helper process per server, for the same reason a terminal gets one. A server
speaks when it finishes indexing, and that must not queue in front of a file
read on the shared connection. The daemon remembers a server that cannot start as
absent until it restarts, exactly as it does for a local server.

## A terminal over the helper

The same helper opens real PTYs. `pty.open` answers with an id and streams the
program's output back as notifications. `pty.write`, `pty.resize`, and `pty.kill`
drive it. Each pane gets its own helper process, because a terminal's output
arrives between requests and must not queue in front of a file read. The daemon's
reader sorts replies from output by shape. The screen, the replay on attach, and
the exit notice are the daemon's, unchanged. A remote pane is not a second kind of
pane.

## What the helper preserves

- **Path spelling.** The daemon stores a path as the host spells it. Translation
  happens at the edges (clipboard, file dialogs, `--file` arguments), never in
  the middle.
- **Line endings.** CRLF files stay CRLF. A save is a write, not a conversion.
- **Exit codes and signals.** A killed command is a killed command, not a
  generic failure.

## Remote watching is polling

Until inotify-over-SSH exists, a remote workspace watches by polling (500 ms,
coalesced) with ETag revalidation. The UI shows a "remote" indicator. A stale
tree that looks live is worse than a tree that admits it is a poll.

## The transport badge

The daemon names the state of each host. Each client draws one word from that
state. The client does not run its own timer, so all three surfaces agree.

| Badge | What it means | What to do |
| --- | --- | --- |
| no word | `connected`. The daemon heard from the host. | Nothing. The connection dot alone carries the state. |
| `degraded` | A ping got no answer in time, or a call in flight used its 20 s budget. The workspace, buffer and terminal stay open. | Keep editing. A refused save waits in the outbox and flushes when the host answers. Do not restart the daemon. |
| `disconnected` | A pipe ended, a child exited, or a person aborted the host. Remote sync stops. | Wait for a reconnect. The next call tries again when the host is reachable. Edits stay in the outbox. |
| `reconnecting` | The daemon is dialing or replaying. The wire calls this `reconciling`. | Wait. The state returns to `connected` after the replay. |

The design note names three choices for a stalled host: **Retry**, **Keep
editing offline** and **Inspect logs**. Take **Retry** when the host is
reachable again. Take **Keep editing offline** while the host is away, because
a save waits in the outbox. Take **Inspect logs** when the state does not clear.

All three clients draw the choices (P19-7). In the TUI they are in the Transport
menu (`F9`). In the desktop window they sit beside the badge in the header and in
the command palette. In the browser the badge is a button that opens them. None
of them is a modal.

- **Retry** tests the worst stalled host again through
  `POST /v1/hosts/{id}/test`.
- **Keep editing offline** keeps the workspace open and says that saves wait in
  the daemon outbox.
- **Inspect logs** shows the newest lines of the daemon's JSON log from
  `GET /v1/logs`.

## Status

Not started. The design phase's P0-4 proves ACP over an SSH exec channel. P0-5
proves the helper round-trip and path translation. The remote hosts phase (P8)
and the Windows phase (P9) build on both.
