# Prismo's plugin for Claude Code

It gives Claude three things at once:

- **The song that's open in Prismo**, to read, change, play, hear and save, by Prismo's MCP server.
- **`/prismo:song`** ([skill](skills/song/SKILL.md)): writes a song in Wish, or changes one that's there.
- **`/prismo:sound`** ([skill](skills/sound/SKILL.md)): makes a synth sound from what you say it's like.

You don't have to type those two: asking for a song or a sound is enough.

## Installing it

```sh
claude plugin marketplace add gleichsnerd/prismo --sparse .claude-plugin claude
claude plugin install prismo@prismo
```

Open Prismo once, so that the plugin knows where it is. To let Claude use the song you have open, switch on **Let
agents use Prismo** in Setup. Then start `claude`. [Prismo for agents](../daw/docs/agents.md) says what it can do, and
what's left to you.

`claude plugin marketplace update prismo && claude plugin update prismo@prismo` brings a newer one.

It's for macOS and Linux. On Windows, connect Prismo [without the plugin](../daw/docs/agents.md#without-the-plugin).

## If Claude can't find Prismo

[bin/prismo](bin/prismo) looks for the Prismo that's open, then the one that was opened last, then in Applications, `~/.local/bin` and your `PATH`.
To say which it is, set `PRISMO` to the whole path of the program before you start `claude`.

## If nothing happens in the window

Type `/mcp` in Claude Code. `plugin:prismo:prismo` should be connected.

- If it failed or isn't there, open Prismo, then start `claude` again.
- If it's connected, ask Claude to "read the song that's open in Prismo". It says so if the switch in Setup is off.

## Changing it

To try a change, `claude --plugin-dir claude` from the top of the repository, and `claude plugin validate claude`.

`wish.md`, `sounds.md` and `controls.md` in the skills are written by the programs themselves. After a change to Wish, or
to what sounds, effects or controls there are, `make skills` at the top writes them again, and tests fail until it's
done. The examples are run by those tests as well.

The skills work by themselves too, in whatever takes [Agent Skills](https://agentskills.io): copy their folders. They
need `prismo` on the `PATH` then.
