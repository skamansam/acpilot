---
type: "Playbook"
title: "The gate"
description: "The commands a change must pass, what each one proves, and why a focused test is not the gate."
tags: [orientation, ci, tests]
sources:
  - id: agents
    resource: "https://github.com/skamansam/acpilot/blob/main/AGENTS.md"
    title: "Notes for coding agents"
  - id: contributing
    resource: "https://github.com/skamansam/acpilot/blob/main/CONTRIBUTING.md"
    title: "Contributing"
  - id: ci
    resource: "https://github.com/skamansam/acpilot/blob/main/.github/workflows/ci.yml"
    title: "The CI workflow"
generated:
  by: "codebuff/deepseek-v4.1-flash"
  at: "2026-12-05T10:20:00Z"
---

The gate is `cargo xtask check`. It runs the commands CI runs, in one call:[^agents]

- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- the workspace nextest run
- the P0-5 probe
- the web UI check
- the docs facts check

`cargo xtask check --no-web` is the Rust-only loop for a machine that has no Node.

Run the gate at workspace level. A run of `-p <crate>` can pass where the
workspace fails, and the CI job runs the workspace.[^agents]

## What each check proves

| Check | The question it answers |
| --- | --- |
| `cargo fmt --all -- --check` | Does the tree match the formatter? |
| `cargo clippy --workspace --all-targets -- -D warnings` | Is there a lint, promoted to an error? |
| `cargo nextest run --workspace` | Does every test pass, doctests aside? |
| `cargo test --workspace` | Does a doctest pass, which nextest does not run? |
| `cargo xtask history-check` | Did a merge drop one side's work? |
| `python3 scripts/docs-facts.py` | Does a page's phase pill match `TODO.md`, and does the API page list the routes the router serves? |
| `cargo xtask web-check` | Does the web UI pass svelte-check, its tests, the live test and the e2e run, and does a rebuild match the committed page? |

The commit hook runs the same commands. Do not use `git commit --no-verify`: the
same failure is waiting in CI.[^agents]

## The CI jobs

CI runs `check` on Linux, macOS and Windows, plus `web`, `gui`, `probes`,
`frame-budget`, `resources`, `deny`, `docs`, `history`, `ste`, `phase` and
`facts`. The `required` job fails unless each of those succeeded, and the ruleset
asks for the name `required checks` on a pull request.[^ci]

The `required-branch` job carries the same assertion under the name `required
checks (branch)`, for a push to `main` and a manual run. A job publishes its name
in every run, whatever its `if:` says, so the pull-request gate needs a name of
its own.[^ci]

## A focused test is not the gate

A focused run such as `cargo test -p acpilotd --test auth` answers a narrower
question, and it is the right tool while you work. It does not replace the gate. It
compiles one target and runs one suite. It checks neither the prose nor the facts
pages.[^agents]

[^agents]: Notes for coding agents
[^contributing]: Contributing
[^ci]: The CI workflow
