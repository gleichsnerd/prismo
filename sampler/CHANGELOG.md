# Changelog

## Unreleased (0.3.0)

- `prismo_fonts.h`: SoundFonts (.sf2, .sf3) and .sfz files read for the sampler, in `fonts/`. It was the DAW's own,
  in Rust; now the DAW and the Brick app read them with the same code.
- `make sanitize` runs the tests under the address and undefined behaviour sanitizers.
- `prismo_sampler_shape_zone`: a zone can have envelopes, a filter and a wait of its own, as so much
  more or less than the instrument's. The instrument's controls still turn all of them together.
- `prismo_sampler_move_zone`: a zone can have three LFOs of its own (vibrato, tremolo, the filter's) and
  an envelope for its pitch.
- `prismo_sampler_route_zone` and `prismo_sampler_control`: what MIDI controllers, pressure, velocity and
  the key do to a zone's pitch, level, balance, filter, LFOs and times, or whether it plays at all. A zone
  can also be played by a controller, as a pedal's thump is.
- A zone changed while it sounds takes its loop up, or drops it, there and then. Turning a loop off under
  a held note used to leave a voice that never ended and put NaN into the output.
- A zone whose root, tune or key tracking isn't finite is refused.
- `prismo_sampler_share_samples`: play another sampler's samples without a copy of them.
- Loading is over twice as fast again: the band-limited copies are built a tap at a time over
  runs of frames, which compilers turn into vector instructions. The sound is the same.
- `prismo_sampler_tune`: each key's distance from equal temperament, for other tunings.
- Sample rates up to 4 MHz (was 1 MHz): plugin hosts and validators ask for odd ones.
- The public symbols are exported only from shared builds (`PRISMO_SAMPLER_SHARED`).

## 0.2.0

- `prismo_sampler_cut`: fade every voice out over 5 ms, for chokes from
  outside (Prismo Kit's pads) and stops without a click.
- `prismo_sampler_voice_zones`: which zones are sounding, for zone maps that
  light up.
- Loading is about twice as fast: building the band-limited copies shares
  one multiply between each pair of symmetric filter taps.
- A playable web demo in `web/`.

## 0.1.0

First release: Prismo Sampler, the multisampling instrument beside Prismo Engine.

- Samples in memory (mono or stereo, any rate), with band-limited copies at
  1/2 to 1/16 of their rate so pitching up doesn't alias, or read block by
  block from the host's streams.
- Zones by key and velocity, with equal-power crossfades at their edges; any
  number of layers per note.
- Round robin groups (cycle, random, random never twice), choke groups,
  one-shots, release triggers that get quieter the longer the key was held.
- Loops: forward, ping-pong, and sustain (loop while held, then play to the
  end), with a crossfade into the loop.
- Amp and filter envelopes, a filter (low pass 12 and 24, high pass, band
  pass, notch), glide, start offset by velocity, sustain pedal, pitch bend.
- Polyphony up to 256 with voice stealing that fades rather than clicks.
