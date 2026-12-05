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

case "${1:-all}" in
all)
  out=$(mktemp)
  git-cliff --output "$out"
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
  # The tag does not exist yet: the range is every commit after the last tag, and
  # `--tag` names that range. The changelog's header stays out of a release body.
  exec git-cliff --unreleased --tag "$tag" --strip header
  ;;
*)
  echo "$usage" >&2
  exit 2
  ;;
esac
