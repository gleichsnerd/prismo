<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="brand/prismo-lockup-dark.svg">
    <img src="brand/prismo-lockup-light.svg" alt="Prismo" width="390">
  </picture>
</p>

# Prismo

A free, deep synthesizer, and the tools around it: a plugin, a DAW and a
music scripting language, built on one engine, one parameter model and one
patch format.

| | | Status |
|---|---|---|
| [**engine/**](engine) | **Prismo Engine**: the synthesizer itself, in portable C, with a C API and Python bindings | 1.4.0 |
| [**sampler/**](sampler) | **Prismo Sampler**: a multisampling instrument in portable C (zones, round robin, loops, streaming) | 0.3.0 |
| [**kit/**](kit) | **Prismo Kit**: a drum machine engine in portable C (synthesized and sampled pads, a step sequencer) | 0.2.0 |
| [**instruments/**](instruments) | **Prismo Instruments**: harp, hurdy-gurdy, war horns, organs, drones, frogs and more in portable C, mostly physical models | 0.2.1 |
| [**plugin/**](plugin) | **Prismo**, **Prismo Kit** and **Prismo Sampler** as plugins with editors: CLAP, VST3 and AU | 0.3.0 |
| [**daw/**](daw) | **Prismo**, the DAW: arrange, record, edit, mix and export, with CLAP and VST3 plugins, modulation, Stage and Score views, and Wish, in Rust and iced | 0.4.0 |
| [**pocket/**](pocket) | **Prismo** for handhelds: a tracker with Prismo's synth, drums and mixer behind it, on [Pocketry](docs/pocketry.md) | goes with the release |
| [**wish/**](wish) | **Wish**, a language for building patches, live-coding music and automating the DAW | 0.2.0 |

```
                 wish  ──── patches, sequences, automation ────┐
                  │                                             │
   plugin ────────┼──── prismo_engine.h ────► engine ◄──────── daw
```

The engine never depends on the others; the plugin, the DAW and Wish all go
through its public API (`engine/include/prismo_engine.h`). Patches are plain
JSON ([docs/patch-format.md](docs/patch-format.md)) and work everywhere.

## Building

Each part builds on its own from its folder; the top-level Makefile calls into them.

```sh
make            # every part but the handheld app, which fetches Pocketry (see pocket/README.md)
make test       # every part's tests
make engine     # one part
```

The C parts need only a C11 compiler; the DAW and Wish need Rust, and the DAW a C++ compiler too (see [engine/README.md](engine/README.md),
[sampler/README.md](sampler/README.md), [kit/README.md](kit/README.md),
[instruments/README.md](instruments/README.md), [plugin/README.md](plugin/README.md),
[daw/README.md](daw/README.md) and [wish/README.md](wish/README.md)).

## How the repo works

- **One folder per part**, each with its own README, build, tests and
  version, and a changelog (all but Wish and the handheld app). A release is of every part at once, tagged by its month:
  `prismo-2026.12`, then `prismo-2026.12.2` for a second in the same month. Its notes give each part's version.
- **The engine is the contract.** A change to parameters or the patch format
  lands in the engine first, with its tests, and the other parts follow in
  the same commit or the next.
- **Pocketry** builds the engine from a copy of `engine/`, brought across by
  a sync script (see [docs/pocketry.md](docs/pocketry.md)).
- **No CI service** for now: `make test` before you push.
- **Agents** have two ways in: [AGENTS.md](AGENTS.md) is for those that work on the code, and [claude/](claude) is a
  plugin for Claude Code, to make music with Prismo.

## License

Prismo is free software: GNU General Public License, version 3 or (at your
option) any later version. See [LICENSE](LICENSE). Each part says so in its
own folder too.
