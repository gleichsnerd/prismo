# Wish

A language for building Prismo sounds, live-coding music with them and
automating the Prismo DAW.

```lua
local p = patch.load("Reese")
p.f1.cutoff = 400
host.track("Bass").patch = p

seq.tempo(118)
seq.loop("bass", {every = 4}, function(t)
  t:steps("Bass", "a1 ~ a1 c2 ~ e2 ~ g1")
  if t:every(4) then t:ramp("Bass", "f1.cutoff", 400, 2000) end
end)
```

**Status: 0.1.0, built.** A Rust crate embedding Lua 5.4 (mlua) with a
prelude for `patch`, `seq`, `pattern` and `host`. The DAW runs it in its Wish
tab (loops, REPL, bake into clips); `prismo --wish SONG.wish OUT.wav` renders a
whole song from a script — try [examples/night-drive.wish](examples/night-drive.wish).
Scripts run on their own thread, a little ahead of the playhead, and hand the
player timestamped notes and parameter moves through a lock-free queue; never
on the audio thread. [docs/design.md](docs/design.md) has the longer design.

License: GPL-3.0-or-later, as the rest of Prismo.
