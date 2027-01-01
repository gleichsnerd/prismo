---
name: sound
description: Make or change a synth sound in Prismo from a description, such as "a warm pad that breathes" or "a nastier bass". Use for sound design, patches and presets in Prismo or Wish.
---

# A sound from a description

- [sounds.md](sounds.md): the sounds there are, and the effects with their knobs.
- [controls.md](controls.md): every control of the synth, how far it goes and where it starts. **Take names from there,
  and don't guess one.**
- [examples/](examples): sounds that work, from descriptions.

## Where

**In the window they have open, unless they asked for a file.** Use Prismo's MCP tools (`read_song`, `run_wish`,
`report`). With the plugin their whole names begin `mcp__plugin_prismo_prismo__`, and they may have to be looked up with
your tool search first. `run_wish` puts the sound on a track of the song that's open, and `report` has `picture`, `track`
and `against`. Add a track for trying things on, and don't change one that's theirs unless that's what they asked.

If a tool says Prismo isn't open or doesn't let agents in, tell them what it says to do. If there are no such tools, say
that the connection didn't start, and that `/mcp` shows why. Don't make a file instead without asking.

## How

1. **Pick out what matters** in what was said: which kind (bass, pad, bell), how it begins and ends, bright or dark,
   still or moving, clean or rough, near or far.
2. **Start from the nearest sound there is** and not from nothing. If it says a real instrument (a harp, a piano, a
   horn), look under Real, Strings, Wind and Struck first: those are models and recordings, and nothing here will make a
   better one. Only what's marked * in sounds.md can go to `patch.load`. The rest go to `host.add` by name, and are
   changed with effects.
3. **See how it's set** with the loop below, then change what the description asks for: a few things at first, and more if it
   needs them.
4. **Try it low and high**, on its own, and report on each by itself. A report and a picture of each change say whether it did what you meant.
5. **Offer it** with what you changed and why, in their words. You haven't heard it, so ask how it is, and expect to go
   round again. Two that differ in one clear way are easier to choose from than one.

```lua
local p = patch.load("Pad · Warm pad")
p.f1_cutoff = 900
p.env_attack = 900

local try = host.add("Try", p)
try.volume = -8
try:clip(0, 8, {{"c2", 0, 5}})
try:clip(8, 8, {{"c5", 0, 5}})
```

In the window, run that with `run_wish` and read `report` for its track. For a file it's these, which never touch the
window:

```sh
prismo --report try.wish --bars 1-2                    # the low note
prismo --report try.wish --bars 3-4 --picture high.png # the high one
prismo --report try.wish --against before.wish         # what a change did
prismo --wish try.wish try.wav                         # for them to hear
prismo --wish try.wish try.prismo                      # and to open in Prismo
```

This prints what a sound sets. What it leaves alone isn't listed, and a choice is the number of its place in the list in
controls.md, from 0.

```lua
local p = patch.load("Bass · Round bass")
for name, value in pairs(p:values()) do print(name, value) end
```

`track:set("f1_cutoff", 900)` turns one control of whatever a track plays. `p = patch.load(…)` can be read as well,
which a track's sound can't.

What to look for: the low note and the high one are within 12 dB of each other, its peak is under 0 dB, it ends when it should (a tail in the picture
that never fades is a `env_release` or an echo that's too long), and the low note isn't mud or the high one a whistle.

## What the main controls do

A sound is made in this order: oscillators, filters, how loud it is over time, then effects.

- **Oscillators A, B, C**, a `sub` and `noise`. `a_level` and the like mix them; B, C, the sub and noise start at 0.
  `a_position` goes through a wavetable, which changes the tone more than anything. `a_unison` is how many copies play,
  and `a_detune` how far apart they are.
- **Filters F1 and F2.** `f1_type` is what's let through, `f1_cutoff` is where in Hz, and `f1_reso` is a peak there.
  PEAK does nothing until `f1_var` is over a half. `f1_key` makes higher notes brighter, so that a sound works up and down the keyboard.
- **The volume's shape**: `env_attack`, `env_decay`, `env_sustain`, `env_release`, in ms (sustain from 0 to 1).
- **What moves**: 64 places to join a source to what it moves.

  ```lua
  local p = patch.load("Bass · Round bass")
  p.mod[9].source = "ENV 2"         -- a filter that shuts after each note begins
  p.mod[9].dest = "F1 CUTOFF"
  p.mod[9].amount = 0.4
  p.env2_decay = 300
  p.env2_sustain = 0
  ```

  `p.mod[9].amount` and `p.mod9_amount` are the same thing, and so are `p.lfo[3].rate` and `p.lfo3_rate`. An amount of
  1 is a long way: to PITCH it's 48 semitones, so an octave is 0.25.
  A ready-made sound may be using the first few. Look at `p.mod[1].source` and on for one that's `0`, which is OFF.
- **Effects**: put them on the track, with `track:device("reverb")`, where they have knobs with real names. The synth has
  a rack of its own (`fx1_type` and on), whose knobs are only letters.

## From their words

| They say | Try |
|---|---|
| warm, soft, dark, mellow | `f1_cutoff` down to 400 to 1200; `f1_type` LOW 12; less `f1_reso` |
| bright, crisp, airy, open | `f1_cutoff` up; an `eq4` with a high shelf up 3 dB; a little `noise_level` |
| fat, thick, big, wide | `a_unison` 5 to 7 with `a_detune` 12 to 25; `sub_level` 0.3; `b_level` with `b_fine` 8 |
| thin, small, distant | HIGH 12 on `f2_type` at 300 Hz or more; more `reverb`, lower `volume` |
| plucky, snappy, short | `env_attack` 1; `env_sustain` 0; `env_decay` 150 to 400; ENV 2 to F1 CUTOFF |
| slow, swelling, breathing | `env_attack` 600 or more; `env_release` 1500; a slow LFO to F1 CUTOFF |
| dirty, gritty, nasty, angry | `f1_drive` 0.4; `a_warp`; `distortion` on the track, with its mix under half |
| growling, talking | FORMANT or BAND on `f1_type` with an LFO or ENV 2 moving the cutoff; `a_warp_mode` SELF FM |
| glassy, metallic, bell | `a_warp_mode` FM or RING; `env_sustain` 0 with `env_decay` over 1500; or the Struck sounds |
| hollow, woody | SQUARE on `sub_shape`; NOTCH; the clarinet end of a wavetable, by `a_position` |
| wobbling | LFO 1 to F1 CUTOFF, `lfo1_sync` 1/8, amount 0.4 or more |
| alive, moving, drifting | `drift` 5 to 10; a slow LFO to A POSITION, amount 0.1 to 0.2 |
| old, worn, lo-fi, tape | `drift` 12; a slow LFO to PITCH, amount under 0.02; `tape`; HIGH 12 and LOW 12 together |
| lonely, in a big room | `hall` with its mix 0.3 to 0.5; one voice, `a_unison` 1 |
| gliding, sliding | `play_mode` LEGATO; `glide` 80 to 200 |
| opening, rising, dawning | `f1_cutoff` low, and ENV 2 to F1 CUTOFF with `env2_attack` 3000 and `env2_sustain` 1 |
| radio, telephone, far-off | an `eq4` that lets through 400 to 3400 Hz only; a little `distortion`; `noise_level` 0.05 |
| buzzing, insect | an LFO of 20 Hz or more to AMP, amount 0.3; PEAK at 2000 Hz |
| gentler, less harsh | an `eq4` down 3 dB at 3000 Hz; less `f1_reso`; lower `f1_cutoff` |

Change one thing at a time when you don't know which it is. The ends of a range are seldom what's wanted: most of what
sounds good is within a third of where the sound began.
