# Prismo in your hands

Prismo for handhelds: a tracker's grid under your thumbs, four dials under the sticks, and Prismo's synth, drums,
recordings and mixer behind them. It opens and saves the DAW's `.prismo` sets. Played on a TrimUI Brick Pro.

```sh
cd pocket
make run        # in a window on this computer
make test
make package    # build/dist/prismo-linux-aarch64.zip
make brick      # the same, then onto your Brick
```

It needs Python 3 with pygame (`PYTHON=` says which); `make test` needs numpy too, and `make package` ziglang.

`make brick` builds the package and puts it on a Brick running KNULLI, over Wi-Fi. It needs
[uv](https://docs.astral.sh/uv/), which brings the Python, pygame and ziglang. Close Prismo on the Brick first. If
`KNULLI.local` isn't found, give the address: `make brick BRICK=root@192.168.1.20`. By hand, unzip the package in the
firmware's ports folder. Either way, your sounds and songs there stay.

## What it's built from

- **The engines** are [engine/](../engine), [kit/](../kit), [sampler/](../sampler) and [instruments/](../instruments), as they are in this
  checkout. A track can play any of the instruments but the vocoder. A drone takes up to four recordings of yours, from
  "Recordings in the drone" in the menu.
- **The recordings** are the DAW's own file, and the synth sounds are the DAW's too: `make sounds` brings them across
  after a change to `daw/src/sounds.rs`, `daw/src/models.rs` or `instruments/presets/`, and a test fails until it's done.
- **The mixer's effects** are the engine's own delay, hall, glue and limiter (`app/effects.py`), so a song sounds the
  same here and in the DAW. A track on a SoundFont or an `.sfz` plays here with the file beside the song, and
  goes back with it. Both read those files with the sampler's own reader (`../sampler/fonts`), so vibrato, wheels and
  pedals are the same too; a MIDI keyboard plugged into the Brick moves them.
- **Wavetables** of your own (`app/tables.py`) come with a set from the DAW and go back with it, up to three in a
  sound. "Wavetables" in the menu puts a file on wave A, B or C: a WAV with its waves end to end, 2048 samples each
  unless it says otherwise, as Serum and others make them. As in the DAW, a table has at most 32 waves of 512 points.
  Waves B and C have a page each on Sound, beside Wave, when they can be heard.
- **Tables they morph to, LFOs drawn by hand and recordings** its waves play, or are made from as grains or a held tone,
  come with a synth sound from the DAW, play, and go back with it. A recording is held in memory, up to a minute of it.
- **The Grid and Notes** stay on the part being worked on while a song plays. "Grid and Notes follow the music" in the
  menu has them go along with it instead, but for a few seconds after a button, or while something's marked or held.
- **Early features and testing** (`app/flags.py`, in the menu's Prismo tab) has what's off until you switch it on: Akai
  plugins, the test song, the log and the processor figure. A song that has an Akai plugin plays it either way. To release
  one for everyone, or put another there, change the list in `app/flags.py`.
- **The test song** (`app/check.py`; switch it on first) plays a part for each of the synth's dearer tricks, then all of them,
  and then a recording as each kind of wave. It takes a minute and a half, and writes what each took to a file in
  `user/tests`: processor, late sound, frames, memory. START stops it. It's never saved, and the
  song you had open comes back when it ends. `user/perf.csv` has the same for ordinary playing,
  a line a second, while Keep a log is on.
- **The opening** (`app/splash.py`) is the logo on a board of dots, three seconds of it, up before
  anything else is loaded and staying until it all is. Any button skips it. `user/prismo.log` says how long each took.
  `make splash` draws its dots from `../brand/make_brand.py`, for the DAW's opening too, and a test fails until it's done.
- **What the buttons do** is along the bottom of every page, with the buttons drawn (`app/caps.py`). A hint is a line of
  text such as `"A put   hold A ^v move"`, and a test fails if one's too long for the screen.
- **MENU** has four tabs, Track, Song, Files and Prismo, and L1 and R1 go between them. B or MENU goes
  back from any list. X in "Open a song" deletes one, once you've said so.
- **What you hear** is turned up on its way out (`app/heard.py`). WAVs, songs and sets are as they're mixed.
- **[Pocketry](https://github.com/gleichsnerd/pocketry)** gives it the screens, buttons, sequencer and sound card. It's
  fetched into `build/` at the version in `pocketry.ref`.

The top-level `make` and `make test` leave this folder out, as it needs pygame and fetches Pocketry; `make pocket` builds it.

## Finding your way round the code

Every file in `app/` begins with a few lines on what it's for.

| Where | What |
|---|---|
| `main.py` | starting it |
| `desk.py` | `Desk`: the song that's open, where you are in it, and everything that can be done to it. `steps.py`, `sounds.py` and `dials.py` are parts of the same class, for notes, sounds and what the sticks turn |
| `band.py` | a track of the song, and the names of the pages |
| `pages.py`, `buttons.py`, `menu.py` | what's on the screen, what each button does there, and MENU |
| `caps.py`, `pictures.py`, `splash.py` | drawing: the buttons in the hints, the Studio's pictures, the opening |
| `studio.py`, `player.py`, `live.py` | the Studio's dials, what plays by itself, and playing a song live |
| `models.py`, `kits.py`, `tapes.py`, `tables.py`, `akai.py`, `waves.py` | the kinds of sound a track can have, and the engine they're drawn and measured with |
| `effects.py`, `heard.py`, `freeze.py` | the mixer's effects, how loud it all comes out, and tracks made beforehand |
| `set_reader.py`, `set_writer.py`, `prismo_set.py` | opening a `.prismo` set, making one, and what the two agree on |
| `past.py` | reading a set without its versions and history, which are for the DAW, and putting them back when it's made a set again; and clearing out the copies no song needs |
| `flags.py`, `check.py`, `starter.py` | what's off until it's switched on, the test song, and the song it comes with |

Its tests are in `tests/`, a file for each subject. `playing.py` is what they begin from: the app with a song open, and
the buttons to press.

A screen is drawn from the desk again whenever something it watches changes, so a button changes the desk and nothing else.
Changes to the song go through `song_edit`, `edit_steps` or `change`, which is what makes them one step to undo.

## Moving up to a newer Pocketry

1. Read "Moving up" in Pocketry's `CHANGELOG.md`.
2. Put the new version in `pocketry.ref`, such as `v0.28.0`. A tag that isn't the version Pocketry says it is gets
   refused.
3. `make test`

To try changes to Pocketry before they have a version, commit them in your checkout and point at it:
`make test POCKETRY=/path/to/pocketry`.

## License

GPL-3.0-or-later, as the rest of Prismo.
