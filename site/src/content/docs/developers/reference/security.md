---
type: "Reference"
title: "Security review"
description: "What the code does about each attack the plan named, the check behind it, and what remains open."
tags: [security, review, auth]
sources:
  - id: auth
    resource: "https://github.com/skamansam/acpilot/blob/main/crates/acpilotd/src/auth.rs"
    title: "The token boundary"
  - id: accounts
    resource: "https://github.com/skamansam/acpilot/blob/main/crates/acpilotd/src/accounts.rs"
    title: "Accounts and the access token"
  - id: files
    resource: "https://github.com/skamansam/acpilot/blob/main/crates/acpilotd/src/files.rs"
    title: "Workspace paths"
  - id: permission
    resource: "https://github.com/skamansam/acpilot/blob/main/crates/acpilot-agent/src/permission.rs"
    title: "The permission broker"
  - id: trust
    resource: "https://github.com/skamansam/acpilot/blob/main/crates/acpilotd/src/trust.rs"
    title: "Program pins"
  - id: helper
    resource: "https://github.com/skamansam/acpilot/blob/main/crates/acpilotd/src/helper.rs"
    title: "The helper this daemon uploads"
  - id: manifest
    resource: "https://github.com/skamansam/acpilot/blob/main/crates/acpilot-agent/src/supervisor.rs"
    title: "Starting a declared agent"
generated:
  by: "codebuff/deepseek-v4.1-flash"
  at: "2026-12-06T05:30:00Z"
---

P12-6 named seven questions. This page answers each one with the code that settles
it and the test or command that proves it. A review that lives only in a pull
request is a review the next person cannot read.

| Question | The answer |
| --- | --- |
| Token handling | Constant-time compare, a pinned algorithm, and a refusal when the store is unreadable |
| Path traversal | `..` refused before a join, then canonicalised and compared with the root |
| Permission bypass | A broker that asks, per session, and a route that cannot answer a question twice |
| Command injection | No shell, and an argument list it did not build from a string |
| Language-server trust | A stored fingerprint per program, written by one route |
| Cross-profile secrets | Keyring entries namespaced by the profile name |
| Helper upload | Bytes from the signed binary, written through the transport's own channel, then hashed and matched before the start |
| `cargo audit` | `cargo deny check advisories` answers `advisories ok` |

## Token handling

`auth.rs` compares tokens with `acpilot_host::token::same`, which keeps reading
after the first difference. The daemon accepts a token from a WebSocket subprotocol
only when no `Authorization` header arrived. A wrong header therefore cannot hide
behind a list the caller also sent. A store that will not open makes the daemon
refuse every request, because a missing token is not a permission. The daemon reads
the store on each request, so `acpilot auth init` needs no restart.[^auth]

`accounts.rs` pins the token's shape. The header must equal the exact string this
build writes, and that check settles the algorithm before any code reads a
signature. The signature check calls `verify_strict`. The claims then face the
issuer, `exp`, the password-change epoch and the revocation list. A token whose
user row is gone fails.[^accounts]

Tests live in `crates/acpilotd/tests/auth.rs`.

## Path traversal

`files.rs` refuses a bad path at the door. `relative_path` rejects an absolute path
and any `..` component with a `400`, before anything joins them. The answer
therefore does not depend on whether the directory it would climb out of exists. A
path that must exist goes through `canonicalize` and then a comparison with the
workspace root, which catches a symlink pointing outside. Listings use the same
comparison.[^files]

The daemon also refuses a name that Windows reads as a drive (`a:` in `a/a:`). Pushing it
would replace the built path with a drive-relative one, which is an escape with no
`..` in it. The generative suite below found that case on a Windows runner.

`terminals.rs` applies the same rule to a terminal's start directory. The daemon
canonicalises the path, requires it to sit inside the root, and requires a
directory. A shell can `cd` afterwards, and the check has never claimed otherwise.

## Permission bypass

`permission.rs` sends every question through one broker. A timeout denies. No
listener denies too, because no client is not a client that said yes.
`AllowAlways` records the shape of the approved request: its kind, tool and path,
for that session only. The next session keeps no memory of it, so an approval
cannot harden into a policy by accident.[^permission]

`POST /v1/permissions/{id}/resolve` refuses four things. It rejects an option the
request did not offer. It rejects a request already decided with the other answer.
It rejects a request that another caller answered first. It rejects a body that
names no known option. Each refusal names the allowed set.

## Command injection in manifests

`supervisor.rs` starts a declared agent with `Command::new(&command.program)` and
`process.args(&command.args)`. That passes an argument vector, so no shell reads
it, and a quote in an argument stays a quote. A manifest cannot become a shell line
by accident or on purpose.[^manifest]

## Language-server and agent trust

`trust.rs` keeps a fingerprint per program in the store, not in memory. A matching
pin makes the program trusted. A fingerprint that changed makes it `Untrusted`,
and a missing binary reads `missing` rather than untrusted. Exactly two routes
write a pin, and each records who approved it.[^trust]

## Cross-profile secrets

A profile's name is its directory segment, and the keyring namespaces every secret
by that name. The daemon reads a provider's token from the keyring at the moment of
a probe. It never reads one at startup, and never puts one into an HTTP answer. One
profile's entry is a different keyring item from another's, so a request in one
profile cannot read the other's secret by asking for it.

## Helper upload integrity

`helper.rs` embeds `acpilotd-helper` inside `acpilotd` at build time, so a host
receives the bytes a signed release shipped. The upload travels as base64 in a
quoted heredoc on the transport's own stdin, which SSH authenticates and checks
with its MAC. The write goes to a temporary name and then a rename, so the daemon
replaces a running helper rather than truncating it. The handshake names a protocol
number, and the daemon refuses a helper that speaks another one instead of parsing
it optimistically. The daemon then hashes the file on the host, with `sha256sum`,
`shasum` or `openssl`. It compares the answer with the SHA-256 of the bytes it
sent. A different digest stops the connection before the process starts, so a
helper that somebody replaced after the write never runs. The check needs no key
of its own, because the pin is the release binary the daemon already carries. A
host that tries to hash the file and fails also stops the connection. An unreadable
copy is what a hostile one looks like, and it never starts.[^helper]

`scripts/real-ssh-pin.sh` runs the same ladder against a real `sshd` on a loopback
port, with a fresh key and a real login shell. The suite runs only when somebody
starts a server, because a CI runner has none to dial.[^helper]

## Fuzzing

Two generative suites attack the two doors above. They draw from a generator
rather than from a corpus, and both run in `cargo nextest run --workspace`.

`crates/acpilot-lsp/tests/wire_fuzz.rs` gives the `Content-Length` reader arbitrary
bytes. Each case ends in a message, a clean end or a framing error. A returned body
stays under the 64 MiB ceiling. A short body is a truncation rather than a message
the JSON parser meets. A written body reads back byte for byte, even when it spells
a header or a delimiter.

`crates/acpilotd/src/files.rs` gives `relative_path` generated strings. It refuses a
`..` component wherever it sits and whatever surrounds it. It refuses an absolute
path too. Every accepted path stays relative, holds only normal components, and
joins under its root.[^files]

## What remains open

- **The pin covers one file at one moment.** A host with no `sha256sum`, `shasum`
  or `openssl` cannot hash its copy. The daemon logs that it could not check and
  starts the helper it just wrote. A helper that comes from the host's `PATH` has
  no bundled bytes to compare, so nothing pins it. Hashing and starting are two
  operations, so a process that writes the file between them still wins.
- `cargo audit` is `cargo deny`. Both read the same advisory database. The CI job is
  `licences and advisories`. The review ran `cargo deny check advisories` on
  2026-12-06. It answered `advisories ok`.
- **Fuzzing covers two doors, not the whole binary.** `crates/acpilot-lsp/tests/wire_fuzz.rs`
  feeds arbitrary bytes to the `Content-Length` reader. `crates/acpilotd/src/files.rs`
  generates paths for `relative_path`. Both draw from a generator, so they do not grow
  a corpus the way a coverage-guided fuzzer does, and no harness reaches the HTTP
  router. The code and its tests carry every claim above.

[^auth]: Token boundary
[^accounts]: Accounts and tokens
[^files]: Workspace paths
[^permission]: Permission broker
[^manifest]: Starting an agent
[^trust]: Program pins
[^helper]: Helper upload
