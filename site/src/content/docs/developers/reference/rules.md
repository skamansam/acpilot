---
type: "Reference"
title: "Rules that will bite you"
description: "The conventions this repository enforces, each with the check that fails without it."
tags: [conventions, safety, tests]
sources:
  - id: agents
    resource: "https://github.com/skamansam/acpilot/blob/main/AGENTS.md"
    title: "Notes for coding agents"
  - id: contributing
    resource: "https://github.com/skamansam/acpilot/blob/main/CONTRIBUTING.md"
    title: "Contributing"
  - id: boundary
    resource: "https://github.com/skamansam/acpilot/blob/main/crates/acpilot-host/tests/platform_boundary.rs"
    title: "The platform boundary test"
generated:
  by: "codebuff/deepseek-v4.1-flash"
  at: "2026-12-05T10:20:00Z"
---

Each rule here has a check behind it, so a review does not have to remember it.

| Rule | What fails without it |
| --- | --- |
| No `unsafe`, at workspace level | The build refuses it |
| An operating system under `cfg` only inside a crate's `src/platform/`, one file per platform with the same signature | `crates/acpilot-host/tests/platform_boundary.rs` |
| A new dependency needs a sentence on why the existing ones do not do the job | `cargo deny`, and the review |
| No force push, no `-s ours` merge, no rebase of a pushed branch | `cargo xtask history-check`, run by the `history` CI job |
| A published schema is frozen once shipped. A new field is a new schema file | The loader's own types, and `site/public/schema/` |
| A test is not the place to make a claim true | The review: a failing test is the finding |

The platform rule has a reason. A `cfg` that names an operating system anywhere
else spreads one behaviour across many modules. The boundary test keeps each
platform's difference in one file with one signature.[^agents][^boundary]

## Dependencies

A new dependency also needs a clean `cargo deny`, which runs in CI as the `deny`
job. The workspace already answers the common needs. The sentence that explains why
those crates do not do the job is the point of the rule, not the paperwork.[^agents]

## Tests

The suite states behaviour that exists. A test written to make an assertion pass
only moves the problem into the test. Where the assertion is uncertain, the honest
form is a test that fails and records what the code does today.[^contributing]

[^agents]: Notes for coding agents
[^contributing]: Contributing
[^boundary]: The platform boundary test
