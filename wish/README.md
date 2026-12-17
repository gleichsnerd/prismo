# Wish

A language for building Prismo sounds, live-coding music with them and
automating the Prismo DAW.

```lua
local p = patch.load("Reese")
p.f1_cutoff = 400
p.fx[3].type = "HALL"

seq.tempo(118)
seq.loop("bass", {every = 1}, function(t)
  t:play(synth.new(p), 36, {len = 0.5})
  t:wait(0.75)
  t:play(synth.new(p), 43, {len = 0.25})
end)
```

**Status: designed, not built.** See [docs/design.md](docs/design.md): the
runtime, the clock, the `patch`, `seq` and `host` modules, embedding, and the
milestones.

In short: a C library (`libwish`) running scripts on their own thread,
feeding the engine timestamped events through a lock-free queue, never on
the audio thread. It starts as embedded Lua 5.4 with Wish's modules; a syntax
of its own can come later. The command-line tool is `prismo-wish` (Tcl/Tk
already owns `wish`).

License: GPL-3.0-or-later, as the rest of Prismo.
