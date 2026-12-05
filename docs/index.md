# These documents are historical

This directory holds the documents that were written while the project was being
built. They are the architecture decision records in `adr/` and the measurement
notes in `notes/`. The HTTP API description is `api.md`, the git workflow is
`git-howto.md`, and the signing-key guide is `release-key.md`.

The working copies of those documents are now concepts in the Open Knowledge
Format bundle on the website, at `site/src/content/docs/developers/`. That is where
a change goes:

| Document here | The concept that replaced it |
| --- | --- |
| `adr/` | `site/src/content/docs/developers/decisions/` |
| `notes/` | `site/src/content/docs/developers/measurements/` |
| `release-key.md` | `site/src/content/docs/developers/releases/signing-key.md` |
| `git-howto.md` | `site/src/content/docs/developers/workflow/branches-and-prs.md` |
| `api.md` | `site/src/content/docs/developers/reference/api.md` |

Nothing in this directory is authoritative any more. Keep it for two reasons. It
records what people agreed at the time, and each concept in the bundle names the
file here as its source. A reader can compare the two versions while the copies are
reviewed. The bundle's `changelog.md` records when each copy landed.

Do not edit a file here to change a decision, a measurement or a procedure. Edit the
concept. When the comparison is finished, the directory can go.
