# Working on Prismo

For coding agents, and anyone new here. To make music with Prismo and not change it, see [claude/](claude) and
[daw/docs/agents.md](daw/docs/agents.md).

## What's here

One folder for each part, and each has its own README, `Makefile` and tests. [README.md](README.md) says what they are.

- **engine/, sampler/, kit/, instruments/** make the sound. They're C11 libraries, and know nothing of what uses them.
- **plugin/** puts them in other people's DAWs. **daw/** is Prismo's own, in Rust. Both reach the engine only by its
  public header, `engine/include/prismo_engine.h`.
- **wish/** is the music language, a Rust crate. It knows nothing of the DAW, which runs it.
- **pocket/** is the app for handhelds, in Python, built on [Pocketry](https://github.com/gleichsnerd/pocketry).

## Where to start reading

| To change | Read |
|---|---|
| the DAW | [daw/docs/the-code.md](daw/docs/the-code.md), a map of it, with how to add an effect, a setting or a command |
| the synth | [engine/docs/architecture.md](engine/docs/architecture.md) |
| Wish | [wish/README.md](wish/README.md), then `wish/src/prelude.lua` |
| the handheld app | "Finding your way round the code" in [pocket/README.md](pocket/README.md) |
| what's saved in files | [docs/set-format.md](docs/set-format.md) and [docs/patch-format.md](docs/patch-format.md) |

## Building and testing

You need a C11 compiler, Rust and Python 3. The DAW also needs a C++ compiler, and on Linux some packages that
[daw/README.md](daw/README.md) lists. The engine's tests need numpy, and skip some without
zstandard.

```sh
make -C engine test       # one part, by its folder
make -C sampler test
make -C kit test
make -C instruments test
make -C wish test
make test                 # every part but the handheld app: a long time from nothing
```

The DAW's tests are many, so run what you've touched first. Without a screen, `tiny-skia` draws the window:

```sh
cd daw
ICED_TEST_BACKEND=tiny-skia cargo test --lib report::    # one module's
ICED_TEST_BACKEND=tiny-skia cargo test --test skills     # one file of tests/
cargo clippy --all-targets
cargo fmt --check
```

There's no CI, so what isn't run here isn't run. Pictures of the window from its tests are in `daw/target/ui/`: look at
them after changing how something looks. To hear a change without ears, `prismo --report` says what a song sounds like
([daw/docs/report.md](daw/docs/report.md)).

## Rules the code keeps

- **The engine first.** A new parameter, or a change to the patch format, is made and tested in `engine/`. The parts
  that use it follow in the same commit or the next.
- **Never block the audio thread**: nothing on it locks, allocates or reads a file.
- **Old songs and patches still open**, and sound the same. Add to a format, and don't change what's there means.
- **Some pages are written by a program.** They say so at the top. Change what they come from, then run `make docs` in
  that part, or `make skills` here for what's in `claude/skills/`. Tests fail while they're out of date.
- **Scripts can't open files or run programs.** `wish/tests/kept_in.rs` holds Wish to that, since people share them.
- **Agents can do what Undo can take back**, and no more. `daw/src/ui/limits.rs` has a line for every command.
- A file begins with its licence and what it's for. `ruff.toml` here is for every part's Python.
- What somebody using it would notice goes in that part's changelog, under "Not released yet".

## From here to Pocketry

Pocketry keeps copies of `engine/`, `sampler/`, `kit/` and `instruments/`, and **this repository is where they're
changed**. Once a change is in `main` here, `tools/sync_prismo_engine.sh` in a Pocketry checkout takes it across, tests it
and commits it there. A fix made only in the copy is undone by the next one. [docs/pocketry.md](docs/pocketry.md) has the
rest, with how `pocket/` goes the other way and chooses its Pocketry.
