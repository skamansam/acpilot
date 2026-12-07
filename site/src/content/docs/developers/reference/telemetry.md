---
type: "Reference"
title: "Telemetry"
description: "What this build sends about itself, which is nothing, and the payload a build with crash reports would send."
tags: [telemetry, privacy, security]
sources:
  - id: telemetry
    resource: "https://github.com/skamansam/acpilot/blob/main/crates/acpilotd/src/telemetry.rs"
    title: "The consent gate and the payload"
generated:
  by: "codebuff/deepseek-v4.1-flash"
  at: "2026-12-06T15:00:00Z"
---

Acpilot sends nothing about itself. There is no analytics, no usage count, no update
check and no crash report. This page states that as a property of the code, and it
lists the one payload a future build could add.

## The default

`crates/acpilotd/src/telemetry.rs` holds `REPORTER: bool = false`. That constant is
a fact about the binary, not a setting. No dependency in this build opens a
connection to report anything.

## The switch

A profile can ask, and the daemon answers honestly:

```toml
# ~/.config/acpilot/config.toml
[telemetry]
crash_reports = true   # the default is false, and this build refuses the request
```

`acpilotd` reads the table once at startup and logs that this build carries no
reporter. Nothing leaves the process. The refusal is the point. A setting that silently
did nothing would read as collection, and collection would be the opposite of the
promise.

## The payload

A build that carries a reporter sends these fields and no others.

| Field | Value |
| --- | --- |
| `version` | The release tag, `acpilot_core::VERSION` |
| `os` | `std::env::consts::OS` |
| `arch` | `std::env::consts::ARCH` |
| `message` | The panic message |
| `at` | The panicking file's name and line, with no directory |

What the payload never carries: a path, a host name, a profile name, a token, a
prompt, a file's contents, or the workspace. The test
`the_report_carries_exactly_the_documented_fields` fails when a field arrives
without a row in this table.
