# Pocketry and the engine

[Pocketry](https://github.com/gleichsnerd/pocketry), the handheld synth
framework, was the engine's first home and still ships it, in the layer that
plays Prismo's engines and effects, `pocketry.prismo`. It keeps a copy of `engine/` in its own `prismo-engine/` folder
and builds it into its Prism module, a small adapter
(`native/src/prismo/prism.c`) that plays the engine through its public
API, so a Pocketry checkout needs nothing from here. The sampler, the kit and the
instruments travel the same way, in `prismo-sampler/`, `prismo-kit/` and `prismo-instruments/`.

**This repo is the source of truth.** Change the engine here, then, from a
Pocketry checkout:

```sh
tools/sync_prismo_engine.sh                 # the newest main
tools/sync_prismo_engine.sh prismo-2026.12  # or a tag or commit
```

The script copies `engine/` (less the preset converters) over `prismo-engine/` (deleting what's gone),
rebuilds, runs Pocketry's engine tests, and commits the result as
"Sync prismo-engine from prismo@<commit>". The engine knows nothing of
Pocketry: the adapter translates Pocketry's parameters, events, data messages
and streams into `prismo_*` calls, so an engine change that keeps the API
needs nothing on Pocketry's side.

Fixes go here first. If one is made in Pocketry's copy in a hurry, port it
back before the next sync, or the sync will undo it.

**The other way round**, [pocket/](../pocket), Prismo's app for handhelds, is built on Pocketry. It fetches the version
in `pocket/pocketry.ref` and builds it with the engine, kit, sampler and instruments from here instead of Pocketry's copies.

**Licensing.** The engine is GPL-3.0-or-later. Pocketry's own code stays MIT;
builds of Pocketry that include the engine are covered by the GPL as a
whole, as Pocketry's README says.
