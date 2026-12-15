---
type: "Decision"
title: "ADR 0017: The Forge pin, and what the shim waits for"
description: "ADR 0017: The Forge pin, and what the shim waits for."
tags: [decisions, adr, forge]
sources:
  - id: history
    resource: "https://github.com/skamansam/acpilot/blob/main/docs/adr/0017-forge-pin-and-catalog.md"
    title: "The historical copy in docs/"
generated:
  by: "codebuff/deepseek-v4.1-flash"
  at: "2026-12-12T18:00:00Z"
---
- **Status:** accepted
- **Date:** 2026-12-12
- **Deciders:** project maintainers
- **Amends:** ADR 0016 §Consequences
- **Relates to:** ADR 0009, gpui-forge#193, acpilot#435, acpilot#436, acpilot#437

## Context

ADR 0016 left the Forge dependency out of the graph. Its reason was narrow. The
gpui-forge crates carried no `license` field, so `cargo deny` could not clear a git
source.

That reason is gone. gpui-forge 1.1.2 sets `license = "Apache-2.0"` in the workspace
manifest, so every crate inherits it (gpui-forge#193). The tree also follows semver
from 1.0, so a dependency on 1.x cannot break on a release bump.

Two constraints still shape the work. A `rev` pins a release, because `deny.toml`
requires one and a tag can move. And a renderer needs a host on Forge's own gpui,
which is the window's move (ADR 0016 §5).

## Decision

### 1. Pin the schema crate, not the runtime

`forge-spec` is the document model, the Forge YAML parser and the catalog parser. It
links no graphics stack. The workspace pins it by `rev`, at the 1.1.2 commit.

`gpui-forge-runtime` enters the graph behind the `forge` feature of
`acpilot-widgets`, at the same `rev`. It brings `gpui-kit` and `gpui-pre`, so it is
off by default, and only CI's `forge` job builds it.

### 2. The allow-list names the org

`deny.toml` allows the `skamansam` org beside `zed-industries`. cargo-deny takes an
org and not one URL, so the org goes in. `required-git-spec = "rev"` still forbids
tracking a branch.

### 3. Forge's own parser checks the catalog

`forge-spec` is a dev-dependency of `acpilot-widgets`. A test parses the embedded
manifest through `forge_spec::catalog::from_yaml` and asserts that both elements
survive. The workspace gate therefore reads the catalog with the compiler's own types
on every pass, and the crate's published graph holds no Forge crate.

### 4. The shim draws the transcript and names the terminal's gap

`acpilot-widgets` carries `forge_library::AcpilotLibrary` behind the `forge`
feature. It registers the alias, parses the catalog once, and renders
`acpilot.Transcript` from the rows it reads through `ForgeView::state()`.

`acpilot.Terminal` returns `None`. Its bytes arrive correctly through the relay, and
the host feeds them with `feed_term_frame`. What is missing is a handle to the
emulator, which sits in a private `term_panes` map. gpui-forge#194 asks for that
accessor. A shim that guessed at it would not compile, and one that drew its own
grid would be a second terminal.

## Consequences

- `cargo deny` clears the Forge source now. A later bump cannot hide a licence change
  or a renamed branch behind a working build.
- The catalog cannot drift from its schema. A prop the parser rejects fails the test
  that reads it.
- `acpilot.Terminal` still draws nothing in a Forge document. gpui-forge#194 names
  the accessor that would let it, rather than leaving the first host to find out.
- A feature that nothing builds rots. CI's `forge` job runs `cargo xtask
  forge-check`, which lints and tests the feature on every pull request.
- The default workspace build still compiles no graphics stack. `forge-spec` holds
  schema types only, and `gpui-forge-runtime` waits behind the `forge` feature.

## Alternatives considered

- **Pin `gpui-forge-runtime` for every build.** Rejected: it adds the graphics stack
  to the default gate for code only a host runs. The `forge` feature and its CI job
  keep the cost where it is paid.
- **Wait for a 1.1.x tag.** Rejected: the licence is in the release commit already,
  and a `rev` is the pin that `deny.toml` requires.
- **Read the catalog with a second parser.** Rejected: the compiler's parser is the
  one that checks a document, so a second one could accept what it refuses.
