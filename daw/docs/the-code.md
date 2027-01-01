# Finding your way round the code

Every file begins with a few lines on what it's for. This is the map: where things are, how a click becomes a change,
and what to do to add something.

## The song

A song is a `Set` (`src/model/`, a file for each kind of thing in it): tracks, clips, notes, effects. It's plain data. Nothing in it knows about sound cards
or windows, so it can be saved, undone, compared and tested by itself.

- `edit/` has the edits as plain functions on a `Set`: split, join, quantize, slice. There's a file for clips, one for
  notes, one for tracks and so on.
- `bring.rs` puts another song's tracks in this one, with all that goes along with them.
- `mend.rs` makes sure of a song as it's opened and saved: no number in it is one that can't be.
- `model/past.rs` keeps a song's versions and undo steps in its file, as `model/patch.rs` has what's different between
  them, and `model/history.rs` is Undo.
- `load.rs` opens a song, or runs a script that makes one, for whatever has no window.
- `script.rs` does what a Wish script asks for to a `Set`, and writes a song as Wish for the Code view.
  `script/routing.rs` has the groups, sends, lines and motion, and `script/song.rs` the tempo, time signatures, swing
  and tuning. What the language itself has is in
  `../wish` (`src/prelude.lua`, and `src/reference.rs` for its reference).
- `time.rs` turns beats into seconds, through the song's changes of speed.
- `patterns.rs`, `chords.rs` and `drums.rs` know about music; `library.rs`, `real.rs`, `models.rs` (Prismo Instruments) and `sounds.rs` about sounds.

## The sound

`Player` in `audio/` runs on the audio thread: `player/` plays the song a block at a time, `track.rs` one track's part
of it, and `card.rs` is the sound card. It has its own copy of the song and is sent a new one whenever the song
changes. **Nothing on that thread may allocate, free, lock or wait.** Whatever takes thought is worked out beforehand:

- `plan.rs` works out the order the tracks are played in and what's sent where.
- `fonts.rs` makes sampler instruments of SoundFonts and .sfz files, which `../sampler/fonts` reads for it, and
  `ui/fonts.rs` lists them in Browse and reads them in the background.
- `pool.rs` reads sound files, and `stretch.rs` fits them to the song's speed.
- `rooms.rs` makes recordings of rooms ready for Convolution, and `ui/room.rs` has them chosen and shows them.
- `alike.rs` listens to sound files to tell which sound like one another, and `ui/alike.rs` lists them in Browse and
  puts one in another's place.
- `instrument.rs` runs a track's sound, and `devices.rs` its effects. The effects written for the DAW itself (the looper,
  the amp, pitch correction) are in `effects/`. Both call the C engines through `ffi.rs`, or a
  plugin through `clap_host.rs`, `vst3_host.rs` or `au_host.rs`.
- `audio/past.rs` remembers where the song was a moment ago, for sound that's been held back so that every track is
  heard together (`compensate` in `audio/player/mod.rs` works out how long), or that's played early or late.
- `cores.rs` shares the tracks among several cores.

`report/` says what a song sounds like, for `prismo --report` ([what it says](report.md)). `audio/bounce.rs` plays the
song once and hands on every track's sound, an `Ear` (`ear.rs`) keeps a little of each, and the rest is made from that:
what might be wrong (`faults.rs`), sentences (`words.rs`), a picture (`picture.rs`) and what's changed (`against.rs`).

What's finished with is sent back to be freed by the window's thread.

## The window

`src/ui/` is an [iced](https://iced.rs) application: `App` is everything the window knows, a `Message` is something that
happened, and the view is drawn again from `App` after each one.

| Where | What |
|---|---|
| `mod.rs` | `App` itself, and starting it |
| `message.rs` | every message there is |
| `update/` | what each message does, a file for each area |
| `top_bar.rs`, `footer.rs` | the bars along the top and the bottom |
| `arrange.rs`, `timeline/` | the track headers, and the clips beside them |
| `clips/` | the grid of clips to start as you like: filling its squares, recording into them, and going to the timeline and back |
| `mixer.rs`, `stage.rs`, `score.rs` | the other views |
| `studio/` | the Studio, a file for each of its pages; what its dials do to a sound is in `src/studio.rs` and `src/studio/` |
| `panel/` | the bottom panel, a file for each of its pages; `panel/clip/` is the clip page |
| `roll.rs`, `grid.rs`, `warp.rs` | the clip page's three editors: notes, drum squares, recordings |
| `menus.rs` | what a right-click opens |
| `guide.rs`, `help.rs`, `palette/` | the first steps, the tour, and Find |
| `places.rs` | what Find can take you to (tracks, clips, knobs, the Studio's dials, settings), going there with it lit up, and going back |
| `writing.rs` | where Wish is written: its colours, and the list of what could come next (which `wish/src/suggest.rs` works out) |
| `live.rs`, `marks.rs` | that code as it's used: looking it over for mistakes, what lights up as it plays and numbers that are turned; and how those are drawn in it |
| `tips.rs`, `say.rs` | what each control is and does, for tooltips and for screen readers |
| `keys.rs` | every shortcut |
| `splash.rs` | the opening, over the start screen; its logo is the Brick's, `pocket/app/splash.png` |
| `early.rs` | early features: what's off until it's switched on in Setup, and how to release one |

The rest are named for what they help with: `recording.rs`, `unfinished.rs` (a take's file, and getting back one that was cut off), `playing.rs`, `naming.rs`, `files.rs`.

### From a click to a change

1. A button sends a message, say `Message::Mute(track)`.
2. `area` in `update/mod.rs` says which file it belongs to: `Area::Tracks`.
3. `update/tracks.rs` begins with a list of its messages, each beside the method that does it.
4. The method changes the song inside `self.edit(…)`, which keeps the old one for Undo and sends the new one to the
   player. A drag uses `self.gesture(…)`, so that all of it is one step to undo.

### Adding a button

Add the message to `message.rs`, and the compiler asks for its area. Then the tests ask for the rest:

- what it does in a few words, in `about` in `tips.rs`;
- if it can be undone, what that step's called, in `step_name` in `said.rs`;
- if it should be found by name, a line in `palette/commands.rs`, and whether agents may use it in `limits.rs`.
  (Knobs with a menu, and lines in Setup, are places Find can go to: a new line in Setup or Song goes in the lists at
  the top of `places.rs` too.)

### Agents

`ask.rs` has what an agent can ask of a song and what it's answered ([for whoever asks](agents.md)). `ui/asked.rs` does
it, to the same `App` that a window shows: each request is all done or not at all, and is one step for Undo.
`ui/limits.rs` says which commands agents may use, and `changes.rs` what's different afterwards. `headless.rs` takes the
requests as lines of text and stands in for iced when there's no window. `mcp.rs` puts those same requests as MCP tools.
For the song in the open window, `link.rs` is the way in from another program of the same person's, and
`ui/letting.rs` is the switch, who's here, and when what they ask is done. Listening for a report has a thread that gives
way to the song (`cores::gently`). An agent's scripts have a thread
of their own (`Whose` in `script.rs`): what their loops ask for later is held to the same limits, and one that takes
long doesn't hold up the song's loops.

## The tests

| Where | What |
|---|---|
| `src/**`, in `mod tests` | each part by itself, to the exact frame where it's sound |
| `src/ui/tests/` | the window's own workings |
| `tests/ui/` | the window as it's used: clicks and drags, a file for each subject, with pictures in `target/ui/` |
| `tests/reader.rs` | that everything has a name, and that no button or shortcut does nothing |
| `tests/wander.rs` | a great many clicks at random |
| `tests/sandbox.rs` | plugins in their own process, and what happens when one crashes |
| `tests/headless.rs` | a song kept open with no window: what's asked and answered, and that nothing's left behind |
| `tests/mcp.rs` | every MCP tool, on a file and on the open song, and that nothing but MCP is said |
| `tests/damage.rs` | that a damaged project opens or is turned down, and never stops Prismo |
| `tests/backup.rs` | getting back what wasn't saved |
| `tests/big.rs` | whether a song of a hundred tracks keeps up, and with an agent listening to it; slow, so it's only run when asked for |

`make test` runs all but the last.
