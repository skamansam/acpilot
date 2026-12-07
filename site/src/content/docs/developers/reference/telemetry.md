---
type: "Reference"
title: "Telemetry"
description: "What this build sends about itself, which is nothing by default, and the payload a build with crash reports sends."
tags: [telemetry, privacy, security]
sources:
  - id: telemetry
    resource: "https://github.com/skamansam/acpilot/blob/main/crates/acpilotd/src/telemetry.rs"
    title: "The consent gate, the sender and the payload"
generated:
  by: "codebuff/deepseek-v4.1-flash"
  at: "2026-12-07T10:00:00Z"
---

Acpilot sends nothing about itself by default. There is no analytics, no usage count
and no update check. Crash reports are the one exception, and they need three
conditions at once.

## The default

`crates/acpilotd/src/telemetry.rs` holds `REPORTER`, which is
`cfg!(feature = "crash-reports")`. A default build answers `false`, so no dependency
opens a connection and no setting can turn one on. Every archive a release publishes
today is a default build.

## The three conditions

A report leaves the process only when all three hold:

| Condition | Default | What it decides |
| --- | --- | --- |
| the build has the `crash-reports` feature | off | whether a sender exists at all |
| `[telemetry] crash_reports = true` | off | whether a person asked |
| `[telemetry] dsn` names a project | unset | where a report would go |

```toml
# ~/.config/acpilot/config.toml
[telemetry]
crash_reports = true
dsn = "https://<public key>@<host>/<project id>"
```

The daemon reads the table from the user's own `config.toml` and nowhere else. A
profile that writes one gets a log line saying the daemon ignored it. A profile
arrives from a registry, and importing one must not grant consent.

Each missing condition gets its own log line, and nothing leaves the process. The
refusal is the point. A setting that silently did nothing would read as collection,
and collection would be the opposite of the promise.

## The destination

The DSN needs `https://` unless its host is this machine. The daemon refuses an
`http://` DSN for any other host by name, so a report cannot travel in the clear.

Three properties of the upload matter as much as the address. Each request gives up
after ten seconds, so a receiver that stalls cannot hold the daemon open at exit. The
client keeps certificate verification on, whatever `SSL_VERIFY` in the environment
says. It also keeps the system proxy rules, including `NO_PROXY`, because the
transport uses a client this code builds rather than the one the SDK would.

## Building one

```bash
cargo build -p acpilotd --features crash-reports
cargo test -p acpilotd --features crash-reports --lib telemetry
```

The suite includes an end-to-end test. It binds a listener on a loopback port, points
a DSN at it, panics on purpose, and reads the request the client sends. The hook, the
client and the wire therefore agree, and nothing in the test leaves the machine.

## The payload

A build with a sender sends these fields about the crash, and no others.

| Field | Value |
| --- | --- |
| `version` | The release tag, `acpilot_core::VERSION` |
| `os` | `std::env::consts::OS` |
| `arch` | `std::env::consts::ARCH` |
| `message` | The panic message |
| `at` | The panicking file's name and line, with no directory |

The message is the event's own text. The other four travel as tags. The test
`the_event_carries_the_documented_fields` fails when a field arrives without a row in
this table, and `the_report_carries_exactly_the_documented_fields` holds the record
itself to the same list.

The envelope also names the event and the client that sent it: `event_id`,
`timestamp`, `level`, `platform`, `release`, `environment` and the SDK name with its
version. None of those describes the machine, the account or the workspace.

## What the payload never carries

A path, a host name, a user name, a profile name, a token, a prompt, a file's
contents, or the workspace. Three choices keep it that way.

The client keeps no default integrations, so no session, log or context integration
observes this process. `send_default_pii` is off. The panic hook builds the event
from the panic itself rather than from a backtrace, so no stack trace and no library
list travel.

## The wire

A report is one HTTP `POST` to the project the DSN names, at
`<dsn>/api/<project id>/envelope/`. The body is Sentry's envelope format: one JSON
line, then the event as a second item. The `X-Sentry-Auth` header carries the public
key from the DSN and the client's name. The client sends nothing when the DSN is
absent, is not a DSN, or sends plaintext to another host.
