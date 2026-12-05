#!/usr/bin/env bash
# Lint the prose a change adds, against the structural ASD-STE100 rules.
#
# A change is linted where it is written, not everywhere in the file it touches.
# A file that already breaks a rule does not block a new paragraph, and a copy of
# an accepted record keeps its wording. An untracked file is linted whole,
# because every line of one is new. Source files are linted through their
# comments.
#
# Usage:
#   scripts/ste-check.sh [BASE]        # the added prose in BASE..HEAD (default: origin/main)
#   scripts/ste-check.sh --docs [BASE] # only .md, .mdx and .txt files
#   scripts/ste-check.sh --files F...  # the staged lines of F (the pre-commit hook)
#   scripts/ste-check.sh --all [BASE]  # every line of each changed file
#
# TODO.md is exempt: it is a ledger edited on every ticket close, not
# documentation prose. Fixtures are excluded: they are test data, and linting
# them can break the tests that read them. `CHANGELOG.md` is generated from the
# commit subjects, so a finding there is a finding about a message, not a file.
#
# The linter's own files stay out. Their fixtures must contain the violations
# the rules detect, so linting them would fail on purpose.
#
# The hook caps the findings it prints and names a crash as a failure. A hook
# that dumps a traceback into the progress UI of the hook runner tells the
# author nothing, and the runner has aborted on output like that before.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"

# The decision and measurement concepts are copies of records that people accepted in
# their own words. Editing one to satisfy this lint would change what they agreed, so
# they keep the accepted wording until the comparison with `docs/` is finished. Every
# other page in the bundle is linted.
EXCLUDE='^(scripts/ste-|target/|node_modules/|site/dist/|probes/fixtures/|crates/acpilot-web/assets/|web/src/api/schema\.d\.ts$|site/src/content/docs/developers/(decisions|measurements)/|TODO\.md$|^CHANGELOG\.md$)'

mode=diff
files=()
shifted=0
if [ "${1:-}" = "--files" ]; then
    mode=files
    shift
    files=("$@")
    shifted=1
elif [ "${1:-}" = "--all" ]; then
    mode=all
    shift
    shifted=1
fi

docs_only=0
base=HEAD
if [ "$shifted" = 0 ] || [ "$mode" = all ]; then
    if [ "${1:-}" = "--docs" ]; then
        docs_only=1
        shift
    fi
    base="${1:-origin/main}"
fi

if [ "$mode" = files ]; then
    : # the file list came from the hook
else
    mapfile -t files < <(git diff --name-only --diff-filter=ACM "$base")
    mapfile -t untracked < <(git ls-files --others --exclude-standard)
    files+=("${untracked[@]}")
fi

targets=()
for f in "${files[@]}"; do
    if [[ "$f" =~ $EXCLUDE ]]; then continue; fi
    if [ "$docs_only" = 1 ] && [[ ! "$f" =~ \.(md|mdx|txt)$ ]]; then continue; fi
    if [ -f "$f" ]; then targets+=("$f"); fi
done

if [ ${#targets[@]} -eq 0 ]; then
    echo "ste-check: no prose files changed"
    exit 0
fi

# The added line numbers, from the same diff the file list came from. The hook
# reads the index, because that is what a commit takes; every other mode reads
# the branch against its base.
# The working tree, not a blob: the hook runner has already set the unstaged
# edits aside, and a person who runs the script by hand is looking at the file in
# front of them. Text and line numbers therefore come from the same tree.
ranges=$(mktemp)
patch=$(mktemp)
trap 'rm -f "$ranges" "$patch"' EXIT
if [ "$mode" = files ]; then
    git diff -U0 --no-color --no-ext-diff HEAD -- "${targets[@]}" > "$patch"
else
    git diff -U0 --no-color --no-ext-diff "$base" -- "${targets[@]}" > "$patch"
fi
awk '
function note(p) {
    if (p != "" && !(p in seen)) {
        seen[p] = 1
        order[++count] = p
    }
}
/^\+\+\+ / {
    p = $2
    sub(/^[ab]\//, "", p)
    note(p == "/dev/null" ? "" : p)
    path = (p == "/dev/null") ? "" : p
    next
}
/^@@ / {
    split($3, part, ",")
    start = substr(part[1], 2) + 0
    span = (2 in part) ? part[2] + 0 : 1
    if (path != "" && span > 0) {
        span = start "-" (start + span - 1)
        spans[path] = (spans[path] == "") ? span : spans[path] "," span
    }
}
END {
    for (i = 1; i <= count; i++) printf "%s\t%s\n", order[i], spans[order[i]]
}
' "$patch" > "$ranges"

echo "ste-check: linting ${#targets[@]} file(s): ${targets[*]}"
if [ "$mode" = all ]; then
    lint_args=("${targets[@]}")
else
    lint_args=(--ranges "$ranges" "${targets[@]}")
fi

set +e
out=$(python3 scripts/ste-comments.py "${lint_args[@]}" 2>&1)
status=$?
set -e

lines=()
mapfile -t lines <<< "$out"
count=${#lines[@]}
if [ "$count" -le 60 ]; then
    for line in "${lines[@]}"; do printf '%s\n' "$line"; done
else
    # The summary is the last lines of the report, so keep them too: a count of
    # hard violations is the one line the author needs.
    for line in "${lines[@]:0:60}"; do printf '%s\n' "$line"; done
    echo "ste-check: ${count} lines of findings; the first 60 and the last 3 are shown"
    for line in "${lines[@]: -3}"; do printf '%s\n' "$line"; done
fi
if [ "$status" -gt 1 ]; then
    echo "ste-check: the linter exited with status ${status}, so the list above is incomplete"
    echo "ste-check: run 'python3 scripts/ste-lint.py <file>' on each file to see the failure"
fi
exit "$status"
