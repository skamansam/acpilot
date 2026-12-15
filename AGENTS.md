# Notes for coding agents

This is the short version, written for an agent that is about to change this
repository. `CONTRIBUTING.md` is the authority on the gate and the conventions,
and `README.md` explains what the product is. When this file and those disagree,
they win.

<!-- gstack:begin harness-routing -->
## gstack skills

gstack installs its engineering workflows at ../gstack.
For a coding, review, test, plan or release task, read ../gstack/SKILL.md, and
pick the one skill whose line matches. Then read that skill's SKILL.md and follow
it step by step. Run its Preamble command first. Load nothing else up front.
<!-- gstack:end harness-routing -->

This file's own sections still apply: the routing block is about which workflow
to run, not about which documents describe this codebase.

**Git work follows `site/src/content/docs/developers/workflow/branches-and-prs.md`.** It
is the authority on branch names, PR
titles and bodies, commit messages and the stack merge order. Re-read it whenever the
repository state looks wrong.

### When to use which skill

- Bug, failing test, panic, or wrong output: `investigate` (root cause before any fix).
- Done with a change, before calling it finished: `verify`, then `review` on the diff.
- New feature or vague idea: `spec`. For a non-trivial design, run `plan-eng-review` before you write code.
- Ready to open a PR: `ship`.
- Code touching auth, input parsing, `unsafe`, FFI, or network boundaries: `cso`.
- Web UI work: `qa` to exercise it in a real browser, `design-review` for visual polish,
  `benchmark` for page performance. Use the `browse` skill for all web browsing.
- Don't use skills for one-line edits or questions about the code.

### Rust checks (what `verify` and `ship` must run)

- Gate: `cargo xtask check` — the commands CI runs, in one call (fmt, clippy, the
  workspace nextest, the P0-5 probe and the web UI). `--no-web` when Node is not
  the point.
- Format: `cargo fmt --all -- --check`
- Lint: `cargo clippy --workspace --all-targets -- -D warnings`
- Docs facts: `python3 scripts/docs-facts.py` — each page's phase pill against
  `TODO.md`, the API page's route lists, and every other `/v1` route a page
  names against the daemon's router. `cargo xtask check` and the commit hook
  run it.
- Test: `cargo nextest run --workspace` (fall back to `cargo test --workspace`)
- Run the gate at workspace level. `-p <crate>` alone can pass where the workspace fails.
  `cargo nextest` does not run doctests, which is why CI has a separate
  `docs`-feature job.

### Web checks

- `cargo xtask web-check` is the whole list. It runs `npm ci` when
  `web/node_modules` is missing, then `npm run check` (svelte-check: types and
  accessibility) and `npm test`. After that come the live test against a built
  `acpilotd`, and the e2e test in Chromium against `acpilot serve` and the mock
  agent (`npx playwright install chromium` once). It ends with `npm run build` and
  a comparison of the rebuilt page with the committed one.
- Never `npm install` unless the task is changing dependencies.

## Read these first

| File | Why |
| --- | --- |
| `TODO.md` | The plan text. Every task has a code (`P2-7`, `XT-1`) that is also a commit reference and an issue title. The **ACPilot Roadmap** project is the source of truth for a ticket's state. A task can be half-done, with its `Open:` list at the bottom. |
| `CONTRIBUTING.md` | The gate, the test rules, the platform rule, commits and releases. |
| `site/src/content/docs/developers/workflow/branches-and-prs.md` | Branch names, PR titles and bodies, commit format and the stack merge order. |
| `README.md` §3 and §6 | The process model and the crate list. Read §3 before touching anything that crosses a process boundary. |
| `site/src/content/docs/developers/decisions/` | Decisions that bind this codebase. An ADR is superseded, never edited. |
| `site/src/content/docs/developers/measurements/` | Measurements with numbers. A change that contradicts one needs a new number, not an adjective. |
| `site/src/content/docs/developers/` | Developer knowledge in Open Knowledge Format: the gate, the release pipeline, the credentials, the conventions. Read its `index.md` first. |

## The gate

```bash
cargo xtask check          # what CI runs: fmt, clippy -D warnings, nextest, the probe, the web UI
cargo xtask check --no-web # the Rust-only loop, when Node is not the point
```

- `cargo nextest run --workspace --no-fail-fast` is the test command, not
  `cargo test --workspace`. Focused runs are `cargo test -p <crate> --test <name>`
  or `cargo test -p <crate> <filter>`.
- `prek install` writes the commit hook, which runs the same commands. Do not use
  `git commit --no-verify`. The same failure is waiting in CI.
- A route that lands moves out of `site/src/content/docs/flight-deck/api.md`'s
  `Planned` table and into `Today`. `python3 scripts/docs-facts.py` fails until it
  does, and it fails the other way for a route listed that does not exist. It
  also fails for a stale route named on any other page, with or without a
  method.
- A wire change also moves `crates/acpilot-proto/tests/snapshots/openapi_snapshot__openapi.snap`:
  regenerate with `INSTA_UPDATE=always cargo test -p acpilot-proto` and review the
  diff. `crates/acpilot-proto/tests/wire_contract.rs` is a contract, not coverage —
  do not weaken it.
- Anything under `web/` needs `cargo xtask web-build`, and the regenerated
  `crates/acpilot-web/assets/index.html` goes in the same commit.
- Anything that changes a pane, a key or a theme token needs `cargo xtask showcase`,
  and the regenerated `crates/acpilot-showcase` JSON goes in the same commit.
- `cargo xtask check` also cross-checks `acpilot-host` for Windows and macOS, and
  runs the P0-5 probe, which is not a workspace member.

## Developer knowledge (OKF)

`site/src/content/docs/developers/` is an Open Knowledge Format bundle published at
`/developers/`. It records how the repository is built, checked and released, which
is the knowledge that used to live only in `docs/`, `CONTRIBUTING.md` and this file.

Read its `index.md` before a release, a CI change or a convention question. Update
it when you learn something a later agent would otherwise repeat, and update the
file the concept cites. A concept that cites a file which no longer says that is
worse than no concept, because a reader trusts it.

- One concept per file, with frontmatter: `type`, `title`, `description`, `tags`,
  `sources`, `generated`.
- Cite a claim with a footnote whose label is a `sources[].id`.
- Never add a `verified` entry that a person did not make. A missing entry means
  unverified, which is the honest state of a document an agent wrote.
- The sidebar lists the directory (`autogenerate` in `site/astro.config.mjs`), so a
  new concept needs one edit, not two.
- No nested `index.md`: Starlight needs a `title` on every page, and OKF forbids
  frontmatter on a nested index. The bundle root `index.md` carries the map instead.
- `log.md` cannot live here for the same reason, so the change record is
  `changelog.md`, typed `Change Record`. Add a dated entry to it when you add or
  rewrite a concept.
- Run the validator after a change, when the `okf-generate` skill is present:
  `python3 ~/.claude/skills/okf-generate/scripts/validate.py site/src/content/docs/developers`

## Where code goes

| Change | Crate |
| --- | --- |
| Wire shape, a field, an enum variant | `acpilot-proto` |
| A domain rule, an error class | `acpilot-core` |
| Agent behaviour, ACP session, PTY adapter, permissions | `acpilot-agent` |
| Filesystem, processes, PTYs, SSH, WSL | `acpilot-host` |
| Routes, SSE, sessions, persistence, language servers | `acpilotd` |
| Anything a person sees | `acpilot-cli`, `acpilot-tui`, `acpilot-gui`, `web/` |
| The contract a client reads | `crates/acpilot-client` |

Domain logic does not go in a UI crate, and UI concerns do not go in the daemon.
If the TUI cannot do something, the GUI must not be able to either.

## Rules that will bite you

- **`cfg` naming an operating system only under a crate's `src/platform/`.** One
  file per platform, same signature. `crates/acpilot-host/tests/platform_boundary.rs`
  fails the build otherwise.
- **No `unsafe`.** It is forbidden at the workspace level. A job object on Windows
  is not a reason to add it.
- **No force pushes, no `-s ours` merges, no rebase of a pushed branch.** A merge that
  keeps one side's tree records the base as merged and drops its work. No later
  merge can conflict over what went missing. `cargo xtask history-check` fails on it,
  and CI's `history` job runs it.
- **A new dependency needs a sentence** on why the existing ones do not do the job,
  plus a clean `cargo deny`.
- **`agents.toml` is schemad.** The published schema is
  `site/public/schema/agents-v1.json`, generated from the loader's own types and
  frozen once shipped. A new *field* is an `agents-v2.json` decision, not a patch.
- **The UI copy is not the contract.**
  `site/src/content/docs/developers/reference/api.md`, `site/src/content/docs/` and
  `site/src/content/docs/developers/measurements/` describe behaviour. If you change the behaviour and leave them
  saying the old thing, the change is not finished.
- **A probe answers one question and is deletable.** Its numbers go in
  `site/src/content/docs/developers/measurements/<topic>.md`. See CONTRIBUTING §Probes.
- **Tests are not the place to make a claim true.** A failing test is the finding.

## Working a ticket

1. Read the task in `TODO.md` and every document it cites. A task's code and its
   `Open:` list are usually more current than the prose above it.
2. Write the test that says the behaviour exists, then make it pass. Unit tests
   sit in `#[cfg(test)]` beside the code. Anything that crosses a process, file or
   wire boundary gets an integration suite in `crates/<crate>/tests/`.
3. Update `TODO.md`: tick the box, add a `Result:` paragraph saying what shipped
   and — in an `Open:` line — what deliberately did not. A tick with no result is a
   claim nobody can audit.
4. Update the documents the change invalidates. That includes the TUI and desktop
   pages under `site/src/content/docs/` when a key or a pane changes.
5. Run the gate, commit, push, and watch CI to green:
   ```bash
   cargo xtask check
   git commit -m "area: what changed, in one line

   Why it changed, and the failure it prevents."
   git push origin <branch>
   gh run watch --exit-status
   ```
   The user's standing rule is **commit and push after every finished ticket**, and
   do not report a ticket done while its run is red.

## Commands worth keeping

```bash
cargo xtask run tui -- .              # daemon + TUI, building both
cargo run -p acpilot-cli -- tui --demo # the whole shell on seeded data, no daemon
cargo xtask run daemon                # the backend alone, for a debugger
cargo xtask dev                       # daemon + Vite over the web UI
cargo xtask gui-check                 # the desktop shell's lint, link and tests
curl -s --unix-socket "$XDG_RUNTIME_DIR/acpilot/acpilot.sock" http://localhost/v1/health
```

LSP tests and the PTY-agent tests that need a real tool are `#[ignore]`d on
purpose: `cargo test -p acpilot-lsp --test session -- --ignored` runs them on a
machine with `rust-analyzer`. Do not un-ignore them for a CI runner that does not
promise the tool.

## Writing the code

- `rustfmt` is authoritative. Import order is std, then external, then crate.
- Comments explain intent and the failure they prevent. A comment that restates the
  next line is noise. The comment that explains why the obvious approach was wrong
  is the most valuable thing in the file.
- Match the surrounding module's tone and its habit of justifying a refusal.
- Prefer editing an existing module to adding a parallel one.

## Documentation

Use the `documentation-writer` skill for every change to the website or to any other
documentation in this repository. That covers `site/src/content/docs/`, `docs/`,
`README.md`, `CONTRIBUTING.md`,
`site/src/content/docs/developers/reference/api.md`, and the help text a person reads.

Load the skill before you write, and name the Diátaxis quadrant the page belongs
to:

| Quadrant | The reader wants | Where it lives here |
| --- | --- | --- |
| Tutorial | to learn by doing | `ground-school/installation`, `first-flight` |
| How-to guide | to finish one task | `flight-deck/update`, `systems/hosts`, `safety/` |
| Reference | to look a fact up | `reference/`, `flight-deck/cli`, `flight-deck/api`, `developers/reference/api` |
| Explanation | to understand why | `systems/`, `ground-school/design`, `site/src/content/docs/developers/decisions/`, `site/src/content/docs/developers/measurements/` |

- One page, one quadrant, one reader. Split a page that teaches, instructs and
  specifies at once instead of growing it.
- State the type, audience, goal and scope before you write. A page with no named
  reader is a page nobody reads.
- For a new page, propose the outline first and wait for approval before writing
  the body, as the skill asks.
- The skill governs shape and structure. STE governs the sentences.

## Prose style

Use the `asd-ste100` skill for every new or changed piece of prose. This rule
covers code comments, documentation, commit messages, PR descriptions, manuals
and docs.

- Use STE-flavored mode for explanatory prose. Keep sentences at or below 25
  words. Use active voice and simple tenses. Do not use semicolons.
- Use Strict mode for error messages, tool descriptions and instructions another
  agent must parse.
- Preserve facts, conditions, hedges and technical terms. Do not add a claim the
  source did not make.
- Apply this rule when you touch text. Do not rewrite existing prose only to
  apply this rule. The `ste` hook lints the prose a commit adds, so a file that
  already breaks a rule does not block a new paragraph.
