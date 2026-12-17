# Prismo (DAW)

A music workstation built around Prismo Engine and Wish.

**Status: planned.** Nothing here yet.

Decisions to make before code, roughly in order:

1. **What it's for first.** The first version's job (sketching with Prismo
   and live code? full arranging and mixing? performance?) decides most of
   what follows.
2. **Stack.** The audio side is C (the engine) and real-time; the app could
   be C++, Rust, or a native shell around a web UI. Whatever it is talks to
   the engine only through `engine/include/prismo_engine.h`.
3. **Object model.** Projects, tracks, clips, devices, automation. Wish's
   `host` module mirrors it, so it's designed with scripting in mind.
4. **Plugins.** Hosting CLAP / VST3 / AU, or Prismo's own instruments only
   at first.
5. **File format.** A project format built from the
   [patch format](../docs/patch-format.md) for its instruments.

The [Wish design](../wish/docs/design.md) already assumes a transport the
clock can follow and a `host` the DAW provides.

License: GPL-3.0-or-later, as the rest of Prismo.
