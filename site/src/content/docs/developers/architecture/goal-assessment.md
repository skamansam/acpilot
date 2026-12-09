---
type: "Design Note"
title: "Goal assessment: five post-v1 goals against the shipped architecture"
description: "What the shipped architecture already answers about resilience, per-project identity, collaboration, agents as participants and shared agents, and what it does not."
tags: [architecture, assessment, collaboration, resilience]
status: draft
sources:
  - id: todo
    resource: "https://github.com/skamansam/acpilot/blob/main/TODO.md"
    title: "The plan text, with a ticket for every task"
  - id: readme
    resource: "https://github.com/skamansam/acpilot/blob/main/README.md"
    title: "Acpilot README, sections 3, 8 and 9"
  - id: issue405
    resource: "https://github.com/skamansam/acpilot/issues/405"
    title: "RFC: Resilient WSL/Remote Transport, Backpressure, and Reconnection"
  - id: adr0004
    resource: "https://github.com/skamansam/acpilot/blob/main/site/src/content/docs/developers/decisions/0004-daemon-centric-process-model.md"
    title: "ADR 0004: one daemon per user, spawned on demand"
  - id: adr0007
    resource: "https://github.com/skamansam/acpilot/blob/main/site/src/content/docs/developers/decisions/0007-profiles-isolation-and-storage.md"
    title: "ADR 0007: one database per profile"
  - id: adr0012
    resource: "https://github.com/skamansam/acpilot/blob/main/site/src/content/docs/developers/decisions/0012-profile-inheritance.md"
    title: "ADR 0012: profile inheritance layers settings, not credentials"
  - id: adr0013
    resource: "https://github.com/skamansam/acpilot/blob/main/site/src/content/docs/developers/decisions/0013-authentication-one-daemon-per-person.md"
    title: "ADR 0013: one daemon per person"
  - id: api
    resource: "https://github.com/skamansam/acpilot/blob/main/site/src/content/docs/developers/reference/api.md"
    title: "The v1 API, frozen"
  - id: relay
    resource: "https://github.com/skamansam/acpilot/blob/main/crates/acpilot-relay/src/lib.rs"
    title: "crates/acpilot-relay: groups, signed invites and presence"
  - id: presence
    resource: "https://github.com/skamansam/acpilot/blob/main/site/src/content/docs/developers/measurements/presence-follow-2026-11-21.md"
    title: "Presence and follow: protocol design"
  - id: chatrelay
    resource: "https://github.com/skamansam/acpilot/blob/main/site/src/content/docs/developers/measurements/chat-relay-2026-11-21.md"
    title: "The chat relay, and the trust model presence inherits"
generated:
  by: "codebuff/deepseek-v4.1-flash"
  at: "2026-12-08T13:00:00Z"
---

This page assesses five goals against the architecture that ships today. It
does not propose a new product. It says, for each goal, what the daemon already
does, what it cannot do without a change, and which task in `TODO.md` owns the
gap. The design pages beside it hold the proposals:
[the formation model](../formation/), [project identity](../project-identity/),
[the agent hangar](../agent-hangar/) and
[the resilient transport](../resilient-transport/).

It is a draft. A proposal becomes binding when an ADR accepts it, and no ADR has.
No surface here is in the frozen v1 contract. This page therefore names no route
path.[^api] A page that spells a path promises that the daemon answers it.

## The five goals

The ticket column names the task in `TODO.md` that owns each gap. A goal with no
ticket is a wish, so none of these has one.[^todo]

| Goal | Verdict | What exists | What is missing | Ticket |
| --- | --- | --- | --- | --- |
| 1. Recover from disconnects and a loaded WSL host | Foundation present, mechanism partly shipped | SSE replay from the transcript, a heartbeat, and a `resync` frame instead of a silent gap. A terminal attach replays a tail, then follows.[^readme] Since 2026-12-08: a helper `ping`, `transport` on the host row with four states, and a bounded remote-terminal queue. | One priority lane for control traffic, an outbox for edits made while stalled, a resumed terminal attach, and the client badge[^issue405] | P19-1, P19-3, P19-5 … P19-8 |
| 2. One agent and one login per project | Absent | Profiles and a per-profile keyring. A project may name its profile in a secret-free marker file.[^adr0012] | A project-level agent binding and a credential namespace keyed by the project, not the profile | P18-1 … P18-4 |
| 3. People work together: chat, calls, screen share, presence | Partly designed, not built | A self-hosted relay with groups, signed invites, a signed roster and ephemeral presence.[^relay][^chatrelay] A presence protocol with host-authoritative writes.[^presence] | Chat messages and history, call signalling, clients, and a roster the daemon serves | P13-1, P13-2, P13-4 … P13-6, P13-8 |
| 4. Agents are other people, and anyone may watch a terminal | Absent | Agent sessions are already addressable objects with transcripts and terminals. A PTY agent is already visible as a screen.[^readme] | A roster that holds a person's client and an agent session in one shape, and a terminal that more than one client can watch | P13-9 |
| 5. Share one agent, or make everyone bring their own. Share configs from the hangar | Absent | The model lab turns a recipe into an agent entry. Skills and presets are data. A profile export keeps keyring references.[^readme] | An agent bundle that carries a manifest, its recipe and its skills, with no secret, and an owner field on a session | P18-5, P18-6 |

## The three facts that decide the answers

**One daemon per person.** ADR 0004 makes the filesystem the access control.
ADR 0013 keeps a second person out of that daemon on purpose.[^adr0004] Every
invariant assumes one owner. The socket has no login. A profile is readable by
whoever holds the process. The broker answers only the client that
asks.[^adr0013]
Collaboration therefore cannot be "a shared daemon with more windows". It is
daemons that talk to each other, through the relay, or it is not built.

**A profile is a context, not a person.** Profiles isolate credentials between
`work` and `personal`.[^adr0007] That is exactly the axis goal 2 needs, so the
work is not a second identity store. It is a way for a project to *select* a
profile and a *login*, while the secret stays in the keyring.

**The API is a control plane.** A client owns its buffer and applies edits
optimistically. The daemon owns the file, the conversation and every
decision.[^readme] That rule is what makes goal 1 tractable. A stalled transport
must cost nothing but time, because no keystroke waits on it.

## Where the goals fight the architecture

**Goal 3 against ADR 0013.** A workspace with two people in it needs a participant
identity that both daemons can check. ADR 0013 refuses to make one daemon serve
two people, and it names the relay as where collaboration goes.[^adr0013] The
cost is real. A relay is a second process to run, and a team that will not run one
gets no shared terminal and no chat. The mitigation is that presence and terminals
can work inside one daemon first, for one person's own windows. The same frames
carry across daemons when a relay exists.[^presence]

**Goal 2 against profiles.** A project that names an agent is a repository telling
the daemon what to run. A cloned repository is attacker-controlled input. The
binding must therefore select from agents the profile already declares, and it
must not change policy. A project may name a login. It may never hold one.

**Goal 5 against the frozen schema.** The project publishes `agents.toml` v1 and
freezes it. A new field is an `agents-v2.json` decision.[^readme] A shared agent
bundle therefore carries a plain v1 entry plus sibling files. It adds no key. The
owner of a session is a session field, which is not the manifest.

**Goal 1 against the wire.** The helper speaks JSON lines.[^issue405] Priority
needs framing, and framing is a protocol break. The daemon uploads the helper to a host,
so version skew is a normal state rather than an accident. Both ends must refuse a
protocol they do not know, and the daemon must re-upload rather than half-speak.

## What this costs

- A second server to install, supervise and back up, for any collaboration
  between two people.
- A daemon that parses every terminal into a screen, so a viewer who joins late
  gets the current screen. The bytes alone cannot answer that.
- A new config layer, which every `explain` path and every test of precedence
  must learn.
- A helper protocol change, which is the one change that can strand a running
  remote host.
- More state in the daemon: participants, transport health, terminal screens,
  session owners. None of it belongs in a UI.

## The order to build it

1. **Transport health and the edit outbox** (P19-2, P19-3). Cheap, and it removes
   the failure that hurts most today. No new server, no new identity.
2. **Framing and lanes** (P19-1, P19-4), then the resumed attach (P19-5), then the
   chaos suite that proves all of it (P19-6).
3. **Project binding and project logins** (P18-1 … P18-4). Single-user value, no
   server, and it is the half of goal 2 that needs no collaboration.
4. **Presence inside one daemon** (P13-8). One person's windows first, because it
   needs no new trust boundary and it exercises the roster every later feature
   reads.
5. **Shared terminals** (P13-9), which needs the screen model P19-5 also needs.
6. **Chat over the relay** (P13-1, P13-2), then calls (P13-4) and screen share
   (P13-5).
7. **Agent sharing** (P18-5, P18-6), last, because it is only interesting once a
   second person is already in the workspace.

## What would make this wrong

**A repealed ADR 0013.** If a later ADR decides a team daemon, the participant
plane moves inside one process and the relay becomes optional. That is a smaller
system, and it is worth revisiting only with an answer for every invariant ADR
0013 lists.

**A relay nobody runs.** If self-hosting proves to be the reason teams do not
collaborate, the answer is a hosted relay with a data-processing statement. It is
not peer-to-peer, because presence already needs an authenticated roster.

**A terminal that cannot be parsed on the daemon.** If `vt100` cannot hold a
screen for a program that queries its terminal, the shared terminal becomes a
shared byte stream with a client-side guess. A late viewer then restarts the
screen. That is a worse feature, and the ticket should say so rather than hide it.

[^todo]: The plan text, with a ticket for every task.
[^readme]: Acpilot README.
[^issue405]: RFC: Resilient WSL/Remote Transport.
[^adr0004]: ADR 0004: one daemon per user.
[^adr0007]: ADR 0007: one database per profile.
[^adr0012]: ADR 0012: profile inheritance.
[^adr0013]: ADR 0013: one daemon per person.
[^api]: The v1 API, frozen.
[^relay]: crates/acpilot-relay.
[^presence]: Presence and follow: protocol design.
[^chatrelay]: The chat relay.
