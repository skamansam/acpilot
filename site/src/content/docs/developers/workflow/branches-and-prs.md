---
type: "Playbook"
title: "Branches, PRs and commits"
description: "The branch shapes, the PR bodies and the merge order that this repository requires."
tags: [workflow, git, pull-requests]
sources:
  - id: howto
    resource: "https://github.com/skamansam/acpilot/blob/main/docs/git-howto.md"
    title: "ACPilot Git Workflow"
  - id: ci
    resource: "https://github.com/skamansam/acpilot/blob/main/.github/workflows/ci.yml"
    title: "The CI workflow"
  - id: contributing
    resource: "https://github.com/skamansam/acpilot/blob/main/CONTRIBUTING.md"
    title: "Contributing"
generated:
  by: "codebuff/deepseek-v4.1-flash"
  at: "2026-12-05T10:20:00Z"
---

Work happens on an item branch under a phase branch, and both names carry a
number.[^howto] A branch name without its number is invalid.

| Branch | Pattern | Example |
| --- | --- | --- |
| Main | `main` | `main` |
| Phase | `phase/<N>-<slug>` | `phase/2-core-pilot-loop` |
| Item | `item/<N>.<seq>-<issue>-<slug>` | `item/2.3-47-session-persistence` |

A phase branch is the trunk of one phase, and its pull request targets `main`.
An item branch sits on the branch beneath it, never on `main`, and its pull
request targets that branch.[^howto]

## Commits

Every commit is a Conventional Commit whose description starts with a gitmoji:
`type(scope): ✨ description`. The scope is a noun for the area of the code, and
the ticket number goes in a footer rather than in the scope. A commit under
72 characters, with `Refs #<issue>` while the work continues and `Closes
#<issue>` on the commit that finishes it.[^howto]

The emoji sits after the colon so that tools which parse Conventional Commits
still see the type first.[^howto]

## Merging

Each item lands in the phase branch as one squashed commit. A merge commit lands
the phase in `main`, so the phase boundary stays visible in history. A squash
subject and a merge subject both follow the commit format, and both carry the
closing keywords.[^howto]

A merge commit is the only accepted shape for a pull request. Force-pushing a
pushed branch is forbidden. Rebasing one is forbidden too. So is a merge that keeps
one side's tree, because it records the base as merged and drops that side's
work.[^contributing] `cargo xtask history-check` fails on that shape. The `history`
CI job runs it.[^ci]

## The shape CI checks

The `phase` job walks the parent chain of an item's issue, so an item whose issue
hangs off no phase, or off another phase, fails. `ci.yml` names
`docs/git-howto.md` §3.2, §5.2 and §7.2 as the rules it enforces, and it checks
the branch name of the pull request against them.[^ci]

[^howto]: ACPilot Git Workflow
[^ci]: The CI workflow
[^contributing]: Contributing
