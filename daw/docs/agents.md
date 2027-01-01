# Prismo for agents

Claude, or any other agent that speaks MCP, can read a song, change it, play it and hear what it sounds like.

## Connecting Claude Code

Install [Prismo's plugin](../../claude/README.md). It connects Claude to the song that's open, and teaches it to write
songs and make sounds.

1. Open Prismo. In Setup, under Agents, switch on **Let agents use Prismo**.
2. Paste the line it shows into a terminal. Once is enough:

   ```sh
   claude plugin marketplace add gleichsnerd/prismo --sparse .claude-plugin claude && claude plugin install prismo@prismo
   ```

   If you'd connected Prismo by hand before, `claude mcp remove prismo` takes that out, so that it isn't there twice.

3. Start `claude` and ask, for example, "What's in my song, and is anything too loud?".

What an agent reads of a song, such as its notes and how it sounds, goes to the company that runs the agent.

## Without the plugin

For a song in a file, for other agents, and on Windows. `prismo` here is wherever the program is: in the Mac app
it's `Prismo.app/Contents/MacOS/prismo`, and built from source it's `daw/target/release/prismo`. Give the whole path to
it.

**To the song that's open in Prismo**, with the switch in Setup on:

```sh
claude mcp add prismo -- /path/to/prismo --mcp
```

**To a song in a file**, with no window:

```sh
claude mcp add my-song -- /path/to/prismo --mcp /path/to/my.prismo --silent
```

`--silent` is for no sound from the speakers. The file's never written to: what's been done is kept with
`save`, or goes when the agent does.

Other agents want the same command, in their own settings for MCP servers.

## In the open window

- It's off until you switch it on, and stays as you left it. While it's off, nothing's listening. It's only ever for
  programs of yours on this computer: nothing's on the network.
- While an agent's connected, the bar along the bottom says so. Press it to disconnect. One that's been disconnected
  can't come back until it's started again.
- Everything it asks for is in the console, in the Wish tab, and what it's changed is in History as an agent's.
- A change waits until you've let go of what you're dragging.
- A report on a big song takes a while, since the song that's playing comes first.
- It can save, as your Save and Save as do: to the song's own file, or to a new one. Each save is a version
  in the song's file, and History says which were an agent's, so you can go back. It can't write over any other song,
  nor over its own file once nothing that was in that is left, such as after a clean slate. It's told to use a new name.
- It can read what's in the Wish tab, write there and run it, and you see it do so. Undo brings back what you'd written.
  What it runs there is held to its limits until you press Run yourself.
- It can list the song's versions, say what's different in one, and go back to it. That's a step in Undo, and the file
  stays as it is until somebody saves. Naming versions and compressing the history are yours.

## The tools

| Tool | |
|---|---|
| `read_song` | what's in the song, or as Wish with every note; some tracks or bars of it, if it's long |
| `report` | what it sounds like ([what that says](report.md)), with a picture if it's wanted, or what's different from before |
| `wish_reference`, `find_sounds`, `find_effects` | what can be written, and the names of sounds, effects and their knobs |
| `check_wish`, `run_wish` | try some Wish on a copy, or run it |
| `read_script`, `write_script`, `run_script` | what's in the Wish tab |
| `find_commands`, `do_command` | what's in Find |
| `play`, `stop`, `go_to_bar`, `stop_loops` | |
| `undo`, `redo` | one step |
| `list_versions`, `go_back_to_version` | the song's saves, what's different in one, and having the song as it was then |
| `save` | the song to its own file, or to a new one; with no window open, only to a new one |

[What an agent may do](#what-an-agent-may-do) is the same either way.

## Without MCP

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
| `song` | `tracks`: some names, and `bars`: `"9-16"`, or neither for it all | what's in the song: its tempo, key and parts, each track with its effects and clips, and its script |
| `code` | the same | the song as the Wish that would make it, with every note and setting |
| `report` | `bars`; `picture`: `true`; `track`: one to draw; `against`: `"start"` or `"last_change"` | what it sounds like ([what that says](report.md)), as `words` and as data, or what's different |
| `sounds` | `find`: some words | the names of sounds |
| `effects` | `kind`: one of them, for its knobs | the effects there are |
| `check` | `wish` | tries some Wish on a copy: what it'd say and change, and four bars of its loops |
| `wish` | `wish` | runs some Wish ([what you can write](../../wish/docs/reference.md)) |
| `script` | | what's in the Wish tab, its mistakes, and which of its loops are going |
| `write_script` | `script`: all of it, or `replace` and `with`: a piece that's there once; `run`: `true` | writes in the Wish tab, and runs it. If it can't be run, it isn't written |
| `run_script` | | runs what's in the Wish tab |
| `commands` | `find`: some words, or none for them all | the names of what can be done from Find |
| `command` | `name`, and `track` if it's about one | does one of those |
| `play`, `stop` | | |
| `go_to` | `bar`, from 1 | |
| `undo`, `redo` | | one step |
| `versions` | `version`: one's number, or none for them all | the song's saves, the latest first, or what going back to one would change |
| `go_back` | `version` | has the song as it was at that save, which is one step for `undo` |
| `stop_loops` | | stops the loops that your scripts have going |
| `save` | `to`: a file that isn't there yet | writes the song to a new file |
| `quit` | | |

## What's answered

- `ok`: whether it was done. **If it wasn't, the song's as it was**: a script that goes wrong on its last line, or that
  names a track that isn't there, changes nothing.
- `wrong`: `what` went wrong and what to `try`, and in a script the `line` and the `loop`.
- `changed`: what's different in the song, a line for each thing.
- `said`: what a script printed, what a command had to say, and what your loops have said since the last answer.
- `answer`: what was asked to be told, by all that only tell, and by `save` and `go_back`.
- `loops`: those of yours that are going.
- `playing`, `bar` and `beat`: what the song's doing now.
- `id`: whatever the request had, if it had one.

All that a request does is one step for `undo`. A script's changes are made once it's finished, in the order they're
written, so it reads back its own changes and not what a `host.command` in it does. Names from one script (`eq = …`) are
there in the next. Your scripts are kept apart from the song's own: neither can see or stop the other's loops.

## What an agent may do

Anything that Undo can take back, and playing, stopping and reporting. It needs no permission for those.

It can save the song that's open in the window too, to its own file or a new one. With no window open, it's only ever to
a new one. A script can't: saving is a request of its own.

These are left to whoever's song it is:

- opening, starting and closing songs, and an undo that'd bring another one back;
- naming the song's versions, and compressing its history;
- exporting, and what else writes files (freezing a track, taking a recording apart);
- recording. While something's being recorded, nothing can be changed or played;
- Setup, and how Prismo looks;
- whatever opens a window to choose a file, or waits for somebody to go on with it;
- what's been copied, for pasting;
- plugins that aren't in the computer's folders for plugins, unless the song has them. (Nobody's scripts can load
  those.)

The same goes for `host.command` in a script, and in a loop however much later it comes round, also when it's the song's
own script that an agent runs. In what's refused,
`try` says why. Scripts that people run themselves, in the Wish tab, aren't limited.
