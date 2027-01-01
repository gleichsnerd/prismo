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
  if t:every(4) then t:ramp("Bass", "f1_cutoff", 400, 2000) end
end)
```

**Status: 0.2.0, built.** A Rust crate embedding Lua 5.4 (mlua) with a
prelude for `patch`, `seq`, `pattern` and `host`. The DAW runs it in its Wish
tab (loops, REPL, bake into clips); `prismo --wish SONG.wish OUT.wav` renders a
whole song from a script — try [examples/night-drive.wish](examples/night-drive.wish).
Scripts run on their own thread, a little ahead of the playhead, and hand the
player timestamped notes and parameter moves through a lock-free queue; never
on the audio thread.

- [docs/reference.md](docs/reference.md): everything you can write, with an
  example of each. It's in Prismo's Help too. Both come from
  `src/reference.rs`; after changing that, `make docs` writes the page again.
- [docs/design.md](docs/design.md): the longer design.

## When something's wrong

A script that goes wrong says which line, what's the matter there and what to
try: `Line 5: There's nothing called seq.lop. Did you mean seq.loop?` In Prismo
that's under the code, with a button to the line.

- A loop that breaks goes on playing as it did before the change.
- A slip, such as a track that isn't there, is said once and the rest plays on.
- A script that never ends is stopped after three seconds, and a loop's turn
  after one.

Wish's own functions say these with `__fail` and `__warn` in `src/prelude.lua`;
`src/trouble.rs` puts what Lua says into the same words.

## While you write

Prismo colours the code, and lists what could come next as you type: Wish's
functions, each with what it does and an example, their options, and names from
your song. That's tracks, sounds, effects, controls, and a kit's drums where a
note goes. Up and Down choose, and play a sound or a note as you come to it;
Enter or Tab writes it, and Escape puts the list away. Ctrl+Space brings it up
anywhere.

Once you pause, a mistake is underlined and said under the code, with what to try.
The script's run on a copy of the song to find them, so nothing happens to yours. A
mistake in something that only happens now and then may not be met until it does.

While the song plays, each note lights up where it's written. Drag a number from
side to side to turn it, with Shift for finer steps, or hold Alt (Option on a Mac)
and press Up or Down. If the script was running as it was, you hear it as it turns. One
that adds clips, tracks or effects waits for Run, or it'd add them again each time.

`src/code.rs` tells a line's words, numbers and text apart, and `src/suggest.rs`
works out what fits, from the reference and from what the app says it has. `src/places.rs`
finds where a note or a mistake is written, and `src/numbers.rs` says how far a
number goes and in what steps. None of them
runs any of the script or knows about Prismo's window, so another editor could
use them.

## Other people's scripts

A script can't open files or run programs, so it can't harm the computer it's
run on. Lua's `io`, `package`, `debug`, `require`, `dofile` and `loadfile` are
left out, and of `os` only `time`, `clock` and `date` are there. It can still
change the song that's open.

`make test` runs the tests.

License: GPL-3.0-or-later, as the rest of Prismo.
