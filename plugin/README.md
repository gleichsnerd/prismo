# Prismo (plugin)

Prismo Engine as an instrument plugin for other DAWs.

**Status: planned.** Nothing here yet.

The plan, to be revisited when work starts:

- **Formats:** CLAP first (MIT-licensed, made for this, per-note expression
  built in), then VST3 and AU from the same core.
- **Shape:** a thin wrapper over `engine/include/prismo_engine.h`. Every engine
  parameter becomes a plugin parameter by id, so host automation and patches
  agree; MPE maps to the engine's per-note bend, pressure and slide; the
  host's transport drives tempo sync.
- **State:** the [patch format](../docs/patch-format.md), plus the wavetables
  and samples it refers to, saved inside the host's project.
- **UI:** shared with the DAW's instrument editor, so the two never drift.
- **Wish:** embedded with a smaller `host` (the plugin, not a whole DAW), for
  patch scripting and per-instance sequencing.

License: GPL-3.0-or-later, as the rest of Prismo.
