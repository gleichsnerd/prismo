# What a song sounds like, in words

`prismo --report` plays a song to nobody and writes down what it heard. It's for whoever can't listen: a script, an
AI that's helping with a song, or you, when you've stopped being able to hear what's wrong. No window opens.

```sh
prismo --report my.prismo                                  # the whole song
prismo --report my.prismo --bars 9-16                      # some of it
prismo --report my.prismo --against older.prismo           # only what's different from how it was
prismo --report my.prismo --picture my.png                 # and a picture of it
prismo --report my.prismo --picture bass.png --track Bass  # or of one track
prismo --report my.prismo --json                           # as data
```

It reads a `.wish` script too, written out over 32 beats (or `--beats`).

## What it says

- **The song:** how long it is, its tempo, time signature and key, how loud it is and its highest peak.
- **Its parts:** from one marker to the next, or every eight bars if there are none. Which tracks can be heard in each,
  its chords, and how loud it is.
- **Its tracks, each by itself:** the sound and the effects, how loud it is after its fader, how far that is from where
  Balance would put it, where most of it is from low to high, and the bars it can be heard in.
- **Worth a listen:** what might be wrong, with the bars and the tracks.
- **Missing:** recordings and plugins that couldn't be loaded, since they aren't in any of the rest.

## Worth a listen

These are for your ears to settle. A number can say that two tracks are in the same place, and not whether you meant
them to be.

| What | When it's said |
|---|---|
| Too loud | the song goes over what a file can hold |
| A recording cut off | at least four samples in a row are at its very top, more than once a second |
| Clicks | a track jumps where no note begins, ten times as sharply as it does just before and after (drums aside) |
| Two tracks in one place | both are within 6 dB of their strongest, and of each other, in the same third of an octave, for half the time they're there together, two bars or more. The six longest are listed |
| Mostly low | 9 dB more under 120 Hz than from there to 5 kHz, for two bars or more |
| Harsh | more from 2.5 to 6.5 kHz than from 200 Hz to 2 kHz, for two bars or more |
| Lost in mono | more than 6 dB quieter with both sides put together, for two bars or more |
| No punch | in a part with drums, peaks less than 7 dB over its loudness |

## The picture

Time goes from left to right, and low to high goes up the side. It's brighter where there's more, down to 60 dB under
the most there is. The parts' names are along the top and the bars along the bottom, and under them is how loud it is
over the last three seconds.

## What's different

`--against` leaves out what's too small to hear: loudness that changes by less than 0.5 dB, and a part of the range from
low to high that changes by less than 1.5 dB beyond how much louder or quieter the whole track got. Tracks are matched
up even if they've been given another name.

## What it can't tell

- A track in a group is heard with the group's fader, and without the group's effects or anything that moves that fader.
  The whole song has them all.
- The key and the chords are from the notes that are written. In recordings it doesn't know them.
- It can't say whether it's any good.
