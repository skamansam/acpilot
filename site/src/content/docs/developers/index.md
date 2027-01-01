---
okf_version: "0.3"
title: "Acpilot developer knowledge"
description: "How the build, the checks and the release work, written for the people and the agents that change this repository."
---

This is the developer section of the manual. It records how the repository works,
not what the product does. A reader who wants the product starts at
[ground school](../ground-school/installation/). A reader who is about to change
code, cut a release, or answer "why is CI red" starts here.

The unit of this section is the concept: one file, one subject. Each concept lists
the files it came from under `sources`, and cites the specific claim with a
footnote whose label is the source `id`. When a source and a concept disagree, the
source wins and the concept is wrong.

## Start here

- [The repository map](orientation/repository-map/) - which crate holds what, and where a change belongs.
- [The gate](orientation/the-gate/) - the commands a change must pass, and what each one proves.
- [Documentation](orientation/documentation/) - which document answers which question, and which one to update.
- [Branches, PRs and commits](workflow/branches-and-prs/) - the branch shapes, the PR bodies, and the merge order.

## The forward design

These are proposals, not decisions. Each is `draft`, names the tickets it needs, and
says what it costs. A proposal becomes binding when an ADR accepts it.

- [Goal assessment](architecture/goal-assessment/) - the five post-v1 goals, what the shipped architecture answers, and what it does not.
- [Formation](architecture/formation/) - humans and agents as participants in one workspace, with shared terminals and presence.
- [Project identity](architecture/project-identity/) - an agent and a login that belong to a project, with no secret in the repository.
- [The agent hangar](architecture/agent-hangar/) - a shareable agent bundle, and a session owner that decides whose credential answers.
- [The window on ForgeView](architecture/window-on-forge-view/) - the root swap, the four pane elements the catalog gained, and the parts that still have none.
- [The TUI on a Forge document](architecture/tui-on-forge-document/) - the default ratatui-base shell, its host and library, and the parity tests.
- [Resilient transport](architecture/resilient-transport/) - lanes, a four-state health model, and a loaded WSL host that is not a dead one.

## Guides

- [Using Forge's terminal component in acpilot](guides/forge-terminal/) - what `forge-term` and `forge-term-pty` replace in each crate, and what stays acpilot's.

## Releases

- [The release pipeline](releases/pipeline/) - labels to version, and the job that gates each step.
- [Release credentials](releases/credentials/) - the two secrets, the two variables, and the warning before they expire.
- [Install artifacts](releases/install-artifacts/) - what an installer writes, and what a release verifies before it publishes.

## Reference

- [The v1 API, frozen](reference/api/) - the route list, the event taxonomy and the conventions every client speaks.
- [Decisions](reference/decisions/) - the architecture decision records, each one a concept under `decisions/`.
- [Measurements](reference/measurements/) - the notes that hold numbers, each one a concept under `measurements/`.
- [Rules that will bite you](reference/rules/) - the conventions that a review will send back.
- [Bundle history](changelog/) - what changed in this section, newest date first.

The decision and measurement concepts are copies of records that `docs/adr/` and
`docs/notes/` hold, and each concept names its original file. The API page and the
git workflow are full copies of `docs/api.md` and `docs/git-howto.md`. `docs/index.md`
says that the directory is historical. A change belongs in the concept, and the
[the bundle history](changelog/) records it.

## Keeping this section true

A change ends when the document that describes it is true again. That includes the
matching concept here, and it includes the ADR or the measurement the concept
cites. A concept that cites a file which no longer says that is worse than no
concept at all, because a reader trusts it.

These files are an Open Knowledge Format bundle. A consumer reads the root
`index.md` for the version and the scope, then the frontmatter of the concept it
needs: `type`, `title`, `description`, `tags`, `sources`, and `generated`. A
concept without a `verified` entry stays unverified. That is the honest state of a
document an agent wrote. `okf_version` is `"0.3"`, and this root index is the only
file in the bundle with frontmatter that OKF reserves for the root.
