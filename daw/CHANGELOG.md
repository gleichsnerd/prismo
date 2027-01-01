# Changelog

## Not released yet

- The Wish editor is live, in the Wish tab and in a clip's code:
  - Notes light up in the code as they play.
  - Drag a number from side to side to change it, and hear it as it goes if the script's running. Shift is finer,
    Escape puts it back, and Alt+Up and Alt+Down (Option on a Mac) do the same from the keys. A whole drag is one step
    in Undo. A script that adds clips, tracks or effects waits for Run, so that it doesn't add them over and over.
  - Mistakes are underlined when you pause, with what's wrong and what to try under the code. Nothing's done to the
    song to find them.
- What a Wish script's loops play is there to see in the arrangement, on the tracks it's for, with a broken edge. Where
  it's up to chance, it shows what was really played once it has been. Automation a script writes opens up under its
  track.
- Find (Cmd+K) goes to the Studio's dials as well: type "twist" and press Enter, and the Studio opens at the right page
  and wave with that dial lit up. Cmd+B goes back. In the Studio its own dials are found first.
- What a loop plays can be changed by hand. Double-click it for its notes, which go on following the script until you
  change one. From then on that track's part is a clip of yours and the script leaves the track alone, however often it's
  run, while its other tracks play on. Undo takes it back, and so does **Give it back to Wish**, above the notes and in
  the track's menu. "Turn the script into clips", in Find, does every track at once.
- A track that Wish is playing has its own colour, faded, behind it, in the arrangement and the mixer. Your own clips on
  it have a whole edge, and what the script plays has a broken one.
- Undo and Redo take the song's own loop with them while a clip's going round. It used to stay as it was last.
- `prismo --report SONG.prismo` says in words what a song sounds like, without opening a window: its tempo, key, parts,
  chords and loudness, each track by itself, and what might be worth a listen (two tracks in the same place, clipping,
  clicks, too much bass, harshness, what's lost in mono, drums with no punch), with the bars and the tracks.
  `--bars 9-16` is for some of it, and `--json` for programs.
- With `--picture OUT.png` it draws the sound as well, low to high up the side and the bars along the bottom. Add
  `--track Bass` for one track.
- With `--against OLD.prismo` it says only what's different from another version of the song, leaving out what's too
  small to hear.
- `prismo --headless SONG.prismo` keeps a song open with no window, for an agent or a script to work on: a request a
  line, and an answer a line. It can read the song, change it with Wish or anything in Find that Undo can take back,
  play it, report on it, and save it as a new file. [What can be asked](docs/agents.md). It needs no screen and no
  sound card, and a song that's open in a window as well keeps its backup.
- `prismo --mcp` lets Claude and other agents that speak MCP work on a song. With a file it's that song, with no window.
  Without one it's the song that's open: switch on **Let agents use Prismo** in Setup, and paste the line it shows into a
  terminal. It's off until you do. You see when an agent's connected and can disconnect it, all it asks for is in the
  console, and Undo takes back what it's done. [How to connect](docs/agents.md).
- Agents can save the song that's open, to its own file or a new one, and each save is a version in History. They can't
  write over another song, or over the old one after a clean slate. They can read
  the Wish tab, write there and run it, with Undo to bring back what you'd written. They can list the
  versions and go back to one, and Undo brings back what you had. They can't open, close, export, record or change
  Setup, from a script's loop either. Your own scripts can do all they could.
- A song's history is in its own file, and goes where it goes:
  - Each save is a version, and you can give it a name in History. Go back has the song as it was then, and Undo brings
    back what you had. It says which an agent saved.
  - What you've done is there too: open a song another day, and Undo and Redo go on from where they were.
  - There's no limit to either, and Prismo never lets go of any by itself. Undo used to stop at 500 steps. History says
    how much room it all takes, and Compress makes it smaller when you choose: versions with names stay, and the last 50
    steps if you like. When a history gets so big that saving slows down, Prismo says so, once.
  - Save a copy without history, in History and Setup, is for sending a song to somebody without your old drafts.
  - Only what's different is kept, so files stay about the size they were. Recordings are where they always were.
  - The versions older songs have beside them, in `<song>.versions`, go into the song at its next save. Prismo leaves
    that folder alone, and you can delete it then. An older Prismo opens a song with a history, but saves it without.
  - A song that's been changed on the handheld or by hand has that as a step to undo. The handheld reads only the song,
    so one with a long history opens there as fast as any, and it has all its history when it comes back.
- Commands in a script (`host.command`, `host.play`, `host.stop`) are done in the order they're written among its other
  changes, and not before them. All a script does at once is one step in Undo, commands too.
- Wish can change what's already in a song:
  - `track:device("eq4")` gives you the effect, to turn its knobs by the names they have here and in the units they
    show: `eq.band_1_gain = -3`. `track:devices()` has those it has already. They can be switched off, taken off, put
    in a split's part and set to listen to another track.
  - `track:clips()` and `track:find("Verse")` give you its clips. Read their notes, change them and put them back, or
    move, rename, silence or remove the clip. What else a note has (its chance, a flam, its bends) stays with it.
  - Tracks can be renamed and removed.
  - All of it's one step in Undo, in the reference, and in what's listed as you type.
- `host.clear()` in Wish empties the song for a clean slate: tracks, parts, tempo, time signatures, the Master's effects
  and the rest. One Undo brings it all back. `host.remove_marker("Drop")` takes one part's name off, and naming a part
  where there's one already renames it.
- And Wish can do more of what the mixer and the arrangement do, so agents can too:
  - Draw a line for a control to follow: `track:automate("volume", {{0, -20}, {16, -6}})`. It can be the volume, the
    pan, a send, a control of the sound or an effect's knob, in the units it shows.
  - Send to a return: `bass:send("Room", -12)`, and `{pre = true}` for whatever its own volume.
  - Add motion and say what it moves: `bass:motion("lfo", {beats = 2}):move("f1_cutoff", 0.25)`. There are LFOs,
    envelopes, followers, steps, shapes and knobs.
  - Put tracks in groups: `bass.group = "Rhythm"`.
  - Set the time signature, from any bar on: `host.time_signature("6/8", 9)`. `host.bar(9)` gives the beat that bar
    begins on.
  - Change the tempo along the song, at once or little by little: `seq.tempo(140, 32, {smooth = true})`.
  - Set the swing, `seq.swing(0.4)`, and what the song's tuned to, `host.tuning("just", "g")`. A tuning can be a list of
    your own steps too, in cents or as ratios.
  - What's there already can be read, changed and taken off, and the Code view writes it all.
- A track's volume, pan and other settings are read back as a script has just set them, and not as they were before it.
- An instrument's control goes back to where it's set when Undo takes away what moved it, or when its line's deleted. It
  used to stay where it was last moved to until the song was played again or the knob was turned.
- `track:device` used to give back the track. Several in a row still work, but `:set` or `:clip` after one has to be
  written on the track. A script that hasn't says so, and what to write.
- A script can only load plugins from the folders where plugins are kept, or ones the song has already. Before, it
  could load a file from anywhere, and a plugin is a program.
- The loudness meter read about 0.2 dB low around 1 kHz, and now gives what the standard (BS.1770) does. A song exported
  to a set loudness comes out very slightly quieter than before.
- `patch.load` takes any of the synth's sounds by its name in Prismo, such as `"Bass · Deep sub"`. It used to have only
  six. `track:set` takes a choice by its name.
- A script that's made into clips says so if its loops move controls with `t:set` or `t:ramp`, which clips can't have in
  them. A control that a new track's sound doesn't have is said too.
- The closed hat is `e1`, and the reference and the examples now say so. They had it as `f#1`, which is a tom.
- A [plugin for Claude Code](../claude/README.md) has all of it at once: the connection to the song that's open, and two
  skills, one that writes songs in Wish and one that makes sounds from a description. It finds Prismo by itself.
- The Code view writes effects with their settings, the Master's too, and says at the end what of the song it can't
  write.

## 0.4.0

- Wish scripts can't open files or run programs, so somebody else's can't harm your computer. A script that did either
  now stops, and says so.
- Find (Cmd+K) takes you to things as well as doing them. Type the name of a track, a clip, a knob, an effect or a
  setting, or "bar 9", and press Enter: the right page opens, it scrolls into sight and it's lit up for a moment. How
  each knob is set shows beside its name. For what Find does by itself, press Tab in place of Enter to be shown where
  its button is, without pressing it. Cmd+B goes back to where you were, and the places you've been are first when Find
  opens.
- Recording along with a song, there are four clicks first with the song silent (a bar of them, whatever the time
  signature), and then the song and the recording start together, at the start of the song too. It used to be a bar of
  the song, which looked as if it was recording already and the microphone heard nothing. A red line shows where it
  starts and counts down to it, and a recording that's stopped in the count, or just after it, says so.
- Prismo opens with its logo on a board of dots: light comes in, the prism splits it, and the colours leave the name
  behind. It takes three seconds and gives way to the start screen; a click or a key goes straight there, and a song
  opened from its file never waits for it. It's the one the Brick has.
- Knobs work wherever they've been scrolled to. With the effects scrolled along, or the controls scrolled down,
  dragging any knob either way took it to nothing. The same goes for whatever else is dragged in a place that scrolls.
- A plugin's own window opens when you add it, and the button for it later says Open its window. An effect plugin's
  name has room on its card.
- What you turn in a plugin's own window stays turned, and Prismo's knobs follow it, with a step in Undo. A VST3
  effect's used to be put straight back.
- Putting another sound in a plugin's place closes the window it had, which used to stay, empty.
- In the Studio, In time and Draw it no longer get squeezed away in a smaller window: below 1440 across, the ways a dial
  can move are a list.
- Wish is written in colour, in the Wish tab and in a clip's code, and what could come next is listed as you type:
  functions with what they do and an example, their options, and your own tracks, sounds, effects and controls. Up and
  Down play a sound or a note as you come to it, and Enter writes it. Ctrl+Space brings the list up anywhere.
- Cmd+Enter runs the script while you're writing in it, where it used to begin a new line.

## 0.3.0

- Easier to find your way round. In the Studio, each page says what it's for under its name, and they're in three
  lots: the sound, what's done to it, and ways to play with it. What can be pressed is brighter than what's only
  there to be read, and a small window says what's moving a dial, where it left that out.
- What goes either way from its middle (pan, a track's timing, Twist, Bias, How far) is lit from the middle, so it's
  dark while it does nothing: it used to look half turned up. Dials with only a few places show them.
- Open in Studio is beside a sound's name, the zoom buttons say Zoom, and the mixer's strips line up whatever their
  sounds are called.
- Four things that work but haven't been tried enough are early features now, off until you switch them on in Setup,
  More settings: films, taking a recording apart, sound over the network (Link Audio) and modular synths. A song that
  has one still plays and shows it. Ableton Link itself isn't one of them.
- One table can turn into another, on the Studio's Wave page: Morph to, over the picture, chooses a second one (ready
  made, or what another of the sound's waves has), and the Morph dial goes from the first to it. It can move by itself
  as any dial can, so a voice becomes a bell as a note goes on.
- Dials can move as fast as sound. Speed goes on up to 1000 Hz, where going back and forth is a tone of its own; and
  Sound, beside Back and forth and the rest, moves a dial with one of the sound's own waves, its noise or what comes
  out of a filter: growls, bells and metal. An effect's dials keep to what they can follow, 40 Hz.
- A second filter, on the Studio's Light page: press Add another filter, and 1 and 2 choose the one you're working on.
  The second hears what the first lets through (In a row), or each hears the whole sound (Side by side).
- All of a sound's own effects have a page in the Studio, Effects: up to twelve, in the order the sound goes through
  them. Add one from the list, drag it before or after another, and turn all of its dials, which can move by
  themselves as the rest do. One can be on only the lows, the middle, the highs, the centre or the sides. What's drawn
  or moved for an effect goes along when it's put somewhere else.
- Any of the synth's dials in the Studio can move by itself, as the wave does: press its name, and choose what moves
  it. How far it goes is under its line, with a dot where it is now. Each has a motion of its own, so several go at
  once, and the Motion page lists what else is moving, to go to. How a note begins and ends can follow how hard you
  play, how high the key is, or chance.
- Draw how something goes back and forth: Draw it, beside Swing, Rise and the rest. Draw it freely, in straight lines
  (hold Shift), or in 4, 8 or 16 level steps for a rhythm; or begin from a shape that's made already. It goes round
  and round, or once for each note. Drawn was among the synth's controls before, with nowhere to draw it.
- A wave can be made from a recording, on the Studio's Wave page: under the list of tables, choose it whole (played
  higher and lower by the keys, once or round and round), as a cloud of tiny pieces, or just its tone, held still at
  one moment. Any of a sound's three waves can have one, and the place in a cloud or a tone can be moved by itself as a
  table is. Into the synth, beside a sound in Browse, does it too. These were among the synth's controls before, with
  no way to give them a recording, so they were silent; now it says so and asks for one.
- Up to three waves in a sound, on the Studio's Wave page: press Add another, and A, B and C choose the one you're
  working on. Each has its own table, ready-made, drawn or from a recording, its own dials, pitch and loudness, and
  is moved along by something of its own. Take it out leaves one out, and keeps it for if you want it back.
- The wave moves by itself, on the Studio's Wave page: choose what moves it (Back and forth, Each note, Playing
  harder or the Mod wheel), how far along the waves it goes from where the Wave dial is, and how fast, in time with
  the song if you like. The picture shows it going, and the editor which wave it's at. It has a motion of its own, so
  Motion can move the brightness or the pitch at the same time.
- Bring in tracks from another song (From a song, under your tracks; or Take tracks, beside a project in Browse):
  choose some, and they come with their sounds, effects, layers, notes, automation and recordings, and the shared
  effects they go through. Or only their sounds, to play something new on. From Prismo's songs, Ableton Live sets
  and DAWprojects. It says what they listened to that isn't coming.
- Compare two ways of setting an effect: A/B, on its card. B starts as a copy of A; change it, and press A or B to go
  back and forth as the song plays. Copy one to the other to go on from there, or keep the one you like. Both are
  saved with the song. Other makers' plugins have it too. A line drawn for a control moves it in both, and what a
  compressor listens to is the same for both.
- Convolution plays through a room of your own: press Choose a room, or As the room beside a sound file in Browse.
  It can be an impulse response, or a clap you recorded in a stairwell: the quiet before it and the hiss after are
  cut. Its card shows how the room rings and for how long, and saved settings keep it. "Save with all its sounds"
  copies it beside the song. Without a room it's the plain reverb it always was, and it says so.
- Find sounds like one you have, by what they sound like and not what they're called: More like it, beside a sound
  file in Browse, or Find sounds like it, in the menu of a recording or of a kit's drum. The nearest are first, and
  any of them can take that one's place, just as loud: in one clip, everywhere the song plays it, or as that drum.
  Prismo listens to your sounds the first time, while you go on working, and remembers.
- A track can be played up to 100 ms earlier or later than it's written: Timing, on its strip in the mixer. Strings
  that are slow to speak can start ahead of the beat, and a snare can sit behind it. A group's goes for all that's in
  it. Ableton sets bring their track delays, and Wish has `track.shift`.
- Where an effect or a plugin takes time and the rest of the song waits for it, what's drawn for the faders and effects
  now waits too, and so do the click, sidechains and what's in time with the beat. Notes recorded then, and tracks
  recorded from other tracks, land where they were heard.
- The sound library's sounds open. Nearly all of them were FLACs that Prismo wrote with a wrong length in the header
  and then couldn't read, and so were songs exported as FLAC. The ones you have already open too: nothing needs making
  again.
- SoundFonts (.sf2, .sf3) and .sfz instruments: drop one on the window, or choose it under SoundFonts in Browse, where
  every sound in it is listed to hear, star, and play on a track. Each keeps its own layers, loops, envelopes and
  filter, and has the sampler's controls on top. A big one plays from disk. "Save with all its sounds" copies it beside the
  song, an .sfz with its recordings. They keep their own vibrato and tremolo, and what the wheel, pedals, pressure
  and a harder touch do to them. The Brick app plays such tracks too, and hands them back as they were.
- Wish says what's wrong in plain words: the line, what's the matter and what to try, under the
  code with a button to the line. A misspelt track, control or sound is said, where it used to be
  silent. Code that never ends is stopped, where it used to freeze Prismo.
- Wish's loops play every beat once when the song loops, or is moved about: the first beat of each round used to
  be lost. A loop that's given another length stays on the bars, one can stop itself, and a sound between two
  others is right where one of them was put back to its start.
- A trimmed clip's takes are trimmed with it, and a recording dragged out to before it begins stays where it was.
- Clips moved together stop together at the start of the song, or at the first and last tracks, where they used to
  run into each other. A repeating recording that's cut plays on from there when it's told not to repeat.
- Wish reference, in Help: everything you can write, with an example of each.
- `host.track("Master")` can be turned up, down and muted from a script.
- Prismo Instruments are among the sounds: harp, bowed strings and hurdy-gurdy, bugle, carnyx, shawm and
  bagpipes, organs, struck bars, field drums and a forge, a cow, a goose and frogs, drones, chip, FM and
  digital, sixty-one sounds in all and each one's own controls, with what they do. They're as loud as the rest.
- A drone takes recordings of yours, up to four, for its layers to play: Add, in Sound, or Into the drone, in
  Browse. Each one's note is found, and you can change it. They go to a handheld and back with the song.
- A vocoder, which speaks with any other track you choose ("Speaks with", in Sound), heard or muted.
- `examples/village-fair.prismo` is a song made of them. It plays on a handheld as it does here.

- The parts of a song: double-click along the top to name one, drag its flag to where it
  begins, and right-click it to play it twice, move it earlier or later, or take it out,
  music and all. They're called parts everywhere now.
- The whole song higher or lower in one press (Key, in Song), and what's been sung to it
  too, if you like. What you record keeps up when the song's made faster or slower.
- The grid is filled from the song part by part, and rows played while recording become
  the parts of a song.
- Fade out the end of the song, make room for an intro, zoom in and out, and show where the
  song is saved: all in Find, which knows more of what people mean ("too quiet").
- Loop a clip while you work on it (Loop it, or Shift+Space): it goes round as you change
  it, with the rest or alone, and follows whichever clip you open. The song's own loop comes
  back after. Record while it goes round and each note stays as you play it, a layer at a
  time; Undo takes off the last layer and keeps recording. Tidy what I played moves only what you
  just played onto the beat.
- Select all, with a clip just opened, chooses its notes, or all of a recording: it used to choose every clip in the
  song, for Delete to take away. Cut, Copy and new tracks made elsewhere say what they did.
- Choosing another track lets go of the clip that was chosen, so Delete isn't for something
  you're no longer looking at.
- Loop only part of a clip: pick the notes in it, or drag across a recording, and Loop this part.
  For drums, drag along the numbers over the grid.
- Click somewhere else in the song while a clip loops and it plays from there: it used to jump
  straight back.
- A stray click no longer spoils a recording: the playhead, the loop, the speed and what's
  being recorded stay as they are till you stop.
- A clip that loops in silence says why: its track's muted, turned down, or another's solo.
- The first recording in an empty song goes on for as long as you play: it used to go round the
  first four bars and keep only the last of them. Times round with nothing played aren't takes.
- Record with no tracks says how to begin; with one, it's recorded on. Stopped, the playhead is back
  where the recording starts, for Play to play it.
- A silent microphone is said a few seconds in, not once you've finished.
- Record in the middle of a song and there's a bar of it first, to come in on. (Not if it's playing
  already.)
- While you sing something again, the last try is quiet; what you've brought in to sing to isn't.
- Record over a recording and the new one plays, with the old one kept as a take: both used to
  play at once. What you've dragged in to sing to is left alone.
- Press record on a track with something you've brought in, and it's recorded on a new track
  beside it, not on top.
- Play over a clip again and Only the new, at the bottom, has it be instead of what was there,
  which is kept as a take.
- In a small window, a clip's come-and-go tools have a line of their own, so none is squeezed.
- Shift+Space on the Clips page starts the chosen clip, or stops it.
- One click on any empty square of the Clips page adds a clip there, as it says.
- On the Clips page with no clips yet, the red button records what you play into a square: it used to
  record nothing, and say it was still recording afterwards. With a new, empty clip open, or an
  empty square chosen, it's played into that one, while the others go round. Undo lets go of what's being recorded there.
- Playing back what you've just recorded stops at the end: it used to run on in silence.
- One Undo for one recording: getting ready for it used to be a step or two more.
- A beat to begin with goes on for as long as the song goes round, and a first clip of your own is what
  goes round: there used to be silence for half of it.
- Find understands more of what people say: "sounds robotic", "warmer", "ringtone", "lost my song".
- Full screen, by F11 or from Find.
- What you pick in Find opens the notes it needs, and always says what it did or what to do next.
- A sound file, film or MIDI file opened with Prismo goes into a new song (it was an error).
- Short hits in a recording no longer disappear from the timeline when you zoom out.
- A MIDI file brought in is ready to work on: its track is chosen, and all of it loops.
- The Clip page opens the clip you have chosen.
- Next sound: after picking a sound, one press tries the one after it, while the song goes on.
- Change the beats in a bar and ready-made music goes with it; what you add after fits, and in 3/4 there are waltzes. Press 4/4 at the top to get there.
- Change one drum: point at its name in the squares and press Change for the same drum from any other kit. Knobs of the plain kit now start from where each drum really is.
- Make a clip or a recording longer and press Repeat: it fills the new part with what was there.
- While you drag a clip it says where it would start, and while you stretch it, how long it is: in green on a bar and amber off one.
- Copies stay in sight: the timeline moves only as far as it has to.
- A pasted clip is in step with the song: one that began a bar begins one again, wherever in the bar you clicked.
- A recording copied in one song and pasted in another is the same recording there: it used to play whatever that
  song had under the same number, or nothing.
- After a split, only the part after the cut is chosen, so Delete takes out that and not both.
- Escape while you're typing a name gives back the old one.
- Right-click a clip to split it there, or to leave that bar empty. One press of Escape closes Find while you're typing in it.
- Click a note and it says which chord it's in. "Change this chord" has others that go with the song, to try one after another.
- Something to do that's looked for among the sounds ("fade out", say) is offered there.
- A clip that's looped keeps going round when another's clicked. Double-click the other to work on that.
- In a short window, or with bigger words, the Stage puts the panel away while you're there.
- Find opens over the start page (it was there, but not to be seen), which has a button for bigger words too.
- History, Undo and Redo say which track, or which clip, each step was for.
- A shared effect's row says who goes through it, or how to; and Find can send a track there.
- The start page's Beat opens with a beat, and not with empty tracks.
- Make it a song works from Clips, and Export offers it when that's where all the music is. In Find, what's called
  just what was typed comes first.
- Play plays a row of the grid when that's where all the music is; it played an empty timeline before.
- Clips offers a new track something ready-made to start with, as Arrange does.
- A key on the piano that's only tapped sounds for long enough to be heard.
- A very quick click (or a tap) on a track's name could leave the track following the mouse, and moved. No more.
- Delete takes away an empty track that's been clicked. One with music on it stays, and it says how to delete it.
- Setup can play a test sound, to hear whether anything comes out and where. (Find has it under “no sound”, too.)
- The Stage: a loop is made a song with parts from there, and the box says which way does what, with all of its dot in
  sight.
- The Studio says when a sound has been changed, that it's kept with the song, and can put it back as it came.
- Something ready-made that's added while a loop plays goes in from the start of it, not where the playhead was.
- The tour's pages turn with the arrow keys, and its buttons stay where they are. Find knows the ready-made beats and
  tunes by name. Ctrl+Q works from the start page.
- Something ready-made goes on an empty track that suits it, before another's added. If it's longer than what's going
  round, the rest goes round again to match, and doesn't stop part-way.
- First steps: the effects are on screen when it comes to them, whichever page was open.
- A song that wasn't saved is backed up a few seconds after each change, not once a minute, and with no sound card
  too. If Prismo stops without a word, it's the first thing on the start page; and a new song never goes over it.
- Ctrl+Q closes Prismo, asking first if there's something to save.
- Turning a track or an effect up or down by asking Find says what it did.
- With a note picked, the line at the bottom says which it is and what to do with it.
- Another one: a ready-made beat, chords or tune can be swapped for the next, till it's changed. The button to
  start with one says which it is.
- Find: “echo” is the plain one first; an effect that's on a track can be turned down or taken off by asking.
  Adding one says where it went, and what to turn for more or less of it.
- A track called after its sound is called after the new one when that changes. One you named stays.
- The song's parts have one button, Play, and saved mixes one, Use, where each had two. The parts can't be
  jumped between while it's recording.
- The crossfader is in a track's menu in Clips and the Mixer, where it is, and in Find; not in Arrange.
- The colours in a menu say they're colours: they looked like part of Turn it into.
- Click a clip while another's notes are showing, and its own are shown. Pressing - or + by the
  speed again and again is one thing to undo.
- Only the new is offered when it's the song that goes round, too.
- Recording begun part-way round a loop records all of it from the next time round: what was
  played or sung before that point used to be lost.
- Take a mistake out of a recording: drag across it in the wave and press Delete, or have
  the gap closed too.
- Bar lines pull: clips, loops and the playhead land on the bar they were meant for, and
  "Bar" means a bar however many beats are in it.
- Layers: + Layer, under a sound's knobs, adds another sound that plays the same notes.
  It's a track of its own, with its own effects and fader, and can take only some of
  the keys, or only what's played softly or hard. Mute and solo go for both.
- Any sound on any drum: right-click its name in the drum squares. A synth, a plugin or
  a recording plays instead of it, with its own effects.
- Note effects, before a track's instrument: arpeggiator, chord, scale, note length,
  velocity, random and pitch, in any order. They work on clips and on what you play,
  and a held arpeggio goes on through the end of a loop.
- Fewer buttons over the notes: what can be done to them is one menu, in plain words,
  with Quantize beside it.
- Clips (Cmd+6): the song as a grid to play. A column is a track, a row a scene, and
  each square holds a clip that starts on the next bar when you press its arrow. Rows
  start together. Fill it from the timeline, from Browse, or by recording straight into
  a square on an armed track. A clip can wait longer or not at all, play only while
  held, start and stop, stutter, carry on from where the last one was, or lead by
  itself to the next one or any other. Record, and what you play is on the timeline.
- Keep what I played (Shift+K): a clip of what you just played on a keyboard, even if
  you weren't recording.
- Clips that repeat: press Repeat (Shift+L) and drag the clip's right edge to go on for
  as long as you like. A bar over its notes says which part goes round. Recordings
  repeat too, and what's recorded over a repeating clip goes into it.
- The pitch wheel, mod wheel, pressure and other controllers are recorded with the
  notes, play back, and can be drawn in the strip under the notes (its menu says what
  it shows; right-click clears). So are each note's own bends from an MPE keyboard.
  They reach CLAP, VST3 and Audio Unit instruments, and go in and out of MIDI files.
  The mod wheel is vibrato on sounds with no other use for it.
- A MIDI keyboard plays the track you've chosen, with nothing to arm first. An armed
  track (R) keeps the keyboard, whichever is chosen. The sustain pedal works, and is
  recorded as longer notes. Every keyboard and controller plugged in plays, found as
  it's plugged in (Setup can pick one). Choosing another sound output no longer cuts keyboards off.
- Bluetooth MIDI keyboards and controllers: Setup finds them, connects, and picks
  the last one up again by itself. They play beside a wired one, notes end if the
  connection drops, and Setup says what to do when Bluetooth is off or not allowed.
- Finding your way without a manual:
  - First steps: a guided start that watches what you do and ticks itself off
    (draw a beat, hear it, add a bass line, change a sound, add an effect, save).
  - Every button has a tooltip with its shortcut, and so does every knob.
  - Right-click a clip, a track or an empty place for what can be done there.
  - Empty projects, tracks, clips and scenes say how to fill them.
  - Drag sound files, MIDI files and projects onto the window.
  - Plainer words and familiar icons: Synth and Drum kit for Prism and Kit
    (scripts can use either), Undo and Help in the top bar, no piano tools on
    drums. The top bar fits small windows.
  - Synths, samplers and kits open on their main controls, with the rest a
    click away; every control says in plain words what it does.
  - Effects are grouped by what they do, and found by it ("echo", "louder").
    Their knobs read in ms, Hz, dB and note lengths, choices are menus, and a
    new one starts at settings that sound right.
  - The first beat is outlined on the drum grid, to fill in or ignore, and the
    grid counts the beats. An empty track has an "Add a clip" button.
  - Sounds are listed by what they are ("Growling bass" for Reese; scripts and
    saved projects use either), and picking one plays it.
  - A loop round the whole song grows with it, so what's added is heard.
    "Make it longer" joins the first steps.
  - Record is one press: it starts by itself once the microphone's open, and a
    first take isn't cut short by the loop a new project comes with.
  - Browse says which track a sound would go on. The Song tab says what each part
    of it is for, in plain words. The hint at the bottom fits the open tab.
  - Delete pressed once too often no longer deletes the clip along with its notes;
    a right-click deletes a note.
  - Right-click a knob to draw its changes over the song, make it move by itself,
    or put it back. Samples has a button for choosing a file.
  - Play notes with the computer's keyboard: Keys in the top bar turns the letters
    into a piano (or sixteen drums), drawn along the bottom. It records.
  - 81 new synth sounds and 10 more drum kits, listed by kind (Bass, Keys, Pad,
    Lead, Pluck, Effect, Drums) and all at an even loudness. A track's own menu has
    the ones like the sound it has; More sounds… opens the rest in Browse.
  - Studio (Cmd+5): a place to make sounds. Each sound is a few pages, and each page
    one moving picture and four dials: its wave, the light its filter lets
    through, its shape over a note, what moves by itself, the room it's in. The
    pictures are drawn from the sound, move with what's played, and can be dragged.
    Blend puts a sound in each corner and goes anywhere between them. Drums are shaped
    one at a time, and recordings have a page for where they start. A tune can play
    over and over while you turn things, and turning something plays a note.
  - Hold to sample, in the Studio: hold the button, make a noise, let go, and it's an
    instrument in tune with the song. A tap starts it and another stops it, too.
  - The Studio's Player plays by itself: dots on a grid, points in orbit that play as
    they come round, or as they bounce. Pick a mood, press a key to move it,
    and put four bars of it in the song as notes.
  - The Studio's Tape: a loop to record onto a layer at a time, from the track or the
    microphone. It slows down, speeds up, runs backwards, wobbles and warms, and can
    be spun by hand. Then it goes in the song, or on the keys.
  - Wavetables, on the Studio's Wave page. Twelve to pick from (Organ, Voices, Bells,
    Growl...), and any of them, or the sound's own, opens up to edit: draw on a wave,
    freely or in straight lines, drag its harmonics up and down, start from a shape, or
    smooth, sharpen, flip or surprise it. Every wave in the table is along the bottom to
    pick, add, move and remove, up to 32. Or make a table from any sound: its note is
    found and its waves taken from along it. Wavetable files from other synths open too.
  - Chop a recording up: cut where each sound in it starts, a piece a key. It's how a
    beat becomes something to play. As many pieces as you like, up to sixteen.
  - Three more toys in the Player: rain, pendulums, and Wander, which leaps from note
    to note as it likes.
  - The Studio's look: neon on black. A page has one colour, and only what's chosen,
    turned or sounding is lit. Pages are a list down the side, dials are lines you can
    press anywhere along, and the keys, the tunes and the sample button share the
    bottom. Drag the wave itself, down through the stack and across to twist it.
  - The rest of the window to match: clips are outlines with their notes lit, faders and
    knobs are thin lines, and only what's on glows. Small labels are words at a size to
    read, not tiny capitals. The start screen shows what each way in looks like.
  - The window's own font at last: it asked for a weight that isn't there, and got the
    system's instead. Lines are smooth on a Mac and on Windows (PRISMO_SMOOTH=1 on
    Linux, =0 to turn it off).
  - Space for drums, recordings and plugins too, with the track's own effects.
    Echo time picks note lengths, so echoes land in time with the song. It used to
    make no difference.
  - The keys along the bottom are black and white the right way round in light colours.
  - Your own sounds. Save this sound, under a sound's knobs, keeps it by a name to
    use in any song: they're under Mine wherever sounds are picked. Surprise me
    changes a sound by chance into one like it, about as loud. And a recording or a
    sound file can be played on the keys: right-click a clip, or Play on the keys
    in Browse. The silence is trimmed and its note worked out, so it's in tune.
  - Beats & tunes in Browse: 23 beats, bass lines, chords and melodies to hear and
    add as notes. The tuned ones all fit together.
  - Notes recorded over a clip go into it, beside the ones it has, so a beat can be
    built up a drum at a time round the loop. They used to land in a second clip on
    top of the first.
  - Tap the tempo (the button by it, or T). A loop dropped in has its tempo worked
    out: it's stretched to the song, or an empty song takes its tempo.
  - A built-in sound's knobs show where that sound has them, and automation, motion
    and undo start from there. They used to start from the plain synth's settings.
  - Hear a sound in Browse before adding it: each plays a short phrase that suits
    it, at the song's tempo, with its shape beside it. Up and Down play the next.
  - Keyboard shortcuts: many more, all on one sheet (press ?), and shown the same
    in tooltips, menus and the command finder. Arrows move the playhead, the
    chosen track or the chosen notes; M and S mute and solo the track (Shift+M
    mutes clips). Copy, cut, paste and duplicate work on notes when notes are
    chosen. Cmd+K is ready to type in, and its arrows choose. Holding a key no
    longer turns things on and off over and over.
  - The Stage's box starts out on the chosen track's brightness and resonance, so
    dragging in it does something. Plugins says what it finds.
  - A recording is never thrown away: one that fell behind for a moment used to
    be deleted without a word. If one can't be finished, it says where it is.
  - Play with nothing to play through opens Setup and says why.
  - Adding an effect scrolls it into view. A knob keeps its name while you turn
    it. The Score view is now called Code, since code is what it shows.
  - Export asks what the file is for and picks the format and loudness.
  - Double-click a track's name to rename it. A press outside a dialog closes
    it. With no sound output, the status bar says so and leads to the fix.
  - Tracks can be duplicated. Escape closes whatever is on top.
- The audio input opens when an audio track is first armed, not at the start,
  and never holds up the window: macOS asks about the microphone only if you
  record.
- Plugins in their own process: on macOS their windows open too, from that
  process. The sound is played on a thread of its own there, so a window being
  dragged or redrawn doesn't hold it up.
- Tracks play on several cores at once. The plan works out which tracks share
  no sound; those go side by side, and a bus, a sidechain or a follower waits
  for what it hears. Live, it wakes only as many cores as the load asks for;
  bounces use them all. The sound is the same, to the bit, on any number.
  Setup picks how many (all, unless told).
- CLAP plugins: scan, load as instruments or effects, parameters, state saved
  in the set, plugin windows embedded (floating as a fallback).
- VST3 plugins beside CLAP: scanned from the usual folders, loaded as
  instruments or effects, parameters both ways (the plugin's window and the
  DAW's knobs and automation), state saved in the set, windows embedded (with
  the Linux run loop). `prismo --plugins` lists what a file or the system offers.
- Wish: a script per set, live loops, a REPL, bake loops into clips, and
  `prismo --wish SONG.wish OUT.wav` to render a whole song from a script.
- Sections launch on the next bar (marker "Launch", or the command palette).
- Modulators: LFOs (sine, triangle, saw, square, random; locked to the song)
  and envelopes (opened by the track's notes) on any control — volume, pan,
  sends, device and instrument parameters — each route with its own depth.
  Also envelope followers (a track's loudness, its own or another's), step
  sequences, and shapes written in Wish (`math.sin(x * 2 * math.pi) ^ 3`).
- A paper (light) theme beside the dark one, in Setup or the command palette;
  the choice is remembered.
- DAWproject: export a set for Bitwig Studio, Studio One, Cubase and others,
  and open theirs (tracks, routing, sends, MIDI and audio clips with warp,
  tempo and meter changes, markers, volume and pan automation). Prismo's own
  parts ride along, so a set comes back whole. `prismo --convert` does it
  from the command line.
- Takes and comping: recording round the loop keeps each time round as a
  take (MIDI and audio); choose one, or comp the loop's stretch from another.
- Delay compensation: plugins' latency (CLAP and VST3) and the limiter's
  lookahead are made up, so every track reaches the master together; bounces
  trim it off the front.
- Automation modes: read, touch, latch and write (the Auto button steps
  through them).
- Mix snapshots: keep a mix (faders, pans, mutes, sends, devices), recall it,
  or launch it on the next bar like a section.
- Controllers: MIDI learn (move a control, then a knob), MPE input (each
  note's bend, pressure and slide reach Prism), and controller scripts in Wish
  (`midi.cc(21, function(v) ... end)`, `midi.note`, `midi.on`).
- Export: the song or the loop, as WAV (16/24-bit with dither, or float),
  FLAC, MP3 or Ogg Vorbis, at 44.1-96 kHz, brought to a loudness target
  (-14, -16, -23 LUFS…) as far as a -1 dB peak allows. `--bounce` writes any
  of them by extension, with `--lufs`.
- A start screen: templates (empty, the demo, beat, band, live coding),
  recent sets, and restoring the autosave.
- History: every undo step named, go back to any; each save also kept as a
  version beside the set (the last 20), to open again.
- The drum grid: a Kit clip as steps, a row per pad, with accents, flams and
  a chance per hit (rolled anew each time round). Notes carry chance and flam
  everywhere.
- Stage, a view for playing live: scenes (markers and mix snapshots) that
  launch on the bar, an X/Y pad moving any two of a track's controls, a level
  ring per track with mute, solo and arm, and a Wish prompt.
- Browse: search instruments and patches, plugins, sound files (hear them,
  add them at the playhead), Wish scripts and recent sets in one place.
- Audio clips that overlap crossfade (equal power) over the overlap; slice a
  clip where its hits start, or every beat.
- Audio setup: choose the output, the sample rate and the buffer size in
  Setup (remembered); everything reopens at the new rate.
- Plugins are scanned each in a process of their own: one that crashes or
  hangs goes on a blocked list and Prismo carries on. Presets: keep a
  plugin's state as a preset, and load it back on any track.
- Score, a view of the song as a Wish document: the set, then each section's
  clips as code, the playing section lit, live levels beside it. Opened in
  the Wish tab or saved as .wish, it builds the song again.
- Shapes drawn into automation lanes over the loop: sines, triangles, saws,
  squares, random steps, a rise.
- Help (F1): a six-page tour, Wish in five lessons that run, and the keys.
- A clip can be written as Wish: its code writes the notes (`here` is its
  track), and Again rolls its chances once more.
- Long takes stream from disk: recording writes straight to its file, and
  sounds (and their stretched copies) longer than 30 seconds are mapped from a
  cache rather than held in memory.
- Audio Units on macOS beside CLAP and VST3 (instruments and effects,
  parameters, state, Cocoa windows); tested here against a stand-in
  AudioToolbox.
- Plugins can run each in a process of their own (Setup): one that crashes
  goes silent for a moment, is started again with its last state, and Prismo
  plays on. Their windows still embed (X11).
- Freeze a track: its sound through its chain and fader becomes an audio clip
  on a new track, and the original mutes.

## 0.1.0

The first piece of the DAW: the Timeline.

- Tracks playing Prism (factory patches or Init), Prismo Kit, or Prismo
  Sampler (Keys, Choir), each with volume, pan, mute and solo.
- MIDI clips on a timeline: create, move across tracks, resize, delete,
  duplicate. A piano roll to add, move, resize and delete notes, and play the
  track from its keys; a Kit track names its pads.
- Transport: play, pause, stop, loop (set by dragging the ruler), click, tempo.
- Undo and redo; sets saved and opened as JSON; bounce to WAV, also from the
  command line (`--bounce`).
- iced 0.14 UI; cpal audio with a lock-free player; the C engines built in.
