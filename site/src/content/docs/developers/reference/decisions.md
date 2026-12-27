---
type: "Reference"
title: "Decisions"
description: "Every architecture decision record, as a concept in this bundle."
tags: [decisions, adr]
sources:
  - id: history
    resource: "https://github.com/skamansam/acpilot/tree/main/docs/adr/"
    title: "The historical copies in docs/adr"
generated:
  by: "codebuff/deepseek-v4.1-flash"
  at: "2026-12-05T11:00:00Z"
---

An architecture decision record holds one decision, its reasons and the alternatives it
rejected. An accepted record is immutable: a later decision supersedes it rather than
editing it, so the record keeps saying what people agreed at the time.

These concepts are the working copies. `docs/adr/` keeps the versions that were
accepted, and each concept names its original file under `sources`.

| Record | The decision |
| --- | --- |
| [0001](../../decisions/0001-record-architecture-decisions/) | Record architecture decisions |
| [0002](../../decisions/0002-local-models-and-the-model-lab/) | Local models, the model lab, and remote ACP drivers |
| [0003](../../decisions/0003-extensions-are-data-first/) | Extensions are data first |
| [0004](../../decisions/0004-daemon-centric-process-model/) | One daemon per user spawned on demand, with projects as workspaces |
| [0007](../../decisions/0007-profiles-isolation-and-storage/) | One database per profile, and a small global index |
| [0009](../../decisions/0009-gui-framework/) | GUI framework: gpui 0.2.2, pinned exactly |
| [0010](../../decisions/0010-install-provenance/) | An install says how it was installed, and only some may replace themselves |
| [0011](../../decisions/0011-release-artifacts/) | A release is cargo-dist's artifacts, signed |
| [0012](../../decisions/0012-profile-inheritance/) | Profile inheritance layers settings, not credentials |
| [0013](../../decisions/0013-authentication-one-daemon-per-person/) | One daemon per person, and a JWT for every listener the person is not sitting at |
| [0014](../../decisions/0014-language-server-catalog/) | Language servers come from a signed catalog, installed by hand |
| [0015](../../decisions/0015-language-servers-stay-on-the-workspace-host/) | Language servers stay on the workspace host |
| [0016](../../decisions/0016-forge-shell-and-semantics/) | Forge builds the shell, acpilot keeps the semantics |
| [0017](../../decisions/0017-forge-pin-and-catalog/) | The Forge pin, and what the shim waits for |
| [0018](../../decisions/0018-forge-ratatui-base-hosts-the-tui/) | Forge's ratatui base hosts the TUI |

A number missing from the table was withdrawn before it was accepted, so neither
directory holds it.
