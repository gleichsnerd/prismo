# Skills for Claude

Two folders that teach Claude to make music with Prismo. They work in Claude Code, and anywhere else that takes
[Agent Skills](https://agentskills.io).

| | |
|---|---|
| [prismo-song](prismo-song/SKILL.md) | writes a song in Wish, or changes one there already |
| [prismo-sound](prismo-sound/SKILL.md) | makes a synth sound from what you say it's like |

Copy both to where Claude Code looks, from this repository's folder:

```sh
mkdir -p ~/.claude/skills && cp -r skills/prismo-* ~/.claude/skills/
```

Then ask for a song or a sound. Claude needs the `prismo` program too: built from source it's
`daw/target/release/prismo`, and in the Mac app it's `Prismo.app/Contents/MacOS/prismo`. It's better still with Prismo
connected, so that Claude works on the song you have open: see [Prismo for agents](../daw/docs/agents.md).

`wish.md`, `sounds.md` and `controls.md` in them are written by the programs themselves. After a change to Wish, or to
what sounds, effects or controls there are, `make skills` here at the top writes them again, and tests fail until it's
done. The examples are run by those tests as well.
