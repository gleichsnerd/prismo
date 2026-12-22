#!/bin/bash
# Check Prismo's Audio Unit hosting on a Mac: build, play Apple's own units, open one's window.
# Writes what happened to au-check.log beside this script's checkout.
set -u
here="$(cd "$(dirname "$0")/.." && pwd)"
log="$here/au-check.log"
cd "$here"
# a Rust new enough to build it, or say how to get one
need="$(sed -n 's/^rust-version *= *"\(.*\)"/\1/p' Cargo.toml)"
have="$(rustc --version 2>/dev/null | awk '{print $2}')"
if [ -z "$have" ] || [ "$(printf '%s\n%s\n' "$need" "$have" | sort -V | head -1)" != "$need" ]; then
  echo "Prismo needs Rust $need or newer; this is ${have:-not installed} ($(command -v rustc || echo "no rustc"))."
  if command -v rustup >/dev/null; then
    echo "Run: rustup update stable && rustup default stable"
  else
    echo "Get it from https://rustup.rs (or, if Homebrew installed yours: brew upgrade rust)"
  fi
  exit 1
fi
{
  echo "== $(date) $(uname -m) $(sw_vers -productVersion 2>/dev/null)"
  git log --oneline -1
  echo "== the Audio Unit test"
  cargo test --lib au_host -- --nocapture 2>&1 | tail -40
  echo "== an Audio Unit in its own process, with its own window (it shows for a second)"
  cargo test --test sandbox -- --nocapture 2>&1 | tail -30
  echo "== several cores"
  cargo test --release --lib cores -- --include-ignored --nocapture 2>&1 | tail -30
  echo "== build"
  cargo build --release 2>&1 | tail -5
  echo "== the Audio Units it finds"
  ./target/release/prismo --plugins AudioUnit 2>&1 | head -40
} > "$log" 2>&1
echo "done: $log"
if [ ! -x target/release/prismo ]; then
  echo "it didn't build: see the log"
  exit 1
fi
# the DLS synth on a track, its window open, in the app (close Prismo when you've seen it)
./tools/mac-app.sh >> "$log" 2>&1 && open -n --env "PRISMO_PLUGIN=AudioUnit#aumu:dls :appl" target/Prismo.app
