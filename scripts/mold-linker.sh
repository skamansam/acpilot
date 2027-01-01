#!/usr/bin/env sh
# Use mold when present. Otherwise use cc, so CI and fresh clones work.
if command -v mold >/dev/null 2>&1 && command -v ld.mold >/dev/null 2>&1
then
  exec cc "$@" -fuse-ld=mold
fi
exec cc "$@"
