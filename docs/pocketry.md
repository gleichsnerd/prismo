# Pocketry and the engine

[Pocketry](https://github.com/gleichsnerd/pocketry), the handheld synth
framework, was the engine's first home and still ships it as its Prism
instrument. It keeps a copy of `engine/` in its own `prismo-engine/` folder
and builds it like its other instruments, so a Pocketry checkout needs
nothing from here.

**This repo is the source of truth.** Change the engine here, then, from a
Pocketry checkout:

```sh
tools/sync_prismo_engine.sh                 # the newest main
tools/sync_prismo_engine.sh engine-v1.1.0   # or a tag or commit
```

The script copies `engine/` over `prismo-engine/` (deleting what's gone),
rebuilds, runs Pocketry's engine tests, and commits the result as
"Sync prismo-engine from prismo@<commit>". Pocketry's tests also check that
the engine still matches the module ABI headers it vendors
(`engine/src/pocketry/`), so drift shows up as a failing test rather than a
strange build.

Fixes go here first. If one is made in Pocketry's copy in a hurry, port it
back before the next sync, or the sync will undo it.

**Licensing.** The engine is GPL-3.0-or-later. Pocketry's own code stays MIT;
builds of Pocketry that include the engine are covered by the GPL as a
whole, as Pocketry's README says.
