---
type: "Design Note"
title: "Formation: humans and agents as participants in one workspace"
description: "A participant plane where a person's client and an agent session are the same kind of member, with shared terminals, presence and host-authoritative writes."
tags: [architecture, collaboration, presence, terminals, agents]
status: draft
sources:
  - id: readme
    resource: "https://github.com/skamansam/acpilot/blob/main/README.md"
    title: "Acpilot README, section 3"
  - id: presence
    resource: "https://github.com/skamansam/acpilot/blob/main/site/src/content/docs/developers/measurements/presence-follow-2026-11-21.md"
    title: "Presence and follow: protocol design"
  - id: chatrelay
    resource: "https://github.com/skamansam/acpilot/blob/main/site/src/content/docs/developers/measurements/chat-relay-2026-11-21.md"
    title: "The chat relay, and the trust model presence inherits"
  - id: adr0013
    resource: "https://github.com/skamansam/acpilot/blob/main/site/src/content/docs/developers/decisions/0013-authentication-one-daemon-per-person.md"
    title: "ADR 0013: one daemon per person"
  - id: api
    resource: "https://github.com/skamansam/acpilot/blob/main/site/src/content/docs/developers/reference/api.md"
    title: "The v1 API, frozen"
  - id: todo
    resource: "https://github.com/skamansam/acpilot/blob/main/TODO.md"
    title: "The plan text, phases P13 and P19"
generated:
  by: "codebuff/deepseek-v4.1-flash"
  at: "2026-12-08T12:00:00Z"
---

This page proposes the **formation**: a workspace has *participants*, and a
participant is either a person's client or an agent session. One roster holds
both. One activity model reports what each is doing. One rule decides who may
type into a terminal and who may only watch.

The name is a proposal, not a rename. The phase keeps its code, P13, and its
name, the chat phase. "Formation" is what the manual will call the layer when it
ships, in the same spirit as ground school and the flight deck.

It is a draft. No ADR accepts it and no code implements it. It names no route
path, because none of these surfaces is in the frozen v1 contract.[^api]

## Why one roster and not two

Today an agent is already almost a person in the product. It has a session, a
transcript and tool calls. It has a terminal when it runs as a PTY program.[^readme]
A colleague has a cursor, an open file and a shell. Model them separately, and every
pane grows two cases: who sent this, and may I watch it. Model them together, and
the transcript, the terminal list and the status line all read one shape.

```
Participant {
  principal   person:<id> | agent:<session id>
  client      a random per-process id, absent for an agent
  kind        human | agent
  role        driver | viewer
  sharing     none | cursor | terminal
  activity    what it last did: edited, read, ran, asked
}
```

An agent's `client` is its session. That is the whole trick: a session already
identifies one process and one transcript, so an agent needs no second identity.

## What the workspace shares, and what it keeps

| Thing | Default | Who may change it |
| --- | --- | --- |
| A row in the workspace roster | on for an attached client, on for a running agent | the person, for their own client. An agent's row is present while its session is |
| Cursor and open file | off. Sharing is a mode on the client | the person sharing it |
| Following someone's cursor | the follower asks, the target accepts | the target, every time, unless it allows that client for the connection |
| Terminal screen | off for a human's shell, on for an agent's terminal | the terminal's driver |
| Typing into a shared terminal | off | the driver grants it, and revocation is immediate |
| Transcript | readable by anyone in the workspace with profile access | the daemon still checks the profile grant |
| A permission answer | only a driver, or a person named by policy | never a viewer, never a chat message |

The last row is the important one. A chat message is not a permission grant, and
following a cursor is a view, not remote control.[^presence]

## Terminals are the unit of presence

Sharing a terminal is not sharing keystrokes. It is sharing a **pane**: a cell
grid, a scrollback tail, a size and a program. That choice makes three features
one feature.

1. A colleague watches a build. They see the screen, not a byte stream, and they
   join in the middle because the daemon already parsed what came before.
2. A person watches the agent. A PTY agent is a program in a pane, so "support
   Freebuff and show its ads" is not a special case. The agent's pane is in the
   roster, and watching it is watching a terminal.[^todo]
3. A reconnect resumes. The screen model is the state a client asks for, so a
   dropped socket costs a repaint, not a restart.

The daemon must own that model. Today it forwards bytes and each client parses
them, which is fine for one viewer and impossible for a second one that arrives
late. The cost is one `vt100` screen per attached terminal, bounded to the
scrollback the terminal route already keeps.

**One driver, many viewers.** Every terminal has one driver: the client that
created it, or for an agent terminal, the session. A viewer receives frames and
sends nothing. The driver may grant input to a viewer, which makes that viewer a
second writer. Two writers is not a CRDT problem: a terminal is a byte stream to
one program, so the grant is a lock, not a merge. The driver may revoke, and the
the daemon refuses the next keystroke from the revoked viewer.

## Writing to a file

The formation does not add a second write path. A person's edit is a file save
through the file route. An agent's edit is an event the session already
emits.[^readme] Writes stay host-authoritative, as D2 decided. There is no CRDT,
no operational transform and no shared buffer.[^presence]

That has one visible consequence, and the UI must say it plainly. Two people can
edit the same file at once, and the second save wins. The defence is not a merge
protocol. It is the file's `etag`, a conflict prompt, and a diff, which the editor
already carries for an agent's write. A formation that hid the conflict would be
worse than the one that shows it.

## Calls and screen sharing

Media never touches the daemon. The control plane carries signalling, a roster and
the call's membership. Audio, video and a shared screen are WebRTC tracks between
clients, with a TURN relay when a symmetric NAT makes a direct path impossible.[^todo]

- Mesh up to four participants. An SFU behind the same interface when a fifth
  joins, so the UI does not change when the topology does.
- A participant joins muted, with the camera off. Nothing leaves the client until
  a person turns it on, and the UI cannot hide the indicator.
- Screen share is a track, not a frame route. The daemon never sees a pixel of it.
- An agent is never a call participant. Its row says so, so nobody expects it to
  hear the room.

## Identity across two daemons

Inside one daemon, a participant's principal is the local user id.
Across daemons, it is the relay's person id and device key.[^chatrelay] The two
are different namespaces, and the mapping is explicit and local. A person links a
relay identity to their local account the same way they link an OIDC identity.

The relay's roster authenticates a cursor frame. The daemon still decides whether
the file is readable, because the follower loads it through the file route with
its own profile grant. Presence is not data access, and membership in a group is
not membership in a profile.[^presence]

The path a frame takes:

```
client A ── presence ──▶ daemon A ── signed frame ──▶ relay ──▶ daemon B ──▶ client B
```

Each hop has one job. Client A reports where it is. Daemon A decides what may
leave. The relay authenticates who sent it and fans it out. Daemon B decides
whether its client may render it. No hop invents a permission.

## What this changes in the daemon

| Now | After |
| --- | --- |
| Presence is memory per workspace, one person's clients | Same roster, but a participant may be an agent session |
| A terminal streams bytes to one client | A terminal has a screen, one driver and N viewers |
| Sessions belong to a profile | A session also names an owner and a sharing mode (P18-5) |
| SSE carries transcript and permission state | Unchanged. Chat is its own stream, not a second event type in this one |

## Deliberately not in this design

- **No shared text buffer.** No CRDT, no OT, no collab text. D2 decided this and
  this page does not reopen it.
- **No remote control.** Answering a permission from a shared terminal, or typing
  into someone's editor without a terminal, is the ACP bridge's scoped job.
- **No recording and no transcription.** A call has no mixer, so adding one later
  does not need a new architecture.
- **No agent in a call.** It receives no audio, video or shared frames.
- **No anonymous participant.** A roster with an unauthenticated row is a roster
  nobody can trust.

## The questions this leaves open

1. **Does a viewer need the driver's grant to watch, or only to type?** Watching a
   colleague's shell shows secret values on screen. This page assumes watching is
   granted per terminal, and the ticket must not treat it as a public row.
2. **What does a chat message do to a session?** P13-3 says a mention opens a
   session. If the agent is already in a formation, the mention should attach to
   that session rather than open a second one.
3. **Is the roster per workspace or per session?** A workspace is the room, so the
   roster is per workspace. A session roster would let a person see an agent
   working in a workspace they cannot open.

[^readme]: Acpilot README.
[^presence]: Presence and follow: protocol design.
[^chatrelay]: The chat relay.
[^adr0013]: ADR 0013: one daemon per person.
[^api]: The v1 API, frozen.
[^todo]: The plan text, phases P13 and P19.
