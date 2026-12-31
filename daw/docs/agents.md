# Prismo for agents

`prismo --headless` keeps a song open with no window, for an agent, or any other program, to work on.

```sh
prismo --headless my.prismo            # through the speakers, if there are any
prismo --headless my.prismo --silent   # it plays, and nobody hears it
prismo --headless                      # an empty song
```

Each request is a line of JSON on its standard input, and each is answered with a line on its standard output.
It ends when it's told to quit, or when its input is closed.

```json
{"id": 1, "do": "wish", "wish": "host.track('Bass').volume = -9"}
{"id": 1, "ok": true, "changed": ["Bass: volume -9 dB, from -6 dB"], "playing": false, "bar": 1, "beat": 0.0}
```

## What can be asked

| `do` | with | |
|---|---|---|
| `song` | | what's in the song: its tempo, key and parts, each track with its effects and clips, and its script |
| `code` | | the song as the Wish that would make it, with every note and setting |
| `report` | `bars`: `"9-16"`, or none for it all | what it sounds like ([what that says](report.md)), as `words` and as data |
| `check` | `wish` | tries some Wish on a copy: what it'd say and change, and four bars of its loops |
| `wish` | `wish` | runs some Wish ([what you can write](../../wish/docs/reference.md)) |
| `commands` | `find`: some words, or none for them all | the names of what can be done from Find |
| `command` | `name`, and `track` if it's about one | does one of those |
| `play`, `stop` | | |
| `go_to` | `bar`, from 1 | |
| `undo`, `redo` | | one step |
| `stop_loops` | | stops the loops that your scripts have going |
| `save` | `to`: a file that isn't there yet | writes the song to a new file |
| `quit` | | |

## What's answered

- `ok`: whether it was done. **If it wasn't, the song's as it was**: a script that goes wrong on its last line, or that
  names a track that isn't there, changes nothing.
- `wrong`: `what` went wrong and what to `try`, and in a script the `line` and the `loop`.
- `changed`: what's different in the song, a line for each thing.
- `said`: what a script printed, what a command had to say, and what your loops have said since the last answer.
- `answer`: what was asked to be told, for `song`, `code`, `report`, `commands` and `save`.
- `loops`: those of yours that are going.
- `playing`, `bar` and `beat`: what the song's doing now.
- `id`: whatever the request had, if it had one.

All that a request does is one step for `undo`. A script's changes are made once it's finished, in the order they're
written, so it reads back its own changes and not what a `host.command` in it does. Names from one script (`eq = …`) are
there in the next. Your scripts are kept apart from the song's own: neither can see or stop the other's loops.

## What an agent may do

Anything that Undo can take back, and playing, stopping and reporting. It needs no permission for those.

These are left to whoever's song it is:

- saving, except to a new file with no window open. Nothing writes over a file that's there;
- opening, starting and closing songs, and an undo that'd bring another one back;
- exporting, and what else writes files (freezing a track, taking a recording apart);
- recording. While something's being recorded, nothing can be changed or played;
- Setup, and how Prismo looks;
- whatever opens a window to choose a file, or waits for somebody to go on with it;
- running the song's own script, which may do more. Send its code as a request, and it's held to these;
- what's been copied, for pasting;
- plugins that aren't in the computer's folders for plugins, unless the song has them. (Nobody's scripts can load
  those.)

The same goes for `host.command` in a script, and in a loop however much later it comes round. In what's refused,
`try` says why. Scripts that people run themselves, in the Wish tab, aren't limited.
