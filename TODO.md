# Acpilot — TODO

The plan to go from an empty directory to `v0.1.0`: **one agent, one machine, four
interfaces, zero rewrites.**

## How to read this

- Phases have a name and a code. Prose says "the desktop phase (P10)". The code is
  the stable identifier commits and issues cite, so a name can change without
  breaking a reference.
- Tasks are `P<phase>-<n>`, so `feat(acp): P2-4` still resolves. The codes are:
  `P0` design, `P1` foundation, `P2` engine, `P3` service, `P4` profiles,
  `P4.5` models, `P4.6` mod shop, `P5` command line, `P6` editor,
  `P6.5` version control. Then `P7` language intelligence, `P8` remote hosts,
  `P9` Windows, `P10` desktop, `P11` web, `P12` release, `P13` chat,
  `P14` studio, `P15` forge, `P18` project identity, `P19` resilient transport.
- `P16` and `P17` are taken. They belong to two proposals that live on the board
  and not in this file: Checkride (epic #310) and the UI foundation review
  (#332). ADR 0016 records the review decision. ADR 0017 pins Forge's schema
  crate at 1.1.2 and records the renderer. ADR 0018 records that Forge's ratatui
  base now hosts the TUI, so the TUI migrates to a Forge document. The remaining
  items are issues #435 to #437 and the TUI migration in issue #449. The Forge
  ratatui host and document now draw the default TUI shell. The hand-drawn shell
  stays as the `--no-default-features` fallback. A new phase
  takes the next free number, which is why the two design notes below landed as
  `P18` and `P19`.
- A phase is done when every box is checked **and** the phase's acceptance test passes.
- "DoD" (definition of done) is stated per phase. It is deliberately testable.
- Anything marked **[decide]** needs a short ADR in `site/src/content/docs/developers/decisions/` before code lands.
- Estimates are ideal engineering days, not calendar promises.
- A ticket that only applies to some platforms carries a tag after its code:
  `· [windows]`, `· [linux]`, `· [macos]`, `· [wsl]`, or a set such as
  `· [windows, wsl]`. A ticket with no tag must work on every platform, because
  platform code lives behind `src/platform/` (CONTRIBUTING §Platforms).
- Order: Unix and macOS first, Windows last (D19). Work the `[wsl]` tickets with
  the Linux path. Leave the `[windows]` and `[windows, wsl]` tickets until that
  path is done, then finish the Windows builds.
- The **ACPilot Roadmap** project is the source of truth for a ticket's state.
  This file keeps the plan text and each ticket's `Result:`. Every ticket has an
  issue in that project. The platform tags above are mirrored as the
  `platform:windows` and `platform:wsl` labels, so a project view can filter by
  platform.

Ordering rule: **no UI work before the daemon API works.** UIs are clients. If a UI
needs something, add it to the API first. That single rule is what stops the four
frontends from becoming four products.

---

## Design phase (P0) — De-risking probes (≈9 days)

Throwaway code in `probes/`, with no workspace integration and no polish. Each
probe answers one question that would be expensive to get wrong.

- [x] **P0-1 · ACP handshake against a real agent** (2d) — **done 2026-10-21**
  - `cargo new probes/acp-handshake`. Deps: `agent-client-protocol = { version = "3.4", features = ["process", "stdio"] }`, `tokio`.
  - Implement the `Client` trait. Run `initialize` (protocol v1), then `session/new`,
    then `session/prompt` "list the files here", then print every `session/update`.
  - Handle `session/request_permission` with an auto-deny, and log the payload.
  - Run against `npx -y @zed-industries/claude-code-acp` and `gemini --experimental-acp`.
  - **Answer:** the exact capabilities of each agent, the `session/update` kinds that
    arrive, the `stopReason` values, and whether `session/load` works.
  - **Exit criteria:** a transcript of two different agents driving the same 40 lines
    of client code, checked into `site/src/content/docs/developers/measurements/acp-transcripts.md`.
  - **Result:** the client is `probes/acp-handshake` (613 lines, standalone crate,
    SDK 3.4.0), and the transcript is `site/src/content/docs/developers/measurements/acp-transcripts.md`. It ran Claude
    Agent 0.94.0 and OpenCode 1.19.3 through one code path. Both advertise
    `loadSession`, and both replay a **condensed** history: 5 and 7 updates for turns
    that streamed 29 and 16. So `session/load` cannot replace our own transcript.
    Seven update kinds appeared, and none of them was `plan` or `thought`. A denied
    write is a `failed` tool call with `end_turn`, not a protocol error. OpenCode
    1.15.13 answered `end_turn` with zero tokens, no text and no error, so agent
    versions must be recorded. Usage on `PromptResponse` is behind
    `unstable_end_turn_token_usage`, and the typed view dropped it. Two plan details
    changed in the doing. The Claude package is now
    `@agentclientprotocol/claude-agent-acp`, and the old name is deprecated. Gemini
    CLI was not installed or signed in on this machine, so OpenCode 1.19.3 was the
    second agent.

- [x] **P0-2 · Program-as-agent over a PTY** (2d) — **done 2026-10-21**
  - Spawn `freebuff` (and one other TUI CLI) under `portable-pty`, and render its
    screen with `vt100`. Detect "turn complete" from a sentinel, which is the prompt
    string reappearing or an idle timeout.
  - **Answer:** is a transcript adapter viable, or do we need per-program adapter
    profiles? What breaks with alternate-screen TUIs, colours and bracketed paste?
  - **Exit criteria:** a `PtyAgent` prototype that takes a prompt string and returns
    the final screen text and the exit state for two programs.
  - **Result:** `probes/pty-agent` (one driver: spawn, `vt100` screen, terminal-query
    answers, submit, snapshot, exit state) drove Freebuff 0.0.106-wrapper and Claude
    Code 2.1.306 through a real turn each.
    Plus a deterministic `fake-tui.sh` double.
    The transport is generic. The **semantics are per-program**: the submit key, the
    answer region, the completion sentinel and the startup dialogs all differ. So
    `transport = "pty"` must carry a profile rather than a parser guess. An idle
    timeout below 5 s truncated the answer in 4 of 5 real turns (largest mid-turn gap
    3.4 s, from the model thinking). A 5 s timeout never lied and added 5 s of
    latency, against ~200 ms for a per-program sentinel. Both programs run on the
    alternate screen, so the screen must be captured before exit: after `quit` it is
    empty. A single write of `text` plus Enter silently fails to submit in Freebuff,
    and it looks exactly like a completed turn. Both programs probe the terminal
    (`CSI ? u`, `CSI > 0 q`, plus `6 n`/`c`), and both gate the first prompt behind a
    dialog. Numbers, screens and commands: `site/src/content/docs/developers/measurements/pty-agents.md`. All runs were
    on WSL2 (kernel 6.18.33.2-microsoft-standard-WSL2), which is a real Linux PTY.
    So these numbers say nothing about Windows ConPTY, which the design phase's task
    P0-5 owns.

- [x] **P0-3 · gpui text benchmark** (2d) — **closed 2026-10-22, D1 stands**
  - Render a 100k-line Rust file in gpui, then scroll, select, type and undo. Build
    the screen against the `text_system` shaped-line API and a `uniform_list` row
    window, not one giant element.
  - Measure first paint, keystroke→paint, scroll frame time, and the cost of
    highlighting a 3k-line visible window with tree-sitter.
  - Also measure a minimal `iced` build of the same screen, so the fallback is priced
    rather than assumed.
  - Check the pin builds clean from crates.io alone, with no `zed/` checkout and no
    network beyond the lockfile. The `zed-font-kit` git dependency and any missing
    feature will bite here.
  - Write down the upstream gaps we hit in 0.2.2 (accessibility is known) as a list
    we and the GUI-builder project can push on together. That list, not a wish, is
    what justifies escalating to a git `rev`.
  - **Exit criteria:** numbers in `site/src/content/docs/developers/measurements/gui-bench.md` against the budgets
    (§Perf). If gpui misses by >2×, needs a nightly toolchain, or cannot build from a
    clean vendored tree, fall back to `iced` 0.14 → Tauri **now**. Say so in the
    ADR.
  - **Result (2026-10-22): both frameworks meet the frame budget, both miss first
    paint, and the fallback is the slower of the two. So the veto does not fire, and
    D1 stands.** The GPU was there all along. WSL2 has the RTX 5060 (`/dev/dxg`,
    driver 616.56) but no Vulkan ICD for it (`dzn` is not in Ubuntu's
    `mesa-vulkan-drivers`). gpui's Linux renderer is Vulkan-only, so both benchmarks
    ran **natively on Windows** through the WSL interop. That is the same hardware, and
    the platform the budget is about. `probes/gpui-bench` and `probes/iced-bench` draw
    the same screen. It has 100k rows, 50 visible at 18 px, 13 px Consolas, generated
    rows, three phases after warm-up, and one cold 3k-line shaping probe. They were run
    interleaved so neither got a colder system. **Frame pacing: p95 4.3–4.6 ms at
    240 Hz for both**, with 0–1 dropped intervals per run. The 16 ms budget is met
    with room, though vsync-bound, so headroom above 240 Hz is unmeasured. **First
    paint: gpui 277–326 ms, iced 851–896 ms, against 150 ms.** The fallback is not a
    fix. iced boots 4–5× faster (50 ms vs 231–273 ms). It spends that
    several times over in window and device creation (853–898 ms vs 272–313 ms).
    That is ~3× worse in total at the same pacing. Shaping 3 000 lines cold is ~50 ms in
    both (~17 µs/line), which is why shaped lines are cached rather than re-shaped.
    **The >2× clause needs care, and this is the finding that changes.** On a warm
    machine gpui is 1.85–2.17× over (median 1.90×), so the clause does not fire. But
    the same binary measured 580–968 ms (3.9–6.5×) earlier in the session, before
    the DLL and driver caches were warm, and iced misses by 5.7–6.0×. A first-paint
    budget that does not state the machine state measures the OS file cache. The
    clause read as an absolute number rejects the fallback harder than the framework
    it protects. So it is restated as a comparison: a framework is vetoed when the
    alternative is >2× better, and no measurement here supports that. The lever left
    is window and device creation (iced: 51 ms boot → 750–800 ms to a window).
    The view costs ~0 ms per frame in both. A profile of that phase is the
    next useful measurement. §Perf should say that a 150 ms first paint is a
    property of how the app starts, not of the framework. The pin still needs
    **`libc` held at ≤ 0.2.189** on Linux (`xattr` 0.2.3 uses `libc::ENOATTR`) and
    `libxkbcommon-x11`'s dev symlink even with X11 off. Numbers, method and
    limitations: `site/src/content/docs/developers/measurements/gui-bench.md`. Still unmeasured: the tree-sitter
    highlight cost for a 3k-line window, a profile of the window and device phase,
    and a macOS run.

- [x] **P0-4 · SSH PTY + agent spawn** (1d) — **done 2026-10-21**
  - `russh` connects to a local `sshd` container, opens a session with a PTY, and
    runs `bash -lc 'echo hi'`. Then it runs an ACP agent over the channel.
  - **Answer:** does ACP over an SSH `exec` channel behave, with line buffering,
    stderr, exit codes and resize?
  - **Exit criteria:** `docker compose up sshd && cargo run --bin ssh-probe` prints a
    real ACP session from inside the container.
  - **Result:** `probes/ssh` (+ `sshd.sh`) against OpenSSH 9.6p1 on this box, with
    `russh` 0.64.1. There is no usable container runtime here: Docker Desktop's WSL
    integration is off, and rootless podman's socket refuses. So `sshd.sh` runs the
    distro's own `sshd` unprivileged on `127.0.0.1:2222`, with a throwaway host key
    and key-only auth. That is the same server and the same channels, minus the
    process boundary, which the design phase's P0-4 was not about. **The exec
    channel is a byte stream, not a message channel.** 103 JSON lines written one at
    a time arrived in 20–33 `DATA` events. One event held up to 37 frames (largest
    6,007 B). So the client must buffer and split on `\n`. Zero frames straddled an
    event on loopback, which is the conservative case and not a guarantee. stderr
    arrives as `EXTENDED_DATA ext=1`, and the exit code survives (the probe exits 3).
    So a frame stream is never polluted by an agent's warnings, and the probe fails
    the run if it is. A PTY over the hop takes a `window_change` from `40 100` to
    `50 120` while a program watches, and `tty` answers a real `/dev/pts/N`. So
    resize is a channel message rather than a reconnect. Cost is the connection, not
    the messages. Connect plus auth is 70.7–113.9 ms, an exec round trip is
    44.7–49.8 ms, and the whole 103-frame ACP exchange is 43.1–51.4 ms (5 runs). So
    connect once per host and multiplex, which is the same verdict as the design
    phase's task P0-5 from a different transport. Numbers, the harness and what the
    remote-hosts phase's task P8-1 inherits: `site/src/content/docs/developers/measurements/ssh-agent.md`. The agent is
    a mock that speaks real ACP methods. The design phase's task P0-1 already ran two
    real agents over stdio, and the question here was whether SSH preserves their
    framing.

- [x] **P0-5 · WSL helper round-trip** · [windows, wsl] (1d) — **done 2026-10-21**
  - On a Windows box (CI runner or VM), enumerate the distros, run
    `wsl.exe -d <d> --cd ~ -- ~/.local/bin/acpilotd-helper --stdio`, send one JSON
    line, and get one back.
  - **Starting points**, measured 2026-10-21 from *inside* WSL2 on the dev box:
    `wsl.exe -l -q` works through interop (135 ms) but prints **UTF-16LE**.
    NUL-interleaved output turns a naive line reader into garbage. The box has
    `Ubuntu-24.04` and `docker-desktop`. `wslpath` maps **two** things, not one
    prefix. `/home/sam` becomes `\\wsl.localhost\Ubuntu-24.04\home\sam`, while
    `C:\Users\SamTyler` becomes `/mnt/c/Users/SamTyler`. So the translation function
    is a pair of mappings: mounted drives ↔ `/mnt/<letter>`, and the distro root ↔
    its UNC path. The harness must decode UTF-16. The interop path does not cover
    ConPTY or `wsl.exe` invoked from Windows, which is what the helper actually
    ships against. That half still needs a Windows runner.
  - **Answer:** startup latency per call, path translation (`C:\x` ↔ `/mnt/c/x`), and
    interop quirks.
  - **Exit criteria:** a latency table plus a path-translation function with unit
    tests that we can lift into `acpilot-host`.
  - **Result:** `probes/wsl-helper` (Windows driver, `wsl.exe` 2.7.10.0) plus
    `helper/acpilotd-helper.rs`, a dependency-free Linux end installed with
    `rustc -O` through stdin. Measured on Windows 11 26300 / Ubuntu-24.04. One helper
    **spawn costs ~140 ms** to the first response and ~197 ms through exit. A
    message on the warm session costs **0.1 ms** (p50, 30 samples). A 1 MiB request
    line arrived intact in 1.3 ms. So the helper is a session, not a call. The engine
    phase's task P2-2 and the service phase's task P3-1 must spawn it once per host
    and multiplex ids. `wsl.exe -- <cmd>` goes through the user's shell and eats
    backslashes (a missing binary gives 127). `-e` execs directly and keeps them (a
    missing binary gives a relay error and exit 1). `-e` does **not** expand `~` in
    the program path, so the helper path is resolved from `$HOME`, and `--cd ~` is
    passed explicitly. `-l -q` is UTF-16LE+CRLF, as the starting points said.
    Enumeration also returns `docker-desktop`, which is not a usable distro.
    Translation is two rules, and only one is unconditional. `C:\x` ↔ `/mnt/c/x`
    works for **mounted** drives only (`ls /mnt` gave `c` and `e` here, `D:` has no
    Linux path, and `wslpath` refuses it too), and `/home/sam` ↔
    `\\wsl.localhost\Ubuntu-24.04\home\sam`. `acpilot-host` gets `WslPathMap` from
    `probes/wsl-helper/src/paths.rs` (12 tests, no Windows APIs), populated from
    `ls /mnt`, with an unmounted drive or a foreign distro as a typed refusal. `..`
    is left to the policy layer. Under ConPTY `wsl.exe` sends `CSI 6 n` and waits, so
    the helper never starts until DSR is answered. With an answer it works, echoing
    the request and ending lines with CRLF. Pipes are the transport for the JSON
    channel. ConPTY stays for terminals, where a query responder is mandatory
    anyway. Numbers, the `wslpath` oracle table and every quirk:
    `site/src/content/docs/developers/measurements/wsl-helper.md`. The suite runs on both sides. fmt, clippy and
    `cargo test` (23) run under Windows and inside the distro. The helper's 4 unit
    tests run with `rustc --test` on either OS, and `helper/check_protocol.py` runs
    against a native helper build in both. CI (`.github/workflows/ci.yml`, job `p0-5 probe`) runs that
    suite on both OSes on every push. The round trip is a second, opt-in job
    (`wsl-bench`), because WSL2 needs nested virtualisation. Standard hosted
    Windows runners do not have it (they can offer WSL1 only). The bench reads the
    `VERSION` column from `wsl -l -v`, records `wsl_version` in its JSON, and
    `--require-wsl2` makes a WSL1 distro a hard failure instead of a quietly
    different table. Enable it with `WSL_BENCH=true` and `WSL_RUNNER` pointing at a
    self-hosted Windows runner with the `wsl2` label. It uploads `wsl-helper-bench`
    for the note's tables. The user story is measured end to end too
    (`wsl-helper workspace`). A folder opened as
    `\\wsl.localhost\Ubuntu-24.04\...` becomes `wsl://Ubuntu-24.04` plus
    `/home/sam/workspace-other/acpilot`. The helper starts in that directory (cwd
    asserted) at ~124 ms, with 0.1 ms per message. The same 37 KB file costs
    **13.0 ms/read over UNC vs 0.096 ms in-distro (136×)**. So the daemon reads files
    in-distro, and UNC stays a read-only fallback, as README §5.6 claims. Cold start
    after a reboot is **not** measured, because terminating the distro would kill
    this checkout's own processes.

- [x] **P0-6 · API shape review (paper)** (0.5d) — **done 2026-10-21**
  - Write `docs/api.md` with the v1 endpoint list from the README, the SSE event
    taxonomy and the error envelope. Review it against the CLI needs, the TUI needs,
    permission answering from a script, and web reconnect.
  - **Exit criteria:** the endpoint list is frozen for the service phase (P3), and
    anything missing from the README is added there.
  - **Result:** `docs/api.md` freezes the v1 route list, the SSE taxonomy, the prompt
    contract, the permission rules, and the error envelope with its HTTP mapping. The
    SSE taxonomy is `session`, `permission`, `heartbeat` and `resync` frames,
    `Last-Event-ID` replay from the transcript, a 15 s heartbeat, and `resync`
    instead of silence when an id cannot be replayed. The prompt contract is `202`
    with `turn_id` and `idempotency_key`, and `409` for a turn already in flight. The
    permission rules are idempotent for the same answer, `409` for a different one,
    and no timeout in v1. The review found six gaps and fixed each rather
    than noting it. The gaps were: no way out of `AgentStatus::untrusted`
    (`POST /v1/agents/{id}/trust`), no host connection test, no profile
    activate/export, and no directory listing (`GET /v1/files/list`). There was also
    no profile-wide `GET /v1/events`, and no error envelope in the README. It also settled
    three names where two documents disagreed: `permissions/{id}/resolve` (not
    `/decide`), `/v1/lsp/servers` (not `/v1/lsp`), and the flat
    `/v1/terminals?session=` (not nested). Providers, models, recipes and the ACP
    bridge stay explicitly post-v1. The proto doc comments and the committed OpenAPI
    snapshot were set to the frozen names. Those snapshot edits are
    description-only, so no wire type moved.

- [x] **P0-7 · LSP client round-trip + position encodings** (1d) — **done 2026-10-21**
  - Hand-roll `Content-Length` framing over stdio (it is ~150 lines), and send
    `initialize` advertising `general.positionEncodings = ["utf-8", "utf-16"]`. Then
    `didOpen` a file containing emoji, CJK and combining marks, and assert a
    `definition` or `diagnostics` range lands on the right column.
  - Run `rust-analyzer`, `typescript-language-server` and `pyright`. Record which
    encoding each picks, whether pull diagnostics (`textDocument/diagnostic`) are
    supported, and what `$/progress` traffic arrives during the first index.
  - Try `async-lsp` 0.2 as the client loop (it supports `LanguageClient` +
    `ServerSocket`), and report what it costs to run over a non-stdio transport.
  - **Answer:** the UTF-16 vs UTF-8 conversion cost per keystroke, and whether any
    server sends malformed URIs (Windows drive letters, percent-encoding, `file://`
    with a host).
  - **Exit criteria:** a capability table in `site/src/content/docs/developers/measurements/lsp-servers.md` plus a
    position-conversion function with proptests, liftable into `acpilot-lsp`.
  - **Result:** the conversion lives in `acpilot-lsp::position` (proptested over
    emoji, CJK, combining marks and CRLF). The rule is **negotiate both, honour the
    server, default to UTF-16**. rust-analyzer chose `utf-8`, while
    `typescript-language-server` and `pyright` sent no `positionEncoding` and used
    UTF-16. Definitions landed on the expected byte in all three, including a path
    with a space and `ü`. Conversion is 18–28 ns. The whole-file index build
    (2.26 ms per 100k lines) is what must become incremental in the
    language-intelligence phase (P7). `rust-analyzer` answers pull diagnostics only
    after one `-32802` cancellation, and it is the only server that sends
    substantial `$/progress` traffic (133 notifications for a one-file index).
    Measurements, commands and the `async-lsp` 0.2 assessment:
    `site/src/content/docs/developers/measurements/lsp-servers.md`.

---

## Foundation phase (P1) — Workspace skeleton (≈3 days) — **done**

- [x] **P1-1** Workspace root layout per README §6; `Cargo.toml` with `resolver = "3"`, `edition = "2024"`, `rust-version = "1.95"` (raised from 1.94: `rusqlite_migration` 2.6 requires 1.95), and `[workspace.dependencies]` for every crate (single place to bump versions).
- [x] **P1-2** `rust-toolchain.toml` pinning **1.97.0**; `rustfmt.toml` with stable-only options (`edition`, `max_width`); `clippy.toml` with `msrv = "1.95"`. `group_imports = "StdExternalCrate"` was dropped: it is nightly-only, so on a stable toolchain it prints a warning and does nothing. Import grouping is a review convention (`CONTRIBUTING.md`) until rustfmt stabilises it.
- [x] **P1-3** `crates/acpilot-proto`: typed modules `host`, `workspace`, `agent`, `session`, `event`, `permission`, `file`, `terminal`, `profile`, `lsp`, `error`; every type `serde` + `utoipa::ToSchema`; `ErrorBody { code, message, details }`; `ApiDoc` registers them all.
- [x] **P1-4** `AcpilotError` in `acpilot-core::error` with the seven variants; `ApiError` newtype in `acpilotd` maps to `404/409/403/502/502/500/500`; `exit_code()` maps to `3/4/5/1`, with `USAGE = 2` owned by the parser. Both mappings are unit-tested.
- [x] **P1-5** `.github/workflows/ci.yml`: fmt, clippy `-D warnings`, nextest, docs-feature tests, `cargo-deny`, and an OpenAPI-snapshot freshness job, on linux+macos+windows. `.github/workflows/release.yml` started as a stub; it is now a hand-written workflow that decides the version from labels and packages the binaries itself, and `cargo-dist` reads `dist-workspace.toml` rather than generating it (P12-1). A separate `p0-5 probe` job checks `probes/wsl-helper` on ubuntu+windows: it is deliberately not a workspace member, so the workspace commands cannot reach it.
- [x] **P1-6** `xtask`: `cargo xtask check` runs what CI runs — including the web UI's checks (`svelte-check`, both vitest runs, and a rebuild compared with the committed page, which fails the check when it drifted), which live in `cargo xtask web-check` so CI's `web` job runs the same list rather than its own copy, and a build of the desktop shell behind `gui` so the shell is not CI-only, with the shell's lint and tests in `cargo xtask gui-check`, which is also the `gui` job's one step; `check --no-web` is the Rust-only loop; the tasks that had nothing to run yet exited 2 with the phase that owns them rather than pretending to work. All three are wired now that their phases exist: `dev` and `web-build` with the web phase, `dist` with P12-1's packaging.
- [x] **P1-7** `.gitignore`, `LICENSE-MIT`, `LICENSE-APACHE`, `CONTRIBUTING.md`, `site/src/content/docs/developers/decisions/0001-record-architecture-decisions.md` (with the index of ADRs 0002–0009 to come).
- [x] **P1-8** `crates/acpilot-proto/tests/openapi_snapshot.rs` with `insta`; the 811-line snapshot is committed and CI fails if regenerating changes it.
  - **DoD:** `cargo xtask check` green; every crate builds; `GET /v1/openapi.json` served by the real daemon; Swagger UI at `/docs` behind the `docs` feature (assets from a CDN, so no build-time download and no third-party script in a default build).
  - **Verified locally (linux):** cross-OS runs are CI's job, not this machine's.

---

## Engine phase (P2) — ACP engine, sessions, permissions (≈12 days)

The heart. Headless: no daemon, no UI, tested against a **mock agent** so tests are fast
and deterministic.

- [x] **P2-1** `acpilot-agent::registry`: load the active profile's `agents.toml` (P4-2), validate manifests (`transport ∈ {acp-stdio, pty, http-jsonrpc}`, required fields per transport), resolve `keyring:` secrets, expose `AgentSpec`. Hot-reload on file change. — **done 2026-10-22**
  - **Result:** four modules in `acpilot-agent` — `manifest` (schema → `AgentSpec`), `secret`
    (references and the resolver seam), `registry` (snapshot + watcher), `error` — with 38 tests.
    The shape of each transport is in the type: `Transport::AcpStdio { command }`,
    `Pty { command, profile }`, `HttpJsonRpc { url, auth }`, so "an `acp-stdio` agent has a
    command" cannot be forgotten by the supervisor that consumes it. Validation refuses rather
    than guesses: an unknown key, a field the chosen transport has no meaning for (`sentinel`
    on an ACP agent), a missing per-transport field (acp-stdio `command`; pty `command`,
    `parser`, `sentinel`; http `url`), a duplicate or malformed `id`, a non-http `url`, and
    `idle_timeout_ms = 0` — the one setting the design phase's task P0-2 showed truncates turns. Defaults are the
    measured ones: pty idle backstop 5 s, submit delay 50 ms (the engine phase's task P2-7 owns tuning it), restart
    `never` (the docs write `on-crash` explicitly, so it is not the default).
    **Secrets are resolved at load, not mid-turn.** `Secret` prints `<redacted>` in `Debug` and
    `Display`, so an `AgentSpec` can be logged; `expose()` is the single path to a child's
    environment. `env` values may be literals (`NO_COLOR = "1"`) or `keyring:<name>`
    references — the prefix decides, so a secret cannot arrive as a literal by accident —
    while `auth` must be a reference, because a plaintext token there has no non-secret
    reading. The grammar is the profiles phase's P4-5: `keyring:<name>` is this profile, and
    `keyring:<profile>/<name>` additionally requires `allow_cross_profile = true`, refused
    here rather than left to the resolver. The backend is injected (`SecretResolver`), so this
    crate has no keyring dependency yet; the profiles phase's task P4-5 supplies the OS keyring, tests supply
    `MapResolver`, and the namespace (`acpilot` service, `<profile>/<name>` account) is decided
    in one place when that lands.
    **Reload is atomic and remembers why it failed.** A new file is parsed into a fresh
    `Vec<Arc<AgentSpec>>` and only a complete success replaces the old one, so a typo while
    sessions run costs a status line, not three dead sessions; `revision()` is unchanged and
    `last_error()` carries the reason. A byte-identical save returns `false` rather than
    bumping the revision, so UIs are not asked to refresh for whitespace. Watching holds the
    **directory**, not the file: the tests cover a plain save, an editor's
    write-temp-then-rename save (which replaces the inode and would kill a file watch after
    one save), an unrelated `lsp.toml` edit in the same directory, a broken save followed by a
    good one, and that dropping the watcher stops it. A burst of events from one save is
    coalesced over 50 ms.
    Three documents disagreed with each other and with the plan, and the code settled it:
    README's snippet was a third schema (`[agents.<id>]` with `label`, `prompt`, and an
    `oauth:` scheme that does not exist), `reference/manifest.md` had the keyring order
    reversed (`keyring:<agent>/<profile>`) and no `url`/`auth` rows at all, and `secrets.md`
    used `api_key`, which is not a field. All three now show the array form with `env`. On
    spelling: the manifest accepts the documents' `acp-stdio` *and* the API's `acp_stdio`, so a
    value copied out of `GET /v1/agents` can be pasted in, while the wire enum and its
    snapshot are untouched. Not in this task: the keyring backend and namespace (P4-5), the
    spawn (P2-2), running a `script:<path>` parser (P2-7), and availability — whether `command`
    is on `PATH` is a host question, not a parse.
    **The schema is published, not described.** `manifest::json_schema` generates
    `site/public/schema/agents-v1.json` (`cargo xtask schema`) from the same `AgentEntry` the
    loader parses, so the artifact cannot name a key the loader refuses. `transport` becomes
    an internally tagged `oneOf`: one branch per transport, each fixing the tag to the two
    spellings it accepts and listing exactly `TransportName::allowed_fields` plus the shared
    keys, with the branch's `required` taken from the same table the loader's refusals come
    from. Three rules are written by hand because neither a derive nor a doc comment can say
    them — the `id` pattern, the `parser` spellings, `url` as a URI — and `Option`/`u64`
    output is pruned of `null` and `"format": "uint64"`, since a TOML file cannot hold
    either. `"$schema"` is accepted as a root key so the file can point at the schema it is
    checked against. Tests: the committed copy is current, every `$ref` resolves, the shipped
    presets validate, and a list of eight refusals is checked twice — the schema rejects it
    and the loader rejects it with the message that names the field.
- [x] **P2-2** `acpilot-agent::supervisor`: spawn an `acp-stdio` agent; capture stderr into a ring buffer for the session log; restart policy (`never|on-crash`, max 3); clean process-tree kill. — **done 2026-10-22**
  - **Result:** `supervisor` starts an `acp-stdio` spec and nothing else: `pty` (P2-7) and
    `http-jsonrpc` (no local process) are refused by name, in the manifest's own spelling, so a program
    is never started with the wrong transport and diagnosed later. The pipes are `std::process`'s rather
    than `agent-client-protocol`'s `spawn_process`: the engine phase's task P2-3 owns an async ACP connection, and a supervisor
    that both spawned and spoke the protocol could not hand the child to it. `stdin` and `stdout` are
    handed out once and never read here — draining stdout would eat JSON-RPC frames. stderr is a 64 KiB
    ring filled by one reader thread: readable while the agent runs (so a status line does not wait for
    an exit), lossily decoded, and marked truncated when the beginning was dropped. `AgentProcess`'s
    `Debug` shows only the id, pid and buffer size; a resolved secret reaches the child through
    `Secret::expose` and nowhere else.
    **Kill is a tree kill.** unix starts the child as its own process-group leader and signals the group,
    so `npx → node` dies with the wrapper and the stderr pipe reaches EOF; Windows uses `taskkill /T /F`
    because a job object needs `unsafe`, which the workspace forbids (the engine phase's task P2-5 owns the stronger guarantee).
    `Drop` kills, then waits up to 500 ms for the reader and detaches it rather than blocking on a
    grandchild that inherited the pipe. **Restart is a policy, not a loop**: `on-crash` restarts after a
    non-zero exit up to three times on the same buffer, so the first crash is still readable after the
    last attempt, and a clean exit is never restarted. `availability()` answers `available`/`missing`
    from a local `PATH` lookup without starting anything. Eight tests run real `/bin/sh` processes;
    the Windows path is type-checked by the cross-target build but has no Windows runner in this suite
    yet, which is recorded here rather than papered over.
- [x] **P2-3** `acpilot-agent::session`: wrap `initialize`/`session/new`/`session/load`/`session/prompt`/`session/cancel`; translate ACP `session/update` into our `SessionEvent` enum (`MessageChunk{role}`, `Thought`, `ToolCall{status}`, `Plan`, `ModeChanged`, `Notice`, `Compaction`, `CommandsChanged`) with stable sequence numbers. — **done 2026-10-22**
  - **Result:** `session` owns an ACP connection in a background task and hands out
    `Session` as a handle. `spawn(AgentProcess)` takes the supervisor's two pipes and runs them
    through `blocking::Unblock`; `over(transport)` is the same code for an in-memory channel, an SSH
    host (P3-9), or a test. `initialize` runs before the constructor returns, so a caller never holds a
    session whose capabilities it has not seen. `session/new` and `session/load` store the agent's
    id (the response is returned, modes and config options included), `session/prompt` is refused
    with `NoSession` before either ran, and a second concurrent turn is refused with `Busy` here
    rather than delegated to whatever an agent does with two prompts. The busy flag is a guard, so a
    dropped prompt future releases it. `session/cancel` is a notification, sent through the same
    connection, and works while a prompt is pending.
    **Events are sequenced once, before broadcast.** Every `session/update` becomes one
    `SessionEvent` with a sequence number starting at 1; a slow subscriber drops events but cannot
    renumber them, and the service phase's task P3-3 adds replay on top of the same numbers. The closed kind enum is kept as
    is; updates that have no kind of their own (`config_option_update`, `session_info_update`,
    `usage_update`) become `Notice` with a `subject`, and a future ACP variant becomes a `Notice` with
    its raw payload instead of disappearing. Payloads are explicit snake_case objects, documented
    as a table in the module, rather than a passthrough of the ACP object: a consumer should not have
    to know the wire schema to render a chunk. A tool-call update carries `patch: true` and the
    *current* status tracked from earlier updates, so a patch that only changes a title still says
    `in_progress`.
    **Permissions are denied by default.** The session answers `session/request_permission` with the
    agent's own `reject_once` (or `reject_always`, else `cancelled`) and records a `notice`, because
    there is no policy engine until the engine phase's task P2-6 and an implied grant is the one failure this product cannot
    have. The client advertises session notices and compaction so agents may send them, and does not
    advertise filesystem or terminal support until the engine phase's tasks P2-4 and P2-5 exist. Twelve tests: nine on the
    translation and the refusal choice, three against an in-process mock agent over a channel
    (initialize/new/prompt with ordered chunks, cancel reaching the agent, and the busy guard).
    **Open:** the Windows side has no runner yet, as with the engine phase's task P2-2. (The pipe wiring this task could
    only type-check is process-tested now that the P2-9 fixture is a real child; see task P2-9 of the
    engine phase.)
- [x] **P2-4** `acpilot-agent::fs`: implement ACP client-side `fs/read_text_file` and `fs/write_text_file` against the `Host` trait, with a **shadow-write guard**: writes go to disk only if the workspace policy allows, otherwise a pending grant is created and the call blocks. — **done 2026-10-23**
  - **Result:** `acpilot_agent::fs` serves both methods from a workspace, and the `Host` trait grew the three methods that make that possible: `canonicalize`, `read_file`, `write_file`. `canonicalize` is the one that matters. A containment check on the text an agent sent is wrong — `workspace/link` is a path that looks contained and points at `/etc` — so the path is resolved *on the host*, symlinks followed, and only then compared with the root. That also keeps the guard honest for a remote workspace: `std::fs` in this module would have been a silent local answer to a remote question. `LocalHost` implements all three; `SshHost` refuses them by name, because serving a remote path from this machine's disk is a wrong answer that looks like a right one, and the service phase's task P3-9 adds the SFTP channel (with `canonicalize` first, since a containment check cannot be sound without it).
    **The shadow write is a wait, not a staging copy.** A write inside the workspace goes to disk. A write outside it does not touch anything: a `PendingWrite` is published on `Grants`, the call waits, and the file is written only after the approval. While the grant is pending the old contents are still the contents, which is what lets a UI show a diff against a file that has not moved. Nothing is written speculatively and rolled back — a file restored by a rollback is not the same inode the editor had open. `Grants::approve`/`deny` take the id, a decision is delivered once (the entry is removed before the answer is sent), and `Grants::pending()` is the list the service phase's P3-3 `GET /v1/permissions?status=pending` is supposed to serve: a pending request is state, not history. (the engine phase's task P2-6 replaced these three types with `Broker`; the behaviour is the same, and the list is `Broker::pending`.)
    **A blocked write must not become a hang**, which is the failure the engine phase's task P2-9 found one layer down. Two rules: with no subscriber the write is refused immediately, because an approval nobody can give is not worth waiting for; and a grant nobody answers expires after `GRANT_TIMEOUT` (five minutes — long enough to read a diff, short enough that going home does not wedge an agent). Both end the turn with a denial carrying the path. Reads outside the workspace are refused rather than queued: there is no approval flow for reads, and inventing one before the engine phase's task P2-6 owns the policy engine would be two answers to one question. A relative path is refused instead of joined onto the workspace, a file that is not UTF-8 is refused instead of converted, and a missing parent directory is an error rather than a tree to build.
    **The session advertises the capability iff it can serve it.** `SessionOptions::fs` is the same switch that registers the handlers, so a session with no workspace says it has no filesystem and refuses a request that arrives anyway; every refusal is recorded as a `notice` before it is returned, so the transcript shows what the agent was told. A pending grant carries the daemon's session id, not the agent's ACP id, because the person approving it needs the conversation, not the agent's name for it. Disk I/O runs on the blocking pool (`spawn_blocking`), so a large file on a slow disk cannot stall the session's runtime thread.
    **Tests:** eleven in `fs.rs` (a read in the workspace, a 1-based line range that keeps its terminators, a read outside, a symlink out of the workspace, a relative path, binary content, a missing file, a write inside with no grant, an outside write that blocks and then writes after approval, a denial that writes nothing, a refusal with nobody listening, and an expiring grant), two in `acpilot-host` (bytes round-trip, a missing file naming itself, a symlink resolved to its target), and three against the engine phase's P2-9 fixture process: the fixture asks for a read inside, a read of `/etc/passwd` and a write inside in one turn; it asks for a write outside and the turn is still blocked while the test checks the file is absent; and a denied write ends the turn with a refusal the agent can read.
  - **Open:** rules, path globs and the audit table are the engine phase's task P2-6 — this layer has exactly one rule. Files over SSH/WSL are the service phase's task P3-9. The 10 MiB cap and binary *detection* (as opposed to refusing non-UTF-8) are the service phase's P3-5 files API.
- [x] **P2-5** `acpilot-agent::terminal`: implement `terminal/create|output|wait_for_exit|kill|release` on top of `Host::spawn_pty`; enforce output ring buffer (1 MiB) and idle reaping. — **done 2026-10-25**
  - **Result:** `acpilot_agent::terminal` serves all five methods from one `Terminals` registry: the PTY comes from `Host::spawn_pty`, so a remote workspace opens its terminal on the remote box in P3-9 without this module knowing. Output is a one-mebibyte ring that drops from the front and then drops a partial UTF-8 sequence, because the protocol asks for a truncation on a character boundary and an agent pastes the output into a message. A terminal id is scoped to the session that created it — `lookup` matches both — so two agents in one workspace cannot read each other's shell, and `release_session` ends a conversation's terminals in one call. `reap(IDLE_TIMEOUT)` is the backstop `terminal/release` needs, since ACP makes release optional; `kill`, `wait_for_exit` and `release` all touch the clock, so a terminal an agent still polls is never swept. **The daemon wires it:** `AppState` owns one registry (built on `LocalHost`), `SessionOptions` gets it when the daemon starts a session — the same switch that turns `terminal: true` on in `initialize` — and `spawn_owner` releases the session's terminals when its owner loop returns. `Session`'s own `Drop` releases them too, keyed by the agent's ACP session id rather than the daemon's, so a client that builds a session without a daemon gets the same guarantee. `acpilotd` starts a one-minute sweep (`REAP_INTERVAL`) against the half-hour idle timeout, and the daemon's client-facing pane store is separate — a pane is something a person attaches to, a terminal is something an agent asks for — but no longer closed to them: `Terminals::adopt` gives an agent's own terminal a pane of its own (see task P3-6). **Tests:** five route-level ones in `terminal.rs` plus the fixture process test (`a_session_that_serves_terminals_creates_one_for_the_agent`), a new `a_dropped_session_takes_its_terminals_with_it` against the mock agent, and `a_session_is_handed_the_daemon_terminal_registry` in `acpilotd` pinning that the registry a session advertises is the daemon's own.
  - **Open:** an agent terminal is attachable now — `WS /v1/terminals/{id}/attach` serves a pane over it (P3-6) — and the TUI is the client that attaches (P6-10). What remains is the browser: the web terminal is P11-5.
  - **Watchers:** the registry also announces every terminal it opens (`subscribe_opened`), and a `TerminalHandle` is a live view of one: a backlog and a subscription taken under the reader's lock, a write, a resize, a kill, and an exit watch. That is the three things a screen needs and the ACP methods are not — added for P3-6, which turns each announcement into a pane. It is a view: writing through it does not touch the agent's ring or its idea of how much output it has seen, and dropping it does not end the program.
- [x] **P2-6** `acpilot-agent::permission`: the broker. `PermissionRequest { id, session, kind, title, detail, options }`; policy engine with rules (`allow`, `ask`, `deny` × tool glob × path glob × agent), default-deny for shell writes outside workspace; every decision appended to `audit` table. — **done 2026-10-23**
  - **Result:** `acpilot_agent::permission` is a `Policy` and a `Broker`. A `Rule` is a decision plus any of agent, tool and path; they are evaluated in file order and the first match wins, and the id of the one that fired goes on the audit line. No scoring, no specificity contest: the answer to "why was this allowed" is a rule id, not a plausibility argument. Paths are `Pattern` globs, anchored and path-shaped (`*` stops at a separator, `**` does not, `?` is one character), matched against the path the caller already canonicalised on the host, so `workspace/../etc` cannot arrive as something a pattern believes is inside. Case is folded on Windows and not elsewhere, because a Windows path is case-insensitive and a POSIX one is not.
    **The ask is a wait with two ways out.** `Decision::Ask` publishes a `PermissionRequest` on a broadcast channel, keeps the `oneshot` in `pending()`, and blocks the caller until `answer` is called — which is what makes a multi-file edit coherent instead of half-applied. With no subscriber the request is refused at once (`Unattended`), because an approval nobody can give is not worth waiting for; with a subscriber that never answers it is refused after `ASK_TIMEOUT` (five minutes: long enough to read a diff, short enough that going home does not wedge an agent). Both are audited with the reason. A decision is delivered once — approving and denying remove the entry before the answer is sent — so answering the same id twice is a `false`, not a second effect.
    **`allow always` remembers a shape, not a rule.** It is stored per session as kind + tool + path, so approving one file does not approve its directory and approving an execute does not approve a delete. It never outlives the session: the next conversation starts with no memory of this one's exceptions.
    **The shipped defaults are the documented ones, with one correction.** Read and write inside the workspace are allowed, a shell or an unrecognised tool is asked about, and anything outside is asked about too. The engine phase's task P2-4 shipped a grant queue for outside writes, so "outside is denied" in the permissions page was never true of the code; asking is the same behaviour with a name, and a policy that really means *never* sets `outside_workspace = "deny"`. A write inside is **allowed** rather than asked about because the engine phase (P2) has no interface to ask with: a broker that asked would leave every headless agent unable to edit, which is the one thing it is for. `[policy] default = "ask"` is the shipped answer once a client can show the dialog.
    **The `Grants`/`PendingWrite`/`GRANT_TIMEOUT` from the engine phase's P2-4 are gone.** The filesystem now asks the broker, so a read is audited and a rule can refuse it — before that, it could only compare a path with the root. The session classifies a `session/request_permission` by the agent's own `ToolKind` plus its first location, answers with the agent's own option id for the decision (an agent that called its allow option `yolo` receives `yolo`; `AllowOnce`/`AllowAlways`/`Reject*` are matched, not renamed), and cancels the request when the agent offered no option of the kind the decision needs, because approving something nobody offered is not ours to do. Every answer is recorded as a `notice`: `Permission granted` at info, `Permission request denied` at warning, with who decided (`user`, `policy:<id>`, `default`, `session`, `timeout`, `unattended`) in the description. A session with no broker still refuses everything with the agent's reject option, so an unconfigured session cannot imply a grant; `SessionOptions::fs` supplies the filesystem's broker for callers that do not set one. A rule may be scoped to an agent, so the subject carries one: `SessionOptions::agent` is filled from the spec the supervisor started, and a rule naming the manifest's `id` therefore matches the agent that is actually running.
  - **Tests:** nineteen in `permission.rs` (the two glob forms and case folding, first-match-wins with its rule id, a rule needing every constraint it names, the shipped defaults, the documented `[config]` shape, a misspelled decision, an allow and its audit row, a denial that never becomes pending, an inside write needing no person, an ask published with three options and answered once, `allow always` covering the next identical request but not a different path, nobody listening, an expiry that is no longer answerable, and the per-session audit order), fourteen in `fs.rs` (the engine phase's task P2-4 set, with the write tests split by policy: inside allowed and audited, an asking policy refused at once with nobody there, an outside write waiting for approval, a denying policy writing nothing, an expiry), three new in `session.rs` (classification from kind and location, an allow selecting the agent's option with the notice naming the decider, an allow the agent never offered being cancelled), and three in `tests/process.rs` against the engine phase's P2-9 fixture: a write outside the workspace holds the turn while the test checks the file is absent and then writes it after the answer, a denial ends the turn with a refusal the agent can read, and a rule naming the running agent turns that agent's permission request into an allow (the audit says `policy:allow-mock` and the fixture reports the agent's own `allow` option).
  - **Open:** the loader exists — `acpilot-profile::Profile` reads a profile's `config.toml`, and `acpilotd --profile <dir>` puts that policy behind the permissions routes (P3-2) — but a profile *name* resolving to a directory is the profiles phase's P4-2, so a caller still spells the path. The audit lives in memory: the service phase's P3-3 `audit` table is the first thing that keeps it. `GET /v1/permissions` is served (P3-2) but lists pending requests; the audit is not on the wire yet. Rules cannot be reloaded without rebuilding the broker, and a running session holds its `Arc`. Terminal requests reach `Ask` with a registry behind them since the engine phase's task P2-5, so the answer is followed by a real PTY. An `fs/*` callback's audit row has no agent on it: one `Fs` serves every session on its workspace, so the id would be a guess — the session's permission requests do carry theirs.
- [x] **P2-7** `acpilot-agent::pty_agent`: the program-as-agent adapter from the design phase's task P0-2, behind `transport = "pty"`; ship two built-in parsers (`plain-transcript`, `ansi-transcript`), a shipped `freebuff` profile as the reference case, and an escape hatch `parser = "script:<path>"` later. — **done 2026-11-02**
  - **Result:** `acpilot_agent::pty_agent` is a `PtyAgent` and a `transcript` function. The
    driver starts a `pty` spec through `Host::spawn_pty`, so an SSH workspace opens its
    agent on the remote box without this module knowing, and it owns the four things the
    design phase's task P0-2 found every profile would otherwise repeat: terminal query
    answers (`CSI ? u`, `CSI > 0 q`, `CSI > c`, `CSI c`, `CSI 6 n`, `CSI 5 n`, `CSI 18 t`),
    the two-write submit (`text`, the profile's `submit_delay_ms`, then `\r` in its own
    write, because `text\r` in one write is one paste and the box never submits), bracketed
    paste framing, and screen capture at the boundary rather than after `exit` — both
    measured programs run on the alternate screen and leave nothing behind.
    **The sentinel is the turn boundary, the idle timeout is the backstop.** A sentinel is
    only accepted once it has gone away since the prompt was submitted, because it is on
    screen before the prompt is typed, and it must hold still for 150 ms, so a program that
    redraws its input row mid-turn cannot end a turn on the frame before the answer. The
    profile's `idle_timeout_ms` still ends a turn when the sentinel never comes back, and a
    `TURN_DEADLINE` catches a program that animates forever and therefore never goes quiet.
    **A turn is a transcript, not a screen.** `transcript` cuts everything at and below the
    sentinel row (input box, status bar, Freebuff's ads), treats the last row repeating the
    prompt as the user's own line, opens a thought block on `• Thinking` and closes it when
    a row is indented no further, drops spinner rows and horizontal rules, and pushes
    consecutive rows with the same author into one `Message`. `Turn` keeps the raw screen
    beside the messages, so a program that changes its layout is a diff rather than a
    mystery. Two parsers ship: `plain-transcript` (text) and `ansi-transcript`, which
    re-renders each cell's fg colour, bold, italic, underline and inverse as SGR runs so the
    thinking/answer distinction survives into a client.
    **The escape hatch is refused, not missing.** `parser = "script:<path>"` is still
    accepted by the loader — it records a path — and `PtyAgent::start` refuses it by name,
    with the shipped parsers in the message: running a user's script is the extension
    policy's decision (D18), not a side effect of starting an agent. A spec of any other
    transport is refused by name too, which is the same rule the supervisor follows in the
    other direction.
    **Tests:** seven in the module (the Freebuff and Claude screens from the P0-2 note
    verbatim, the ANSI parser keeping colour and closing its run, a missing sentinel still
    yielding the answer, a prompt the program never echoed), and four against a real
    process on a real PTY (`tests/fixtures/tui_agent.sh`, a shell script whose input row
    leaves and comes back): a turn ending on the sentinel with the echo, thought and answer
    in order, the idle backstop ending a turn whose row never returns, an ACP spec refused
    by name, and a `script:` parser refused rather than run. Windows runs the ConPTY path in
    `acpilot-host` but has no runner here, recorded rather than hidden — the same gap as the
    engine phase's task P2-2.
  - **Open:** nothing in the daemon dispatches `transport = "pty"` here yet. The
    supervisor still refuses the transport, and a session that carries these turns over
    `GET /v1/sessions/{id}/events` is the wiring that comes next: `Turn` would become the
    same `SessionEvent` stream an ACP turn produces, which is why the transcript is
    messages and not free text. Startup gates (Claude's trust dialog, Freebuff's
    "subdirectory" modal) have no manifest field yet, so `PtyAgent::send` is how a caller
    answers one; a profile field is a schema change and therefore a `agents-v2.json`.
- [x] **P2-8** `acpilot-agent::transcript`: append-only `session.jsonl` (`events`, `grants`, `meta`), reader for replay, compaction into sqlite later. — **done 2026-10-25**
  - **Result:** `acpilot_agent::transcript` is a writer and a reader for one JSON Lines file per conversation. `Transcript::create` opens with `create_new`, so an existing transcript is refused rather than truncated: if two conversations shared a file, one that neither reader could untangle, append-only would be a lie. The first line is `meta` (version, session, workspace, agent, created_at); `event` lines are the same `SessionEvent` the stream carried, sequence and all, so `replay(path, after)` has exactly the contract of `GET /v1/sessions/{id}/events?after=`; `grant` lines are permission decisions flattened to the words a person reads (`policy:allow-workspace`, not an enum with a rule id inside it), with paths made lossy rather than failing the write over bytes a log cannot spell. A record is one `write_all` of `line + '\n'` on an `O_APPEND` file, so a crash can only ever leave a partial *last* line — `read` stops there and keeps everything before it, while a corrupt line in the middle is an error naming its line number. Nothing is `fsync`ed per record: a turn is thousands of events, and a process crash loses nothing anyway.    **The daemon writes them:** `acpilotd` gives each session
    `<data>/profiles/<id>/sessions/<session>/session.jsonl` (`ACPILOT_HOME` moves it with the
    rest of Acpilot's state) and appends every recorded event, with the broker's new audit rows flushed at the end of each turn (the cursor is the audit sequence, so a second conversation's grants are never written twice). A transcript that cannot be written is one warning per session, not a failed turn. `next_id` now skips an id that already has a transcript directory, so a restarted daemon's first conversation does not land on top of a stored one — which is what "never reused" claimed and did not do for a deleted session. **Tests:** five in `transcript.rs` (meta first and never rewritten, replay after a sequence, a grant keeping its decider, a torn tail costing only the last record, a corrupt middle line naming its line), and two in `acpilotd` (a session's events and grants read back from its file, and a stored transcript keeping its id from being reused).
  - **Open:** nothing reads a stored transcript back over the API yet — the file survives a restart, but the session list does not, so reverting to the service phase's task P3-7 (SQLite) is what makes a past conversation reachable. Compaction is the same item.
- [x] **P2-9** Test fixture: `crates/acpilot-agent/tests/fixtures/mock_agent.rs` — a tiny ACP agent (using the SDK's `Agent` trait) that can be told to stream N chunks, request a permission, request a file write, open a terminal, and hang. — **done 2026-10-23**
  - **Result:** the fixture is a **process**, not an in-process helper, because the gap it was
    written to close was the wiring only a child has: a supervisor's two pipes, taken once, and a
    process that dies when the session does. It is built as `acpilot-mock-agent` (a `[[bin]]` in
    `acpilot-agent` with `test = false`, so `cargo test` builds it and the tests name it through
    `CARGO_BIN_EXE_` rather than guessing a target directory) and speaks ACP over real stdin and
    stdout. What it does comes from the prompt text — `stream 3`, `permission`, `fs`, `terminal`,
    `hang`, anything else echoes — so a test needs no argument and no environment variable. What it
    *heard* comes back as a `Notice`: the client is the only side a test can observe, and a fixture
    that decided the outcome and kept it to itself would be asserting nothing. Requests to the
    client are sent from a task spawned on the connection, because awaiting one inside an incoming
    handler deadlocks the dispatch loop (the SDK says so on `block_task`, and the first version of
    this file proved it). The in-process mock in `tests/session.rs` stays where it is: a channel can
    be observed from both ends, which is how the cancel test reads what the agent saw.
    `tests/process.rs` has the five tests this buys: three chunks in order with seq 1..=3 and the
    elapsed time asserted under 200 ms (the DoD's budget, reported with the measurement on failure),
    a permission request answered with the agent's own `reject_once` option with both the refusal and
    the agent's report as events, `fs/*` and `terminal/create` refused, a hung turn that stays
    pending and still leaves the session usable for the next one, and a dropped session taking its
    child with it (Linux, by pid).
    **It found a real defect on the first run.** A request for a method this client does not
    implement was left *unanswered*, so the agent blocked on it forever: `fs/read_text_file`,
    `fs/write_text_file` and `terminal/create` now get a `MethodNotFound` naming the method, which
    the engine phase's tasks P2-4 and P2-5 replace with the real answer. Not advertising a capability does not stop an agent
    asking for it, and a request has a response or it is a hang.
  - **DoD:** a `session_smoke` test that prompts the mock agent, receives streamed chunks in order,
    answers a permission, and asserts the grant appears in the audit log — under 200 ms.
    **Met except the audit line:** there is no audit log to assert against until task P2-6 of the engine phase owns the
    broker — the "grant" this DoD expects recorded is that task's decision. What exists now is the
    refusal path, and it is asserted end to end.

---

## Service phase (P3) — Daemon + API (≈10 days)

- [x] **P3-1** `acpilotd` bootstrap: config (`figment`, layered per the profiles phase's task P4-2), `tracing` (JSON to file + pretty to stderr), `--foreground`, socket binding (`$XDG_RUNTIME_DIR/acpilot/acpilot.sock`, `\\.\pipe\acpilot-$USER` on Windows, TCP `127.0.0.1:7777` opt-in), pidfile + single-instance lock.
  - **Started 2026-10-24:** the socket transport is ADR 0004 §3's step 2, and it landed with the client so the product was never half-moved. `acpilotd` binds `$XDG_RUNTIME_DIR/acpilot/acpilot.sock` (`$TMPDIR` on macOS) by default, creating the directory `0700` and the socket `0600` — the filesystem is the access control, which is the only reason "a local request needs no token" is true. A path another daemon still answers on is refused (`AddrInUse`, naming the flag to move it); one left by a killed daemon is removed and the log says `replaced_stale_socket=true`, which is what makes a crash recoverable without instructions. `--socket <path>` moves it, `--addr <host:port>` is the opt-in TCP listener, both at once is an error rather than a precedence rule, and `SIGTERM` as well as Ctrl-C removes the socket on the way out — a service manager that leaves a socket file behind makes the next start look like a crash. The client needed no new HTTP stack: `reqwest` 0.13 has `ClientBuilder::unix_socket`, so `Client::new` takes either a URL or a path and `--api-url`/`ACPILOT_API_URL` accept both. Defaults live in one place (`acpilot_host::default_endpoint`), so a client's probe and a daemon's bind are the same string by construction. Still open from this item: `figment` configuration, `--foreground`, the pidfile, and the discovery metadata under `daemons/<name>.json`. The bearer token on `--addr` was the last of them and is done — see P3-2 below. The Windows named pipe is P10-5's, so that platform defaults to loopback HTTP for now.
  - **Result (2026-11-03):** the bootstrap is complete. Settings are a `figment` cascade —
    the user's `config.toml`, then the profile's, then the flags — read as a `[daemon]`
    table (`socket`, `addr`, `workspace`, `profile`, `database`, `pidfile`, `foreground`)
    by `acpilotd::config`. A missing file *is* the defaults, a broken one names the file and
    line, and a flag that was typed beats a file edited months ago; there is deliberately
    no environment provider, because `--addr` and `--profile` already have one in `clap`
    and a second spelling is a variable nobody can find in either place. `--foreground` is
    not a fork — the daemon never forks — it is "stderr only": the default also appends
    JSON to `<data>/logs/acpilotd.jsonl`, which is what a bug report reads, and the flag is
    what a service unit sets when the journal owns the log. **Single instance is the
    endpoint, not the file.** A socket path or a port cannot be bound twice, so the kernel
    already refuses the second daemon; the pidfile (`<runtime>/acpilotd.pid`, `0600` in the
    `0700` runtime directory) turns `EADDRINUSE` into "pid 4123 is already serving …".
    There is no `flock` on purpose: a lock file left held by a process that crashed in a
    container or on a network filesystem cannot be recovered, and the pidfile's staleness
    test — does anything answer on the endpoint — is exactly as durable as the thing it
    guards. A stale file is replaced, and a clean exit removes it.
    **Open:** the `daemons/<name>.json` discovery metadata ADR 0004 §2 lists is not written
    yet, so a client still probes the default endpoint rather than reading a registry of
    them; the Windows transport is the named pipe (P10-5), and until then that platform
    starts on loopback HTTP.
- [x] **P3-2** axum router with the endpoints from `docs/api.md`; `tower-http` `TraceLayer`, `CompressionLayer`, `CorsLayer` (web only); `--token` bearer auth for non-loopback binds (`argon2` stored hash).
  - **Progress 2026-11-03:** `WS /v1/sessions/{id}/stream?after=N` is served: the SSE feed's own `SessionEvent` frames over a socket, replayed from the ring and then followed live, a stored conversation replayed and closed the way its SSE stream ends, a missed broadcast announced as `{"type":"resync","latest_seq":N}` rather than silently skipped, and pings keeping an idle socket alive. Both refusals (`404` for an id neither live nor stored) are the API's envelope *before* the upgrade. Three tests drive a real listener and a real upgrade, since the handshake is most of what the route is. **Mode is served (2026-11-03):** the engine grew the caller ACP was missing — `Session::set_mode` sends `session/set_mode` and follows the agent's answer, and the modes the agent advertised at `session/new`/`session/load` are offered as `Session::modes()` in the API's own `ModeState` shape — and `POST /v1/sessions/{id}/mode` serves it. The daemon caches the advertised list, refuses an id the agent never offered as `400 invalid_request` with the alternatives in `details`, refuses an agent that offers no modes, an ended session and a turn in flight as `409`, and forwards an accepted switch to the session's owner task, which is where a mode change has to happen because only the task holding the `Session` may await it. The agent's own `mode_changed` events update the cached mode, so a second client's picker is right after the first switched; a route test drives a real fixture agent that advertises `ask`/`code`, switches to `code` and refuses `yolo` with the two it offers (`crates/acpilotd/tests/mode.rs`). **Trust is served, and the item is done (2026-11-03):** `POST /v1/agents/{id}/trust` records the SHA-256 of the program the agent's command runs as an `agent_pins` row (schema 2, `migrations/0002_agent_pins.sql`), and `GET /v1/agents` compares that pin with the file on disk, so a replaced binary reads `untrusted` until the route approves the new one — `missing` wins over `untrusted`, because nothing is there to approve. The route answers the agent's own summary, `400` for an agent with no program this host can resolve, `404` for an id the profile does not declare, and `409` for a daemon with no store, since a pin recorded there would be forgotten. Tests: `crates/acpilotd/tests/trust.rs` seeds a stale pin, sees `untrusted`, approves, and sees `available` with the pin replaced and the route in the served document; the store has its own replace-not-accumulate test. The endpoints in the frozen list that this item does not serve belong to other phases: the `/v1/profiles*` routes are P4-2's, and `/v1/workspaces` arrives with workspaces.
  - **Started 2026-10-24:** the token half is served, for a TCP listener rather than for a non-loopback one: a port does not inherit the socket's filesystem boundary, so it does not inherit the exemption either (ADR 0004 §3). 32 bytes from the system source, hex, written to `$XDG_RUNTIME_DIR/acpilot/token` `0600` and reused across restarts so a client is not re-taught a secret every launch. The client is given the token rather than looking it up — `Client::with_token`, with `acpilot tui --token` / `ACPILOT_TOKEN` / the file resolved in the binary that has a user — so a library call cannot mean two things in two processes. The file handling moved to `acpilot_host::token` when `acpilot token rotate` arrived: the daemon reads the file per request rather than at startup, so a rotation applies on the next call and nothing restarts, which is the only kind of rotation anyone performs on a token they think leaked. The constant-time comparison moved with it. **Not hashed with `argon2`** as this item first proposed, and the reason is worth recording: hashing protects a secret stored where someone can read it, and this file is already readable only by its owner — a hash would add a second secret that also has to be protected, and no protection. That changes if the token ever moves into `config.toml` (P4-2), where a hash is the difference between a leak and a leak of a verifier. The middleware compares in constant time, accepts `bearer` in any case (the scheme is case-insensitive; the token is not), and answers `401 unauthorized` in the standard envelope. A client that gets a `401` from its probe now reports "refused the token, it is in …" instead of "no daemon" — the difference between editing a file and starting a second daemon. The socket listener deliberately requires nothing. `/docs` is the one route on a TCP listener that answers without a token — a browser cannot attach a header to a typed address, and the page is where the token gets pasted — so the page asks for it in a field and sends it on the contract fetch and on every "Try it out" call, keeping nothing in web storage. Still open here: the `tower-http` layers, `CorsLayer` for the web phase, and the `argon2` path for a token that lives in configuration.
  - **Started 2026-10-22:** `GET /v1/agents` serves an injected `acpilot_agent::Registry` with
    `AgentStatus` from `acpilot_agent::supervisor::availability` (a `PATH` lookup on the daemon's host,
    never a spawn); the wire type is unchanged and the path is merged into the served OpenAPI document
    from the handler's own metadata. With no profile loaded the list is empty — the daemon has no
    profile resolution yet, and an empty list is the honest answer rather than a `404` for a profile
    that does not exist. A second test binds a real ephemeral port and fetches `/v1/agents` with
    `reqwest` against a `router_with(AppState::with_registry(...))`, so the socket, the JSON and the
    `PATH` lookup are exercised the way the CLI will use them, not only through `oneshot`. Still open
    here: every other route, the tower layers, and token auth.
  - **Started 2026-10-23:** `GET /v1/permissions?status=pending[&session=]` and `POST
    /v1/permissions/{id}/resolve` serve the broker to a client that did not raise the request. The
    broker is `AppState::with_broker`, one per daemon, so the list, the answer and the audit are one
    of each; a request that no broker exists for lists as empty and resolves as `404`, the same
    honest-empty answer `/v1/agents` gives without a profile. `ApiError` grew field-level `details`,
    and `AcpilotError::InvalidRequest` is the `400 invalid_request` the error taxonomy had documented
    but the enum could not spell. Idempotency is the daemon's to keep, not the broker's: the broker
    answers once and forgets, and the API promises the same body for a retried `resolve` and a `409`
    for a *different* option, so `AppState` remembers each decision by id. The daemon's broker has no
    deadline, because the contract is that a request stays pending until it is resolved — `ASK_TIMEOUT`
    is for a session with no client at all, which a daemon with this route is not. `acpilotd --profile
    <dir> --workspace <dir>` turns a profile's `[policy]` into that broker (`acpilot-profile` reads the
    file, `state_for_profile` resolves the root and builds it), and both flags are logged at startup
    with the rule count. Fourteen tests in `tests/permissions.rs`: the list's shape (options, kind,
    session, timestamp), a resolve that reaches the agent's side of the wait and lands on the audit
    log, an idempotent retry with an identical body, a different option as `409`, an unknown id as
    `404`, an unknown option as `400` with the allowed set in `details`, the session filter, a status
    v1 cannot list as `400`, a daemon with no broker, a profile's rule deciding and naming itself,
    a missing profile failing the startup, the OpenAPI paths, and the whole thing over a real socket.
    Checked by hand too: `acpilotd --profile <dir>` logs `rules=1` and answers both routes with the
    documented envelopes. Still open: `X-Acpilot-Profile` and session close denying pending work —
    `acpilot_agent::DecidedBy` has no `close`, because there is no session lifecycle in the daemon to
    close one. The decision ledger grows for the life of the process; the service phase's P3-7 audit table is where a
    bounded record belongs, and the ledger should read from it rather than grow beside it.
  - **Started 2026-10-23, later:** `GET /v1/events` is the announcement half of the service phase's task P3-3. The broker
    already broadcast every new request (`Broker::subscribe`); the route turns that channel and a 15 s
    clock into SSE frames — `permission` with `{"type":"requested","request"}` and a per-connection
    `id`, `heartbeat` with the latest id, and `resync` when the client fell further behind than the
    announcement channel keeps (the recovery is to refetch the pending list, which is why nothing is
    replayed). A daemon with no broker keeps the stream open and quiet rather than closing it: a
    closing stream sends every client into a reconnect loop against a daemon that is healthy. The
    stream is profile-wide rather than per-session because there is no session lifecycle yet for a
    client to name — `docs/api.md` now says so, since the pending list it pairs with is already
    profile-wide. Four tests in `tests/events.rs`: a request raised after the client connected arrives
    as a frame with the documented payload over a real socket (the client never polls), the no-broker
    stream answers `200 text/event-stream`, the route is in the served OpenAPI document, and the
    broker announces one request once. `--profile` also loads the profile's `agents.toml` now, so
    `GET /v1/agents` answers beside the policy: no file means no registry (the daemon does not write
    one into the profile), a file that does not load fails the startup like a broken `config.toml`,
    and the keyring namespace is the directory's last segment (`Profile::name`). Still open: the
    registry is loaded, not watched — an edit to `agents.toml` reaches a running daemon only after a
    restart.
  - **Started 2026-11-03:** the layers are in and the routes are not all there. `TraceLayer` gives every request one span, `CompressionLayer` compresses JSON above 1 KiB and is told not to touch `text/event-stream` (a compressed stream is a stream that arrives when the compressor decides), and `CorsLayer` is applied only when `[daemon] cors = true` — off by default, because the page is same-origin and Vite proxies `/v1`, and a permissive layer on a token-guarded TCP listener lets any page that learns the token read every stream. Four tests in `acpilotd/tests/layers.rs` pin exactly those three claims. **Open:** "the endpoints from `docs/api.md`" is still not true: `POST /v1/agents/{id}/trust`, `POST /v1/sessions/{id}/mode` and `WS /v1/sessions/{id}/stream` are documented and have no route; the box stays unchecked until they exist or the document stops promising them.
- [x] **P3-3** Event bus: per-session `tokio::broadcast` + monotonic seq; `GET /v1/sessions/{id}/events` as SSE with `Last-Event-ID` replay from the transcript (reconnect-safe). Include a heartbeat every 15 s, and answer an un-replayable id with `event: resync` carrying the latest seq instead of pretending to catch up (`docs/api.md`). Pending permissions are state, not history: the client fetches `GET /v1/permissions?status=pending` on connect and the stream only announces new requests.
  - **Started 2026-10-23:** the state half is served (see the service phase's task P3-2): the pending list and the resolve route are the two calls a reconnecting client needs, so the part of this item that does not depend on SSE exists. `GET /v1/events` now announces `permission.requested` with a heartbeat and `resync` (also the service phase's task P3-2), so the polling loop `docs/api.md` rules out is gone for permissions. Still open: the *session* stream (`GET /v1/sessions/{id}/events`), replay from the transcript with `Last-Event-ID`, the per-session monotonic `seq`, and `permission.resolved` — the broker does not broadcast decisions, so a client that watches another client resolve still refetches the list.
  - **Result (2026-11-03):** the session stream, its per-session monotonic `seq`, transcript replay from `Last-Event-ID`, and the state-not-history rule for pending permissions were already served; the missing half was the answer. `Broker::answer` now broadcasts `(request id, option)` to `subscribe_resolved`, after the decision is delivered rather than before (a frame saying "decided" for a decision nobody received would close a dialog over a question still pending somewhere else), and `GET /v1/events` carries it as `event: permission` with `{"type":"resolved","request_id","option"}`. `acpilot_client::ProfileStream` grew a `Resolved` variant, and the TUI refetches the pending list when it sees one, so a second window that was showing the question stops showing it. The acceptance test asserts the frame arrives for the request it resolved.
  - **Open:** a decision the *policy* made is not announced, because it never appeared on the pending list — there is no dialog to close. The profile stream still does not replay, by design: requests are state, and a client that missed one fetches the list.
- [x] **P3-4** `POST /v1/sessions/{id}/prompt`: idempotency key, returns `202` + `turn_id`; stream deltas on SSE. `POST .../cancel` maps to ACP `session/cancel`.
  - **Result (2026-11-03):** the prompt route already answered `202` with `PromptAccepted { session_id, turn_id, first_seq }` and `cancel` already mapped to ACP `session/cancel`; the missing half was the key. `Record` keeps the acceptance per `idempotency_key`, and the check happens **before** the busy test — a client that retries the request it just sent must get the same body even though that answer started a turn which is in flight by then. A different key while a turn runs is still `409`, which is the state a UI has to show; the same key after the turn ends is still the original body, so a retried prompt cannot start a second agent run. One unit test pins the memory, and the acceptance test exercises the route without a key.
  - **Open:** the keys live in the process. A daemon restart forgets them, and a retried prompt then becomes a new turn — recording them in the session's database row is the next step, and it needs the session lifecycle before it means anything.
- [x] **P3-5** Files API: `GET/PUT /v1/files` with workspace-relative paths, ETag (`mtime+size+hash`), `If-Match` for optimistic concurrency, 10 MiB cap, binary detection. Path traversal tests.
  - **Started 2026-10-24:** `GET /v1/files?path=`, `GET /v1/files/list?path=` and `PUT /v1/files` are served. The etag is `mtime-size-hash16`: the first two make a change visible without reading the file, the hash catches an edit that preserved both. `if_match` absent means create (and an existing file is `409`), present means replace only if it is still that version; neither is retried or resolved by the daemon. Traversal is refused in two independent ways rather than one: components are checked before joining (`..` is a `400`, not something to resolve, so the answer does not depend on whether the directory it climbs out of exists), and the resolved path is compared against the canonical root, which is the only check that catches a symlink inside the workspace pointing outside it (`403`). A directory is `409` naming the list route, and a file is `409` naming the read route, because "you asked the wrong question" is more useful than an empty answer. Binary is `400` on invalid UTF-8 *or* a NUL byte (a UTF-16 file is valid in the bytes it shares), the 10 MiB cap is checked before and after the read, and a missing parent directory is `404` — the route saves files, it does not build trees. Fifteen tests: the read/etag round trip, a directory, three spellings of `..`, an absolute path, a symlink escape, binary content, the cap, listing shape and sort order, listing a file, create/replace/conflict/stale-token/missing-file writes, a write into a missing directory, a write that escapes, unknown and absent workspaces, and the OpenAPI paths. Still open: no delete, no create-directory, no watch (the editor phase, P6, will say what a save needs), and no `acpilot` verb until the command-line phase (P5).
  - **Result (2026-11-03):** the read/list/write half was already served with the `mtime-size-hash16` etag and two independent traversal guards; this added the two operations the editor actually needs and kept the same rule for both. `DELETE /v1/files?path=` removes a file and refuses a directory (`409`: deleting a tree is a decision about somebody's day, not a path operation), `POST /v1/files/directory` makes a directory **and its parents** because a new-folder dialog names the folder, and it resolves the deepest existing ancestor before creating anything — a symlink in the middle of the path is how `create_dir_all` lands outside the workspace. Eight tests, including the symlink escape, the `../` refusal, and the recursive-delete refusal.
  - **Open:** no watch — a save is what the editor phase (P6) will say a watcher is for, and a daemon polling every workspace file on a timer is not it. No recursive delete by design.
- [x] **P3-6** Terminals API: create/attach (`WS /v1/terminals/{id}/attach`), resize (cols/rows), detach-without-kill, replay last screen on attach (from `vt100` state).
  - **Started 2026-10-24:** `POST /v1/terminals` starts a PTY and returns the summary once the process is running, so the id it hands back is attachable immediately; `GET /v1/terminals?session=` lists them. The terminal is a [`vt100::Parser`] fed by the thread that pumps the PTY, and a pane's replay and its subscription are taken under one lock — screen first, then subscription would drop whatever arrived in between, subscription first would repeat it. Replay is `contents_formatted()`, i.e. the escape sequences that reproduce the current screen, sent as the binary frame `attached.replay_bytes` announces, so a pane opening on a command that finished two minutes ago shows what it printed. Binary frames are bytes in both directions and text frames are control (`resize`, `detach` from a client; `attached`, `exit` from the daemon) because a shell can print `{"type":…}` and the two must not be confused. A `cwd` is resolved against the workspace and refused outside it (`403`); a zero dimension is `400` before anything is spawned; a command that will not start is `500 io`, naming the command. Closing the socket never ends the process — that is what "detach without kill" means — and a pane that stops reading is closed with an error code rather than queued without bound, which costs it one screen to reattach. The default shell lives in `acpilot-host`'s platform files (`$SHELL`, else `sh`; `%COMSPEC%`, else `cmd.exe`), so the daemon has no branch of its own. Nine tests: six route tests (empty list, no workspace, zero size, args without a command, unknown session, missing size) and, against real PTYs, a late pane's replay, typed bytes, a resize that `stty size` reports, a pane leaving without ending the process, a refused zero dimension, and the list's shape.
  - **Started 2026-10-25 (an agent's terminals are panes too):** the agent side keeps its ring for `terminal/output`, but a pane needs the bytes as they arrive, somewhere to put a keystroke, and a wake-up when the program ends, so `acpilot_agent::terminal::TerminalHandle` hands over exactly those: a backlog-and-subscription pair taken under one lock (the pair is what makes a replay gapless), a write, a resize, a kill, and an exit watch. `Terminal::adopt` builds the same `vt100` screen and the same attach machinery over that handle, so `agent-terminal-1` appears in `GET /v1/terminals?session=` and is attached through the same socket. It is the same PTY, not a copy: what a person sees and what the agent polls cannot disagree, the agent's ring is untouched by a keystroke, and the process stays the agent's — the pane ends when it ends. The daemon mirrors at boot (`AppState::mirror_agent_terminals`), adopting each terminal as it opens and filing it under the session id a client holds — the agent's ACP id is mapped back through `Sessions::id_for_acp`, a scan rather than a second index that would have to stay in step with creation, removal and a failed start — and a session it cannot map leaves the pane **sessionless** — `session_id: null` — rather than filed under an id no session resolves, so `GET /v1/terminals` with no filter lists it and a client can still offer it.
    **Two races the pump has to get right, both found by the tests.** A program that ended before the pane existed has already recorded its exit, so the loop checks for one at the top of every pass instead of waiting for a change to a value that is already there (that hangs forever); and because the exit and the program's last bytes can be ready at once, the pump drains the queue before closing, or a `select!` that picks the exit draws the screen without the program's final line. The handle is dropped before the pane reports itself over, so `alive: false` means there is nowhere left to type — and `write` says so instead of buffering into a closed PTY. **Tests:** eight, in `acpilotd/tests/agent_terminals.rs` and `acpilot-agent/tests/terminals.rs` — the announcement with what the terminal printed, a keystroke reaching the agent's process, the pane ending when the program does, a pane adopted after the program ended still showing its output and hearing its exit code, the daemon mirroring on its own, and `terminal/kill` through ACP ending the program a watcher sees. They spawn `/bin/sh`, so they live in `tests/` where a platform branch is allowed; the workspace's boundary test is why none of this is in the module's own test block.
  - **Open:** no HTTP resize or kill route on a pane (the WS control frame is the resize; ending an agent's terminal is the agent's `terminal/kill`), and no closing of a session's terminals when the session is deleted. A pane's replay is still only the visible screen (`SCROLLBACK` is zero in the daemon), so a client's history begins when it attaches — the client keeps its own ten thousand lines (P6-10). The client half is served: `acpilot_client::terminal::Terminal` upgrades the attach over a socket or plain TCP and speaks both frame kinds, and the TUI draws it — see task P6-10.
  - **Result (2026-11-03):** create/list/attach, replay and agent terminals were already served; this closed the three ways a pane ends up unmanageable. `POST /v1/terminals/{id}/resize` relays a size for a pane with no socket yet (a restored layout), `DELETE /v1/terminals/{id}` ends the program and forgets the pane, and deleting a session closes its terminals — a shell nobody can list is a process nobody can find, which is the leak that follows from `terminal/release` being optional in ACP. A pane of an **agent's** terminal is refused by `DELETE` with `409`: that process belongs to the session, and `terminal/kill` over ACP is its owner's way to end it, so HTTP does not become a second owner. Tests: a real `/bin/sh` created, resized to 100×30 and deleted over the router, and both routes answering `404` for an unknown id.
  - **Open:** scrollback is still zero, so an attach replays only the visible screen (the client keeps its own history, P6-10), and an agent's pane is ended by the agent rather than by this daemon.
- [x] **P3-7** SQLite: `migrations/0001_init.sql` (`workspaces`, `hosts`, `agents`, `sessions`, `events`, `grants`, `terminals`); `rusqlite` with `bundled`; WAL; `PRAGMA foreign_keys=ON`; migration runner on boot; retention job (events older than 30 days compacted). One database
  per profile (P4-4), so migrations run once per open profile — keep them idempotent.
  - **Result (2026-11-03):** `acpilot-store` is the crate, `migrations/0001_init.sql` the
    schema (`workspaces`, `hosts`, `agents`, `sessions`, `events`, `grants`, `terminals`),
    and `acpilotd` opens it on the first request that needs history, marks every session a
    previous process left open as `closed`, and writes each session row, event and permission
    decision as it happens. One database per profile (`Profile::data_dir()/profile.sqlite`), so a client's conversation
    cannot sit beside a weekend project's; a daemon with no profile uses the shared data
    directory. `WAL`, `foreign_keys = ON` and a `busy_timeout` are set per connection, not
    hoped for per database. **The migration runner is 25 lines here, not
    `rusqlite_migration`:** that crate links its own `sqlite3` and the workspace pins
    `rusqlite`, which Cargo refuses (`links = "sqlite3"` twice). `PRAGMA user_version`, one
    transaction per step with the bump inside it, and a database newer than this build is
    refused rather than half-read. Retention is a deletion of events older than 30 days
    (`RETENTION_DAYS`), swept at boot and every six hours; grants are kept, because a
    decision is the audit and the transcript beside it is the copy that outlives the
    window. **The routes read it:** `GET /v1/sessions` merges stored sessions with live
    ones, `GET /v1/sessions/{id}` falls back to the store, and
    `GET /v1/sessions/{id}/events` replays a stored conversation from `after` and then
    ends, because a history has no live feed. `next_id` consults the stored ids as well as
    the transcript directories, so a restart cannot reuse an id a client still holds.
    Tests: eight in the crate (a second open is the same database at the same
    `user_version`; WAL and the foreign key are on; replay is ordered; a re-delivered
    sequence is an update; retention keeps the recent and the decisions; a status moves
    without rewriting the conversation; a grant keeps its rule) plus the acceptance test
    that restarts the daemon and reads the conversation back.
    **Open:** `terminals` exists and nothing writes it yet — a pane is a live PTY, and what
    survives is the session; grants are never compacted, which is the next schema's
    retention question rather than a bug; and a stored session can be read but not resumed
    (a prompt to one is `409`), because what "resume" means for an agent that keeps no
    state is the engine's and the models phase's decision, not the storage layer's.
- [x] **P3-8** Hosts API: `POST /v1/hosts` (`local|ssh|wsl`), connection test endpoint, capability report (can spawn? can read fs? latency).
  - **Result (2026-11-03):** the routes the contract listed and the daemon did not have. `GET /v1/hosts` lists the daemon's own host first, `connected` with every capability true — that is a fact about this build, not a probe, since the daemon is running there. `POST /v1/hosts` takes `{ kind, address? }`, refuses `local` (it is already listed) and a remote host without an address, and derives the id from the transport and the address so the same host twice is a `409`. A remote host is added as `connected: false` with **no** capabilities: an optimistic `true` would be a client offering to spawn an agent on a machine nobody has reached. Added hosts are written to the `hosts` table the schema already had and seeded back at startup, so a restart does not forget them. `POST /v1/hosts/{id}/test` answers for the local host and for `ssh`/`wsl` starts `acpilotd-helper` over the host's own transport and shakes hands, answering the protocol-1 capabilities as `connected: true` or `502 host_unavailable` with `transport` in `details`; returning `connected: false` there would be indistinguishable from a host that is merely asleep.
  - **Open:** latency is not reported. A handshake is one line each way, and a number from it would say more about where the helper runs than about the host. Remote hosts are reachable (2026-11-03): the test runs `acpilotd::helper::probe`, which starts the helper through `ssh -o BatchMode=yes <address> acpilotd-helper` or `wsl.exe -d <distro> -e acpilotd-helper` (the programs are `ACPILOT_SSH`/`ACPILOT_WSL` when they are not on `PATH`), so `connected` only becomes true when a helper answered in this process. What remains is reuse: each test is one helper, and a session that keeps one alive is the remote-workspace work P3-9 still lists.
  - WSL specifics, from the design phase's P0-5 `workspace` measurement (`site/src/content/docs/developers/measurements/wsl-helper.md`): discovery is one `wsl.exe -l -q`, and **absence must be silent** — no distro, a failing `wsl.exe`, or an empty list means no `wsl://` host, no prompt, no error; drop `docker-desktop`. That rule is already written and tested in the probe (`probes/wsl-helper/src/discovery.rs`, five real-process tests on both OSes), so the service phase's task P3-8 should reuse the code rather than restate the rule. A folder opened as `\\wsl.localhost\<distro>\...` becomes `wsl://<distro>` plus a Linux cwd (infer the distro from the path, don't ask). Spawn one helper per host and multiplex ids (0.1 ms per message vs ~125 ms per spawn), always with `--cd <linux path>` and an absolute helper path. Read files in-distro: the same 37 KB file costs 13.0 ms over UNC and 0.096 ms inside (136×), so UNC is for read-only browsing only.
- [x] **P3-9** `acpilotd-helper`: a 300-line stdio JSON-RPC shim that the daemon drops into a remote/WSL host and reuses for fs+PTY+spawn+LSP, so remote behaviour is identical to local. Static musl build, embedded in the daemon binary (`include_bytes!`), uploaded on connect with a version handshake.
  - **Result (2026-11-04):** the helper travels, and a far host is asked its own questions.
    A build given `ACPILOT_HELPER_BIN` embeds the binary (`build.rs` writes an empty file
    when it was not, so `include_bytes!` always has a path and `bundled()` turns the empty
    case into `None`); the first connection to a host writes it to
    `~/.local/bin/acpilotd-helper` with one `sh -s` — the bytes as base64 in a quoted
    heredoc, `chmod 755`, then a rename, so a helper that is running is replaced rather
    than truncated underneath itself — starts that copy with
    `sh -c 'exec "$HOME/.local/bin/acpilotd-helper"'`, and falls back to a helper already
    on the host's `PATH` when the write is refused: a read-only home is a machine
    somebody prepared by hand, not an unreachable host, and a failure names both attempts
    instead of the last one. It uploads once per host per process, because `Connections`
    only dials when nothing is live; `ACPILOT_HELPER_DIR` moves the directory, which is
    also the test seam that keeps a suite out of a developer's real `~/.local/bin`.
    `helper::Transport` replaced the `(program, args)` pair at every call site, so the
    commands for the three ways to reach a helper — on `PATH`, installed, installing — are
    built in one place (`hosts::remote_command` and its `Step`). The release workflow
    builds the musl helper before the daemon and sets the variable, so the packaged
    daemon carries one. Tests: the transport, the install and its reuse against stand-in
    hosts (`tests/helper_install.rs`, three), a unit test that the install script writes
    four thousand bytes — NULs, newlines and the heredoc's own delimiter among them —
    through a shell and back byte for byte, and the existing handshake suite on the
    low-level `probe_with`/`request_with` seam.
    **A remote tree knows what the far host knows.** `GET /v1/files/list` on a remote
    workspace asks `git status --porcelain=v2 -z` through the helper's `exec` and draws
    the same letters as the local listing — `acpilot_git::parse_status` became public for
    exactly that reason, because one parser is one answer — and a new `fs.ignored` method
    runs `git check-ignore -z --stdin` on the host for the hidden rows. `.git` is never a
    row, `include_ignored` shows a hidden one marked `ignored: true`, and a host that
    cannot answer — no `git`, not a repository, a helper from before `fs.ignored` — shows
    every file rather than losing rows or claiming it checked. One thing worth writing
    down: `-z` makes the separator NUL on the *input* as well as the output, so newlines
    there read as paths git never saw and return an empty list that looks exactly like a
    repository with no rules. Tests: three route tests over a stand-in host
    (`tests/remote_git.rs`) and two in the helper's suite against a real `git` repository.
  - **Open:** LSP over the helper is the language-intelligence phase's P7, not this
    layer's — the helper says so in `hello` (it lists `fs.*` and `exec`), and a client is
    only offered what the far side claimed. A PTY was on this list too and shipped as
    P8-6, which is where its result and its remaining gaps are written down.
    A remote `FileContent.marks` (gutter letters for one file) is still empty: it is a
    second `git diff` question nobody has asked. The Windows build carries no helper, so
    a Windows daemon reaches WSL only through one already installed in the distro (P9-3
    uploads it); `git` must be on the host for letters and hidden rows; and there is no
    watch on a remote workspace — polling is P8's.
  - **Progress 2026-11-04:** a workspace can live on a remote host. `GET/POST /v1/workspaces`
    records a host and an absolute root, and checks the root before it does: a local root is a
    `stat`, a root on an ssh or wsl host is an `fs.list` through the helper — which makes the
    workspace registry the first real caller of `Connection::request`, and a refusal says which
    side said no (`404` for a missing directory, `502` naming the transport, `409` for a helper
    that does not read files). Reading and listing that workspace's files goes through the same
    transport: `GET /v1/files` and `GET /v1/files/list` take the workspace's id and ask
    `fs.read`/`fs.list` with the root mailed onto a workspace-relative path, so a client that
    picks a remote workspace gets that machine's text and rows rather than this one's. The routes
    that walk the filesystem (search, grep, references, diagnostics) refuse a remote workspace by
    naming its host instead of answering about the wrong machine. Tests: six for opening a
    workspace, one over a stand-in `ssh` for the remote open, and four for remote read/list/path
    rules against a stand-in helper. **Second slice (2026-11-04):** writing, deleting and making
    a directory go through the same transport. `fs.remove` and `fs.mkdir` are the helper's two
    new methods, `PUT /v1/files` carries the workspace in its body, and a remote `if_match` is
    checked by reading the file again over the same transport — a create is a read that failed —
    so a stale token and an unasked overwrite are the `409`s they are locally. Removal answers
    `removed: false` for a directory rather than deleting a tree, and creation answers
    `created: false` for a path that was already there, because only the far side can tell
    "not a file" from "not found". Tests: three more in `remote_files.rs` over a stand-in that
    answers `fs.write`/`fs.remove`/`fs.mkdir`, and two in the helper's own suite for the two new
    methods. **Open:** ignore rules and git letters on a remote workspace; PTY and LSP over the
    helper; and the static musl helper below.
  - **Progress 2026-11-03:** the protocol half is served. `acpilotd-helper` is a held-open process speaking line-delimited JSON-RPC 2.0: `hello` answers this build's protocol number (1) and refuses another by number rather than half-answering, `fs.read`/`fs.write`/`fs.list` are the three operations `acpilot_host::Host` asks for, and `exec` runs a program with piped stdio and reports the exit code — absent when a signal ended it, so "exited 0" and "was killed" are not the same answer — with what it printed. A non-UTF-8 file is refused rather than lossily decoded, an unknown method is `-32601` naming it, and a line that is not a request is answered instead of dropped, because a caller waiting on a reply it will never get is worse than an error. Paths are spelled with forward slashes on the wire so one file has one spelling on two operating systems. Seven tests spawn the real binary and speak lines to it. **The daemon connects (2026-11-03).** `POST /v1/hosts/{id}/test` now starts the helper over the host's transport and handshakes with it: `crates/acpilotd/src/helper.rs` builds the transport command, writes one `hello`, reads one reply, and reports protocol 1's capabilities — or the reason it did not answer, as a `502` naming the transport rather than a stored `connected: false`. The handshake is version-checked from both sides, so a new daemon beside an old helper is refused by number instead of failing a call later. Tests: four for the daemon's half against standing-in programs (`sh` answering a canned handshake, answering another protocol number, answering nothing, and not existing), and the hosts route test now asserts the `transport` detail on an unreachable `.invalid` host. **A host's helper is kept (2026-11-03):** `helper::Connections` holds one connection per host, so testing the same host twice asks the helper that answered the first time instead of booting the transport again; a connection that stopped answering is dropped and dialled once more, which is what keeps a host that came back from reading as failed for the rest of the process. The stand-in test proves the reuse by exiting silently when it is started a second time, so only a kept connection can answer. **Still open in this item:** the PTY (`exec` is the half that runs; a terminal without `unsafe` needs the host crate's backend, which this dependency-light binary does not link), LSP proxying, the static musl build with the `include_bytes!` upload (so far the helper has to be on the host's `PATH`). **What the far side can do is its own answer (2026-11-03):** `hello` lists the methods the helper serves and `crates/acpilotd/src/helper.rs` turns that list into capabilities — `fs.*` is files, `exec` is programs, `pty.*` and `lsp.*` the two it has not grown yet — so a helper that gains a PTY is offered with one without a protocol bump, and one that does not offer `exec` is never a host to start an agent on. A helper from before the list gets protocol 1's files and programs; a helper that lists nothing offers nothing, because that is what it said. A test calls every advertised name so the list cannot promise what `call` does not serve. **A kept helper can be asked things (2026-11-03):** `Connection::request` writes one request and reads one answer off a reader thread whose channel gives every call a 20 s budget, checks the reply names the request it answers (so another conversation's answer is refused, not taken), and turns a refusal into `method: message (code -32000)` — the code the helper chose is kept, because -32601 and -32000 are different failures to a caller. `dial_within` is what lets a test prove the timeout with 300 ms instead of a hung suite.
- [x] **P3-10** Tests: `axum` route tests with `tower::ServiceExt::oneshot`; a live-server test that opens SSE and asserts ordered delivery; `insta` snapshots of all error bodies.
  - **DoD:** `acpilotd` runs headless, a scripted `curl` session (create → prompt → stream → permission → resolve) works, and SSE replay after disconnect loses no events.
  - **Result (2026-11-03):** `crates/acpilotd/tests/acceptance.rs` is that DoD as three
    tests over a real socket, with the mock agent as a child process. Create → prompt →
    stream → permission → resolve: the pending request is fetched, resolved with
    `allow_once`, the turn ends, the session returns to `idle`, and a second turn on the
    same session streams. Drop and reconnect: two events read, the stream dropped, and
    `Last-Event-ID` replay delivers the rest with every sequence exactly once. And the
    storage half: a daemon is stopped, a second opens the same directory, and the
    conversation is listed as `closed` with its events replayed and the stream ending.
    **One contract the test had to learn:** the broker refuses a request when nothing is
    subscribed (`DecidedBy::Unattended`), so a request only becomes pending for a daemon
    with a client on `GET /v1/events` — the test subscribes before prompting, which is
    what a UI does, and that refusal is why a headless daemon cannot park a turn forever.
    **Observed once (2026-11-19):** on a macOS runner `a_stream_replays_after_a_drop_with_no_gap`
    and `a_conversation_is_still_there_after_the_daemon_that_ran_it` ran to nextest's 300 s
    limit with no output while the rest of the suite passed, and a rerun of the same commit
    was green. Both waits in the file are bounded at 20 s, so the stall was outside them (a
    synchronous step holding the runtime, or a client call the file does not bound); it is
    recorded as a runner stall rather than a product fault, and a second sighting should be
    chased from those two tests instead of being rerun again.
    **Observed again (2026-11-19 → 20):** the second sighting arrived as a cancelled job
    rather than a timeout. CI run `44632199623` sat on `check (macos-latest)` from 22:49 to
    04:50 and was cancelled at the runner's six-hour limit with the test binary still alive;
    the job log names the step exactly — under `cargo test -p acpilotd --features docs`, where
    libtest has no per-test timeout at all, `a_stream_replays_after_a_drop_with_no_gap` and the
    scripted session passed in milliseconds and `a_conversation_is_still_there_after_the_daemon_that_ran_it`
    then said "has been running for over 60 seconds" and produced nothing for six hours. That
    is the same test nextest failed at 300 s, so the reading stands and gets sharper: the file
    had no bound that could fail, only waits that could hang. Every client call in
    `crates/acpilotd/tests/acceptance.rs` now goes through `within`, which panics in 20 s naming
    the call that did not answer, and the replay test stops its daemon the way the restart test
    already did instead of returning with a live session for the runtime to tear down. No
    assertion moved; the next sighting should name the wait instead of taking a runner with it.
    Note that the local reproduction attempt was flat: forty runs of the same test binary on
    Linux passed, so the stall needs the macOS runner and is not something this machine can
    be asked to show.
    **A third sighting, and the bound was the hole (2026-11-20):** CI run `44792451842` failed
    `check (macos-latest)` honestly this time — nextest's own `TIMEOUT [300.017s]` on
    `a_stream_replays_after_a_drop_with_no_gap`, with 1728 of 1729 tests passing. The file did
    bound every read, which is why nothing could name the wait: `next_event` wrapped each
    `stream.next()` in the 20 s patience and skipped heartbeat frames, so a stream that never
    produced the event it was waiting for but kept sending a heartbeat every 15 s reset the
    clock on every frame and the loop spun for the full 300 s with no output. Patience is a
    deadline for the whole wait now: the loop computes the time left against one `Instant` and
    panics with "the stream sent no event inside 20s", so a heartbeat skips the frame and never
    the deadline. Three local runs of the three acceptance tests pass.
    **And the bound reported it:** the next run (`44795408939`) failed the same test in 21.0 s
    with "the stream sent no event inside 20s" and 1728 of 1729 passing, so the stall is real
    and is the *first* read of a session's stream on that runner rather than the replay after
    the reconnect. The panic now names the read it gave up on (the test has five) and asks the
    daemon what the session is doing at that moment — a turn that never ran is `idle` with no
    events coming, a turn whose events exist but were not delivered is `busy` — because those
    two look identical from the socket and lead to different code. Nine local runs of the
    three tests pass since.
    **Open:** the `insta` snapshots of every error body are still unwritten (each route's
    suite asserts its envelope's fields instead), and the `curl` script the DoD names is
    the test rather than a checked-in shell script, because the client speaks the same wire.

---

## Profiles phase (P4) — Profiles & preferences (≈10 days)

A **profile** is a named identity bundle — `work`, `personal`, `client-acme` — with its own
agents, credentials, language servers, policy, and preferences. Profiles exist because those
things are *context*-scoped, not machine-scoped: the key you use for a client is not the one
you use on a weekend, and silently mixing them is the worst failure mode this product has.

Three rules:

1. **A profile is a directory.** Every mutable path resolves through one function; nothing
   else in the workspace calls `directories`.
2. **Resolution is explicit and loud.** A name that does not resolve is a hard error, never a
   fallback.
3. **Isolation by construction.** Separate secrets namespace, separate SQLite, separate
   sessions. Cross-profile access needs an opt-in and leaves an audit line.

- [x] **P4-1 · `acpilot-profile` crate** (1.5d) — **done 2026-11-08**
  - `ProfileId` newtype (slug `[a-z0-9][a-z0-9-]{1,31}`, case-insensitive input, reserved
    `default|global|system`); `Profile { id, label, extends, created_at }`.
  - `ProfileRoots { config, data, cache, state, runtime }` via `directories`: Linux
    `~/.config/acpilot/profiles/<id>/` + `~/.local/share/acpilot/profiles/<id>/`; macOS
    `Application Support/Acpilot/profiles/<id>/`; Windows `%APPDATA%\\acpilot\\profiles\\<id>\\`.
  - `ACPILOT_HOME` override for tests, portable installs, and CI; every test uses a temp root.
  - Global registry `config.toml`: `schema_version`, `active_profile`, `[daemon]` settings, one
    table per profile. No secrets in it, ever.
  - **Result (2026-11-08):** the new `acpilot-profile::catalog` module has `ProfileId` (shape,
    case folding, reserved names), `ProfileRoots` (five roots from `directories`, or all five
    under one `ACPILOT_HOME`), and `Registry` (schema 1, `active_profile`, `[daemon]`, one
    `[profiles.<id>]` table each; unknown top-level tables such as `[preferences]` survive a
    save). The crate's existing `Profile` is the *opened directory* handle, so the registry row
    is named `ProfileRecord` and is keyed by its id rather than repeating it inside the table.
    `Profile` gained `id()`/`roots()`, and `Profile::named` now parses through `ProfileId`, which
    closes the `../` traversal a raw `join` allowed. Five catalog tests plus the named-profile
    traversal regression pass.
  - **Open:** no `profile new/list/use` command writes the registry yet; `profile new` is P4-9.
    `active_profile` is read by the P4-3 launch resolver. Creating a profile still does not create
    its roots — P4-4 owns the first write. The macOS directory is the documented lower-case
    `Application Support/acpilot` because that is the root this crate already resolves through
    `directories`; the ticket's `Acpilot` spelling is not used anywhere else.

- [x] **P4-2 · Config cascade** (1.5d) — **done 2026-11-09**
  - **Started 2026-10-24 (the project half):** three of the six layers are real — built-in defaults (`acpilot-profile/defaults.toml`, data rather than code, as this item asked), the user's `config.toml`, and the project's `.acpilot/config.toml` — merged per key by `acpilot_profile::settings::Settings`, with figment so the remaining providers are one `merge` each. The project layer is the marker too: `acpilot_profile::project::Root` resolves a launch (see P4-3). A **temporary** root has no project layer at all: a directory with no `.acpilot/config.toml` runs on the user's file and the defaults, and nothing is written — the marker appears when settings are saved, not because a file was opened. The rest — profile files, `ACPILOT_*` env, flags, `extends`, the union rules, the warning and `explain` — is in the Result below.
  - Per-profile files: `profile.toml` (preferences), `agents.toml`, `lsp.toml`, `policy.toml`,
    `keymap.toml`, `theme.toml`.
  - `agents.toml` has **one reader**: `acpilot_agent::manifest::parse_definitions`, which
    `acpilot-extensions` calls for an extension's `agents` contribution too. Do not add a second
    parser anywhere; the only rule that differs by owner is that an extension may not name a
    credential (`env`, `auth`, `allow_cross_profile` are refused in a pack).
  - Layer order (`figment`): built-in defaults < global `config.toml` < profile files <
    workspace `.acpilot/config.toml` < `ACPILOT_*` env < CLI flags.
  - Merge is **per key**, not whole-file: arrays replace, except `disabled`/`deny` which union;
    `extends` merges beneath the child (max depth 4, cycles rejected).
  - Unknown keys warn once (so a newer config on an older binary still runs); invalid values
    fail with file, line, and key. `acpilot config explain <key>` prints the winner and its origin.
  - **Result (2026-11-09):** the six layers are real. `acpilot_profile::settings::Cascade`
    merges defaults < global `config.toml` < a profile's `config.toml` and `profile.toml` <
    workspace `.acpilot/config.toml` < `ACPILOT_*` < flags, per key, and keeps the winning
    origin for every leaf. `extends` is a layer order (parent first), capped at four profiles
    with a named cycle refusal. Arrays replace except `disabled` and `deny`, which union. An
    unknown key warns once and the read continues; a wrong type fails with the file, line and
    key. `acpilot config explain <key>` prints the winner and its origin, and a bare key means
    the same preference as `preferences.<key>`. `Settings::for_launch` is used by `Root`,
    `acpilotd` and the TUI, so a launch under a profile reads and watches `profile.toml` as
    well as `config.toml`. Environment overrides are `ACPILOT_PROFILE`,
    `ACPILOT_PREFERENCES__TAB_WIDTH` and the bare `ACPILOT_TAB_WIDTH`; unrelated `ACPILOT_*`
    variables are not settings. Seven new settings tests (41 in the crate) plus a CLI
    integration test cover the order, inheritance, cycle/depth, union, warning and origin.
  - **Open:** no command exposes a preference flag yet, so the flags layer is an API for P4-9.
    `agents.toml`, `lsp.toml`, `policy.toml`, `keymap.toml` and `theme.toml` are still owned by
    their readers; ADR 0012 chooses copy-on-create for those domains, so `extends` does not
    merge them (P4-9's `profile new` copies them). `acpilot doctor` does not list unknown keys
    or origins yet, and `acpilot profile diff` remains P4-9.
  - [x] D13: **`extends` layers non-secret settings; security-sensitive files are copied when
    a profile is created** (decided 2026-11-09, ADR 0012). The reverse — inheriting agents,
    policy and language servers — was recommended in the plan, but it makes a child inherit a
    credential reference or a permission rule it never named. Preferences are safe to layer and
    surprising to copy, so the rule is the other way round.

- [x] **P4-3 · Resolution order + workspace marker** (0.5d) — **done 2026-11-09**
  - **Started 2026-10-24:** the marker and the path rules are served. `.acpilot/config.toml` is the marker, and its `profile` key is the equivalent of `.acpilot/profile` above — one file rather than two, because the profile name is one line of project settings and a second marker file would be a second thing to commit. A launch resolves a **path**: a directory is the root as named (no climbing, so naming `src/` does not silently edit its parent), a file climbs its parents to the nearest marker, and a file with no project above it is a temporary root at its own directory with nothing written. `acpilot tui <path>` and `acpilot-gui <path>` both use this one resolver, so two clients cannot open two roots; a name that is not a profile is refused with the file that asked and the path it expected.
  - `--profile` > `ACPILOT_PROFILE` > `.acpilot/config.toml:profile` (committed, one line, no
    secrets) > `config.toml:active_profile` > `default` (auto-created on first run).
  - A marker naming a missing profile exits `3` with the exact `acpilot profile new <name>`
    hint. Never fall back: falling back means sending work prompts with personal keys.
  - Table-driven precedence matrix, including "flag and marker disagree" and "marker inside a
    profile-less checkout".
  - **Result (2026-11-09):** `acpilot_profile::launch::ProfileResolver` owns the five layers and
    both native clients call it, so `acpilot tui` and `acpilot-gui` cannot disagree about the
    profile. `--profile` still accepts a path-shaped directory for existing scripts; one segment
    is a name under `<config>/profiles`. `ACPILOT_PROFILE` beats the marker, the marker beats
    `active_profile`, and only the final fallback creates `default/config.toml` with
    `schema_version = 1`. A missing name is `ProfileResolveError::Missing`, which `tui`,
    `config explain` and the GUI print with exit `3` and `acpilot profile new <name>`; there is
    no fallback path. The GUI's repeatable `--profile` accepts names or directories. Six
    table-driven cases cover every layer, flag/marker disagreement, and a profile-less checkout;
    separate tests cover a missing marker, a missing environment name, first-run creation, a
    path-shaped flag, and `create_default(false)` for read-only callers. `acpilot config explain`
    now uses the same resolver rather than its own copy. README, profile/config/CLI docs and the
    GUI help carry the new order.
  - **Open:** `acpilot profile new` is still P4-9; the resolver only creates the single fallback
    `default`. `acpilot serve --profile` and `acpilotd --profile` still take a directory because
    they discover a root rather than launch a client. `doctor` keeps its read-only,
    non-creating `--profile default` probe. A profile created by the fallback has only
    `config.toml`; P4-4 still owns creating the state roots.

- [x] **P4-4 · Profile-scoped state** (1d) — **done 2026-11-09**
  - One SQLite per profile (`<data>/profile.sqlite`) with the service phase's task P3-7 schema, plus a small global
    `index.sqlite` (`profiles`, `workspaces(profile, path, first_seen)`).
  - Transcripts under `<data>/profiles/<id>/sessions/`. `profile rm` moves the directory to
    the OS trash and prints the path; `--purge` is required to delete outright.
  - Daemon opens stores lazily and keeps at most 4 open (LRU) with per-store migration state.
  - [x] D11: **one database per profile** (decided 2026-11-09, ADR 0007).
    `acpilot sessions ls --all` iterates stores sequentially in the first case; budget ≤50 ms
    for 10 profiles, otherwise build the index. The global index is built and populated now.
  - **Result (2026-11-09):** `acpilot-store` names the profile database `profile.sqlite`
    (`FILE_NAME`), and `Store::open_profile` adopts a pre-P4-4 `acpilot.db` (plus `-wal` and
    `-shm`) by rename when the new name is absent. The global `index.sqlite` is a separate
    schema (`profiles`, `workspaces`) with `remember_profile`, `remember_workspace`,
    `profiles`, `workspaces` and `forget_profile`; the daemon records every profile and the
    workspace it serves as discovery loads them. Each profile's transcripts live under its
    own `<data>/profiles/<id>/sessions/<session>/session.jsonl`. `Stores` is the shared LRU
    cache: at most four open (`OPEN_LIMIT`), with a `seen` set so a reopened database is not
    mistaken for a first open and its live sessions are not closed. `AppState` holds a
    `StoreSlot::{None, Ready, Lazy}`; the daemon attaches paths and opens each database on
    the first route that needs history, while tests and embedded callers keep their explicit
    stores. The retention sweep peeks at open stores, so it cannot defeat the laziness.
    `acpilot profile rm <name>` moves the config directory and the separate data, cache,
    state and runtime roots to the OS trash (`trash` 5.3), prints each path, and forgets the
    index row; `--purge` deletes outright. A removal whose index write fails is a warning,
    because the profile is already gone and discovery rebuilds the index. Tests: store
    adoption, the four-store cap and reopen, index remember/forget, profile path scoping,
    and CLI purge plus missing-profile exit `3`; the full `acpilot-store` and
    `acpilot-profile` suites pass.
  - **Open:** `acpilot sessions ls --all` does not exist yet, so the 50 ms budget for ten
    profiles is not measured; the index is in place for it. `profile new/list/use` remain
    P4-9. A profile's roots are still created on first write rather than by `profile new`, and
    `acpilotd` keeps one workspace for every profile.

- [x] **P4-5 · Per-profile secrets** (1d) — **done 2026-11-09**
  - **Started 2026-10-22:** `acpilot-agent::keyring` implements the namespace. `KeyringResolver`
    reads the OS store through `keyring` 4.2's `v1` API (Keychain, Credential Manager, Secret Service),
    service `acpilot`, account `<profile>/<name>`, for both `keyring:<name>` and
    `keyring:<profile>/<name>`. The store sits behind a `CredentialStore` trait, so two profiles
    resolving the same entry name to different values, a missing account, and a locked keyring are all
    tested without a desktop session. `CredentialStore` gained write and delete so the CLI can use the
    same namespace rather than a second copy of the rule: `acpilot secret set` reads the value from
    stdin (no `--value`, which would land in shell history and `ps`), `rm` of an absent entry exits
    `3`, and    `list` parses the profile's `agents.toml` with a recording resolver and prints only
    `present`/`missing` per account — the keyring API cannot enumerate, so the manifest is the honest
    list of what should exist.
  - Keyring service `acpilot`, account `<profile>/<name>`; `keyring:anthropic` resolves in the
    active profile only.
  - Cross-profile refs (`keyring:work/anthropic`) need `allow_cross_profile = true` on that
    agent and log a warning on every resolution.
  - First run adopts legacy unscoped entries into `default`. `profile export` redacts secrets;
    `--with-secrets` additionally requires `--i-understand-the-risk` and a `0600` output file.
  - Test: the same env var name in two profiles resolves to two values, and neither appears in
    the other profile's child process environment.
  - **Result (2026-11-09):** `secret set|list|rm` resolve their profile through
    `ProfileResolver`, the same five-layer order as a launch, so a credential is written to the
    active profile rather than always to `default`; a name that does not resolve exits `3`.
    `KeyringResolver` adopts a pre-profile bare-name entry into `default/<name>` on the first read,
    copying before deleting so a failed write leaves the only value in place, and no other profile
    ever reads the legacy account. Every cross-profile read warns through `tracing` with the
    resolving profile and the reference. `acpilot profile export <id>` writes the profile's
    allow-listed configuration files as one JSON document; references stay references, so the
    default export contains no credential. `--with-secrets` adds a separate `secrets` map keyed by
    `<profile>/<name>`, requires `--i-understand-the-risk` and `--output`, refuses to overwrite an
    existing file, makes the file `0600` (through `acpilot_host::private_file`), and refuses a
    cross-profile reference rather than copying another profile's secret. Tests cover legacy
    adoption only by `default`, the environment layer of secret resolution (a missing
    `ACPILOT_PROFILE` exits `3` without creating `default`), two profiles resolving the same env
    variable to different values with neither value present in the other's agent environment,
    export redaction, the gated flags, the no-overwrite rule, and cross-profile refusal.
  - **Open:** export covers the profile's configuration files, not sessions, chats or extension
    payloads; `profile import`, `diff`, `new`, `ls`, `show` and `use` remain P4-9. Legacy adoption is
    lazy per referenced entry rather than a one-time startup sweep, because the keyring API cannot
    enumerate an account list. `profile rm` still removes the profile's directories and index row
    but not its keyring entries. **Progress (2026-12-03, `--purge` and the keyring):**
    `profile rm --purge` reads the manifest while the profile is still on disk, because the keyring
    cannot enumerate an account list, and removes each entry the manifest names in the profile's
    namespace. A reference to another profile is left alone: a cross-profile read is that owner's
    credential, not this one's. A manifest the loader would refuse does not block a purge; it
    reports that the entries are unnamed and continues. A keyring that cannot be written is a
    warning after the profile is gone, not a failed removal. The docs settle the question this
    Open line raised: a trashed profile keeps its credentials so a restore still works, and
    `--purge` is the way to take them away. Tests:
    `remove_all_takes_this_profiles_entries_and_leaves_anothers` and
    `a_purged_profile_takes_the_entries_its_manifest_names`. **Open:** a plain `profile rm` leaves
    the entries by that decision.

- [x] **P4-6 · Profiles in the domain** (1.5d)
  - `Workspace.profile` and `Session.profile`; every lookup takes a profile as an argument.
    `acpilot-core` has no ambient "current profile" — it is resolved at the edge and passed down.
  - Workspace owned by another profile → `409 profile_mismatch` with `details.owner`.
    `acpilot workspace open --profile other <path>` offers `--steal` (explicit, audited).
  - Agent children get exactly their profile's environment, verified by a test that runs two
    profiles' mock agents concurrently and diffs their `env`.
  - Hosts are global; a profile may override per-host identity (`user`, `identity_file`,
    `ProxyJump`) but not the hostname — one machine, several identities.
  - **Result (2026-11-09):** `WorkspaceSummary` and `SessionSummary` carry `profile`, the daemon's
    `Workspace` and `Record` carry it, and the session row persists it (store schema v3, with old
    rows reading as the empty profile). Workspace ids are namespaced by profile
    (`work:local:/src`), and the global index records the first profile to open a host+root so a
    second profile gets `409 profile_mismatch` with `details.owner`. `POST /v1/workspaces` now
    accepts `steal: true`, which transfers only that index row and logs both owners; the CLI exposes
    it as `acpilot workspace open --profile <name> --steal <path>`. A profile's `config.toml` may
    set `[hosts.<id>]` with `user`, `identity_file`, and `proxy_jump`; the daemon applies them as
    `ssh -l/-i/-J` while the host list and hostname stay global. Tests cover the 409, the explicit
    transfer, the SSH argument construction, profile parsing, and two profiles' mock-agent children
    running concurrently with different environments (`sk-work` and `sk-personal`). **Open:** the
    CLI command currently opens one local path; `workspace list` and `workspace rm` remain P5-2, and
    `acpilot-host::ssh`'s own `SshConfig` still owns agent/password auth and reconnect in P8-1.

- [x] **P4-7 · Preferences schema + live reload** (1d)
  - `Preferences { schema_version, editor, theme, keymap, ui, lsp, agents }`, typed in
    `acpilot-profile::prefs` and exported to `acpilot-proto` for the API.
  - Defaults are data (a checked-in `defaults.toml`), so adding a preference is a one-line change
    in one file rather than four UIs.
  - Daemon watches profile files (`notify`, 200 ms debounce) and emits `profile.changed` /
    `prefs.changed`; UIs apply theme, keymap, and format-on-save without restart. A syntax error
    keeps the last good config and raises a notice. **Done for the theme, without the event**:
    `acpilot tui` watches the user's and the project's settings and recolours itself on save, and
    the daemon resolves `theme_web` per request, so neither needs a restart. `prefs.changed` and
    the remaining preferences are this task. **Also done (2026-10-25):** `theme_follow_terminal`
    solves a complete palette from the terminal's own `OSC 11`/`10` pair instead of naming a theme
    (`acpilot_extensions::follow`, validated by the same audit, 250 ms query at launch, the named
    theme as the fallback), and the contrast rule grew the panel window — `bg_panel` must sit
    between 1.10:1 and 1.35:1 of `bg`, which both built-ins were outside of (1.06:1 and 1.08:1)
    and now are not (1.17:1 each). A theme outside the window loads and is reported rather than
    refused. **The event exists (2026-10-26):** the daemon watches the user's and the project's
    settings (`acpilot_profile::watch`, 200 ms debounce) and announces `prefs` frames on
    `GET /v1/events`, with the current preferences as the first frame of every connection — so a
    client that cannot see the daemon's disk (a window, a browser, anything over TCP) follows a
    save without a restart. A file that does not parse announces nothing and the last good
    preferences stay in force. **The browser follows it too (2026-10-26):** `/app` listens on
    its own `palette` stream (`GET /app/palette/events`) and applies the frame's variables to its
    `:root`, so a save repaints an open tab without a reload. That route stands outside the token
    with `/app` and `/docs` — an `EventSource` cannot set a header, and a token in the query string
    is a secret in a log line, a history entry and a `Referer` — which is only defensible because
    the frame carries the palette the page already inlines and nothing else. Applying a frame to
    the desktop window, and the preferences past the theme, are what is left of this task.
  - **Result (2026-11-10):** `Preferences` stays the flat wire shape the docs and settings
    already use, and gained `rulers` plus a typed `diagnostics_min_severity`; `acpilot-profile::prefs`
    is the profile-side door and `defaults()` reads the checked-in `defaults.toml`. The watcher
    now follows the whole cascade through `settings::watch_paths`, including every `extends`
    parent, and a save that does not parse sends `prefs_error { message }` instead of silently
    doing nothing. The TUI applies a `prefs` frame live: tab width, tabs-vs-spaces indentation,
    trailing-whitespace trimming before save, and the diagnostic severity floor; it also reloads
    `keymap.toml` (the profile's own file, else the global one) on save. The GUI handles
    `prefs_error` without losing its colours. Tests cover the parent-profile watch, the error
    frame on both the daemon and client, indentation, trimming, the severity floor, and a
    keymap that stays in force when a save does not parse.
  - **Open:** there is no separate `profile.changed` event. Format-on-save now goes through the
    daemon's language-server formatter (`POST /v1/files/format`), and the TUI and browser both apply
    `wrap` and `rulers`; the preference read/patch routes landed with P4-8's first half.
  - Preferences that must not fork per UI: `tab_width`, `insert_spaces`, `format_on_save`,
    `trim_trailing_whitespace`, `wrap`, `rulers`, `diagnostics.min_severity`.

- [x] **P4-8 · API** (1d)
  - **Preferences routes (2026-11-10):** `GET /v1/profiles/{id}/preferences` answers the merged
    preferences a client draws with, and `PATCH` accepts a `PreferencesPatch` naming only the keys
    to change. The patch is written into that profile's `profile.toml`, preserving every other key
    and table; a write that would make the cascade unreadable is rolled back and refused. The
    answer is announced immediately as a `prefs` frame as well as being picked up by the watcher.
    **Tests:** the writer keeps an old key and another table, and an empty patch is refused before
    it touches the file.
  - `GET/POST /v1/profiles`, `GET/PATCH/DELETE /v1/profiles/{id}`,
    `POST /v1/profiles/{id}/activate`, `GET/PATCH /v1/profiles/{id}/preferences`,
    `POST /v1/profiles/{id}/export`.
  - Every other route accepts `X-Acpilot-Profile`. Missing header on a **mutating** request is
    `400` — no guessing; missing on a read means the active profile. SSE subscriptions bind to a
    profile at connect; a global `GET /v1/events` carries only `profile.*` and `daemon.*`.
  - Generated TS/Rust clients take `profile` in their constructor, so forgetting it is a compile
    error, not a runtime surprise.
  - **Started 2026-11-06 (the switcher's half):** `acpilotd` serves every profile directory under
    `<config>/profiles` plus the one `--profile` named. `crates/acpilotd/src/profiles.rs` opens each
    profile once — its policy, `agents.toml`, database, sessions, terminals and language servers —
    and builds the router it would have had alone; a request is dispatched to the router its
    `X-Acpilot-Profile` names, so a handler cannot reach another profile's state because its
    `AppState` has no reference to it. `GET /v1/profiles` lists the `ProfileSummary` rows (the active
    one marked, `agent_count` from that profile's registry), `GET /v1/profiles/{id}` answers one, and
    `POST /v1/profiles/{id}/activate` makes a profile the answer for a headerless read — in memory
    for the life of the process. An unknown name is `404` listing what the daemon serves; a mutating
    request without the header is `400 invalid_request` when there are two or more profiles, while a
    one-profile daemon keeps answering the TUI and CLI, which do not send it yet. A profile that
    fails to load is skipped with a warning unless it is the one `--profile` named. The web page's
    picker is now a real choice: it lists the profiles, activates the chosen one, moves the address
    to `/p/<profile>/...`, reloads the page's data and reconnects the palette stream (an
    `EventSource` sends no header, so it bound the previous active profile). **Tests:** 2 in the new
    `crates/acpilotd/tests/profiles.rs` (listing and active marking; header selection of agents;
    the missing-header `400`; the unknown-name `404` naming both profiles; activation changing
    `/v1/health`; a broken profile not taking the good one with it) and 1 in `web/src/App.test.ts`
    (activation POST, address, and the palette reconnect), with the document regenerated for the
    three routes.
  - **Create, update, delete and export (2026-11-10):** `POST /v1/profiles` writes the profile's five
    roots, its `config.toml` and its `[profiles.<id>]` registry row, then opens the state immediately;
    the new row is the active profile when the daemon had none. `PATCH /v1/profiles/{id}` changes the
    label and parent, with `clear_extends` as an explicit flag because serde flattens a nested
    `extends: null` into "absent". `DELETE /v1/profiles/{id}` stops the profile's language servers,
    removes it from the registry and the daemon, and moves its directories to the OS trash unless
    `?purge=true`; deleting the last profile is `409`, because a daemon with no identity cannot be
    repaired through its own API. `POST /v1/profiles/{id}/export` answers the same allow-listed files
    as `acpilot profile export` with keyring references intact — credentials never cross this boundary.
    `acpilot-client` gained the typed calls for all of them. **Tests:** a lifecycle test creates two
    profiles, patches one's label and parent, clears it, exports `config.toml` and `profile.toml` with
    no `secrets` field, deletes one with purge and refuses to delete the last; the wire contract pins
    the new request and export shapes.
  - **Open:** Activation is not persisted: `active_profile` in the settings cascade (P4-2) is what the
    next launch reads, so a browser's choice lasts as long as the daemon. The started profile stays
    active by default, and a daemon serving one profile does not require the header (deliberate: its
    older clients would break, and there is no second identity to guess); the `400` applies from two
    profiles up. `acpilot-client`, the TUI and the CLI do not send `X-Acpilot-Profile` yet, so a
    multi-profile daemon refuses their mutations until they do — that client half and the generated
    constructors' `profile` argument are still this task. `GET /v1/events` stays per-profile rather
    than global: it is still the profile's stream, and the activation switch does not re-target an
    open one.

- [x] **P4-9 · CLI** (0.5d)
  - **Started (2026-11-10):** `new`, `ls`, `show`, `use`, `import` and `diff` are in
    `acpilot-cli`, and every one is a filesystem verb: a profile is a directory plus a
    registry row, so none of them needs a daemon. `new` writes the five roots, a
    `schema_version = 1` `config.toml` and the row, and makes the profile active when the
    machine has none. `use` writes `active_profile`, the layer a launch reads after the
    flag, the environment and the project marker. `import` accepts the export's
    allow-listed files and reports a `secrets` map instead of writing it. `diff` prints
    each key that differs, with the value and the winning layer on both sides, from the
    same cascade a launch reads. `profile rm` takes its roots from `--config` now, so a
    removal takes away what a creation made. **Tests:** two in
    `crates/acpilot-cli/tests/cli.rs` (create, list, show, diff and use in one home; export
    then import into a second home, where a second import is `409`).
  - **Result (2026-11-10):** `--profile` is one global argument now, accepted before or
    after the subcommand, and `tui`, `serve`, `doctor`, `config explain`, `workspace open`,
    `ext` and `secret` all read that one value. The per-verb flags are gone, so the
    surface has one spelling of the choice. `doctor` prints the profile's five roots with
    `present` or `missing` on each, and every unknown key with the file that wrote it,
    from `Cascade::unknown_keys` — the same scan that prints the warning. **Tests:** the
    four help snapshots moved, because a global flag is listed under every subcommand;
    `crates/acpilot-cli/tests/precedence.rs` proves both positions of the flag and the
    doctor lines.
  - **Open:** the profile verbs still take their subject as an argument, so
    `acpilot profile ls --profile work` accepts the flag and ignores it. That is the
    registry's design rather than an omission: a profile verb acts on the profile it was
    given, and a default here would make `profile show` depend on the active row.
  - `acpilot profile new|ls|show|use|rm|import|diff`; `export` is already served by P4-5.
    Global `--profile`, accepted before or after the subcommand.
  - `acpilot profile diff a b` prints the effective merged config with per-key origin — the tool
    that answers "why is it doing that?".
  - `acpilot doctor` reports the resolved profile, its roots, and every unknown key.

- [x] **P4-10 · Tests** (0.5d)
  - **Started (2026-11-10):** the filesystem half is a table in
    `crates/acpilot-cli/tests/precedence.rs`, one fresh home per row, driven through the
    binary rather than the library:

    | Row | Setup | What is asserted |
    | --- | --- | --- |
    | defaults | nothing | the origin is `built-in defaults` |
    | global file | `<config>/config.toml` | that file wins, value 2 |
    | profile file | `profiles/work/config.toml` | the profile file beats the global one, value 4 |
    | project file | `<project>/.acpilot/config.toml` | the project file beats the profile one, value 6 |
    | environment | `ACPILOT_TAB_WIDTH=8` | the environment beats the project file, value 8 |
    | flag position | `--profile work` before and after the verb | the two outputs are byte-identical |
    | missing profile | `--profile ghost` | exit `3` and the `profile new ghost` hint |
    | isolation | two profiles started at once | each process names its own file and value |
    | doctor | five roots, a typed key | every root with `present`, the key with its file |
    | diff | `work` against `personal` | the key with both values and both origins |
    | daemon: no header on a mutation | two profiles | `400 invalid_request` naming the header (`acpilotd/tests/profiles.rs`) |
    | daemon: a workspace another profile owns | no `--steal` | `409 profile_mismatch` with the owner in `details` (same suite) |
    | keyring namespacing | `work` and `personal` | two accounts, two values, no look-alike fallback (`acpilot-agent/src/keyring.rs`) |

  - **Result (2026-11-11):** the last DoD row is proven.
    `a_work_session_is_not_found_in_the_personal_profile` in
    `crates/acpilotd/tests/profiles.rs` gives each profile its own in-memory store.
    It stores one session in `work`'s database and then asks for that id under the
    `personal` header. The answer is `404 not_found`, and the same id under `work`
    is `200`. Every row in the table above now names a test that exists.
  - **Open:** the desktop shell's profile switcher is not in this matrix. It reads
    the same routes, so it can fail only by not sending the header, and
    `cargo xtask gui-check` does not exercise that path.
  - Precedence matrix; missing-profile marker; cross-profile denial; keyring namespacing;
    `profile diff` snapshot; concurrent profiles without env/cwd bleed; export redaction.
  - **DoD:** `acpilot --profile work agents list` and `--profile personal agents list` differ in
    agents *and* in resolved keys; a `work` session is invisible to `personal` (404, not an empty
    list); an explicit cross-profile request returns `409` with the owner named; `profile diff`
    explains every effective value; deleting one profile leaves the others byte-identical
    (directory hash before/after).

---

## Models phase (P4.5) — Local models and the model lab (≈14 days)

Its own phase, numbered `P4.5` so every existing task id stays valid. It lands after
profiles (recipes are per-profile data, and credentials are keyring entries) and before
the CLI grows the commands that drive it. Decisions and consequences: `site/src/content/docs/developers/decisions/0002-local-models-and-the-model-lab.md`.

The shape in one paragraph: a **provider** is an HTTP chat endpoint; a **recipe** is a tuned
configuration for one model of one provider; the **lab** is a UI over the API that edits
recipes and records runs; **promotion** writes a recipe into `agents.toml` as an ordinary
`acp-stdio` agent that runs `acpilot-agent-lm`. The model therefore never touches the disk:
the shim reaches files, terminals, and permissions through ACP callbacks, exactly like
`claude-code-acp` does. No new trust boundary, no second permission implementation.

LM Studio is the day-one provider, because it reports what a lab needs: `GET /api/v0/models`
gives `type`, `arch`, `quantization`, `state`, and `max_context_length`, and
`POST /api/v0/chat/completions` returns `stats` (tok/s, time to first token) and `model_info`.
Ollama, llama.cpp, vLLM, and OpenRouter ride the same `open_ai_compatible` adapter; Anthropic
and Gemini are not OpenAI-shaped and get their own variant when the adapter exists.

**Status (2026-11-25):** done are P4.5-1 (both adapters and the provider routes), P4.5-2
(discovery and the remembered probe answers), P4.5-3 (the recipe loader with last-good
reload), P4.5-4 (prompt assembly and the corpus selectors), P4.5-5 (the agent that runs the
loop), P4.5-6 (the append-only run log with paging and replay), P4.5-7 (the recipe, model
and run routes), P4.5-8 (the lab page in the TUI) and P4.5-9 (promotion writes an
`agents.toml` entry, and `acpilot agents rm` reverses it). The ACP bridge's local transport
landed (`acpilotd --acp`, stdio) and its remote half now serves HTTP/JSON-RPC with pairing,
scopes, revocation and the cockpit routes. P4.5-11's request-body snapshots, streaming, the
five bridge tests, byte-identical replay, the promoted agent's P2 smoke, the TUI's
permission card and the live LM Studio run have landed. P4.5-12 (integration stats) and
P4.5-13 (skills) have landed too, so every item in the phase is done and the phase PR
closes it. A run writes its record before the `finished` frame, and the lab reads that
record back through `GET /v1/recipes/{id}/runs/{run}` for the files the run resolved.

- [x] **P4.5-1 · `acpilot-model` crate** (2d) — `Backend`, both adapters, and the refusal retry
  landed with 17 tests in this crate. **The daemon route landed 2026-11-12.**
  - **Result (2026-11-12):** one enum dispatches both dialects, so a provider's shape
    is a `match` rather than a trait object and every call site is checked. `GET` and
    `POST /v1/providers` serve the declarations and appear in the OpenAPI document as
    `list_providers` and `add_provider`. An add writes `providers.toml` before it
    keeps the row, probes once, and keeps a refused probe as a row with the reason in
    `detail`. The last answer lives in `providers.state.toml` beside the declaration
    and repeats its URL, dialect and credential reference, so an edited declaration
    reads `not_probed` again. `credential_ref` resolves through the profile's keyring
    namespace, and a reference with no entry stops before a request leaves. The CLI
    verb calls the same `probe` as the route, so the two cannot disagree.
  `acpilotd::providers` keeps the declared providers and serves `GET` and
  `POST /v1/providers`. Adding one is the explicit probe the phase asks for, so the row
  carries the server's own answer: `reachable` with the model count, `unreachable` with
  the refusal in `detail`, `disabled` with nothing sent, or `unauthorized` when the
  server rejects the credential. A failed probe still records the row, because a `502`
  would leave a person with nothing to correct. One id is one provider: a second add is
  `409`, since replacing the row would move every recipe naming it. **Tests:** six in
  `crates/acpilotd/tests/providers.rs` and `providers.rs`, against a loopback LM Studio
  fixture, a refused port, a duplicate id, and a URL with no scheme.
  - **Landed after that (2026-11-12):** the two paths are in the served OpenAPI
    document (`providers::operations`, `operation_id` `list_providers` and
    `add_provider`), so the generated web client has them, and the declaration is
    written to the profile's `providers.toml` before the row is kept. A restart reads
    the rows back as `not_probed`: nothing was tried, so nothing failed. The loader
    refuses an unknown key, a newer `schema_version` and a repeated id.
  - **Landed (2026-11-12):** `credential_ref` resolves through the profile's keyring
    namespace at probe time, so a token-protected server answers `reachable`; a
    reference with no entry stops before a request is sent and names the account.
    The last answer is kept in `providers.state.toml`, beside the declaration and
    separate from it, so a restart shows what was measured. The CLI verb writes the
    same file, and the daemon re-reads it on a list, so the two cannot disagree.
    **Tests:** the keyring path against an injected store in the daemon unit tests,
    and a loopback server that answers only with the expected bearer in the
    integration suite.
  - **Open:** nothing removes a provider, so a declaration survives until somebody
    edits `providers.toml`. A changed declaration drops its remembered answer rather
    than clearing it, and nothing probes on a timer.
  - `ChatBackend` trait: `models()`, `probe()`, `chat(request) -> stream/response`, all
    cancel-safe and timeout-bounded (2 s connect, 10 s discovery, no timeout on generation
    beyond the HTTP client's idle read timeout).
  - `LmStudioBackend` on the native `/api/v0` surface; `OpenAiCompatibleBackend` on `/v1`.
    The difference is deliberate: fewer facts means fewer gauges, not invented ones.
  - Errors map to `AcpilotError::ModelUnavailable` (`502 model_unavailable`, exit `1`): the
    daemon is fine, the inference server behind it is not, which is what lets a UI offer "retry"
    instead of "give up". A model id the server does not have is `404 not_found`; a rejected
    token is `403 permission_denied`; no retries on a 4xx. The variant is added in this phase
    (it is the one failure the enum the foundation phase (P1) shipped could not describe without lying).

- [x] **P4.5-2 · Discovery and capability probing** (1.5d) — discovery mapping,
  `Backend::probe`, `acpilot models probe` and the remembered answer are here.
  - **Result (2026-11-12):** `acpilot models probe [id]` reads the profile's
    `providers.toml` and asks each enabled provider what it has. A named provider is
    asked even when it is disabled: the row says `disabled` and no request leaves.
    The command calls `acpilotd::providers::probe`, so the CLI and the route cannot
    disagree about a refused credential. A failed probe exits `1`; a declaration
    that is not usable exits `1` naming the field; no providers declared is exit `0`
    with the file named. **Tests:** three in `crates/acpilot-cli/src/cli.rs` for
    target selection, the unknown id, and the printed line.
  - **Landed (2026-11-12):** the answer is remembered in `providers.state.toml`, so a
    restart reads `unreachable at 12:04` instead of `not_probed`. The record repeats
    the declaration's URL, dialect and credential reference, so an edited declaration
    is `not_probed` again rather than showing another server's count. A file that does
    not parse is forgotten, not a startup failure: it is derived data.
  - **Open:** `Backend::probe` (one tool-shaped and one JSON-schema request) has no
    caller yet: the lab button is P4.5-8's. The remembered row carries reachability
    and the model count, not per-model capabilities.
  - Map `/api/v0/models` fields into `DiscoveredModel` (`llm`→`chat`, `vlm`→`vision`,
    `embeddings`→`embedding`, `state`→`loaded`, `max_context_length`→`context_window` with
    `context_source = server`). Where a server says nothing, `context_source = unknown` and the
    field stays null — the daemon never assumes 4096 or 8192.
  - Probe on explicit action only (`acpilot models probe`, a button in the lab); no polling, no
    startup scan, and an unreachable provider is reported, not retried in the background.
  - Capability probe sends one tool-shaped request and one JSON-schema request against the
    loaded model and records what came back in `ModelCapabilities`. A model that claims tools
    and then emits prose gets `tools: false` with the evidence in `detail`.

- [x] **P4.5-3 · Recipes** (1d)
  - `profiles/<name>/recipes/<id>.toml`, `schema_version = 1`, unknown keys are errors (same
    rule as config and manifests). Hot-reload on change, 200 ms debounce, last-good kept on a
    parse failure with a notice.
  - Validation at load, not at run: `window` must not exceed the model's reported window; a tool
    the model cannot call is refused with an explanation rather than silently omitted;
    `max_steps` in `1..=50`; `reserve_output + max_corpus_bytes_estimate` must fit.
  - **Result (2026-11-12):** `crates/acpilot-profile/src/recipes.rs` reads the directory into
    the wire type `ModelRecipe`, so the file, the API and the lab share one shape. The
    `updated_at` field is the file's modification time, not something an editor has to bump.
    A load fails on an unknown key, a newer `schema_version`, an `id` that is not the file
    name, or a value outside its range. A provider must be declared and enabled. A model is
    checked only once its provider has been probed: it must exist, answer chat, and report a
    window at least as wide as the recipe's. Exposed tools on a model without tool support are
    refused with the tool named, never dropped. The budget counts four bytes as a token, adds a
    documented 1,024-token allowance for tool schemas, and must leave room in the window.
    `Live` watches the loaded files through `watch` (the same 200 ms debounce the settings use)
    and keeps the last good set when a reload fails, which is what raises the notice.
    **Tests:** the module's own, including a half-written save that keeps the old recipes, an
    edit that applies on reload, and a real watcher delivering a save.
  - **Open:** the daemon does not read recipes yet, so no route serves one and no run uses one.
    The API is P4.5-7 and the lab is P4.5-8. A recipe created after `Live::open` is not watched
    until the next load: the writer has the new set in hand. The documented example claimed
    `max_corpus_bytes = 262144`, which cannot fit a 32,768-token window beside its reserved
    output, so `flight-test/recipes.md` now says 65536 and the field table states the rule.

- [x] **P4.5-4 · Context assembly** (2d)
  - **Result (2026-11-12):** `crates/acpilot-model/src/context.rs` splits a window into
    system prompt, corpus, history, tool schemas and reserved output, and names every
    section in tokens in the error and in `Plan`. Selection walks with the daemon's
    `ignore` rules, so `.gitignore` still wins, then sorts by path and keeps one copy of
    an overlapping match. A file is cut at its `max_bytes` on a character boundary, a
    selector stops at `max_files`, a file that is not UTF-8 is skipped, and the corpus
    ceiling counts the headers the model reads. Every trim is a `Notice` with numbers.
    `TruncateOldest` drops from the front and never leaves a tool result without its
    call. `Summarize` returns the messages to replace, because this crate sends no
    request. `Refuse` returns the shortfall. A window too small for the system prompt
    alone fails under all three, because no strategy shrinks it. `reconcile` clears
    `Usage::reported` only when the server reported the counts. **Tests:** 25 in the
    module, including a real `.gitignore`, a binary file, an overlapping selector pair
    and each strategy.
  - **Open:** nothing calls `assemble` yet: P4.5-5 sends the request and P4.5-6 records
    the run. `ESTIMATE_BAND` is a planning allowance rather than a measurement, and
    P4.5-6's records are what will calibrate it.
  - Budget split — system prompt, corpus, history, tool schemas, reserved output — with a
    per-section estimate; corpus from `CorpusSelector` globs honouring `max_files`/`max_bytes`,
    `ignore` rules, and a stable order so a run is reproducible.
  - `ContextStrategy::{TruncateOldest, Summarize, Refuse}`; overflow is an event with the numbers
    attached, never a silent trim. Summarisation uses the same model and is labelled as such in
    the prompt, because a summarised history is a different history.
  - Token counting is an estimate until the server answers: pre-flight uses a bytes/4 heuristic
    with a documented error band, and every `RunSummary` reconciles against `usage` and sets
    `TokenUsage.estimated = false` only then.

- [x] **P4.5-5 · `acpilot-agent-lm`** (3d)
  - **Result (2026-11-12):** `crates/acpilot-agent-lm` is an `acp-stdio` agent. `load`
    resolves a profile, a recipe and its provider, and reads the keyring entry once, so a
    missing credential is a startup refusal rather than a 401 mid-turn. The loop sends the
    master prompt, the session history and the tool schemas, then runs each call through
    the client: `fs/read_text_file`, `fs/write_text_file`, `terminal/create` →
    `wait_for_exit` → `output` → `release`, and `session/request_permission` before a write
    or a command. A malformed call gets one repair request; a second failure is a `Notice`
    and a failed tool call, never a guessed argument. `max_steps` ends the turn with
    `MaxTurnRequests` and a notice carrying the number. `session/cancel` is raced against
    the HTTP request, so the connection is dropped at once and the turn returns
    `Cancelled`. Updates are `AgentMessageChunk`, `ToolCall`/`ToolCallUpdate`, `Notice` and
    `UsageUpdate`; the prompt response carries the step and token counts in `_meta`.
    History is trimmed in whole messages against the recipe's window, and the tool schema
    is generated from `ToolExposure`. `search` is not offered because ACP has no
    workspace-search callback; the agent says so in a notice instead of running a shell to
    fake it. **Tests:** fifteen in the crate (nine for the schema and parser, six for
    trimming, stop reasons, prompt text and session ids), plus a stdio test that spawns
    the binary against a mock provider and answers its `fs/read_text_file`.
  - **Open:** nothing writes a `runs.jsonl` record yet; the record needs the request the
    recipe and run routes assemble, which is P4.5-7. Promotion (P4.5-9) is what writes the
    manifest entry that makes this binary reachable from `GET /v1/agents`, so today it is
    started by hand.
  - A small ACP agent binary: reads a recipe, runs the model loop, and reaches the world only
    through ACP client callbacks (`fs/read_text_file`, `fs/write_text_file`, `terminal/*`,
    `session/request_permission`). It holds no filesystem handle of its own.
  - Tool schema generated from `ToolExposure`; strict parsing of tool calls with one repair
    attempt, then a `Notice` event; `max_steps` enforced with a clear stop reason; `session/cancel`
    aborts the HTTP stream immediately rather than after the next chunk.
  - Streams `SessionEvent`-shaped updates so the transcript, the TUI, and the web UI need no
    model-specific code. Usage and stop reason are reported on the final update.

- [x] **P4.5-6 · Run records** (1d)
  - **Result (2026-11-12):** `crates/acpilotd/src/runs.rs` appends one `RunRecord` per run to a
    profile's `runs.jsonl`. A record keeps the exact request beside the answer: the prompt and
    its `sha256:` digest, the master prompt's digest, the selectors in order, the files they
    resolved to with bytes and estimated tokens, and the budget. The answer half is the wire
    `RunSummary`, so the API has one shape to serve. `Page` returns a recipe's runs newest first
    with a run-id cursor rather than an offset, because a log that grows between two requests
    would make an offset repeat or skip a line silently; a cursor that names another recipe's
    run is refused. `replay` rebuilds the stored `RunRequest` unchanged and deliberately drops
    the old idempotency key, because a replay is a new run with its own record. A missing file
    is an empty log, a partial last line ends the read, a broken line that is not last names its
    number, and a newer `schema_version` is refused rather than half-read. **Tests:** twelve in
    the module.
  - **Replay served (2026-11-15):** `POST /v1/recipes/{id}/runs/{run}/replay` reads the
    record through `RunLog::replay` and sends its prompt and selectors through the same
    prepared run as a fresh start, appending a new record. The corpus is read from `root`
    again because the record keeps paths and sizes, not bytes; the OpenAPI description and
    `docs/api.md` say so, and the route is in the generated web client.
  - Every run appended to `runs.jsonl` next to the session transcript: exact request (prompt hash,
    sampling, corpus selectors and resolved file list, budget), then the result (latency, first
    token, usage, stop reason, warnings).
  - `GET /v1/recipes/{id}/runs` paginates; `POST /v1/recipes/{id}/runs/{run}/replay` re-sends the
    stored request unchanged. Compare is a diff of two records, so "it was better an hour ago"
    has an answer.

- [x] **P4.5-7 · API** (1.5d)
  - **Result (2026-11-12):** the model surface is served. `PATCH`/`DELETE /v1/providers/{id}`
    and `POST /v1/providers/{id}/probe` edit, remove and re-ask a declaration; a delete is
    `409` while a recipe names it. `GET /v1/models` asks every enabled provider and returns
    the models beside the providers that could not answer, because a list that silently
    omits a server looks like a server with no models. `GET/POST /v1/recipes` and
    `GET/PATCH/DELETE /v1/recipes/{id}` read and write one TOML file per recipe; every write
    is validated by reading the directory back, and a rejected write restores the old bytes.
    `POST /v1/recipes/{id}/runs?root=<dir>` assembles the prompt, calls the provider once,
    appends the record to `runs.jsonl` and then streams `model.run.started`,
    `model.run.delta` and `model.run.finished`; `GET /v1/recipes/{id}/runs` pages newest
    first with a run-id cursor. The record is written before `finished` is sent, so a pane
    that sees the frame has a line to point at. **Tests:** eight in `tests/recipes.rs`
    (CRUD, refusal, models with one provider down, streamed run and record, root refusal,
    provider edit/delete conflict, probe, no-profile refusal), six in
    `tests/mock_server.rs` for the adapters, and two more in the agent's stdio suite.
  - **Open:** promotion (`POST /v1/recipes/{id}/promote`) is P4.5-9 and is not served yet.
    The run response is `200` with an SSE body, not the ticket's `202`: a `202` cannot carry
    the stream,    and a second polling route would be a run id nobody needs. A delta carries text as the
    provider produces it; one that ignores `stream: true` answers one body, so the run
    emits one delta. Closing the stream abandons
    the run and writes no record. `acpilot-client` has no typed wrappers for these routes
    yet; the OpenAPI document and the TypeScript client are the contract.
  - `GET/POST /v1/providers`, `PATCH/DELETE /v1/providers/{id}`, `POST /v1/providers/{id}/probe`,
    `GET /v1/models`, `GET/POST /v1/recipes`, `GET/PATCH/DELETE /v1/recipes/{id}`,
    `POST /v1/recipes/{id}/runs` (202 + SSE stream), `GET /v1/recipes/{id}/runs`,
    `POST /v1/recipes/{id}/promote`.
  - SSE gains `model.run.started`, `model.run.delta`, `model.run.finished`, `model.provider.status`.
    OpenAPI snapshot updated in the same PR.

- [x] **P4.5-8 · The lab UI** (2.5d, TUI first; web and desktop reuse the API)
  - **Result (2026-11-12):** `crates/acpilot-tui/src/lab.rs` is a page over the panes, opened by
    Session → Build an Agent in the Model Lab… . Recipes, the model catalogue and runs come from
    the P4.5-7 routes; `^S` sends every editable field as a `PATCH`, so the daemon's validation
    is the only rule and a refused value leaves the draft open with the reason. `^R` streams a
    run, and the finished frames append to the history. `GET /v1/recipes/{id}/runs/{run}` is new:
    the page carries summaries, and the corpus pane and the inspector need the files a run
    resolved with their sizes, which only the record holds. Estimated token counts are coloured
    and say the server reported no usage; a gauge it did not report says `not reported`; a
    refused parameter is named from the run's warnings. `c` marks a base run and the selected run
    shows token and latency deltas, or tokens alone when a duration is missing. **Tests:** nine
    in the lab module (refused ranges, empty optional knobs, the strategy cycle, a tool toggle, a
    cancelled draft, selector parsing, comparison, the budget meter and the inspector) and one in
    `crates/acpilotd/tests/recipes.rs` for the record route and its `404`.
  - **Open:** promotion is not here: `POST /v1/recipes/{id}/promote` is P4.5-9, so the lab saves
    and runs but writes no `agents.toml`. A run is not cancellable once started; closing the page
    leaves it streaming into a lab nobody draws. Corpus selectors belong to the run request, not
    the recipe, so they start empty each time the page opens and only the record remembers what a
    run used. The web and desktop labs do not exist yet; they use the same routes.
  - Three panes: recipe (master prompt, sampling sliders, context budget, tool ceiling), corpus
    (globs, resolved file list with sizes, budget meter), output (streaming text, run history).
  - Gauges show only what the provider reported: first token, tok/s, stop reason, usage. Estimated
    tokens are drawn differently from reported ones, and the difference is stated in words.
  - "Effective request" inspector: the exact JSON that was sent, with any parameter the server
    refused listed beside it. Debugging a local model is mostly finding out which knob the
    server dropped — and Acpilot can only report refusals, not silent disregard, so it says so.
  - Compare mode: two runs side by side with a token and latency delta; promote is one keystroke
    from here, and it warns first.

- [x] **P4.5-9 · Promotion** (1d)
  - **Result (2026-11-13):** `POST /v1/recipes/{id}/promote` writes one `[[agents]]` block —
    `transport = "acp-stdio"`, `command = "acpilot-agent-lm"`, `args = ["--recipe", "<id>"]`,
    `restart = "on-crash"` and `env = { ACPILOT_RECIPE_PROFILE = "work" }` — under a
    `# acpilot:promoted recipe="recipes/<id>.toml" mtime="…"` comment. The text edit and its
    rules are `crates/acpilot-agent/src/promote.rs`, shared with the CLI: a second promotion
    replaces the block instead of appending one, and an entry with the same id that has no
    marker is `409` and is left byte-for-byte alone. `acpilot agents rm <id>` removes the
    block, and removes the file when it was the last agent, which is exactly the state before
    promotion. The registry now loads a missing `agents.toml` as an empty list, so a daemon
    started before the first promotion lists the new agent on its next read instead of after a
    restart, and removing the last entry returns it to an empty list. Warnings travel in the
    response and never block: a model that did not call the tools probe, a provider that
    could not be asked, and `tools.search` (which ACP cannot offer) are each named with the
    reason. **Tests:** eleven in `promote.rs` (create, replace, hand-written refusal for both
    directions, preservation of neighbouring blocks and comments, deleting the last entry, an
    id the loader refuses, a quoted label), three in `crates/acpilotd/tests/recipes.rs`
    (promote then re-promote with `GET /v1/agents` showing it, `409` for a hand-written id,
    `404` for a recipe that is not there) and one in `crates/acpilot-cli/tests/cli.rs` for the
    reversal.
  - **Open:** two of the ticket's three warnings are not computable from what exists. The run
    log records model-only runs, which never call a tool, so there is no tool-call validity
    rate to average over the last ten runs; that needs the ACP agent's turns to be recorded
    (P4.5-11's DoD). Nothing in the tree reports host memory, and a token window is not a byte
    quantity, so "the window exceeds host memory" has no arithmetic to implement yet. The lab
    still has no promote key: promotion is the route and the CLI reversal, and the lab's one
    keystroke is open with the web and desktop labs. There is no `acpilot recipes promote`
    verb; the route is the contract, as with the other recipe routes.
  - Write the `agents.toml` entry (`transport = "acp-stdio"`, `command = "acpilot-agent-lm"`,
    `args = ["--recipe", "<id>"]`, `env = { ACPILOT_RECIPE_PROFILE = "work" }`), with a comment
    naming the recipe file and its mtime, and refuse to overwrite a hand-written entry.
  - Warn — not block — when the recipe's model never passed the tools probe, when tool-call
    validity is below 90% across its last ten runs, or when the window exceeds host memory.
  - `acpilot agents rm <id>` reverses it exactly; a promoted agent is a manifest line, not a
    migration.

- [x] **P4.5-10 · ACP bridge for remote drivers** (2d)
  - **Result so far (2026-11-13):** the local transport is served. `acpilotd --acp` answers
    ACP over stdin/stdout for the profile the daemon was started with, and it is the same
    state a request with that profile's header would reach — same workspace, agents and
    broker (`Profiles::state`, `crates/acpilotd/src/bridge.rs`). `session/new` checks the
    driver's `cwd` is inside the workspace, then opens one of this profile's agents: the
    only declared agent when there is one, or the one named in `_meta.acpilot.agent`, and
    several unnamed agents are refused with the list rather than guessed at.
    `session/prompt` runs the turn through `Sessions::ask` while a second subscription
    forwards the assistant's text chunks and the daemon's notices as `session/update`
    notifications, so the driver reads the words as they arrive; `session/cancel` reaches
    the session's owner task, and the stop reason is `end_turn`. stdout is the protocol, so
    nothing binds and no pidfile or token is written. **Tests:** five unit tests (one agent
    needs no naming, several are refused with the list and the way to choose, a named agent
    is honoured and an unknown one names what exists, a directory outside the workspace is
    refused, a prompt is its text blocks and an image is dropped rather than described) and
    one end-to-end test that spawns the binary with `--acp` and drives it with a real ACP
    client — handshake, `session/new`, a prompt, `chunk 1|chunk 2` received as notifications,
    and `end_turn`.
  - **Remote half landed (2026-11-15).** `[acp.bridge] enabled = true` with an explicit
    `bind` starts a second listener, and the daemon refuses to start rather than enable a
    port it was not told to bind. A driver claims a single-use two-minute code at
    `POST /pair` and receives a bearer token once; the ledger (`<profile>/drivers.toml`,
    `0600`) keeps an Argon2id hash of it, the scopes actually granted, the client name from
    `initialize`, and the session and prompt counts. `POST /acp` dispatches `initialize`,
    `session/new`, `session/prompt`, `session/cancel` and `session/answer_permission`, and
    `GET /acp/events` is the driver's notification stream. Scopes default to
    observe/prompt/cancel; `answer_permissions` needs the person's grant when the code is
    issued, and a driver answering without it is `-32003`. A driver owns the sessions it
    opened: another driver's prompt, cancel or answer is refused. A fixed 60 requests a
    minute per driver. The cockpit serves `POST /v1/acp/pairings`,
    `GET /v1/acp/{bridge,drivers}` and `POST /v1/acp/drivers/{id}/revoke`; a revoked
    driver's next call is `401` and its row stays. **Tests:** six ledger unit tests, two
    router unit tests, and seven in `tests/acp_bridge.rs` — single-use and expired codes,
    missing and wrong tokens, scope escalation, a granted answer reaching the broker,
    revocation, a prompt through a real mock agent, and the scripted driver waiting while
    the cockpit answers.
  - **Both transports now forward the whole turn (2026-11-16).** One
    `acpilotd::acp_update` translates the session record for the stdio bridge and the
    remote stream, so a driver reads assistant text and thoughts, a tool call's start
    and every patch, the plan, the mode id and the daemon's notices. A patch carries
    only the fields the agent changed, so a driver merges it into the row it has and
    the call's title is not blanked. Notices now keep their description — the old
    forwarder read `description` where the record writes `message`, so every notice
    reached a driver as a bare title. Compaction and a changed command list are still
    dropped: this schema version has no ACP update for either, and a notice would tell
    a driver something the protocol does not say. **Tests:** five unit tests over the
    payload shapes in `acp_update.rs`, and one in `tests/acp_bridge.rs` that prompts a
    real mock agent and reads the tool call, its completion, the plan and the mode
    change from a paired driver's stream.
  - **Result (2026-11-16):** the remaining cockpit half landed. Migration 4 adds
    `driver_id` to `sessions` and `grants`; `session/new` records the driver that opened
    it, a grant carries the driver that answered it, and `SessionSummary` exposes it, so
    the transcript answers "who asked for this?" without consulting the ledger. An
    HTTP-started session records `Some(driver.id)`; stdio and pre-migration rows record
    `None`. `[acp.bridge] require_token = false` skips the bearer check only when `bind`
    is loopback (the daemon refuses the config otherwise) and gives that unauthenticated
    loopback driver all four scopes; the default remains required. `[acp.bridge]
    rate_limit` sets requests per minute per driver, `0` disables it, and the default is
    still 60. `acpilot acp pair|bridge|drivers|revoke` are the CLI verbs, built on the
    client's `pair_driver`, `acp_bridge`, `acp_drivers` and `revoke_driver`. **Open:**
    driver id is not written to the generic event/audit table; the session and grant rows
    are the ownership record.
  - `acpilotd` serves ACP over stdio to a local client and over HTTP/JSON-RPC (bearer token,
    `argon2`-hashed, plus a single-use pairing code, two-minute expiry) to a remote one.
    Off unless `[acp.bridge] enabled = true` with an explicit bind address; loopback may skip
    the token, anything else may not.
  - `initialize` returns our capabilities and records the client name/version. Sessions opened
    by a driver record the driver id, so a transcript can answer "who asked for this?".
  - Scopes are intersected with the grant: `observe`, `prompt`, `cancel` by default;
    `answer_permissions` requires an explicit per-driver grant. Without it, a permission request
    from a driver-started turn is routed to the human's attached clients and the driver's call
    blocks — with a `Notice` explaining why, so it is never a mysterious hang.
  - Rate limits per driver, 0600 token file, TLS assumed to be terminated by a tunnel or reverse
    proxy in v0.1 (documented, not hand-waved), and `GET /v1/acp/{bridge,drivers}` for the
    cockpit's connection panel.

- [x] **P4.5-11 · Tests** (1.5d)
  - **Result so far (2026-11-13):** the request bodies are frozen.
    `crates/acpilot-model/tests/wire_snapshot.rs` sends one request with every knob set
    through both dialects and snapshots what left (`chat_body`), the refusal retry pair
    (`refusal_retry`), and the probe's two requests (`probe_requests`), with keys sorted so
    the snapshot records the body rather than `preserve_order`. It also pins the two things
    a snapshot cannot show: a server that answers 200 and silently ignores `top_k` is *not*
    reported as refusing it — the run says nothing because nothing was said — and a 200
    followed by a truncated body is `model_unavailable`, not half an answer. The snapshot
    earned its keep at once: `temperature: 0.2` and `top_p: 0.95` reach the wire as
    `0.20000000298023224` and `0.949999988079071`, because `SamplingParams` is `f32` and
    JSON widens it. Servers accept that, so it is recorded rather than changed.
  - **Streaming landed with it (2026-11-13).** `Backend::chat_stream` hands each piece of
    assistant text to a callback as the server produces it. The decoder does not assume
    chunk boundaries, joins tool-call fragments by index, and treats three things as
    errors rather than short answers: an error frame after the first delta, a transport
    that breaks mid-answer, and a stream that stops without `finish_reason` or `[DONE]`.
    A server that ignores `stream: true` and answers one JSON body is a complete answer,
    not an empty stream. `acpilot-agent-lm` posts each delta to the client as it arrives —
    ACP notifications are synchronous, so no forwarding task can reorder a chunk behind
    the turn's usage update — and draws `content` itself only when no delta was seen. The
    daemon's run route now owns a run task and emits `model.run.delta` per chunk, so the
    lab draws tokens as they are generated. **Tests:** eight in `tests/mock_stream.rs`
    (order, LM Studio's own route, an error frame mid-stream, a broken transport, an
    unfinished stream, a refusal retried before the stream starts, tool-call fragments,
    and the usage request that keeps a record measured),
    three parser unit tests, and the agent's stdio suite against a server that ignores the
    flag.
  - **Bridge tests landed (2026-11-15) with the remote transport.** `tests/acp_bridge.rs`
    covers the five the ticket named: a code is single-use and an expired one is refused by
    name, a missing or wrong driver token is `401` in the envelope, a driver asking for
    `answer_permissions` it was not granted holds only what it has and its answer is
    `-32003`, a granted driver's answer reaches the broker's waiting asker, and a revoked
    driver's next call is `401` while its row stays. Two more cover the DoD's shape: a
    driver opens a session and prompts a real mock agent to `end_turn`, and a driver without
    the grant prompts a permission-raising turn while the cockpit lists and answers it — the
    driver's stream carries the notice and never `session/request_permission`.
  - **The DoD's automatable halves landed (2026-11-15).** `POST /v1/recipes/{id}/runs/{run}/replay`
    re-sends the stored prompt and selectors; `tests/recipes.rs` compares the two HTTP bodies
    byte for byte. `acpilot recipes run <id> "…"` streams a run to stdout (`--json` prints the
    finished summary instead). The split is pinned through the process boundary
    (`crates/acpilot-cli/tests/cli.rs`, 2026-11-16): a fake daemon serves the frames
    `acpilotd` writes, and the test asserts thinking lands on stderr, a redirect of stdout
    holds the answer alone, and `--json` puts one object on stdout with nothing on stderr. `acpilot-agent-lm`'s stdio suite promotes a recipe, reads the
    manifest entry promotion wrote and runs the command it names through the P2 session smoke
    (`initialize`, `session/new`, a prompt, `end_turn`). The TUI test draws the permission a
    paired driver causes, while `tests/acp_bridge.rs` proves the driver's stream never carries
    it. `tests/lm_studio.rs` is the real-server end to end, ignored like the LSP tests that
    need a tool: `cargo test -p acpilotd --test lm_studio -- --ignored`.
  - **The live LM Studio half ran (2026-11-15).** `cargo test -p acpilotd --test lm_studio
    -- --ignored` passes against port 1234 with `ornith-1.5-9b@q4_k_m` loaded: the run streams,
    records usage, and replays into a second record. The earlier timeouts were the server
    stalling, not the adapter. Two faults were ours. The test read `status` off the
    `model.run.finished` frame's envelope instead of its `run`, which nothing caught because
    the test is ignored. And no stream asked for `usage`, so every streamed run recorded an
    estimate even where the server could measure it; LM Studio returns `prompt_tokens` and
    `completion_tokens` when `stream_options.include_usage` is set, on both `/v1` and
    `/api/v0`. `wire::stream_body` now sends it, `stream_options` is in the refusal retry list
    so a server that rejects the key is retried without it, and
    `a_stream_asks_for_usage_so_the_counts_are_not_an_estimate` pins the request.
  - **Reasoning is kept (2026-11-16).** A reasoning model writes its thinking before its
    answer, and a tight `max_tokens` can spend the whole budget there and answer nothing.
    The adapter now reads `reasoning_content` (and the `reasoning` spelling) from a
    streamed delta and from a whole body, delivers it on its own callback, and the run
    route emits it as `model.run.thought` rather than folding it into `model.run.delta`.
    The record keeps it in `runs.jsonl`, `GET /v1/recipes/{id}/runs/{run}` returns it, and
    the lab draws it dimmed above the answer, capped at half the pane so it never crowds
    the answer out. The ACP turn forwards it as `AgentThoughtChunk`.
  - **The session transcript and the CLI show thinking too (2026-11-16).**
    `a_promoted_agents_thinking_is_its_own_paragraph` in `crates/acpilot-tui/src/app.rs`
    feeds two `Thought` events and an answer chunk and asserts the thinking is its own
    `Kind::Thought` paragraph, kept apart from the assistant's and drawn as a thought row
    (which is what applies the dim italic style). The transcript's thinking rows fold with
    `Enter` like a tool call (`enter_folds_a_long_thought_to_one_row`): open by default,
    one `thinking · N lines · Enter opens it` row when folded, so a long reason can be put
    away without losing the answer. `acpilot recipes run` writes thinking to
    stderr as it arrives, so a terminal shows a reasoning-only run instead of an empty one
    while stdout stays the answer and `--json` stays one object.
    `tests/lm_studio.rs` gained `a_tight_budget_spends_it_thinking_and_the_run_says_so`:
    a recipe with `max_tokens = 48` spends the budget thinking, the stream carries
    `model.run.thought` and no delta, and the record read back from
    `GET /v1/recipes/studio/runs/{id}` keeps the reasoning. Both live tests pass in 3.2 s,
    run with `--test-threads=1` — parallel requests queue behind one loaded model and hit
    the 300 s chat timeout.
  - **A stalled stream is cancelled in a minute (2026-11-16).** `CHAT_TIMEOUT` still caps a
    whole generation at 300 s, but silence inside a streaming body is now its own failure:
    `STREAM_STALL_TIMEOUT` (60 s) wraps each read, so a provider that sends headers and then
    stops sending fails the run with "the stream stalled: the provider sent nothing for 60s"
    instead of holding the turn for the full five minutes. Dropping the body cancels the
    HTTP request, and the failure is recorded like any other `model_unavailable` run.
    `stall_guard` owns the timeout, and
    `a_quiet_stream_is_stalled_and_a_delivered_chunk_precedes_it` pins it with paused
    time after a delivered chunk, so the test spends no real minute.
  - Mock OpenAI-compatible server: model list, streaming chat, tool calls, a server that ignores
    `top_k`, a server that 500s mid-stream, a server that never finishes. Snapshot the exact
    request bodies so a param regression is a diff.
  - Bridge tests: expired code, wrong token, scope escalation refused, driver cannot answer a
    permission without the grant, revoked driver's next call fails with `401`.
  - **Fixed (2026-11-21): the flaky 404 in the CLI's recipes test.** `check (macos-latest)` in
    run `44869362697` (commit `acc8155`) failed once on
    `acpilot-cli::cli recipes_run_keeps_thinking_on_stderr_and_the_answer_on_stdout`,
    panicking at `crates/acpilot-cli/tests/cli.rs:245` after 0.179 s with "acpilot
    recipes run: http://127.0.0.1:49218/v1/recipes/demo/runs answered 404 Not Found with
    a body this API does not define". The other 1748 tests in that job passed, the job's
    rerun passed, and the same test has passed on macOS and Windows since. The fake's only
    404 is its fallback for a path that is not `/v1/health` and does not contain `/runs`,
    so the request line it read was empty or different from the one the client sent. The
    suspect is the fake's shape rather than the client: it reads only up to `\r\n\r\n`,
    answers, and drops the connection without reading the POST body, so a reset on the
    unread body can land on the client. The first fix to try is draining `Content-Length`
    bytes before answering (or accepting one connection at a time), and reproducing the
    failure with the test repeated under load;    this note exists so the rerun that made CI
    green does not become the reason nobody looks. **Fixed the same day:** `FakeDaemon`
    reads the body its request declares before it answers, so the close cannot race
    unread bytes; its fallback no longer guesses a 404 either — it knows `/v1/health` and
    `/v1/recipes/{id}/runs` and answers anything else with a `500` naming the path,
    because a guessed 404 reads as an API answer; the prompt is still ignored, it is just
    no longer left in the socket.
    **Sweep and reproduction (2026-11-21):** the old fake and the fixed one were each run
    200 times under a full `yes` load at 20 concurrent processes; neither failed, so the
    macOS 404 was not reproduced on Linux. Closing with unread bytes is a reset that this
    kernel does not turn into a lost answer here, so the fix is preventive rather than a
    demonstrated cure. What is tested is the drain itself: `the_fake_daemon_waits_for_`
    `the_declared_body_before_answering` opens a real socket, sends a head that declares a
    five-byte body and requires silence, then sends the body and requires the 200. The
    sweep found one other hand-written HTTP server, `OneFile` in
    `crates/acpilot-cli/tests/registry.rs`, which now shares `read_request` in
    `tests/support/http.rs`; it serves a single GET of a `.tar.gz`, so no body was ever at
    risk. The drain probe also caught a real cross-platform bug on its first CI run: macOS
    and Windows hand out accepted sockets that inherit the listener's non-blocking flag,
    so the body read returned `WouldBlock` at once and the fake answered before the body;
    `read_request` now makes the socket blocking first. Linux does not inherit the flag,
    which is why local runs were green. Every other
    loopback server in `tests/` is axum, which reads the body before the handler runs, and
    the `read_until` hits are the LSP stdio protocol and a pty harness, not HTTP.
  - **DoD:** `acpilot recipes run <id> "…"` streams from a real LM Studio on port 1234, the run
    record reproduces byte-identically on replay, `promote` produces an agent that passes the engine phase (P2)
    session smoke test, and a scripted ACP client paired as `devin` can prompt that agent while
    the permission prompt appears in the TUI and not in the script.

- [x] **P4.5-12 · Integration stats** (1d) — the shared contract landed:
  `acpilot_proto::stats::IntegrationStats` covers providers and agents, every figure carries
  `StatSource` (`server`, `configured`, `estimated`, `unknown`), and
  `acpilot_core::stats::{context_fill, credit_fill}` is the tested fill math both UIs use.
  - **Result (2026-11-16):** `/v1/stats` lists a `provider` row per declaration in
    `providers.toml`, ahead of the agent roster and in declaration order. A provider has no
    conversation, so its `context` is absent rather than zero. `credits` is read from the one
    balance endpoint this build knows — OpenRouter's `GET /api/v1/credits`, through
    `acpilot_model::balance` — with the declaration's `credential_ref`, and reports used,
    remaining and limit in USD with `source: server`. The read is cached for a minute: the bar
    polls every fifteen seconds, and a stats request is not a reason to hammer an account. A
    provider with no endpoint, a disabled one, a failed read, or a credential that cannot be
    read has no `credits` key rather than `0.00`; an unreadable credential is never sent
    anonymously. A row with a reading carries the read's timestamp, so a balance that stopped
    refreshing goes old; a quiet row carries its last probe. **Tests:** four in
    `acpilot_model::credits` (endpoint recognition, the spend/purchase mapping, a body with no
    purchase reporting nothing, the token-bearing read and a refusal against a loopback
    server) plus one in `acpilotd/tests/http.rs` (provider rows first, quiet, no invented
    credits).
  - **Open:** configured windows and plan ceilings have no field in `providers.toml`, so
    neither is reported and `window_tokens` stays absent; agent context still comes from the
    transcript rather than the provider's `max_context_length`. Only OpenRouter's balance URL
    is recognized — a provider that documents another one needs its own endpoint rather than a
    guessed URL.
  - Context: the window and usage come from the provider when it reports them (LM Studio
    `max_context_length`, `usage`) and from the session transcript (marked `estimated`)
    otherwise; no default window is ever substituted.
  - Credits: read from a provider that exposes a balance endpoint (for example OpenRouter's
    `/api/v1/credits`) or from a configured plan; a provider with no such endpoint shows no
    credits rather than zero. Local servers show a context bar and no credit bar.
  - One row per integration, including quiet ones, so the bar does not reflow when a provider
    stops answering; `updated_at` makes a stale reading visible.

- [x] **P4.5-13 · Skills** (2d) — `acpilot-skills` parses Agent Skills (`SKILL.md`: YAML
  frontmatter plus instructions) and resolves workspace `.acpilot/skills/<name>/` over a
  profile's `skills/<name>/` over an extension's `skills/<name>/`, with the
  name/directory/description limits enforced and 12 tests over temporary trees.
  - **Result (2026-11-16):** extensions can declare a `skills` contribution; the loader
    resolves its directory and `discover_scoped` merges it below profile and workspace, so
    a pack ships skills and activation decides whether they exist. `GET /v1/skills`
    lists every visible skill with its instructions and source, and `POST /v1/skills`
    validates a draft through the same parser before atomically writing `SKILL.md` into
    the workspace or profile; a rejected edit leaves the previous file intact. The model
    lab has a skills pane: `n` creates, `Enter` edits, `Space` adds the skill to the
    recipe, and `^S` saves with `^D` choosing workspace or profile. A recipe carries
    `skills: ["name"]`; `acpilot-agent-lm` appends those instructions to its system
    prompt at `session/new`, and a lab run does the same before assembling the corpus,
    warning beside the run when a named skill is missing.
  - **Result (2026-11-25):** every visible workspace and profile skill is appended to
    an external ACP agent's own system prompt at `session/new` and `session/load`,
    using ACP's `systemPrompt` field and the shared skill renderer. The field is sent
    only when the agent advertises `sessionCapabilities.systemPrompt`; an agent
    without the capability keeps its own instructions instead of receiving a field
    it would reject. A skill that fails to parse is logged and left out, not a
    reason to refuse the session. A session may name its own subset through
    `CreateSessionRequest.skills`: absent means every visible skill, empty means
    none, and a name the daemon cannot see is a `400` that lists the visible
    names. `New Session` in the TUI opens a picker with every visible skill
    ticked, and always starts another conversation so one agent can run with
    different skills. **Open:** the capability is the only delivery path, so an
    external agent that does not advertise it still receives none.
  - **Result (2026-11-27):** the five review notes on PR #368 are closed. Discovery
    keeps the skills that parse and names the ones that do not, so one broken
    `SKILL.md` no longer empties a session, hides the list or skips the name check.
    `New Session` asks which agent when the roster has a choice. The skill picker
    scrolls to the row the keys reach. The permission card keeps the keyboard over
    the picker. A recipe agent is not offered the picker, and a named set for it is a
    `400`. `AgentSummary.accepts_system_prompt` carries the one answer the daemon can
    give without a handshake. **Open:** that field is absent for every other agent,
    so a client learns their capability only from a session.
- [x] **P4.5-14 · Devin Review on #371** (0.5d) — the three findings the review posted
  after the five #368 notes merged: recipe runs resolve skills with the recovering
  discovery, `accepts_system_prompt` recognises the recipe agent through a path or an
  executable suffix, and the permission card keeps the keyboard over the agent picker.
  - **Result (2026-11-27):** the three findings are closed. `model_runs` and
    `acpilot-agent-lm` resolve recipe skills with the recovering discovery, so a
    malformed `SKILL.md` is a warning and the valid selected skills still reach the
    model. `accepts_system_prompt` matches the shipped recipe agent by file name, so a
    path or `.exe` spelling gets the same `false`, from the roster and from session
    validation. The permission card outranks the agent picker as well as the skill
    picker, and Escape puts the card aside with the picker still up. A second Devin
    pass on the fix PR found two more: an attached terminal still took the card's
    answer keys while a picker was under it, and `.EXE` missed the case-blind Windows
    lookup. The card now answers before terminal input in that overlap, and the
    suffix follows `CASE_INSENSITIVE_PATHS`. A third pass found one more: with the card
    over a picker, `Ctrl-D` — the review that answers the diff the card is about — died
    in the card's own dispatch. The review now outranks the card and the pickers it is
    drawn over (a terminal still keeps `Ctrl-D`), and the card outranks the terminal
    picker as it already did the agent and skill pickers. Tests: 152 in `acpilotd`, 336
    in `acpilot-tui`, with new cases for the malformed skill, both command spellings,
    the uppercase suffix, the card over the picker and the terminal, the card over the
    terminal picker, and the review opening over both.
  - **Open:** the fourth flag was not posted to GitHub; it is visible only in the Devin
    dashboard.

---

## Mod shop phase (P4.6) — Extensions: the mod shop (≈11 days)

Its own phase, numbered after the model lab for the same reason: no existing task id moves.
Decisions and the argument against WASM-everything: `site/src/content/docs/developers/decisions/0003-extensions-are-data-first.md`.

The shape: a **declarative** extension is a directory with `extension.toml` and assets — a theme,
language-server presets, agent presets, grammars, snippets, a keymap layer. It is installed once
into a content-addressed store and **activated per profile**; activation never rewrites your
config, it changes what the loader sees, so `profile diff` can still explain every value. The
registry is a signed static index reviewed by a human, with mandatory checksums and no
auto-update. Code extensions (transcript parsers, tokenizers) are Tier 2 and deliberately not in
v0.1 (D18).

- [x] **P4.6-1 · Manifest and loader** (1.5d) — done: `crates/acpilot-extensions`, 24 tests
  - `extension.toml`: `schema_version`, `id` (`publisher.id`), `name`, `version`, `description`,
    `publisher`, `homepage`, `min_acpilot`, and `[[contributes]]` entries with `kind` + path.
  - Unknown keys are errors; ids are namespaced so an extension cannot shadow a built-in; a
    contribution whose path escapes the extension directory is rejected before anything is read.
  - Loading is a pure function of the directory: no install-time script, no network.

- [x] **P4.6-2 · The built-ins become extensions** (2d) — done: `extensions/`, embedded with `include_str!`
  - Extract the two themes (`night-flight`, `paper`), the ten LSP presets, and the four agent
    presets out of Rust and into `extensions/` shipped with the binary, loaded through the same
    loader as anything installed. If the schema is wrong, the first build says so.
  - Built-ins are marked `built_in` and cannot be uninstalled, only shadowed by id namespacing.

- [x] **P4.6-3 · Store and verification** (1.5d) — done: `store.rs`, `ext add|verify|prune`
  - `~/.local/share/acpilot/extensions/<id>/<version>/` extracted atomically to a temp path,
    hashed (SHA-256 over a sorted file list), then renamed. A mismatch is `Blocked`, never a
    warning, and a blocked extension is invisible to every loader.
  - `acpilot ext verify --all` rehashes the store; `acpilot ext prune` removes versions no profile
    activates.

- [x] **P4.6-4 · Registry: signed static index** (1.5d) — done: signed index, six verbs, `cargo xtask ext-index`
  - The curated list itself exists: `marketplace/index.toml`, reviewed by pull request; `acpilot ext add --from`
    installs. Downloading from a listing, checksums from the index, and the signature remain.
  - `index.json` (`{id, version, kind, checksum, size, publisher, min_acpilot, download}`) plus a
    detached signature. The maintainer key ships in the binary; `registry.trusted_keys` adds a
    private one. Signature failure is a hard error with the key id named.
  - `acpilot ext search|add|update|remove|list|show`; `--from <dir>` installs a path link for
    development; `--index <url>` for a private registry. No fetch on startup, ever.
  - **Progress 2026-11-18:** the signed index and the six verbs shipped. `marketplace/index.json`
    plus `index.json.sig` is the reviewed list, verified with `index.rs` and compiled into the
    binary, so `ext search` and `ext add` read this release's listings without a network call; a
    private registry uses `--index <path|url>` and the signature beside it. `--index` still means
    the listing file, not the archive's host. The maintainer key is `MAINTAINER_PUBLIC_KEY` (the
    release key's public half), and `registry.trusted_keys` in the global `config.toml` adds keys;
    a settings entry that tries to replace the maintainer id is refused, and every signature
    failure names the key it saw. `Store::install_from_archive` checks the archive's size and
    sha256 before unpacking, then requires the manifest to agree with the listing on id, version
    and publisher before renaming into the store; `archive.rs` unpacks gzip tarballs and zips and
    refuses absolute or climbing paths, symlinks, hard links and device nodes. `ext update`
    installs the newest listed version beside the old one (prune removes it), `ext remove`
    refuses while a profile activates the id, and `list`/`show` report store status beside the
    index. Tests: index validation and signature cases (including the shipped signature), archive
    shape and traversal, store installs from a real tarball, and six process-level CLI tests with
    a local signed index and a one-shot HTTP archive server. `ext add --from` links a checkout
    rather than copying it, so an edit is what the next reader loads. **Progress 2026-11-19:**
    `ext add --activate <profile>` installs and approves in one command, for an index install and
    a `--from` link alike; the approval is written only after the store accepted the bytes, and
    `--json` reports it as `activated_in` beside the summary whose `active_profiles` names it.
    **Progress 2026-11-19:** the unpacked tree has its own bound. The listing's `size` is the
    compressed download and says nothing about what a small gzip expands to, so `archive.rs`
    spends a budget of `MAX_UNPACKED_BYTES` (64 MiB) from each entry's declared size as it
    writes, naming the entry that crossed it; a download that passes the archive's own check but
    would fill the disk is refused whole, and the store's staging directory means nothing half
    unpacked survives.     **Open:** `--json` and the daemon's `/v1/extensions` surface are P4.6-10,
    and adding a listing means re-signing `index.json` with the maintainer key, which is a
    release-time step rather than something CI can do. **Result 2026-11-29:** that step is
    now one command. `cargo xtask ext-index` parses the reviewed `marketplace/index.json`,
    refuses a key whose public half is not the one every build trusts, signs the exact
    bytes, and verifies what it wrote through the same function a client reads before it
    exits successfully. `marketplace/README.md` documents the invocation. **Open:** a
    private registry signs its own index with its own key, which this task does not hold;
    that flow stays the registry's.

- [x] **P4.6-5 · Activation and precedence** (1d) — done: `activation.rs`, `effective.rs`, `ext why`; the daemon's `extension.changed` event waits for the mod-shop phase's task P4.6-10
  - Per-profile `extensions.toml` activation list; precedence built-ins < activated extensions <
    profile's own config. `acpilot ext why rust-analyzer` prints the chain that produced the
    effective preset, reusing the `profile diff` origin machinery.
  - Deactivating restores the previous answer without a restart; the daemon emits
    `extension.changed` and every attached UI re-reads the registries.

- [x] **P4.6-6 · Themes as data** (1.5d) — done: one token schema, one resolver, and a live
  switch on all three surfaces
  - Token schema (`bg`, `bg_panel`, `text`, `text_muted`, `accent`, `accent_high`, `border`,
    `success`, `warning`, `danger`, plus syntax classes), shared by TUI, GUI, and web; hot switch
    via `prefs.changed`.
  - CI runs a contrast check over every theme token pair and fails below AA, because "it looked
    fine on my monitor" is how a theme ships unreadable. **Done with the mod-shop phase's task P4.6-1**: 34 pairs per
    theme (17 foreground tokens x 2 surfaces), `built_in_themes_meet_wcag_aa`. **Consumers and settings done**:
    `theme` plus `theme_tui`/`theme_gui`/`theme_web` in the settings cascade, one shared
    `ThemeRegistry` resolver, the TUI drawing every pane from it, the desktop app and the daemon's
    page reading the same palettes. **Hot switch done on all three surfaces**: the TUI watches
    the settings files and recolours on save, the web page is resolved per request, and every
    desktop window follows the daemon's `prefs` frames (`acpilot-gui::daemon::follow` into
    `recolour_on_settings`) — that frame is the `prefs.changed` announcement the stream carries.
    **Finished (2026-11-19):** the window resolves the theme from the daemon's `GET /v1/themes`
    rows rather than only the binary's built-ins, so a theme an activated extension ships is
    drawn too; an `extension.*` frame refetches that list and re-applies the current preferences
    (an activation changes what a theme resolves to without changing the preferences), and a
    window opened after a save reads the newest theme instead of the launch one.

- [x] **P4.6-7 · Presets that point at programs** (1d) — done: agents and language servers
  merge from an activated pack, and both pin questions name the pack
  - A `language_servers` or `agents` contribution merges into the typed registries; a command it
    introduces is trust-pinned on first run (P7-12) exactly like a hand-written one, and the pin
    UI names the extension so the question is "trust rust-analyzer from acpilot.rust-pack?" rather
    than a bare binary path.
  - Progress: an activated extension's `agents` presets are resolved per request and merged into
    `GET /v1/agents`, session start, and the ACP bridge's choice of agent. `AgentSummary.extension`
    names the pack and the trust route returns it, so a pin dialog can ask about
    `test-agent from acpilot.test-agents` rather than a bare path. The profile's `agents.toml` wins
    an id collision, and a broken activation list is logged without hiding the manifest's roster.
  - Progress (2026-11-19): an activated extension's `language_servers` presets now join the
    daemon's table. `AppState::extension_language_servers` reads them from the same verified
    activation list the roster uses, and `refresh_language_servers` registers them before every
    table read, so a preset replaces the build's row for its language in `GET /v1/lsp/servers`,
    references, diagnostics, and formatting, and deactivating the pack restores the built-in
    without a restart. A language only a pack names is listed after the build's four, and the row
    carries the pack id internally (`ServerState.extension`). The wire row carries it too
    (`LspServerSummary.extension`), absent for the build's own rows, so the id a pin dialog needs
    is not trapped inside the daemon.
  - Progress (2026-11-20): the pin question is drawn. The TUI's agent picker marks an `untrusted`
    row with `not approved` and the pack it came from; `Enter` on that row opens a card naming the
    agent, the pack and the exact command instead of starting a session, and `y` records the pin
    through `Client::trust_agent` (`POST /v1/agents/{id}/trust`) before the roster is re-read.
    `n`/`Esc` writes nothing, and a roster that loses the agent closes the question rather than
    leaving a card nobody can answer. The status line names the pack that was just approved and
    says to pick the agent again: approving a binary is not starting it. Tests: the question
    replaces the picker instead of starting a session, `y` answers once, `n` writes nothing, and
    both the marked row and the card are asserted by their text.
  - Progress (2026-11-20): the language-server half has its question. A pin for a server's program
    lives in `lsp_server_pins` (schema 5, `migrations/0005_lsp_server_pins.sql`) and is written by
    `POST /v1/lsp/servers/{language}/trust`: the route takes a language so the URL is one a client
    can build, resolves that row's program, and stores the SHA-256 of the bytes under the
    *program*, because `typescript-language-server` answers for two languages and one approval has
    to cover both. `GET /v1/lsp/servers` reports `untrusted` for a row whose pin no longer matches
    the file, in place of its lifecycle state — the same shape `AgentStatus::Untrusted` has — and
    the row still carries the pack id, so the question names it. The TUI's palette **LSP status**
    row sends the list instead of a line when a row is waiting for an answer, draws a card naming
    the program, the language and the pack, and `y` records the pin through
    `Client::trust_language_server`; `n`/`Esc` writes nothing and the status line says the server
    will not start. Approving is not starting: the card leaves "approved rust · rust-analyzer from
    acpilot.rust-pack", and the line still reports the row as stopped. Tests: the store replaces a
    program's pin rather than accumulating one, the daemon reports a stale pin and the route clears
    it (then reports it again after the file changes under the approved name), a language with no
    row is `404`, a daemon with no store is `409`, the route is in the served document, and the TUI
    asks, answers once, and writes nothing on `Esc`.
  - Open: the routing map now covers the languages a pack can name (P4.6-8's routing half), so a
    `go` preset is reachable from a `.go` file, and a pin that no longer matches is refused at
    start rather than only reported (P7-12): references, diagnostics and formatting fall back
    instead of spawning the changed binary. Grammar loading for the editor is still P4.6-8's.
  - **Result (2026-11-29):** both halves shipped. An activated pack's `agents` presets join
    `GET /v1/agents`, session start and the bridge's choice of agent, and the row names the pack
    (`AgentSummary.extension`); an id the profile declares wins the collision. Its
    `language_servers` presets join the daemon's table before every read, replace the build's row
    for that language in listing, references, diagnostics and formatting, and give the row back
    when the pack leaves. The question names the pack in both cases: the TUI marks an unapproved
    agent `not approved` with its pack and `Enter` opens a card naming agent, pack and command
    instead of starting a session, and an LSP row reports `untrusted` until
    `POST /v1/lsp/servers/{language}/trust` records the program's digest, which is keyed by
    program because one server answers for two languages. Approving starts nothing. Tests, run on
    2026-11-29: `an_activated_agent_preset_joins_the_roster_and_names_its_extension`,
    `a_language_server_pin_is_a_question_about_the_program_a_pack_names`, the trust route suite,
    `a_pin_that_no_longer_matches_refuses_the_program`,
    `profile_beats_extension_beats_builtin` and
    `the_pin_question_names_the_pack_the_program_and_the_answer`. **Open:** the editor's grammar
    loading stays with P4.6-8.

- [x] **P4.6-8 · Grammars** (2d)
  - Prebuilt tree-sitter `.wasm` + `highlights.scm`/`indents.scm`, loaded lazily on first file of
    that language, with a parse-time budget and a visible "grammar missing" fallback rather than
    plain text and no explanation.
  - Progress (2026-11-20): the routing half is in, because a grammar the editor can load is worth
    nothing if a `.go` file cannot reach the server a pack declared for it.
    `acpilotd::lsp::language_of` now reads an extension against `LANGUAGES`, a table of the
    protocol's language ids and their extensions, instead of four hardcoded arms: `go`, `c`,
    `cpp`, `java`, `ruby`, `php`, `csharp`, `lua`, `kotlin`, `swift`, `dart`, `zig`, `haskell`,
    `elixir`, `html`, `css`, `json`, `yaml`, `toml`, `sql`, `bash` and `markdown` join the four
    the build ships a server for. A language with no row still answers from the parse tree rather
    than being refused here, so the table can grow ahead of the servers. A test pins that every
    built-in `SERVERS` id has a routable extension. The grammars themselves — wasm, queries and
    lazy load — are the rest of this task.
  - Progress (2026-11-21): the visible fallback is in. A file with no grammar says `no grammar`
    in the editor's language badge. Plain text is an explained fallback, not a silent one.
  - Progress (2026-11-21): wasm grammar loading is in. `acpilot-extensions` reads a grammar
    directory's `manifest.toml`, `grammar.wasm`, `highlights.scm` and optional `indents.scm` into
    a `GrammarAsset`; `acpilot-text` compiles it lazily on the first file of that language through
    tree-sitter's `wasm` feature and a `WasmStore`. A 50 ms budget is checked after the parse, and
    an over-budget tree is discarded so the file stays plain. `acpilot-tui` registers a profile's
    grammar contributions at launch, and the editor resolves a path through the registry before
    falling back to the built-in suffix table. A failed wasm load says `grammar missing`; a path
    with no grammar says `no grammar`. A second watcher follows the activation list and replaces
    the extension set, so activating or dropping a pack re-resolves the open file without a
    restart. A committed `simple` wasm fixture now drives `Grammar::from_wasm` through a parse and
    a highlight query, so the compile path has an end-to-end test. **Open:** the fixture is a
    minimal grammar, not a real language pack, and a changed store still needs a restart.
  - **Result (2026-11-29):** the task's three promises hold and were re-verified. A pack's
    `grammars` directory is read into a `GrammarAsset` (manifest, `grammar.wasm`, required
    `highlights.scm`, optional `indents.scm`); `Grammar::from_wasm` compiles it on the first file of
    that language through a `WasmStore`, and `Grammars` caches the compiled grammar and a miss, so a
    directory of the same unknown suffix is not retried per file. A 50 ms budget is checked after
    the parse and an over-budget tree is discarded. The editor resolves a path through the
    registry, falls back to the built-in suffix table, says `grammar missing` when a wasm grammar
    will not load and `no grammar` when no grammar exists for the suffix — the fallback is visible
    in the language badge. The TUI registers the profile's grammars at launch and a second watcher
    replaces the extension set when the activation list is saved, so activating or dropping a pack
    re-resolves the open file without a restart. Tests, run on 2026-11-29:
    `a_wasm_grammar_parses_and_paints` (the committed `simple` fixture through a parse and a
    highlight query), `grammar_contributions_are_read`,
    `a_grammar_update_replaces_the_extension_set_and_the_open_file` (a bad wasm module says
    `grammar missing`; dropping the pack says `no grammar`) and
    `a_file_with_no_grammar_says_so_in_the_badge`. That is the `grammar that fails to parse
    degrades visibly` case P4.6-11 was waiting on. **Open:** `indents.scm` is read and carried but
    no indent engine consumes it yet, the `simple` fixture is minimal rather than a real language
    pack, a changed store (as opposed to a changed activation list) still needs a restart, and the
    50 ms budget has no test because the fixture cannot exceed it.

- [x] **P4.6-9 · Snippets and keymap layers** (0.5d)
  - Snippets in the editor's existing JSON format; keymap layers applied above the built-in one
    and below the user's own `keymap.toml`, with conflicts reported by `acpilot keys check`.
  - **Progress (2026-11-19):** keymap layers are read and applied. A `keymap` contribution is
    parsed by the loader (`KeymapLayer`: a `[keys]` table, and no `preset` — a pack moves keys,
    it does not choose the editing model). `acpilot-tui` applies the layers above the preset and
    below the profile's `keymap.toml`, at launch and on every save of that file; the layers are
    sorted by extension id, and each is checked as it lands, so a pack that takes a key already
    in use is refused with both verbs and the pack's id named. `acpilot keys check` builds the
    same table and prints it, so the command and the screen cannot disagree. The client watches
    the profile's `extensions.toml` as well as `keymap.toml`, so activating or dropping a pack
    changes the keys on that save rather than waiting for a keymap edit nobody made.
  - **Progress (2026-11-21):** the snippet loader is in. A `snippets` contribution is parsed from
    per-language JSON — `language`, and `snippets[]` with `prefix`, `body` lines and an optional
    `description` — into a `SnippetSet`. The loader rejects malformed JSON, empty bodies, empty or
    spaced prefixes and duplicate prefixes before activation.
  - **Progress (2026-11-22):** the editor can insert a snippet. `:snippet <prefix>` resolves the
    active pack's template for the open file's language. The expander handles `$1`, `${1:name}`
    and `$0`. It selects the first default. `Tab` and `Shift-Tab` walk the stops. Either key falls
    back to indent when no snippet is active. The body is one undo step. Moving the caret or a
    non-text edit ends the session. A save of the profile's activation list reloads the set without
    a restart. Tests cover the expander, the pane's stops and the command path.
  - **Progress (2026-11-22):** `:snippet` with no prefix opens a picker. It lists the open file's
    language's templates, filters by prefix or description as the person types, moves with
    `Up`/`Down` and `Tab`, inserts on `Enter`, and closes on `Esc` without touching the buffer.
    The rows are read from the active set on every key and frame, so a live reload narrows the
    list rather than leaving a stale one. A language with no templates says so instead of showing
    an empty card. **Open:** there is no completion trigger, and no `${1|a,b|}` choices.
  - **Result (2026-11-30):** both halves shipped and were re-verified. A pack's `[keys]` layer
    parses with no `preset`, applies above the built-in table and below the profile's
    `keymap.toml`, and is re-read when that file or the activation list is saved. Each layer is
    checked as it lands, so a key taken twice is refused with both verbs and the pack named.
    `acpilot keys check` builds the same table and refuses the same conflict, so the command and
    the screen cannot disagree. Snippet sets load from per-language JSON, `:snippet <prefix>`
    inserts one, and `:snippet` with no prefix opens a filtering picker. `Tab`/`Shift-Tab` walk
    the stops, a body is one undo step, and a live activation save replaces the set. The formats
    are documented on the manifest page and the command on the CLI page. Tests, run on
    2026-11-30: `a_pack_layer_sits_under_the_users_file`,
    `a_pack_that_takes_a_key_names_both_verbs_and_itself`,
    `a_snippet_selects_its_default_and_walks_its_stops`,
    `a_colon_snippet_command_inserts_the_active_packs_template`,
    `the_snippet_picker_lists_the_open_files_templates_and_inserts_one`,
    `esc_closes_the_snippet_picker_without_touching_the_buffer` and
    `a_snippet_update_replaces_the_active_set`; `acpilot keys check` printed the merged table from
    a clean checkout. **Open:** none for this task; the completion trigger and `${1|a,b|}`
    choices landed later the same day (below).
  - **Progress (2026-11-30, later):** the two Opens are closed. `Ctrl-Space` in insert mode opens
    the picker filtered by the word behind the caret and replaces that word with the chosen
    template; a caret behind no word opens the whole list. `${1|one,two|}` expands to its first
    option and keeps the rest, and `Tab`/`Shift-Tab` walk the options before they walk on. A
    choice may hold a literal comma or pipe behind a backslash. Tests:
    `a_choice_inserts_its_first_option_and_keeps_the_rest`,
    `a_choice_can_hold_the_characters_that_separate_it`,
    `an_unterminated_choice_stays_literal`,
    `a_choice_stop_cycles_its_options_and_moves_what_follows`,
    `the_completion_trigger_fires_on_the_word_behind_the_caret` and
    `tab_walks_a_choices_options_and_then_the_stops`. `acpilot keys check | head` no longer panics: the
    CLI prints through a writer that treats a closed reader as the end of the page.

- [x] **P4.6-10 · API and CLI** (1d) — done: `acpilotd::extensions`, `extension.*` frames on
  `/v1/events`, and `--json` on every `acpilot ext` verb
  - `GET /v1/extensions`, `GET /v1/extensions/{id}`, `POST /v1/extensions`,
    `POST /v1/extensions/{id}/activate|deactivate|verify`, `DELETE /v1/extensions/{id}`,
    `GET /v1/themes`; SSE `extension.*`. CLI mirrors it, `--json` everywhere.
  - Install verifies the index signature, the archive's size and sha256, and that the manifest
    agrees on id, version and publisher; activation writes one profile's `extensions.toml` and
    removal is refused while any profile activates the id. `GET /v1/themes` applies inheritance
    and marks the surfaces whose settings select each theme.
  - The CLI verbs read the local store rather than the daemon, as P4.6-4 established, so an
    editor can be repaired when its daemon is the broken thing. Their `--json` documents are
    built from the same rows the routes serve.

- [x] **P4.6-11 · Tests** (1d)
  - Manifest matrix (missing fields, unknown keys, path traversal, id collision); checksum mismatch
    → `Blocked` and invisible; signature failure; install→activate→use→deactivate→use cycle;
    precedence snapshots; theme contrast; a grammar that fails to parse degrades visibly.
  - **DoD:** `acpilot ext add acpilot.night-flight-pack`, activate it in `work`, and both themes
    plus the Rust preset appear in the TUI with no config edit; `acpilot ext why rust-analyzer`
    names the extension and the manifest version; a tampered extension is refused by name.
  -     Status: manifest matrix, checksum/store, activation cycle, precedence, contrast, the CLI
    verbs, signature failure (P4.6-4), a grammar that fails to load degrading visibly (P4.6-8),
    snippet insertion and keymap-layer precedence and conflicts (P4.6-9) are covered.
  - **Result (2026-11-30):** the DoD is met end to end. A local `acpilot.night-flight-pack`
    (a `night-flight-syntax` theme that extends the built-in, a `rust-analyzer` preset, and Rust
    snippets) was linked, activated in `work`, and launched in the real TUI under a temporary
    `XDG_DATA_HOME`/`XDG_CONFIG_HOME`: the status bar read `theme · Night flight syntax`, the
    snippet picker offered the pack's `fn` template and inserted it, and changing `theme` to
    `acpilot.night-flight` recoloured the running client. `acpilot ext why rust-analyzer` named
    `extension acpilot.night-flight-pack 0.1.0` and the built-in it overrides. A checksummed
    theme tampered after install was refused by name: `blocked acpilot.tamper@1.0.0: checksum
    mismatch`. **Progress (2026-11-30):** the store follows `ACPILOT_HOME` with the rest of
    Acpilot's state. `Store::default_root` and `activation::config_root` ask `acpilot-profile`,
    the one crate that reads the variable, so a portable install keeps `extensions/` and
    `profiles/` in one directory; `the_default_roots_follow_acpilot_home` proves it through the
    CLI with only the variable set. **Progress (2026-12-01):** the DoD runs through the signed
    index now, not a checkout. `the_dod_pack_installs_from_a_signed_index_into_the_default_roots`
    serves the archive over HTTP, signs an index with a throwaway key the config trusts, and
    installs `acpilot.night-flight-pack` with `--activate work` under one `ACPILOT_HOME`. It then
    reads `ext why rust-analyzer` back as `extension acpilot.night-flight-pack 0.1.0`, finds the
    pack's theme in `ext themes`, and tampers with the installed theme to prove
    `blocked acpilot.night-flight-pack@0.1.0: checksum mismatch`. No `--from` and no `--store`:
    the default roots are the ones a portable install uses.
    `the_tui_writes_nothing_outside_its_portable_directory` launches the real TUI on a pty with
    `ACPILOT_HOME` set and `HOME`/`XDG_*` pointed at a second tree. The launch writes the default
    profile and its session store under `ACPILOT_HOME`, and the second tree holds exactly what the
    test created. **Open:** a signed registry release still needs the maintainer's key. The test
    signs a private registry the way `cargo xtask ext-index` signs the shipped one.
    The stale-pidfile test names the discard port rather than a port it bound and dropped: a released
    ephemeral port can be handed to a neighbouring test's listener, which made that test answer for a
    daemon it had declared dead.

- [x] **P4.6-12 · Import from other editors** (future, not v0.1)
  - TextMate `.tmTheme` is done (`acpilot ext import-theme`). VS Code (JSON themes, node
    extensions) and Zed's marketplace (server + WASM code extensions) are deliberately future
    work: importing a code-bearing extension means either translating its declarative parts or
    growing a runtime, which is the decision in ADR 0003. Start with VS Code themes, which are
    data, and keep the curated list reviewed by pull request.
  - **Checked 2026-12-01:** VS Code JSON themes are the right start. A theme file's `tokenColors`
    has the same `{scope, settings: {foreground}}` shape that `from_tmtheme` already maps, so the
    syntax half is `apply_scope` unchanged. What is new is a `colors` table resolved into
    `UiToken` (`editor.background`, `editor.foreground`, `editorLineNumber.foreground`,
    `sideBar.background`, `focusBorder`, `terminal.ansiGreen`, `ansiYellow`, `ansiRed`), an
    appearance taken from the file's `type` rather than from the background's luminance, and a
    `scope` that may be an array. The work is one `from_vscode` beside the plist parser plus a
    format sniff in `ext import-theme`. It needs no runtime and no network. A directory install
    (a `package.json` naming `contributes.themes`) is a second step, and code-bearing VS Code
    extensions stay future work.
  - **Progress (2026-12-01):** VS Code JSON themes import. `from_vscode` reads the `colors` table
    into ten interface tokens and passes `tokenColors` through the TextMate scope map, with a
    scope allowed to be a string or an array. The theme's `type` decides light or dark before the
    background's luminance is consulted, because a theme that calls itself light and paints one
    dark panel is still a light theme. `acpilot ext import-theme` picks the reader from the
    document's first character, so one command takes either format. The reader accepts comments
    and trailing commas because VS Code writes both, and a `tokenColors` that names another file
    comes back as a warning rather than an empty syntax map with no explanation. Tests:
    `a_vs_code_theme_maps_its_colours_and_scopes`,
    `a_vs_code_light_theme_is_light_because_it_says_so`,
    `a_vs_code_theme_without_a_type_reads_its_background`,
    `a_vs_code_theme_naming_a_file_for_token_colors_inherits_syntax`,
    `a_vs_code_document_that_names_no_known_colour_is_refused`,
    `a_vs_code_document_is_read_through_comments_and_trailing_commas`, and the CLI's
    `import_theme_reads_a_vs_code_json_theme` and
    `import_theme_refuses_a_file_that_is_neither_format`.
  - **Progress (2026-12-01, folder install):** a VS Code theme folder installs through the
    `package.json` it carries. `vscode_theme_entries` reads `contributes.themes`, drops the
    leading `./` a real package writes, and refuses a path that leaves the folder before a file
    is opened. One theme keeps the id the command was given. Several install under
    `<id>.<label>`, with the label reduced to a lowercase id segment and a collision refused
    before anything is written. Tests: `a_package_names_the_themes_it_contributes`,
    `a_theme_without_a_label_takes_its_file_name`,
    `a_package_path_that_leaves_the_folder_is_refused`, `a_package_with_no_themes_is_refused`,
    the CLI's `import_theme_installs_every_theme_a_folder_contributes`,
    `a_folder_with_one_theme_keeps_the_id_it_was_given` and
    `a_folder_without_a_package_json_is_refused`, and
    `an_imported_vs_code_theme_reaches_the_tui`, which imports the folder, names the theme in a
    profile's `config.toml`, launches the real TUI on a pty, and finds the imported accent on
    screen while the built-in accent is absent.
    **Progress (2026-12-01, `uiTheme` hint):** a package's `uiTheme` is an appearance hint for
    each theme it contributes. The file's own `type` still wins, because the theme is saying it
    about itself, and a disagreement is printed as a warning rather than picked silently. With
    no `type`, `vs-dark`, `hc` and `hc-black` mean dark and `vs` and `hc-light` mean light; a
    value the importer does not know leaves the background to decide. Tests:
    `a_package_ui_theme_decides_when_the_file_is_silent`,
    `the_files_type_wins_over_the_packages_ui_theme`,
    `a_ui_theme_that_names_no_appearance_leaves_the_background_to_decide`,
    `a_package_names_the_themes_it_contributes`, and the CLI's
    `a_folder_theme_takes_its_appearance_from_the_package_ui_theme`.
    **Progress (2026-12-01, named syntax file):** a `tokenColors` that names a file is followed.
    `token_colors_reference` reports the path with the `./` a package writes stripped. The caller
    reads the file beside the theme, and `from_vscode_with_sources` maps it in either format: a
    TextMate plist, a JSON list of rules, or a JSON object holding `tokenColors`. A named theme's
    globals are skipped, because its interface colours are not this theme's. A path that leaves
    the theme's directory is refused, and a named file that is absent leaves the syntax inherited
    behind a warning. Tests: `a_vs_code_theme_follows_the_syntax_file_it_names`,
    `a_named_syntax_file_may_be_a_textmate_theme`,
    `a_named_syntax_file_that_is_not_syntax_is_refused`,
    `a_syntax_reference_comes_back_without_its_leading_dot`, and the CLI's
    `import_theme_follows_a_syntax_file_beside_the_theme`.
    **Progress (2026-12-01, nested syntax file):** a named syntax file that names its own file
    is followed to the end. `syntax_reference` reports the file a syntax document names, and the
    CLI resolves each hop against the directory of the file that named it. A chain that repeats
    a path, or nests past eight files, is refused by name before anything is installed. A file
    that is absent at any depth still leaves the syntax inherited behind a warning. Tests: the
    CLI's `import_theme_follows_a_nested_syntax_file` and
    `import_theme_refuses_a_loop_of_syntax_files`, and the crate's
    `a_syntax_reference_comes_from_any_document_that_names_one`.
    **Progress (2026-12-01, Zed themes):** a Zed theme family imports every variant beside the
    others. `from_zed` reads the family's `themes` array, maps each variant's `style` table onto
    the interface tokens and its `syntax` table onto the syntax tokens, and takes light or dark
    from the variant's own `appearance`. One variant keeps the given id; several install under
    `<id>.<name>`. `theme_format` reads the format from the document, so `import-theme` takes a
    plist, a VS Code theme, or a Zed file without a flag. Zed's eight-digit colours report a
    partial alpha only, because an opaque `ff` loses nothing. A pty test opens a file in the real
    TUI and finds the keyword colour that a theme's named `syntax.json` supplies. Tests:
    `a_zed_family_imports_one_theme_per_variant`,
    `a_zed_theme_with_one_variant_keeps_the_id_it_was_given`,
    `a_zed_variant_without_an_appearance_reads_its_background`,
    `a_zed_appearance_that_names_neither_half_is_reported`,
    `a_zed_document_with_no_themes_is_refused`, `two_zed_variants_with_one_name_are_refused`,
    `a_document_is_read_as_the_format_it_is`, the CLI's
    `import_theme_installs_every_variant_of_a_zed_family` and
    `a_named_syntax_files_colour_reaches_the_tui`.
    **Progress (2026-12-02, theme folders):** a folder with no `package.json` is a set of theme
    files, so a Zed `themes/` directory imports in one command. Every JSON file under it is read
    by its own format. One file keeps the given id. Several install under `<id>.<file name>`,
    and a collision is refused before anything is written. The walk skips `package.json`, a
    hidden entry and a linked directory, so it cannot loop. A pty test imports a Zed family,
    names one variant in a profile's `config.toml`, and finds that variant's accent on screen.
    The built-in accent is asserted absent, so a silent fallback cannot pass. Tests: the CLI's
    `import_theme_installs_every_theme_in_a_folder`,
    `a_folder_with_one_theme_file_keeps_the_id_it_was_given`,
    `a_folder_with_no_theme_files_is_refused`, and `a_zed_variants_accent_reaches_the_tui`.
    **Progress (2026-12-02, folder formats):** a folder import reads TextMate `.tmTheme` files
    beside JSON themes, each by its own format. Every other file it leaves alone is named in a
    warning, with its path relative to the folder. A hidden entry is neither read nor reported.
    A Zed family's light variant paints its own panel background on a pty. Tests: the CLI's
    `a_folder_imports_tmtheme_files_beside_json_themes`,
    `a_folder_reports_the_files_it_does_not_import`, and
    `a_zed_light_variant_paints_a_light_background`.
    **Progress (2026-12-02, syntax and undeclared files):** a `.tmTheme` that a JSON theme in the
    same folder names as its syntax document is part of that theme, not a second one; it neither
    installs alone nor reads as skipped. A VS Code package names the theme files it does not
    declare, after the same exclusion, and `package.json` is not one of them. A folder with a
    theme file that does not parse fails before any of its themes install, which the CLI test
    `a_folder_with_a_broken_theme_installs_none_of_the_others` proves against an empty store.
    Tests: the CLI's `a_folder_does_not_import_a_file_another_theme_names_as_syntax`,
    `a_package_reports_the_theme_files_it_does_not_declare`, and
    `a_folder_with_a_broken_theme_installs_none_of_the_others`.
    **Progress (2026-12-03, quiet package warnings):** a package import names only the theme files
    it does not declare. A README, a licence or an icon beside the themes is not a theme, so the
    import does not name it. The CLI's `a_package_reports_the_theme_files_it_does_not_declare`
    proves both halves.
    **Closed 2026-12-02:** a theme file from TextMate, VS Code or Zed imports, including a
    folder of JSON and `.tmTheme` files, a `tokenColors` chain and a Zed family. **Open:** every code-bearing
    extension, which stays future work under ADR 0003. That is Zed's marketplace server with
    WASM code extensions and VS Code's node extensions. The curated list still carries themes
    only.

- **Planned shelf (2026-10-24)** — the component-system packs (`acpilot.web-components`, `.svelte`, `.vue`, `.lit`, `.solid`, `.react`, `.angular`) and `acpilot.blog`, written up on the docs site's *planned extensions* page
  (`site/src/content/docs/mod-shop/planned.md`). Each pack's first two layers — a grammar and a
  language-server preset — are shippable with the kinds this phase already defines; the third layer,
  rendering the component, needs a `preview` contribution kind plus a sandboxed panel that belongs
  to the desktop and web surfaces. Nothing is on the marketplace until it installs.

---

## Command line phase (P5) — CLI (≈6 days)

- [ ] **P5-1** `acpilot-cli` skeleton: `clap` derive, global `--json`, `--api-url`, `--token`, `--config`, `--profile`; client discovery of a running daemon (socket then TCP), auto-spawn daemon (`--no-spawn` to disable) with a 2 s readiness wait.
- [ ] **P5-2** Commands: `host add|ls|test|rm`, `workspace open|ls|rm`, `agents list|refresh|show`,
  `session new|ls|show|rm|fork`, `prompt <text> [--session <id|@alias>] [--file <path>] [--follow]`,
  `watch <session>` (follow SSE, render markdown to the terminal),
  `permissions ls|allow|deny|pending`, `files ls|cat|write`, `term attach`,
  `profile new|ls|show|use|rm|export|import|diff`, `lsp ls|restart|logs|status`,
  `diagnostics [--workspace] [--severity]`, `format <path...> [--check]`,
  `api <METHOD> <PATH> [--body]`, `tui`, `gui`, `serve`, `doctor`.
- [ ] **P5-3** Output layer: human tables/colour (`anstyle`), `--json` (stable, documented as an API), `--no-color`, `NO_COLOR`, `TERM=dumb` fallbacks.
- [ ] **P5-4** Completions + man pages generated at build time (`clap_complete`, `clap_mangen`) and shipped in release archives.
- [ ] **P5-5** `acpilot doctor`: toolchain checks, agent commands resolvable, keyring access, daemon reachable, host latency, WSL/ssh config parse results.
  - **Partially met (2026-11-08):** the detection half shipped under P12-4 — resolved root and profile, declared agents and whether their commands resolve, the four candidate agent programs on `PATH`, every language server this build knows, and one ACP `initialize` against the first declared local agent. Daemon reachability shipped the same day: `doctor` asks `GET /v1/health` at the endpoint a `tui` launch would use, with the resolved token, and reports running, a refused token, or no answer; it starts nothing and does not fail when none is running. Toolchain checks, keyring access beyond a manifest's own references, host latency and WSL/ssh parsing are still this task's.
- [ ] **P5-6** Exit-code contract documented in `--help` and tested: `0` ok, `1` general, `2` usage, `3` not found, `4` permission denied, `5` host/agent failure.
- [ ] **P5-7** Integration tests via `assert_cmd` + a temp daemon; snapshot help output.
  - **DoD:** every API endpoint reachable from the CLI; `acpilot prompt` streams a real agent's answer to stdout and exits non-zero on a failed turn.

---

## Editor phase (P6) — TUI editor (≈25 days)

The largest single chunk. Editor first, agent pane second, but both in one binary.

- [x] **P6-1** `acpilot-text`: rope buffer (`ropey`), `Selection`/`Cursor` sets, `Edit` ops (insert/delete/replace/indent), undo/redo grouping by 500 ms or word boundary, line endings + BOM preservation, `proptest` invariants (apply→undo == identity; no panics on random UTF-8). — **done 2026-10-28**
  - **Result:** five modules, 56 tests. `buffer` is the rope plus the two things about a file that are not text — how its lines end and whether it starts with a byte-order mark — held as metadata, so the rope holds `\n` only and saving writes the file's own ending back; a file that mixed endings is normalised to the majority and says so (`had_mixed_endings`) instead of being refused. `selection` is `Cursor`/`Selection`/`Selections`: ten motions, touching selections merged (two replacements over one range is corruption, not a drawing question), and `map_through`, which moves positions through an edit. `edit` turns insert/delete/replace/indent into clamped, ascending, non-overlapping `Replacement`s, so offsets computed against an older text land at the end rather than panicking. `history` records what an edit *was*, not a copy of the text: a run of single characters groups while the clock is inside 500 ms, the character class is unchanged and the caret is contiguous with where the last one went, and anything that is not one character is a step of its own. `document` is the seam a pane holds, where the buffer, the carets and the history move together and no edit can land without the history hearing about it.
  - **Two decisions worth the words:** time is a parameter of every edit, never a clock read inside, so the 500 ms rule is tested by passing the times it is about instead of sleeping; and motions keep no goal column — that is a property of a key sequence, not of a cursor — so a pane that wants one remembers it, and Up from the last line stops at the left edge of the line above.
  - **Three bugs the property tests found before any pane could:** a change's inverse was computed in the coordinates of the text *before* it instead of after, so a multi-caret insert undid to the wrong offsets; a backspace run over the end of a line produced two insertions at one point, where whichever applied second put its text first, so deletions that collapse together now go back as one insertion; and `then_some` built `head - 1` before asking, which is an underflow at the start of the buffer.
  - **Tests:** 8 in `buffer` (the endings, the mark, the refusals, positions counted in characters), 9 in `edit` (the clamping, the outdent rules, a tab that is one level whatever the style), 14 in `selection`, 12 in `history`, 13 in `document`, four of them `proptest`: undo-then-redo is the identity over random text and random ops, undoing every step is the text that was opened, no caret ever leaves the text, and arbitrary bytes are either text or `NotUtf8` at the byte that stopped them.
  - **Open:** no highlighting and no diff — `tree-sitter` and `imara-diff` are their own tasks — no undo that survives a save, and nothing draws a buffer yet, because the pane is P6-4. `ropey` stays 1.6.x while 2.0 is in beta.
- [x] **P6-2** `acpilot-text::highlight`: tree-sitter parse per buffer, incremental reparse on edit, `HighlightSpan` extraction for a visible line range only; grammar registry with lazy load; theme model (shared with GUI) loaded from TOML. — **done 2026-10-28**
  - **Result:** one module, `highlight`, with four pieces. `Grammar` is a language and its compiled `highlights.scm`; `Grammars` compiles one on first use and caches it, a miss included, so a directory of `.astro` files does not retry per file. `Highlights` owns one buffer's tree and is told when the text changed; `spans(&buffer, range)` answers for a char range only, because the tree covers the file and the query cursor is given the bytes a pane is about to draw. Spans resolve to `acpilot_palette::SyntaxToken` — the same ten tokens a theme file sets — so highlighting and theming cannot disagree about what a keyword is, and no theme has to learn tree-sitter's capture names. `CAPTURES` is the one table between the two, and it strips the dotted tail: `punctuation.bracket` is punctuation, `function.method.builtin` a function.
  - **Incremental, and how it is proved:** `sync` diffs the new text against the text it last parsed, calls `Tree::edit` with the span between them and reparses from the old tree. The edit is a common prefix and suffix rather than the list of real edits — coarser, never wrong, and cheap enough to run on every keystroke of a large file. Two property tests hold it: an incremental parse is byte-for-byte what a fresh `Highlights` says, over random text and random inserts, and no span ever leaves the text, overlaps, or comes out unsorted.
  - **Progress (2026-11-21):** tree-sitter's reuse can reshape ERROR nodes differently
    from a fresh parse, which the property test found on Windows: a paste at the start of
    a quote-heavy buffer painted a closing quote as a string that a fresh parse left
    plain. The witness is a deterministic test now. `sync` does not reuse a tree that
    contains an error, and reparses once without the old tree when an edit introduces
    one: a valid buffer keeps the cheap incremental parse, a buffer mid-sentence pays a
    whole one, because the colour has to describe the text under it.
  - **The bug that cost an afternoon:** a tree that is handed back to the parser *without* being told about the change is reused whole. The first keystroke in an empty buffer came back as a file with no nodes, and the fresh-parse property is what caught it.
  - **Captures are walked here, not by `tree-sitter-highlight`.** The reference crate parses the source itself and offers no range or tree, so using it would mean one parse for the visible frame *and* a second one that throws the incremental tree away. Instead the walk is ours and the reference is the oracle: a test runs both over a Rust, a Python, a JSON and a TOML fixture and asserts the same spans, which is how "the last capture for a node wins, and an unmapped one paints nothing" got settled — `@constructor` after `@variable` must not leave the class name looking like a variable. That dependency is dev-only.
  - **Tests:** 14 in the module — the mapping, the four grammars, a range that stays inside its lines, the edit diff (including that it never splits a `😀`), the registry's caching, extension-to-language, and the two properties above — plus the oracle test against `tree-sitter-highlight`. The crate is 70 tests.
  - **Open:** no injections (markdown in a doc comment, HTML in a JS string), no locals query (so a grammar cannot dim an unused variable), and four grammars compiled in — the other eleven of README §5 and every extension grammar are P4.6-8. The P0-3 note's unmeasured item, highlight cost for a 3k-line window, is still unmeasured; the design makes it a per-edit rather than per-frame cost, but that wants a number.
- [ ] **P6-3** TUI shell: ratatui `Layout` with editor pane, tab strip, status line (profile, mode, position), agent sidebar, transcript pane, command palette (`Ctrl-P`), which-key hints.
  - **Updated 2026-12-15:** Forge now ships a `base: ratatui` renderer at the pinned rev. ADR 0018 moves the TUI shell to a Forge document on that base, tracked by issue #449. The shell panes stay Rust through `ForgeLibrary::render`. The hand-drawn shell stays until the document matches the screen.
  - **Started 2026-10-25 (the shell, drawn):** `acpilot tui --demo` draws the whole interface from `crates/acpilot-demo` — files tree, tab strip and editor, agent sidebar, status line, stats bar, command palette, which-key hints, toast, and the permission card with the diff in it. The demo is a *worker*, not a branch in the app: it speaks the same `Update` channel `backend::spawn` does, so every pane is the real pane and the design cannot promise something the product has no seam for. The seeded world is data only, in protocol types, in a crate of its own, so the desktop app (P10) renders the same sessions, tree, buffer and diff instead of a second guess — that is what "the same three panels in every UI" costs to keep true. **Keys:** `Tab` cycles files → editor → sessions → prompt and never lands in the terminal (a shell wants the byte); `?` lists the focused pane's keys; `Ctrl-P` opens the palette. A command that is not built is tagged with its task, and running it raises a toast (`planned · P7-4 · Go to definition`, "not implemented in this build") that the next key dismisses, with the same sentence on the status line — a modal was rejected because the screen is being reviewed rather than used, and a dialog would turn every press into two. Under 100 columns the tree folds away rather than squeezing the editor, and the status line drops the address while the stats bar drops the model and latency. **Not in this pass:** the tree and the buffer are seeded (P6-6, P6-4), no split panes or mouse, and the transcript has no scrollback of its own. The layout, the keys and the questions it is meant to settle are `site/src/content/docs/developers/measurements/tui-shell.md`. **Tests:** six in `acpilot-demo` (the transcript's ordering, the permission naming the diff's file, the tree's flattening, every planned row naming a task, the seeded screen having colour and a prompt, and the palette holding both kinds of row), seven more in the TUI (the palette filtering and running a planned row, a query that matches nothing, a notice dismissed by the next key, the tree moving and a file naming P6-1, the editor's cursor and `Ctrl-S`, the demo seeded through the real renderer, and a narrow terminal dropping the tree) and three drawing tests (the three panels and both footer rows, the palette's task tags, and the toast). Verified by running `tui --demo` at 140×42 and 80×24: palette filtering, the toast, the tree's toggle and open, the editor cursor and the status line's position, the terminal picker, the seeded screen, and copy mode.
- [x] **P6-4** Editor pane: virtualised line rendering (only visible rows), horizontal scroll, gutter with line numbers + diff markers, current-line highlight, bracket matching, search-in-file (`/`), go-to-line. — **done 2026-10-28**
  - **Result:** the TUI's editor pane draws the seeded buffer as a real `acpilot_text::Document` now, and the arithmetic it needs is `acpilot-text::pane`, a new module of 20 tests. `Viewport` is two numbers — the first visible line and the first visible cell — plus a size, and it answers with the rows that fit and the cells of them the horizontal scroll left. `reveal` scrolls the least that puts a caret on screen, both ways, so a motion key never has to think about the view. `Find` is smart case, non-overlapping, per line, wrapping both directions, with `hit(offset)` telling the current match from the others by binary search because a pane asks once per cell it draws. `bracket_at` matches from the caret or the character just behind it, because the caret after typing `)` is past the bracket, and `parse_position` reads what a go-to-line box actually gets: `12`, `12:5`, `12 5`. The pane itself (`crates/acpilot-tui/src/editor.rs`) holds the document, one `Highlights` from the app's `Grammars`, the viewport, the git markers, the search and the two prompts, and paints rows as runs of a `SyntaxToken` plus a state — so the renderer maps tokens to theme colours and decides nothing about the text.
  - **The gutter is git's, since the same day:** `acpilot-git` grew `LineChanges` and a patch parser — `line_changes(patch, path)` reads a unified diff's hunk headers and its `+`/`-` runs for one file, keyed by the line number in the file as it is *now*, and a removal followed by an addition at the same place is one `~` rather than a `-` and a `+` for a line that never went anywhere. The editor is seeded with `line_changes(&demo.diff.patch(), path)`, so the marks beside the code and the diff in the permission card are the same edit read once instead of two lists that could drift; `Repo::line_changes(path)` answers the same type from the working tree, which is the call P6-6's tree will make. `EditorBuffer` lost its per-line `status` with it: what a line is, is the diff's question, not the buffer's.
  - **The mouse, in the pane it belongs to (started P6-12):** a click in the editor's text puts the caret on the cell it landed on and takes the keyboard. The pane tells the frame where its text begins (`EditorArea`: the border, the gutter, the rows), so the mouse does not repeat the layout arithmetic and cannot drift from it; a click on the numbers is furniture and falls through to the divider drag it looks like. The wheel scrolls the pane under the pointer by three lines without moving the caret and without taking the keyboard, because a wheel is pointed at a pane rather than aimed at a character. `column_at` is `caret_cells`'s inverse: a click inside a tab or a wide glyph lands on its left edge, and one past the end of a line lands at the end of it.
  - **Two decisions worth the words:** a viewport is measured in **cells**, so a tab is spaces to the next stop and `日` is two — measuring in characters puts the caret one column left of the glyph the first time a file has a tab in it, and every line after that is wrong. And the draw takes `&mut App` for the editor pane only: a viewport is calibrated against the cells a frame actually got, and a parse is asked for exactly the lines that frame will show, so measuring and painting are one step rather than two that can disagree.
  - **Three bugs the tests caught before anybody typed:** a row that started inside a tab emitted blanks from the column it began at instead of from the left edge of the window, which made every later cell one column per scrolled tab too wide; the bracket scan treated an opener as nesting while looking leftwards, so `)` never found its `(`; and a pane created before it was drawn (1×1 cells) opened the file scrolled to the caret's line and the caret's column — the seed then stayed mid-line and half-way down the file, which the showcase capture is what made visible.
  - **Tests:** 20 in `pane` (the rows that fit, a tab and a wide character, the clip and its blank remainder, the scroll that stops at the end of the file, `reveal` both ways, the go-to-line formats, the bracket pairs, the search's wrapping and smart case, a rescan after an edit, and three properties: no row is wider than its viewport, `reveal` always puts the caret on screen, every cell still names the buffer character it came from), 13 in the TUI's editor (the seeded cursor, clamping, the horizontal scroll, the gutter's width, the search and its messages, `Esc` putting the caret back, go-to-line refusing a typo, the bracket under the caret, tokens painted without losing a character, the match states, and a language with no grammar), 2 in the app (a find box taking every key including `?`, `Ctrl-G` landing on a line), and 3 drawing tests (a numbered gutter with a git marker and `const` in the theme's keyword colour, the current line highlighted across the row, `End` scrolling the buffer sideways, the prompt in the tab strip). The gutter half added six tests to `acpilot-git` (a patch's additions and the line a removal paired with them changed, a removal alone marking the line above the gap, a patch that names another file answering with nothing, a bare hunk taken to be the file asked about, and the working tree's own lines before and after a commit), one to `pane` (a cell landing on the character under it, inside a tab and past the end of a line) and one to the editor (the marks arriving from a patch rather than from the fixture), and the mouse added three to the app (a click putting the caret and taking the keyboard, a click on the numbers doing neither, and a wheel scrolling the view while the caret and the focus stay put) and two to the editor (a click inside a tab landing on its character, and a click placed from the window's own column when it is scrolled). The showcase capture was regenerated, which is what made the gutter's new letters visible in `site/src/data/screens.json`.
  - **Open:** the buffer is the seeded one — opening a file from the tree is P6-6, and the pane is read-only until insert mode (P6-5); nothing saves, because a save goes through the daemon's files API (P7-10 serialises writes per file). No soft wrap: a long line scrolls, which is a layout a pane chooses and changes what "one row" means. `n`/`N` walk one buffer; a workspace-wide result list is P6-6, and the palette's two rows now move the keyboard to the editor rather than naming a task. The `?`/`Tab` globals are suppressed while a prompt is up, which is a special case a keymap layer (P6-5) should own.
- [x] **P6-5** Keymap layer: Vim (normal/insert/visual, `hjkl`, motions, `:` commands) and a VS Code-ish default; `keymap.toml` overrides; `?` shows effective bindings. — **done 2026-11-07**
  - **Started 2026-11-01 (insert mode and undo):** the pane has two modes and says which. `Mode { Normal, Insert }` lives in `crates/acpilot-tui/src/editor.rs` because it is a property of the pane, not of the app: one mode's keys are text and the other's are commands, and the pane is the thing that knows which. Six keys get you in — `i` at the caret, `a` after it, `I` and `A` at the ends of the line, `o` and `O` on a line of their own (which leaves the caret on the new line, so `O` walks back up one because the newline lands at the old line's start). In insert mode every printable key is text and the rest are what a text field has: `Enter` a line, `Backspace`/`Delete` a character from either side, `Tab` and `Shift-Tab` a level in or out, arrows and Home/End move, `Ctrl-Z` undoes, `Esc` comes back. Undo is `u` or `Ctrl-Z` and redo is `Ctrl-Y` — not vim's `Ctrl-R`, because that is the client's refresh from every pane and a chord that means two things is a bug report.
  - **`?` and `Tab` are the buffer's in insert mode, and the app's outside it.** Both are handled above the pane-specific match, so insert mode had to be asked for before them: `Tab` cycles panes and `?` opens the key list everywhere else, and a text field that did either would be a pane arguing with itself. The chords above stay the app's — a pane that could not be left with `Ctrl-T` would be a keyboard with no way out. `?` is a typed character in insert mode, which is why the panel cannot list those keys while they are the pane's: the normal-mode list names the way in, and the insert keys are in `site/src/content/docs/developers/measurements/tui-shell.md`.
  - **Dirty is read off the history, not kept as a flag.** The history starts empty when a file is opened, so "there is a step to take back" is exactly "this text is not the text that was opened" — including after undoing all the way back to it, which a flag would get wrong. The tab shows `app.rs +` while it is true and drops the `+` when undo returns to the file. A save is still P7-10 and `Ctrl-S` still raises a toast naming it, so an edited buffer is honest about being unsaved rather than pretending it is a copy of the file.
  - **The mode is in the title.** `app.rs · insert` replaces `app.rs · read-only` — a mode change nobody notices is a pane whose keyboard appears to have stopped working, and the status line changes word with it. The design pass's `seeded` marker left the title to make room, which a test caught the hard way: at the 48 columns the editor is drawn at in the shell test, `· normal · seeded` pushed the running search out of the title entirely, so the smaller fact kept and the larger one lost. `demo · seeded` is still on the status line.
  - **Tests:** five in `editor` (typing landing in the document with undo back to the opened text and redo putting it back, backspace and delete from either side, `o`/`O` leaving the caret on the new line, a tab being one indent level, and a mode change saying so) and three in `app` (insert mode typing `!?` into the buffer with `?` not opening the key list and `Esc` giving the motions back, `Tab` indenting in insert mode and cycling a pane outside it, and undo/redo walking the edits with the dirty mark following) plus a drawing test that the title says which mode and the tab marks an edited buffer. 175 in the crate, 92 in `acpilot-text`.
  - **Visual mode, `:` commands and a goal column (2026-11-07):** `v` enters visual mode, where the motions extend the run instead of moving a bare caret; the title says `visual`, `y` copies what is marked, `d`/`x` delete it in one undo step, and `v`, `Esc` or a click leave it. `:` opens a command line: `:w` saves through the same daemon write `Ctrl-S` uses, `:q` refuses while the buffer is dirty and `:q!` discards, `:N` goes to a line, and `:e path` opens a file; anything else is refused by name. A run of Up/Down keeps the column it started from across short lines and forgets it after a horizontal motion, and Shift-click extends a selection from its start. `?` lists the new keys. **Tests:** four in `editor` (visual extension with a yank and a delete, the goal column surviving a short line and being replaced after `l`, Shift-click extending one run, and the command box handing its text back) and three in `app` (`v`/`l`/`y` copying from the seeded buffer, `:w` producing the same `SaveFile` request as `Ctrl-S`, and `:q` refusing a dirty buffer while `:q!` leaves), 214 in the crate.
  - **The keymap file (2026-11-07):** the keys are data now. `crates/acpilot-tui/src/keymap.rs` holds a `Context` (the app's keys, the editor's normal mode, visual mode), an `Action` per verb, a `Chord` per key and two presets: `vim`, which is the table this crate grew, and `vscode`, which moves with the arrows and Home/End instead of `hjkl`/`0`/`$` and puts the palette on `Ctrl-Shift-P` as well as `Ctrl-P`. The difference is the table, not the editor — a preset changes which key means `move-down`, not what `move-down` does. `keymap.toml` beside `config.toml` picks a preset and rebinds any verb by name under `[keys]`, and an empty list unbinds it. A name that is not a verb, a key that is not a key, or one key bound to two verbs in one context is refused with the word that was wrong, checked once the whole file is applied so swapping `palette` and `quit` is legal. A file that will not load leaves the client on the preset and says so on stderr before the screen is taken over. The client's keys (palette, key list, pane cycle, menus, terminal, review, transcript, stats sources, grep, refresh, quit, the two dividers, save) run through the table wherever they are answered, and the editor's normal and visual groups do too; `?` lists the bindings in force, client keys first, so rebinding the palette changes both the key and the panel.
  - **A chord has one spelling.** The pane compares `Shift` by the letter's case: `Ctrl-Shift-F` arrives as `F` on some terminals and as `f` with shift held on others, and both are one chord — while `Ctrl-F`, the editor's find, has to stay a different one, which is why `Ctrl-Shift-F` keeps the shift as a modifier after the letter is folded. A capital outside a chord is the key (`N` and `Shift-N` are one press), so `next-match` and `prev-match` do not need two tables. `Shift-Tab` is folded the same way, because terminals send either `BackTab` or `Tab` with the shift held.
  - **The other panes are data too (2026-11-08):** `Context` gained `Files`, `Sessions`, `Prompt`, `Permission` and `Copy`, and every key those panes answered now resolves through the table. `Activate`, `Collapse`, `Expand`, `ToggleHidden`, `Compose`, `NewSession`, `EndSession`, `CancelTurn`, `Submit`, `Newline`, `Complete`, `Backspace`, the permission answers and the copy-mode motions are names a file can rebind; the defaults are the keys those panes already had, in both presets. The prompt and insert mode keep their printable keys as text, and the permission card still checks the request's own option list after the action resolves. `?` reads the same rows for those panes, so a rebind changes the card and the key together. **Tests:** three in `keymap` (Shift-Tab's two spellings, a pane rebind leaving another context alone, and both presets binding every moved pane) and five in `app` (one rebind each for the tree, session list, composer, permission card and copy mode), plus one in `ui` for the pane's key card. 278 in the crate.
  - **Vim mode is the preset (2026-11-08):** `preset = "vscode"` now turns modal editing off as well as moving the keys: the editor opens in insert, `Esc` clears a selection instead of leaving the text, and a file opened later keeps that model. `preset = "vim"` is unchanged. The toggle is the existing keymap setting rather than a second preference, so the keys and the editing model cannot disagree. **Tests:** two in `app` (a modeless pane typing `j` without an insert command and `Esc` keeping insert; a file opened after the preset still starting in insert) and assertions in `keymap` that each preset names its model. 280 in the crate.
  - **Tests:** fourteen in `keymap` — parsing and display, the three ways a key can be wrong, the two spellings of a chord meeting, no chord twice in one context in either preset, every verb bound in the preset that owns it, a rebind unhooking the old key, an unbind, a swap, a conflict naming both verbs, an unknown action and an unknown preset, the two presets moving with different keys, a preset chosen by a file, no file being the default, and the rows listing every chord a verb has — three in `app` (a rebound palette refusing `Ctrl-P`, a rebound `visual` leaving `v` dead, and a key file that does not parse being reported while the default table stays in force) and one drawing test (the key list showing `f1` and not the `ctrl-p` the file replaced). 280 in the crate.  - **Open:** the menu bar, terminal picker, source-control pane, commit composer and diff review still keep
    their own match arms in `app.rs`; moving them is the next piece of this work. Insert mode is a text field and
    stays one — every printable key is a character — and the composer's printable keys are text for the same
    reason. `F12`/`Shift-F12` are deliberately unbound: one of the two raises a task marker and a marker is not a key that works. Visual mode is character-wise only (`V` line mode is a motion set, not a fix), the goal column applies to Up/Down and not to `Ctrl-D`/`Ctrl-U`, and `:w`/`:q` are the whole command set until there is a command table. Indent style is four spaces hard-coded at the call site until the settings cascade is read for `tab_width` (P4-7). A keymap layer from an extension is P4.6-9, and the desktop and the page still read their own tables until P10-2 and P11.
- [ ] **P6-6** File tree + fuzzy open (`ignore` + `nucleo` matcher), git status decorations, workspace-level grep (`grep-searcher`), results in a jump list.
  - **Started 2026-11-01 (the tree, and opening a file):** the tree is the daemon's now, not a fixture's. `Client::files(path)` (`GET /v1/files/list?path=`) lists one directory and `Client::file(path)` (`GET /v1/files?path=`) reads one file — the same routes the CLI and the page use, which is the point: a tree that read `ignore` locally would be a tree that cannot show a workspace on another machine, and the daemon is already the one thing that knows where the files are. The client percent-encodes the path itself (`query_value`, hand-rolled for the same reason the clipboard's base64 is: one escape is not worth a dependency), so a path with a space or a `#` survives, and a test asserts the two route strings because a typo there is a 404 the daemon answers perfectly correctly.
  - **The tree is flat with depths, and it expands one directory at a time.** A root listing replaces every row; opening a directory sends `ListDir`, and the answer is spliced in under that row with the parent's depth plus one. Closing is local: a row nobody is looking at costs nothing to forget, and a collapse that asked the daemon would be a round trip for a `drain`. Directories sort before the files beside them and then by name, because a tree that interleaved them is one nobody can scan. A listing that arrives after a refresh replaced the tree becomes the tree rather than being dropped — the race is real because the poll and the question are different paths.
  - **`Enter` on a file reads it and opens it.** `EditorPane::from_text` builds the document, and the language comes off the path (`language_for`: `rs`, `py`, `json`, `toml`, and `""` for anything else, which draws plain text rather than refusing a file this build has no grammar for). The caret lands at the start, the keyboard follows the file into the editor pane, and the status line says how many lines arrived. The design pass answers `OpenFile` with the one file it has and says so for anything else, rather than pretending the fixture is a workspace.
  - **`H` shows the rows an ignore rule hides (the same day):** `GET /v1/files/list` takes `include_ignored`, and with it a row that matched a rule is returned marked rather than dropped — `FileEntry.ignored`, serialised only when true, so an ordinary listing costs no bytes saying none of its rows is hidden. The matching stays in the daemon: a client deciding "looks hidden" from a name would call `target/` visible and `build.rs` hidden. `.git` is out either way, because it is the repository's bookkeeping rather than a file anybody edits. The toggle re-lists the root and then every open directory in tree order, so rows appear without the tree folding back to its root; `Ctrl-R`, the menu's Refresh and the palette's Refresh all carry the toggle, so a refresh cannot drop rows the status line says are on screen.
  - **`/` searches paths, and follows the same rules (the same day):** `GET /v1/files/search?q=` walks the workspace with `ignore::WalkBuilder`, applying `.gitignore` only when `tree_respect_gitignore` is on, which is the answer the listing gives — a find that could see what the tree cannot would be two workspaces in one window. `.ignore` and the global excludes stay off for the reason the tree ignores them: they are per-machine, and the tree a person sees is the tree everybody should see. `.git` is never entered, an empty query matches nothing rather than walking everything, and the answer is sorted and capped at 200. The TUI compares the query before it takes an answer, because typing outruns a walk. It ranks a substring or initials, in the daemon (see below). The palette's `Open file…`, a `planned("P6-6")` row until now, is `Find a file…` on `Ctrl-O` and opens this box in the tree — a file is opened by picking it out of a list, not by typing a name into nothing — and `Search workspace` became `Search file contents`, because the paths it claimed are searched now and the contents are still the daemon's walk.
  - **`/` ranks initials, and `Ctrl-Shift-F` greps contents into a jump list (the same day).** `GET /v1/files/search` no longer asks `contains`: `fuzzy_score` matches the query's characters in order and scores a character at a segment start (`/`, `_`, `-`, `.`) above one inside a word, and a run of consecutive characters above both, minus a length penalty — so `aptui` finds `crates/acpilot-tui/src/app.rs`, which no substring matches, and `src/app.rs` beats `examples/old/src/app.rs` for `app.rs`. The walk is ranked as a whole and truncated afterwards, because an initials match can be met late and a cap applied first would make the answer depend on directory order; the collection is bounded at 6 000 candidates so one keystroke cannot remember a monorepo. `GET /v1/files/grep` is the other half of a find: the matching lines of every text file the tree would show, with their 1-based numbers and their own text, at most 200, sorted by path and line, skipping binaries (the NUL test a read uses) and files over the read cap rather than reading around a route's limit. Both routes are one `walk`, so the ignore rules cannot become two answers to one preference.
  - **The jump list is a card, and every row leads somewhere.** `Ctrl-Shift-F` — the palette's **Search file contents**, which is no longer a `planned` row — opens a query line and a row per match (`path:line` beside its text). Typing asks again, the arrows choose, `Enter` asks for the file and remembers the line, and an answer to a query that has been typed past is discarded by comparing the query. `EditorPane::goto_line` takes the jump once the text exists, clamping a line past the end to the last one: the file may have changed since the search read it, and the end of it is a better place to be than nowhere. `Ctrl-F` stays the editor's own find, which is why the chord needs the shift.
  - **Tests:** four in `app` (a listing becoming a tree with directories first, opening a directory splicing its children in and closing dropping them, `Enter` on a file asking the daemon and the answer opening a buffer with its path, language and focus, plus the empty-tree and status-line cases inside those), three in `editor` (a file opening at its start with the grammar its path names and an unknown extension still opening, the extension map, and the mode and undo tests from P6-5 still passing against the new constructor), and two in the client (the query encoding, including a multi-byte path, and the two route strings). The toggle and the search added three more in `app` (a re-list that asks for the root and every open directory, a `/` query answered with `Esc` putting the tree back, and the status line summing the sessions' tokens) and three in the daemon's file tests (a nested `.gitignore` applying to the directory it sits in, the marked hidden rows, and a walk that follows the same rules), plus the wire contract's round trips of a row that is hidden and of a matched line. The content search added one in `app` (typing, the answer, a jump that names the file and the line, and the file arriving with the caret on it) and one drawing test (a row per match, with its path and number); the ranking added one in the daemon's file tests (initials first, the shorter path for the same letters, and a letter that is not there being no match) and the grep added two (lines with their numbers, case ignored and a binary skipped; and no workspace being a conflict).
  - **The letters on the rows are git's, asked in the daemon (2026-11-01).** `GET /v1/files/list` marks every entry with `status` — `modified`, `added`, `untracked`, `deleted`, `conflicted`, from `acpilot-git`'s `status()` — one `git status` per listing on the host where the files are, and a directory with the most urgent change beneath it so a closed row is not a row that hides what is inside. The wire carries the state and the tree derives the letter, so `M` exists in one place. A workspace that is not a repository, or a host without `git`, answers with no letters at all rather than a listing that fails or a tree that claims everything is committed; a path git reports that is no longer on disk has no row, because a listing is the filesystem, and the deleted case belongs to the source-control pane. P6-6 closes here. Both searches walk the workspace per query and keep no index, which is fine for a repository and would not be for a monorepo; neither has been measured. A content search reads every file it walks, so its cost is the workspace's size rather than the query's length, and the candidate cap is what stops a keystroke paying for all of it.
- [x] **P6-7** Agent panel: session picker, live transcript (markdown → styled lines, collapsible tool calls), streaming cursor, token/cost line, cancel keybinding, prompt composer with multiline editing and `@file` completion. — **done 2026-11-07**
  - **Result:** the transcript is rendered rather than dumped. `crates/acpilot-tui/src/markdown.rs` is a line-oriented renderer — headings, bullets and numbered items, quotes, fences, inline code, bold, italic and links — that returns runs of an `Emphasis` token and no colours, so the pane resolves them through the theme. It keeps one row per line of the entry, which is what lets the pane count rows without building them; the rows it does build are the same list the copy cursor and the find read, so a yank copies what is on screen instead of the source's backticks. Tool calls are keyed by `tool_call_id`: `pending` then `completed` is one row whose status moved rather than two rows, and the result is kept on the entry and hidden until `Enter`, under the copy cursor, opens it (and closes it again). A turn in flight is read off the session the daemon reports as `busy` rather than remembered as a flag, so a dropped connection cannot leave a transcript claiming to stream for ever; the title says `streaming`, a cursor sits at the end of the newest line, and both go away when the status does. The token/cost line was already the stats bar and the status line; the session list is the picker, and `j`/`k` joined its arrows. Cancel was already `c` in the list and a menu row.
  - **The composer is a text field with a caret.** `input` is the text and `cursor` is a character index, so typing, `Backspace`, `Delete`, the arrows, `Home`/`End` and Up/Down (which keep their column) all edit where the caret is rather than at the end; `Enter` sends, and `Alt-Enter`, `Shift-Enter` or `Ctrl-Enter` writes a newline because a prompt about code is a prompt with lines in it. The box grows from three rows to six and stops. `@` asks the daemon — `Request::CompleteFiles` over the same `GET /v1/files/search` walk the file find uses — and a bordered popup above the composer lists the answer; the arrows choose, `Enter`/`Tab` replaces the `@word` with the path, `Esc` closes it, and an answer about a word the caret has moved past is dropped. The design pass answers from its own fixture tree, so `--demo` shows the popup without a daemon.
  - **Tests:** seven in `markdown` (headings lose their hashes, bullets and numbering keep their place, a fence marks every line in it, inline code/bold/italic/link are separate runs, an unmatched marker is a character rather than a swallowed one, prose keeps every character, and the row count never changes), eight in `app` (one row per tool call with its status and result, `Enter` opening and closing the call under the cursor, assistant text in the rows a person reads, a multiline composer sending both lines, the caret editing where it is, `@` asking the daemon and `Enter` taking the file, a stale completion dropped, and streaming read off the session status) and three drawing tests (a streaming turn's cursor and title, markdown drawn without its markers, and the completion popup over the transcript). 250 in the crate. The showcase was regenerated, because the seeded session is busy and the transcript and composer titles changed.
  - **Open:** the markdown is the reading subset — tables, nested lists and HTML stay their markers rather than being rendered. Folding is per tool call (`Enter` on the row); there is no fold-all. The composer keeps no history and is not persisted across launches, and its `@` completion offers paths only, not commands or symbols. A long transcript builds every row on every frame: free at a session's length, and the thing to virtualise if conversations ever reach a file's size. The session list still does not scroll its selection into view when there are more sessions than its rows.
- [x] **P6-8** Permission modal: title, tool, diff preview for writes, `once|session|always|deny` choices, keyboard-only, audited. Must render even while the transcript is streaming. — **done 2026-11-07**
  - **Result:** the card is a real modal now. It names the tool (`file write`, `file read`, `terminal`, `tool call`, `request`), the session and the title, and gives each question its place in the queue (`request 2 of 3`, `Permission · 2/3`). The answers are the request's own `options`, not a fixed line: `y` allow once, `a` allow always (the wire's variant is session-scoped, so the card says `· this session`), `n` deny — a key that is drawn is a key that answers, and a request with no always option has no `a`. `Tab`/`Shift-Tab` walk the pending requests and the answer goes to the one on show; answering removes it locally and leaves the card up while another waits. The shown request is pinned by id across the one-second poll, so a refresh cannot move the card to a stranger mid-read. `Esc` puts the card down without answering, says where the queue went, and **Session → Answer Permission…** brings it back — put aside is not answered. The diff preview is drawn only for a `FileWrite` (a shell's question has a detail, not an edit), and the footer says every answer is audited, which the broker already does: each decision is an audit row with `decided_by: user`.
  - **Tests:** four in `app` (a request offering only once/deny refuses `a` and answers `n`, `Tab` walking to the second question and answering it while the card stays up, a streamed chunk not dismissing the card, and `Esc` plus the menu row bringing it back) and two drawing tests (the tool, the queue position and only the offered options; and the card drawn over a transcript whose session is busy). 256 in the crate.
  - **Open:** the wire has three options, not the task's four — `AllowOnce`, `AllowAlways` (this session) and `Deny`; a distinct "always, everywhere" would be a proto variant and an audit-policy decision, not a key. The queue is drawn in the daemon's order and there is a card for one request at a time. An answer is removed from the list before the daemon confirms it, so a poll that lands in between can briefly show the question again. The card is keyboard-only on purpose, and its detail is prose: only a write previews the structured diff the daemon sent.
- [x] **P6-9** Diff review: split/inline diff of agent edits (`imara-diff`), accept/reject hunks → `fs/write_text_file` decision or revert. — **done 2026-11-01**
  - **Result:** `Ctrl-D` (or the palette's `Review diff`) puts the diff on the card it answers, hunk by hunk. `Review` in `app.rs` holds the diff, one decision per hunk, the cursor and whether the two sides are side by side; `a` and `x` decide the hunk under the keyboard and move to the next, `A`/`X` decide all of them, `s` swaps the unified view for two columns aligned the way a diff aligns them (context on both, a removal on the left, an addition on the right), `y` answers and `n` declines. Drawn over the permission card rather than in a pane of its own: a review somewhere else is a review nobody reads before pressing `y`. `Esc` leaves without answering, and the question stays pending — looking at a diff must not be a way to lose an agent's request.
  - **The decision is per hunk and the answer is per request, on purpose.** An agent asked to write one file, and the permission protocol offers allow or deny, not "these hunks but not those". A file written in part would be a file nobody asked for, so every hunk accepted answers `AllowOnce`, one rejected answers `Deny`, and the status line names the hunk that made it a no. The per-hunk part is still the work: it is how the one wrong hunk is found without re-reading the whole edit, and rejecting it is the revert — the agent is told no and nothing lands, because the write was always the agent's `fs/write_text_file`, not a client-side save.
  - **The palette rows stopped lying.** `Review diff`, `Accept this diff` and `Reject this diff` were `planned("…", "P6-9")` rows that raised a toast; they are `Run` variants now, and the accept/reject pair answers from the diff as it stands without opening the review, for the person who has already read the card. They sit last of the working rows, so the list still opens on what a person reaches for first.
  - **Tests:** six in `app` — the review opening over a pending question and leaving it pending, a rejected hunk naming itself and declining the write, rejecting then going back and accepting allowing it once, a review with nothing pending saying so rather than sending an answer nobody asked for, `s` drawing differently without changing a decision, and the palette's accept row answering without the review. Two drawing tests in `ui` — each hunk with its decision (and the hunk that scrolled to the cursor still on screen after a decision), and the two columns of a split hunk. 167 in the crate.
  - **Open:** the diff is still the daemon's (and, in `--demo`, the fixture's) rather than one computed locally: `imara-diff` needs two texts, and the second one is what insert mode (P6-5) and opening a file (P6-6) produce. Partial acceptance therefore has no landing place until a client can write a subset of hunks through the daemon (P7-10); the review says what it is instead of pretending. Nobody has yet had an opinion about how much diff a 30-row card should hold — today the hunks scroll a hunk at a time and a tall hunk is clipped.
- [x] **P6-10** Terminal pane: `tui-term` attachment to session PTYs; `Ctrl-T` to open; scrollback; copy mode with OSC 52 clipboard fallback for SSH. — **done 2026-11-07**
  - **Started 2026-10-25:** the pane attaches, types, resizes and ends, over the daemon's attach socket. The client half is `acpilot_client::terminal::Terminal`: one upgrade request built by hand (key, host, `Authorization` only for a TCP endpoint) so the socket transport and plain loopback TCP share one code path, and a frame reader where binary is the terminal and text is a control notice — a shell can print `{"type":…}` and the two must not be confused. No TLS, by name: the daemon serves none, so an `https://` endpoint is refused instead of spoken to in the clear. In the TUI the attach is its own task (`follow_terminal`) with an outbound channel, so a quiet terminal cannot delay a poll and a keystroke cannot wait for one; `Ctrl-T` opens the first terminal the open session has and leaves without ending the program, and the pane takes the keyboard while it is up — `Ctrl-C` is SIGINT there, not quit, which is what someone typing into a shell means. Keys become bytes (`\r` for Enter, `0x7f` for Backspace, `ESC[A` for Up, `Ctrl-A` as `0x01`), the screen is a `vt100` grid drawn as styled spans with runs of one style coalesced and trailing blanks dropped, and the pane's inner size is what the program is told — the layout is read from the drawing code rather than computed twice, so a resize reaches the shell once per change, which `stty size` confirms inside the pane. **Tests:** four on the client — three against a stub that speaks the daemon's frames (replay before live, a keystroke echoed back with `exit` and then a clean close, and the same attach over a unix socket) and one that a dead port fails instead of hanging; eight in the TUI (the toggle both ways, the keyboard taken with `Ctrl-C` as SIGINT, the keys that are not text, the control chords, bytes feeding the screen with an exit that keeps its last screen, a resize reaching the parser, and two drawing tests; three more unit tests in the client check the request itself, including that `https://` is refused). Verified end to end against a real daemon and the fixture agent's `terminal` prompt: `Ctrl-T` showed `agent-terminal-1`'s shell, `echo hi-from-pane` ran in it, and a window resize reflowed it to 82 columns. `tui-term` was not used because the pane needed control frames, not a widget.
  - **Started 2026-11-04 (a shell of its own, on the workspace's host):** `Ctrl-T` answered "an agent opens one with its terminal tool" when a session had none, which is a refusal from the point of view of the person who pressed the key. It now starts a shell in the session's workspace — `POST /v1/terminals` with the session's `workspace_id`, which the daemon resolves to a local PTY or to that workspace's host through its helper, so a pane in a remote workspace types at the machine the files are on — and attaches when the daemon answers, because the daemon starts the program before it replies. `Client::create_terminal` is the contract's half and carries the request's own doc; the worker drops the old attach only after the new terminal exists, so a create that fails leaves the pane that was up alone. **Tests:** two in the TUI — a remote workspace id reaches the request verbatim with the pane's size, and an empty id (what this client's own sessions carry) asks for the daemon's workspace — and the design pass answers that it has no process to start.
  - **Started 2026-10-25 (reading back, and more than one pane):** the pane keeps ten thousand lines behind its screen (`SCROLLBACK`), and `F2` enters copy mode — a function key on purpose, because every printable key and every Ctrl chord is a byte a program can want. `j/k/h/l` move the copy cursor and scroll the view when it reaches an edge, `Ctrl-U`/`Ctrl-D` and Page Up/Down move a screen, `g`/`G` go to the ends, `v` starts a selection, `y` copies, and `Esc`/`q` leave. The scroll offset is the parser's own (`set_scrollback`), so the cells drawn and the cells yanked are the same ones — a copy taken at an offset cannot disagree with the screen. A copy leaves as OSC 52 through `clipboard.rs`, which writes the base64 alphabet itself rather than adding a dependency for one escape: over SSH the only clipboard involved is the one on the terminal a person is looking at, and a terminal that ignores the escape ignores it silently, which is why the status line also says how many lines went. When a session has several terminals, `Ctrl-T` asks which: a picker lists them with the command as the label, the id as the subtitle and `exited` on a program that ended, `j`/`k` choose, `Enter` attaches and `Esc` cancels; one terminal still attaches without a question, and the worker refetches the list the moment a session opens so `Ctrl-T` does not have to wait for the next poll. **Tests:** nine more in the TUI — six on the picker (one terminal, none, several, choosing the second, cancelling with `Esc` and with `Ctrl-T`, and a list that shrinks under it), three on copy mode (history reached and left with `Escape` giving the keyboard back, a selection of three cells, and a line yank arriving on the clipboard) — plus two in `clipboard.rs` for the padding and the escape, and two drawing tests for the picker and the copy-mode title.
  - **Started 2026-11-04 (panes nobody owns):** the picker that `Ctrl-T` opens used to list only the open session's shells, so an agent's terminal whose session the daemon could not map was invisible: the daemon filed it under the ACP id, and no session filter would ever return it. The daemon now adopts that pane with **no session** (`session_id: null`), and the TUI reads `GET /v1/terminals` without a filter and keeps the open session's panes plus the ones no session owns — another session's shell is left out, because offering it here would be a pane a person could type into without the conversation it belongs to. A sessionless row says `no session` in the picker, one pane still attaches straight away, and `n` in the picker starts a shell in the session's workspace so a list of borrowed panes is not a trap. **Tests:** the daemon's mirror test asserts the unmapped pane has no owner, the filter is pinned by `backend::tests` (mine, an orphan, and another session's), and the TUI has a sessionless pane attaching with one press, `n` asking for a new shell, and a drawing test for the `no session` label. A sessionless row also says which workspace it is in and which host it runs on, from `TerminalSummary.workspace`/`host` — a pane whose bytes come from another machine is exactly the one a person needs an address for, and the daemon is the only end that knows it. The status line repeats the address while that pane has the keyboard: by then the picker is closed, and the pane being typed into is the one a person must not mistake for this machine's.
  - **Result:** the pane is a terminal a person can live in from the TUI — attach, a shell on the workspace's own host, the picker, ten thousand lines of scrollback, find, copy mode, and now line-wise selections. `V` marks whole rows in the terminal and in the transcript: the yank takes each row from its left edge to its last non-blank cell, a blank line inside the run stays one, and `v` drops back to the character-wise selection. The paint and the yank read the same `selected`, so the reversed rows and the copied rows cannot disagree, and `has_selection`/`selected_lines` count a one-line mark as a selection rather than an empty one. **Tests:** two in `app` — a terminal line selection yanked as three whole lines, and a transcript one where `v` leaves the line-wise mode and a two-row mark copies as two lines — with the copy-mode title and the `?` card naming `V`.
  - **Reading keeps its place (2026-11-07):** output that arrives while a person is scrolled back — by the wheel or in copy mode — joins the history behind them rather than pushing their line down. The offset grows by exactly the lines that scrolled off, so the row under the cursor is the same text afterwards, and a selection keeps the cells it was put on: a build that keeps printing while someone reads its error no longer moves the error out from under them. A pane following the program still follows it, because the answer to a command belongs below the fold, and the title's `behind n/history` counts the new lines. **Tests:** one in `app` — a scrolled copy-mode pane given two more lines keeps its offset two lines further back and yanks the same text.
  - **Open:** there is no web-side copy mode yet (P11-5). Selections are character-wise (`v`) or whole-line (`V`); a block selection is not a thing this terminal has. The copy view's absolute-history coordinates landed with P6-12, so a drag can read back through the whole scrollback.
- [x] **P6-11** Embedded mode: `acpilot tui` works with **no daemon** (in-process core) and attaches to a daemon when one exists — same code path, different `Host`/client impl. Guard with a trait so behaviour cannot fork. — **done 2026-10-29**
  - `acpilotd::embedded` serves the *same* router, auth middleware and wire types on `127.0.0.1:0`, on a thread of its own so it outlives the launch's temporary runtime; the token is generated for that process and never written, and dropping the handle stops the listener. The seam is `acpilot_client::daemon::Embedded` (`fn start() -> Started`): `ensure` attaches or spawns for callers that want a process, `ensure_or_embed` attaches or hosts. Anything after a launch holds the same `Client`, so no code can tell which answered — the fork the task was written to prevent. `InProcess` in the CLI is the only implementation and it builds the state with `acpilotd::startup`, the function the binary itself now calls, so the reaper, the terminal mirror and the settings watch cannot differ by launch path.
  - The order is deliberate: a daemon that answers is attached to first (its sessions outlive the window); a token refusal is reported rather than retried against a second listener; `--no-spawn` now means "attach or fail"; and an endpoint that was *named* (`--api-url`, `ACPILOT_API_URL`) is never stood in for, because an embedded listener takes the port the OS picks and connecting elsewhere would ignore the flag. `Options.daemon_args` is only read by the spawn path now.
  - **Verified** in a 100×30 pty with a scratch `XDG_RUNTIME_DIR`: with no daemon, the status line shows the `127.0.0.1` endpoint and the connected dot, the embedded daemon's theme arrives over `/v1/events`, `pgrep acpilotd` is empty and the runtime directory stays empty. With a real `acpilotd` on the socket, the window shows that socket and never a loopback port. `acpilot tui --no-spawn` with nothing running exits 1 naming the endpoint. Tests: two in `acpilotd/tests/embedded.rs` (the real client answers against the listener and a tokenless one is refused; dropping the listener stops the port) and four in `acpilot-client` over the decision (embeds when nothing answers, attaches and never embeds over a running daemon, refuses to stand in for a named endpoint, `--no-spawn` starts nothing here either).
  - **Open, and a decision rather than a chore:** nothing spawns `acpilotd` any more — the desktop window never did (its own note says so) and `acpilot tui` now hosts the core instead. `acpilot_client::daemon::ensure` and its lock/log/detach machinery are therefore library code with no product caller. Either it becomes a `cargo xtask`/`acpilot daemon start` path or it goes, and that is an ADR 0004 question (the note there promises "any client may start the daemon"), not a cleanup to do in silence.
- [x] **P6-12** Mouse support (optional), focus cycling, resize handling, `--no-mouse`, and a 60 fps budget on a 200×60 terminal. — **done 2026-11-07**
  - **Started 2026-10-28 (the wheel, and the editor's click):** a click in the editor's text is a caret and a focus; the wheel scrolls the pane under the pointer by three lines without moving the caret, the copy cursor or the keyboard, and both work without the pane being focused first, because a pointer is aimed at what it is over. The same wheel reads back through the terminal's scrollback — the offset the yank and the find already read, so what is scrolled is what would be copied — and a scrolled pane says `behind n/history · any key returns` in its title, because a pane that went quiet and a pane that is being read look identical otherwise. Answering the program puts the view back at the newest line, which is what a terminal does and what stops a command's output printing below the fold. The panes report their own geometry (`PaneArea`, and `EditorArea` around one) so no second copy of the layout arithmetic exists to disagree with the first. **Tests:** two in the TUI — the wheel reading back through a program that printed more than a screen, coming forward again, and a key writing its byte while the view returns to live; and a drawing test for the scrolled title.
  - **A drag in the terminal selects what it covered (the same day):** the press is also what enters copy mode, anchored on the cell it landed on, because a pointer has no key to press first and a drag across a shell's output means the output; letting go keeps the selection and the status line names the two keys that finish it (`y` copies, `Esc` leaves), so nothing is written to the clipboard by a gesture that did not ask. A press that selected one cell or none ends the copy mode it began — copy mode is the one state where a keystroke goes nowhere near the program, and a person who clicked a shell and went back to typing must not be typing at a pane that quietly stopped listening. A drag that leaves the pane selects to the edge it left by rather than dropping the gesture, a drag on a scrolled pane keeps the offset it was drawn at, and a query being typed owns the keyboard, so a click does not move the selection out from under it. `Drag` is now what the button is holding — a divider or a selection — decided once at the press, so a drag that wanders off what it started on keeps doing what it was doing. **Tests:** three in the TUI (a drag across a shell's output yanked with `y` and the pane left following the program, an overshooting drag selecting to the pane's edge, and a click that selected nothing handing the keys back — including a click during a query being ignored) and one drawing test that the selected cells are drawn reversed and their neighbours are not, through the same viewports the frame reported.
  - **The editor selects and yanks too, a click focuses the list panes, and the budget is a number (the same day):** a press in the editor's text anchors a selection on the character under the cell, a drag grows it, and `y` puts the buffer's own slice on the clipboard over the same OSC 52 path the terminal's copy mode uses — the pane yanks text rather than cells, so no tab or wide glyph is reconstructed. The selection lives in the `Document` (anchor and head), which is why an edit or a motion collapses it and why the painted range and the copied text cannot disagree; the frame paints it with the `REVERSED` modifier, the mark the terminal's copy mode already uses, so a theme whose accent is close to its background cannot hide it. A click that selected nothing leaves a bare caret and no status line, and `Esc` clears a selection without moving it. A click in the files tree selects that row and takes the keyboard; a click in the session list selects that session and asks the worker to open it, and the empty rows under the last one move the keyboard and nothing else. `--no-mouse` is a real flag: mouse reporting costs the terminal's own click-drag selection, so a person who wants that keeps it, and every mouse action has a key. **The frame budget, measured** with `cargo run --release -p acpilot-tui --example frame -- 200 60 500` (the demo world: tree, editor with its parse, session list, transcript, composer, both footers, into a `TestBackend` so the number is the drawing and not the tty; ten warm-up frames are not counted): **mean 0.48 ms, p95 0.73–0.76 ms, worst 2.7–3.5 ms** at 200×60 — the worst frame is under a fifth of the 16.7 ms a 60 fps frame has. The same run in a debug build is mean 9.2 ms and worst 14.9 ms, which is a reason to measure in release and not a reason to worry: the number is unoptimised code, not a slow frame. **Tests:** thirteen in all — seven in the editor (a run yanked with its own text, two lines, a selection that stops at a line start not counting the next line, a drag back up shrinking the selection, a click leaving none, a drag past the edge of the pane, and a painted selection that keeps every character), five in the app (the drag, the bare click, the drag leaving the pane, a click in the tree, a click in the session list), and one drawing test that the selected cells are reversed and their neighbours are not. Verified end to end against the built binary in a 140×40 pty: a click in the tree, a drag across the seeded buffer and `y` put `ve(Debug, Clone, Copy, PartialEq, Eq)]\npub enum PaneMode {\n    Live,` on the terminal's clipboard as an OSC 52 escape — the frame's selection and the copied text being the same run — and the same launch with `--no-mouse` emits no mouse-reporting escape where the default emits one.
  - **A drag held at an edge scrolls, the widths are remembered, and the budget is a gate (the same day):** a pointer cannot leave the screen, so a drag alone could only ever mark one screenful. A drag resting on the top or bottom row of the pane it began in now scrolls the view a line and keeps growing the selection — the ask a drag against an edge has always meant. It is the loop's clock rather than an event's, because a pointer held still sends nothing at all: `App::autoscroll` is called each iteration, and while it reports that the view moved the poll drops from 120 ms to 30 ms, so the scroll runs at about 33 lines a second and stops paying for a faster clock the moment the file or the history ends. What stays put is the part already marked: the editor's selection is a buffer offset, so scrolling under it cannot move it, and the terminal's is a cell of the view, so `scroll_selection` carries the anchor and the cursor with their text — a drag across a shell's output must not quietly hand the cells it covered to the lines above — and refuses the scroll outright if either end would leave the screen, because a selection with an end nobody can see is one the yank could not take either.
  - **The widths a divider drag chose survive a restart,** in `crates/acpilot-tui/src/layout.rs`: `Layout` is two columns, clamped to the same 16–60 and 24–80 the drag and `Ctrl-←`/`Ctrl-→` already obey, read from `<data>/tui-layout.toml` at launch and written once on the way out — after the screen has been given back, so a failure can still say so where a person reads it. The data directory and not `config.toml`: a width is the client's memory of itself rather than a setting anyone edits, and a client that rewrote a hand-edited settings file to remember a column would be editing something it does not own. Nothing here fails a launch — a missing file is a first launch, and one that does not parse is the defaults — and a launch that changed nothing writes nothing, so opening a window is not a reason to touch the disk. The design pass has no path at all, because a screenshot must not edit the machine it was taken on.
  - **The frame budget is a CI gate,** `frame-budget` in `.github/workflows/ci.yml`: the example grew `--budget <ms>`, prints the four numbers either way, and exits 1 when the mean or the p95 misses it. 300 frames at 200×60 in a release build against 16.7 ms — measured at mean 0.45–0.63 ms and p95 0.61–1.01 ms across runs, so the gate has the room to catch a regression rather than a cold runner. The worst frame is printed and not gated: a shared runner produces one occasionally, and one scheduler hiccup is not a regression, while a sustained doubling is what the mean and the p95 see. The job is in `required`'s `needs`, so the promise to hold 60 fps at 200×60 is a red build and not a sentence in a note.
  - **Tests:** three more in the app (a drag resting at the editor's bottom edge scrolling a line at a time and growing the selection until the end of the file says so; a drag resting at the terminal's top edge reading further back while the line it began on stays the line it marks, then coming forward again at the bottom edge; and the widths from a drag being the widths the next launch opens, with a launch that changed nothing writing nothing) and four in `layout` (no file is the defaults, a nested directory is created and read back, a file that does not parse is the defaults, and a width no pane could use is clamped on the way in). Verified with `cargo run --release -p acpilot-tui --example frame -- 200 60 300 --budget 16.7` (exit 0, mean 0.45 ms) and the same run against 0.0001 ms (exit 1, naming both numbers), and the workflow parses with `frame-budget` in `required`'s list.
  - **The copy view is in history lines now (2026-11-07):** `CopyView` keeps the cursor and both selection ends as absolute lines — counted from the oldest line the pane holds — with `scroll` saying only which window of them is on screen. A drag held at an edge therefore keeps reading past one screen: the anchor stays on its line, the head follows the edge back through the history, and `y` reads each line at the offset it is visible at, so a run longer than two screens is one yank. The wheel and arriving output move the window, not the text under the selection, and the read-back position P6-10 added is the same rule seen through a growing history. **Tests:** one new in `app` — a drag held at the pane's top row to the oldest line, yanked as more than two screens with the line it began on still its far end — and the copy, find, line-mode and transcript suite retargeted at absolute lines.
  - **Result:** the shell answers the pointer everywhere its panes are: a click puts the editor's caret or focuses a list row, the wheel scrolls the pane under the pointer without taking the keyboard, a drag selects text or cells and keeps growing at an edge, and the terminal's copy view can now read back through the whole scrollback. Focus cycling (`Tab`), resize handling (the pane is resized before its program is told), `--no-mouse`, remembered divider widths and the 60 fps gate at 200×60 all landed, the last as a CI job rather than a note. **Open:** Shift-extend is the keymap layer's (P6-5). A divider width is remembered per machine, not per project, and a client that is killed forgets the drag it was in the middle of, because the write happens on the way out.
- [x] **P6-13** Integration stats bar, shared by TUI, GUI and web: one row per provider and agent,
  a context bar (`used/window`) and a credit bar (`used/limit`, or `remaining`), drawn from
  `IntegrationStats` with `acpilot_core::stats` for the fill. Unknown denominators render as an
  indeterminate track, never full or empty; estimated figures are styled differently and the
  source is one keystroke away. TUI snapshots via `ratatui::TestBackend`, GUI in the desktop phase (P10), the browser in the web phase (P11).
  - **DoD:** open a 100k-line file, edit with undo, open a session with Claude, stream a turn, answer a permission, accept a hunk, run `cargo test` in the terminal pane — all without leaving the TUI.
  - **The bar is a crate, not a drawing (done 2026-10-30):** `acpilot-stats` turns `IntegrationStats` into `Row`s — a `Track` per measured figure, with the fill from `acpilot_core::stats`, the sentence beside it and the source that produced it. A leaf like `acpilot-palette` and `acpilot-text`: no `ratatui`, no `gpui`, no DOM, so the terminal, the desktop app and the page are three renderers of one answer rather than three answers. The text is part of the value, not of each renderer: `18.4k / 32.8k`, `~41.0k / ?` for a window nobody reported, `8.40 / 20.00 USD`, `4.50 credits left`. A timestamp the client cannot read counts as stale — "I cannot tell how old this is" is not a reason to draw it as current.
  - **`GET /v1/stats` exists, and fills itself from the roster:** one `agent` row per entry in the profile's `agents.toml`, in declaration order, with no context and no credit reading. `used_tokens: 0` would be a measurement, so the fields are absent; the bar draws a row that says nothing was reported rather than a full, empty or invented track. Provider rows and the balance reads that fill them are P4.5-12's, which owns the provider store this daemon does not have.
  - **A conversation's cost is counted, so the row has a figure (2026-10-30):** `crates/acpilotd/src/usage.rs` keeps a per-session count of the characters the conversation carries — message chunks, thoughts, tool calls (arguments and output), plans, and the prompt at the moment the daemon sends it — at four characters to a token. `/v1/stats` reports it as `ContextStats { used_tokens, window_tokens: None, source: estimated }` for the agent whose newest session has one, and an empty conversation reports **nothing** rather than a measured zero. Three things are deliberately not counted: the agent's echo of the user's own prompt (counted once, when sent), the daemon's own notices and the session's mode or command list, and framing fields (`role`, `type`, `status`, the ids and the JSON keys) — a per-chunk tax for the word `assistant` would add up to more than the estimate. An ACP `UsageUpdate` is taken as authoritative when an agent sends one (`source: server`, and the window it names), and a compaction starts the count again from the summary that replaced the context, dropping the reading that described the old one. The reading's `updated_at` is the session's last event rather than the request's clock, so a conversation that stopped goes `old` on the bar instead of looking fresh; `Sessions::reading` picks the newest session per agent, because the bar lists integrations rather than conversations.
  - **The browser cannot link the crate,** so the daemon measures for it: `GET /app/stats` is the same rows with `fill`, `text` and `source` worked out, served under the page's own prefix and behind the token, because an agent roster is not the page's own business. No second implementation of the arithmetic in TypeScript — the page lays out what the daemon measured. A daemon too old to serve it leaves the rest of the page standing: the bar says what it could not read instead of the whole load failing, and `npm run dev` proxies `/app` for the same reason.
  - **The TUI draws it** in the footer row the design pass reserved: `◇` a provider, `◆` an agent, eight cells per track, the fill coloured by source (green server, accent configured, amber estimated) rather than by level, so an estimate is never painted as a measurement. A row with nothing reported says `nothing reported`. `F4` swaps every figure for its provenance (`context server · credits —`) and the same key puts them back; it is a function key for the same reason `F2` and `F3` are — no pane whose keys are text gives one up.
  - **The status line adds up the sessions (2026-11-01):** the footer carries `· 12.3k tokens`, summed from the same `IntegrationStats` readings the bar draws, so the two cannot disagree about a total; a `~` marks a figure the daemon estimated rather than one an agent reported, and a workspace where no session has done anything shows no figure at all rather than a measured zero. It is a sum and not a window: nothing states a denominator here, so there is no `used / window` to draw — that stays the bar's row, where the track can say it does not know.
  - **The bar shrinks before it drops a row** — full, then figures-without-credit-sentences, then tracks alone — and anything still not fitting is counted in a trailing `+n`, because a provider nobody can see is worse than a short bar. Every row stays put when one goes quiet, which is the rule the whole task exists for.
  - **Tests:** thirteen in `acpilotd::usage` (a prompt as an estimate with no window, nothing counted as nothing reported, one character as one token, the agent's words counted and its echo of the prompt not, a tool call's arguments and output, a reported reading replacing the estimate and carrying its window, a reading with no size, a non-usage notice, a compaction restarting from its summary, a second compaction not inheriting the first, a compaction dropping the old reading, a malformed usage payload) plus two in the sessions engine (a recorded conversation counted through `Record::context`, and `Sessions::reading` picking the newest conversation for an agent and ignoring another agent's), checked end to end against a real daemon and the mock agent: no session gives a row with no `context`, one prompt gives `20 / ?` with `source: estimated` and the session's own timestamp, a second prompt grows it to 42, and `/app/stats` serves the same as `fill: null`; nine in `acpilot-stats` (a ratio and its numbers, an unknown window as `None` rather than 1.0, a plan ceiling, a balance with no ceiling, an empty credit reading, order preserved with quiet rows, the staleness boundary and an undatable timestamp, compact formatting); five in `acpilot-demo` for the fixtures (one per drawing case, read through `acpilot_stats` so a fixture that stops producing a track fails here rather than in a screenshot); five drawing tests in the TUI (a track and a figure per row, the dashed track under an estimate, the shrink at 160 columns, the `+n` count at 80, the sources view) plus two in the app (`F4` both ways, and an `Update::Stats` measured on arrival); four in `acpilotd/tests/http.rs` (`/v1/stats` without a profile, one row per agent with nothing invented, `/app/stats` already measured, and the document naming the route); one in `acpilot-client` (the row round-trips and an absent credit bar stays absent); four in the page (`web/src/App.test.ts`: a track and its figures, an indeterminate track with no `aria-valuenow`, the sources button, and a daemon that cannot answer for the bar leaving the rest of the page standing).
  - **The desktop app draws the same rows (2026-10-30):** the window grows a bar under the profile list, fed by a poll of `GET /v1/stats` every fifteen seconds on a thread of its own (`daemon::follow_stats`), because the roster is the daemon's answer rather than the window's reading of `agents.toml`. `crates/acpilot-gui/src/stats.rs` is the window's half as data: the `◇`/`◆` glyphs, the token a source is drawn in — server green, configured accent, estimated amber, unknown muted, so an estimate is never painted as a measurement — a 72 px track, and the pixel length of a fill (a non-zero ratio always shows at least one). A figure with no denominator is a hairline rather than a full or an empty strip, a stale row keeps its label in the muted colour and says `old`, a quiet one says `nothing reported`, and `F4` — or **Where the stats came from** in the palette — swaps every figure for `context server · credits —` and back. A failed poll keeps the rows on screen and says so once per outage, so a daemon restarted under a running window refills the bar instead of leaving it blank. **Tests:** five in `stats` (the two glyphs, the four sources, only an unreported figure dimmed, a ratio as a length, a speck visible and an overfull track clamped), one in the palette and one in the keymap for the new verb, and two through gpui's headless harness — a snapshot arriving with `F4` both ways, and the window actually drawn with an empty bar, a measured row and the provenance view. `cargo xtask gui-check` passes, clippy with both features included.
  - **Open:** the page's bar is still a list rather than the footer strip the terminal has; that is P11's layout, not this task's shape. The window's bar does not count what did not fit (`+n`) the way the terminal's does — a menu needs no width budget at 1100 px — and nothing polls faster than fifteen seconds, because every row already says when it was observed.

- [x] **P6-14** Editor-first launch, with an agent only on request. `acpilot tui README.md` resolves the file's project, opens the editor on `README.md`, and shows no assistant panel: the window is a text editor before it is an agent client. The assistant is absent until an agent is chosen from **Session → Select agent…** (or the palette's **Select agent**); only then do the sessions, transcript and composer appear. A profile with no `agents.toml` opens the same way, and the menu says there are no agents with a row into the model lab. Choosing an agent starts or attaches a session and reveals the panel. No launch or menu path writes `agents.toml`; the model lab writes one only when a person saves an agent.
  - **DoD:** with no daemon, no profile and no `agents.toml`, `acpilot tui README.md` opens the file with the keyboard in the editor and no assistant pane; the menu lists no agents; adding an agent in the lab and choosing it reveals the panel; closing the panel leaves the editor open.
  - **Result (2026-11-08):** a launch translates what it was pointed at into the daemon's workspace-relative path (`initial_file`) and sends the same `Request::OpenFile` the tree's `Enter` sends, so the command and a click cannot open two versions of "the file". `App::editor_first` is the launch state: the keyboard is in the editor and the assistant is absent rather than collapsed — `show_assistant` gates the column arithmetic and the panel stack, `set_focus` refuses the assistant's panes, and `Tab` cycles only what is on screen, so an update cannot put the keys in a pane nobody can see. **Session → Select agent…** (or the palette's **Select agent…**) chooses the only declared agent directly, and opens a `j`/`k` picker when several are declared; either way the agent's newest conversation is reopened rather than a second one started, the panel appears and the list takes the keyboard. A profile with no `agents.toml` has no rows, so the row names `agents.toml` and `acpilot doctor` instead of opening an empty picker, and **Build an Agent in the Model Lab…** is a permanent Session row that announces P4.5. **Close Assistant** puts the panel away and leaves the document open; nothing on the launch or the menu writes `agents.toml`. **Tests:** five in `app` (a launch is an editor and `Tab` skips the hidden panes; an arriving session cannot steal focus; choosing an agent reopens its conversation and closing returns to the editor; several agents ask which; an empty roster names P4.5), one in `ui` (the assistant column is absent until shown, then drawn), and one in the CLI (a named file becomes `src/main.rs`, a directory becomes no file).
  - **Open:** the model lab is P4.5, so its row announces the task rather than opening the lab. Choosing an agent attaches its *newest* conversation; there is no list of an agent's older ones. The DoD's "add an agent in the lab" step is currently exercised by adding the `agents.toml` entry by hand — the client half is what this ticket owns, and the first use of a profile still writes nothing.

---

## Version control phase (P6.5) — Git and the commit writer (≈6 days)

Numbered after the editor phase (P6) so no existing task id moves. The backend and the prompt logic land first;
what needs an editor shell waits for the editor shell.

- [x] **P6.5-1 · `acpilot-git`** — `status` over `--porcelain=v2 -z` (branch, upstream,
  ahead/behind, both sides of each change, renames), scoped diffs with a patch and a file list,
  a working-tree listing, and `log` with parents for a graph. It shells out to the user's `git`,
  so config, filters, worktrees, submodules and signing stay consistent with the command line.
  Nine tests run against real temporary repositories, including a staged rename, an unborn
  repository, and a subdirectory discovery.
- [x] **P6.5-2 · API surface** — `GET /v1/git/status`, `/diff?scope=`, `/tree`, `/log?limit=`;
  proto types mirroring `acpilot-git`; `404 not_found` for "not a repository" and a clear
  `host_unavailable` when `git` is missing on the host. — **done 2026-11-07**
  - **The tree's letters needed none of those routes (2026-11-01).** `GET /v1/files/list`
    marks each row with a `FileChange`, so the decoration P6-6 was waiting on is done: one
    `git status` per listing, a directory summarised by the most urgent change beneath it,
    and silence rather than an error when there is no repository or no `git`. What is left
    here is the routes themselves and the source-control pane that reads both halves of a
    change.
  - **Result:** the four routes are served from the host's own `git`, through the crate
    that already parses porcelain, so a pane and the command line cannot disagree about
    what is staged. `GitStatus` carries branch, upstream, ahead/behind and both sides of
    every change; `GitDiff` the colour-free patch and its file list; `GitTreeEntry` every
    working-tree path with whether the index knows it; `GitCommit` the parents a graph
    needs. Scope defaults to `unstaged` and names the three spellings in a `400` rather
    than silently answering a different question; `limit` defaults to 50 and is capped at
    500 rather than refused. Paths are repository-relative — what git reports, and the
    one spelling a status row and a patch header share — which is the same path as a
    workspace file whenever the workspace is the repository's root, the ordinary case.
    A directory that is not a repository is `404`; no `git` on the host is
    `502 host_unavailable` with `details.field: "git"`; a workspace on another host is
    `409`, because these routes walk this machine's filesystem. Nothing wrote at this task;
    P6.5-7 later adds the index writes, and P6.5-3/4 the commit. **Tests:** nine route
    tests over a real temporary repository (both halves of a change, the three diff
    scopes and an unknown one, tracked and untracked tree rows, a log limit with its
    parents and `limit=0`, not-a-repository, a remote workspace, no workspace, and the
    four paths plus four schemas in the OpenAPI document), three unit tests in the
    module, and three on the wire types' JSON shape.
  - **Open:** the source-control pane that draws these is P6.5-4, and the commit writer is
    P6.5-3. A remote workspace still gets letters only: its diff and log wait for a
    helper method that runs `git` over there, and the refusal is the honest answer until
    then. A patch is not capped by bytes — a repository-wide diff of a generated tree is
    as large as git makes it — and neither `diff` nor `status` is pushed to a client, so a
    pane refreshes by asking again.
- [x] **P6.5-3 · Commit-message generation** — `acpilot_core::commit` has the editable default
  prompt (Conventional Commits with the gitmoji inside the description), the gitmoji table, and
  strict validation of the model's answer. Still open: per-profile prompt storage, a route that
  runs either a model-lab recipe or an active agent session, and a draft the editor can change
  before committing. — **done 2026-11-07**
  - The generator is selectable per request; the staged diff is what it sees, and nothing is
    committed until the user confirms.
  - Reject rather than repair: an unknown type, a missing description, a subject over 72
    characters, or a body without a blank line is a validation error, not something the daemon
    silently rewrites.
  - **Result:** the prompt now lives as `<profile>/commit-prompt.txt`, read per request, with the
    core default as its fallback; `GET /v1/git/commit/prompt` serves the effective template and
    says whether it is `default` or `profile`. `POST /v1/git/commit-message` renders the staged
    patch, its file list and the recent subjects into that template and asks the **active session**
    named in the request. The session engine gained the one synchronous call it lacked
    (`Sessions::ask`): it sends the prompt through the same owner task as a normal turn, records
    and streams every event, collects the assistant chunks, and returns the text. The response is
    a validated `CommitDraft` whose `generator` is `session:<id>`; `prompt` overrides the template
    for one request only. Nothing is staged, committed or stored. The format rules are the core
    validator's, surfaced as `400 invalid_request` with `details.field: "message"`; an empty index
    is `409` before the agent is asked, and a busy session, unknown session, missing repository or
    failed answer keeps the meanings P6.5-2 gave those errors. **Tests:** seven route tests against
    a real temporary repository and the fixture agent (a valid draft, default-then-profile prompt,
    empty index, unknown session, an override whose prose answer is rejected, an empty session id,
    and both paths plus four schemas in OpenAPI), six unit tests in the commit module, and three on
    the wire types' JSON shape.
  - **Open:** the model-lab recipe generator is blocked on P4.5 — there are no providers,
    recipes or model-lab routes in this build, so a `recipe` request shape would be a promise the
    daemon cannot keep. Only an active session can generate. The prompt is edited as a file, like
    `agents.toml`; there is no save route. A draft is not persisted, and committing it is P6.5-4.
    The generating prompt and answer stay in that session's transcript, which is the record of how
    the draft was produced.
- [x] **P6.5-4 · TUI** — source-control pane with the changed-file tree and diff, plus a commit
  composer whose message can be generated then edited. At this task `git` writes stayed separate
  actions; P6.5-7 later adds stage/unstage, and the commit remains confirmed.
  - `F6` opens a modal pane built from `GET /v1/git/status` and `GET /v1/git/diff?scope=all`: the
    changed paths on the left and the selected file's section of the patch on the right. It staged
    nothing at this task; `j`/`k` choose a file while `PgUp`/`PgDn` scroll its diff.
  - `c` opens the composer and `Ctrl-G` asks the open session for a draft through
    `POST /v1/git/commit-message`, then puts it in the editable message. `Ctrl-S` asks for
    confirmation and `y` sends the message to the new `POST /v1/git/commit`; `Esc` closes without
    writing. The route refuses an empty message with `400`, and an empty index or a git hook's
    refusal with `409`.
  - `acpilot-git::Repo::commit` is the commit write. It commits the index as it stands — no
    staging, no cleanup — and is reached only by the confirmed route; P6.5-7 later adds `stage`
    and `unstage`. The changed-file fixture in `--demo` is a design-pass source, not a repository.
  - **Tests:** three in `acpilot-git` (whole message and body, whitespace refused before git, the
    existing first-commit case), three route tests (the index-only commit, the empty message, the
    empty index) plus the OpenAPI operation and both schemas, four TUI state tests (`F6`, `g`,
    `Ctrl-S`/`y`, a draft landing in the composer), and two render tests (the pane's list and diff,
    the composer's message and footer).
  - **Open:** the desktop and browser panes wait on P6.5-5. There was no stage/unstage route at
    this task, so the commit acted on whatever the person had already added; P6.5-7 later added
    it. The source
    pane is modal rather than a movable `Panel`, because it is about the repository and the only
    write it leads to needs the confirmation. A commit is not added to the transcript; the status
    line and the refreshed index are the TUI's record, and the daemon's git output is only the
    answer.
- [x] **P6.5-5 · Desktop and web** — the same two panes over the same API and the same diff text;
  no second diff implementation.
  - The desktop shell opens the pane over the window with `F6`: `j`/`k` choose a changed path,
    `PgUp`/`PgDn` scroll its section, `r` re-reads, and `c` opens the composer. There,
    `Tab`/`Shift-Tab` chooses which listed session a draft is asked of (the first is the default),
    `Ctrl-G` asks that session, `Ctrl-S` asks for confirmation, and `y` sends the whole message to
    `POST /v1/git/commit`.
  - The served page's **Source control** panel is lazy: it requests nothing until a person opens it,
    then reads the same status and whole diff. A path button selects its section; `Review commit`
    shows the confirmation, and only `Commit staged index` writes.
  - `acpilot_git::patch_section` now cuts the header-to-next-header section for both the TUI and the
    desktop shell. The browser's `patchSection` only selects the daemon's text by the same headers;
    it does not compute a diff, so all three show the same lines for a path.
  - **Tests:** five desktop state tests (refresh keeps or clamps the selected path, both status marks,
    a message and confirmation, a refusal clearing every in-flight flag, choosing any listed session),
    a headless window test that `Ctrl-G` carries the chosen session id, five browser tests (lazy read
    and one file's section, a generated draft and the two-step commit, an empty message stopped before
    the daemon, the shared header rule, index-only staging), plus the `acpilot-git` helper test.
  - **Open:** the desktop shell has no session pane, so the composer's `Tab`/`Shift-Tab` picker is the
    only place a draft's session is chosen; the browser panel does not do the `F6`/keyboard route (it
    has no global keymap), and neither client staged at this task; P6.5-7 later adds stage/unstage to
    all three panes. The pane remains modal in the desktop app, as in the TUI, because its one write
    needs the confirmation.
- [x] **P6.5-6 · Tests** — route tests over a fixture repository, snapshot diffs, and commit
  generation exercised without a network call.
  - **Result:** the git route suite snapshots all three diff scopes in
    `crates/acpilotd/tests/snapshots/git__diff_scopes.snap`. The snapshot is the exact patch text
    and file order three clients draw, so a changed hunk, header or path shows up as a reviewable
    diff. The commit-message suite adds one lifecycle test that stages `one.txt` through
    `/v1/git/stage`, drafts through the fixture agent over ACP, commits the validated message, and
    asserts both that the index is clean and that `git log` stored that message. The two suites are
    14 and 11 route tests; both run entirely against a temporary repository and a child process.
  - **Open:** none.
- [x] **P6.5-7 · Stage and unstage from the panes** — `POST /v1/git/stage` and
  `POST /v1/git/unstage` take `GitIndexRequest { workspace?, paths[] }` and answer the new
  `GitStatus`, so preparing the index no longer sends a person to a terminal.
  - `Repo::stage` runs `git add -A -- <paths>`. `Repo::unstage` runs `git reset -q HEAD --
    <paths>`, and falls back to `git rm --cached --ignore-unmatch` before the first commit.
    The daemon validates every path before git sees it: empty, absolute and `..` components are
    `400`, and git's own refusal is `409`. A staged rename contributes both its old and new
    paths, so one selected row moves both halves.
  - The TUI's source pane binds `s`/`u` and the desktop overlay binds `SourceStage`/
    `SourceUnstage`; both ask for status and the whole diff again after the write. The browser's
    panel has **Stage** and **Unstage** for the selected path. Each surface refuses a path with
    nothing on that side of the index and says why, rather than sending an empty operation.
  - **Tests:** three `acpilot-git` tests (stage a working-tree edit, unstage back to the working
    tree, refuse empty and escaping paths), four route tests including rename expansion and the
    OpenAPI operations, one TUI state test, and one browser test over the two new calls.
  - **Open:** P6.5-8 adds checkout and discard; config changes remain separate. The browser panel
    has buttons rather than a global keymap. `--demo` keeps its seeded index and refuses the
    writes, because there is no repository behind the fixture.
- [x] **P6.5-8 · Discard and checkout from the panes** — the two destructive restores are named,
  confirmed, and served by the daemon instead of sending a person to a terminal.
  - `Repo::discard` restores the working tree from the index: tracked paths through `git restore
    --worktree`, an untracked path through `git clean`. A staged edit stays staged. `Repo::checkout`
    restores both halves from `HEAD` through `git restore --source=HEAD --staged --worktree`; a
    staged addition — including the new half of a rename — is removed with `git rm`, because `HEAD`
    does not have it. A rename's old half is restored from the one row that names the new path.
  - `POST /v1/git/discard` and `/v1/git/checkout` take the same `GitIndexRequest` and answer the new
    status. Nothing to restore, no `HEAD`, or an untracked checkout is `409` before a write; invalid
    paths are still `400`. The client methods are `Client::discard` and `Client::checkout`.
  - The TUI arms with `d`/`x`, confirms with `y`, and cancels with `n`/`Esc`; the desktop keymap has
    `SourceDiscard`/`SourceCheckout`/`SourceConfirm`/`SourceCancel` on the same keys and the same
    buttons. The browser has **Discard** and **Checkout** behind an inline confirmation. Every
    surface refuses a path with nothing to restore and says why; checkout is unavailable before the
    first commit and for an untracked path, where discard is the action that removes it.
  - **Tests:** four `acpilot-git` tests (discard restores from the index and removes an untracked
    file, checkout resets both halves and removes a staged addition, checkout restores a rename's
    old half, checkout refuses an untracked path and an unborn repository), four route tests
    (discard, checkout, untracked refusal, no-`HEAD` refusal), two TUI state tests plus the footer
    drawing, one desktop headless test that arming sends nothing and `y` sends each command, and one
    browser test over both confirmations. The OpenAPI operations and schema are regenerated.
  - **Open:** config changes remain separate, and there is no whole-tree discard — a selection is
    one path, because a button that resets everything is a second decision. A workspace on another
    host still needs a helper method for these writes. The browser has no keyboard route, as its
    panel has no global keymap.
- [x] **P6.5-9 · Stage one hunk from the panes** — the three source-control surfaces can put a
  single unstaged hunk in the index instead of staging the whole file.
  - `POST /v1/git/stage-hunk` takes `GitHunkRequest { workspace?, path, hunk }`, where `hunk` is
    zero-based inside that path's **current unstaged** diff. `acpilot-git::Repo::stage_hunk` cuts
    the hunk from git's own patch and pipes it to `git apply --cached --whitespace=nowarn -`; no
    client sends patch text. A missing path or an out-of-range hunk is `409`, because the patch
    changed under the request; invalid paths remain `400`. `Client::stage_hunk` is the one client
    method all three surfaces use.
  - The panes show **Unstaged** and **Staged** sections separately and only the unstaged hunks are
    selectable. The TUI and desktop app ask for both diff scopes, select with `h`/`l`, and stage
    with `Shift-S`; the browser draws a **Stage hunk N of M** button beside each unstaged hunk. A
    write re-reads status and both diffs, and the selection clamps when the file no longer has that
    hunk.
  - **Tests:** three `acpilot-git` tests (stage one of two hunks, refuse a hunk past the end, leave
    an untracked path refused), a wire-contract case, two route tests (one hunk staged, out-of-range
    `409`), one TUI state test, one desktop headless test, and one browser test over the new call.
    The OpenAPI snapshot, the browser schema and the generated showcase keymap are regenerated.
  - **Result:** `cargo xtask check` passes. The TUI, desktop and browser all read the same two diff
    scopes and send the same `{ path, hunk }` request; the browser never builds a patch.
  - **Open:** no line-level staging, and an unstaged hunk whose context has moved is refused by git
    with `409` rather than re-found — reloading the pane is the recovery. An untracked path has no
    unstaged diff to split, so it is still staged as a whole. The browser has buttons rather than a
    keyboard route, as its panel has no global keymap.
- [ ] **P6.5-10 · A document's history, played back** — a timeline above the editor whose stops
  are the commits that changed the open file, and the file drawn as it was at the stop a person
  drags to. One increment is one commit that touched this path; the working tree is the newest
  stop, so an uncommitted edit is visible rather than hidden behind the last commit's date.
  - **The history is the daemon's, like every other git fact.** `acpilot-git` grows
    `history(path, limit)` — the commits that touch one path, following renames, in a stable order
    a slider can index — and `file_at(path, rev)` for the blob at one of them, both by running the
    user's `git` (`log --follow`, `show <rev>:<path>`), so filters, `.gitattributes` and a
    configured diff driver mean the same thing here as on the command line.
    `GET /v1/git/history?path=` and `GET /v1/git/file?path=&rev=` serve the two, with the
    `404`/`502` meanings P6.5-2 gave the rest of `/v1/git`, so the TUI, the desktop window and the
    page read one list and one blob instead of three guesses. A path outside the repository, a
    revision that does not contain the file (added later, renamed, deleted), and bytes that are
    not UTF-8 are refusals or a stop that says so, never a decode that silently replaces half a
    file.
  - **The timeline is the editor pane's.** A row above the buffer draws one tick per stop and the
    current stop's short id and date; a drag on it (the press/drag/release P6-12 already owns) and
    `[`/`]` step it, `Home`/`End` jump to the oldest stop and back to the working tree, and the
    title says `replay · <short id>` while the pane is not live. In replay the buffer is
    read-only, the caret and the undo history are untouched, and `End` or `Esc` puts the document
    that was open back on screen — a history view that costs a person their unsaved edit is one
    they will use once.
  - **What a stop is, exactly:** every commit reachable from `HEAD` whose diff touches the path,
    with rename history followed; a merge that introduces no change of its own to the path is not
    a stop, because dragging through it would show the same bytes twice. The list is capped and
    says when it is (500, the log route's cap), so a file with ten thousand commits scrubs its
    recent history instead of freezing a client. Blobs are fetched the first time a stop is shown
    and kept for as long as the file is open; nothing is prefetched for a stop nobody dragged to.
  - **DoD:** open a file with at least three commits, drag the timeline through them, and see the
    file at each; return to the end and type, and the document is the one that was open, undo and
    caret included; a file added in the second commit starts at that commit rather than at an empty
    first stop; a file renamed once reaches its older history through the rename.
  - **Open:** replay shows the file at a stop, not an animated diff between stops — the gutter's
    `LineChanges` would mark each stop against the one before it, and that is a follow-on. There
    is no repository-wide timeline (a time view across every file) and no way to restore a stop; a
    restore is a write and belongs with the confirmed checkout P6.5-8 already owns. The desktop
    window (P10) and the page (P11) get the same strip over the same two routes; the TUI's is
    first, because it is where the editor is.

---

## Language intelligence phase (P7) — Language servers (≈19 days)

LSP lives **in the daemon**, next to the files and the agents — not in the UIs. Three reasons:
servers have to run where the code lives (SSH, WSL); one server per root must be shared by four
clients; and the TUI, GUI, and browser must show the *same* diagnostics. The UIs are clients of
`/v1/lsp/*`, exactly like they are clients of sessions.

Minimum for v0.1: the language-intelligence phase's tasks P7-1…P7-10 and P7-14–P7-15 (local servers only). Task P7-11 rides on the remote-hosts phase (P8) and the Windows phase (P9).
Task P7-13 is the first thing to slip to v0.2 if the phase runs long; task P7-12 does not slip — an
untrusted binary with your repo and your network is exactly the hole worth closing early.

- [ ] **P7-1 · Wire types + URI mapping** (1d)
  - `acpilot-lsp::wire` re-exports **`gen-lsp-types` 0.11** with the `url` feature (URIs as
    `url::Url`, which is what servers actually send). `lsp-types` 0.97 is unmaintained and moved
    to `fluent-uri`, which trades interoperability for spec purity — see D8.
  - One module boundary: no `gen_lsp_types` path appears outside `acpilot-lsp::wire`, so the type
    crate can be swapped in a day if it stalls.
  - `uri_for(host, path)` / `path_for(host, uri)` handling drive letters, UNC, percent-encoding,
    and non-UTF-8 paths, with round-trip proptests.

- [ ] **P7-2 · Framing + request loop** (1.5d)
  - `Content-Length` codec over `Host` stdio (or the helper's channel remotely): request table,
    `$/cancelRequest`, per-request timeouts, out-of-order responses, `$/progress`,
    `window/workDoneProgress/create`, and server→client requests with their own handlers.
  - **Keep it separate from ACP's codec:** ACP is newline-delimited JSON-RPC, LSP is header-framed.
    Sharing the transport abstraction is right; sharing the framing is not.
  - `async-lsp` 0.2 stays an option until the design phase's task P0-7 reports; the default is our own loop because it has
    to run over SSH channels, WSL pipes, and a WS bridge to the browser.

- [ ] **P7-3 · Server registry (`lsp.toml`)** (1d)
  - Declarative entries `{ id, command, args, filetypes, root_markers, initialization_options,
    settings, env }`, per profile (P4-2) and per workspace.
  - ~10 built-in presets: rust-analyzer, typescript-language-server, gopls, pyright, clangd,
    lua-language-server, bash-language-server, taplo, yaml-language-server, marksman. Presets are
    data files, not code, so the community can fix them without a release.
  - **Managed downloads are the direction (D12 answer, 2026-11-21; ADR 0014 puts them in
    v0.2); detection is what this task ships.** `acpilot lsp status` still shows what was found on `PATH`, what is missing,
    and the exact install command. The downloader is a separate task once the signed catalog,
    checksum and licence policy land; it is not part of P7-3 and nothing installs silently.

- [ ] **P7-4 · Supervisor** (1d)
  - Spawn via `Host`; `initialize` advertising only capabilities we implement; `initialized`;
    `shutdown`/`exit` on teardown (then kill after 2 s). Idle shutdown after 10 min, restart with
    backoff and a crash-loop cap, stderr ring buffer per server (`acpilot lsp logs`).
  - One server per `(profile, host, root, id)`, shared by every buffer under that root, including
    buffers opened in a different UI. Reference-counted against open documents.

- [ ] **P7-5 · Document sync** (2d)
  - `didOpen`/`didChange`/`didClose`/`didSave` driven by daemon file state; full vs incremental
    per server capability; monotonic versions per URI.
  - `ropey` ↔ LSP `Position` with the **negotiated encoding** (D9): propose `utf-8`, fall back to
    `utf-16` (the default every server supports). Byte offsets that assume UTF-8 will silently
    drift on any emoji, CJK character, or combining mark — proptest this with surrogate pairs.
  - Agent writes arrive as `didChange`, never `didClose`+`didOpen`, so the server keeps its
    analysis (and its cache) across an agent edit.
  - `workspace/didChangeWatchedFiles` fed from `notify` for external edits, `git checkout`, and
    generated files; debounce 300 ms and coalesce per root.

- [ ] **P7-6 · Diagnostics store** (1.5d)
  - `publishDiagnostics` plus the pull model (`textDocument/diagnostic`, `workspace/diagnostic`)
    where advertised; keyed by `(uri, version)`, stale-marked rather than deleted on version skew.
  - Severity, tags (unnecessary/deprecated), code + source, related information, and a stable sort
    so the list does not jump while typing.
  - Caps: 5k per file, 50k per workspace, with a truncation notice. In-memory with a latest
    snapshot for late-joining UIs — diagnostics are recomputed, so persisting them is waste.
  - Shipped (2026-11-02): the push half and the snapshot. The daemon drains every session's
    publish queue on a 250 ms timer and announces `diagnostics` frames on `GET /v1/events`; the
    TUI applies one to the open buffer, so a background index finishing fills the gutter without
    a save. Answers and publishes both write a capped store (64 files, newest wins), which the
    stream sends on connect for a client that arrives late. Still open: the pull model
    (`textDocument/diagnostic`), tags and related information, and the workspace cap.

- [ ] **P7-7 · Requests and features for v0.1** (2d)
  - hover, completion (+`completionItem/resolve`), signature help, definition/declaration/
    typeDefinition/implementation, references, document symbols, workspace symbols, rename +
    `prepareRename`, code actions (+resolve), formatting/range formatting, code lens, inlay hints,
    folding ranges, semantic tokens (full + delta), selection ranges.
  - Every one is a typed endpoint, cancellable, and debounced independently: completion 150 ms,
    hover 250 ms. Nothing LSP-related may run on the keystroke path — a slow server must never
    make typing feel slow.

- [ ] **P7-8 · Server→client side effects** (1d)
  - `workspace/applyEdit` and `workspace/executeCommand` (organize imports, "add missing import",
    quick fixes) go through **the same write path and permission broker as agent edits**: preview
    as a diff, allow/deny by policy, audit the decision. A code action is a file edit; treating it
    as a trusted side channel would be a hole in the model.
  - `window/showMessage(Request)` → daemon notice + UI toast; `workspace/configuration` answered
    from the profile's `lsp.toml`; dynamic capability registration honoured.

- [ ] **P7-9 · API + events** (1d)
  - `GET /v1/lsp/servers`, `POST /v1/lsp/servers/{id}/restart|stop`,
    `GET /v1/lsp/servers/{id}/logs`, `GET /v1/lsp/diagnostics?workspace=&severity=`,
    `POST /v1/lsp/request { server, method, params }` (escape hatch for servers ahead of us),
    plus typed routes for the language-intelligence phase's task P7-7.
  - SSE: `lsp.diagnostics`, `lsp.status`, `lsp.progress`, `lsp.message`. Snapshot-tested OpenAPI,
    and a documented WS bridge shape so the web UI can attach `@codemirror/lsp-client` directly.

- [ ] **P7-10 · Save pipeline** (1d)
  - Format-on-save (off by default, per language), format selection, organize-imports-on-save.
  - Writes are serialised per file: the daemon formats *before* acknowledging a save and returns
    the formatted text plus a diff so the UI can rebase its buffer instead of clobbering it.
  - `acpilot format <paths>` and `--check` for CI. Document the interaction with agent writes:
    last writer wins, but both are diffed and both are audited.

- [x] **P7-11 · Remote language servers** (1d, lands with the remote hosts phase (P8) and the Windows phase (P9))
  - **Result (2026-11-04):** a workspace on a host gets diagnostics and references from a
    server **on that host**. The helper grew `lsp.start`, `lsp.write` and `lsp.close`:
    a program on piped stdio, its stdout as `lsp.data` notifications, its stderr as
    `lsp.stderr` (read so a full pipe cannot block it) and its end as `lsp.exit`, with
    the id this process assigns for the same reason `pty.*` assigns one. Pipes rather
    than a PTY, because a PTY adds echo and CRLF translation to a protocol that is
    already framed (`site/src/content/docs/developers/measurements/ssh-agent.md` makes the same point from the client side).
    `acpilot-lsp`'s client learned a second transport: `Server::attach` takes a pipe
    instead of a child, so `Session`'s handshake, document sync and questions are the
    same code for a server on this machine and one three hops away — the only thing that
    moved is the pipe's far end. The daemon's bridge (`crates/acpilotd/src/lsp_remote.rs`)
    carries bytes both ways over one helper process per server, with a writer thread for
    stdin's ordering and a reader thread that sorts `lsp.data` from `lsp.stdout`'s
    siblings; the registry is keyed by language **and** place, so two workspaces on one
    host are two indexes and a local session keeps the key it had. The file routes
    resolve a workspace through the existing `Source`, so a remote root is read through
    the helper and a remote references request with no server answer is a `409` rather
    than an empty list — the parse-tree fallback reads this daemon's disk, and an empty
    answer would be a claim nobody checked. **Tests:** the helper's `lsp.*` round trip
    against a shell script that prints and echoes a written frame (the bytes arrive, the
    id is the helper's, close reaps it), the codec's own tests, and the refusal-by-name
    for a helper from before `lsp.start`.
  - **Open:** a publish from a host is drained but dropped: the daemon strips the
    workspace root before announcing it, and the notice's path is the host's, so only
    answered diagnostics reach the event stream until the store learns to carry a
    workspace id. `GET /v1/lsp/servers` still lists this machine's servers only. Nothing
    measures a remote index's latency, and the bridge has no cancellation or progress
    forwarding. Windows is covered by the same code (`installed` is the platform's) but
    no Windows host was tested, because a helper on a Windows host is P9's.
  - Over SSH and WSL the server runs **on the host**, spawned through `acpilotd-helper` alongside
    fs/PTY/spawn. Pointing a local server at remote files is unsupported, not merely slow: wrong
    toolchain, wrong paths, wrong import roots.
  - `rootUri` comes from the helper; path↔URI mapping is host-aware; the capability report shows
    `lsp: remote` and per-server round-trip latency.

- [ ] **P7-12 · Trust gate** (0.5d)
  - A language server is an arbitrary executable with your source and your network. First use of a
    new binary in a workspace prompts once and hash-pins it; `policy.toml` can pre-approve;
    `acpilot lsp status` shows the resolved binary path and hash.
  - Untrusted workspaces spawn no servers until approved. Generated code and `build.rs`-triggered
    execution are the exact threat this blocks.
  - Progress (2026-11-20): the pin is enforced where a server starts. `Servers::register` carries
    the recorded pins beside the rows, and `running` refuses a local server whose program no
    longer hashes to the approved value — logging the program by name and answering `None`, so
    references fall back to the parse tree, diagnostics report "nobody checked" and formatting
    returns the buffer unchanged. All three questions start a server through that one function,
    so no route can spawn a changed binary by forgetting to ask. A remote server's bytes are the
    host's to hash, so the check is local-only (P7-11). A pin can only be recorded by a person
    answering the question (P4.6-7), which is what makes the refusal mean "this changed after
    you approved it" rather than "nobody has approved it". Test: a file whose bytes change
    under an approved name is refused, a matching pin and no pin are allowed.
  - Open: a server nobody has pinned still starts, because the build's own rows and a pack's
    preset share one code path and only an answer creates a pin; requiring approval before first
    use is the rest of this task. `policy.toml` pre-approval and `acpilot lsp status` are not
    built, and so is the workspace-level "untrusted workspaces spawn nothing" rule.

- [ ] **P7-13 · Agents can read diagnostics** (1d)
  - `acpilotd mcp` exposes `lsp_diagnostics`, `lsp_hover`, `lsp_definition` as MCP tools (via
    `agent-client-protocol-rmcp`), so an agent can ask "what does the compiler say" instead of
    re-running `cargo check` blind. Opt-in per session, redacted like any other context.
  - This is the part no other editor can offer: the same daemon that brokers the agent's edits also
    holds the language server's opinion of them.

- [ ] **P7-14 · TUI client** (2d, depends on the editor phase (P6))
  - Diagnostics: gutter signs, underlines at the right byte ranges, problems panel, `]d`/`[d`
    navigation. Hover popup, async completion popup, definition jump with a back-jump stack,
    references panel, rename prompt, code-action menu, format-on-save indicator, and
    server status/progress in the statusline. `:lsp restart` and `:lsp logs`.
  - All of it through the API: the TUI binary contains zero LSP code.

- [ ] **P7-15 · Tests + benchmarks** (1.5d)
  - In-process mock LSP server fixture: progress, cancellation, server→client requests, malformed
    frames, crash mid-request, and a server that never answers.
  - Nightly against real rust-analyzer and typescript-language-server; snapshot a diagnostics set
    per fixture file so encoding regressions surface as diffs.
  - Budgets: diagnostics ≤200 ms p95 after an edit on a 100k-line repo, completion ≤300 ms p95,
    hover ≤200 ms p95, and a hard assertion that no LSP call happens inside a keystroke handler.
  - **DoD:** open a Rust workspace, see rust-analyzer diagnostics inline, hover/definition/
    completion/rename/format-on-save all work from the TUI, a quick fix that rewrites a file is
    previewed and goes through the permission broker, and `acpilot lsp status` reports a healthy
    server with its log one flag away.

---

## Remote hosts phase (P8) — SSH hosts (≈10 days)

- [ ] **P8-1** `acpilot-host::ssh`: `SshHost` on `russh` — connect (agent auth, key files, password via keyring, `known_hosts` verification with TOFU prompt), keepalive, reconnect with backoff.
  **Started 2026-10-22:** `acpilot-host::ssh` implements `Host` over one connection — `connect` with a key file and a `known_hosts` policy (strict, TOFU, or explicit accept-any), exec channels that keep stderr out of the frame stream and preserve exit codes, PTY channels with resize, and one session thread multiplexing channels (byte-stream readers on the caller's side, per `site/src/content/docs/developers/measurements/ssh-agent.md`). `tests/ssh_host.rs` exercises all of it against the design phase's P0-4 real `sshd`. Still open here: ssh-agent and password/keyring auth, keepalives, reconnect/backoff, `signal`/kill semantics verified against a server, a connect timeout policy beyond the 30 s dial guard, and RSA keys — disabled because the `rsa` crate carries RUSTSEC-2023-0071 with no fix, so `ssh-rsa`-only servers are refused rather than the advisory suppressed.
- [ ] **P8-2** `ssh2-config` parsing: `Host`/`HostName`/`User`/`Port`/`IdentityFile`/`ProxyJump`/`Include`/`ForwardAgent`; surface unknown directives as warnings in `acpilot host test`.
- [ ] **P8-3** Capabilities over SSH: upload `acpilotd-helper` (musl, `scp`-less — write via `exec` + base64 or SFTP), version handshake, then fs/PTY/spawn/LSP through the helper.
- [ ] **P8-4** Remote workspace: root path on remote, file read/write with ETag, `notify`-equivalent via helper polling interval (500 ms) until inotify-over-SSH exists.
- [ ] **P8-5** Remote agent spawn: ACP over an SSH `exec` channel (stdio bridged), stderr captured separately, resize forwarded, clean kill on cancel.
- [x] **P8-6** Remote terminal: PTY request (`xterm-256color`, current size), resize messages, reconnect that replays the last screen.
  - **Result (2026-11-04):** a pane can run on the host its files are on.
    `crates/acpilotd-helper` grew `pty.open`, `pty.write`, `pty.resize`, `pty.kill` and
    `pty.close` (`portable-pty`, the daemon's own crate, so the platform branch is
    inside it rather than a second implementation), with the PTY's output leaving as
    `pty.data` notifications and its exit as `pty.exit { id, code }`. A terminal is not a
    call — output arrives between requests — so the daemon opens **one helper process per
    pane** (`crates/acpilotd/src/pty_remote.rs`) and its reader thread sorts the lines by
    shape: an `id` is an answer, `pty.data` is screen, `pty.exit` is the end. Multiplexing
    onto the shared files connection would have put a chatty shell in front of every
    `fs.read` on that host. Bytes are base64 in both directions, the one encoding that
    carries a `\x1b`, a quote and half a UTF-8 character through a JSON string; the
    daemon already had an encoder for the install script, and `base64.rs` is now that
    codec with a decoder beside it and tests on both. The helper is started by the same
    install-and-fall-back ladder as everything else (`Connections::session`), it is told
    `TERM=xterm-256color` because a daemon under a service manager has no `TERM` to
    inherit, and it starts `$SHELL` or `/bin/sh` when the request names no program — a
    shell is a fact about the host, not about the machine holding the socket.
    `POST /v1/terminals` takes an optional `workspace`: one on an ssh or WSL host starts
    the shell there, with `cwd` checked by string (no `..` out of the root, no absolute
    path outside it) because there is no `canonicalize` across the transport, and with
    the same capability check the workspace route makes. `Driver` grew a third arm
    (`Remote`) rather than a second `Terminal`: the screen, the attach replay, the
    resize and the exit notice are the daemon's and unchanged, so a remote pane is not a
    second kind of pane. **Tests:** two in the helper's suite (a program paints and its
    exit code arrives; a terminal takes input and a new size, through `read` so the test
    cannot pass on a program that exited before it was typed at), two route-level ones
    in `tests/remote_terminals.rs` against a shell that stands in for `ssh` and the
    helper (the frame the daemon typed comes back as output, the size changes, the exit
    code is reported, and a helper from before `pty.open` is refused by name), and the
    codec's own tests in `crates/acpilotd/src/base64.rs`.
  - **Open:** the screen lives in the daemon, so a pane reattaches after a network drop
    but not after a daemon restart — a surviving terminal is P12's (persistence), and
    `ECD` history is P2-8. `TERM` is the helper's default, not a negotiation or a
    request field (there is no `env` in `CreateTerminalRequest`). The pane is owned by a
    session that still lives on this daemon, because sessions do not run remotely until
    P8-5; a client with no session at all can now ask for a pane on a remote workspace — `POST
    /v1/terminals` with no `session_id` is allowed there and refused on this daemon's own
    host — which is the HTTP half P11's browser tab needs; the browser pane itself is
    still P11's. Input and output each cost one round trip, which is right for a
    terminal and wrong for a `cat` of a large file (that is `fs.read`).
- [ ] **P8-7** Fallbacks: `ssh` binary mode via `openssh` crate for configs russh cannot express (FIDO, `Match`, ControlMaster); auto-fallback with a single log line.
- [ ] **P8-8** Tests: docker-compose `sshd` fixture; tests for agent auth, bad host key, dropped connection mid-turn, and a 200 MB file read.
  - **DoD:** edit a file and run an agent on a remote box from the TUI, with the daemon local; kill the network mid-turn and recover.

---

## Windows phase (P9) — Windows + WSL (≈8 days)

Every ticket here is platform-tagged. Work P9-3 (`[wsl]`) with the Linux path.
The `[windows]` and `[windows, wsl]` tickets wait until that path is done.

- [ ] **P9-1** · [windows] Windows build green in CI (MSVC), ConPTY verified via `portable-pty` for both local and WSL terminals.
- [ ] **P9-2** · [windows, wsl] `acpilot-host::wsl`: distro enumeration (`wsl.exe -l -q`, registry via `winreg` as fallback), default distro detection, `wsl --cd` support, path translation both ways (`C:\a` ↔ `/mnt/c/a`, `\\wsl.localhost\D\a` ↔ `/a`).
- [ ] **P9-3** · [wsl] In-distro helper: install `acpilotd-helper` into `~/.local/bin` inside the distro on first use, handshake, then all fs/PTY/spawn/LSP happens in-distro (see README §5.6 design note).
- [ ] **P9-4** · [windows, wsl] WSL terminal pane + WSL agent over the helper's stdio; verify interactive TUIs (colours, resize, Ctrl-C) work through ConPTY.
- [ ] **P9-5** · [windows] UNC fallback for read-only browsing; explicit warning in the UI when editing over 9P.
- [ ] **P9-6** · [windows] Windows process hygiene: job objects for agent trees, named-pipe single instance, `\\?\` long-path handling, CRLF preservation.
  - **DoD:** on a clean Windows VM, `acpilot workspace open \\wsl.localhost\Ubuntu\home\me\app`, run an agent inside the distro, edit a file, and see the change from `wsl` — no manual setup beyond `wsl --install`.

---

## Desktop phase (P10) — GUI (≈25 days)

- [x] **P10-1 · recorded 2026-10-24** Probe outcome review from the design phase's task P0-3, written up as `site/src/content/docs/developers/decisions/0009-gui-framework.md` (ADR 0001 reserved 0009 for the GUI framework; this task said 0007, which is profiles). Records the exact pin, the numbers that justify it, the veto restated as a comparison rather than an absolute 2×, and five recorded triggers that would supersede it. Two claims were corrected on the way: the `zed-font-kit` git dependency does not exist at this pin (zero git sources in the probe lockfile), and the manifest's `"0.2.2"` was a caret that floats across 0.2.x, now `=0.2.2`. Also noted: the probe's default-feature iced build contains no `accesskit` either, so the accessibility bridge is implementation work under either framework.
- [ ] **P10-2** `acpilot-gui` shell on gpui 0.2.2: `Application` + `Entity`/`View` tree, window and menu bar, theme tokens (shared `theme.toml` with TUI), profile switcher, command palette, panes, and keyboard-first navigation via gpui `KeyBinding` contexts (same keymap data as the TUI, not a second hand-written table).
  - **Started 2026-10-24:** gpui is wired in behind a `gui` feature, off by default so `cargo test --workspace` still compiles no renderer. `theme.rs` follows a theme's `extends` chain into `0xRRGGBB` words and refuses a palette with a hole by naming the tokens; `profiles.rs` reads what `--profile` hands it (name, rule count, whether it declares agents); `keymap.rs` is the keyboard table; `palette.rs` is the command list and its matching. The shell draws a menu bar (`Acpilot`, `Profile`), a command palette on `secondary-shift-p`, and the profile list, all reachable by keyboard or click. 28 tests, the two data layers and the palette's matching among them; the view is type-checked and runs. **The window's first daemon connection (2026-10-26):** it subscribes to `GET /v1/events` and recolours on a `prefs` frame, so `theme_gui` is the daemon's answer rather than the window's own file read and a save reaches every open window live. No daemon is spawned — owning sessions over that connection is P10-4.
    The keymap is data with *contexts per binding*: `down` is "next profile" in the shell and "next row" in the palette, and one table row says both, so the TUI can read the same table when the editor phase (P6) gives it a palette. Text entry is read from `on_key_down` because gpui 0.2.2 has no text field — the one place this slice works around the framework rather than with it.
    Platform notes: native menus are macOS-only at this pin, which is why the palette is the path that works everywhere. On this box gpui 0.2.2 **panics on WSLg's Wayland** (`xdg_wm_base` → `UnsupportedVersion`); with `WAYLAND_DISPLAY` unset it opens on Xwayland and runs. Next: panes, then the text surface (the desktop phase's tasks P10-3 and P10-4).
    Two build facts that cost an hour and are now written down: the lockfile must hold `libc` at **0.2.189** for gpui 0.2.2's `xattr` on Linux (ADR 0009 §5), and the Linux link needs `libxkbcommon-x11`'s dev symlink.
    **One command for the shell too (2026-10-29):** CI's `gui` job was the only place the shell was linted, linked and tested, and its steps were raw cargo lines a developer had to retype. They are `cargo xtask gui-check` now — the lint with `gui,gui-tests`, the build (the link is where the missing `xkbcommon-x11` symlink shows up), and `cargo xtask test gui` — and the job is that one step, so the feature pair and the order are written once. `cargo xtask check` still only builds the shell: the harness is a second gpui build and the gate should not pay for it.
    **First paint moved off the critical path (2026-10-24).** Since the trace from the design phase's P0-3 put 320–411 ms of a 616–652 ms start inside `CreateDevice`, and gpui at the pin offers no async or pre-warmed device, the lever is the device's lifetime. `crates/acpilot-gui/src/platform/` now claims a per-user socket (`$XDG_RUNTIME_DIR/acpilot-gui.sock`, `$TMPDIR` on macOS) before gpui starts; a second launch connects, writes a line, and exits 0 — the instance that owns the socket opens the window and activates. Measured on this box (Linux/X11 through Xwayland on Weston, debug build): a cold launch maps its window in 69–70 ms, a repeat launch in 7–8 ms, with the forwarding process gone in 4 ms. On Linux this saves the boot (font system, `Application::new`), not the device — gpui 0.2.2 creates the blade renderer per window, so that 88–90 ms stays in the warm process. On Windows the trace puts `CreateDevice` inside `Application::new`, so a forwarded launch skips it; that ~41–62 ms remainder is inferred from the phase table, not yet measured. Numbers, method and limits: `site/src/content/docs/developers/measurements/gui-bench.md` §"What the app does about it". Windows has no channel yet (`Claim::Unavailable`, every launch is a process) — the desktop phase's P10-5 named pipe is the remaining half.
- [ ] **P10-3** Text surface on `acpilot-text`: shaped `LineLayout` wrapping, display map for folds, virtualised rows (`uniform_list`), cursor blink, IME, selection, soft-wrap toggle, minimap (optional/later).
- [ ] **P10-4** Panels: file tree, tabs, editor, agent session list + transcript + composer, permission dialogs, diff review, LSP surfaces (diagnostics, hover, completion, code actions — from the daemon, same as the TUI), terminal (`vt100` grid rendered as a gpui element, reusing the TUI's grid model), and a sandboxed component-preview panel — the surface the component-system extension packs wait on (see the mod shop's planned extensions).
- [ ] **P10-5** System integration: menu bar, open-with, recent workspaces, drag-and-drop files, notifications on turn completion/needs-input, dock/taskbar badge, single instance + deep links (`acpilot://session/<id>`).
  - **Single instance, Unix done (2026-10-24):** landed under the desktop phase's task P10-2 because it is first paint rather than chrome. The seam is `crates/acpilot-gui/src/platform/{mod,unix,windows}.rs`; Windows returns `Claim::Unavailable` until a named pipe exists there, so every Windows launch is still its own process. Deep links will ride the same channel — the request is currently one unparsed line, and `acpilot://` parsing belongs at that accept loop.
- [ ] **P10-6** Performance pass against the budgets in §Performance budgets; `tracing` spans + a frame-timing overlay (gpui has no off-the-shelf integration, so measure in-crate and keep the harness alongside the editor).
  - the design phase's P0-3 phase trace (2026-10-24) puts **320–411 ms of a 616–652 ms start inside `CreateDevice` on Direct3D 11.1**, before any window exists — window creation is 34–46 ms and the view ~0. So the lever is the device's lifetime (pre-warm, reuse, or a splash that precedes it), not a faster view. Numbers: `site/src/content/docs/developers/measurements/gui-bench.md`.
  - **Reuse is the lever taken (2026-10-24):** a second launch forwards to the running process instead of starting one (the desktop phase's P10-2 note). Still open on this budget: a Linux first-paint number (the probe's instrument is Windows-only so far), and the Windows figure for a forwarded launch, which the phase table predicts at ~41–62 ms but does not measure.
- [ ] **P10-7** Accessibility — **not inherited**: gpui 0.2.2 ships no `accesskit` bridge, so this is an implementation task, not an audit. Wire focus order, labels, and role/live-region events for the transcript and permission dialog; 200% scaling; high-contrast theme. Timebox a probe early in the desktop phase (P10): if the bridge is not viable by then, ship TUI-parity keyboard paths, document the gap in the release notes, and treat it as a v0.1 limitation rather than silently claiming accessibility.
- [ ] **P10-8** Packaging: `.app` bundle + notarisation (macOS), MSI/MSIX (Windows), AppImage + `.deb` (Linux) via `cargo-dist` + `cargo-bundle`.
  - **DoD:** a user who never opens a terminal can install Acpilot, open a workspace, run an agent, and approve a write.

---

## Web phase (P11) — Web UI (≈12 days)

- [x] **P11-1** `web/`: Vite + Svelte 5 + TS; layout mirrors TUI panels; profile switcher bound to `X-Acpilot-Profile`; router for `/p/:profile/w/:workspace`, `/p/:profile/s/:session`. — **done 2026-11-06**
  - **Result (2026-11-06):** the address is the page's state. `web/src/routes.ts` parses and writes both published shapes (and the `/app/p/...` spelling the page was served under), the page pushes `/p/<profile>/s/<id>` when a session opens and `/p/<profile>/w/<name>` when the workspace picker moves, and back is a route change the page follows rather than a browser state it ignores. `acpilotd` serves the page at both addresses, so a refresh or a shared link lands on the same view instead of a 404; `GET /v1/health` gained `profile`, the profile directory's own name, because a browser cannot read the daemon's flags and a page that invented `default` would be naming a profile nobody started. Every typed call and both SSE streams carry `X-Acpilot-Profile`, and the workspace picker is filled from `GET /v1/workspaces` with sessions scoped by the row's id **or** label (both appear in links). A link naming a session the list does not have is resolved with `GET /v1/sessions/{id}`; one naming a session that is gone sends the page back to its workspace with the reason. The layout is now the cockpit's: profile and workspace in the top bar, sessions on the left, the transcript on the right, terminals and the stats bar below, stacking under 60rem. The profile switcher asks `GET /v1/profiles` and enables itself when a daemon answers; on today's single-profile daemon it shows the address's profile, disabled, with the reason in its title. **Tests:** 4 in the new `routes.test.ts` (both shapes round-trip with escapes, `/app` normalises, a bad escape is kept, workspace scoping by id and label), 3 in `App.test.ts` (a deep link resolves the session it names and sends its profile, opening a row moves the address, the workspace picker moves both address and table), and 2 in `crates/acpilotd/tests/http.rs` (health names the profile; both page addresses answer 200). The 61 existing web tests still pass, with the load's two new tolerant calls counted.
  - **Open:** the daemon now reads `X-Acpilot-Profile` and serves `GET /v1/profiles` (P4-8's first half, 2026-11-06), so the switcher is a real choice; the header still travels by hand in the page rather than through a generated client constructor. The terminal socket cannot carry the header (a browser sets no headers on a WebSocket), so an attach still binds the active profile — the subprotocol has to name the profile the way it names the token, which is P4-8's remaining piece for sockets. The workspace picker's names are the daemon's labels, and a session's `workspace_id` is matched against both the label and the id rather than resolved by the daemon — a rename would need a reload to re-scope. `GET /v1/sessions` is still unfiltered by workspace (a client narrows, the daemon does not). The address names one session, so two panes of the same session cannot be open at once; that is a split-view question, not a routing one.
  - **Started 2026-10-24:** `web/` exists — Svelte 5 + Vite + TypeScript, `vite-plugin-singlefile` so the build is one HTML file with its script and stylesheet inlined, written straight into `crates/acpilot-web/assets/` and committed. Connect-with-token, health, and the session list are in; the router, the profile switcher and the panel layout are not.
  - **One command for the web too (2026-10-29):** `cargo xtask check` runs the web UI's steps: `npm run check`, `npm test`, a daemon build for `npm run test:live`, then `npm run build` and a `git status` comparison of the page it wrote. A type error `svelte-check` sees, a failing live repaint, or a `.svelte` edit nobody rebuilt now fails locally with the same messages the runner gives. They are `cargo xtask web-check`, which is also the `web` job's one step, so the two cannot drift; `check --no-web` leaves them out for a Rust-only loop.
  - **The dev loop (2026-10-28):** `cargo xtask web-build` is `npm run build` with the install and the drift answer around it — it ends by saying whether the committed page changed, which is the diff CI fails on. `cargo xtask dev` runs the daemon on `127.0.0.1:7777` with the Vite dev server over it, so a `.svelte` edit is a reload; the address is one fact in two languages, and a test compares the task with `web/vite.config.ts`. Either process stopping stops both.
- [x] **P11-2** API client generated by `openapi-typescript` into `web/src/api/schema.d.ts`; `openapi-fetch` wrapper that injects the token; CI check that regeneration is a no-op. — **done 2026-11-06**
  - **Result (2026-11-06):** the document the page is generated from is the one the daemon serves: `acpilotd::openapi_document()` is public and the `/v1/openapi.json` handler calls it, `cargo xtask web-schema` writes it to `web/src/api/openapi.json`, `openapi-typescript` turns it into `web/src/api/schema.d.ts`, and `openapi-fetch` is the client (`Authorization` on every call, the same `ApiError` messages, and an absolute `baseUrl` because a browser refuses the relative URL the client would otherwise build). The web half of the gate regenerates the document, fails on drift, then regenerates the types and fails if the committed file changed. Pointing a generator at the document found three defects a snapshot could not: a `$ref` to `ReferencesRequest`, used by `POST /v1/files/references` and never registered; four routes sharing `operationId: list_doc` and two sharing `create_doc`/`events_doc`, so the generated `operations` interface pointed every one of them at the first route's shape (now `list_files`, `list_sessions`, `read_stats`, `list_terminals`, `create_session`, `create_terminal`, `session_events`); and `SessionEvent.payload` published as a bare `object`, which a strict client reads as "no properties allowed" (now a map of unknown values). `crates/acpilotd/tests/http.rs` gained a test that every `$ref` in the served document resolves. **Tests:** the page's 67 tests still pass, with the mocks reading `(url, init)` through a small `plainFetch` adapter for the `Request` the typed client sends; the OpenAPI snapshot moved by the three fixes.
  - **Open:** `GET /v1/health` and `/app/stats` are not in the document — health has no schema and stats is deliberately outside `/v1` — so those two calls keep hand-written shapes in `api.ts`, and the document still has no path for either. `web/.npmrc` sets `legacy-peer-deps` because `openapi-typescript` declares a `typescript ^5.x` peer while this package is on 6; it generates the same file, and the line should go when the range moves. `schema.d.ts` is committed rather than built on demand, so a checkout needs no Node to build the daemon; a wire change means `cargo xtask web-schema` and `npm run schema` before the gate, which names both.
- [x] **P11-3** CodeMirror 6 editor: rope-equivalent view over the files API (`If-Match` saves), tree-sitter-wasm highlighting (fall back to `@codemirror/lang-*` if wasm load is slow), diff via `@codemirror/merge`. Attach **`@codemirror/lsp-client` 6.x** through the daemon's WS bridge: the browser never spawns a server, and diagnostics match the TUI byte for byte. — **done 2026-11-06**
  - **Result (2026-11-06):** the page edits the daemon's files, not a browser filesystem. `web/src/Editor.svelte` lists a directory with `GET /v1/files/list` (directories first, each row's git status beside it), opens a file with `GET /v1/files`, and writes it back with `PUT /v1/files` carrying the `etag` it read as `if_match` — a file somebody else changed is the daemon's `409`, shown as "changed on disk … nothing was overwritten", never a silent save. The buffer is CodeMirror 6 (`basicSetup`: history, search, bracket matching) themed from the page's palette, so a live repaint recolours it too; the grammar comes off the extension (JS/TS/JSX, JSON, Markdown, Rust, Python, plain text for everything else). `Diff` switches to a read-only `@codemirror/merge` view of disk against buffer, and the git marks the read route already returns are reported under the pane. **Tests:** 12 in the new `files.test.ts` (grammar per extension, path normalise/join/parent/basename, listing order, dirty, the three refusal sentences) and 5 in `Editor.test.ts` (the root listing with the token, walking into a directory and back, an unreadable listing saying why, opening from the row and by typed path, marks reported) — plus `App.test.ts` answers the editor's listing call and its call count moved from seven to eight.
  - **Tabs, a new file and a live gutter (2026-11-07):** every open file is a tab that keeps its own buffer, so switching back to one does not re-read the disk and lose an edit; a dot marks a tab whose buffer is unsaved, closing one with unsaved text asks first, and the set of open paths and their unsaved buffers survives a reload (a restored draft is saved against the version it was typed over, so newer disk text is not replaced unseen). **New file** takes a path and opens an empty tab whose first **Save** sends `PUT /v1/files` without `if_match` — the daemon's create, `409` if something is there. The marks are now a CodeMirror gutter (`+` added, `~` modified, `-` removed) held as positions and mapped through every transaction, so typing above a mark moves it with its line instead of drawing yesterday's numbers; a save replaces the set with git's answer for the new text. **Rename** moves the open file — or a row in the listing — through `POST /v1/files/rename` and follows its tab to the new path; **Delete** does the same through `DELETE /v1/files`, dropping the tab and asking first when the buffer is dirty. On a remote workspace the move runs as the helper's `fs.rename`, one operation rather than a write and a delete. **Tests:** 22 in `files.test.ts` (grammar, paths, listing order, dirtiness, stored tabs and drafts, the stored shape) and 16 in `Editor.test.ts` (the browser, tabs, create without `if_match`, gutter cells and count, restore with and without a draft, rename and delete from the bar and a row), plus 5 Rust route tests and a helper test for `fs.rename`.
  - **Open:** language servers are not attached. `@codemirror/lsp-client` needs a WebSocket bridge, and the daemon has none: the LSP routes and the bridge are P7-9, still unshipped, so the editor cannot show diagnostics or completions the TUI would show. The ticket's tree-sitter-wasm path was not taken: the page is one inlined HTML file (`vite-plugin-singlefile`), and a wasm grammar would be a second asset the daemon does not serve, so the stated fallback (`@codemirror/lang-*`) is what ships and the TUI keeps the tree-sitter spans. The marks are still git's answer for the version on disk: new text on a line git did not mark gains no mark until a save or reload, and deleting a marked line can leave its mark on the line that closed the gap. Rename on a **remote** workspace needs a helper that advertises `fs.rename`: an older upload answers `409` asking to be updated, and write and delete still work. A restored draft keeps the token it was typed over, so a save after the file changed refuses rather than replacing it, and Reload drops the draft; a buffer too large for the browser's store is left out of the restore while the paths are kept. There is still no `workspace` parameter: the daemon serves one workspace and the page's workspace picker does not redirect the file routes. The listing is not a tree: it keeps no expanded set, because that is state the address does not carry.
- [x] **P11-4** Session view: SSE-driven transcript, streaming markdown, tool-call cards, permission prompts (optimistic resolve + reconcile), cancel. — **done 2026-11-05**
  - **Result:** `web/src/session.ts` is the view's contract and `web/src/Session.svelte` is the page. The transcript streams from `GET /v1/sessions/{id}/events`: a `SseParser` reads frames incrementally (a chunk boundary can fall inside a line, between `\r` and `\n`, or inside a JSON value), and `followSession` reconnects with `?after=<last seq>` after a drop, so the daemon's ring — and the database behind it — replay the turn the page missed. A clean end is not retried, because that is a stored conversation finishing its replay; a network failure backs off, and a 4xx ends the stream instead of retrying a token the daemon already refused. `EventSource` is unusable here for the reason the terminal socket's note gives: the route needs `Authorization` and `EventSource` sends no headers, so the body is read through `fetch` and the token never enters a URL. `buildTranscript` folds chunks into paragraphs by role, patches a tool call's later updates onto the card it belongs to, and gives notices, plans, mode changes, compaction and command changes the rows they are. `markdown` returns data, never HTML: headings, fences, lists, quotes, inline code/bold/emphasis, with `http(s)` the only link scheme that survives, so agent output cannot write markup into the page. Permissions come from two places on purpose: `GET /v1/permissions?status=pending&session=` is state, fetched on open and after a `resync`, while new requests arrive on `GET /v1/events`, so the page never polls. An answer is optimistic — the card leaves on the press — and reconciled against the pending list, so a refusal brings it back with the daemon's sentence beside it, and a `resolved` frame closes a card another client answered. `Cancel turn` sends `POST /v1/sessions/{id}/cancel` and says whether there was a turn to stop. **Open** on a row opens the view, and the open session's id now goes into `panesFor`: another session's shell is hidden while every pane with no session stays listed.
  - **Tests:** 61 in `web/` — 17 in `session.test.ts` (frame assembly across chunk boundaries and CRLF, the header and no token in the URL, resume at the last sequence after a dropped body, resync's sequence, an ended stream not retried, a 401 reported and not retried, permission request/resolved frames in both shapes `docs/api.md` and the daemon use, transcript folding and tool patches, the payload shapes the adapters actually send, markdown's blocks, HTML staying text, link schemes, a still-open fence, the answer labels), 4 in `SessionView.test.ts` (the transcript drawn from the stream, the card leaving on the press and confirmed, a refused answer putting it back through the pending refetch, cancel's POST and header), one in `terminals.test.ts` (the open session's panes plus the owners-none, with another session's hidden) and one in `App.test.ts` (Open streams a transcript) — plus 18 existing App tests and `svelte-check` at zero errors and warnings.
  - **Follow-ups (2026-11-06):** the five gaps the first cut left are closed. The page starts a session (`GET /v1/agents` picker, `POST /v1/sessions` with an empty `workspace_id`, which the daemon reads as its own) and prompts it (`POST /v1/sessions/{id}/prompt` with a per-press idempotency key, so a retried request is the same turn). A write's `detail` is drawn as a coloured unified diff with hunk headers, and anything that is not a diff stays a `<pre>`. The transcript keeps the newest 200 turns in the DOM and grows by 200 on demand. The markdown subset gained tables, and an image renders as its alt text linked to its `http(s)` source — never fetched, because that request is a read receipt. A `resync` drops the transcript and replays it from sequence 0, which is the only way to recover frames the ring no longer held; `SessionHandle.restart(from)` is the stream's half of it. **Tests:** 67 in `web/` — three new in `session.test.ts` (a resync replaying from 0, a table with its cells and an image as a link, a diff coloured line by line, the window keeping the newest turns) and one each in `SessionView.test.ts` (a diff drawn instead of a blob, a prompt sent with its key and cleared only on acceptance) and `App.test.ts` (a session started from the picker and opened).
  - **Open:** the status badge in the session header is the one from the list load, not the live stream: a turn that starts, asks or ends updates the transcript and the cards but not that badge until the page is refreshed. Paging keeps the newest turns in the DOM, but the event array and the folded turns behind it still hold the whole conversation, so memory grows with the replay even though the page does not. The diff is the daemon's `detail` string, coloured — not two versions compared by the page, so a detail truncated upstream is truncated here. A `resync` costs a full re-download, which is the price of correctness until the daemon has a transcript endpoint that can answer a range. Markdown still has no nested lists, tables inside lists or raw HTML, and an image is deliberately a link. There is no mode picker, no session deletion, and no prompt draft kept across a reload.
- [x] **P11-5** Terminal: xterm.js attach over WS, fit + webgl addons, resize, copy/paste, reconnect replay. — **done 2026-11-05**
  - **Result:** the page lists every pane `GET /v1/terminals` returns and attaches to the one a person picks, drawing it with xterm.js 6 (`@xterm/addon-fit` for the cells, `@xterm/addon-webgl` for the renderer with xterm's own fallback when a context is refused). A resize is sent as the `{"type":"resize"}` control frame the TUI sends, and copy/paste are `Ctrl-Shift-C` / `Ctrl-Shift-V` so `Ctrl-C` stays an interrupt. A dropped socket reattaches with backoff and replays the screen — which is what the daemon's `attached` + `replay_bytes` pair is for — and an `exit` notice is the only close that ends the view. The picker is `panesFor`: the open session's panes plus every pane with no `session_id`, each row saying `no session · <workspace> on <host>` the way the TUI's does.
  - **A browser cannot put `Authorization` on a socket.** `new WebSocket(url, protocols)` sets no headers, and the token in the query string would be a secret in the daemon's log, the browser's history and any `Referer`. The page therefore offers the token as the second subprotocol (`["acpilot.v1", token]`); `acpilotd::auth` accepts it from `Sec-WebSocket-Protocol` when no bearer header was sent, and the attach route answers with `acpilot.v1` — a name, never the token. Bearer-header clients are unchanged and get no protocol back. **Tests:** three in `crates/acpilotd/tests/terminal_attach.rs` against a real listener with the real auth layer (the browser handshake attaches and reports the pane, a socket without the token is a 401 before the upgrade, a bearer header still works), twelve in `web/src/terminals.test.ts` (which panes are listed, where a row says it runs, the token as a protocol and never the URL, bytes/attached/exit, an unreadable control frame, resize only once open, reattach with replay, growing backoff, no reattach after close or exit), and two in `web/src/App.test.ts` (a sessionless pane is listed with its workspace and host; a daemon that cannot list terminals still shows the page).
  - **Open:** the page attaches to panes, it does not create them. `POST /v1/terminals` needs a session for the daemon's own workspace, and the page now has the open session's id (P11-4), so creating a shell in it is a request the page could make; a remote workspace's pane could be created without one, and that is the natural first creation path. P11-4 landed, so `panesFor` now receives the open session's id and keeps that session's panes plus every pane with no `session_id`; a test pins that another session's shell is hidden and the sessionless ones stay. The xterm colours are read when the terminal opens: a live palette repaint recolours the page but not an open screen. There is still no copy mode on the web side (P6-10's `Open:` note); the daemon-side CSP landed with P11-6.
  - **Note (2026-11-05):** the picker this item builds must list more than the open session's panes. `GET /v1/terminals` with no filter returns every pane, and a pane may have no session at all: a shell a browser tab opened in a remote workspace, or an agent's shell whose session the daemon could not map. Filtering by `session` hides a pane that is still running. Take the unfiltered list, keep the open session's rows plus the ones with no `session_id`, and say `workspace`/`host` for a sessionless row — the TUI does exactly this (P6-10).
- [x] **P11-6** `acpilot-web` crate: embed built assets (`rust-embed`), `GET /` serves the SPA, `acpilot serve --http --bind 0.0.0.0 --token` with a first-run token printed once; CSRF-safe (token in header only), strict CSP. — **done 2026-11-06**
  - **Started 2026-10-24 (the shell):** the crate embeds one page (`assets/index.html`) which `acpilotd` serves at `/app`, without a token like `/docs` — a browser cannot attach a header to a typed address, and the page holds no data. It says which build is answering (`acpilot_core::VERSION`, the release tag when there is one), opens an About dialog with the licence and the Freebuff credit, and Quits by closing the tab (a tab nobody scripted open cannot be closed by script, so it says so instead of looking broken). No CDN, no external stylesheet: a daemon behind a firewall still serves a working page.
  - **The page is now the Svelte app (2026-10-24):** `web/` builds it, `vite-plugin-singlefile` keeps it one file, and the built file is committed so `cargo build` needs no Node — CI rebuilds it and fails on drift. `include_str!` is still the embed (`rust-embed` buys nothing for one file), and the token is held in session storage and sent only in `Authorization`.
  - **Result (2026-11-06):** `/` serves the SPA and `/app` is the same handler, kept because that is where links and the page's own subpaths (`/app/stats`, `/app/palette/events`) were published; the page is unauthenticated on both because a browser cannot attach a header to a typed address, and it carries no data. Every page response now goes through one `page_response` with `Content-Security-Policy: default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src 'self' data:; font-src 'self'; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'`, `X-Content-Type-Options: nosniff`, `Referrer-Policy: no-referrer` and `X-Frame-Options: DENY`, so a second page route cannot be added without them. `acpilot serve --http` (default `127.0.0.1:7777`) and `--bind <ADDR>` host the daemon in the CLI's own process — the same `startup` + `router_with` + `serve` the binary runs, with its runtime built for it — and print the URL; `--profile`/`--workspace` are the daemon's two directories. The bearer token is created before the bind, printed on the run that creates it and only then, unless `--token` asks again: a scrollback is still a place a secret should not accumulate. CSRF is not a switch that was set: the token travels only in `Authorization`, never a cookie, so another origin's form post has nothing to ride. **Tests:** two in `crates/acpilotd/tests/http.rs` (the root is the page with its policy and headers; `/` and `/app` are the same page), one in `crates/acpilotd/tests/auth.rs` (the root answers without a token), one unit test for a wildcard bind becoming a browsable host, and the new `serve --help` snapshot. The live check was `acpilot serve --bind 127.0.0.1:17801` under a fresh `XDG_RUNTIME_DIR`: the token printed once, `/` answered 200 with all four headers, `/app` 200, and `/v1/health` was 401 without the bearer and 200 with it.

  - **Amended 2026-11-08:** the startup experience changed after the ticket: `acpilot serve` needs no `--http`, asks the OS for a free loopback port when `--bind` is absent, accepts `--token <token>` in place of generating one, and prints the URL and token together in a Vite-style panel on every start. The token-file and single-secret rules are unchanged.
  - **Open:** the token is not stored hashed — it is a random value in a `0600` file compared in constant time, which is what lets the daemon print it once and `acpilot token rotate` replace it with no restart. `acpilot serve` does not read `[daemon]` from the config files the way `acpilotd` does: it binds what its flags say, and a machine that wants a permanent address uses `acpilotd` in a service unit. There is no TLS, so a LAN listener is plaintext behind whatever terminates TLS. `--bind 0.0.0.0` names the bind and prints the loopback URL rather than refusing. The policy allows `'unsafe-inline'` script and style because the bundle is one inline file; a nonce would mean templating the page per request, which is the next honest step if a second page ever ships.
- [x] **P11-7** E2E with Playwright: open workspace → edit → prompt mock agent → approve permission → see diff. Runs in CI against the daemon. — **done 2026-11-06**
  - **Result (2026-11-06):** `web/e2e/cockpit.spec.ts` drives the page `acpilot serve` serves in Chromium, with no mocked routes: the spec starts the daemon itself with a temporary `ACPILOT_HOME`, a profile holding a one-agent `agents.toml` whose command is the built `acpilot-mock-agent`, and a workspace holding `notes.txt`; the token is the one the daemon printed (`--token`). Test one opens `notes.txt` from the listing, types in CodeMirror, sees the dirty mark, opens the `@codemirror/merge` diff, returns to Edit, saves, and the test reads the changed file off disk — so the keystroke, the diff, `if_match` and the daemon's write are all in one path. Test two starts a session from the page, prompts the mock agent with `write <path outside the workspace>`, waits for the permission card, clicks **Allow once**, and asserts both the agent's `fs/write_text_file accepted` notice and the file the agent asked for (`hello\n`) existing outside the workspace. **Wiring:** `@playwright/test` is the only new dependency (no existing tool drives a real browser; happy-dom has no layout and cannot run CodeMirror's input path or a permission click); `npm run test:e2e` is a step in `cargo xtask web-check` after building `acpilot-cli` and `acpilot-agent`, and CI's `web` job installs Chromium before the task runs. One worker and one Chromium project: the tests share a daemon and a workspace, and two instances editing one file would test the fixture's race.
  - **Open:** Chromium only, on Linux in CI — WebKit and Firefox, and the Windows and macOS runners, are not in the matrix. There is no terminal interaction in the suite (P11-5's xterm pane is covered by its unit tests and by hand), no visual-regression snapshot, and no trace retained on success (`retain-on-failure` only). The suite runs against the debug binaries, not a release build, and it does not test the editor's `409` conflict path: that needs a second writer, which the spec's single daemon and single page deliberately do not create.
  - **DoD:** from a laptop browser, drive a session running on the dev box over the LAN with a token, with reconnect surviving a daemon restart.

---

## Release phase (P12) — Release v0.1 (≈6 days)

- **Progress 2026-11-17:** a release archive now carries `install.json` beside the
  binaries (`{"method":"tarball","version":"<tag>"}`, written by both package steps in
  the then-hand-written `release.yml` — the shape ADR 0011 replaced, below), which is
  what makes ADR 0010's table real rather than tested: an
  unpacked archive is a copy nobody's package manager owns, so `acpilot update --from`
  may replace it. `acpilot update` reads that marker through `acpilot_host::install` and
  answers by owner — a package-managed copy prints its own upgrade command (`sudo apt
  install --only-upgrade acpilot`, `brew upgrade acpilot`, …) and refuses `--from`, a
  tarball or `cargo install` is replaced atomically (written beside the binary, executable
  bit set, then renamed over it), and a copy with no marker is left alone.
  - **Closed later on 2026-11-17:** the formula now says `brew`. `cargo xtask dist`
    inserts `(bin/"install.json").write("{\"method\":\"brew\",\"version\":\"#{version}\"}")`
    after every `bin.install` in each generated formula, and a formula with no install
    line fails the build rather than shipping a Cellar copy that claims to be a tarball.
    A real `cargo xtask dist` run then found half of that match wrong: dist writes
    `bin.install_symlink` for the aliases each formula declares, the shared prefix put a
    marker inside the alias loop, and a formula installing only a symlink would have been
    marked `brew` while holding no binary of ours. `installs_a_file` refuses the `_`
    suffix, and both cases are tests.
    `acpilot update` also fetches now: `crates/acpilot-cli/src/release.rs` names the asset
    for this platform (`acpilot-<version>-<target>.tar.gz|zip`), downloads it and the
    `.sha256` beside it, compares digests, unpacks by the bytes' magic (tar.gz or zip,
    never by the build's own platform) taking only entry *file names*, and replaces
    `acpilotd`, `acpilot-gui` (where present) and then `acpilot`, recording the new
    version in the marker while keeping its method. `--from` still exists for an
    air-gapped machine, `--version` names a release, `--check` is the report alone.
  - **Closed later still on 2026-11-17 (ADR 0011):** the two gaps above. A release is
    now cargo-dist's artifacts, and `release.yml` packages nothing: `cargo xtask dist
    --artifacts local` runs on a runner per target and `--artifacts global` once for the
    installers, the marked formula and the SBOMs. That fixes the shape — one archive per
    program, `acpilot-cli-<triple>.tar.gz` (`zip` on Windows), the version in the tag —
    so `release.rs` fetches three archives, unpacks each and installs the union. The
    marker is a static `install.json` that dist *includes* in every archive: editing an
    archive afterwards would invalidate the checksum baked into the installer built from
    it. Its `tarball` has no version because one file serves every release.
    A checksum is not a signature, so each `<asset>.sha256` now publishes a
    `<asset>.sha256.sig`: a detached ed25519 signature that `update` checks *before* it
    parses the digest, against the public half compiled in from
    `ACPILOT_RELEASE_PUBKEY`. A build without that variable refuses to replace itself,
    and `release.yml` fails rather than publishing unsigned when
    `ACPILOT_SIGNING_KEY` is unset; `site/src/content/docs/developers/releases/signing-key.md` has generation and rotation.
    Verified here: `cargo xtask dist` produced the three archives with `install.json`
    inside, and a signed local release served over HTTP was installed by a real
    `acpilot update` (signature verified, digest verified, `acpilotd` and `acpilot`
    replaced, marker rewritten), while a tampered checksum was refused.
  - **Keys 2026-11-17:** the pair exists on the repository, so the archives job stops
    refusing for a missing key and the signing step stops failing. `ACPILOT_RELEASE_PUBKEY`
    holds the public half, `ACPILOT_SIGNING_KEY` the private one. The pair was proved
    against the code rather than the other way round: archives built with the variable,
    their checksums signed with the secret's key the way `release.yml` signs them, and an
    updater built with the variable installed them — and refused both a substituted
    digest and a checksum re-signed by a second key. `release.yml` itself has not been
    dispatched: running it publishes a tag and a release, which the next version is for.
  - **Open:** a running daemon keeps the old binary until restarted; the command says so
    rather than killing one that may be mid-turn. The download path has still not met a
    real GitHub release that contains this code: `v0.2.6` predates it, so the first
    end-to-end update is the release after this one. `acpilot update` maps a musl
    machine to the `gnu` archive; a musl host is an installer's copy and updates
    through the installer.
- [ ] **P12-1** `cargo-dist` config: tarballs (linux x86_64/aarch64 musl+gnu, macos arm64/x86_64, windows x86_64), shell + PowerShell installers, Homebrew tap, checksums + SBOM (`cargo-cyclonedx`).
  - Wired: `dist-workspace.toml` pins cargo-dist 0.32.0 and declares those seven targets, the three installers, a sha256 checksum per archive and `cargo-cyclonedx`; `cargo xtask dist` builds the set for one machine and refuses a `dist` of another version, because the artifacts are that version's output.
    - Verified on linux x86_64 (2026-10-29): three archives with `.sha256` beside each, `sha256.sum`, the shell and PowerShell installers and the formula for every program, the source tarball, and three SBOMs — all in `target/distrib/`.
  - **Tap 2026-11-17:** `skamansam/homebrew-tap` exists and `release.yml` publishes the
    generated formulae to it before the release is created, so a tap never advertises a
    version whose archives were not published. The push uses the `HOMEBREW_TAP_TOKEN`
    secret, which is now set. `cargo xtask dist
    --release-version` writes the release tag into the installers and formulae, because
    dist names them after `Cargo.toml` (`0.1.0`) and refuses a `--tag` that disagrees.
  - **Release 2026-11-24:** `v0.2.7` is the first release through the whole workflow.
    All eight jobs passed. `tap` pushed `acpilot 0.2.7` to `skamansam/homebrew-tap`
    before `publish` created the release, so a real release now uses both halves.
    The `homebrew` job failed first, because Homebrew 4.6 and later refuse a formula
    that lives outside a tap. The job now copies the generated formulae into a local
    tap directory and installs `acpilot/local/acpilot-cli`. `HOMEBREW_TAP_TOKEN` holds
    a personal `gh` CLI token for now, which reaches every repository the account can
    write. A fine-grained token limited to `skamansam/homebrew-tap` replaces it.
  - **Checked 2026-11-24 (`v0.2.7`):** the shell installer put `acpilot 0.2.7` into a
    temporary prefix. Two gaps showed up. The archive carries no `install.json`, so
    `acpilot update --check` there refuses to replace the copy. The installer also
    printed "no checksums to verify", so it did not compare the download with the
    release's `.sha256`.
  - **Fixed 2026-11-29:** a release run failed in `installers` with `acpilot-cli-installer.sh
    names 7 archive(s) and verifies 0`. The archives had downloaded; dist does not hash
    them again in a global build. It renders each installer's checksums from the
    `*-dist-manifest.json` files it finds in `target/distrib`, and the archives jobs
    uploaded only the archives. `cargo xtask dist --artifacts local` now keeps the
    manifest dist prints (`--output-format=json`) beside the archives, the archives job
    uploads it, `installers` downloads it with them, and `publish` drops it before
    attaching the release. Each local build keeps only that target's artifacts in the
    file: dist merges every manifest beside it into the one it writes, so a file named
    for one target could carry another's digest, and the global build could check a
    rebuilt archive against the digest from before the rebuild. The checksum guard now compares the verified count with the
    archives the job was given, not with the target list, so a planned target that no
    runner builds does not fail the release.
  - **The four missing targets, 2026-11-29:** the matrix now builds all seven. The two
    aarch64 Linux jobs run on `ubuntu-24.04-arm`, so they are native rather than a
    cross build of the daemon's C dependencies; the two musl jobs add `musl-tools`,
    because Rust ships the musl libc but `aws-lc-sys` still needs the target's C
    compiler; and Intel macOS is a cross build on the arm runner, with the SDK's other
    slice and `rustup target add` as the whole requirement. The daemon's helper is now
    built for the runner's architecture instead of always x86_64, so an arm daemon
    stops carrying a helper it cannot run. `acpilot-gui` declares five targets in its
    own manifest: gpui loads a glibc-built window stack at run time, and a static musl
    binary cannot load it, so a musl archive of the window would install and then fail
    to open. **Open:** the release has not run with the new matrix yet, because the
    workflow only runs on a push to main; the first release after this change is its
    test. The local check that did run: a real `cargo xtask dist` for
    `x86_64-unknown-linux-gnu` and `x86_64-unknown-linux-musl` in the same
    `target/distrib`, then a global build whose installer named both with digests
    that matched the archives on disk.
  - **Decided 2026-11-17 (ADR 0011):** cargo-dist's shape wins. A release is one archive per program — `acpilot-cli`, `acpilotd`, `acpilot-gui` — that the installers put in the same bin directory, where `acpilot` finds the daemon it spawns by sibling lookup (ADR 0004 §5: `PATH` is deliberately not searched). `release.yml` now runs `cargo xtask dist --artifacts local` per target and `--artifacts global` once, so there is no second shape and nothing is packaged by hand.
  - **Checked 2026-11-17:** `release.yml` installs the generated formulae with real
    Homebrew on a macOS runner, and `publish` waits for that job. It fails the release
    unless `acpilot update --check` says `installed by brew` and a plain `acpilot
    update` refuses to write into the keg. The formula's downloads are served from the
    runner, because dist names the release after `Cargo.toml`'s version (`0.1.0`) and
    the tag is decided afterwards: a URL under the real release is the one thing the
    check cannot see before `publish`. The client's and the daemon's formulae are
    installed together, because they share one prefix: `bin/install.json` is one path,
    so only the formula that installs `acpilot` writes it, and `acpilot-cli` beside
    `acpilotd` is the pair that would have failed to link.
  - Note: `cargo-dist` declares the `.cdx.xml` per program and generates it only in the CI job it writes, so `xtask dist` runs `cargo cyclonedx` itself and keeps the three declared SBOMs (`Cargo.toml`'s `[profile.dist]` is what `dist build` asks for).
  - **Release 2026-12-03 (`v0.2.11`):** the first run, `47118431101`, ended `cancelled`.
    The `homebrew (macos)` job waited fifteen minutes and no runner picked it up, so it
    ran no steps, and `tap` and `publish` were skipped. A rerun of the failed jobs on
    the same commit found a runner and published `v0.2.11`, with `homebrew`, `tap` and
    `publish` green. This is a runner-acquisition fault, not a formula fault: `ci.yml`
    records the same fifteen-minute cut for `macos-latest` on 2026-12-01, and there it
    moved the macOS check to `macos-26-intel`. PR #456 pins the CI check and the
    release jobs to `macos-15` (arm64), because its runner pool is much larger than
    the `macos-latest` pool. The release jobs must stay arm64: they build the archive
    and run Homebrew on the architecture the arm64 formula names. The cancelled job
    lost no version: `publish` was skipped rather than failed, and the tag was still
    absent when `version` ran again.
  - **Release 2026-12-04 (`v0.2.13`):** the run after #385 merged, `47223513567`, went
    green on all twelve jobs on its first attempt, with `ci.yml`'s run `47223513856`
    green beside it, and published at 00:02:30Z from merge `792bf6e`. It carried no
    release label, so `version` bumped the patch from `v0.2.12`, which #384's merge had
    published at 19:51:31Z. **Audit:** 73 assets, every one `uploaded` and none empty,
    each with a digest in GitHub's record, and all 20 lines of `sha256.sum` equal the
    digest stored for the asset each one names. The tap moved to `d1cf1e9`
    ("acpilot 0.2.13"): the three formulae declare `0.2.13`, and all twelve
    `url`/`sha256` pairs sit on tag `v0.2.13` and match `sha256.sum`. The arm64 macOS
    archive was fetched and compared, not trusted: 17,261,953 bytes hashing to
    `abb573a4…bce73e`, equal to the formula, the sum file and the `.sha256` sidecar,
    `sha256sum -c` OK, and the archive holds `acpilot`, `install.json`, `README.md`,
    `LICENSE-MIT` and `LICENSE-APACHE`. Plain downloads of that one file truncated six
    times here with an OpenSSL record error, which is a transport fault rather than a
    bad asset (the digests clear the asset); `site/src/content/docs/developers/measurements/release-download.md` records
    the ranged fetch that rebuilt it. **Open:** installability is the release's own
    `homebrew` job, which ran `brew install` on the arm64 macOS runner. No machine on
    this Linux box can run Homebrew, so that install did not happen locally.
- **Progress 2026-11-04:** a version difference can now say how to fix it. ADR 0010 decides
  install provenance: every installation except a bare binary drop ships `install.json`
  (`{method, version?}`) beside the program or under a shared prefix, because only the
  package knows which package manager owns the files. `acpilot_host::install` reads it in
  the ADR's order (beside the binary, `/usr/local/share`, `/usr/share`, per-user state) and
  answers who may replace the binary: `package-manager` (prints `sudo apt install
  --only-upgrade acpilot`, `brew upgrade acpilot`, …), `self` (tarball, script, AppImage,
  `cargo`), or `nobody` for a method it does not know. `GET /v1/health` reports it as
  `install`, so the refusal a client gives can end in the one command that reconciles the
  two versions. **Open:** the update itself (fetch, checksum, temp file, atomic rename,
  restart), a `acpilot update` surface, and a marker actually shipped by a package — no
  distribution exists yet, so the table is exercised by tests rather than by installs.
- [ ] **P12-2** Versioning (`0.1.0`), `CHANGELOG.md` via `git-cliff`, release workflow with signed tags, reproducible builds documented.
  - **Changelog 2026-12-05:** `CHANGELOG.md` is now generated from the history by
    `scripts/changelog.sh` from `cliff.toml`. It holds every tag from `v0.1.0` to
    `v0.2.17` and the commits after the last tag: 280 of the 341 commits, because the
    62 merge commits are skipped by their parent count. A prefix decides the section,
    so `feat` lands under Added and
    `fix` under Fixed, and the gitmoji after the prefix is dropped. A message from
    before the prefix rule lands under Changes rather than disappearing.
    `scripts/changelog.sh notes <tag>` prints one release's section, and the
    `publish` job installs git-cliff with `taiki-e/install-action@git-cliff` and runs
    exactly that, so the release body is the section a contributor sees locally. The
    generated `git log` summary in `publish` is gone.
    **Signed tags 2026-12-05:** the tag a release publishes under is annotated and
    signed by the same key that signs every archive's `.sha256`, so
    `ACPILOT_RELEASE_PUBKEY` verifies the digest and the tag with one key.
    `scripts/release-tag.sh` wraps the PKCS#8 key's 32-byte seed in the OpenSSH
    format `ssh-keygen` reads, checks that the public half matches the variable,
    makes the tag at the run's commit, and verifies it before the push; `publish`
    pushes it and passes `--verify-tag`, so `gh` uses it rather than making a
    lightweight one. A wrong key, an existing tag and a missing secret each stop
    the release before anything is pushed. **Regenerated 2026-12-06:** `CHANGELOG.md`
    now carries every tag from `v0.1.0` to `v0.2.21`, and the first two signed tags,
    `v0.2.20` and `v0.2.21`, are annotated objects that answer
    `Good "git" signature for acpilot-release with ED25519 key`. **Open:**
    reproducible builds, which XT-2 has not measured, and the checked-in file is
    regenerated by hand before a release, because `main` takes only pull requests.
- [ ] **P12-3** Docs site (`docs/`): quickstart per interface, agent manifest reference, profile + config reference (`docs/config.md`, cascade and origin), host setup (ssh/wsl), policy reference, LSP server setup (`docs/lsp.md`), API reference from OpenAPI, troubleshooting (`acpilot doctor` output explained).
- [x] **P12-4** First-run experience, with no setup command and no required `agents.toml`. A launch opens the workspace and editor with sane defaults and writes nothing; a profile without an agents file has no agents rather than an empty roster, and no launch or registry path creates the file. `acpilot doctor` then detects agents on PATH (`claude`, `codex`, `gemini`, `freebuff`) and language servers, tests one handshake, and the first launch prints next steps. Decided 2026-11-08: the handshake is `initialize` only — no session, no prompt — against the first declared local `acp-stdio` agent, and it is what separates "on PATH" from "can run". An agent is declared when a person adds one (the model lab is P4.5); the file is the declaration, not a toll booth. Decided 2026-10-22 and reaffirmed 2026-11-08: `Registry::open_or_create` was removed so a missing file cannot become a generated one.
  - **Result (2026-11-08):** `acpilot doctor` shipped as the detection half. It resolves the workspace through `Root`, reports the profile (a missing one as `not created yet (not required)`), parses the settings file and a declared `agents.toml`, lists the candidate agent programs on `PATH` and every language server this build knows, and exits non-zero only when something *declared* cannot run. It starts no daemon, asks no keyring for a secret the manifest does not name, and writes no file; the integration test asserts the profile directory is still absent afterwards. `acpilot tui` also shows a one-time **next** card when the first agent roster is empty — **Session → Select Agent…** and `acpilot doctor` — dismissed by the next key or click, shown once per launch, and never in the design pass. Nothing is written to remember it. The handshake landed too: the first declared local `acp-stdio` agent that is on `PATH` is started once for ACP `initialize` (ten-second bound, no session, no prompt, child killed when the answer arrives), and the report names its identity and protocol version. An agent that exists but does not answer is a problem, so `doctor` now tells the two failures — no file, no protocol — apart; a `pty` or remote agent is reported as declared but not handshaken rather than falsely failed. The empty **Select Agent…** row now names `agents.toml` and `acpilot doctor` rather than an unbuilt lab, so the launch card has no dead end to point at.
  - **Closed 2026-11-08:** every sentence of this task is shipped. A discovered-but-undeclared program stays a report, never a declaration; the model lab (P4.5) is the writer, not this task.
- [x] **P12-5** Telemetry: **none** by default; optional crash reports via `sentry` behind an explicit flag and a documented payload.
  - **Result 2026-12-06:** the default is a gate in `crates/acpilotd/src/telemetry.rs`, not a
    sentence. `REPORTER` is `false`, so no dependency opens a connection and no setting
    turns one on. `[telemetry] crash_reports` reaches `Consent`, and a profile that asks
    gets a log line saying nothing was sent, because a silent setting would read as
    collection. The payload is `CrashReport`: version, os, arch, the panic message, and
    `file:line` with no directory. A test fails when a field arrives without a row in
    `developers/reference/telemetry.md`, and another keeps a panic location free of both
    separators.     `acpilotd` calls the gate once at startup, before the first request.
  - **Sender 2026-12-07:** the `crash-reports` feature adds the `sentry` client, and it is
    off by default, so the release archives still link no transport. `REPORTER` is
    `cfg!(feature = "crash-reports")` rather than a hand-written `false`. A report needs
    three conditions at once: the feature, `[telemetry] crash_reports = true`, and
    `[telemetry] dsn`. Each missing one gets its own log line and sends nothing. The
    sender keeps no default integrations, so no session, log or context integration
    observes the process, and `send_default_pii` is off. The panic hook builds the event
    from the panic itself, so no backtrace and no library list travel. `at` is the
    panicking file's name and line, with no directory. The client is captured once
    rather than read from the hub, because a panic can happen on any thread. Two tests
    hold the payload to the page, and a third binds a loopback listener, points a DSN at
    it, panics on purpose and reads the request. CI runs them in a named step, because a
    feature that no job compiles is a feature that stops building.
- [ ] **P12-6** Security review: token handling, path traversal, permission bypass attempts, command injection in manifests, LSP binary trust pins (P7-12), cross-profile secret leakage (P4-5), helper upload integrity (signature or hash pin), `cargo audit` clean.
  - **Review 2026-12-06:** `developers/reference/security.md` answers each of the seven questions with the code that settles it and the test or command behind it. Token handling compares in constant time (`acpilot_host::token::same`), pins the access token's header before the signature and calls `verify_strict`, then holds the claims to `iss`, `exp`, the password-change epoch and the revocation list; an account store that will not open refuses every request. Paths refuse `..` before a join and compare the `canonicalize` output with the root, in `files.rs` and in a terminal's start directory. The permission broker denies on a timeout and with no listener, and `AllowAlways` lasts one session and covers one request shape. A declared agent starts from an argument vector, so no shell reads a manifest. Program pins live in the store, and two routes write them. The keyring namespaces every secret by the profile name. `cargo deny check advisories` answers `advisories ok`. No product code changed on that day: the page recorded what the code did and where the test was.
    **Helper pin 2026-12-06:** `helper.rs` now hashes the helper it wrote on the host, with `sha256sum`, `shasum` or `openssl`, and compares the answer with the bytes it sent. A different digest stops the connection before the process starts, so a helper somebody replaced after the upload does not run. A host with none of the three tools logs that it could not check, a hash command that fails otherwise stops the connection, and a helper from the host's `PATH` has no bytes to pin.
    **Real host 2026-12-06:** `crates/acpilotd/tests/helper_pin_real_ssh.rs` runs the install,
    the digest and the start over a live `sshd`, and `scripts/real-ssh-pin.sh` starts a
    throwaway server on a loopback port with a fresh key. Two cases: the digest a fresh
    `sha256sum` prints on the host matches the bytes the daemon sent, and a file replaced
    before the hash never runs. Both are ignored by default, because a CI runner has no
    server to dial.
    **Fuzz 2026-12-06:** two generative suites throw hostile bytes at the two doors the review named, and both run in `cargo nextest run --workspace`. `crates/acpilot-lsp/tests/wire_fuzz.rs` pushes arbitrary bytes through the `Content-Length` reader. Every case ends in a message, a clean end or a framing error, and no body passes the 64 MiB ceiling. A short body is a truncation rather than a message the parser meets. `crates/acpilotd/src/files.rs` generates paths, and refuses `..`, a root and an absolute path before any join. Every accepted path stays relative and holds only normal components.
    **WSL probe 2026-12-07:** the same generator now drives the path translation in
    `probes/wsl-helper/src/paths.rs`, which the WSL host lifts into `acpilot-host`.
    Seven properties cover a mounted drive's segments, an unmounted drive's error, both
    round trips, arbitrary text and a foreign distro's name, at 512 cases each.
    `cargo xtask probe` runs them on Linux and Windows, and the crate stays outside the
    workspace.
    **Open:** the pin is a comparison rather than a signature, and the hash and the start are two operations. Neither suite is coverage-guided: `proptest` draws from its own generator rather than from a corpus a mutation fuzzer grows.
- [x] **P12-7** Migration story: config/state paths stable from 0.1 (`~/.config/acpilot`, `~/.local/share/acpilot`, one subtree per profile), documented, with a tested upgrade path from a pre-profile layout.
  - **Result (2026-12-05):** `acpilot_profile::adopt` reads the config and data roots and answers what a build from before profiles left there. `acpilot profile adopt` moves it into `default`: `acpilot.db` and its journal become `profile.sqlite`, `sessions/<id>/` and `agents.toml` follow, and `[policy]`, `[hosts]` and `[lsp]` move out of the root `config.toml` into the profile's own. A root `profile.sqlite` is the later database name and wins over `acpilot.db`, and `<data>/transcripts` is the name `v0.2.4` used for the session directory. The database and its journal move as one unit, so a journal never separates from the database it belongs to. The settings file is written to a sibling and renamed, so a failed write leaves the old settings readable. The verb prints every move, and `--dry-run` prints the plan without a write. It never replaces a file that the profile already has, so the root copy stays for a person to compare. A table the profile sets is not work left to do, which makes a second run quiet. `acpilot doctor` prints one line when the old layout is still at the roots, because a report writes nothing. Tests: eight in `acpilot-profile` (a fresh root, the full layout, a second run, a database in both places, a session id in both places, both database names, the `transcripts` name, a root config that does not parse) and one CLI test that runs `--dry-run` and then the verb under `ACPILOT_HOME`. `reference/config.md` now carries the stability promise, the path table and the upgrade table.
- [ ] **P12-8** *(post-v0.1, noted 2026-10-24)* Update notification: say a newer release exists **once per version**, not on every launch — in `acpilot doctor`, the TUI status line, and the desktop menu, with the upgrade command and no auto-download. Deliberately not v0.1: it means a network call at startup, which P12-5's "none by default" outranks. Noted while wiring ADR 0004's launch path, because the client is already the one place that knows which daemon version it is talking to.

---

## Chat phase (P13) — Chats, calls, and screen sharing (post-v1, ≈52 days)

A chat is where a team decides what the agent should do next, so it belongs where the work
does: one **global** chat per profile, and one **project** chat per workspace. A named agent
joins a chat as a member and speaks only when `@`-mentioned. Calls are opt-in,
human-to-human, and the agent never receives call media.

The chat phase (P13) is deliberately after v0.1. The product is designed around one person and one machine;
a chat adds a second person, which means identity, invites, a server to run, and a data
boundary that did not exist before. Shipping a half-answer here would turn a local-first
tool into an accidental social network.

The phase also carries the **formation**: one roster per workspace, where a person's client and
an agent session are the same kind of participant, and a terminal is a pane with one driver and
several viewers. Goals 3 and 4 in `site/src/content/docs/developers/architecture/goal-assessment.md`
land here. The design is `site/src/content/docs/developers/architecture/formation.md`.

What is scoped out on purpose:

- **“Global” is per profile, not per machine.** `work` and `personal` cannot enumerate each
  other's chats, for the same reason their secrets cannot cross. A machine-wide chat would
  be the first feature to leak an identity between profiles.
- **Identity is required.** Every member has an account on the chat server, and every
  message and call has a named author. Self-hosted first; a hosted service is a business
  decision with a data-processing agreement attached, not a default.
- **Text is the durable record; calls are ephemeral.** No recording by default. The daemon
  may signal a call but never relays media, so a packet capture of the chat server is not
  a recording of the room.
- **The agent is a member, not a listener.** It is added by name, answers a mention with a
  turn on its own daemon, streams the reply back as a message, and gets the chat history up
  to that mention bounded by a token budget. It is not in the call, and a chat message is
  not a permission grant.

- [ ] **P13-1 · Chat domain and store** (6d)
  - `Chat { id, scope: Profile | Workspace(WorkspaceId), name, topic, archived_at }`,
    `Member { chat, principal, role }`, `Message { id, chat, author, at, body, edited_at,
    reply_to, mentions }`. A separate chat database per profile
    (`<data>/profiles/<name>/chat.sqlite`), so deleting a session does not delete the
    conversation that produced it and `profile export` can redact chats independently.
  - The global chat is created with the profile; a project chat is created from a
    workspace and carries its id. Moving or renaming a workspace does not reparent a chat;
    deleting a workspace archives its chats and leaves the history readable.
  - Message bodies are stored as sent (markdown, code fences, file references), not
    rendered HTML. A file shared into chat is a workspace-relative reference that the
    receiver's daemon resolves locally; a secret never leaves its machine as an attachment.
  - [decide] D21: one chat database per profile vs. chat tables in the profile database.
    Recommendation: a separate file, because message retention and write volume differ
    from session history and a corrupt session store must not take the chat with it.
- [ ] **P13-2 · Chat server and sync** (9d)
  - `acpilot chat serve`: invite-only accounts, per-chat membership, and a resumable
    WebSocket. Every chat has a monotonic server sequence; a client reconnects with its
    cursor and receives exactly the gap, or a snapshot when the gap is older than
    retention — the same rule as SSE, with the same refusal to pretend to catch up.
  - Message ids are server-assigned; retries de-duplicate on `(client, client_message_id)`
    so a flaky phone cannot post twice. Edits and deletions are new records with a
    reference, never in-place rewrites, so a reader that missed the edit can still see the
    original.
  - Presence, typing and read cursors are **not** stored history: they expire, and a
    reconnecting client gets the current state rather than a replay of every keystroke.
  - [decide] D22: self-hosted process + SQLite (recommended) vs. a hosted service. The
    self-hosted form keeps the trust story the same as the daemon's; a hosted form needs
    an operator, a retention policy, and a story for who can read the database.
- [ ] **P13-3 · Agent participants** (7d)
  - An agent member has a display name (`@rust-helper`), an agent id, and a permission
    policy. Only the chat owner adds or removes one. A message without a mention is never
    sent to it; a mention of a name it does not own is not a silent trigger.
  - A mention opens a normal session (the engine phase's task P2-3, the service phase's task P3-4) whose context is the thread up to the
    mention, streams the reply into the chat as it arrives, and links the transcript to
    the message. Cancelling edits the message to say so rather than leaving a half-reply.
  - Its tool calls go through the permission broker (P2-6) exactly as in a session; the
    chat cannot pre-approve a write, and an approval UI shows the chat and the agent that
    asked. `/mute @name` silences an agent for a thread without removing it.
  - The agent is never a call participant and receives no audio, video, or shared-screen
    frames. A summary of a call is something a human writes, not something the agent
    overhears.
- [ ] **P13-4 · Calls: audio and video** (8d)
  - WebRTC for the web UI and the desktop app. Mesh for calls up to four participants; an
    SFU behind the same interface when a fifth joins, so the UI does not change when the
    topology does. A TURN relay is required for symmetric NATs and is configuration, not
    a cloud account; the chat server issues short-lived credentials.
  - Join/leave, mute, camera on/off, device pickers, bandwidth caps via `setParameters`,
    and a transmitting indicator that the UI cannot hide. Joining is muted and
    camera-off; nothing is transmitted until the person turns it on.
  - No recording, no transcription, no server-side mixing in the first cut. “We can add
    recording later” is only true if the architecture does not require a mixer now, so it
    does not.
- [ ] **P13-5 · Screen sharing** (6d)
  - Web: `getDisplayMedia` with a picker and a persistent indicator; a text profile
    (1080p/5 fps) and a motion profile (720p/30), chosen by what is being shared and
    switchable mid-call.
  - Native: a platform seam for capture — ScreenCaptureKit on macOS, Windows Graphics
    Capture, PipeWire portal on Linux — so the desktop app can share a window without a
    browser. The seam lives under `src/platform/`, per D19; the picker and the indicator
    are UI, not platform code.
  - The sharer can stop from Acpilot's own chrome even when the shared window is covered;
    ending the call or closing the window ends the track. Annotating a shared screen is
    not in this phase.
- [ ] **P13-6 · Clients** (6d)
  - Chat panes in the GUI and the web UI: global chat beside the workspace list, project
    chats in the workspace switcher, unread counts measured from your cursor rather than
    from install. The TUI gets chat as a tab with the session keybindings.
  - Mentions autocomplete members and agents; mentioning an agent shows the policy it will
    run under before the message is sent. A message from an agent is visibly an agent's,
    with a link to the session and the tool calls it made.
- [ ] **P13-7 · Tests and privacy review** (4d)
  - Two clients exchange messages across a disconnect and lose nothing; a retry duplicates
    nothing; an agent replies to a mention and to nothing else; a three-way call connects
    through a TURN relay; closing a shared window ends the track.
  - Profile isolation: a member of `work`'s chat cannot enumerate or join `personal`'s,
    even with a valid token for the same server. No message body reaches logs, crash
    reports, or the OpenAPI document; the audit log records mentions and approvals, not
    text.
  - **DoD:** two teammates and one named agent in a project chat, a three-way call with one
    screen share, a reconnect that neither duplicates nor drops a message, and a call whose
    media never touches the daemon's API.

- [ ] **P13-8 · Presence and follow** (5d)
  - The design in `site/src/content/docs/developers/measurements/presence-follow-2026-11-21.md`,
    served by one daemon: a per-workspace roster in memory, a full snapshot on connect and after
    every change, and `share`, `cursor`, `follow` and `viewport` frames.
  - The roster holds a person's client and an agent session in one shape, so the transcript, the
    terminal list and the status line read one list rather than two. An agent's row is its
    session, and its activity is its last edit or tool call.
  - Ephemeral by construction: nothing is written to the store or the audit log, an expiry
    removes a crashed client after 45 s, the roster caps at 16, and cursor sharing is off until
    a person turns it on for that client. Following is a request the target accepts, not a
    subscription the follower creates.
  - The carrier is an enum, not a socket, so the relay half is additive when P13-2 lands. The
    daemon refuses a presence request that names a remote workspace until then.
  - **DoD:** two windows of one person see each other; a cursor outside the workspace root
    closes the socket; a target that is not sharing receives no follow; revoking sharing ends
    every follow within one frame; a `SIGKILL`ed client leaves the roster in 45 s; the roster
    cap holds; presence writes nothing to disk.
- [ ] **P13-9 · Shared terminals** (7d)
  - A terminal is a pane with one **driver** and N **viewers**. The daemon parses each attached
    terminal into a `vt100` screen, so a viewer that joins late receives the current screen and a
    scrollback tail instead of restarting the program. [decide] D29.
  - A viewer receives frames and sends nothing. The driver grants input, which is a lock rather
    than a merge: one program reads one byte stream. Revocation happens in the daemon, and the
    next keystroke from a revoked viewer is refused by name.
  - An agent's terminal is in the roster and watchable by default. Watching a PTY agent's screen
    is the same feature as watching a colleague's shell, and it is how a `freebuff` session shows
    what it is doing. A human's shell is watchable only after the driver grants it, because a
    screen can hold a secret value.
  - A viewer's disconnect never ends the program, and the program is told the driver's size, not
    a viewer's. Learning the size from the wrong client resizes a build under someone's hands.
  - **DoD:** two clients attach one shell and both watch a build; only the driver's keys reach
    the PTY until a grant; revoking stops input; a late viewer sees the current screen; the
    daemon's per-terminal screen stays inside its bound; killing a viewer leaves the program
    running and its screen intact.

---

## Studio phase (P14) — Studio extensions: API, regex, database, and frontend delivery (post-v1, ≈26 days)

The studio phase's tasks P14-1 and P14-2 are extensions in the mod-shop phase (P4.6) sense, and both are the first real customers of Tier 2
(D18): a panel that speaks HTTP and a panel that runs a regex engine are *code*, not tokens.
Writing them down now is how D18's capability set stops being hypothetical — what they need is
`net.http` (outbound requests, host allowlist, audited with the extension's id) and `compute` (a
pure wasm module with no capability at all). The studio phase's task P14-3 needs `net.socket` (a database connection, host
allowlist, statement timeout) and the same audit trail. The studio phase's task P14-4 needs no runtime at all: it hands out
the frontends the daemon already builds, so it depends on the web phase's task P11-6 and the release phase's task P12-1 instead.

Rules the studio shares:

- **The extension holds the logic; the daemon holds the power.** A send or a grep goes through the
daemon, so it is policy-checked, audited, cancellable, and visible in the session transcript like
any other tool call. An extension that opened its own socket would be a hole in the one promise
the product makes.
- **What the user owns is a file.** Requests and patterns are TOML in the profile (`api/`,
  `regex/`), shareable, diffable, and shippable as an extension pack — not rows in a database the
  user cannot read.
- **One data path, three surfaces.** The TUI gets list + result; the GUI and web get the rich view;
  both read the same route, so the second implementation is a renderer and not a second product.
- **Every action is a tool an agent can call.** A panel a person can drive and an agent cannot is a
  feature that only works when someone is watching. Each action is exposed on the broker as
  `<extension>.<action>` with its target in the permission subject (P14-5), which is what lets one
  prompt cross all four: import the spec, call the endpoint, assert the row.

- [ ] **P14-1 · API workbench** (~9d)
  - Import OpenAPI 3.0/3.1 and Swagger 2.0 from a file or a URL (fetched through the daemon), with
    `$ref` resolution, several specs per profile, and a stable operation id so a saved request
    survives a spec that renames its path.
  - **DoD accepts no substitute: the first spec it must import is the daemon's own
    `/v1/openapi.json`.** That makes Acpilot a client of its own API — two calls from the panel
    (`/v1/agents`, `/v1/permissions`) with a profile token, both in the audit log with the
    extension's id — and every wire change becomes a regression test for the panel as a side effect.
  - Request builder from an operation: path/query/header/cookie parameters, JSON/form/multipart
    bodies generated from the schema, examples, and required-field validation *before* the send
    rather than a 400 explaining it afterwards.
  - Environments as TOML with `keyring:` refs for secrets and per-environment overrides; the value
    never round-trips to the UI (only `credential_ref`), which is the same rule the model providers
    already follow. `.env` import, but never `.env` auto-read.
  - Auth: none / bearer / basic / API-key / OAuth2 client-credentials with a token cache the daemon
    holds. A refresh token in a panel's memory is a secret in a screenshot.
  - Sending: policy per host — the spec's servers are the allowlist, everything else is denied
    until a rule says so — with time and size caps, redirects off unless configured, and the
    response streamed so a 40 MB body does not arrive as one allocation.
  - Response: status, timing, size, JSON tree with copy-json-path, headers, raw; save as example;
    diff two responses on the same surface as agent edits, because "what changed between these
    two deploys" is the question people actually have.
  - Collections: request chaining (a value from response *n* into request *n+1*), and an
    agent-visible tool so an agent can *ask* for a request to be run instead of being handed the
    token — the same broker decision as a write, with the same audit row.
  - Authoring aids: validate and lint a spec (dangling `$ref`, undocumented 4xx, unused schemas),
    and a breaking-change diff between two versions of the same document.

- [ ] **P14-2 · Regex lab** (~5d)
  - Live pattern editing over a test corpus: match highlighting, capture groups (named and indexed)
    with their spans, and a replacement preview with `$1`/`${name}` expansion.
  - Flavors behind one `Engine` trait, each a wasm build: Rust `regex` (linear time, no
    backreferences or lookaround — the panel says so instead of failing mysteriously), PCRE2,
    JavaScript, Go RE2. The flavor is chosen per pattern, not per profile, because comparing them
    is the point.
  - Explanation: the parsed AST as an indented tree with the sub-pattern that produced each node.
    The payoff is teaching, and it is what regex101 is actually used for.
  - Test corpus with per-match expectations, saved beside the pattern so a pattern is a small
    regression suite; run over workspace files through the daemon's grep path (the one the editor phase (P6) and the language intelligence phase (P7) use),
    capped and cancellable.
  - Benchmark: matches/µs over the corpus, and a catastrophic-backtracking warning **only** for the
    flavors where it exists — warning on Rust's linear-time engine would be a lie.
  - Share: a pattern is a TOML file; a pack of curated patterns is an extension, which is also how
    the agent prompt library and the snippet set get reusable, tested regexes.
  - **DoD:** a pattern with named groups, three cases and a replacement round-trips through a file,
    renders in the TUI and the GUI from the same data, and names the failing case by line.

- [ ] **P14-3 · Database workbench** (~8d)
  - Drivers: SQLite (already `rusqlite`, bundled) and PostgreSQL first, behind one narrow trait
    (`connect`, `describe`, `query`, `execute`, `explain`), so MySQL and MSSQL arrive as a driver
    rather than as a fork of the panel.
  - Read: a schema browser — tables, columns with types and nullability, indexes, foreign keys, row
    counts marked as estimates — a query editor completed from that schema, `EXPLAIN` output, and a
    result grid that pages server-side instead of materialising two million rows into the window.
  - Write: an edit is a generated `UPDATE … WHERE <primary key>` shown **before** it runs and applied
    in a transaction the user commits. A table with no primary key is read-only and says why.
    `UPDATE`/`DELETE` without a `WHERE`, `DROP` and `TRUNCATE` are denied by default and need an
    explicit approval, because "the agent tidied the database" is not a recoverable sentence.
  - Secrets: a connection is `dsn = "keyring:acpilot/work/staging-db"` in `db.toml`, never a password
    in a file the window reads. Read-only is a per-connection flag, not a promise.
  - AI support that keeps the rule above: the agent sees the *schema* — tables, columns, keys, a row
    count estimate — and never the DSN. It proposes SQL, the panel shows the statement and the rows
    it would touch, and running it is `db.execute` through the broker with the same audit row a
    terminal command gets.
  - Agent tools: `db.schema` (a bounded description), `db.query` (read, row- and time-capped),
    `db.execute` (permissioned), and `db.assert` (a query plus the rows expected) — the "is it
    responding properly" check a script or a turn can gate on.
  - Migrations: show what the repository's migration directory would apply, in order, and what it
    would skip; applying is the same approval an agent gets, never a button that runs on open.
  - **DoD:** an agent creates a table, inserts a row, reads it back and asserts it through the four
    tools; a `DELETE` with no `WHERE` is refused by name, and the refusal names the rule that did it.

- [ ] **P14-4 · Frontend delivery over the daemon** (~2d)
  - The daemon already serves the SPA it embeds (P11-6). This turns that into a *distribution
    channel*: a versioned index of the frontends this daemon can hand out — the web bundle it
    carries, plus the CLI/TUI/GUI artifacts `cargo-dist` produced (P12-1) from the directory the
    operator points at — each with its `sha256` and the release it came from.
  - Why it is the daemon and not a CDN: it is the one thing a remote, WSL or SSH box already
    trusts and already holds a token for, so "open a browser at `http://host:7654/app`" beats
    "install Node, clone, build". It also removes API/client skew by construction — a client served
    by this daemon matches this daemon's document, which is the failure mode a pinned release page
    cannot fix.
  - `GET /v1/frontends` → `[{id: "web", version, sha256, size, url}, …]`, and
    `GET /v1/frontends/{id}/{version}` streams the artifact with `ETag` and range support. Both
    behind the same token as every other route: an unauthenticated scan should learn nothing, not
    even what exists.
  - **Off by default**, because serving executables over HTTP is a supply-chain surface:
    `serve.frontends = ["web"]` (or `["web", "binaries"]`), never auto-installed by a client, and
    the client verifies against the checksum it has — refusing a mismatch by name — rather than
    trusting the response.
  - The web bundle is served from the binary (the `rust-embed` from the web phase's P11-6), so the air-gapped case needs
    no release disk at all; binaries come from the release directory, because embedding five
    installers in the daemon is bytes nobody asked for.
  - **DoD:** on a host with no outbound network, a browser pointed at `http://<host>:<port>/app`
    loads the SPA that talks to that daemon, and `acpilot web install --from <url>` fetches and
    verifies the same bundle; a tampered artifact is refused by name, and an unauthenticated
    request to either route is a 401 that names no frontend.

- [ ] **P14-5 · The studio tool contract** (~2d) — the agent-facing half of the studio phase's tasks P14-1…P14-4
  - Naming: `<extension>.<action>` (`api.import`, `api.request`, `db.query`, `db.assert`,
    `regex.test`), one description format, and one JSON schema per tool generated from the
    extension's own types rather than hand-written a second time.
  - One permission subject: the broker sees `kind = extension`, the tool name, and the **target** —
    host for `api.request`, DSN name for `db.execute`, workspace path for `regex.grep` — so a rule
    can allow reads on staging and deny them on production by name.
  - One audit row per call carrying the extension id, the tool, the target and the deciding rule,
    in the same table the service phase's task P3-7 builds for everything else.
  - Tools appear in `GET /v1/tools` and in the session's capabilities, so an agent discovers them
    the way it discovers files and terminals; a tool whose extension the profile has not activated
    does not exist, which is what keeps activation meaningful.
  - The sentence the whole phase exists for: *"add a `POST /widgets` endpoint per the spec,
    implement it, and check the widgets table round-trips"* — the agent imports the spec with
    `api.import`, edits the code, calls the endpoint with `api.request`, and asserts the row with
    `db.assert`. Without this item that sentence is four features that do not know about each other.
  - **DoD:** that prompt, on a fixture workspace, with five tool calls in the audit log, the code
    edit and the row write both approved by a human, and the assertion passing because the row is
    really there.

- **Blocked on:** D18 (Tier 2 capabilities and the resource budget) and the `wasmtime` runtime ADR
  0003 defers, for the studio phase's tasks P14-1, P14-2 and P14-4. If D18 lands as "no runtime in v0.1", those ship as
  first-party panels behind a feature flag instead — a named fallback, not a shrug — and the two
  capability names above are still what the runtime has to answer for when it does arrive. The studio phase's task P14-5 is
  blocked on nothing: it is what turns the panels into something a prompt can drive.

---

## Forge phase (P15) — GitHub, GitLab and Bitbucket (post-v1, ≈18 days)

Pull requests, review comments, checks and project boards live where the code is hosted, and an
editor that cannot show them makes people leave it four times an hour — which is the one thing a
session-oriented workbench is supposed to stop. This phase puts them beside the session that is
changing the branch.

**It is a built-in crate, not an extension pack.** ADR 0003 made extensions data: a manifest, a
theme, a preset, nothing executed at install. A forge integration is network code holding a
token, so it cannot be a pack without repealing that rule for the most privileged thing in the
product. The seam is a `Forge` trait in a new `acpilot-forge` crate, compiled in; a third-party
forge is a crate that implements it, and a downloadable integration is the studio phase's (P14)
sandboxed tier once that runtime exists. Naming that now keeps "plugin" from quietly meaning two
security models.

**One surface, three clients.** Each forge normalises into the same small types — `PullRequest`,
`Review`, `Check`, `Issue`, `Pipeline` — because that is what a pane draws. What normalisation
cannot express (GitHub's merge queue, GitLab's merge trains, Bitbucket's task lists) is not
dropped: a raw view shows the forge's own JSON, and the parity below says which column a feature
is in rather than pretending all three are the same API.

| Surface | GitHub | GitLab | Bitbucket Cloud |
| --- | --- | --- | --- |
| Pull/merge requests, diff, comments | yes | yes | yes |
| Checks / pipelines and job logs | Checks API | Pipelines | Pipelines |
| Issues | yes | yes | yes |
| Project boards | Projects v2 (GraphQL only) | Boards | no |
| Submit a review | yes | yes | yes |
| Merge queue / merge trains | yes | yes | no (raw only) |
| Code search | yes | yes | limited |

**Hosts, not just `api.github.com`.** A host is `{ kind, base_url, profile }`, so GitHub
Enterprise, self-managed GitLab and Bitbucket Data Center are the same three clients pointed
somewhere else. The first enterprise user would otherwise find the feature hard-coded to a URL.

**Auth is the profile's.** The token lives in the keyring under the profile's namespace, the same
store the models phase's P4-5 uses for provider keys — never in `config.toml`, never in the
workspace, never in a log line. Read scopes by default, write scopes opt-in per host, because a
pane that can comment is a pane that can comment on the wrong repository. OAuth device flow is a
later addition (D5's pattern for LAN tokens): a personal access token is what a self-hosted
instance can actually issue today, and it is the same storage either way.

**Rate limits shape the polling, not a fixed timer.** GitHub allows 5,000 requests an hour and
charges GraphQL by points, GitLab 2,000 a minute, Bitbucket 1,000 an hour. So: a per-host token
bucket, conditional requests (`If-None-Match` against the `etag` the forge returns — the same
culture as the service phase's P3-5), a poll interval computed from the remaining budget instead
of a guessed 30 s, and GraphQL on GitHub for pull lists because one query costs a point where
thirty PRs cost thirty requests. When the budget is spent the pane says so; a feature that fails
silently when throttled teaches people it is broken.

**No webhooks.** A local daemon has no address to receive one, and hosting a relay is a service —
which is exactly what P12-5's "no telemetry by default" and this repository's "no accounts" line
exist to avoid. Refresh is on window focus, on `git fetch` of the session's branch, and on a timer
that backs off when the pane is hidden.

**Cached, never authoritative.** Pull requests, checks and comments land in the SQLite database
(P3-7) keyed by host, repository and number with the forge's `etag` and `fetched_at`, so a pane
opens instantly, works on a train, and is replaced wholesale by the next successful fetch.

**Untrusted input, explicitly.** A forge's markdown is sanitised and remote images are not loaded
by default; links open in the browser rather than being fetched by the daemon; a diff is text and
never a hook to run. The token is attached only to the configured `base_url`, and every redirect
or `next` link is re-checked against it — a bearer token sent to the wrong host is the entire
failure mode of this phase. Write actions (comment, approve, request changes, merge, close) are
`kind = forge` permission requests with the target in the detail, so they go through the broker
and the audit table like every other irreversible thing, and the confirmation names the forge and
the repository, not just "merge".

- [ ] **P15-1** `acpilot-forge`: the `Forge` trait, the normalised types, one pagination loop, and
  the mapping from 401/403/404/429 to the API's error envelope (a throttled forge is `502`
  `host_unavailable`, not a `500`).
- [ ] **P15-2** Hosts and secrets: `[[forge]]` in `config.toml` (`kind`, `base_url`, `profile`),
  token in the keyring, and `acpilot forge test <host>` reporting the scopes the token actually has
  — asked, not assumed.
- [ ] **P15-3** GitHub: pull requests, checks, reviews, issues, Projects v2 over GraphQL, code
  search, releases.
- [ ] **P15-4** GitLab: merge requests, pipelines with job logs, approvals, issues, boards.
- [ ] **P15-5** Bitbucket: pull requests, pipelines, issues, workspace projects.
- [ ] **P15-6** Cache, rate limiter and conditional requests, with the throttled and offline states
  as first-class UI states rather than an error toast.
- [ ] **P15-7** Daemon routes: `GET /v1/forges`, `GET /v1/forges/{host}/repos/{repo}/pulls`,
  `.../pulls/{number}`, `.../pulls/{number}/checks`, `.../issues`; writes as `POST` behind the
  broker. The API is the only path, so the CLI gets `acpilot pr ls` for free and no UI grows its
  own HTTP client.
- [ ] **P15-8** UI: a pull-request pane for the session (branch → open PR), checks, diff and
  comments; an issue/board view; a pipeline log view capped and streamed, not downloaded.
- [ ] **P15-9** Write actions with confirmation and an audit row: comment, approve, request
  changes, merge, close, create issue.
- [ ] **P15-10** Fixtures: recorded JSON per forge under `tests/fixtures/forge/`, a mock server for
  the routes we call, no network in CI, and a live tier behind `ACPILOT_FORGE_LIVE=1` like the
  design phase's probes — the same shape, because the risk is the same.
- [ ] **P15-11** Docs: one page per forge naming the token scopes it needs and what is not
  supported, plus the parity table above kept honest as the APIs move.
  - **DoD:** from a session on a branch with an open pull request, the pane shows the PR, its
    checks and the review comments without a browser; approving from the pane appears on the
    forge; the failing pipeline's log is readable in place; with the token deleted the pane says
    "no token for this host" instead of showing an empty list; and with the network down the
    cached PR still opens.

- **Blocked on:** the service phase's SQLite (P3-7) for the cache, the profiles phase's secrets
  (P4-5) for the token, and the version-control phase (P6.5) for turning a session's branch into a
  pull request without asking the user which repository they meant.

---

## Project identity phase (P18) — an agent and a login that belong to a project (post-v1, ≈20 days)

v0.1 is one person, one profile and one agent per context. A project that carries its own
agent choice and its own login is a second axis, and it changes the config cascade that every
`explain` path reads. That is why it is its own phase and not a P4 ticket: P4 shipped, and a
ticket added to a closed phase misreports the phase's state.

The goal is concrete. A work repository uses the work Devin login and a personal repository
uses the personal one. A folder of repositories sets that once for everything under it. No
secret is ever written into the repository, because a repository is cloned and shared.

The design is `site/src/content/docs/developers/architecture/project-identity.md`. Sharing the
agent itself is P18-5 and P18-6, and the design is
`site/src/content/docs/developers/architecture/agent-hangar.md`.

- [ ] **P18-1 · Workspace agent binding** (2d)
  - `.acpilot/config.toml` gains an `[agents]` table: `default`, `login`, `allow`, `deny`. Every
    value is a name. No key, no token, no `env` map, and no agent definition, because `agents.toml`
    v1 is the only place an agent is declared and its schema is frozen (D6).
  - One new layer in the cascade, between `ACPILOT_*` and the profile default. A layer that names
    something it cannot resolve is a refusal that names both files, never a fallback. Guessing
    here means a work repository running on a personal login.
  - A cloned repository supplies this file, so it is untrusted input: the first read asks whether
    to trust the directory, a declined project applies no binding, and a binding may only name an
    agent the profile already declares. It cannot change `policy.toml`.
  - **DoD:** a project naming a declared agent uses it; a project naming an undeclared one is
    refused with both paths; a declined trust prompt applies nothing; a `deny` that excludes the
    `default` is refused; a project file containing a literal secret value is refused by line.
- [ ] **P18-2 · Project key and project login** (4d)
  - The keyring gains a project namespace. A project key is the normalised origin URL when the
    repository has one, else the canonical workspace root; a parent folder may hold a **group
    key**, and the nearest group wins. The key is recorded in `<data>/index.sqlite`, so a client
    looks it up rather than computing it. [decide] D27.
  - `acpilot project login <agent>` writes the value to the keyring and records the name in the
    project marker. `acpilot project logout` removes the keyring entry and leaves the name, so the
    next launch says `login needed` rather than choosing a different one.
  - The keyring entry name is derived from the project key, never supplied by the repository, so
    one project cannot name another's entry. A keyring the platform does not have is an error that
    names the platform, not a silent fall back to a file.
  - **DoD:** two clones of one repository share a login after one prompt; a folder-level login
    covers every repository under it; a workspace outside the group does not see it; a login for
    project A cannot be resolved from project B even with the same name; moving the clone keeps
    the login; no secret appears in any file under the repository after any command.
- [ ] **P18-3 · Explain, refuse, and say which login** (2d)
  - `acpilot config explain agents.default` names the layer, the file and the project key that won,
    and the settings origin tracking already carries the layer, so this is a new row and not a new
    mechanism.
  - A credential the provider rejects becomes `login needed for <project>`, not `agent_failed`. The
    retry path names the command that fixes it, and the status line shows the project key and the
    agent's source, so "which login is this using" has an answer on screen.
  - **DoD:** an explain names the new layer for every one of its keys; an expired login produces the
    named error and the command; no message prints a secret or a keyring value.
- [ ] **P18-4 · API and CLI** (2d)
  - Routes for the binding, the project key and a login write, and CLI verbs that are typed calls to
    them. A response carries a login's *name* and never its value; a write accepts a value and
    returns nothing that echoes it.
  - The binding is part of the workspace row a client already reads, so no UI invents a second
    lookup and the TUI, the desktop app and the browser agree about which agent a project prefers.
    The v1 route list does not move: these are additions, and the API page's `Planned` table tracks
    them until they are served.
  - **DoD:** a script sets a login, reads the binding, and runs a session with it; a read never
    returns a secret; the web, TUI and GUI show the same default agent for the same workspace.
- [ ] **P18-5 · Session owner: bring your own agent, or pool one** (3d)
  - A session gains `owner` and `mode: byo | pooled`. `byo` is the default and means each
    participant runs their own agent for their own turns, with no credential crossing. `pooled` is
    one process with several viewers, and the owner prompts and answers permissions unless policy
    names another person.
  - A `pooled` session states in its header who pays and who approves, before anyone types. A
    viewer cannot answer a permission because a chat message is not a grant.
  - Changing `owner` mid-session is refused: a retried turn after the change would run under a
    different credential than the one that started it, and the transcript would not say which.
  - **DoD:** two participants hold one `byo` session each and no credential, transcript or pending
    list crosses; a `pooled` session admits a viewer who sees the transcript and answers nothing; an
    ownership change is refused with the reason; the header names the owner for both modes.
- [ ] **P18-6 · The agent hangar: export and import a bundle** (3d)
  - A bundle is a directory or a `.tar.zst`: `manifest.json` (`schema_version`, sender, signature,
    file digests), one unmodified v1 `[[agents]]` entry, the recipe it was promoted from, and its
    skills. No new manifest field, because `agents-v1` is frozen.
  - No secret, ever: every `env` value is a `keyring:` reference name, an export refuses an entry
    that holds a literal value, and an import refuses to run one. A bundle describes an agent; it
    does not lend a credential.
  - Import is a review. It shows a field-by-field diff against the profile's own entries, imports
    `untrusted`, and stays unstartable until a person pins the program's digest with the route that
    already records agent pins. A signature proves the file arrived intact; the pin is what makes
    it safe to run.
  - **DoD:** an agent exported from one profile imports into another with a diff; no keyring value
    is present in the bundle; the imported agent refuses to start until pinned; a bundle edited to
    change `command` fails the pin and names the field; a bundle with a mismatched digest is
    refused by file name.
- [ ] **P18-7 · Rename the model lab to the agent hangar** (2d)
  - A hangar is where an airframe is kept, fitted out and handed to another pilot. A lab is where
    something is tested. The rest of the manual already says ground school, flight deck and flight
    plan, so this is the one word that arrived from elsewhere.
  - What moves: the menu rows, the page title, the status-line text, `crates/acpilot-tui/src/lab.rs`,
    the `Ctrl-K M` label, `site/src/content/docs/flight-test/`, the palette row in `acpilot-demo`,
    and the prose in README and `TODO.md`. What does not move: any route path, because the v1 API is
    frozen, and `schema_version`, because the manifest schema is frozen too.
  - **DoD:** no user-visible string says "model lab"; the TUI and the palette say agent hangar; the
    docs page is renamed with a redirect; every route and schema is byte-identical; the TUI test
    that asserts the page title names the hangar.
- [ ] **P18-8 · Tests** (2d)
  - Precedence is tested as a table, because the new layer is the one that can run the wrong
    identity: flag, env, project, profile, global, built-in, each winning alone and each refusing a
    name it cannot resolve.
  - The trust prompt and the keyring namespace get their own suites, since both are security
    properties rather than features: a declined project applies nothing, and a project key cannot
    reach a sibling's entry.
  - **DoD:** the table passes for all six layers; a project cannot resolve a sibling's login; the
    export/import round trip runs an agent under the recipient's own login and never the sender's.

---

## Resilient transport phase (P19) — a loaded host is not a dead one (post-v1, ≈22 days)

A WSL host under `cargo build` is not disconnected. It is busy. VS Code treats the stall as a
fatal disconnect and reloads the window, which throws the workspace away. Issue #405 is the
report; the design is `site/src/content/docs/developers/architecture/resilient-transport.md`.

Three properties already hold, and the phase builds on them rather than replacing them: a client owns its buffer and edits optimistically, a session stream replays from its transcript and answers an un-replayable id with `resync`, and a terminal attach replays a tail before it follows. What is missing is a way to tell a stall from an exit, and a place to put edits made during one.

Part of this landed on 2026-12-08 as a fix rather than under a ticket: the helper answers a `ping`, the host row carries a four-state `transport`, a stalled retry is probed in one second instead of waited on for twenty, a late answer to a timed-out call is skipped by id instead of being read as the next call's, and a remote terminal's output queue is bounded. Each ticket below records its own share in a `Started:` line.

- [ ] **P19-1 · Framed transport with priority lanes** (4d)
  - Replace JSON lines between `acpilotd` and `acpilotd-helper` with a length-prefixed frame that
    carries a lane, a sequence and a kind. Lane 0 is control (ping, pong, cancel, buffer dirty,
    permission answer), lane 1 is RPC and buffer sync, lane 2 is bulk (PTY output, search, large
    reads). Lane 0 has a reserved ring that lane 2 cannot consume, so a heartbeat is a fact about
    the transport rather than about a build. [decide] D30.
  - Bounded channels per stream. Lane 2 drops its oldest frame and sets `skipped_bytes`; lanes 0
    and 1 apply pressure instead of dropping. A build must not be able to OOM the daemon through a
    slow consumer.
  - The handshake carries a protocol number. An unknown number is refused by name and the daemon
    re-uploads the helper; a host that cannot be re-uploaded keeps the lines protocol, and the
    fallback is reported rather than silent. Both ends ship together, and this is the one change
    that can strand a running remote host.
  - **DoD:** a lane-0 ping answers while a lane-2 flood is in progress; a stalled consumer produces
    `skipped_bytes` and no unbounded growth; an old helper is refused by protocol number and
    replaced; every existing helper operation (file, PTY, LSP) round-trips on the new frame.
  - **Open (2026-12-08):** not started, and the argument for it is weaker than issue #405 assumes.
    The daemon opens **one helper per terminal** (`crates/acpilotd/src/pty_remote.rs`), so a build
    log never queues behind a control message on the shape that matters. Framing is still the right
    answer for one connection carrying everything, and D30 still decides it. What landed instead was
    the liveness probe below, which answers the same question for the shared per-host connection
    without a protocol break.
- [x] **P19-2 · Four-state transport health, as data** (3d)
  - `connected`, `degraded`, `disconnected`, `reconciling`, decided by the daemon and exposed on the
    host and session rows, so every client renders one badge from one fact. 3 s without a lane-0
    pong is `degraded`; EOF, a child exit or a user abort is `disconnected`.
  - `degraded` keeps local edits flowing, pauses background work (indexing, prefetch, speculative
    LSP), and closes nothing: not a buffer, not a terminal, not a session. A client that computes
    its own timeout produces a second opinion, and the two disagree exactly when it matters.
  - **DoD:** stopping the helper's process group flips the state to `degraded` within 3 s and back
    to `connected` on `CONT`; the UI accepts keys throughout; no buffer, pane or session is closed;
    the thresholds are named in a measurement note rather than in three clients.
  - **Started 2026-12-08:** `HostSummary.transport` carries `connected`, `degraded`,
    `disconnected` or `reconciling`, overlaid at read time from `Connections::transport` so a stored
    row cannot be stale. The helper answers `ping` (`METHODS` now has 18 names). A call that times
    out leaves the connection in place and marks the host `degraded`; the next call probes it with
    `PROBE_TIMEOUT` (1 s) before spending the twenty-second budget, and a pong returns the host to
    `connected`. A reply to an earlier request is skipped by id, so a timed-out call's late answer
    is not read as the next call's. A dead pipe is `disconnected` and the next call dials again
    through `reconciling`. Tests: `helper::tests::a_stalled_helper_is_degraded_and_a_dead_one_is_disconnected`
    drives two real `sh` stand-ins, and `wire_contract.rs` pins the four wire spellings.
  - **Heartbeat 2026-12-15:** the daemon pings every live helper every 500 ms while
    nothing else calls it. A ping that goes unanswered for the one-second probe ceiling marks
    the host `degraded`, and a pong returns it to `connected`. The monitor skips a tick while a
    call holds the connection, so it never delays a request. Test:
    `helper::tests::the_heartbeat_names_a_silent_helper_degraded_and_recovers_on_a_pong`
    covers a silent stand-in on every host, and `crates/acpilotd/tests/helper_heartbeat.rs`
    covers `SIGSTOP`/`SIGCONT` on Unix. `measurements/transport-heartbeat.md` holds the
    numbers.
  - **Result:** the four states are data on `HostSummary.transport`, overlaid from the live
    connection at read time. The daemon names a stalled host two ways: the heartbeat for an idle
    host, measured at 1.5 s to `degraded` and 0.5 s back to `connected` on `CONT`, and the
    twenty-second call budget for a call in flight, measured at 20.000 s with 3.8 ms to recover.
    The one-second probe guards the next call after a stall.
  - **Open:** the 45 s `disconnected` threshold is not implemented, and a stopped helper stays
    `degraded` until a call finds the pipe ended. The heartbeat skips while a call holds the
    connection, so a call in flight still detects a stall at its own budget. `reconciling` is
    momentary rather than a period a person can see.
- [ ] **P19-3 · Edit outbox and buffer reconciliation** (4d)
  - Each open buffer carries `base_hash` and a local revision. While degraded, edits queue in a
    bounded outbox. On reconcile, an unchanged `base_hash` flushes the queue in order. A changed one
    shows an inline diff against the file's `etag` and never overwrites disk.
  - The outbox is mirrored in daemon state so a second window can see that edits are queued, and the
    queue is reported as unsent when a daemon restart loses it. A reconnect is a replay of the
    missed sequence, then a flush, then connected.
  - **Started 2026-12-09:** the daemon half is in. `POST /v1/files/outbox` parks a buffer with its
    `base_etag`. `GET /v1/files/outbox` lets a second window see the queue. `POST /v1/files/outbox/flush`
    compares each file against that base and writes only an unchanged one. `DELETE /v1/files/outbox`
    discards. A later save of one buffer replaces the earlier text and keeps the first base, so three
    saves land as one write. The queue is bounded at 64 buffers and 4 MiB, and it refuses an edit
    rather than evicting one. It is kept in `<data>/outbox.json`, and a restart lists what it inherited
    as `unsent`. Tests: six in `crates/acpilotd/tests/outbox.rs` cover the flush, the conflict, the
    replace, the restart, the bound and a path that escapes.
  - **Clients 2026-12-10:** the TUI and the web editor both hand a refused save to the outbox instead
    of dropping it. The TUI writes with `queue_edit` when `PUT /v1/files` fails, and flushes the queue
    on the first `GET /v1/hosts` answer that is `connected` after one that was not. The page queues
    from `save()`'s failure path and flushes when the palette stream reopens. A conflict is carried to
    the status line or the page's note by path, never smoothed over.
  - **Buffers 2026-12-10:** a queued edit now names the buffer it came from. `OutboxEditRequest`
    carries an optional `buffer` that `OutboxEntry` echoes, so two windows that open one file keep
    two entries instead of the second replacing the first. A flush writes the first and answers the
    other as a conflict with both texts, and the second stays queued for a person. The TUI names
    `tui-<pid>` and the page names a per-tab id kept in `sessionStorage`. The clients also retry a
    flush while the daemon holds a writable buffer: every 10 s in the TUI, and on a timer in the
    page from an `acpilot:held` event. Tests: `two_windows_on_one_file_keep_both_texts` and
    `a_second_save_of_one_buffer_leaves_the_other_window_queued` in `crates/acpilotd/tests/outbox.rs`,
    the `OutboxRetry` pair in `acpilot-tui`, and the timer test in `web/src/App.test.ts`.
  - **Conflict card 2026-12-10:** a conflict is a diff rather than a sentence. The TUI draws a card
    with the disk's text against the held text and `Enter`, `t` and `d` as the answers. The page
    opens the tab in its diff mode, with the same three actions. Both read
    `DELETE /v1/files/outbox?path=`, which is the discard the ticket asks for beside a conflict.
    A card only ever shows this window's own buffer: another window's conflict is its own question.
    Tests: five in `acpilot-tui` (`a_held_conflict_draws_both_texts_as_a_diff` and the four keys)
    and three in `web/src/Editor.test.ts`.
  - **Merge 2026-12-10:** the card offers both changes as one text. A refused save now travels with
    the text it was typed over (`OutboxEditRequest.base_text`), the daemon keeps it, and a conflict
    answers `merged` when `acpilot_core::merge::clean` can combine the two sides. That function
    refuses a line both sides changed, and an insertion strictly inside a block the other side
    replaced. `m` writes the merge in the TUI and **Merge** writes it in the page. Tests: nine in
    `acpilot-core` (`merge::tests`), two in `crates/acpilotd/tests/outbox.rs`, one in `acpilot-tui`
    for `m`, one for the footer, and two in `web/src/Editor.test.ts`.
  - **Open:** the merge has no preview: the key writes it and the pane shows the result. The reconnect
    does not replay the missed event sequence before the flush. The desktop app has no editor, so it
    has nothing to queue.
    The permission clause is untouched: that answer is already idempotent by id on its own route.
  - **DoD:** typing during a 10 s freeze loses nothing and flushes on resume; an external edit during
    the freeze produces a diff and no overwrite; a daemon restart reports the outbox as unsent rather
    than replaying it silently; a permission answer is retried with the same id and applied once.
- [x] **P19-4 · PTY coalescing and cancellation** (2d)
  - Coalesce terminal output into 16–30 ms frames, or keep a fixed tail with a skipped-byte marker,
    so a verbose build costs bounded memory and a bounded frame rate. Debounce LSP document sync and
    cancel an in-flight completion or hover when the cursor moves.
  - **DoD:** a program that writes 100 MB produces a bounded queue and a readable tail; a completion
    request is cancelled when the cursor moves; typing latency during a flood stays inside the
    editor's budget.
  - **Started 2026-12-08:** the daemon-side queue between a remote helper's reader and the screen
    pump is bounded at 1 MiB, drops whole oldest chunks, and counts every dropped byte
    (`pty_remote::ScreenQueue`). A chunk bigger than the budget is kept, because dropping the one
    frame a caller is about to consume saves nothing. `RemotePty` reports what a pane cost and logs
    it once when the terminal ends. Tests: two in `pty_remote::tests` (the bound holds and every
    byte is queued or counted; an oversized read survives and a closed queue ends the reader).
  - **Result 2026-12-15:** the daemon pump and the helper both use a bounded coalescing queue.
    The daemon draws at most one frame per 20 ms and at most 64 KiB per frame. The helper publishes
    at most one `pty.data` notification per 20 ms and adds its dropped count to the notification.
    Each queue holds 1 MiB, drops the oldest whole chunks, and counts every dropped byte. The
    daemon adds the remote reader's count to the pump's count. A `frame` notice now carries an
    optional `skipped` field, so a pane can read the dropped count without a new notice variant.
    Tests: five in `terminal_output::tests`; one in `terminals::tests` for the published skipped
    count; two in the helper's `coalesce::tests`; `crates/acpilotd/tests/terminal_coalescing.rs`
    drives a real 100 MB flood and asserts a readable `TAIL-READY` tail, a non-zero skipped count,
    and fewer than 1,200 frames. `measurements/terminal-coalescing.md` records 35 frames,
    104,364,096 skipped bytes, and 0.450 ms maximum typing-write latency in 0.624 s. The LSP
    client sends `$/cancelRequest` when a request spends its deadline (`client::tests`), and a
    session skips an unchanged `didChange` (`session::tests`). A new `POST /v1/files/hover` and
    `POST /v1/files/completion` pair asks the server at the caret. A new request for the same
    document cancels the request in flight for that document, and the daemon sends
    `$/cancelRequest` to the server. Tests: two in `client::tests` for cancellation before and
    during a request, two in `session::tests` for the hover and completion answers, and three in
    `lsp::tests` for the slot table and a moved cursor cancelling an in-flight hover or
    completion.
  - **Open:** the TUI has no hover or completion popup yet, so it sends neither request. The LSP
    document sync skips unchanged text, but it has no timer debounce because the daemon sends the
    buffer with each request rather than over a push channel. The pane does not draw the skipped
    count yet. The agent-terminal path still feeds one chunk at a time. A remote terminal holds up
    to 2 MiB across its two queues.
- [x] **P19-5 · Resumable terminal attach** (3d)
  - The attach takes a cursor: the last sequence and the byte offset the client has drawn. The daemon
    answers from its screen model, so a reconnect mid-build shows the current screen and the
    scrollback the program produced while the socket was down, and follows from there.
  - Blocked on P13-9's screen model, because one program cannot be parsed twice for two answers. If
    P13-9 slips, this ticket lands after it rather than growing a second parser.
  - **DoD:** dropping the socket during a build and reattaching shows the correct screen and loses no
    output; a second viewer reuses the same model; the attach names the sequence it resumed from.
  - **Result:** the attach takes `?since=`, the last sequence the pane drew. The daemon numbers every
    chunk of output and keeps the tail of them (1 MiB or 1024 chunks) beside the one screen it already
    had, so a reconnect is answered with the chunks it missed rather than with the screen. The first
    notice is `attached { seq, replay_bytes }`, where `seq` is the last sequence the replay accounts
    for. Each live frame is announced by `frame { seq, cols, rows }` before its bytes. A cursor the
    history no longer reaches, a resize since the pane left, or no cursor gets the screen, and `seq`
    is then the newest chunk that screen covers. A `since` that is not a number is `400`. The byte
    offset the ticket also names collapses into the sequence: one sequence is one chunk, and one chunk
    is one frame. Tests: `crates/acpilotd/tests/terminal_resume.rs` drives the daemon's frames through
    `acpilot_widgets`' `AttachRelay` and asserts no gap and no duplicate; one test in `acpilot-client`
    covers the resume URL, and another the `frame` notice it reads back.
  - **Open:** no client resumes yet. The page reattaches without a cursor, which the daemon answers
    with the screen, and the TUI does not reattach at all. The history is per terminal and bounded, so
    a dozen panes cost a dozen megabytes at worst; no measurement of that is recorded yet (P19-8).
- [ ] **P19-6 · Chaos suite** (3d)
  - `kill -STOP`/`CONT` the helper during typing and during a streaming build; `stress-ng` inside WSL;
    drop an SSH server's connection; restart the daemon. The assertions are the same in each case: no
    buffer lost, no session closed, the badge names the state, and recovery flushes in order.
  - This is the acceptance test for the phase. A ticket that cannot be shown under a stalled host is
    not done, because the failure only appears under load.
  - **DoD:** four scenarios run in CI where the tool exists and behind a named flag where it does not;
    each one asserts the state sequence, the absence of data loss and the presence of the recovery
    path; the WSL run is recorded in a measurement note with numbers.
- [x] **P19-7 · The client surfaces** (2d)
  - One badge and three choices: Retry, Keep editing offline, Inspect logs. The TUI puts it in the
    status line, the desktop app in its chrome, the browser in the session header, and all three read
    the same state. A degraded host is never a modal and never a reload.
  - **Started 2026-12-09:** the TUI badge is in. The window polls `/v1/hosts` on its session tick,
    keeps the most serious state, and draws `degraded`, `disconnected` or `reconnecting` on the status
    line beside the connection dot. A `connected` host draws nothing extra, because the dot says it.
    The badge is a word, never a card, so it cannot take the keyboard from a buffer. `acpilot-client`
    gained `hosts()`, which is the call the desktop app needs. Test:
    `ui::tests::the_status_line_names_a_stalled_host_and_says_nothing_about_a_healthy_one`.
  - **Clients 2026-12-10:** the other two surfaces draw it. The desktop window polls `follow_hosts`
    every 3 s and draws `degraded`, `disconnected` or `reconnecting` in its header, and the page draws
    the same word in its topbar. All three read `TransportState::worst`, which is now one function in
    `acpilot-proto` rather than a ranking per client, so the three cannot disagree about which host is
    the worst one.
  - **Result:** all three surfaces draw the same daemon state and offer the same three choices.
    Retry calls `POST /v1/hosts/{id}/test` on the worst stalled host and refreshes the rows. Keep
    editing offline records the choice and leaves the workspace open while saves wait in the outbox.
    Inspect logs reads `GET /v1/logs`, the newest lines of the daemon's JSON log. The browser badge
    polls every 3 s now, so a stall becomes visible without a reload. The TUI puts the choices in a
    Transport menu (`F9`). The desktop puts them in the header and the command palette. The browser
    opens them from the badge. None of them is a modal. Tests: the TUI menu and log page, the GUI
    palette and transport choices, the web choices, and `crates/acpilotd/tests/logs.rs`.
  - **Open:** the desktop window still has no editor, so Keep editing offline only records the
    choice there. The log route reads the file the daemon writes. A daemon started with
    `--foreground` answers an empty tail with the path.
  - **DoD:** the three surfaces show the same state for the same host; each choice does what it says;
    no path in any client reloads a workspace because a transport stalled.
- [x] **P19-8 · Measurement and docs** (1d)
  - Record the numbers the thresholds rest on: time to detect a stall, typing latency during one,
    frames dropped under coalescing, and recovery time to `connected`. The note lives under
    `site/src/content/docs/developers/measurements/` and the design page cites it.
  - **Started 2026-12-09:** `measurements/transport.md` holds the numbers from a named machine: a
    2.5 ms handshake, a 1.6 ms round trip, a stall named at 20.000 s, and a host connected again
    3.8 ms after it answers. `crates/acpilotd/tests/transport_measure.rs` is the instrument and
    prints them.
  - **Open:** the design note's 3 s and 45 s thresholds are not the shipped ones. The note now says
    so, and cites the measurement, rather than implying the detector measures them. No operator page
    says what the badge means yet.
  - **Result 2026-12-27:** `measurements/resilient-transport.md` gathers the shipped numbers for
    stall detection, typing latency during a flood, dropped bytes and recovery time. The design note
    cites it at the 3 s and 45 s thresholds and marks both as proposed. `systems/hosts.md` gains
    "The transport badge", which names each state, what to do and which choice to take. The new note
    is in `reference/measurements.md`.
  - **Open 2026-12-27:** the three client choices (`Retry`, `Keep editing offline`, `Inspect logs`)
    are still not drawn. That work remains P19-7. The 45 s `disconnected` threshold is still proposed
    and not implemented.
  - **DoD:** the note holds numbers from a named machine; the design page's 3 s and 45 s thresholds
    cite it; the operator page says what the badge means and which choice to take.

- **Blocked on:** D30 (framing) for P19-1. P19-2 and P19-3 are blocked on nothing and can land
  first, which is the order the goal assessment recommends.

---

## Cross-cutting work (runs alongside phases)

### Testing

- [x] Wire contract: `crates/acpilot-proto/tests/wire_contract.rs` parses and re-serialises
every schema and enum spelling in the crate, so a renamed field or a changed enum value
fails with the type's name. The OpenAPI snapshot covers the document; this covers the
serialiser.
- [ ] Unit tests per crate. Every crate with behaviour has them: `acpilot-core` (error
  contract, stats math), `acpilot-cli` (unit plus two process-level suites),
  `acpilot-extensions` (unit plus five integration suites), `acpilot-lsp` (position, framing,
  client, probe), `acpilot-model` (unit plus a mock provider), `acpilot-proto` (wire
  contract plus OpenAPI snapshot) and `acpilotd` (unit plus HTTP). `acpilot-agent`,
  `acpilot-gui`, `acpilot-host`, `acpilot-profile`, `acpilot-text`, `acpilot-tui`,
  `acpilot-web` and `acpilotd-helper` are empty stubs by design; their tests land with the
  phase that gives them code.
- [ ] `insta` snapshots for transcripts and CLI help.
- [ ] Mock ACP agent (P2-9) is the default fixture; one nightly job against real agents (network, secrets-gated).
- [ ] Mock LSP server (P7-15) as the default fixture; rust-analyzer + typescript-language-server nightly; position-encoding proptests on every CI run.
- [ ] Profile precedence matrix and keyring isolation run on all three OSes (P4-10).
- [ ] Official ACP **test compatibility kit** in CI once published as a binary; assert we pass as a client.
- [ ] `proptest` for buffer invariants and path translation (WSL/SSH).
- [x] CLI: process-level scripting tests in `crates/acpilot-cli/tests/` (`ext.rs`, `cli.rs`):
  exit codes `0/1/2/3/4/5`, stderr for usage errors, `ACPILOT_PROFILE`, help snapshots.
- [x] API: route tests through the router (`tower::ServiceExt::oneshot`) plus a live-socket
  test that binds an ephemeral port and uses a real HTTP client (`acpilotd/tests/http.rs`).
- [x] Commit-time hooks: `.pre-commit-config.yaml` for prek runs fmt, clippy `-D warnings`,
  the nextest workspace, the `docs`-feature test, and `cargo deny` — the CI commands, plus the
  jobs `xtask check` does not cover yet. Install with `prek install`.
- [x] Git: `acpilot-git` is tested against real temporary repositories (status, scoped diffs,
  renames, tree, log, unborn HEAD, discovery), and the commit prompt/validation in
  `acpilot-core` has unit tests, including fences and every rejection path.
- [x] Skills: `acpilot-skills` is tested over temporary workspace/extension trees: parsing,
  instructions, name/directory agreement, limits, duplicate handling, and workspace precedence.
- [x] Web: Playwright in **the web phase (P11)**, against `acpilot serve` with a temp profile — no mocked routes. Done with P11-7: `web/e2e/cockpit.spec.ts` edits a file in Chromium and approves the mock agent's write outside the workspace.
- [ ] TUI: headless snapshots via `ratatui`'s `TestBackend` in **the editor phase (P6)**, including the stats bar
  at known dimensions and a 200×60 frame budget.
- [ ] GUI: a gpui test harness in **the desktop phase (P10)** (frame + text layout assertions), added with the crate.
- [ ] SSE: a live-server suite that opens the stream, drops it, reconnects with `Last-Event-ID`,
  and asserts ordered replay with no gaps (**the service phase (P3)**).

### Dependencies & upgrades

- [ ] **XT-1** Continuous updates: automation (Dependabot or Renovate) opens a PR the day a release lands — patch/minor auto-merge on green CI, majors get a human. `cargo update` weekly even when no manifest changes, because the lockfile is what ships. Every upgrade runs the design phase's P0-3 harness, so a performance regression fails the PR instead of surfacing months later. gpui is the one exact pin (D1) and still moves within a week of a release; when the GUI-builder project starts, both repos move to one `rev` and share one patch series.
- [ ] **XT-2** Reproducible GUI builds: `cargo vendor` (or a registry mirror) exercised in CI from a clean checkout with no `~/.cargo/registry` or `~/.cargo/git` cache. There is no git dependency at the pin (ADR 0009 §5), so the check is an offline `cargo build --offline` after vendoring rather than a hunt for git revs — the point is that a build never needs the network, not that it never needs GitHub.
- [ ] **XT-3** Dependency budget: one PR per new direct dependency, with licence + maintenance check; a `cargo deny` config in CI so a surprise transitive licence is a build failure, not a discovery.

### Performance budgets (measured in CI on a reference runner)

| Metric | Budget |
| --- | --- |
| Keystroke → paint (GUI/TUI) | ≤ 16 ms p95 |
| Open 100k-line file | ≤ 150 ms to first paint |
| TUI cold start | ≤ 80 ms |
| Daemon idle RSS | ≤ 60 MB (no sessions) |
| Session event latency (agent → UI) | ≤ 50 ms p95 local, ≤ 150 ms SSH |
| Memory per idle session | ≤ 15 MB |
| 1 M-line grep in 50k files | ≤ 3 s |
| LSP diagnostics after an edit (100k-line repo) | ≤ 200 ms p95 |
| LSP completion round-trip | ≤ 300 ms p95 |
| LSP hover | ≤ 200 ms p95 |
| Profile switch on a warm daemon | ≤ 100 ms |
| Lab overhead per run, excluding model time | ≤ 25 ms p95 |
| Recipe edit → next run accepted (window open) | ≤ 50 ms |
| Context assembly, 50 files / 2 MB corpus | ≤ 120 ms |

The first two rows were measured by the design phase's task P0-3 on this machine (2026-10-22, Windows 11,
RTX 5060, warm caches): keystroke→paint is met by both `gpui` and `iced` at
4.1–4.6 ms p95; **100k-line first paint is not met by either** — gpui 277–326 ms,
iced 851–896 ms — and the cost is window/device creation, not the view, which is
~0 ms per frame. Until that phase has a profile, read 150 ms as a target for how
the app *starts* (pre-warmed process, restored window), not a number a framework
reaches from a cold process. Numbers and method: `site/src/content/docs/developers/measurements/gui-bench.md`; the
decision they settle is `site/src/content/docs/developers/decisions/0009-gui-framework.md`.

- [ ] **XT-4** A number for every program's CPU and memory (3d)
  - The table above names an idle daemon's RSS and a session's memory, and nothing in
    the tree reports either; there is no CPU budget at all. `cargo xtask resources` is
    the one harness: it starts a shipped binary against a temporary profile with the
    mock agent (P2-9) or the mock server (P7-15), drives one scripted load, samples the
    whole process tree every 100 ms for a named window, and reports peak RSS, mean and
    peak CPU, and the thread count per process. The binaries are the ones the archives
    carry: `acpilotd`, `acpilot` (one `doctor`, one `prompt` turn), `acpilot-tui` (a
    file open, and a turn running), `acpilot-gui` (a window with one pane),
    `acpilot serve` (idle, and one page connected), and the language servers a
    workspace starts, measured as children of the daemon so one figure covers
    initialization and another covers diagnostics after an edit in a 100k-line file.
    `acpilotd-helper` joins the list when the Windows phase (P9) gives it a build. Every
    run writes `site/src/content/docs/developers/measurements/resources.md` with the machine's state beside the figure,
    because the design phase's P0-3 learned that a number without the cache state
    measures the OS rather than the program.
  - **Idle is a load, not the absence of one.** Each row names its window and what
    happens inside it — a subscriber on `/v1/events`, the TUI's frame clock, a cursor
    blink — so "idle" means drawing and waiting, which is where a poller that wakes
    60 times a second shows up as CPU and nowhere else. CPU is reported as a fraction
    of one core, per process and per tree, because a percentage of the machine hides
    the second core a busy loop costs.
  - **Budgets come from the first run, then CI holds them.** The first measurement
    fills the table's CPU rows and re-checks the two memory rows against a real
    process; after that a job on the reference runner repeats the script and fails when
    a figure moves past the margin that run's own variance allows — three repeats, the
    median reported, and a budget stated as a median plus a margin rather than as one
    sample. A hosted runner is noisier than a developer's box, so the job is a
    regression gate, the note keeps the measured number and the hardware, and neither
    is a claim about a user's machine.
  - **What it does not budget:** the agent's own consumption, which is third-party code
    and is shown in the row only so a turn's total is visible beside the daemon's share
    of it; the browser tab that `acpilot serve` hands a page to, whose memory is the
    browser's to report; and video memory, which belongs to the desktop phase's P10-6.
    A language server's memory is reported per root, because one server is shared by
    every attached workspace and its cost belongs to the root rather than to whichever
    editor asked last.
  - **Lives in `xtask`, not in a shipping crate.** Sampling is per platform (`/proc` on
    Linux, `ps` on macOS, `GetProcessMemoryInfo` on Windows), and OS code in a product
    crate has to sit under `src/platform/` and ship — a harness that only runs in a
    workflow should not add a syscall surface to the daemon. `sysinfo` is the proposal:
    one dependency, no `unsafe` here, subject to the dependency budget (XT-3). If it
    refuses a platform, `xtask` may `cfg` its own module, because the rule is about
    what ships rather than about what measures.
  - **Order:** the daemon, CLI and TUI rows can be measured today; the language-server
    rows arrive with the language intelligence phase (P7), the window row with the
    desktop phase (P10), the page row with the web phase (P11) and the helper with P9.
    That is why this is cross-cutting rather than a phase: no phase owns all six
    programs, and measuring at release (P12) would report a regression at the moment
    there is no time left to fix it.
  - **DoD:** every program in a release archive has a CPU and a memory figure with its
    window and machine state in the note, every budget in the table is checkable by one
    command, and CI fails when one regresses past its margin.
  - Progress (2026-11-20): the harness exists and two rows are measured. `cargo xtask
    resources [--debug] [--repeats N]` builds the binaries the archives carry, starts one
    against a temporary profile, drives one scripted load, samples the whole process tree
    every 100 ms with `sysinfo`, and writes `site/src/content/docs/developers/measurements/resources.md` with peak RSS, mean
    and peak CPU as a fraction of one core, and the thread count — beside the OS, kernel,
    CPU, memory and build profile the figures came from, because a number without its
    machine measures the machine. Each row is measured three times and the median is
    reported. Threads are counted from `tasks`, not from the process table: on Linux a
    thread appears there carrying its process's memory, and counting both made the first
    run report 1.5 GiB for a debug daemon. Rows today: `acpilotd` with a page request every
    100 ms as its idle load, and `acpilot doctor` as the CLI's startup cost. The rows a
    phase has not reached — TUI (a terminal's raw mode), GUI (P10), `serve` with a page
    (P11), language servers (P7's fixture) and `acpilotd-helper` (P9) — are named in the
    note and at the end of every run rather than skipped silently.
  - Progress (2026-11-20): the budgets and the CI gate. `cargo xtask resources --gate`
    repeats each row three times and compares the medians with a budget per row and metric,
    failing when one is past its budget plus its margin — 50 % for peak RSS and threads,
    100 % for mean CPU, because a shared runner's CPU time is the scheduler as much as the
    work. Every comparison is printed, passing or not, so a log tells a figure that moved
    from one that was never taken; a row measured without a budget, or a budget naming a
    row the harness does not measure, fails too, so a row cannot leave the gate by being
    renamed. `--gate` refuses `--debug` and fewer than three repeats: the budgets are
    release figures, and one sample is not a median. CI's `resources` job is that one
    command on `ubuntu-latest`, and it is in `required checks`.
  - Progress (2026-11-20): the session row and the real stream. The daemon's idle load is
    one `/v1/events` subscriber held open for the whole window rather than a page request
    every 100 ms, and a second row creates one idle session over the API and measures the
    daemon beside its fixture agent — the daemon's own process, because the agent is a
    separate program and its memory is not the session's to budget. The row also makes the
    table's 15 MB session budget checkable: the gate compares the session row's peak with
    the idle row's and fails when the difference is past 15 MB with no margin, because that
    number is a stated ceiling rather than a median this harness discovered. To get there
    the harness builds `acpilot-agent`'s fixture binary and puts its directory first on the
    daemon's `PATH`, and gives each run its own `XDG_RUNTIME_DIR`, `ACPILOT_HOME`,
    `XDG_CONFIG_HOME` and token under the temporary profile, so a row cannot read or write
    the machine's real state. The budgets are the medians a run on `ubuntu-latest`
    measured, not a developer's box: the gate compares CI with CI, and the note keeps the
    local figures beside the runner's limits. Deriving them that way exposed a harness bug
    rather than a budget question — the one-shot row waited an interval before its first
    sample, so a `doctor` run that exited inside 40 ms reported 0.0 MiB and passed every
    budget it was given. It now samples as soon as the process exists and does not count a
    zero reading, because a process that is gone is not a process that used no memory.
  - Progress (2026-11-20): the server row, thread budgets that travel, and a lost event.
    `acpilot serve` is measured with one page connected: the harness fetches the page (the
    only route that answers without a token) and holds one `/v1/events` subscriber for the
    window, which is what a browser costs the server; the tab's own memory stays out of
    scope, as the note says. Thread budgets are now a fixed cost plus one per logical CPU
    (`4 + 1/core` for the daemon, `8 + 1/core` with a session, `6 + 1/core` for `serve`), so
    the same constants describe the 8 threads the runner measured and the 28 this machine
    did: a bare number was a budget for whichever machine took it, and `--gate` would trip
    on a machine with more cores without a regression to report. The stream had a bug the
    same row work exposed: `GET /v1/sessions/{id}/events` read the ring and subscribed
    afterwards, so an event recorded between the two was in neither the replay nor the
    feed, and a reconnecting client waited for a turn that had already finished. It now
    subscribes before the replay and drops the overlap by sequence, on both the SSE and
    the WebSocket route. That fix has a deterministic test: the handoff takes a hook, and
    the test records an event between the subscription and the ring read — the exact
    window that used to lose it.
  - Progress (2026-11-20): the turn row and the table's provenance. `acpilotd + 1 turn`
    creates a session, sends one prompt over the API and measures the daemon that serves
    it, because that is where a turn runs: the `acpilot` binary has no `prompt` verb, so
    the turn path's figure is the daemon's rather than a CLI's. The note's budget table
    now has a source column — a median the runner took, the per-CPU thread counts, or the
    table's own 15 MB session ceiling — so a regression check and a stated promise are not
    printed as though they were the same kind of number.
  - Progress (2026-11-21): the TUI row. `acpilot tui --demo` runs under a 120x40
    pseudo-terminal that the harness opens with `portable-pty`, because a client that
    cannot put its terminal into raw mode refuses to launch, and a row that measured the
    refusal would measure the launcher. The design pass contacts no daemon and reads no
    project, so the figure is the frame clock itself: this machine measured 14.7 MiB,
    0.39 % mean CPU (4.59 % peak while drawing) and one thread. The master is drained by
    its own thread, because a full-screen frame is several kilobytes and an undrained pty
    blocks the client mid-draw; the row waits for the first byte before it starts
    sampling, so a client that never drew is an error rather than a figure.
  - Open: a turn is measured on the daemon because the CLI has no `prompt` verb (a CLI
    figure would need one; `acpilot recipes` exercises a model server, not an agent turn);
    `acpilot doctor` has memory and threads but no CPU (a 170 ms process gives `sysinfo`
    too few intervals for a percentage, which is why its CPU budget is `None` and not
    zero); the session row's agent is the repository's fixture, so a real agent's memory
    is still unmeasured; and the TUI row is the design pass under a fixed 120x40 pty — no
    daemon, no agent and no keystrokes, so a real session's traffic is not in it, and the
    desktop window still waits for P10.

### Security

- [ ] Every filesystem/terminal/permission path goes through the broker; no direct agent access to the OS outside policy.
- [ ] Language servers are programs, not libraries: trust-pinned on first use, no silent download (managed installs are explicit, checksummed and pinned — P7-12, D12), restricted to the workspace root.
- [ ] Profiles are isolation boundaries: separate keyring namespace, separate stores, `409` on cross-profile access, audited `--steal`.
- [ ] Default policy: read anywhere in workspace, ask on write, deny outside workspace, deny network-spawning tools (configurable).
- [ ] Audit log is append-only and included in `session.jsonl`.
- [ ] Secrets: keyring only; redact secret-looking strings from logs and transcripts (`sk-`, `ghp_`, bearer tokens).
- [ ] Sandbox probe (later): `landlock` (Linux), `sandbox-exec` (macOS), AppContainer (Windows) per-session; [decide] whether v0.2.

### Accessibility & i18n

- [ ] Keyboard-only operation for every feature in every UI; no drag-only affordances.
- [ ] Screen-reader labels for transcript, permission dialogs, and status. GUI uses accesskit; TUI writes plain, ordered text.
- [ ] All user-facing strings in `crates/*/i18n/en.ftl` (Fluent) from day one — cheap now, expensive later.

### Documentation

- [x] Docs site (`site/`): Astro + Starlight, custom theme, status pills per page, link checker in the Docs workflow. Deploy is gated on `DOCS_DEPLOY` until the repository is public (Pages is not available for private repos on this plan).
- [ ] ADRs: protocol v1-only vs v2 draft, GUI framework, CRDT vs LWW, wasm vs TS web, daemon auth model, LSP wire types + position encoding (D8/D9), profile isolation model (D10).
- [ ] `docs/api.md` kept in sync with `utoipa` output (CI diff).

---

## Dependency manifest (starting point)

```toml
[workspace.dependencies]
# protocol
agent-client-protocol      = { version = "5.3", features = ["process", "stdio"] }
agent-client-protocol-schema = "1.18"  # versioned separately from the 5.x runtime — do not assume the majors match
# runtime
tokio                      = { version = "1.54", features = ["full"] }
futures                    = "0.3"
# api
axum                       = "0.8"
axum-extra                 = "0.12"
tower                      = "0.5"
tower-http                 = { version = "0.7", features = ["trace", "compression-full", "cors"] }
utoipa                     = { version = "6", features = ["axum_extras"] }
# cli
clap                       = { version = "4.6", features = ["derive", "env", "wrap_help"] }
clap_complete              = "4.6"
clap_mangen                = "0.3"
reqwest                    = { version = "0.13", default-features = false, features = ["rustls", "http2", "json", "stream"] }  # 0.13 renamed rustls-tls -> rustls
eventsource-stream         = "0.2"
# tui
ratatui                    = "0.30"
crossterm                  = "0.29"
tui-term                   = "0.3"
vt100                      = "0.18"
# gui
gpui                       = "=0.2.2"          # exact pin; see D1 + ADR 0009 + XT-1. Escalate to { git = "…/zed", rev = "<sha>" } only with an ADR note.
# gui fallback (P0-3 veto): iced = "0.14"
# editor
ropey                      = "1.6"
tree-sitter                = "0.26"
tree-sitter-highlight      = "0.26"
imara-diff                 = "0.2"
similar                    = "3"
ignore                     = "0.4"
grep-searcher              = "0.1"
grep-regex                 = "0.1"
lsp-types                  = "0.97"          # fallback only; see D8
gen-lsp-types              = { version = "0.11", features = ["url"] }
async-lsp                  = "0.2"           # probe candidate only; see P7-2
url                        = "2"
# hosts
russh                      = "0.65"
russh-sftp                 = "3"
ssh2-config                = "0.9"
openssh                    = "0.11"          # optional fallback
portable-pty               = "0.9"
# storage & config
rusqlite                   = { version = "0.40", features = ["bundled"] }
rusqlite_migration         = "2"
figment                    = "0.10"
keyring                    = "4.2"
directories                = "6"
# misc
serde                      = { version = "1", features = ["derive"] }
serde_json                 = "1"
schemars                   = "1"
toml                       = "1.1"
uuid                       = { version = "1", features = ["v7", "serde"] }
jiff                       = "0.2"
notify                     = "8"
arboard                    = "3.7"
pulldown-cmark             = "0.13"
nucleo                     = "0.5"
thiserror                  = "2"
anyhow                     = "1"
miette                     = "7"
tracing                    = "0.1"
tracing-subscriber         = { version = "0.3", features = ["json", "env-filter"] }
tracing-appender           = "0.2"
argon2                     = "0.6"
[workspace.dependencies.windows]
version = "0.62"
features = ["Win32_Foundation", "Win32_System_JobObjects", "Win32_System_Threading"]
```

Every direct dependency above resolves from crates.io as written — verified on 2026-10-20 by
extracting this block and running `cargo generate-lockfile`. That check is what caught three
stale entries (`agent-client-protocol-schema` is **1.18**, not 5.x; `windows` is **0.62**, not
0.6; `argon2` is **0.6**) and reqwest's renamed TLS feature. Re-run it after any edit here;
the block is a build input, not prose.

`agent-client-protocol` v3 enables features explicitly (none are on by default in v3).
Web-only deps live in `web/package.json` (`@codemirror/lsp-client` 6.x, `@codemirror/merge`,
`@xterm/xterm`). Version policy and the current exceptions list: README §5.9.

---

## Risks and mitigations

| Risk | Impact | Mitigation |
| --- | --- | --- |
| GUI framework churn (gpui/iced) | Losing months | Design phase's P0-3 probe with hard numbers, UI-agnostic `acpilot-text`, bounded fallback path |
| gpui has no semver contract | A routine upgrade eats a week; a moved rev breaks the build | Exact pin, vendored builds in CI (XT-2), release-watch automation (XT-1), ADR records pin + escape hatch |
| gpui ships no accessibility bridge | Screen-reader users locked out; retrofit arrives too late | Desktop phase's task P10-7 is an implementation task with an early viability probe, keyboard-complete TUI parity, gap documented if unresolved |
| ACP v2 draft lands with breaking changes | Rework in the engine | Isolate all protocol types in `acpilot-agent`; never leak ACP types into `acpilot-proto` |
| Agents are non-deterministic; tests flake | Slow CI, mistrust | Mock agent for tests, real agents nightly only, transcript snapshots |
| Remote file watching over SSH is polling | Stale UI, battery drain | 500 ms coalesced poll, ETag revalidation, explicit "remote" indicator, inotify-over-ssh later |
| Program-as-agent parsers are brittle | "Run anything" promise breaks | Ship 2 generic parsers, make profiles data-driven and user-editable, keep ACP-native path primary |
| Permission broker bugs = data loss | Trust destroyed | Default-deny writes, shadow-write guard, audit log, property tests for path canonicalisation |
| Scope creep across four UIs | Never ships | API-first rule; v0.1 is CLI+TUI only; GUI/web gated on daemon stability |
| LSP servers hang, crash, or index forever | Editor feels broken; RAM probes | Timeouts + `$/cancelRequest` everywhere, per-server stderr ring, idle shutdown, crash-loop cap, nothing on the keystroke path |
| Profile mix-up sends code to the wrong account | Broken trust, possibly a client confidentiality incident | Keyring namespacing, hard error on unresolved profile, no fallback, cross-profile refs opt-in + audited, `profile diff` in support docs |
| Local models are bad at tool calls | A promoted agent loops, or calls nothing and explains why | Capability probe (P4.5-2), validity metric across runs, promotion warns below 90%, `max_steps` cap, repair-once parsing with an honest notice |
| A server lies about its context window | Silent truncation, or a 400 mid-run | `MetadataSource` on every window, recipe validation against the reported value, overflow is an event with numbers, `estimated` flag on pre-flight token counts |
| The model lab becomes a second product | Four UIs, one lab, endless drift | The lab is an API client like everything else (`POST /v1/recipes/{id}/runs` + SSE); the recipe is a file; the agent is a manifest line |
| A remote driver approves its own writes | The one promise the product makes, broken by a cloud agent | `answer_permissions` off by default and granted per driver; unanswered requests route to human clients; every driver action audited with its identity |
| Bridge exposure on a LAN | Remote code execution with a nice UI | Off unless configured, bearer token + hashed storage, single-use pairing code with a 2-minute expiry, scopes intersected, TLS documented as the operator's tunnel in v0.1 |
| A grammar in an extension is still executable wasm | Code execution inside the editor's parser runtime | Reviewed index, pinned checksum, lazy load, parse budget; the docs say "declarative" is narrower, not inert |
| The extension index becomes a bottleneck | Good extensions wait on a maintainer | Small, reviewable submissions; private registry supported via `--index` + trusted key; the schema is public so packs can be self-hosted |
| Themes drift across four UIs | An extension that looks wrong in one cockpit | One token schema, hot-switched through `prefs.changed`, contrast checked in CI |
| Extension id collision shadows a built-in | Silently different behaviour than the docs describe | Namespaced ids (`publisher.id`), collisions are errors, built-ins cannot be overridden by name |

## Open decisions ([decide])

The 2026-11-21 answers are recorded per item. The consequences, the order to build them and
the questions still blocking an ADR are in
[`site/src/content/docs/developers/measurements/decision-refinement-2026-11-21.md`](site/src/content/docs/developers/measurements/decision-refinement-2026-11-21.md).
D10, D11 and D13 are decided in ADRs; their GitHub items are stale, not open.

- [x] D1 · GUI framework: **gpui 0.2.2** (decided 2026-10-20 — a sibling GUI-builder project will use gpui, so framework knowledge and pins are shared; the text stack and the reference ACP client come for free). The design phase's task P0-3 did not veto it: `iced` 0.14 was measured at the same frame pacing but ~3× slower to first paint (851–896 ms against 277–326 ms), so the fallback stays a fallback (`site/src/content/docs/developers/measurements/gui-bench.md`). Recorded 2026-10-24 in `site/src/content/docs/developers/decisions/0009-gui-framework.md`, where the pin was made exact and the veto restated as a comparison.
- [x] D2 · Multi-client concurrency: **presence and follow, with host-authoritative writes and no CRDT** (ADR 0013 identity; design in `site/src/content/docs/developers/measurements/presence-follow-2026-11-21.md`).
  - **Answer (2026-11-21):** presence and follow, not distributed writes. A user can request another's cursor, see their project's files and open tabs, share a tab into a chat, and follow their cursor; the host UI remains the only writer. No CRDT. Design: [`site/src/content/docs/developers/measurements/presence-follow-2026-11-21.md`](site/src/content/docs/developers/measurements/presence-follow-2026-11-21.md). The first version is same-daemon only; another person's daemon needs the D22 relay and its trust decision.
- [ ] D3 · Web frontend: Svelte 5 + CodeMirror (recommended) vs Leptos/WASM.
  - **Deferred (2026-11-21):** wants a feature-parity discussion, possibly embedding the desktop UI in the page. Keep the shipped Svelte client until that comparison is made; do not start a rewrite.
- [x] D4 · Local IPC: **HTTP over a unix socket, one protocol everywhere** (decided 2026-10-24, ADR 0004). A second JSON-RPC transport would be a second error model, a second auth story and a second client for no gain. The socket also carries the auth story: a `0700` directory and a `0600` socket make the filesystem the access boundary, which is what lets the documented "loopback needs no token" rule stay true. TCP loopback becomes an explicit `--addr` opt-in and takes a bearer token, because a TCP listener cannot inherit the filesystem's answer about who is allowed to connect. The same ADR settles the lifecycle around it — one daemon per user, spawned on demand by any client under a lock, with a 2 s readiness wait, a version refusal instead of an automatic kill, and idle exit after 30 minutes with no stream, no pending request and no turn in flight.
- [x] D5 · Daemon auth: **one JWT session credential from a local account or OIDC; the unix socket stays filesystem-authenticated** (decided 2026-11-21, ADR 0013). One daemon per person; a team daemon needs its own ADR.
  - **Answer (2026-11-21):** both, not either — local user/password returns a JWT, and OIDC returns a JWT. The unix socket stays filesystem-authenticated. **Decided in [ADR 0013](site/src/content/docs/developers/decisions/0013-authentication-one-daemon-per-person.md):** the daemon stays one per person; login exists for TCP and the browser, not for the socket; a team daemon needs its own ADR. The first account can only be created locally.
  - **Implementation (2026-11-21):** `users.sqlite` with Argon2id passwords, Ed25519 access JWTs (15 min), rotating refresh tokens (30 days) with family revocation on reuse, a token epoch, `/v1/auth/status|login|refresh|session|logout`, `acpilot auth init|login|passwd|status|link`, and the TCP switch from bootstrap token to JWT. The browser signs in at `/login`; the refresh token is an `HttpOnly`, `SameSite=Strict` cookie and the page keeps only the access token. OIDC authorization-code + PKCE is configured in `<data>/auth.toml`; the ID token is checked against the provider's JWKS, and an identity must be linked locally with `acpilot auth link <provider> <subject>`.
- [x] D6 · Licence, URL and versioning of the agent manifest schema: **Apache-2.0, `https://rudeboy.dev/acpilot/schema/agents-v1.json`, major version in the filename, frozen once shipped** (decided 2026-10-22). *Licence:* Apache-2.0 rather than the repository's `MIT OR Apache-2.0`, because this artifact's whole job is to be vendored into another editor's tooling or a pack's CI, and the patent grant is the half MIT does not have; a dual offer just invites the weaker half. It is a subset of what the repo already offers, so nothing in-repo changes — `LICENSE-APACHE` is the text, and the statement sits in the schema's `$comment` and on the manifest page, where someone copying the file will see it. *URL:* the docs site already owns that domain and its Pages deployment, and the file lives at `site/public/schema/agents-v1.json`, so publishing the schema is the same commit as publishing the docs — no second service, no redirect chain to rot, and `skamansam.github.io/acpilot/schema/agents-v1.json` still resolves the same bytes. The `$id` **is** that URL, so the document's identity is the address people paste. *Versioning:* the major is in the filename and matches `schema_version`; within v1 the document may only gain optional keys or enum members, anything a `schema_version = 1` loader would read differently ships as `agents-v2.json` with `schema_version = 2`, and v1 is never edited or deleted again. No `latest.json` and no redirect: a moving URL is how an editor's cached copy falls out of step with the loader silently. Enforced rather than promised — the file is generated (`cargo xtask schema`) and a drift test fails when the committed copy differs, while another asserts the `$id`'s file name matches the committed path.
- [ ] D7 · Whether `acpilot` ships as one binary with subcommands (recommended) or separate `acpilot`/`acpilotd` binaries everywhere.
  - **Answer (2026-11-21):** one command with subcommands. The spawn path re-executes `acpilot daemon`; packaging lands with P12. Touches ADR 0004 §5 and ADR 0011; an ADR is pending. See `site/src/content/docs/developers/measurements/decision-refinement-2026-11-21.md` §D7.
- [ ] D8 · LSP wire types: `gen-lsp-types` 0.11 with the `url` feature (recommended) vs `ls-types` 0.0.6 (3.18 proposals) vs `lsp-types` 0.97 (unmaintained, `fluent-uri`). Isolated behind `acpilot-lsp::wire` either way.
  - **Deferred (2026-11-21):** compare the three at P7-1; the wire boundary keeps the choice reversible.
- [x] D9 · Position encoding: **advertise `utf-8` + `utf-16`, use the server's answer, default to UTF-16 when it says nothing** (decided 2026-10-21 on the numbers from the design phase's P0-7). UTF-8 saves 10 ns per conversion and is what rust-analyzer picks; always-UTF-16 would be wrong for it, and assuming UTF-8 breaks the two servers that advertise nothing. Index rebuild, not conversion, is the cost that matters. See `site/src/content/docs/developers/measurements/lsp-servers.md`.
- [x] D10 · Profile isolation: one daemon with N stores (recommended — profiles must run concurrently) vs one daemon per profile (stronger blast-radius, worse UX).
- [x] D11 · Profile storage: database per profile (recommended) vs single database with a `profile` column.
- [x] D12 · Language-server installation: detect-only in v0.1 (recommended) vs managed downloads with checksums.
  - **Answer (2026-11-21):** managed downloads with checksums, per-language configuration, Rust-first defaults, and research across ~30 languages. This reverses the v0.1 non-goal; the security property that survives is "no silent install". **Decided in [ADR 0014](site/src/content/docs/developers/decisions/0014-language-server-catalog.md):** v0.2, a signed reviewed catalog, only redistributable entries carry a download URL, and an install is an explicit command that records the pin.
  - **Implementation (2026-11-21):** `acpilot lsp search|install|list|remove` verifies a detached signature over `index-v1.json`, checks the archive's size and sha256, refuses unsafe archive paths, installs under `<data>/lsp/<id>/<version>/<target>/`, and records the executable digest. `marketplace/lsp/index-v1.json` is generated from `lsp/*.toml` by `cargo xtask lsp-index`, signed by the built-in `acpilot-lsp` key, and served from the docs domain; the first entry is rust-analyzer 2026-11-16 for Linux. The daemon resolves a managed install ahead of `PATH` and refuses one whose executable no longer hashes to `install.json`, which is the P7-12 pin for a managed server.
- [x] D13 · Profile inheritance: **`extends` layers non-secret settings; security-sensitive files are copied when a profile is created** (decided 2026-11-09, ADR 0012). Inheriting `agents.toml`, `policy.toml` or `lsp.toml` would let a child run with a credential reference or permission rule it never wrote; preferences are safe to layer. `profile new` (P4-9) copies the domain files.
  - **Note (2026-11-21):** the GitHub item (#239) is still open but this is already decided; the comment asking to discuss it at implementation is stale. Close the item rather than reopen the decision.
- [x] D14 · Model adapter seam: **one `ChatBackend` trait, `LmStudio` native plus `OpenAiCompatible`, new variants only with their adapter** (decided 2026-10-20, ADR 0002). Anthropic/Gemini are not OpenAI-shaped and are explicitly out of v0.1.
- [x] D15 · Remote driver trust: **ACP bridge with scopes, `answer_permissions` off by default, permission prompts route to a human** (decided 2026-10-20, ADR 0002). TLS termination is the operator's tunnel in v0.1.
- [ ] D16 · Token counting: bytes/4 heuristic with a documented error band (recommended for v0.1) vs bundling a tokenizer per model family. The lab's `estimated` flag exists so this can change without rewriting the UI.
  - **Answer (2026-11-21):** start at bytes/4, then calibrate from observed prompt/completion counts per model (local median ratio, sample count and spread shown) as runs accumulate; no shared corpus. See `site/src/content/docs/developers/measurements/decision-refinement-2026-11-21.md` §D16.
- [x] D17 · Extension registry trust: **signed static index, mandatory SHA-256, reviewed pull requests, no auto-update** (decided 2026-10-20, ADR 0003). A private registry is `--index` plus a trusted key.
- [ ] D18 · Extension code execution: **Tier 2 (wasmtime, ABI 1, declared capabilities) proposed, not v0.1** (ADR 0003). The open question is the capability set and the resource budget, not whether to have one. The studio phase (P14) supplies the first two customers and so the first two answers it owes: `net.http` (host allowlist from the spec being imported, audited with the extension id, time/size caps) for the API workbench, and `compute` (no capability, a CPU and memory budget) for the regex lab.
- [x] D19 · Platform order: **unix and macOS first, Windows last, and every OS branch under `src/platform/`** (decided 2026-10-21, ConPTY landed 2026-10-22). The Windows half is the one that cannot be developed on the machines the project is written on, so writing it first means writing it blind. `acpilot-host` has the seam: `Host::spawn` is portable (`std::process`) with one implementation; the local PTY is one implementation too, because `portable-pty` already branches (`platform/unix.rs` forkpty, `platform/windows.rs` ConPTY) and the platform files hold what differs *above* that — echo, `\r\n`, the terminal queries a ConPTY program blocks on, and the fact that killing a ConPTY child does not hang up its tree. `crates/acpilot-host/tests/local_host_windows.rs` asserts the property that matters (a ConPTY child sees a console where a piped child sees a redirection) and runs on `windows-latest` in CI. The rule is enforced, not remembered: a boundary test fails if `cfg(windows)`/`cfg(unix)`/`cfg(target_os…)` appears outside `src/platform/` in any crate, and `cargo xtask check` type-checks the crate for the windows-msvc and both apple targets from any host.
- [x] D20 · Naming: **`probes/` and "probe", not `spikes/` and "spike"** (decided 2026-10-22). "Spike" is Extreme Programming jargon for a time-boxed investigation; it says nothing about measuring, which is what every one of these does, and it implies throwaway code, which `probes/wsl-helper` is not. A probe is one question, answered with numbers in `site/src/content/docs/developers/measurements/`, in a standalone crate with its own lockfile; it outlives its question only while something still runs it. The rule for what belongs there is in `CONTRIBUTING.md` §Probes.
- [ ] D21 · Chat storage: a separate `chat.sqlite` per profile (recommended) vs. chat tables in the profile database. Message retention and write volume differ from session history, and a corrupt session store must not take the chat with it.
  - **Answer (2026-11-21):** possibly one database per chat group per profile, because a group may run for years. It may be overkill, and the unit depends on D22's relay and trust model. Not settled.
- [ ] D22 · Chat server: self-hosted process + SQLite (recommended) vs. a hosted service. The self-hosted form keeps the trust story identical to the daemon's; a hosted form needs an operator, a retention policy, and a statement of who can read the database.
  - **Design (2026-11-21):** [`site/src/content/docs/developers/measurements/chat-relay-2026-11-21.md`](site/src/content/docs/developers/measurements/chat-relay-2026-11-21.md) recommends a self-hosted, server-trusted relay in v1 with signed device-key membership and per-group SQLite; E2EE is an envelope mode, not a rewrite. `crates/acpilot-relay` now implements group creation, signed invites and joins, roster/leave revocation, and ephemeral presence; messages, federation and a client UI are still to build.
  - **Answer (2026-11-21):** a self-hosted group relay keyed by a group UUID, with an invitible connection blob, transitive membership, propagation between servers and failover. Server-trusted versus end-to-end encrypted is unresolved, and that answer decides storage, search and retention. Do not start P13-2 before a design note. See `site/src/content/docs/developers/measurements/decision-refinement-2026-11-21.md` §D21-D22.
- [x] D23 · Config format: **TOML for the files a person maintains, JSON only on the wire** (decided 2026-10-22). `[[agents]]` renders one agent as one block, so adding one is a clean hunk in review; the same data in JSON is an array element that puts a comma on the previous agent's last line in every diff of the file whose whole purpose is "add a line, never a rebuild". TOML has no `null`, so "absent means the default" has one spelling — the idiom `idle_timeout_ms` depends on, and the reason `config.toml` and the API are deliberately not interchangeable: compaction patches need absent-vs-cleared. Comments stay in the file the user owns, so the reason `submit_delay_ms` exists is a comment rather than a `description` field the parser has to carry; and a tool that edits these files must use `toml_edit` so the human's comments and ordering survive a rewrite, which a JSON writer would discard. `toml` also reports spans, so "unknown key" can name a line, which the config page already promises. JSONC was the real contender — it is what IDE settings use, and it has comments — but it has no readable array-of-tables, the `toml`/`serde_json` path we already have does not parse it, and its comments are a patch for a format that cannot express them rather than a structure we need. Depth is the one cost: `[a.b.c]` is about as deep as a file should go before the shape is asking for its own file. Publishing a JSON Schema for the TOML does not move the format — TOML self-identifies with a quoted `"$schema"` key or a `#:schema` line, both of which Taplo and Even Better TOML read — so D6 is the decision that governs how that artifact is licensed.
- [x] D24 · `extension.toml` format: **stays TOML** (decided 2026-10-22), by D23's rule but on its own facts. It is a human-maintained file in the extension author's repository, reviewed by a human in a pull request against `marketplace/index.toml`, and written once. Its one JSON-shaped corner is `[[contributes]]`, which TOML renders as repeated inline tables where JSON would have an array of objects — the readability argument that decided D23 inverted — but a pack contributes one to five things, edited rarely, so the per-diff cost is small. Against flipping: a second syntax in the loader, a second error style in `ext add`, a second published schema, and a manifest page that has to agree with both. The rule to keep: if the manifest starts carrying *generated* fields — the signed index's per-version checksums (P4.6-4) are the likely ones — do not convert it and do not let a tool reformat it. Split the artifact instead: `extension.toml` hand-written, the generated store record (versions, checksums, signature) JSON. That is D23's "JSON for the wire and for generated state" applied to the store rather than to the manifest.
- [x] D25 · The extension manifest's published schema: **`https://rudeboy.dev/acpilot/schema/extension-v1.json`, Apache-2.0, frozen once shipped, generated by the same command as the agent schema** (decided 2026-10-22). D6's argument applies unchanged — the artifact exists to be vendored into an extension author's editor and CI, the docs site already serves that directory, and `$id` is the address people paste — so this records only what differs. It is generated from `Manifest` by `schemars` and rewritten by `cargo xtask schema` alongside `agents-v1.json`: one command, one commit, no way to publish one document and forget the other, with a drift test in each crate regenerating its own file. `ExtensionKind` is published from `acpilot-proto`, where the loader's enum lives, rather than restated as a list beside the generator. What JSON Schema cannot say stays the loader's alone and is named in the document: two contributions with the same kind and path, and the `.`/`..` half of the path rule. This does not reopen D24 — the file stays TOML, and the schema describes it to an editor rather than replacing it.
- [ ] D26 · Extension capabilities as agent tools: **every studio extension action is a brokered tool named `<extension>.<action>`, with its target in the permission subject and one audit row per call** (recommended, studio task P14-5) vs each panel owning a private surface and an agent asking a human to click. The second is cheaper this week and makes the studio unusable from a prompt; the first is why the extensions exist at all. Open only because the tool description format and the subject shape are the studio phase's P14-5 to settle.
  - **Answer (2026-11-21):** extension actions as brokered tools, but a low-context model cannot hold every schema. Candidate: always expose `tools.search` plus `tools.call`, with top-N schema injection when the window allows. Design at P14-5. See `site/src/content/docs/developers/measurements/decision-refinement-2026-11-21.md` §D26.
- [ ] D27 · Project credential scope: **the OS keyring under a namespace derived from a project key** (recommended, P18-2) vs a secrets file under the data root. The keyring is already the product's answer for an agent's credential and the OS protects it at rest. A file is easier to inspect, back up and diff, and it is a plaintext secret in a directory that every backup tool copies. The open part is the project key: the normalised origin URL when there is one, else the canonical root, with a parent-folder group key and the nearest group winning. Open because a fork, a worktree and a bare mirror make "the same project" arguable, and `acpilot config explain` has to answer it before a login is stored.
  - **Recommendation:** keyring, with the project key recorded in `<data>/index.sqlite` so it is a lookup and not a client-side hash. Revisit only with a backup story for the file form.
- [ ] D28 · Sharing an agent: **a signed bundle that travels as a file** (recommended for v1, P18-6) vs a live handoff over the relay vs a curated index. The bundle needs no server and no new trust boundary, and it reuses the agent pin that already decides whether a program may start. A live handoff already has a home: the ACP bridge with scopes, which is one session and ends when the pairing does. A curated index is the extension registry's problem, with its signing and review cost. Open because the bundle's signature authority is undecided: a person's device key, reusing the relay's, or a separate signing key.
- [ ] D29 · A late terminal viewer: **the daemon keeps the screen** (recommended, P13-9 and P19-5) vs the client keeps it. A client-side screen means a viewer who joins mid-build restarts the program or reads a byte stream from the middle of an escape sequence, and a reconnect cannot resume. A daemon-side `vt100` screen is one model per attached terminal, bounded by the scrollback the route already keeps, and it is the only thing that can answer "what is on screen now". Open because it makes the daemon parse every terminal, including an agent's, and that cost belongs in a measurement before the ticket lands.
- [ ] D30 · The helper's wire: **length-prefixed frames with three lanes** (recommended, P19-1) vs JSON lines with client-side priority queues. Lanes are the only way to prove the transport is alive while bulk traffic saturates it, and that proof is the whole point of issue #405. The cost is a protocol break between the daemon and a helper already uploaded to a host. Open because the fallback needs an owner: a host that cannot be re-uploaded keeps the lines protocol until it can, and someone has to decide how long that is supported.

## Definition of done for v0.1.0

- [ ] fresh install → `acpilot tui` on macOS, Linux, Windows, with no setup step before it; open a workspace, edit, save.
- [ ] One native ACP agent runs a full turn with streaming, tool calls, and an approved write.
- [ ] One non-ACP program runs as an agent through the PTY adapter.
- [ ] Same session reachable from a second terminal via `acpilot watch`.
- [ ] Remote SSH workspace and WSL workspace both work from the TUI.
- [ ] Permission policy denies an out-of-workspace write by default and records the decision.
- [ ] Language servers attach to a workspace: diagnostics, completion, hover, rename, format-on-save; a code action that edits a file is previewed and permissioned.
- [ ] Two profiles (`work`, `personal`) run agents side by side with different agents, keys, and policies; neither sees the other's sessions or history.
- [ ] All performance budgets met in CI; `acpilot doctor` clean on all three OSes.
- [ ] One local model runs a full turn through a promoted recipe on LM Studio: window, tools, and permissions all visible in the lab.
- [ ] A theme and a language-server preset arrive through an extension, activated per profile, with the built-ins themselves shipped as extensions.
- [ ] A remote driver pairs over the ACP bridge, prompts that agent, and **cannot** answer the permission prompt it raises — the human does.
- [ ] Docs cover install, agents, profiles, hosts, policy, LSP, local models, remote drivers, API; OpenAPI published.

### Panels: the shell the file manager and the assistant live in

- [x] **Arrangement** — the Panels menu (Alt-P) puts the file manager and the
  assistant on either side of the editor: one row per panel per side, because a row
  is a place and a person reading a menu can see where the pane will land. Both on
  one side is allowed and stacks them, the workspace above the agent. The editor is
  not movable: the middle is the window's argument about what it is for. A moved
  panel keeps the width it was dragged to, and only the default-side divider is
  grabbable — the arrow keys resize the rest.
- [x] **Names** — `Files` is the **File manager** and the right column is the
  **Assistant**, in the bar, the View menu, the pane titles and the status line.
- [x] **Outline panel** — `acpilot_text::outline` parses the buffer with the grammar
  the pane highlights with and collects the definitions, each with its grammar's name
  field: `function_item`, `struct_item`, `enum_item`, `trait_item`, `union_item`,
  `impl_item` (named by its `type`), `mod_item`, `const_item`, `static_item`,
  `type_item` and `macro_definition` for Rust, `function_definition` and
  `class_definition` for Python. Depth is counted in definitions rather than blocks, so
  a `let` is not a level, and a language this build ships no grammar for is an empty
  panel that says so. It is a panel like the other two — the Panels menu moves it, and
  **Show outline** puts it up — and a row is a place: `Enter` puts the caret on the
  definition's line and gives the keys back to the buffer. The list is as of the last
  read rather than re-parsed per keystroke, and re-parsed by `App::tick` whenever
  `Document::revision` has moved — one parse a frame at most, which is the debounce
  the trade named in the source asked for.
- [x] **A real gutter and a real save (2026-11-01)** — `GET /v1/files` answers with
  `marks`, so the editor's gutter is the daemon's git rather than an empty patch, and
  `Ctrl-S` writes the buffer back through `PUT /v1/files` with the `etag` the read
  returned: a stale token is the daemon's `409`, and the answer's token becomes the new
  baseline (`Document::mark_saved`), which is what clears the title's `+`. A buffer that
  did not come from a file — the design pass's seed — says so rather than writing a
  version it does not have.
- [x] **Project map (2026-11-01)** — the agent writes the map of the workspace: what
  each area is for, which path it owns, and what it depends on, as
  `.acpilot/project-map.toml` — `updated`, then one `[[areas]]` block per area with
  `name`, `path`, `summary` and an optional `depends_on`. It is TOML (D23) because it
  is a document a person reads, corrects and reviews, and `.gitignore` names it as the
  one exception under `.acpilot/` so a wrong statement about the architecture is a diff
  somebody argues with. `crates/acpilot-proto/src/project.rs` carries `ProjectMap {
  path, written, updated?, areas }` and `MapArea { name, path, summary, depends_on? }`,
  plus `ProjectMap::area_for`, which answers the panel's only clever question — which
  area owns the open file — by the deepest `path` that is a prefix of it, compared
  segment by segment so `crates/tui` is not the parent of `crates/tui-tools`, with the
  earlier area winning a tie. `GET /v1/project/map` (`crates/acpilotd/src/project.rs`)
  parses the file where the workspace is rather than shipping it as text, so a remote
  workspace (P8) works; absence is `written: false` with no areas because an unmapped
  repository is a state and not a `404`, while a file that exists and does not parse is
  a `400` naming the file, because "no map" over a file sitting right there sends the
  person looking for the wrong problem. The panel (`Panel::ProjectMap`, in the Panels
  menu on either side and **Show project map**) lists areas in the agent's order, marks
  the open file's area and opens its summary, wraps that summary to the column, `j`/`k`
  choose, `Enter` reads a summary onto the status line, `r` re-reads, and the panel asks
  the daemon once when it comes up (or on `r`) rather than once a frame, because a
  document that changes when somebody asks the agent is not a view of moving state.
  Regeneration is still a prompt over the tree and the README — the panel reads the map
  rather than writing it, which is what keeps the agent the author.
  **Tests:** three in `acpilot-proto` (the deepest area owns a file, a name prefix is
  not a parent, an empty map matches nothing), three in the daemon module (absent is an
  empty answer, written order preserved with a leaf area, a bad file is a `400`) and
  four in the daemon's route tests through the router (absent, served in written order,
  the parse error naming the file, no workspace is a `409`), plus one in the TUI
  (the panel asking once, the label's status, the file's area marked, `Enter` reading a
  summary, `r` asking again, and an unwritten map saying so).
- [ ] **Wiki panel** — the agent builds a wiki about the codebase: one page per
  subsystem, written from the code and the map, kept in the workspace and served
  read-only in a pane. What makes it a wiki is that pages are linked and that a link
  to something nobody has written yet is a prompt to write it, so the panel needs a
  page list, a reader and a jump — not an editor, because the agent writes it.
- [x] **References panel (2026-11-01)** — every real use of the identifier under the
  caret. `acpilot_text::references::identifier_at` reads the word from the pane's own
  caret (the character before it first, because that is where the caret is after
  typing) and `uses` walks the parse tree keeping only leaves the grammar calls names —
  `identifier`, `field_identifier`, `type_identifier`,
  `shorthand_field_identifier` — so a comment is a `line_comment`, a string's inside is
  `string_content`, and neither can be a row however it is spelled. `GET
  /v1/files/references?q=` walks the workspace with the content search's own `walk`,
  reads the files under the same cap and NUL test, and skips a path no grammar parses
  rather than listing prose; it returns `Reference { path, line, column, text }` with a
  1-based character column (tree-sitter counts bytes) and the line's text so a row can
  be read before it is chosen. The parse is in the daemon because the text is there,
  which is the one new dependency it took: `acpilotd` now links `acpilot-text` and the
  four grammars the TUI already ships. `Shift-F12` or View → **Find References** puts
  the panel up and asks by name; the panel sits on either side from the Panels menu,
  `j`/`k` choose, `Enter` opens the file at the use and gives the keys back to the
  buffer, `Esc` returns them, and an answer about a name the caret has left is dropped
  by comparing the name, the way the two searches compare their queries. A language
  server's `textDocument/references` replaces the search where one runs (P7-4): scope is
  unresolved here, so two functions called `new` are one name. The list follows the
  caret: `App::follow_references` runs from `App::tick`, reads the word under the caret
  while the buffer holds the keys, and asks about a name that is still there on the
  next frame — the frame is the debounce, so a typed identifier costs no walks and one
  arrow into a word costs a single ask, while the previous rows stay up until the
  answer lands. The question is the word *and* the buffer's `revision`, so a use typed
  while the caret rests on the name re-lists without the caret moving. Between two words the list clears instead of naming a word the caret is
  beside, and nothing is asked while the keys are in another pane, which is what keeps
  `Enter` on a row from re-asking about the word the caret lands on.
  **Language servers (2026-11-01):** `GET /v1/files/references?q=&path=&offset=` asks a
  server first. `crates/acpilot-lsp/src/session.rs` is the protocol above the P0-7
  transport: `initialize` advertising `general.positionEncodings`, `didOpen`/`didChange`
  with the file the daemon reads, `textDocument/references` with `includeDeclaration`,
  and both `Location` and `LocationLink` answers accepted. `crates/acpilotd/src/lsp.rs`
  detects `rust-analyzer`, `pyright-langserver` and `typescript-language-server` on
  `PATH`, keeps one session per language, and believes an empty answer only once the
  session has answered with something or five seconds of quarter-second retries have
  passed — measured: rust-analyzer answers `[]` to a references request sent straight
  after `didOpen`, so the first question pays for the index. Rows keep their shape, the
  server's encoding is converted to a character column, and locations outside the
  workspace are dropped. The grammar search is now the `parse-references` feature
  (default on), so `--no-default-features` links no grammar at all — which is the point
  of this work. **The buffer travels with the question (2026-11-01):**
  `POST /v1/files/references` takes a `ReferencesRequest` — the name, the file, the
  caret's offset and the open file's own text — and the text is what the search runs
  over, for the server (opened as the document) and for the grammar fallback in place
  of that one file's disk read, so an edit nobody has saved is the text the panel is
  about. Nothing is written and every other file is still read where it is, because a
  client for a remote daemon does not have them. `GET`, with a name and no buffer, is
  unchanged.
  **Tests:** five in `acpilot-text` (the word under a caret and the one before it, a
  number not being an identifier, comment and string excluded with character columns
  counted past a multi-byte glyph, a keyword never a use, Python's own kinds, and a
  grammar with no names), one in the daemon (the definition and the call listed, the
  comment, the string and the `.md` not, with the empty and not-one-word queries), and
  one in the TUI (`Shift-F12` naming the word rather than a position, the answer filling
  the list, `Enter` asking for the file and remembering the line).
  **Stopped on the way out (2026-11-02):** a kept session is a kept process, and the
  router's drop was assumed to end it — it does not, because the terminal mirror and the
  settings watch each hold an `AppState` clone in a task that outlives `serve`, so the
  registry never reached zero and every daemon that had answered a references request
  left one `rust-analyzer` behind. `Servers::shutdown` drains the registry and stops each
  session concurrently with the protocol's `shutdown`/`exit` and a kill for one that will
  not take the hint; `main` calls it after `serve` returns and embedded mode calls it when
  its listener stops. Verified against a real daemon: `pgrep -P <daemon>` is empty after
  `SIGTERM`, where before it named the server.
  **Idle, and visible (2026-11-02):** `Servers::stop_idle` stops any session nothing
  has asked in `IDLE_TIMEOUT` (five minutes), swept every thirty seconds by a task
  `startup` spawns the way the terminal reaper is; the entry is removed rather than
  emptied, so the next question starts a fresh server instead of finding a hole where
  one used to be. `GET /v1/lsp/servers` serves the rows `LspServerSummary` already
  described — one per language this build can start, running or stopped, with the
  negotiated `encoding` and `round_trip_ms` for the last references call that answered
  — and the TUI reports them on its status line from the palette's `LSP status` row.
  **Tests:** two in `acpilotd/tests/lsp_status.rs` that need no server (four rows, all
  stopped, no encoding; the route and its summary in the OpenAPI document) and one
  ignored one against `rust-analyzer` (asked, counted with a round trip, stopped by a
  zero idle, and started again by the next question).
