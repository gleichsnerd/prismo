#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
# Put the Pocketry that pocketry.ref names in build/pocketry, with this repo's engines in it.
#
#   tools/fetch_pocketry.sh                          the version in pocketry.ref, from GitHub
#   POCKETRY=/path/to/pocketry tools/fetch_pocketry.sh    a checkout of yours, as it's committed
#
# pocketry.ref is a tag (v0.27.0) or a commit. A tag has to be the version Pocketry itself says it is.
set -eu
cd "$(dirname "$0")/.."
REF=$(cat pocketry.ref)
REPO=${POCKETRY:-https://github.com/gleichsnerd/pocketry}
TO=build/pocketry
STAMP="$REPO $REF"
if [ -n "${POCKETRY:-}" ]; then
  REF=HEAD
  STAMP="$REPO $(git -C "$REPO" rev-parse HEAD)"
fi
if [ "$(cat build/pocketry.stamp 2>/dev/null)" = "$STAMP" ]; then exit 0; fi

rm -rf "$TO" build/pocketry.stamp
mkdir -p "$TO"
git -C "$TO" init -q
if ! git -C "$TO" fetch -q --depth 1 "$REPO" "$REF"; then
  rm -rf "$TO"
  echo "can't get Pocketry $REF from $REPO. It's a private repository for now: see pocket/README.md" >&2
  exit 1
fi
git -C "$TO" -c advice.detachedHead=false checkout -q FETCH_HEAD
SAYS=$(sed -n 's/^__version__ = "\(.*\)"$/\1/p' "$TO/pocketry/__init__.py")
case "$REF" in
  v*) if [ "$REF" != "v$SAYS" ]; then
        rm -rf "$TO"
        echo "pocketry.ref names $REF, but the Pocketry there says it's $SAYS" >&2
        exit 1
      fi ;;
esac

# The engines are the ones beside this folder, never Pocketry's copies of them.
for part in engine kit sampler instruments; do
  rm -rf "$TO/prismo-$part"
  ln -s "../../../$part" "$TO/prismo-$part"
done
echo "$STAMP" > build/pocketry.stamp
echo "Pocketry $SAYS ($(git -C "$TO" rev-parse --short HEAD)), with the engines from here"
