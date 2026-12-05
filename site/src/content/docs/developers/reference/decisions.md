---
type: "Reference"
title: "Decisions"
description: "The architecture decision records this repository holds, and what each one decided."
tags: [decisions, adr]
sources:
  - id: adr
    resource: "https://github.com/skamansam/acpilot/tree/main/docs/adr/"
    title: "The architecture decision records"
  - id: contributors
    resource: "https://github.com/skamansam/acpilot/blob/main/CONTRIBUTING.md"
    title: "Contributing"
generated:
  by: "codebuff/deepseek-v4.1-flash"
  at: "2026-12-05T10:20:00Z"
---

An architecture decision record holds one decision, its reasons and the
alternatives it rejected. An accepted record is immutable: a later decision
supersedes it rather than editing it, so the file keeps saying what people agreed
at the time.[^contributors]

A change that is hard to reverse needs its record first. That covers a process
model, a protocol shape and a storage layout. Code is cheap to change, and a
promise to users is not.[^contributors]

## The records

| Record | The decision |
| --- | --- |
| 0001 | Record architecture decisions, and where those records live |
| 0002 | Local models, the model lab, and remote ACP drivers |
| 0003 | Extensions are data first |
| 0004 | One daemon per user, spawned on demand. Projects are workspaces |
| 0007 | One database per profile, and a small global index |
| 0009 | The desktop shell uses gpui 0.2.2, pinned exactly |
| 0010 | An install records how it arrived, and only some copies may replace themselves |
| 0011 | A release is cargo-dist's artifacts, signed |
| 0012 | Profile inheritance layers settings, not credentials |
| 0013 | One daemon per person, and a JWT for every listener the person is not sitting at |
| 0014 | Language servers come from a signed catalog, installed by hand |
| 0015 | Language servers stay on the workspace host |

Each record is a file under `docs/adr/`, named for its number and its subject. The
authors withdrew a number missing from the table before they accepted it, so the
directory does not hold it.[^adr]

[^adr]: The architecture decision records
[^contributors]: Contributing
