---
name: song
description: Write or change the song that's open in Prismo, or one in a file, with Wish, its music language. Use for making a beat, loop, song or arrangement in Prismo, for .wish and .prismo files, or for fixing a Prismo song's mix.
---

# A song in Wish

Wish is Lua with music added. A script adds tracks, puts notes on them and sets the mix, and Prismo plays it.

- [wish.md](wish.md): all that can be written. Look a thing up before you use it, and don't guess a name.
- [sounds.md](sounds.md): the sounds and effects there are, and the effects' knobs.
- [examples/](examples): short songs that work.

## How to reach Prismo

**In the window they have open. Always try this first**, unless they asked for a file or named one. It's with Prismo's
MCP tools: `read_song`, `run_wish`, `report` and the rest. With the plugin their whole names begin
`mcp__plugin_prismo_prismo__`, and they may have to be looked up with your tool search before you can call them. Call
`read_song`, and work in the song that's there: what you run, they see and hear.

- If it answers that Prismo isn't open or doesn't let agents in, tell them what it says to do, and wait.
- If there are no such tools, the connection didn't start. Tell them so, and that `/mcp` shows why.
- Either way, **don't make a file instead without asking**. They'd be looking at a window where nothing happens.

**In a file**, when that's what they want: write a `.wish`, and use the `prismo` program. It never touches the window.
If it isn't found, it says what to do.

```sh
prismo --wish song.wish song.prismo --beats 64            # a project they can open; --beats is how long loops go on for
prismo --wish song.wish song.wav --beats 64               # or a recording
prismo --report song.wish --beats 64 --picture song.png   # what it sounds like, in words and as a picture
```

All of these write over whatever's there, so give each a new name. `--beats` is only for loops: clips play to their own
end, whatever it says. `--report` takes a `.prismo` as well, and `--bars 9-16` for some of it. To record one that's a
`.prismo`, it's `prismo --bounce song.prismo song.wav`.

For a song that's a `.prismo` file already, keep it open and send it requests, a line each. It writes to a new file and
never over theirs:

```sh
prismo --headless theirs.prismo --silent <<'END'
{"do": "song"}
{"do": "wish", "wish": "host.track('Bass').volume = -9"}
{"do": "report"}
{"do": "save", "to": "theirs-changed.prismo"}
END
```

### The Wish tab

The window has a code editor, the Wish tab, with a script of the song's own. They may call it the Wish window or editor.
`run_wish` doesn't show there. Write in it when they ask for that, when they're working on a script, or when what you're
making is loops for them to play with:

1. `read_script` first. What's there may be theirs: change a piece of it with `replace` and `with`, and only write a whole
   new one over theirs if that's what they asked for.
2. `write_script` with `run`, or without if they want to run it themselves. Then `play`, if they want to hear it.

A script there is run again and again, so it has to be fine the second time. Loops are: one with the same name takes over
from the last. One that's no longer in the script goes on, unless there's a `seq.stop()` at the top. Clips aren't: each run
would add them once more, so make those with `run_wish`, or take the old ones out first.

Once they've changed a loop's notes by hand, that track's part is their own clip, and no script's loop is heard on that
track until they give it back with "Give it back to Wish" in the track's menu. If a loop's silent, that may be why.

## Go round this

1. **Write** one part: the drums, then the bass, then what goes on top.
2. **Check** it: `check_wish`, or for a file `prismo --wish song.wish` into a new one. A mistake comes with its line and what to
   try.
3. **Run** it.
4. **Read the report.** Is each part there, in the bars it should be? What's under "Worth a listen"?
5. **Fix** what's wrong and go round again. Then write the next part.

Stop when nothing's broken and it's what was asked for. The report can say that something clips or that two tracks are in
each other's way. It can't say whether it's good: whoever asked decides that, by listening. Never tell them how it
sounds as if you'd heard it. Say what you made and what the report found, and what you'd like them to listen for.

## Building a song

Put what's meant to stay in clips, with `track:clip(start, length, notes, name)`. Loops (`seq.loop`) are for playing
live, or for a part that should come out differently each time.

```lua
seq.tempo(100)
host.add("Drums", "Drum kit").volume = -8
host.add("Bass", "Bass · Round bass").volume = -9

local drums, bass = host.track("Drums"), host.track("Bass")
local roots = {"a1", "f1", "c2", "g1"}
for bar = 0, 7 do
  local at = bar * 4
  drums:clip(at, 4, "c1 e1 [d1 e1] e1 c1 [e1 c1] d1 e1", "Beat")
  local r = roots[bar % 4 + 1]
  bass:clip(at, 4, {{r, 0, 1.4, 0.9}, {r, 1.5, 0.5, 0.7}, {r, 3, 0.8, 0.8}}, "Line")
end
host.marker("Verse", 0)
host.marker("Chorus", 16)
```

- **Time is in beats from 0.** In 4/4, bar 5 is at beat 16. Inside a clip, notes count from the clip's start.
- **A note** in a list is `{note, start, length, how hard}`, from 0 to 1 for how hard. A string of steps is quicker, and
  every note in it is as hard as the rest, so write what should have some life as a list.
- **Two notes at once**: two in the list with the same start. In steps, `[a1 c2]` is one after the other in one step.
- **Clips on a track shouldn't overlap**, and nothing stops you. Put all that a drum kit plays in a bar into one clip.
- **c3 is middle C**, so a3 is 440 Hz. Bass is about e1 to g2, chords about c3 to c5, and tunes above them. A drum kit is c1 (kick) to
  d#2: wish.md says which is which.
- **The tempo** is `seq.tempo(100)`. To change it from beat 32 on, `seq.tempo(120, 32)`. To get there little by little,
  say where it sets off and where it arrives: `seq.tempo(100, 24)`, then `seq.tempo(120, 32, {smooth = true})`.
- **Swing** is `seq.swing(0.4)`: every other sixteenth is late, 0 not at all and 1 a triplet. Notes have to be on
  sixteenths for it, so don't write them late yourself as well.
- **Tuning** is best left alone unless they ask. `host.tuning("just", "g")` has chords in G ring pure, and others sour.
- **It's in 4/4** unless you say: `host.time_signature("6/8")` before anything else, or `("3/4", 9)` from bar 9. A beat is
  always a quarter note, so a bar of 6/8 is 3 beats and a bar of 7/8 is 3.5. `host.bar(9)` is the beat bar 9 begins on:
  use it and you needn't count.
- **Other kits** have the same drum, or the nearest they've got, on each note. Report on a bar of each if you're not sure.
- **Moving a control over time** is the next part. `t:ramp` and `t:set` are only for loops that are playing live, and
  aren't in clips or recordings.
- **Names of sounds** are whole, as in sounds.md: `"Pad · Warm pad"`. For a sound of its own, use `patch.load`:
  `patch.params()` has the names of the controls, and the sound skill says what they do.

What makes it a song and not a loop:

- Give it parts with markers, eight bars or so each, and have something come in or drop out at every one.
- Leave space. If everything plays all the time, take something out before turning anything down.
- Change a repeat a little: a fill in the last bar, another ending to the tune, a note that's missing.
- Notes that differ in how hard they are, by 0.1 or 0.2, and a few that are early or late by 0.02 of a beat.
- Chords that move as little as they can from one to the next, not all in root position.
- Keep the bass and the kick out of each other's way: other beats, or `compressor` on the bass with
  `listens_to = "Drums"`.

## Making it move

```lua
seq.tempo(100)
local pad = host.add("Pad", "Pad · Warm pad")
pad:clip(0, 32, {{"a2", 0, 32}, {"c3", 0, 32}, {"e3", 0, 32}}, "Chord")
-- It opens over eight bars, and falls away in the last one.
pad:automate("f1_cutoff", {{0, 300}, {32, 4000}})
pad:automate("volume", {{0, -12}, {28, -12}, {32, -60}})
-- And goes slowly from side to side: once in eight beats, a third of the way each way.
pad:motion("lfo", {beats = 8}):move("pan", 0.3)
```

- **A line** (`track:automate`) is for what happens once: a build, a fade, a filter that opens into the chorus. Beats
  count from the start of the song, and values are in the control's own units. It stays at its last point from there on,
  so bring it back if it should come back.
- **It's the line that says**, wherever there is one: `track.volume = -9` isn't heard under a line for the volume. Before
  you draw one, look for what's there with `track:automated()`, because a new line takes the old one's place.
- **Motion** (`track:motion`) is for what goes round and round, or answers something: an `lfo`, `steps` in time, an
  `envelope` for each note, or a `follower` that hears another track. `move` says how far, from -1 to 1 of all the way,
  and 0.1 to 0.3 is usually plenty.
- **An effect's knob**: `effect:automate("mix", …)` and `motion:move(effect, "mix", 0.3)`.
- One or two things moving at once can be heard. Five can't be told apart.

## The mix

Sounds aren't equally loud, so set each `volume` by what the report says of it, not by habit. It can go up to 6. "Quieter than Balance
would have it" by 6 dB is a track to turn up by about 6. Then:

- Even isn't the aim, only the start. What leads should be a few dB over, and what's behind it a few under.
- The whole song at about -14 to -18 LUFS, with its peak under -1 dB, is loud enough.
- Two tracks in one place: move one by an octave, play them at different times, or cut a few dB from one with `eq4`. Pan
  them apart if they're both high.
- One reverb for everything sits better than one each. Put it on a track of its own with its `mix` at 1, and send to it:
  `host.add("Room", "Return"):device("reverb").mix = 1`, then `pad:send("Room", -12)`. Leave the bass and the kick out of
  it.
- Tracks that are one thing, such as all the drums, can go in a group: `host.add("Rhythm", "Group")`, then
  `drums.group = "Rhythm"`. The group has a volume and effects for all of them.
- Too loud, or over 0 dB: turn the tracks down until it isn't. Only then put a `limiter` last on the Master: with one
  there the peak always looks right.
- Tracks that are meant to blend, such as layers of a pad, will always be said to be in one place. Leave those. It
  matters when one of the two is a tune, a bass or a kick that should be picked out.
- Little fixes. 3 dB is a lot.

## A clean slate

To start again in the song that's open, it's `host.clear()` at the top of your script. It takes out everything: tracks,
the parts' names, time signatures, what's on the Master. Taking the tracks out one by one leaves the rest behind. One
Undo brings it all back. Only do it when they've said to start over, not when they ask for another part.

It's still the old song's file. If they ask you to save, give the new song a new name.

## Saving

Save when they ask, with the `save` tool: with no `to` for the song's own file, or with `to` for a new one. Say where it
went. You don't save after every change: it's their song.

## An earlier version

Every save is kept in the song's file. When they want the song as it was ("yesterday's", "before the new chorus"):

1. `list_versions` has each one's number, when it was saved and its name. If it isn't plain which they mean, ask for it
   with its number to see what going back would change, and offer them the one or two that fit.
2. `go_back_to_version` has the song as it was then, all of it. To get back only a part, such as one track's clips, go
   back, read that with `as_wish`, `undo`, and write it into the song as it is now.
3. Say which one it is. `undo` brings back what they had. It isn't saved until they ask.

For what you've only just done, `undo` is enough.

## A song that's already there

1. Read it first, all of it: `read_song`, then `as_wish` for the tracks you'll touch.
2. Change only what was asked for. If the bass is too loud, don't fix the drums: say what else you noticed.
3. Change what's there, with `host.track("Bass"):find("Line")` and `clip.notes`, and don't write the part again. Never
   take a track or a clip out unless that's what was asked.
4. Report on it again, against how it was (`"against": "last_change"`), to see that it did what you meant.
5. Say what you changed, with the tracks, the bars and the numbers from and to. It can all be undone.
