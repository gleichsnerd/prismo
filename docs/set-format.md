# Set format

A Prismo set (a song, in the DAW or on a handheld) is a JSON file. Version 3
(older ones open as they are; everything since version 1 is optional). The
core:

```json
{
  "version": 3,
  "name": "First light",
  "tempo": 112.0,
  "beats_per_bar": 4,
  "loop_start": 0.0,
  "loop_end": 16.0,
  "looping": true,
  "metronome": false,
  "next_id": 9,
  "tracks": [
    {
      "id": 1,
      "name": "Pad",
      "color": 0,
      "instrument": { "kind": "prism", "patch": "Glass pad", "values": [["f1_cutoff", 2400.0]] },
      "volume": -9.0,
      "pan": 0.0,
      "mute": false,
      "solo": false,
      "clips": [
        {
          "id": 5,
          "name": "Chords",
          "start": 0.0,
          "length": 16.0,
          "notes": [{ "key": 57, "start": 0.0, "length": 3.75, "velocity": 0.7 }]
        }
      ]
    }
  ]
}
```

- Times are in **beats** (quarter notes): a clip's `start` from the start of
  the set, a note's `start` from the start of its clip. Notes past a clip's
  `length` don't play; a note that runs past it is cut at the clip's end.
- `volume` is in dB (-60 and below is silent); `pan` runs -1 (left) to 1.
- `shift` is how many milliseconds later than it's written a track is played, up
  to 100, or earlier (below 0). A group's goes for all that's in it. Left out, it's 0.
- `color` indexes the DAW's track colours. `id`s are unique across tracks and
  clips; `next_id` is the next one to hand out.
- `instrument` is one of:
  - `{"kind": "prism", "patch": NAME or null, "values": [[ID, VALUE], ...]}`:
    Prism with a factory patch (or Init, for null), then any values on top, by
    the engine's parameter ids. `"drawn"` is a wavetable in place of oscillator A's own,
    and `"others": [TABLE or null, TABLE or null]` are B's and C's; each is left
    out for the engine's own. A table is text: `w1.`, its name, then up to 32
    waves of 512 points, all joined by dots. The name (UTF-8) and each wave
    (16-bit little-endian) are in URL-safe base64 without padding. The DAW and
    the handheld app both read and write them.
    `"morphs": [{"n": 1, "table": TABLE}, ...]` are the second tables its oscillators
    turn into (`n`: 1 for A, 2 for B, 3 for C), as far as `a_morph` and the others say.
    `"samples": [{"n": 1, "path": FILE, "note": 60.0}, ...]` are recordings its oscillators
    play or are made from (`note`: the one it sounds as it is), and `"shapes": [{"lfo": 1,
    "points": [-1..1, ...]}, ...]` the LFOs drawn by hand. The handheld app plays
    all three (a minute of each recording at most), and writes them back.
  - `{"kind": "kit"}`: Prismo Kit's synthesized kit, pads by note from C1 (36).
  - `{"kind": "sampler", "instrument": "Keys"}`: Prismo Sampler with a
    built-in instrument (`Keys` or `Choir`).
  - `{"kind": "font", "path": FILE, "preset": ID, "name": NAME, "values":
    [[ID, VALUE], ...]}`: a sound of a SoundFont (`.sf2`, `.sf3`) or an `.sfz`,
    played by Prismo Sampler. `preset` is `BANK:PROGRAM` in a SoundFont; in an
    `.sfz` it's the key that switches to it, or empty if there's only the one
    way to play it. `name` is what it's called. `values` are the sampler's
    parameters: what the file says of them, till they're turned.
  - `{"kind": "model", "model": "harp", "sound": NAME, "values": [[ID, VALUE],
    ...], "voice": TRACK}`: one of Prismo Instruments, by its id
    ([parameters.md](../instruments/docs/parameters.md)). `sound` is one of its
    presets in `instruments/presets` (left out: as the library has it), and
    `values` go on top. `voice` is for the vocoder: the track it speaks with,
    left out for none. A drone can have `"samples": [{"n": 1, "path": FILE,
    "note": 57.3}, ...]`: the recordings it's been given, 1 to 4, which its
    layers play as SAMPLE 1 to 4. `path` is relative to the set's folder when
    it's under it, and `note` is the note the recording sounds, cents and all.
  - `{"kind": "plugin", "path": FILE, "id": PLUGIN_ID, "name": NAME, "state":
    BASE64 or null, "values": [...]}`: a CLAP or VST3 plugin (by its file's
    extension), its state as the plugin saved it.
- A reader refuses a `version` newer than it knows.

## What version 2 adds

On the set:

- `tempo_changes` `[{beat, bpm}]`, `meters` `[{bar, num, den}]` (bars from 0),
  `markers` `[{beat, name}]`, `swing` (0..1), `count_in` (bars), `punch`,
  `snap` (beats; 0 off).
- `master`: a track of kind `master` (id 0) with its devices and automation.
- `sounds` `[{id, name, path}]`: the audio clips' files, relative to the set's
  folder when they're under it.
- `script`: the set's Wish script.
- `snapshots` `[{name, tracks: [{id, volume, pan, mute, sends: [[to, level]],
  devices: [[id, on, [values]]]}]}]`: kept mixes.
- `mappings` `[{channel, cc, track, target}]`: controller knobs learned onto
  controls.

On a track:

- `kind`: `instrument`, `audio`, `group`, `return` or `master`; `output`: the
  group it plays into (else the master); `arm`, `folded`.
- `by_hand`: what the script's loops play here has been changed by hand, so they aren't
  heard on this track (default false).
- `devices` `[{id, kind, params: [...], on, sidechain: TRACK or null, state:
  BASE64 or null, room: FILE, other: {a, params, state, room}}]`: `room` is the recording of a room `convolve`
  plays through (left out: it's a plain reverb), and `kind` names a built-in device (`eq4`, `compressor`,
  `reverb`…) or a plugin as `clap:ID@PATH`. `other` is there while
  two settings are compared: those that aren't heard, and `a` says whether they're A.
- `sends` `[{to, level, pre}]`: to a return, level in dB, before the fader or
  after.
- `automation` `[{target, points: [{beat, value}], on}]`, where `target` is
  `{"of": "volume"}`, `{"of": "pan"}`, `{"of": "send", "to": ID}`,
  `{"of": "device", "device": ID, "param": INDEX}` or
  `{"of": "instrument", "id": PARAM_ID}`; values in the control's own units.
- `mods` `[{id, name, source, routes: [{target, depth}], on}]`: modulators.
  `source` is `{"is": "lfo", wave, beats, phase}` (`sine`, `triangle`, `saw`,
  `square`, `random`), `{"is": "envelope", attack, decay, sustain, release}`
  (seconds), `{"is": "follower", track, attack, release, gain}`,
  `{"is": "steps", beats, values}` or `{"is": "wish", text, beats, table}`.
  `depth` is a share of the control's range, -1..1.

On a clip:

- `audio` `{sound, offset (seconds into the sound), gain (dB), fade_in,
  fade_out (beats), reverse, warp (the sound's own BPM, or null), transpose}`.
- `color`, `mute`; `takes` `[{name, notes, audio}]` recorded round the loop;
  `script`: Wish that writes its notes.
- `from_wish`: what a loop of the script's played, until it was changed by hand. It goes
  when the track's given back to the script (default false).

On a note: `chance` (0..1, default 1) and `flam` (default false).

## What version 3 changed

The DAW's own sounds were made as loud as each other. A Prism `patch` in a
version 3 set is turned up or down by `LEVEL` in `daw/src/sounds.rs`, unless
`values` has an `out_gain`; in an older set it's as loud as it was.

## What came before

After the song, a file can have its `"history"`: its saves, and what there is to undo and redo. It's optional, and a
program that doesn't know of it can leave it out. One that changes the song should write it back just as it was: the DAW
sees that the song isn't the last save, and makes that a step to undo.

```json
  "history": {
    "saved": "eJy9Wl1v2zYU...",
    "versions": [
      {"when":1798770000,"name":"Before the drop","patch":{"in":{"tempo":{"is":112.0}}}},
      {"by":"agent","when":1798773600,"patch":null}
    ],
    "undo": [
      {"did":"Change the tempo","to":"","patch":{"in":{"tempo":{"is":112.0}}}}
    ]
  }
```

- `saved` is the song as it was last saved, whole: its JSON, compressed with zlib, in base64. Nothing else here depends
  on the song above, so that can be changed by hand, or merged, and what came before can still be read.
- `versions` are its saves, the oldest first, with `when` each was (seconds since 1970), its `name` if it has one, and
  `"by": "agent"` if an agent saved it. The last is `saved`. Each `patch` makes that version out of the one after it.
- `undo` and `redo` are steps, the next one last. `did` is what it did, and `to` what to. The last one's `patch` makes
  the song on its other side out of `saved`, and each of the others out of the one after it.
- Each version and each step is a line of its own.
- It's the last thing in the file, and begins with a line that's `  "history": {` and nothing else. No other line can be
  that, so a program with little memory can stop reading there, put a `}` in place of the comma before it, and have the
  song. To write it back, it can copy the rest of the file as it is. The handheld app does both.
- There can be any number of them, and with a plugin whose state is big they can come to hundreds of megabytes. They're
  let go of only when whoever's song it is says so (Compress, in History).

A patch is one of these:

| | |
|---|---|
| `null` | it's the same |
| `{"is": VALUE}` | this, in its place |
| `{"in": {KEY: PATCH, ...}, "out": [KEY, ...]}` | for an object: what changes in it or is new, and what goes |
| `{"of": {ID: PATCH, ...}, "ids": [ID, ...]}` | for a list of things that have an `id`: what changes in them or is new, and which there are, in order (left out: as it was) |
| `{"cut": [[AT, COUNT, PUT], ...]}` | for any other list, or long text: from there, so many go, and these are put there. Each `AT` is where it was before any of them, in bytes for text (UTF-8) |
