// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Everything there is to write in Wish: what Prismo's Help shows, what docs/reference.md is
//! made from (`make docs`), and where a misspelt name's meaning is looked up. The tests run
//! every example here, and hold the list to what there really is.

/// Some of Wish that goes together.
pub struct Section {
    pub title: &'static str,
    pub about: &'static str,
    pub entries: &'static [Entry],
}

/// One thing to write.
#[derive(Debug, PartialEq)]
pub struct Entry {
    /// How it's written, with what goes in it.
    pub how: &'static str,
    pub what: &'static str,
    /// What can go in its braces, and what each does.
    pub options: &'static [(&'static str, &'static str)],
    pub example: &'static str,
}

impl Entry {
    /// Its name alone: "t:play".
    pub fn name(&self) -> &'static str {
        self.how.split(['(', ' ']).next().unwrap_or(self.how)
    }
}

/// Every name there is.
pub fn names() -> impl Iterator<Item = &'static str> {
    SECTIONS.iter().flat_map(|s| s.entries).map(Entry::name)
}

const fn e(how: &'static str, what: &'static str, example: &'static str) -> Entry {
    Entry { how, what, options: &[], example }
}

const fn with(
    how: &'static str,
    what: &'static str,
    options: &'static [(&'static str, &'static str)],
    example: &'static str,
) -> Entry {
    Entry { how, what, options, example }
}

pub const SECTIONS: &[Section] = &[
    Section {
        title: "Loops",
        about: "A loop is some code that runs every so many beats while the song plays. Run it again with the same name \
                and the new one takes over on its next turn.",
        entries: &[
            with(
                "seq.loop(name, {every = beats}, function(t) … end)",
                "Starts a loop, or changes the one with that name.",
                &[
                    ("every", "how many beats before it goes round again (1)"),
                    ("offset", "how many beats later than the bar it starts (0)"),
                ],
                "seq.loop(\"hats\", {every = 1}, function(t)\n  t:play(\"Drums\", \"e1\")\nend)",
            ),
            e("seq.stop(name)", "Stops a loop. With no name, stops them all.", "seq.stop(\"hats\")"),
            e("seq.loops()", "The names of the loops that are running.", "print(#seq.loops())"),
            e(
                "seq.tempo(bpm, from, {smooth = true})",
                "Sets how fast the song goes, in beats a minute, from that beat on, or from the start if you don't say \
                 which. Changes after that stay as they are. Smooth, it gets there little by little, from the \
                 change before.",
                "seq.tempo(118)\nseq.tempo(118, 32)\nseq.tempo(140, 48, {smooth = true})",
            ),
            e(
                "seq.swing(amount)",
                "Plays every other sixteenth late, in clips that haven't a feel of their own: 0 is straight and 1 is a \
                 triplet. Loops play as they're written until they're made into clips. With nothing in it, it's how \
                 much there is now.",
                "seq.swing(0.4)\nprint(seq.swing())",
            ),
        ],
    },
    Section {
        title: "In a loop",
        about: "t is where the loop has got to. It starts at the beginning of each turn, and what you play goes there. \
                A track is its name, or what host.track gives you.",
        entries: &[
            with(
                "t:play(track, note, {…})",
                "Plays a note, or a chord if you give it a list.",
                &[
                    ("len", "how long it lasts, in beats (0.25)"),
                    ("vel", "how hard it's played, from 0 to 1 (0.8)"),
                    ("at", "how many beats after t (0)"),
                ],
                "seq.loop(\"chord\", {every = 4}, function(t)\n  t:play(\"Pad\", {\"a2\", \"c3\", \"e3\"}, {len = 3.5, vel = 0.6})\nend)",
            ),
            with(
                "t:steps(track, steps, {…})",
                "Plays a row of notes, spread evenly over the loop. ~ is a rest, and notes in [ ] share one step.",
                &[
                    ("len", "how much of its step each note fills (0.9)"),
                    ("vel", "how hard they're played, from 0 to 1 (0.8)"),
                    ("over", "how many beats they're spread over (the whole loop)"),
                ],
                "seq.loop(\"bass\", {every = 4}, function(t)\n  t:steps(\"Bass\", \"a1 ~ a1 [c2 e2]\")\nend)",
            ),
            with(
                "t:euclid(track, note, hits, steps, {…})",
                "Plays one note so many times, spread as evenly as they'll go over so many steps.",
                &[
                    ("rotate", "starts so many steps further round (0)"),
                    ("len", "how much of its step each note fills (0.5)"),
                    ("vel", "how hard it's played, from 0 to 1 (0.8)"),
                    ("over", "how many beats they're spread over (the whole loop)"),
                ],
                "seq.loop(\"kick\", {every = 4}, function(t)\n  t:euclid(\"Drums\", \"c1\", 5, 16)\nend)",
            ),
            e(
                "t:wait(beats)",
                "Moves t on, so what comes next plays later.",
                "seq.loop(\"two\", {every = 2}, function(t)\n  t:play(\"Bass\", \"a1\"):wait(1.5):play(\"Bass\", \"c2\")\nend)",
            ),
            e(
                "t:at(beat)",
                "Moves t to a beat of the loop, counting from 0.",
                "seq.loop(\"late\", {every = 4}, function(t)\n  t:at(3):play(\"Keys\", \"e4\")\nend)",
            ),
            e(
                "t:every(n, offset)",
                "True on every nth turn, from the first. With an offset, from that many turns later.",
                "seq.loop(\"fill\", {every = 4}, function(t)\n  if t:every(4, 3) then t:steps(\"Drums\", \"d1 d1 d1 d1\") end\nend)",
            ),
            e(
                "t:chance(p)",
                "True some of the time: 0 is never, 0.5 is half the time and 1 is always.",
                "seq.loop(\"maybe\", {every = 1}, function(t)\n  if t:chance(0.3) then t:play(\"Keys\", \"g4\") end\nend)",
            ),
            e(
                "t:pick(list)",
                "One of a list, at random.",
                "seq.loop(\"tune\", {every = 1}, function(t)\n  t:play(\"Keys\", t:pick({\"e4\", \"g4\", \"a4\"}))\nend)",
            ),
            e(
                "t:rand(low, high)",
                "A number at random between two. With none, it's between 0 and 1.",
                "seq.loop(\"soft\", {every = 1}, function(t)\n  t:play(\"Keys\", \"e4\", {vel = t:rand(0.3, 0.7)})\nend)",
            ),
            e(
                "t:set(track, control, value)",
                "Sets one of a sound's controls at that moment.",
                "seq.loop(\"dark\", {every = 8}, function(t)\n  t:set(\"Bass\", \"f1_cutoff\", 300)\nend)",
            ),
            with(
                "t:ramp(track, control, from, to, {…})",
                "Moves one of a sound's controls smoothly from one value to another.",
                &[
                    ("over", "how many beats it takes (the whole loop)"),
                    ("steps", "how many small moves it's made of (16)"),
                ],
                "seq.loop(\"open\", {every = 8}, function(t)\n  t:ramp(\"Bass\", \"f1_cutoff\", 300, 2400)\nend)",
            ),
            e(
                "t.n",
                "How many turns the loop has had: 0 on the first.",
                "seq.loop(\"roots\", {every = 4}, function(t)\n  local roots = {\"a1\", \"f1\", \"c2\", \"g1\"}\n  t:play(\"Bass\", roots[t.n % 4 + 1], {len = 3})\nend)",
            ),
            e(
                "t.period",
                "How many beats long the loop is.",
                "seq.loop(\"hold\", {every = 8}, function(t)\n  t:play(\"Pad\", \"a2\", {len = t.period})\nend)",
            ),
            e(
                "t.start",
                "The beat of the song that this turn began on.",
                "seq.loop(\"later\", {every = 4}, function(t)\n  if t.start >= 16 then t:play(\"Keys\", \"c4\") end\nend)",
            ),
            e(
                "t.pos",
                "The beat of the song that t is at now.",
                "seq.loop(\"where\", {every = 4}, function(t)\n  t:wait(1)\n  print(t.pos)\nend)",
            ),
        ],
    },
    Section {
        title: "Notes and patterns",
        about: "A note is a letter, then # or b if it needs one, then a number for how high: c3 is middle C. The kit's \
                drums are notes too, from c1 up: kick, rim, snare, clap, closed hat (e1), open hat, low, mid and high \
                tom (g#1), crash, ride, cowbell, shaker (c2), boom, another snare and pedal hat (d#2).",
        entries: &[
            e(
                "key(note)",
                "A note's number, from 0 to 127. Add 12 and it's an octave higher.",
                "print(key(\"c3\") + 12)",
            ),
            e(
                "pattern.parse(steps)",
                "Turns a row of notes into a list, to change before t:steps plays it.",
                "local riff = pattern.parse(\"a1 ~ c2 e2\")",
            ),
            e("pattern.rev(list)", "The same list backwards.", "local back = pattern.rev(pattern.parse(\"a1 c2 e2\"))"),
            e(
                "pattern.rotate(list, n)",
                "The same list, begun n steps further on.",
                "local later = pattern.rotate(pattern.parse(\"a1 c2 e2 g2\"), 1)",
            ),
            e(
                "pattern.euclid(hits, steps, rotate)",
                "A list of true and false, with the trues spread as evenly as they'll go.",
                "local beat = pattern.euclid(3, 8)",
            ),
        ],
    },
    Section {
        title: "Sounds",
        about: "A patch is all the settings of one of Prismo's own synth sounds. Changing one is heard once you give it \
                to a track.",
        entries: &[
            e(
                "patch.load(name)",
                "One of the synth's sounds, to change, by the name it has in Prismo.",
                "local p = patch.load(\"Bass · Deep sub\")\np.f1_cutoff = 600\nhost.track(\"Bass\").patch = p",
            ),
            e("patch.new()", "A plain sound to build up from.", "local p = patch.new()"),
            e(
                "p.control = value",
                "Changes one of a sound's controls. Those with choices take the choice's name.",
                "local p = patch.new()\np.f1_cutoff = 1200\np.f1_type = \"ladder\"",
            ),
            e(
                "p.group.control = value",
                "The same, a group at a time: p.a, p.f1, p.lfo[3], p.fx[2].",
                "local p = patch.new()\np.a.unison = 7",
            ),
            e(
                "p:mutate(amount, group)",
                "A new sound that's a little different: 0.05 is a nudge, and 0.5 is wild. With a group, only that changes.",
                "local odd = patch.load(\"Reese\"):mutate(0.1, \"f1\")",
            ),
            e(
                "patch.morph(a, b, t)",
                "A sound between two others: 0 is the first, and 1 the second.",
                "local half = patch.morph(patch.new(), patch.load(\"Reese\"), 0.5)",
            ),
            e(
                "p:copy()",
                "The same sound again, to change on its own.",
                "local p = patch.load(\"Reese\")\nlocal q = p:copy()",
            ),
            e(
                "p:values()",
                "The controls that have been changed, and what to.",
                "print(patch.load(\"Reese\"):values().f1_cutoff)",
            ),
            e("patch.params()", "The names of all the controls there are.", "print(#patch.params())"),
        ],
    },
    Section {
        title: "Your song",
        about: "host is Prismo itself. What it does to your song can be undone like anything else.",
        entries: &[
            e(
                "host.track(name)",
                "One of your tracks. The mixer's last one is \"Master\".",
                "local bass = host.track(\"Bass\")",
            ),
            e(
                "host.tracks()",
                "The names of all your tracks.",
                "for i, name in ipairs(host.tracks()) do print(name) end",
            ),
            e(
                "host.add(name, sound)",
                "Adds a track, if there isn't one with that name. The sound is as it's called in Prismo, or a patch, or \
                 \"Audio\", \"Group\" or \"Return\" (a shared effect).",
                "host.add(\"Lead\", \"Prism · Pluck\")\nhost.add(\"More drums\", \"Kit\")",
            ),
            e(
                "host.time_signature(signature, bar)",
                "How many beats are in a bar, from that bar on, or from the start if you don't say which. Beats are \
                 always quarter notes here, so a bar of 6/8 is 3 long. Giving a bar what the one before it has takes \
                 a change out.",
                "host.time_signature(\"3/4\")\nhost.time_signature(\"6/8\", 17)",
            ),
            e(
                "host.time_signatures()",
                "The one the song begins with, and each change, with its bar and signature.",
                "for i, t in ipairs(host.time_signatures()) do print(t.bar, t.signature) end",
            ),
            e(
                "host.bar(number)",
                "The beat that a bar starts on, whatever the time signatures before it. The first bar is 1.",
                "host.marker(\"Chorus\", host.bar(17))",
            ),
            e("host.marker(name, beat)", "Names a part of the song, from that beat on.", "host.marker(\"Drop\", 16)"),
            e(
                "host.remove_marker(name)",
                "Takes a part's name off the song. What's in that part stays.",
                "host.remove_marker(\"Drop\")",
            ),
            e(
                "host.clear()",
                "Empties the song, to start again: its tracks, parts, tempo, time signatures and tuning, what's on the Master, and \
                 the rest. Only its name, its file and what's written in the Wish tab stay. It stops your loops too. One \
                 Undo brings it all back.",
                "host.clear()\nhost.tempo(96)",
            ),
            e("host.tempo(bpm, from, {smooth = true})", "The same as seq.tempo.", "host.tempo(96)"),
            e(
                "host.tempos()",
                "The tempo the song begins with, and each change, with its beat, its bpm and whether it's smooth.",
                "for i, t in ipairs(host.tempos()) do print(t.beat, t.bpm) end",
            ),
            e(
                "host.remove_tempo(beat)",
                "Takes out the change of tempo at that beat.",
                "host.tempo(140, 32)\nhost.remove_tempo(32)",
            ),
            e(
                "host.tuning(tuning, root)",
                "What the song's keys are tuned to, and the note it's built up from (c): \"just\", \"pythagorean\", \
                 \"meantone\", \"werckmeister\", \"quarter tones\", \"five equal steps\", or \"equal\" for the usual \
                 twelve. Or a list of your own steps above that note, in cents or as ratios, with the last where it \
                 begins again. With nothing in it, it's the name, cents and root there are now.",
                "host.tuning(\"just\", \"g\")\nhost.tuning({\"9/8\", \"5/4\", \"3/2\", \"5/3\", 1200})\nhost.tuning(\"equal\")",
            ),
            e("host.command(name)", "Does anything that Find can, by its name there.", "host.command(\"Undo\")"),
            e("host.play()", "Plays the song.", "host.play()"),
            e("host.stop()", "Stops it.", "host.stop()"),
            e("host.has(name)", "Whether host can do something, by name.", "print(host.has(\"marker\"))"),
        ],
    },
    Section {
        title: "A track",
        about: "What you can do with a track from host.track or host.add. Read any of these too: print(track.volume).",
        entries: &[
            e(
                "track.volume = dB",
                "How loud it is: 0 is as it was made, and -70 is silent.",
                "host.track(\"Bass\").volume = -6",
            ),
            e(
                "track.pan = place",
                "Where it is: -1 is left, 0 the middle and 1 right.",
                "host.track(\"Keys\").pan = 0.3",
            ),
            e(
                "track.shift = ms",
                "How many milliseconds later it plays than it's written, up to 100. Below 0 is earlier.",
                "host.track(\"Keys\").shift = -15",
            ),
            e("track.mute = true", "Silences it.", "host.track(\"Pad\").mute = true"),
            e("track.solo = true", "Silences all the others.", "host.track(\"Bass\").solo = false"),
            e(
                "track.instrument = sound",
                "What it plays with, as it's called in Prismo.",
                "host.track(\"Keys\").instrument = \"Prism · Pluck\"",
            ),
            e(
                "track.patch = patch",
                "What it plays with, from a patch.",
                "host.track(\"Bass\").patch = patch.load(\"Reese\")",
            ),
            e(
                "track.name = name",
                "What it's called. Loops that play it by its old name need the new one.",
                "host.track(\"Bass\").name = \"Low end\"",
            ),
            e(
                "track.kind",
                "What it's for: \"instrument\", \"audio\", \"group\" or \"return\".",
                "print(host.track(\"Bass\").kind)",
            ),
            e(
                "track:clip(start, length, notes, name)",
                "Adds a clip. Its notes are a row of steps, or a list with each one's note, start, length and how hard.",
                "local bass = host.track(\"Bass\")\nbass:clip(0, 4, \"a1 ~ c2 e2\")\nbass:clip(4, 4, {{\"a1\", 0, 2, 0.9}, {\"e2\", 2, 1}}, \"Answer\")",
            ),
            e(
                "track:set(control, value)",
                "Sets one of its sound's controls. Those with choices take the choice's name.",
                "host.track(\"Bass\"):set(\"f1_cutoff\", 800)",
            ),
            e(
                "track:device(kind)",
                "Adds an effect after those it has, and gives it to you to change.",
                "local eq = host.track(\"Master\"):device(\"eq4\")\neq.band_1_gain = -3",
            ),
            e(
                "track:devices(kind)",
                "The effects it has, in order: all of them, or only those of a kind.",
                "for i, effect in ipairs(host.track(\"Bass\"):devices()) do print(i, effect.name) end",
            ),
            e(
                "track:clips()",
                "The clips it has on the timeline.",
                "for i, clip in ipairs(host.track(\"Bass\"):clips()) do print(clip.name, clip.start) end",
            ),
            e(
                "track:find(name)",
                "The clip with that name. Give it a beat instead for the clip that's there.",
                "local bass = host.track(\"Bass\")\nbass:clip(64, 4, \"a1 ~ c2 e2\", \"Answer\")\nbass:find(\"Answer\").mute = true\nprint(bass:find(65).name)",
            ),
            e(
                "track.group = track",
                "The group it's in: a track that others go through, which host.add makes. nil takes it out.",
                "host.add(\"Band\", \"Group\").volume = -3\nhost.track(\"Bass\").group = \"Band\"\nhost.track(\"Keys\").group = \"Band\"",
            ),
            with(
                "track:send(track, dB, {…})",
                "Sends some of it to a shared effect as well, which is a \"Return\" that host.add makes. Send there again \
                 to change how much, from -60 (none) to 6.",
                &[("pre", "true to send as much even when the track's turned down (false)")],
                "local room = host.add(\"Room\", \"Return\")\nroom:device(\"reverb\")\nhost.track(\"Keys\"):send(\"Room\", -12)\nhost.track(\"Pad\"):send(\"Room\", -6, {pre = true})",
            ),
            e(
                "track:sends()",
                "What it sends: a list, each with the track it's to, its level in dB, and whether it's pre.",
                "for i, s in ipairs(host.track(\"Bass\"):sends()) do print(s.to, s.level, s.pre) end",
            ),
            e(
                "track:unsend(track)",
                "Stops sending to a shared effect.",
                "host.add(\"Room\", \"Return\")\nhost.track(\"Keys\"):send(\"Room\", -12)\nhost.track(\"Keys\"):unsend(\"Room\")",
            ),
            e(
                "track:automate(control, points)",
                "Has a control follow a line along the song. The control is \"volume\", \"pan\", \"send to Room\", or one of \
                 its sound's. Each point is its beat from the start of the song, and a value: the line goes straight \
                 from each to the next. A third number bends it: below 0 it's quick at first, above 0 quick at the end, as far as \
                 -1 and 1. Two points on one beat are a jump. This is in place of any line it had, and {} takes that away.",
                "local bass = host.track(\"Bass\")\nbass:automate(\"volume\", {{0, -30}, {16, -6}})\nbass:automate(\"f1_cutoff\", {{0, 300}, {16, 4000, 0.5}, {32, 300}})",
            ),
            e(
                "track:automation(control)",
                "A control's line, or nil: a list of points with a beat and a value, and a bend if it has one. What you \
                 read is a copy. Change it, then put it back with automate. Its on is false if it's switched off.",
                "local bass = host.track(\"Bass\")\nbass:automate(\"volume\", {{0, -30}, {16, -6}})\nlocal line = bass:automation(\"volume\")\nline[#line + 1] = {beat = 32, value = -60}\nbass:automate(\"volume\", line)",
            ),
            e(
                "track:automated()",
                "The names of its controls that follow a line. An effect's are the effect's own.",
                "for i, control in ipairs(host.track(\"Bass\"):automated()) do print(control) end",
            ),
            e(
                "track:motion(kind, settings)",
                "Adds something that moves its controls by itself: \"lfo\" (over and over, in time), \"envelope\" (on each \
                 note), \"follower\" (by how loud a track is), \"steps\", \"shape\" (a sum of your own) or \"knob\" (one knob \
                 for several things). Then say what it moves.",
                "local wobble = host.track(\"Bass\"):motion(\"lfo\", {beats = 1, wave = \"triangle\"})\nwobble:move(\"f1_cutoff\", 0.2)",
            ),
            e(
                "track:motions()",
                "All the motion it has.",
                "for i, motion in ipairs(host.track(\"Bass\"):motions()) do print(motion.name, motion.kind) end",
            ),
            e("track:remove()", "Takes it out of the song, with all that's in it.", "host.track(\"Keys\"):remove()"),
        ],
    },
    Section {
        title: "An effect",
        about: "What you can do with an effect from track:device or track:devices. Its knobs have the names they have \
                in Prismo, in small letters and with _ for a space, and go by what they show: Hz, dB, ms. What's \
                shown as a percentage goes from 0 to 1.",
        entries: &[
            e(
                "effect.knob = value",
                "Turns a knob, or reads it. Those with choices take the choice's name.",
                "local eq = host.track(\"Master\"):device(\"eq4\")\neq.band_1_shape = \"low shelf\"\neq.band_1_freq = 120\neq.band_1_gain = -3\nprint(eq.band_1_gain)",
            ),
            e(
                "effect:knobs()",
                "The names of its knobs.",
                "local eq = host.track(\"Master\"):device(\"eq4\")\nfor i, knob in ipairs(eq:knobs()) do print(knob, eq[knob]) end",
            ),
            e(
                "effect.on = true",
                "Whether it's on.",
                "for i, effect in ipairs(host.track(\"Bass\"):devices()) do effect.on = false end",
            ),
            e(
                "effect.listens_to = track",
                "The track that a compressor or a gate goes by, in place of its own. nil puts that back.",
                "local comp = host.track(\"Bass\"):device(\"compressor\")\ncomp.listens_to = \"Drums\"",
            ),
            e(
                "effect.part = number",
                "Which part of the split before it it's for, from 1. nil is all of the sound.",
                "local bass = host.track(\"Bass\")\nbass:device(\"split\")\nlocal echo = bass:device(\"delay\")\necho.part = 2",
            ),
            e(
                "effect.kind",
                "What it is, as track:device takes it.",
                "print(host.track(\"Master\"):device(\"limiter\").kind)",
            ),
            e("effect.name", "What it's called in Prismo.", "print(host.track(\"Master\"):device(\"limiter\").name)"),
            e(
                "effect:device(kind)",
                "Adds another effect to the same track, so you can write them in a row.",
                "host.track(\"Pad\"):device(\"chorus\"):device(\"reverb\")",
            ),
            e(
                "effect:automate(knob, points)",
                "Has a knob follow a line along the song, as track:automate does for the track's own controls. One with \
                 choices takes their names.",
                "local eq = host.track(\"Master\"):device(\"eq4\")\neq:automate(\"band_1_gain\", {{0, -12}, {16, 0}})",
            ),
            e(
                "effect:automation(knob)",
                "A knob's line, or nil, as track:automation gives it.",
                "local eq = host.track(\"Master\"):device(\"eq4\")\nprint(eq:automation(\"band_1_gain\") == nil)",
            ),
            e(
                "effect:automated()",
                "The names of its knobs that follow a line.",
                "for i, effect in ipairs(host.track(\"Bass\"):devices()) do print(#effect:automated()) end",
            ),
            e(
                "effect:remove()",
                "Takes it off, and what's in it if it's a split.",
                "for i, effect in ipairs(host.track(\"Bass\"):devices(\"reverb\")) do effect:remove() end",
            ),
        ],
    },
    Section {
        title: "Motion",
        about: "What you can do with what track:motion and track:motions give you. It moves controls on its own track, \
                each round where it's set to.",
        entries: &[
            e(
                "motion:move(control, depth)",
                "Moves one of the track's controls, or an effect's knob if you give the effect first. How far is a share \
                 of all that it turns, each way: 0.25 is a quarter, and below 0 is upside down. 0 lets go of it.",
                "local bass = host.track(\"Bass\")\nlocal eq = bass:device(\"eq4\")\nlocal slow = bass:motion(\"lfo\", {beats = 16})\nslow:move(\"pan\", 0.3)\nslow:move(eq, \"band_1_gain\", -0.1)",
            ),
            e(
                "motion:moved()",
                "What it moves: a list, each with its control and depth, and its effect if it's a knob on one.",
                "for i, motion in ipairs(host.track(\"Bass\"):motions()) do\n  for k, x in ipairs(motion:moved()) do print(x.control, x.depth) end\nend",
            ),
            e(
                "motion.beats = beats",
                "How long it takes to go round, from 0.0625 to 64. For steps, how long each one is.",
                "host.track(\"Bass\"):motion(\"lfo\").beats = 8",
            ),
            e(
                "motion.wave = wave",
                "An lfo's: \"sine\", \"triangle\", \"saw\", \"square\" or \"random\".",
                "host.track(\"Bass\"):motion(\"lfo\").wave = \"square\"",
            ),
            e(
                "motion.phase = part",
                "How far round an lfo starts, from 0 to 1.",
                "host.track(\"Bass\"):motion(\"lfo\").phase = 0.5",
            ),
            e(
                "motion.attack = seconds",
                "How long an envelope or a follower takes to rise. motion.release is how long it takes to fall, and an \
                 envelope has a decay, and a sustain from 0 to 1, between them.",
                "local pluck = host.track(\"Bass\"):motion(\"envelope\", {attack = 0.005, decay = 0.2, sustain = 0})\npluck:move(\"f1_cutoff\", 0.3)",
            ),
            e(
                "motion.follows = track",
                "The track a follower goes by, in place of its own. nil puts that back. motion.gain is how much it makes \
                 of it, in dB.",
                "local duck = host.track(\"Pad\"):motion(\"follower\", {gain = 6})\nduck.follows = \"Drums\"\nduck:move(\"volume\", -0.15)",
            ),
            e(
                "motion.steps = list",
                "Where each step is, from -1 to 1, up to 32 of them.",
                "local gate = host.track(\"Pad\"):motion(\"steps\", {beats = 0.5})\ngate.steps = {0, -1, 0, 0, -1, 0, -1, 0}\ngate:move(\"volume\", 0.3)",
            ),
            e(
                "motion.shape = sum",
                "A shape's, in quotes: a sum of x, which goes from 0 to 1 each time round, that comes to -1 to 1.",
                "host.track(\"Bass\"):motion(\"shape\").shape = \"math.sin(x * 2 * math.pi) ^ 3\"",
            ),
            e(
                "motion.value = value",
                "Where a knob's turned to, from 0 to 1.",
                "local more = host.track(\"Bass\"):motion(\"knob\")\nmore:move(\"f1_cutoff\", 0.4)\nmore.value = 0.5",
            ),
            e(
                "motion:automate(points)",
                "Has a knob follow a line along the song, from 0 to 1, as track:automate does. Other kinds go by themselves.",
                "local more = host.track(\"Bass\"):motion(\"knob\")\nmore:move(\"f1_cutoff\", 0.4)\nmore:automate({{0, 0}, {32, 1}})",
            ),
            e(
                "motion:automation()",
                "A knob's line, or nil.",
                "print(host.track(\"Bass\"):motion(\"knob\"):automation() == nil)",
            ),
            e("motion.on = true", "Whether it's on.", "host.track(\"Bass\"):motion(\"lfo\").on = false"),
            e("motion.name = name", "What it's called.", "host.track(\"Bass\"):motion(\"lfo\").name = \"Wobble\""),
            e(
                "motion.kind",
                "What it is, as track:motion takes it.",
                "for i, motion in ipairs(host.track(\"Bass\"):motions()) do print(motion.kind) end",
            ),
            e(
                "motion:remove()",
                "Takes it out. What it moved stays where it's set to.",
                "for i, motion in ipairs(host.track(\"Bass\"):motions()) do motion:remove() end",
            ),
        ],
    },
    Section {
        title: "A clip",
        about: "What you can do with a clip from track:find or track:clips. A recording can be moved, silenced and \
                removed, and has no notes to read.",
        entries: &[
            e(
                "clip.notes = notes",
                "Its notes, each with a key, start, len and vel, and a chance or flam if it has one. What you read is a \
                 copy: change it, then put it back. It takes steps in quotes as well.",
                "local bass = host.track(\"Bass\")\nbass:clip(64, 4, \"a1 ~ c2 e2\", \"Answer\")\nlocal clip = bass:find(\"Answer\")\nlocal notes = clip.notes\nfor i, n in ipairs(notes) do n.key = n.key + 12 end\nclip.notes = notes",
            ),
            e(
                "clip.name = name",
                "What it's called.",
                "for i, clip in ipairs(host.track(\"Bass\"):clips()) do clip.name = \"Bass line \" .. i end",
            ),
            e(
                "clip.start = beat",
                "Where it starts, in beats from the start of the song.",
                "for i, clip in ipairs(host.track(\"Bass\"):clips()) do clip.start = clip.start + 4 end",
            ),
            e(
                "clip.mute = true",
                "Silences it.",
                "for i, clip in ipairs(host.track(\"Bass\"):clips()) do clip.mute = i > 1 end",
            ),
            e(
                "clip.length",
                "How long it is, in beats.",
                "for i, clip in ipairs(host.track(\"Bass\"):clips()) do print(clip.length) end",
            ),
            e(
                "clip.kind",
                "\"notes\" or \"recording\".",
                "for i, clip in ipairs(host.track(\"Bass\"):clips()) do print(clip.kind) end",
            ),
            e(
                "clip:remove()",
                "Takes it out of the song.",
                "for i, clip in ipairs(host.track(\"Bass\"):clips()) do clip:remove() end",
            ),
        ],
    },
    Section {
        title: "A MIDI controller",
        about: "Say what the knobs and keys of a controller do. It goes on until you run something else in their place, \
                or clear it.",
        entries: &[
            e(
                "midi.cc(number, function(v) … end, channel)",
                "What a knob or slider does. v goes from 0 to 1.",
                "midi.cc(21, function(v)\n  host.track(\"Bass\").volume = -40 + v * 40\nend)",
            ),
            e(
                "midi.note(function(note, vel, on) … end, channel)",
                "What a key does as it's pressed (on is true) and let go.",
                "midi.note(function(note, vel, on)\n  if on then print(note) end\nend)",
            ),
            e(
                "midi.on(function(status, a, b) … end)",
                "Everything it sends, just as it comes.",
                "midi.on(function(status, a, b) print(status, a, b) end)",
            ),
            e("midi.clear()", "Forgets all of these.", "midi.clear()"),
        ],
    },
    Section {
        title: "Wish itself",
        about: "Wish is the language Lua with all this added, so everything in Lua works too. A script that runs for \
                more than a few seconds is stopped.",
        entries: &[
            e("-- words", "A comment: Wish leaves it alone.", "-- the quiet part"),
            e("local name = value", "Gives something a name, to use again.", "local root = \"a1\""),
            e("print(…)", "Writes in the console, to see what something is.", "print(\"here\", 1 + 1)"),
            e(
                "if … then … else … end",
                "Does one thing or another. == asks if two are the same, and ~= if they aren't.",
                "if #host.tracks() == 0 then\n  print(\"empty\")\nelse\n  print(\"not empty\")\nend",
            ),
            e(
                "for i = 1, 4 do … end",
                "Does something so many times.",
                "for i = 1, 4 do\n  host.marker(\"Part \" .. i, (i - 1) * 16)\nend",
            ),
            e(
                "for i, x in ipairs(list) do … end",
                "Does something with each thing in a list.",
                "for i, note in ipairs({\"a1\", \"c2\"}) do\n  print(i, note)\nend",
            ),
            e("a .. b", "Joins words together.", "print(\"Part \" .. 2)"),
        ],
    },
];

/// The whole of it as a page to read.
pub fn page() -> String {
    let mut out = String::from(
        "# Everything you can write in Wish\n\n\
         <!-- Made from src/reference.rs by `make docs`. Change it there. -->\n\n\
         This is in Prismo as well: press **?**, then **Wish reference**. What's in brackets after an option is what \
         you get if you leave it out.\n\n",
    );
    for s in SECTIONS {
        out += &format!("- [{}](#{})\n", s.title, s.title.to_lowercase().replace(' ', "-"));
    }
    for s in SECTIONS {
        out += &format!("\n## {}\n\n{}\n", s.title, s.about);
        for e in s.entries {
            out += &format!("\n### `{}`\n\n{}\n", e.how, e.what);
            if !e.options.is_empty() {
                out += "\n";
                e.options.iter().for_each(|(name, what)| out += &format!("- `{name}`: {what}\n"));
            }
            out += &format!("\n```lua\n{}\n```\n", e.example);
        }
    }
    out
}
