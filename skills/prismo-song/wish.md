# Everything you can write in Wish

<!-- Made from src/reference.rs by `make docs`. Change it there. -->

This is in Prismo as well: press **?**, then **Wish reference**. What's in brackets after an option is what you get if you leave it out.

- [Loops](#loops)
- [In a loop](#in-a-loop)
- [Notes and patterns](#notes-and-patterns)
- [Sounds](#sounds)
- [Your song](#your-song)
- [A track](#a-track)
- [An effect](#an-effect)
- [A clip](#a-clip)
- [A MIDI controller](#a-midi-controller)
- [Wish itself](#wish-itself)

## Loops

A loop is some code that runs every so many beats while the song plays. Run it again with the same name and the new one takes over on its next turn.

### `seq.loop(name, {every = beats}, function(t) … end)`

Starts a loop, or changes the one with that name.

- `every`: how many beats before it goes round again (1)
- `offset`: how many beats later than the bar it starts (0)

```lua
seq.loop("hats", {every = 1}, function(t)
  t:play("Drums", "e1")
end)
```

### `seq.stop(name)`

Stops a loop. With no name, stops them all.

```lua
seq.stop("hats")
```

### `seq.loops()`

The names of the loops that are running.

```lua
print(#seq.loops())
```

### `seq.tempo(bpm)`

Sets how fast the song goes, in beats a minute.

```lua
seq.tempo(118)
```

## In a loop

t is where the loop has got to. It starts at the beginning of each turn, and what you play goes there. A track is its name, or what host.track gives you.

### `t:play(track, note, {…})`

Plays a note, or a chord if you give it a list.

- `len`: how long it lasts, in beats (0.25)
- `vel`: how hard it's played, from 0 to 1 (0.8)
- `at`: how many beats after t (0)

```lua
seq.loop("chord", {every = 4}, function(t)
  t:play("Pad", {"a2", "c3", "e3"}, {len = 3.5, vel = 0.6})
end)
```

### `t:steps(track, steps, {…})`

Plays a row of notes, spread evenly over the loop. ~ is a rest, and notes in [ ] share one step.

- `len`: how much of its step each note fills (0.9)
- `vel`: how hard they're played, from 0 to 1 (0.8)
- `over`: how many beats they're spread over (the whole loop)

```lua
seq.loop("bass", {every = 4}, function(t)
  t:steps("Bass", "a1 ~ a1 [c2 e2]")
end)
```

### `t:euclid(track, note, hits, steps, {…})`

Plays one note so many times, spread as evenly as they'll go over so many steps.

- `rotate`: starts so many steps further round (0)
- `len`: how much of its step each note fills (0.5)
- `vel`: how hard it's played, from 0 to 1 (0.8)
- `over`: how many beats they're spread over (the whole loop)

```lua
seq.loop("kick", {every = 4}, function(t)
  t:euclid("Drums", "c1", 5, 16)
end)
```

### `t:wait(beats)`

Moves t on, so what comes next plays later.

```lua
seq.loop("two", {every = 2}, function(t)
  t:play("Bass", "a1"):wait(1.5):play("Bass", "c2")
end)
```

### `t:at(beat)`

Moves t to a beat of the loop, counting from 0.

```lua
seq.loop("late", {every = 4}, function(t)
  t:at(3):play("Keys", "e4")
end)
```

### `t:every(n, offset)`

True on every nth turn, from the first. With an offset, from that many turns later.

```lua
seq.loop("fill", {every = 4}, function(t)
  if t:every(4, 3) then t:steps("Drums", "d1 d1 d1 d1") end
end)
```

### `t:chance(p)`

True some of the time: 0 is never, 0.5 is half the time and 1 is always.

```lua
seq.loop("maybe", {every = 1}, function(t)
  if t:chance(0.3) then t:play("Keys", "g4") end
end)
```

### `t:pick(list)`

One of a list, at random.

```lua
seq.loop("tune", {every = 1}, function(t)
  t:play("Keys", t:pick({"e4", "g4", "a4"}))
end)
```

### `t:rand(low, high)`

A number at random between two. With none, it's between 0 and 1.

```lua
seq.loop("soft", {every = 1}, function(t)
  t:play("Keys", "e4", {vel = t:rand(0.3, 0.7)})
end)
```

### `t:set(track, control, value)`

Sets one of a sound's controls at that moment.

```lua
seq.loop("dark", {every = 8}, function(t)
  t:set("Bass", "f1_cutoff", 300)
end)
```

### `t:ramp(track, control, from, to, {…})`

Moves one of a sound's controls smoothly from one value to another.

- `over`: how many beats it takes (the whole loop)
- `steps`: how many small moves it's made of (16)

```lua
seq.loop("open", {every = 8}, function(t)
  t:ramp("Bass", "f1_cutoff", 300, 2400)
end)
```

### `t.n`

How many turns the loop has had: 0 on the first.

```lua
seq.loop("roots", {every = 4}, function(t)
  local roots = {"a1", "f1", "c2", "g1"}
  t:play("Bass", roots[t.n % 4 + 1], {len = 3})
end)
```

### `t.period`

How many beats long the loop is.

```lua
seq.loop("hold", {every = 8}, function(t)
  t:play("Pad", "a2", {len = t.period})
end)
```

### `t.start`

The beat of the song that this turn began on.

```lua
seq.loop("later", {every = 4}, function(t)
  if t.start >= 16 then t:play("Keys", "c4") end
end)
```

### `t.pos`

The beat of the song that t is at now.

```lua
seq.loop("where", {every = 4}, function(t)
  t:wait(1)
  print(t.pos)
end)
```

## Notes and patterns

A note is a letter, then # or b if it needs one, then a number for how high: c3 is middle C. The kit's drums are notes too, from c1 up: kick, rim, snare, clap, closed hat (e1), open hat, low, mid and high tom (g#1), crash, ride, cowbell, shaker (c2), boom, another snare and pedal hat (d#2).

### `key(note)`

A note's number, from 0 to 127. Add 12 and it's an octave higher.

```lua
print(key("c3") + 12)
```

### `pattern.parse(steps)`

Turns a row of notes into a list, to change before t:steps plays it.

```lua
local riff = pattern.parse("a1 ~ c2 e2")
```

### `pattern.rev(list)`

The same list backwards.

```lua
local back = pattern.rev(pattern.parse("a1 c2 e2"))
```

### `pattern.rotate(list, n)`

The same list, begun n steps further on.

```lua
local later = pattern.rotate(pattern.parse("a1 c2 e2 g2"), 1)
```

### `pattern.euclid(hits, steps, rotate)`

A list of true and false, with the trues spread as evenly as they'll go.

```lua
local beat = pattern.euclid(3, 8)
```

## Sounds

A patch is all the settings of one of Prismo's own synth sounds. Changing one is heard once you give it to a track.

### `patch.load(name)`

One of the synth's sounds, to change, by the name it has in Prismo.

```lua
local p = patch.load("Bass · Deep sub")
p.f1_cutoff = 600
host.track("Bass").patch = p
```

### `patch.new()`

A plain sound to build up from.

```lua
local p = patch.new()
```

### `p.control = value`

Changes one of a sound's controls. Those with choices take the choice's name.

```lua
local p = patch.new()
p.f1_cutoff = 1200
p.f1_type = "ladder"
```

### `p.group.control = value`

The same, a group at a time: p.a, p.f1, p.lfo[3], p.fx[2].

```lua
local p = patch.new()
p.a.unison = 7
```

### `p:mutate(amount, group)`

A new sound that's a little different: 0.05 is a nudge, and 0.5 is wild. With a group, only that changes.

```lua
local odd = patch.load("Reese"):mutate(0.1, "f1")
```

### `patch.morph(a, b, t)`

A sound between two others: 0 is the first, and 1 the second.

```lua
local half = patch.morph(patch.new(), patch.load("Reese"), 0.5)
```

### `p:copy()`

The same sound again, to change on its own.

```lua
local p = patch.load("Reese")
local q = p:copy()
```

### `p:values()`

The controls that have been changed, and what to.

```lua
print(patch.load("Reese"):values().f1_cutoff)
```

### `patch.params()`

The names of all the controls there are.

```lua
print(#patch.params())
```

## Your song

host is Prismo itself. What it does to your song can be undone like anything else.

### `host.track(name)`

One of your tracks. The mixer's last one is "Master".

```lua
local bass = host.track("Bass")
```

### `host.tracks()`

The names of all your tracks.

```lua
for i, name in ipairs(host.tracks()) do print(name) end
```

### `host.add(name, sound)`

Adds a track, if there isn't one with that name. The sound is as it's called in Prismo, or a patch, or "Audio".

```lua
host.add("Lead", "Prism · Pluck")
host.add("More drums", "Kit")
```

### `host.marker(name, beat)`

Names a part of the song, from that beat on.

```lua
host.marker("Drop", 16)
```

### `host.tempo(bpm)`

The same as seq.tempo.

```lua
host.tempo(96)
```

### `host.command(name)`

Does anything that Find can, by its name there.

```lua
host.command("Undo")
```

### `host.play()`

Plays the song.

```lua
host.play()
```

### `host.stop()`

Stops it.

```lua
host.stop()
```

### `host.has(name)`

Whether host can do something, by name.

```lua
print(host.has("marker"))
```

## A track

What you can do with a track from host.track or host.add. Read any of these too: print(track.volume).

### `track.volume = dB`

How loud it is: 0 is as it was made, and -70 is silent.

```lua
host.track("Bass").volume = -6
```

### `track.pan = place`

Where it is: -1 is left, 0 the middle and 1 right.

```lua
host.track("Keys").pan = 0.3
```

### `track.shift = ms`

How many milliseconds later it plays than it's written, up to 100. Below 0 is earlier.

```lua
host.track("Keys").shift = -15
```

### `track.mute = true`

Silences it.

```lua
host.track("Pad").mute = true
```

### `track.solo = true`

Silences all the others.

```lua
host.track("Bass").solo = false
```

### `track.instrument = sound`

What it plays with, as it's called in Prismo.

```lua
host.track("Keys").instrument = "Prism · Pluck"
```

### `track.patch = patch`

What it plays with, from a patch.

```lua
host.track("Bass").patch = patch.load("Reese")
```

### `track.name = name`

What it's called. Loops that play it by its old name need the new one.

```lua
host.track("Bass").name = "Low end"
```

### `track.kind`

What it's for: "instrument", "audio", "group" or "return".

```lua
print(host.track("Bass").kind)
```

### `track:clip(start, length, notes, name)`

Adds a clip. Its notes are a row of steps, or a list with each one's note, start, length and how hard.

```lua
local bass = host.track("Bass")
bass:clip(0, 4, "a1 ~ c2 e2")
bass:clip(4, 4, {{"a1", 0, 2, 0.9}, {"e2", 2, 1}}, "Answer")
```

### `track:set(control, value)`

Sets one of its sound's controls. Those with choices take the choice's name.

```lua
host.track("Bass"):set("f1_cutoff", 800)
```

### `track:device(kind)`

Adds an effect after those it has, and gives it to you to change.

```lua
local eq = host.track("Master"):device("eq4")
eq.band_1_gain = -3
```

### `track:devices(kind)`

The effects it has, in order: all of them, or only those of a kind.

```lua
for i, effect in ipairs(host.track("Bass"):devices()) do print(i, effect.name) end
```

### `track:clips()`

The clips it has on the timeline.

```lua
for i, clip in ipairs(host.track("Bass"):clips()) do print(clip.name, clip.start) end
```

### `track:find(name)`

The clip with that name. Give it a beat instead for the clip that's there.

```lua
local bass = host.track("Bass")
bass:clip(64, 4, "a1 ~ c2 e2", "Answer")
bass:find("Answer").mute = true
print(bass:find(65).name)
```

### `track:remove()`

Takes it out of the song, with all that's in it.

```lua
host.track("Keys"):remove()
```

## An effect

What you can do with an effect from track:device or track:devices. Its knobs have the names they have in Prismo, in small letters and with _ for a space, and go by what they show: Hz, dB, ms. What's shown as a percentage goes from 0 to 1.

### `effect.knob = value`

Turns a knob, or reads it. Those with choices take the choice's name.

```lua
local eq = host.track("Master"):device("eq4")
eq.band_1_shape = "low shelf"
eq.band_1_freq = 120
eq.band_1_gain = -3
print(eq.band_1_gain)
```

### `effect:knobs()`

The names of its knobs.

```lua
local eq = host.track("Master"):device("eq4")
for i, knob in ipairs(eq:knobs()) do print(knob, eq[knob]) end
```

### `effect.on = true`

Whether it's on.

```lua
for i, effect in ipairs(host.track("Bass"):devices()) do effect.on = false end
```

### `effect.listens_to = track`

The track that a compressor or a gate goes by, in place of its own. nil puts that back.

```lua
local comp = host.track("Bass"):device("compressor")
comp.listens_to = "Drums"
```

### `effect.part = number`

Which part of the split before it it's for, from 1. nil is all of the sound.

```lua
local bass = host.track("Bass")
bass:device("split")
local echo = bass:device("delay")
echo.part = 2
```

### `effect.kind`

What it is, as track:device takes it.

```lua
print(host.track("Master"):device("limiter").kind)
```

### `effect.name`

What it's called in Prismo.

```lua
print(host.track("Master"):device("limiter").name)
```

### `effect:device(kind)`

Adds another effect to the same track, so you can write them in a row.

```lua
host.track("Pad"):device("chorus"):device("reverb")
```

### `effect:remove()`

Takes it off, and what's in it if it's a split.

```lua
for i, effect in ipairs(host.track("Bass"):devices("reverb")) do effect:remove() end
```

## A clip

What you can do with a clip from track:find or track:clips. A recording can be moved, silenced and removed, and has no notes to read.

### `clip.notes = notes`

Its notes, each with a key, start, len and vel, and a chance or flam if it has one. What you read is a copy: change it, then put it back. It takes steps in quotes as well.

```lua
local bass = host.track("Bass")
bass:clip(64, 4, "a1 ~ c2 e2", "Answer")
local clip = bass:find("Answer")
local notes = clip.notes
for i, n in ipairs(notes) do n.key = n.key + 12 end
clip.notes = notes
```

### `clip.name = name`

What it's called.

```lua
for i, clip in ipairs(host.track("Bass"):clips()) do clip.name = "Bass line " .. i end
```

### `clip.start = beat`

Where it starts, in beats from the start of the song.

```lua
for i, clip in ipairs(host.track("Bass"):clips()) do clip.start = clip.start + 4 end
```

### `clip.mute = true`

Silences it.

```lua
for i, clip in ipairs(host.track("Bass"):clips()) do clip.mute = i > 1 end
```

### `clip.length`

How long it is, in beats.

```lua
for i, clip in ipairs(host.track("Bass"):clips()) do print(clip.length) end
```

### `clip.kind`

"notes" or "recording".

```lua
for i, clip in ipairs(host.track("Bass"):clips()) do print(clip.kind) end
```

### `clip:remove()`

Takes it out of the song.

```lua
for i, clip in ipairs(host.track("Bass"):clips()) do clip:remove() end
```

## A MIDI controller

Say what the knobs and keys of a controller do. It goes on until you run something else in their place, or clear it.

### `midi.cc(number, function(v) … end, channel)`

What a knob or slider does. v goes from 0 to 1.

```lua
midi.cc(21, function(v)
  host.track("Bass").volume = -40 + v * 40
end)
```

### `midi.note(function(note, vel, on) … end, channel)`

What a key does as it's pressed (on is true) and let go.

```lua
midi.note(function(note, vel, on)
  if on then print(note) end
end)
```

### `midi.on(function(status, a, b) … end)`

Everything it sends, just as it comes.

```lua
midi.on(function(status, a, b) print(status, a, b) end)
```

### `midi.clear()`

Forgets all of these.

```lua
midi.clear()
```

## Wish itself

Wish is the language Lua with all this added, so everything in Lua works too. A script that runs for more than a few seconds is stopped.

### `-- words`

A comment: Wish leaves it alone.

```lua
-- the quiet part
```

### `local name = value`

Gives something a name, to use again.

```lua
local root = "a1"
```

### `print(…)`

Writes in the console, to see what something is.

```lua
print("here", 1 + 1)
```

### `if … then … else … end`

Does one thing or another. == asks if two are the same, and ~= if they aren't.

```lua
if #host.tracks() == 0 then
  print("empty")
else
  print("not empty")
end
```

### `for i = 1, 4 do … end`

Does something so many times.

```lua
for i = 1, 4 do
  host.marker("Part " .. i, (i - 1) * 16)
end
```

### `for i, x in ipairs(list) do … end`

Does something with each thing in a list.

```lua
for i, note in ipairs({"a1", "c2"}) do
  print(i, note)
end
```

### `a .. b`

Joins words together.

```lua
print("Part " .. 2)
```
