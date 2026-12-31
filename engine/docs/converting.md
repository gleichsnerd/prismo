# Converting other synths' presets

Three programs in [`tools/`](../tools) turn presets you own into Prism patches,
and a fourth measures how close they came. They run on your own computer.
No preset, table or sample is shipped here, and what they write is yours and
stays on your devices.

```sh
make                       # the engine: patches are played to even out their levels
pip install numpy zstandard soundfile
python3 tools/serum_convert.py ~/presets/*.SerumPreset --out ~/prism --serum "~/Documents/Xfer/Serum 2 Presets"
python3 tools/iona_convert.py ~/iona/*.xpl --out ~/prism-iona
python3 tools/riser_convert.py ~/riser/*.tfx --out ~/prism-risers
```

`soundfile` is only for recordings that aren't WAVs. The patches are in the
[patch format](../../docs/patch-format.md); `Synth.load_patch` plays them with all they use.
For a Pocketry app, copy the folder into its user folder, under `presets/prism/`.

## Converting Serum 2 presets

`tools/serum_convert.py` (the work is in `tools/serum/`) reads
`.SerumPreset` files (a JSON header, then the whole state as zstd-packed
CBOR: `pip install zstandard`) and writes Prism patches with all of it:
the three oscillators (wavetables, samples, multisamples from their
embedded SFZ, granular and spectral) with their pitch, unison, warps
(from the other oscillators, the sub or the noise, which drive a warp
even when silent), key zones and routing; sub and noise
(sampled ones too); both filters (key tracking included); the four
envelopes with hold and curves; ten LFOs (drawn shapes kept as drawn);
eight macros (named, in "macro_names"); all 64 routes with their aux
sources; and the effects rack, in order: Serum's FX buses on Prism's
buses (sent what the sources and filters send them, at the bus's volume;
a bus nothing sends to stays quiet, as it does in Serum), and the band
splitter's modules on the LOW, MID and HIGH bands.
Then it evens out how loud each plays by its LEVEL. What a preset plays
comes from the preset when it embeds it, else from your Serum 2 folder
(`--serum`: tables, noises, samples and impulse responses, by path, then
by name), else another preset of the batch, else (a table) a stand-in
drawn from its name; all of it is copied beside the presets ("tables",
"samples", "irs"), where the patch looks for it. What doesn't come across
(effects past twelve or of kinds Prism lacks, warps of kinds it lacks,
routes from sources it lacks or to controls it hasn't; a route into a
macro becomes routes to what that macro moves) is listed in the preset's "converted_from" notes and
printed as it goes. Like renders, conversions are yours and stay on
your devices.

## Converting theRiser presets

`tools/riser_convert.py` reads theRiser's
`.tfx` files (its 130 controls as 0..1 doubles, named as the plugin names
them) and writes Prism patches that build the riser the same way: RISE
carries every control from its BEGIN to its CLOSE over RISE SYNC bars
(`--bars`, two by default, as theRiser rises at 120 BPM), each route's CURVE
fitted to the control's own and to how its knob reads (levels are
12 + 40 log10(x) dB, frequencies even in octaves); the sweep is oscillator A
with KEYTRACK off, gliding in Hz, its mode a saw or square with SYNC, XMOD,
PWM or MULTI; the chord is B, STACKed into its chord type and gliding with
the sweep when it copies it; noise and sweep run through F1 when their
filter switches are on, the chord through its BRIGHTNESS on F2; distortion,
reverb, delay, the pumper and the master low cut follow; ENV 2 lets the
riser die away after the rise and FALL drops filter and pitch once the key
is let go. Against theRiser's own renders the seven factory sweeps score
6.6-10.7 on `serum_compare`'s scale (they were 21-30).

## Measuring a conversion

`tools/serum_compare.py --serum <renders>
--prism <converted>` plays each converted preset through Prism with the
same notes as a reference render of the Serum original (`<name>.wav`,
48 kHz) and lists them worst first: level, brightness (spectral centroid,
in octaves), third-octave spectrum and loudness-over-time differences
with levels evened, attack and tail times, noisiness, how alike the
notes are, and stereo width, with what to listen for. Needs numpy.
`--dry` plays Prism with its effects off, and `--core` also bypasses its
filters and routes. Use those for references from a Serum that plays less:
a headless Serum 2 demo (as loaded by pedalboard) applies only its
oscillators and amp envelope, so its renders check those and nothing else.
That is how Serum's decay and release curves were measured: they fall as
(1 - t)^p, cubic at the default, and the converter now fits Prism's curves
to them.

For full references (filters, routes and effects included), render inside a DAW
with Serum's window open: `tools/reaper/serum_reference.lua` sets REAPER up for
that and renders each preset you load in Serum's browser, with the same notes
`serum_compare` plays.

## Converting AIR Iona presets

`tools/iona_convert.py` reads Iona's
`.xpl` files (XML around JUCE-base64 state: the plugin's 484 controls as
0..1 floats) and writes Prism patches: saw and pulse on oscillators A and
B (pulse width by hand, LFO or envelope as B's position past the square),
sub and noise, a ladder filter with its envelope, LFO and keyboard
amounts, MONO or LEGATO play with glide, and lo-fi, delay, reverb and EQ
in the rack. Iona's arpeggiator goes in as the preset's "player"; Pocketry
starts it when the preset loads. Not carried: the step
sequence, the LFO-triggered envelope, the mod wheel's vibrato.
