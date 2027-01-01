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
- [Motion](#motion)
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

### `seq.tempo(bpm, from, {smooth = true})`

Sets how fast the song goes, in beats a minute, from that beat on, or from the start if you don't say which. Changes after that stay as they are. Smooth, it gets there little by little, from the change before.

```lua
seq.tempo(118)
seq.tempo(118, 32)
seq.tempo(140, 48, {smooth = true})
```

### `seq.swing(amount)`

Plays every other sixteenth late, in clips that haven't a feel of their own: 0 is straight and 1 is a triplet. Loops play as they're written until they're made into clips. With nothing in it, it's how much there is now.

```lua
seq.swing(0.4)
print(seq.swing())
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

Adds a track, if there isn't one with that name. The sound is as it's called in Prismo, or a patch, or "Audio", "Group" or "Return" (a shared effect).

```lua
host.add("Lead", "Prism · Pluck")
host.add("More drums", "Kit")
```

### `host.time_signature(signature, bar)`

How many beats are in a bar, from that bar on, or from the start if you don't say which. Beats are always quarter notes here, so a bar of 6/8 is 3 long. Giving a bar what the one before it has takes a change out.

```lua
host.time_signature("3/4")
host.time_signature("6/8", 17)
```

### `host.time_signatures()`

The one the song begins with, and each change, with its bar and signature.

```lua
for i, t in ipairs(host.time_signatures()) do print(t.bar, t.signature) end
```

### `host.bar(number)`

The beat that a bar starts on, whatever the time signatures before it. The first bar is 1.

```lua
host.marker("Chorus", host.bar(17))
```

### `host.marker(name, beat)`

Names a part of the song, from that beat on.

```lua
host.marker("Drop", 16)
```

### `host.remove_marker(name)`

Takes a part's name off the song. What's in that part stays.

```lua
host.remove_marker("Drop")
```

### `host.clear()`

Empties the song, to start again: its tracks, parts, tempo, time signatures and tuning, what's on the Master, and the rest. Only its name, its file and what's written in the Wish tab stay. It stops your loops too. One Undo brings it all back.

```lua
host.clear()
host.tempo(96)
```

### `host.tempo(bpm, from, {smooth = true})`

The same as seq.tempo.

```lua
host.tempo(96)
```

### `host.tempos()`

The tempo the song begins with, and each change, with its beat, its bpm and whether it's smooth.

```lua
for i, t in ipairs(host.tempos()) do print(t.beat, t.bpm) end
```

### `host.remove_tempo(beat)`

Takes out the change of tempo at that beat.

```lua
host.tempo(140, 32)
host.remove_tempo(32)
```

### `host.tuning(tuning, root)`

What the song's keys are tuned to, and the note it's built up from (c): "just", "pythagorean", "meantone", "werckmeister", "quarter tones", "five equal steps", or "equal" for the usual twelve. Or a list of your own steps above that note, in cents or as ratios, with the last where it begins again. With nothing in it, it's the name, cents and root there are now.

```lua
host.tuning("just", "g")
host.tuning({"9/8", "5/4", "3/2", "5/3", 1200})
host.tuning("equal")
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

### `track.group = track`

The group it's in: a track that others go through, which host.add makes. nil takes it out.

```lua
host.add("Band", "Group").volume = -3
host.track("Bass").group = "Band"
host.track("Keys").group = "Band"
```

### `track:send(track, dB, {…})`

Sends some of it to a shared effect as well, which is a "Return" that host.add makes. Send there again to change how much, from -60 (none) to 6.

- `pre`: true to send as much even when the track's turned down (false)

```lua
local room = host.add("Room", "Return")
room:device("reverb")
host.track("Keys"):send("Room", -12)
host.track("Pad"):send("Room", -6, {pre = true})
```

### `track:sends()`

What it sends: a list, each with the track it's to, its level in dB, and whether it's pre.

```lua
for i, s in ipairs(host.track("Bass"):sends()) do print(s.to, s.level, s.pre) end
```

### `track:unsend(track)`

Stops sending to a shared effect.

```lua
host.add("Room", "Return")
host.track("Keys"):send("Room", -12)
host.track("Keys"):unsend("Room")
```

### `track:automate(control, points)`

Has a control follow a line along the song. The control is "volume", "pan", "send to Room", or one of its sound's. Each point is its beat from the start of the song, and a value: the line goes straight from each to the next. A third number bends it: below 0 it's quick at first, above 0 quick at the end, as far as -1 and 1. Two points on one beat are a jump. This is in place of any line it had, and {} takes that away.

```lua
local bass = host.track("Bass")
bass:automate("volume", {{0, -30}, {16, -6}})
bass:automate("f1_cutoff", {{0, 300}, {16, 4000, 0.5}, {32, 300}})
```

### `track:automation(control)`

A control's line, or nil: a list of points with a beat and a value, and a bend if it has one. What you read is a copy. Change it, then put it back with automate. Its on is false if it's switched off.

```lua
local bass = host.track("Bass")
bass:automate("volume", {{0, -30}, {16, -6}})
local line = bass:automation("volume")
line[#line + 1] = {beat = 32, value = -60}
bass:automate("volume", line)
```

### `track:automated()`

The names of its controls that follow a line. An effect's are the effect's own.

```lua
for i, control in ipairs(host.track("Bass"):automated()) do print(control) end
```

### `track:motion(kind, settings)`

Adds something that moves its controls by itself: "lfo" (over and over, in time), "envelope" (on each note), "follower" (by how loud a track is), "steps", "shape" (a sum of your own) or "knob" (one knob for several things). Then say what it moves.

```lua
local wobble = host.track("Bass"):motion("lfo", {beats = 1, wave = "triangle"})
wobble:move("f1_cutoff", 0.2)
```

### `track:motions()`

All the motion it has.

```lua
for i, motion in ipairs(host.track("Bass"):motions()) do print(motion.name, motion.kind) end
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

### `effect:automate(knob, points)`

Has a knob follow a line along the song, as track:automate does for the track's own controls. One with choices takes their names.

```lua
local eq = host.track("Master"):device("eq4")
eq:automate("band_1_gain", {{0, -12}, {16, 0}})
```

### `effect:automation(knob)`

A knob's line, or nil, as track:automation gives it.

```lua
local eq = host.track("Master"):device("eq4")
print(eq:automation("band_1_gain") == nil)
```

### `effect:automated()`

The names of its knobs that follow a line.

```lua
for i, effect in ipairs(host.track("Bass"):devices()) do print(#effect:automated()) end
```

### `effect:remove()`

Takes it off, and what's in it if it's a split.

```lua
for i, effect in ipairs(host.track("Bass"):devices("reverb")) do effect:remove() end
```

## Motion

What you can do with what track:motion and track:motions give you. It moves controls on its own track, each round where it's set to.

### `motion:move(control, depth)`

Moves one of the track's controls, or an effect's knob if you give the effect first. How far is a share of all that it turns, each way: 0.25 is a quarter, and below 0 is upside down. 0 lets go of it.

```lua
local bass = host.track("Bass")
local eq = bass:device("eq4")
local slow = bass:motion("lfo", {beats = 16})
slow:move("pan", 0.3)
slow:move(eq, "band_1_gain", -0.1)
```

### `motion:moved()`

What it moves: a list, each with its control and depth, and its effect if it's a knob on one.

```lua
for i, motion in ipairs(host.track("Bass"):motions()) do
  for k, x in ipairs(motion:moved()) do print(x.control, x.depth) end
end
```

### `motion.beats = beats`

How long it takes to go round, from 0.0625 to 64. For steps, how long each one is.

```lua
host.track("Bass"):motion("lfo").beats = 8
```

### `motion.wave = wave`

An lfo's: "sine", "triangle", "saw", "square" or "random".

```lua
host.track("Bass"):motion("lfo").wave = "square"
```

### `motion.phase = part`

How far round an lfo starts, from 0 to 1.

```lua
host.track("Bass"):motion("lfo").phase = 0.5
```

### `motion.attack = seconds`

How long an envelope or a follower takes to rise. motion.release is how long it takes to fall, and an envelope has a decay, and a sustain from 0 to 1, between them.

```lua
local pluck = host.track("Bass"):motion("envelope", {attack = 0.005, decay = 0.2, sustain = 0})
pluck:move("f1_cutoff", 0.3)
```

### `motion.follows = track`

The track a follower goes by, in place of its own. nil puts that back. motion.gain is how much it makes of it, in dB.

```lua
local duck = host.track("Pad"):motion("follower", {gain = 6})
duck.follows = "Drums"
duck:move("volume", -0.15)
```

### `motion.steps = list`

Where each step is, from -1 to 1, up to 32 of them.

```lua
local gate = host.track("Pad"):motion("steps", {beats = 0.5})
gate.steps = {0, -1, 0, 0, -1, 0, -1, 0}
gate:move("volume", 0.3)
```

### `motion.shape = sum`

A shape's, in quotes: a sum of x, which goes from 0 to 1 each time round, that comes to -1 to 1.

```lua
host.track("Bass"):motion("shape").shape = "math.sin(x * 2 * math.pi) ^ 3"
```

### `motion.value = value`

Where a knob's turned to, from 0 to 1.

```lua
local more = host.track("Bass"):motion("knob")
more:move("f1_cutoff", 0.4)
more.value = 0.5
```

### `motion:automate(points)`

Has a knob follow a line along the song, from 0 to 1, as track:automate does. Other kinds go by themselves.

```lua
local more = host.track("Bass"):motion("knob")
more:move("f1_cutoff", 0.4)
more:automate({{0, 0}, {32, 1}})
```

### `motion:automation()`

A knob's line, or nil.

```lua
print(host.track("Bass"):motion("knob"):automation() == nil)
```

### `motion.on = true`

Whether it's on.

```lua
host.track("Bass"):motion("lfo").on = false
```

### `motion.name = name`

What it's called.

```lua
host.track("Bass"):motion("lfo").name = "Wobble"
```

### `motion.kind`

What it is, as track:motion takes it.

```lua
for i, motion in ipairs(host.track("Bass"):motions()) do print(motion.kind) end
```

### `motion:remove()`

Takes it out. What it moved stays where it's set to.

```lua
for i, motion in ipairs(host.track("Bass"):motions()) do motion:remove() end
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
