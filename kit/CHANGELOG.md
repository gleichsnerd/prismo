# Changelog

## Unreleased

- Kicks and toms no longer click. What strikes them was a bare burst of noise; now it's a thud that gets
  harder as Snap goes up, and the drum takes two thousandths of a second to start.
- `prismo_kit_locate` holds a beat past a thousand million to that, instead of overflowing.
- Sample rates up to 4 MHz (was 1 MHz): plugin hosts and validators ask for odd ones.
- The public symbols are exported only from shared builds (`PRISMO_KIT_SHARED`).

## 0.1.0

First release: Prismo Kit, the drum machine engine beside Prismo Engine and
Prismo Sampler.

- Sixteen pads, each a synthesized drum (kick, snare, clap, hat, tom, rim,
  cymbal, cowbell, shaker) or sample layers by velocity with round robin
  takes, played by Prismo Sampler. A ready kit out of the box.
- A strip on every pad: tune, decay, tone, snap, filter, drive, level, pan,
  two sends, velocity to level, mute and solo; choke groups across pads;
  one-shot or gate; up to eight voices a pad.
- A step sequencer: sixteen patterns of up to 64 steps, each step with
  velocity, chance, flam, ratchet and nudge; swing; 2, 3, 4, 6 or 8 steps a
  beat; patterns queued to switch at the end of a bar; hits placed to the
  frame, the same at any block size.
- Outputs: the main mix, two sends, and a stem for every pad.
