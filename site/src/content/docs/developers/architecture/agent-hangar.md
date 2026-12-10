---
type: "Design Note"
title: "The agent hangar: sharing an agent, and choosing who brings one"
description: "A bundle that carries an agent's manifest, recipe and skills with no secret, and a session owner that decides whose credential answers."
tags: [architecture, agents, sharing, hangar]
status: draft
sources:
  - id: readme
    resource: "https://github.com/skamansam/acpilot/blob/main/README.md"
    title: "Acpilot README, sections 2, 3 and 8"
  - id: manifest
    resource: "https://github.com/skamansam/acpilot/blob/main/site/public/schema/agents-v1.json"
    title: "The published agents-v1 schema"
  - id: lab
    resource: "https://github.com/skamansam/acpilot/blob/main/crates/acpilot-tui/src/lab.rs"
    title: "crates/acpilot-tui: the model lab page"
  - id: promotion
    resource: "https://github.com/skamansam/acpilot/blob/main/TODO.md"
    title: "TODO.md, P4.5-9: promotion from a recipe to an agent"
  - id: bridge
    resource: "https://github.com/skamansam/acpilot/blob/main/site/src/content/docs/developers/decisions/0002-local-models-and-the-model-lab.md"
    title: "ADR 0002: the ACP bridge for remote drivers"
  - id: adr0013
    resource: "https://github.com/skamansam/acpilot/blob/main/site/src/content/docs/developers/decisions/0013-authentication-one-daemon-per-person.md"
    title: "ADR 0013: one daemon per person"
generated:
  by: "codebuff/deepseek-v4.1-flash"
  at: "2026-12-08T12:00:00Z"
---

The model lab is where a person tunes a recipe, runs it, and promotes it to an
agent.[^promotion]

This page proposes two things about what comes next. First, the
lab becomes the **agent hangar**. What a person keeps and shares there is an
airframe, not an experiment. Second, an agent becomes shareable in two ways. A
*bundle* travels as a file. A *session owner* decides whose credential answers.

It is a draft. No ADR accepts it, and no code implements the bundle.

## Why "hangar"

A lab is where a person tests something. A hangar is where a crew keeps an
aircraft, fits it out, and hands it to another pilot. The rest of the manual
already talks this way:
ground school, the flight deck, the tower, the flight plan. "Lab" is the one word
that arrived from somewhere else.

The rename is cosmetic in the product and total in the code, which is why it is a
ticket (P18-7) and not a sentence. What moves: menu rows, the page title, the
status-line text, `lab.rs`, the TUI's `Ctrl-K M` label, `flight-test/` on the site,
the README and `TODO.md` prose. What does not move: any route path, because the v1
API is frozen, and any `schema_version`, because the published manifest schema is
frozen too.[^manifest]

## A shared agent is a bundle

```
devin-work.agent/            a directory, or the same tree as .tar.zst
├── manifest.json            schema_version, sender, signature, file digests
├── agent.toml               one unmodified [[agents]] entry, schema_version = 1
├── recipe.toml              the recipe it was promoted from, when it has one
└── skills/                  SKILL.md files, when it carries any
```

Three rules make it safe to hand to someone.

**No secret, ever.** Every `env` value in the entry is a `keyring:` reference name.
An export refuses to write a bundle whose entry contains a literal value, and an
import refuses to run one that does. A bundle is a description of an agent, not a
credential.

**No new field.** `agents-v1` is frozen: a new key is an `agents-v2.json`
decision.[^manifest] The bundle therefore carries a plain v1 entry. The extra
facts (sender, digests) live in `manifest.json`, beside it. That is the same split
D24 makes for extensions: hand-written manifest, generated record.

**A bundle is code.** Its `command` is a program that will run with your
permissions. Import is therefore a review, not an install:

1. Show the diff against the profile's own entry, field by field.
2. Name the program, its arguments and its environment references.
3. Import it `untrusted`, a state `POST .../trust` already knows. The daemon lists
   the agent, its files are readable, and it cannot start until a person pins the
   program's digest.
4. Refuse a bundle whose signature does not match its own digests, and say which
   file failed.

The signature is a convenience, not an authority. A self-signed bundle proves the
file arrived intact, not that the sender is trustworthy. The pin is what makes it
safe to run.

## Sharing one agent, or making everyone bring their own

A formation adds a second person to a workspace, and the question that follows is
whose agent it is. Today it is unambiguous. The daemon's owner runs it, with the
owner's key, and the owner answers the permissions.[^adr0013] A shared workspace
needs that sentence to be a field.

```
Session {
  ...
  owner:  <principal>          whose process, whose credential, whose policy
  mode:   byo | pooled
}
```

- **`byo`** is the default. Each participant runs their own agent on their own
  daemon for their own turns. Nothing crosses: no credential, no transcript, no
  permission list. Everyone shares the workspace. Nobody shares the agent.
- **`pooled`** is one process with several viewers. The owner prompts, and the
  owner answers permissions unless policy names another person. A viewer sees the
  transcript and the terminal. The session says who pays and who approves, in the
  header, before anyone types.

The daemon refuses a change to `owner` mid-session. A retried turn would otherwise
run under a different credential than the one that started it. The transcript
would not say which.

**A live share is not a new protocol.** "Use my agent for this session" is a remote
driver scoped to one session, and the ACP bridge already implements it. It takes a
pairing code, scopes, and `answer_permissions` off by default.[^bridge] The bundle
and the bridge cover different needs. One is a copy that outlives you. The other is
a loan that ends with the pairing.

## What this does not do

- **No credential sharing.** A bundle carries no login, and a pooled session does
  not lend one. The person who owns the key runs the process.
- **No marketplace.** Bundles travel by file, chat or a repository. A curated index
  is a separate decision with a signing story, and the extension registry already
  shows what that costs.
- **No automatic update.** An imported agent never changes because the sender did.
  Importing a new version is the same review as the first.
- **No agent-to-agent handoff.** A pooled session has one owner. Two agents
  negotiating is a protocol nobody specified yet.

## Open questions

1. **Does a bundle carry its skills?** P4.5-13 made skills data. A bundle that
   omits them is portable and incomplete. The ticket assumes it carries them.
2. **Who may approve a pooled session's permissions?** Policy can name a person.
   The design has not decided whether a viewer may be that person, or only another
   driver.
3. **Is a bundle signed by a person or by a device?** The relay signs with device
   keys, and reusing that key would make a bundle attributable to the same person
   across both surfaces. P18-6 does not depend on the answer, because the pin is
   the authority either way.

[^readme]: Acpilot README.
[^manifest]: The published agents-v1 schema.
[^lab]: crates/acpilot-tui: the model lab page.
[^promotion]: TODO.md, P4.5-9.
[^bridge]: ADR 0002: the ACP bridge.
[^adr0013]: ADR 0013: one daemon per person.
