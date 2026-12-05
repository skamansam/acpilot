---
type: "Reference"
title: "Documentation"
description: "Which document answers which question, and which one a change has to update."
tags: [orientation, documentation, site]
sources:
  - id: agents
    resource: "https://github.com/skamansam/acpilot/blob/main/AGENTS.md"
    title: "Notes for coding agents"
  - id: contributing
    resource: "https://github.com/skamansam/acpilot/blob/main/CONTRIBUTING.md"
    title: "Contributing"
  - id: site
    resource: "https://github.com/skamansam/acpilot/blob/main/site/astro.config.mjs"
    title: "The site's Starlight configuration"
generated:
  by: "codebuff/deepseek-v4.1-flash"
  at: "2026-12-05T10:20:00Z"
---

The manual follows Diátaxis: one page, one quadrant, one reader. A page that
teaches, instructs and specifies at once is three pages that nobody finished.[^agents]

| Quadrant | The reader wants | Where it lives |
| --- | --- | --- |
| Tutorial | to learn by doing | `ground-school/installation`, `ground-school/first-flight` |
| How-to guide | to finish one task | `flight-deck/update`, `systems/hosts`, `safety/` |
| Reference | to look a fact up | `reference/`, `flight-deck/cli`, `flight-deck/api`, `developers/reference/api` |
| Explanation | to understand why | `systems/`, `ground-school/design`, `docs/adr/` |

Starlight serves the manual from `site/`, and `site/astro.config.mjs` holds the
sidebar order.[^site] A new page stays unreachable until it appears in that list.

## The three kinds of repository document

- `docs/adr/` holds decisions. A later decision supersedes an ADR rather than
  editing it, so the file records what people agreed at a point in time.
- `docs/notes/` holds measurements with numbers. A change that contradicts one
  needs a new number rather than an adjective.[^agents]
- `site/src/content/docs/developers/` holds the concepts in this section: how the
  build, the checks and the release work.

`README.md` explains the product. `CONTRIBUTING.md` is the authority on the gate and
the conventions. `AGENTS.md` is the short version for an agent about to change
something.[^agents]

## What a change has to update

The UI copy is not the contract. `site/src/content/docs/developers/reference/api.md`,
`site/src/content/docs/` and `docs/notes/` describe behaviour, so a change that
leaves them saying the old thing is not finished.[^agents]

- A route that lands moves out of the `Planned` table of the API page and into
  `Today`. `scripts/docs-facts.py` fails until it does, and it fails the other way
  for a route that the daemon does not serve.[^agents]
- A change to a pane, a key or a theme token also updates the TUI and desktop
  pages.
- A change to the release, the credentials or the branch rules updates the
  matching concept in this section.

[^agents]: Notes for coding agents
[^contributing]: Contributing
[^site]: The site's Starlight configuration
