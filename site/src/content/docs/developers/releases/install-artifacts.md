---
type: "Reference"
title: "Install artifacts"
description: "What an installer leaves behind, where it records how a copy arrived, and what a release checks before it publishes."
tags: [releases, installers, checksums]
sources:
  - id: adr10
    resource: "https://github.com/skamansam/acpilot/tree/main/docs/adr/0010-install-provenance.md"
    title: "ADR 0010: install provenance"
  - id: adr11
    resource: "https://github.com/skamansam/acpilot/tree/main/docs/adr/0011-release-artifacts.md"
    title: "ADR 0011: a release is cargo-dist's artifacts, signed"
  - id: dist
    resource: "https://github.com/skamansam/acpilot/blob/main/dist-workspace.toml"
    title: "The cargo-dist configuration"
  - id: check
    resource: "https://github.com/skamansam/acpilot/blob/main/scripts/check-release-artifacts.sh"
    title: "The artifact check"
  - id: mark
    resource: "https://github.com/skamansam/acpilot/blob/main/xtask/src/main.rs"
    title: "The dist task"
generated:
  by: "codebuff/deepseek-v4.1-flash"
  at: "2026-12-05T10:20:00Z"
---

`acpilot update` replaces the program it is running only when the copy may replace
itself. The evidence is a marker that says how the copy arrived, and the installer
is what writes that marker.[^adr10]

Every archive carries `install.json`, and `dist-workspace.toml` includes it in the
packaging step. The installer unpacks the archive into a temporary tree and
deletes the tree, so the marker inside the archive would disappear with it. The
task therefore writes the marker into the installer itself.[^dist][^mark]

| Installer | Where it writes the marker |
| --- | --- |
| Shell | `${XDG_DATA_HOME:-$HOME/.local/share}/acpilot/install.json` |
| PowerShell | `%LOCALAPPDATA%\acpilot\install.json` |
| Homebrew | `bin/install.json` beside the linked binary, written by the formula |

The two paths agree with `acpilot_host::install`, which reads that location last.
A copy the script installed may update itself, and a binary that somebody copied
by hand still may not.[^mark]

## Checksums in the installers

The shell installer carries a digest per archive, which dist renders from the
`*-dist-manifest.json` an archive job uploads beside the archive. A run with no
manifest produces an installer with no digests, and `cargo xtask dist` now fails
rather than writing one.[^mark]

dist's PowerShell template unpacks a download without hashing it. The task therefore
writes a digest table into the script, and a `Get-FileHash` check ahead of the
unpack. A run with no sidecar for an archive it would ship fails there.[^mark]

## The outer check

`scripts/check-release-artifacts.sh` reads the set the release uploaded and asserts
four things:[^check]

- each archive matches its `.sha256`
- each `.tar.gz` and `.zip` lists `install.json`
- each shell installer carries a digest for as many archives as the build holds for
  its program
- each PowerShell table carries the published digest of every one of them

The `artifacts` job runs it, and `publish` waits for that job. The build-time guard
cannot see an archive that lost its marker or an upload that lost a sidecar, and
this job can.[^check]

[^adr10]: ADR 0010: install provenance
[^adr11]: ADR 0011: signed cargo-dist artifacts
[^dist]: The cargo-dist configuration
[^check]: The artifact check
[^mark]: The dist task
