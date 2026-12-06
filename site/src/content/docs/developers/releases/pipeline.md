---
type: "Reference"
title: "The release pipeline"
description: "How a merged pull request becomes a version, and which job gates each step of it."
tags: [releases, ci, dist]
sources:
  - id: release
    resource: "https://github.com/skamansam/acpilot/blob/main/.github/workflows/release.yml"
    title: "The release workflow"
  - id: version
    resource: "https://github.com/skamansam/acpilot/blob/main/.github/scripts/next_version.py"
    title: "Next version"
  - id: dist
    resource: "https://github.com/skamansam/acpilot/blob/main/dist-workspace.toml"
    title: "The cargo-dist configuration"
  - id: cliff
    resource: "https://github.com/skamansam/acpilot/blob/main/cliff.toml"
    title: "The changelog configuration"
  - id: changelog
    resource: "https://github.com/skamansam/acpilot/blob/main/scripts/changelog.sh"
    title: "The changelog script"
generated:
  by: "codebuff/deepseek-v4.1-flash"
  at: "2026-12-05T10:20:00Z"
---

The release workflow runs on a push to `main`. It reads the labels of the merged
pull request rather than a version in a file. `breaking` or `major` gives a major
version. `feature` or `enhancement` gives a minor one. `bug`, `docs`, `chore` and
the rest give a patch. The label `skip-release` publishes nothing.[^release]

The task cannot look at `pull_request: closed`, because a token on a pull request
from a fork cannot publish. It reads the merge commit's labels through
`commits/<sha>/pulls` instead, which works for a merge commit and a squash
merge.[^release]

## The jobs

| Job | What it does |
| --- | --- |
| `version` | Reads the labels, and sets `publish=true` only for a tag that does not exist yet |
| `archives <triple>` | Builds one target's archives on the runner of that architecture, and uploads each archive with its `.sha256` and the `*-dist-manifest.json` |
| `notes` | Renders the section this tag publishes, and keeps it as this run's artifact |
| `installers` | Builds the shell and PowerShell installers, the formula and the SBOMs once for the release |
| `artifacts` | Reads the uploaded set back and refuses a set whose installers verify nothing |
| `homebrew` | Installs both formulae with Homebrew on a macOS runner, and reads the marker and the `acpilot update` answer |
| `tap` | Pushes the formulae to `skamansam/homebrew-tap` before the release exists |
| `publish` | Signs and pushes the tag, creates the release, and starts the docs deploy |

The `installers` job needs `archives`, because dist renders an installer's
checksums from the manifest an archive job uploads beside its archive. A job that
starts first finds no checksums and writes an installer that trusts the transport,
which is the failure `v0.2.7` shipped.[^release]

## The artifacts are cargo-dist's

`cargo xtask dist` is the only thing that packages anything. It runs
`--artifacts local` once per target on that target's runner, and `--artifacts
global` once for the installers, the formula and the SBOMs. Nothing in the
workflow edits an archive, because an edited archive no longer matches the
checksum baked into the installer built from it.[^release]

A release ships three archives per platform rather than one tarball, because
cargo-dist packages one package per archive. The installers put every program in
the same `bin` directory, which is where `acpilot` looks for the daemon it
spawns.[^dist]

The version comes from the labels, and cargo-dist names a release after
`Cargo.toml`. `cargo xtask dist --release-version` therefore rewrites the tag in
the installers and the formula after dist writes them, since dist refuses a
`--tag` that disagrees with the manifest.[^dist]

## The signed tag

`gh release create` makes a lightweight tag. That is a name for a commit and
nothing more.[^release] `publish` therefore makes the tag itself, annotates it, and
signs it with the release key. It verifies that signature before it pushes. Then it
publishes with `--verify-tag`, so `gh` uses that tag rather than making one. One
key signs every archive's `.sha256` and the tag. The public key a binary carries
answers both questions. `signing-key.md` has the command that verifies a tag.

## When a run stops after the tag

`publish` pushes the tag and then creates the release, so a run can stop between
the two. The notes are this run's artifact, so rerun the failed `publish` job and it
publishes without rendering them again. A fresh run sees the tag and publishes
nothing, because the tag already names a version. Finish the release from the run
that made the tag.

## The changelog

`CHANGELOG.md` is generated, not written by hand. `cliff.toml` decides its shape
and `scripts/changelog.sh` renders it.[^cliff] A commit's prefix decides its
section, so a `feat` commit lands under Added and a `fix` commit under Fixed. The
gitmoji after the prefix is dropped, because a reader does not need it.

`scripts/changelog.sh` rewrites the whole file from the tags and from the commits
after the last one. `scripts/changelog.sh notes vX.Y.Z` prints the section that
one tag would publish.[^changelog] The `publish` job installs git-cliff and runs
that second command. It passes the tag the run is about to create. So the release
body and a local preview are the same text.

A merge commit never appears. Git says which commits have two parents, and the
script names each one to git-cliff as a skipped commit. A tag on a merge still
ends its version, because skipping a commit does not remove it from the walk.

`notes` refuses a tag that already exists. `--unreleased` would put the new
commits under a version that never had them, and a published version already has
its section in `CHANGELOG.md`.

A message without a prefix is kept rather than dropped. The history starts before
the prefix rule, and the section named Changes holds those commits.

[^release]: The release workflow
[^version]: Next version
[^dist]: The cargo-dist configuration
[^cliff]: The changelog configuration
[^changelog]: The changelog script
