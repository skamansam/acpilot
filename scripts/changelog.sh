#!/usr/bin/env bash
# Generate the changelog, or the notes for one release.
#
#   scripts/changelog.sh            rewrite CHANGELOG.md from the whole history
#   scripts/changelog.sh notes vX.Y.Z
#                                   print the section a release publishes
#
# Both read `cliff.toml`, and the release workflow runs `notes` for the tag it is
# about to create. So a preview here and the published notes are the same text.
set -euo pipefail

cd "$(dirname "$0")/.."

usage="usage: $0 [all | notes <tag>]"

if ! command -v git-cliff >/dev/null 2>&1; then
  echo "git-cliff is not on PATH. Install it with: cargo install git-cliff --locked" >&2
  exit 1
fi

# A merge is a commit with more than one parent, and Git is the only thing that
# knows which those are. The subject cannot say it: a merge of a phase branch reads
# `Phase 4.6: Mod shop (#374)`, which is a sentence like any other. git-cliff reads
# no parent count, so every merge is named to it as a skipped commit. A tag on a
# merge still ends its version, because skipping a commit does not remove it from
# the walk.
skips=()
while read -r merge; do
  skips+=(--skip-commit "$merge")
done < <(git rev-list --merges HEAD)

case "${1:-all}" in
all)
  out=$(mktemp)
  git-cliff "${skips[@]}" --output "$out"
  # The separator between two sections is a blank line, and the last section has
  # no successor to separate from. One newline ends the file.
  printf '%s\n' "$(cat "$out")" > CHANGELOG.md
  rm -f "$out"
  ;;
notes)
  tag=${2:-}
  if [ -z "$tag" ]; then
    echo "$usage" >&2
    exit 2
  fi
  # The range is every commit after the last tag, and `--tag` names that range. So
  # the tag has to be the one about to exist. Naming a published tag would print the
  # new commits under a version that never had them, and a published version's
  # section is already in CHANGELOG.md.
  if git rev-parse -q --verify "refs/tags/$tag" >/dev/null; then
    echo "$tag is published. Its section is in CHANGELOG.md." >&2
    echo "This command previews a version that no tag has yet." >&2
    exit 1
  fi
  # The changelog's header stays out of a release body.
  exec git-cliff "${skips[@]}" --unreleased --tag "$tag" --strip header
  ;;
*)
  echo "$usage" >&2
  exit 2
  ;;
esac
