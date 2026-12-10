---
type: "Design Note"
title: "Project identity: an agent and a login that belong to a project"
description: "How a project or a parent folder selects an agent, a profile and a credential, without putting a secret in the repository."
tags: [architecture, profiles, credentials, projects]
status: draft
sources:
  - id: readme
    resource: "https://github.com/skamansam/acpilot/blob/main/README.md"
    title: "Acpilot README, section 3: profiles"
  - id: adr0007
    resource: "https://github.com/skamansam/acpilot/blob/main/site/src/content/docs/developers/decisions/0007-profiles-isolation-and-storage.md"
    title: "ADR 0007: one database per profile"
  - id: adr0012
    resource: "https://github.com/skamansam/acpilot/blob/main/site/src/content/docs/developers/decisions/0012-profile-inheritance.md"
    title: "ADR 0012: profile inheritance layers settings, not credentials"
  - id: marker
    resource: "https://github.com/skamansam/acpilot/blob/main/crates/acpilot-profile/src/project.rs"
    title: "crates/acpilot-profile: the project marker and the launch resolver"
  - id: settings
    resource: "https://github.com/skamansam/acpilot/blob/main/crates/acpilot-profile/defaults.toml"
    title: "The built-in defaults, and the four keys a project may set"
  - id: todo
    resource: "https://github.com/skamansam/acpilot/blob/main/TODO.md"
    title: "The plan text, phases P4 and P18"
generated:
  by: "codebuff/deepseek-v4.1-flash"
  at: "2026-12-08T12:00:00Z"
---

The goal is simple to state. Opening a work repository uses the work Devin login.
Opening a personal repository uses the personal one. A workspace folder full of
repositories can set that once for everything under it. Today the product cannot
say that, because profiles are the only identity axis and a project may set four
preferences and nothing else.[^settings]

This page separates three questions that are currently one. It is a draft. No ADR
accepts it.

## Three questions, kept apart

| Question | Answered by | Stored in |
| --- | --- | --- |
| Which context am I in: `work` or `personal`? | the profile, profile resolution order | `~/.config/acpilot/config.toml`, or the project marker |
| Which declared agent should this project use? | a new workspace binding | the project marker, in the repository |
| Which credential does that agent use? | a new project login | the OS keyring, keyed by a project key, never the repository |

The separation is the design. A profile is a *context*: it owns policy, history,
language servers and the keyring namespace.[^adr0007] A project is a *place*. A
place may say which context it belongs to and which of that context's agents it
prefers. It may never become a second identity store, because a repository is
shared, cloned, and read by people who were never given the login.

## The binding

`.acpilot/config.toml` is already the project marker. Its presence makes a
directory a project. A file climbs to the nearest marker, and a directory with no
marker is a temporary root that writes nothing.[^marker] It gains one table:

```toml
# <project>/.acpilot/config.toml
profile = "work"

[agents]
default = "devin-work"      # an id the profile declares in agents.toml
login   = "devin-work"      # a name in this project's credential namespace
allow   = ["devin-work"]    # optional: the only agents this project may start
deny    = ["freebuff"]      # optional: never in this project
```

Every value here is a **name**. There is no key, no token, no `env` map, and no
new agent definition. `agents.toml` stays the only place that declares an agent, and
its v1 schema stays frozen.[^readme]

Precedence, extended by one layer:

```
flags > ACPILOT_* > workspace binding > profile default > global > built-in
```

A layer that names something it cannot resolve is a refusal, never a fallback.
That rule already exists for profiles, and it matters more here: guessing means a
work repository quietly running on a personal login.[^adr0012]

## The project key

A login has to be remembered somewhere that is not the repository and does not
break when the clone moves. The proposal is a **project key**:

1. The repository's origin URL, normalised (scheme, host and path, no user, no
   `.git`), when there is one.
2. Otherwise the canonical workspace root.

The daemon records the key in `<data>/index.sqlite`, beside the workspace row the
index already keeps. It is a lookup, not a hash a client computes. Two clones of
one repository share a login. A fresh clone of your work repository asks for the
login once, in the place it was already given.

A parent folder may hold a **group key**, and a workspace uses the nearest group
that has one. That answers the case that matters most: a `~/work/` folder with
eleven repositories under it sets the work login once.

The credential itself lives in the keyring:

```
project login:  keyring <name>:project/<project key hash>/devin
group login:    keyring <name>:group/<group key hash>/devin
profile login:  keyring <name>:devin          (today's shape)
```

The daemon derives the keyring entry name. The repository never supplies it. A project
cannot name another project's entry, and a name collision between two projects is
impossible by construction. The existing rule stands: a secret never reaches a
config file.[^readme]

## What a project may not do

- **Declare an agent.** A binding may only name an id the profile declares. A
  repository that ships its own `agents.toml` is a file the profile's registry
  reads only if the profile trusts it, which is an explicit act.
- **Widen policy.** `policy.toml` is the profile's, and a project's binding does
  not touch it.[^adr0012]
- **Hold a secret.** A value that starts `keyring:` is a reference. The daemon
  refuses a project file that contains a literal token, and names the path and the
  line.
- **Change the profile silently.** A project may name a profile. Nothing may
  switch the active profile because a person opened a directory.

## Trust, because a repository is input

A cloned repository supplies the binding. That is attacker-controlled text, so it
gets the same treatment as any other untrusted input:

- The first time the client reads a project's marker, it asks whether to trust the
  directory. A declined project applies no binding and no agent selection.
- An untrusted project may not select an agent, even one the profile declares.
  It may still be opened and edited.
- A binding that names an unknown agent, or a `deny` that excludes the `default`,
  is a refusal that names both keys and both files.
- The status line shows the project key and the agent's source, so "which login is
  this using" has an answer on screen.

## What ships in which ticket

| Ticket | What it settles |
| --- | --- |
| P18-1 | The binding table, its precedence layer, and refusal rules |
| P18-2 | The project key, group keys, the keyring namespace, `acpilot project login` |
| P18-3 | `explain` for the new layer, and a `login needed` error that names the project |
| P18-4 | API and CLI, with no secret in any response body |
| P18-7 | The rename of the model lab to the agent hangar, which is where a login is chosen |

D27 records the credential-scope decision. It is open, and P18-2 waits for it. The alternative it weighs is a secret file outside the repository
under the data root, which is simpler to inspect and weaker than the keyring.

## The failure this design exists to prevent

A work prompt sent under a personal key. That is the same failure ADR 0012 names,
reached from a new direction, and the reason for every refusal above. A binding that the daemon cannot resolve refuses to open the workspace. It does
not try the next layer and hope.

[^readme]: Acpilot README.
[^adr0007]: ADR 0007: one database per profile.
[^adr0012]: ADR 0012: profile inheritance.
[^marker]: crates/acpilot-profile: the project marker.
[^settings]: The built-in defaults.
[^todo]: The plan text, phases P4 and P18.
