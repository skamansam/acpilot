---
type: "Reference"
title: "Release credentials"
description: "The two repository secrets, the two variables, what each one signs, and the warning before one expires."
tags: [releases, credentials, security]
sources:
  - id: key
    resource: "https://github.com/skamansam/acpilot/blob/main/docs/release-key.md"
    title: "The release signing key"
  - id: check
    resource: "https://github.com/skamansam/acpilot/blob/main/scripts/check-release-secrets.sh"
    title: "The credential expiry check"
  - id: workflow
    resource: "https://github.com/skamansam/acpilot/blob/main/.github/workflows/secrets.yml"
    title: "The weekly credentials job"
generated:
  by: "codebuff/deepseek-v4.1-flash"
  at: "2026-12-05T10:20:00Z"
---

A release needs two pieces of configuration, both on the repository rather than in
the tree.[^key]

| Where | Name | What it holds |
| --- | --- | --- |
| Secret | `ACPILOT_SIGNING_KEY` | The private key, PKCS#8 PEM. The workflow signs every checksum with it |
| Variable | `ACPILOT_RELEASE_PUBKEY` | The public key, 64 hex characters, compiled into `acpilot` |
| Variable, optional | `ACPILOT_KEY_ROTATE_BY` | The date the key should retire, `YYYY-MM-DD` |
| Secret | `HOMEBREW_TAP_TOKEN` | A token with `contents: write` on `skamansam/homebrew-tap` |

A release with the secret missing fails in its signing step. A binary built
without the variable refuses to update itself, and says so, rather than trusting a
checksum alone.[^key]

## Why the tap needs a token of its own

`GITHUB_TOKEN` covers this repository only, so it cannot write to the tap. The `tap`
job names the secret when the token is absent. It does not fail inside a checkout
with a message that names nothing.[^workflow]

The token currently stored is a personal `gh` CLI token, which reaches every
repository the account can write. A fine-grained token limited to the tap replaces
it, and the swap is a change to the secret only.

## The expiry warning

The `release credentials` job runs on a schedule and on demand. It reads the end
date from the tap token itself, in a response header. For the signing key it reads
`ACPILOT_KEY_ROTATE_BY`, because the key has no end date of its own. It warns inside
a 30-day window. It fails only when a credential has already passed its end. A
weekly job that fails for a month teaches people to ignore it.[^check]

The build compiles the signing key into the binary, so a rotation takes two
releases and a window. Release a version whose variable holds the new key. Then
sign with the new key once that version is the oldest anyone is likely to run.[^key]

[^key]: The release signing key
[^check]: The credential expiry check
[^workflow]: The weekly credentials job
