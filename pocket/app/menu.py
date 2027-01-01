# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""MENU and what opens from it: sounds, songs, files, and how to do things."""
import logging
import threading
from pathlib import Path

import pygame

import caps
import check
import flags
import models
import past
import set_reader
import set_writer
import starter
import tables
import tapes
from band import GRID, NOTES
from pages import PAGE_TINT, strip, words
from pictures import GREY, WHITE, dim
from player import SCALES

from pocketry.core.ui import Column, Draw, List, Row, TextEntry, component, use_app, use_state, use_theme, use_watch
from pocketry.prismo import instruments

log = logging.getLogger("pocketry")


@component
def Sheet(*children, title, under="", hints="", tabs=(), tab=0, tint=PAGE_TINT[GRID], on_button=None):
    """A screen over the pages, laid out as they are: what it is, its tabs if it has any, and what the buttons do.
    B and MENU go back from it, unless `on_button` has another use for them."""
    app, t = use_app(), use_theme()
    count = use_watch(lambda: len(app.status_items))

    def top(surf, r, states):
        small = t.font("xs")
        left = strip(surf, small, tabs, tab, r.right, r.y + 8, [tint] * len(tabs)) if tabs else r.right
        clip = surf.get_clip()
        surf.set_clip(pygame.Rect(r.x, r.y - 4, left - r.x - 14, r.h + 4).clip(clip))
        words(surf, t.font("lg", "light"), title, r.x, r.y + 9, tint)
        surf.set_clip(clip)
        words(surf, small, under, r.x, r.bottom - 6, GREY)

    def foot(surf, r, states):
        caps.hint(surf, t.font("xs"), hints, r.x, r.bottom - 7)

    def button(ev):
        if on_button and on_button(ev):
            return True
        if ev.kind == "press" and ev.button in ("B", "MENU"):
            app.pop()
            return True
        return False
    return Column(Column(Row(Draw(top, watch=lambda: (title, under, tabs, tab, tint), height=40, flex=1), [app.status_items[i]() for i in range(count)]),
                         Column(*children, flex=1), Draw(foot, watch=lambda: hints, height=14), padding=[8, 10], gap="sm", flex=1),
                  style="screen", width=512, height=384, on_button=button)


def Kinds(names, at, tint, font):
    """The kinds there are in a long list, side by side with the one it's at in the middle."""
    def painter(surf, r, states):
        spots, x = [], 0
        for n in names:
            spots.append(x)
            x += font.size(n)[0] + 14
        by = max(0, min(x - 14 - r.w, spots[at] + font.size(names[at])[0] // 2 - r.w // 2))
        for i, n in enumerate(names):
            words(surf, font, n, r.x + spots[i] - by, r.y + 7, tint if i == at else dim(GREY, .8))
        pygame.draw.rect(surf, tint, (r.x + spots[at] - by, r.y + 15, font.size(names[at])[0], 2))
    return Draw(painter, watch=lambda: (names, at, tint), height=20)


@component
def Sounds(d, only=None):
    """Every sound (or `only` some), heard as you come to it. A keeps it, B goes back."""
    app, v = use_app(), d.voice
    rows, _ = use_state(lambda: only or (d.all_kits() if v.drums else d.all_sounds()))
    here = next((i for i, s in enumerate(rows) if s[1] == v.name and s[0] == v.group), 0)
    at, set_at = use_state(here)
    before, _ = use_state(lambda: (d.state_of(v), v.octave, v.frozen))

    def hear(i):
        set_at(i)
        g, n, _v = rows[i]
        d._turning.clear()
        values, source = d.sound_of(rows[i])
        d.put_state(v, (values, n, g, False, source, d.tables_of(rows[i])))

        def listen():
            if d.music.playing:
                return
            if v.drums:
                for k, key in enumerate((36, 40, 38, 40)):
                    e = d.audio.engine
                    e.note_on(key, .85, slot=e.slot(d.slot_for(v, key)).index, when=e.frames + int(k * .16 * e.sample_rate))
            else:
                d.audio.engine.all_notes_off(slot=d.audio.engine.slot(v.slot).index)
                d.hear(v, [d.hand_keys(v)[0] if v.chopped else d.key + 12 * (2 if g == "Bass" else 4)], .9 if source else .7)
        if v.slot in d.audio.loading:
            d.when_in = listen                       # it's being read: heard when it's here
        else:
            listen()

    def done(keep: bool):
        now = d.state_of(v)
        d.when_in = None
        if not keep or now != before[0]:
            d.put_state(v, before[0])
        v.octave = before[1]
        if keep:
            v.octave = d.octave_for(now[2], now[1], v, now[4])
            d.become(v, now[0], f"to {now[1]}", name=now[1], group=now[2], edited=now[3], source=now[4], own=now[5])
        elif before[2] and not v.frozen:
            d.freeze(v)
        d.view = d.view if d.view in d.views(v) else d.views(v)[0]
        app.pop()

    def on_button(ev):
        if ev.kind == "release":
            return False
        if ev.button in ("L1", "R1", "LEFT", "RIGHT"):          # the kind before, or the next
            by = 1 if ev.button in ("R1", "RIGHT") else -1
            starts = [i for i, s in enumerate(rows) if i == 0 or rows[i - 1][0] != s[0]]
            hear(starts[(max(j for j, i in enumerate(starts) if i <= at) + by) % len(starts)])
        elif ev.button in ("B", "MENU") and ev.kind == "press":
            done(False)
        elif ev.button == "START" and ev.kind == "press":
            d.toggle(False)
        else:
            return False
        return True
    groups = tuple(dict.fromkeys(g for g, _n, _v in rows))
    g, n, _v = rows[at]
    return Sheet(Kinds(groups, groups.index(g), v.tint, use_theme().font("xs")),
                 List([(n, "" if g == rows[at][0] else g) for g, n, _v in rows], index=at, on_change=hear, on_select=lambda i: done(True)),
                 title=n, under=f"track {v.i + 1}   sound {at + 1} of {len(rows)}", tint=v.tint,
                 hints="A keep it   B go back   <> kind   START play", on_button=on_button)


GUIDE = (("L1  R1", "the pages: Song, Grid, Notes, Sound, Mix"), ("Sticks", "the four dials at the bottom"),
         ("L2  R2", "pattern before, next; pictures on Sound"), ("START", "play this part; on Song, the song"),
         ("SELECT + START", "play the song from this part"), ("A", "put a note; hold it and push ← → ↑ ↓ to change it"),
         ("B", "clear"), ("X", "the next four dials: Step, Moves, Colour, Pattern"),
         ("Y", "play notes with the eight buttons"), ("  then SELECT", "write what you play, or stop writing"),
         ("SELECT + ↑ ↓", "mark steps"), ("SELECT + A  B  X", "copy, cut, paste (nothing marked: all of it)"),
         ("SELECT + Y", "undo"), ("On Mix: SELECT + X", "freeze the track, or let it play live"),
         ("On Song: Y", "play it live: parts and tracks change on the bar"), ("SELECT + L1  R1", "another sound for this track"), ("SELECT", "silence the track in this part"),
         ("On Sound: SELECT", "the picture's other kinds, corners or toys"),
         ("  hold it, and the sticks", "sideways bends the sound, up and down opens and closes it"),
         ("  and A  B  X  ↑ ↓", "notes to bend"),
         ("On Sound: MENU, Wavetables", "a wavetable file of yours for wave A, B or C"),
         ("On Player: SELECT + START", "put what the toy plays in the pattern"))


@component
def Guide():
    app = use_app()
    at, set_at = use_state(0)
    return Sheet(List(list(GUIDE), index=at, on_change=set_at, on_select=lambda i: app.pop()), title="What the buttons do", hints="B back")


@component
def Extras():
    """What's off until it's switched on here (flags.py)."""
    app = use_app()
    at, set_at = use_state(0)
    use_watch(lambda: [flags.on(app, f.key) for f in flags.FLAGS])

    def on_button(ev):
        if ev.kind != "press" or ev.button not in ("LEFT", "RIGHT"):
            return False
        flags.switch(app, flags.FLAGS[at].key)
        return True
    return Sheet(List([(f.name, "on" if flags.on(app, f.key) else "off") for f in flags.FLAGS], index=at, on_change=set_at,
                      on_select=lambda i: flags.switch(app, flags.FLAGS[i].key)),
                 title="Early features and testing", under=flags.FLAGS[at].does, hints="A on or off   B back", on_button=on_button)


def places(d) -> list:
    """Where to look for files: [(name, folder)]."""
    found = [("What you've brought", d.app.user_dir / "recordings"), ("Instruments", d.shelf_dir), ("Sets from Prismo", d.app.user_dir / "prismo"),
             ("The Brick's card", Path("/userdata")), ("Home", Path.home())]
    return [(n, p) for n, p in found if p.is_dir()]


@component
def Files(d, title, kinds, take):
    """Find a file: A opens a folder or takes a file, B goes up and MENU leaves."""
    app = use_app()
    where, set_where = use_state(None)
    at, set_at = use_state(0)

    def look(p):
        try:
            inside = sorted((x for x in p.iterdir() if not x.name.startswith(".")), key=lambda x: (not x.is_dir(), x.name.lower()))
        except OSError:
            return []
        return [x for x in inside if x.is_dir() or x.suffix.lower() in kinds]
    here = [p for _n, p in places(d)] if where is None else look(where)
    rows = [(n, "") for n, _p in places(d)] if where is None else [(p.name + ("/" if p.is_dir() else ""), "") for p in here]

    def go(i):
        if i >= len(here):
            return
        if here[i].is_dir():
            set_where(here[i])
            set_at(0)
        else:
            app.pop()
            take(here[i])

    def on_button(ev):
        if ev.kind == "press" and ev.button in ("B", "LEFT"):
            tops = [p for _n, p in places(d)]
            if where is None:
                app.pop()
            else:
                set_where(None if where in tops else where.parent)
                set_at(0)
            return True
        return False
    return Sheet(List(rows or [("Nothing here it can use", "")], index=at, on_change=set_at, on_select=go), title=title,
                  hints="A open   B up", on_button=on_button)


@component
def Given(d):
    """The recordings in the track's drone, for its layers to play."""
    app, v = use_app(), d.voice
    use_watch(lambda: d.version)
    at, set_at = use_state(0)
    have = {g["n"]: g for g in models.given(v.source)}
    rows = []
    for n in range(1, models.TAKES[v.model] + 1):
        g = have.get(n)
        rows.append((f"{n}  {Path(g['path']).stem}", f"sounds {d.key_name(round(g['note']))}") if g else (f"{n}", "choose a file"))

    def go(i):
        app.push(Files(d, f"Recording {i + 1}", tapes.KINDS, lambda path: d.give(path, i + 1)))

    def on_button(ev):
        if ev.kind == "release":
            return False
        if ev.button in ("LEFT", "RIGHT") and at + 1 in have:
            d.tune_given(at + 1, 1 if ev.button == "RIGHT" else -1)
        elif ev.button == "X" and ev.kind == "press" and at + 1 in have:
            d.take_given(at + 1)
        elif ev.button == "START" and ev.kind == "press":
            d.toggle(False)
        else:
            return False
        return True
    return Sheet(List(rows, index=at, on_change=set_at, on_select=go), title="Recordings in the drone",
                  hints="A choose   <> its note   X take out   B back", on_button=on_button)


@component
def Tables(d):
    """The wavetables the track's sound plays, one for each of its three waves."""
    app, v = use_app(), d.voice
    use_watch(lambda: d.version)
    at, set_at = use_state(0)
    level = [d.studio.at(v.sound, f"{o}_level") for o in tables.OSCS]

    def named(k, o, own):
        if d.studio.at(v.sound, f"{o}_type") > .5 and tables.recorded(v.tables, k):
            return Path(next(g["path"] for g in tables.rest(v.tables)["samples"] if g["n"] == k + 1)).stem
        return tables.name_of(own) if own else "the usual waves"
    rows = [(f"{o.upper()}  {named(k, o, own)}", f"{x * 100:.0f}%" if d.studio.there(v.sound, k) else "silent")
            for k, (o, own, x) in enumerate(zip(tables.OSCS, v.tables, level))]

    def go(i):
        app.push(Files(d, f"A wavetable for {tables.OSCS[i].upper()}", tables.KINDS, lambda path: d.give_table(path, i)))

    def on_button(ev):
        if ev.kind == "release":
            return False
        if ev.button in ("LEFT", "RIGHT"):
            x = min(1.0, max(0.0, round(level[at] + (.05 if ev.button == "RIGHT" else -.05), 2)))
            d.become(v, {**v.sound, f"{tables.OSCS[at]}_level": x}, "loudness", merge=("table", v.i, at))
        elif ev.button == "X" and ev.kind == "press" and v.tables[at]:
            d.take_table(at)
        elif ev.button == "START" and ev.kind == "press":
            d.toggle(False)
        else:
            return False
        return True
    return Sheet(List(rows, index=at, on_change=set_at, on_select=go), title="Wavetables",
                  hints="A choose a file   <> loudness   X take out   B back", on_button=on_button)


@component
def Effects(d):
    """Akai effects and their programs, one to go after this track."""
    app, v = use_app(), d.voice
    rows = [("None", "", None, 0)] + [(q["name"], p.name, p.uid, n) for p in d.rack.all(True) for n, q in enumerate(p.programs)]
    at, set_at = use_state(next((i for i, x in enumerate(rows) if v.fx and x[2:] == (v.fx["uid"], v.fx["program"])), 0))

    def go(i):
        d.use_fx(v, rows[i][2], rows[i][3])
        app.pop()
    return Sheet(List([(x[0], x[1]) for x in rows], index=at, on_change=set_at, on_select=go), title=f"An effect after track {v.i + 1}",
                  hints="A put it there   B back   its dials are on Mix")


def songs(app) -> list:
    """The songs there are, the last one changed first: [(name, how it's kept)]."""
    kept = {f.stem: f.stat().st_mtime for f in app.projects_dir.glob("*.json")}
    loose = {f.stem: f.stat().st_mtime for f in app.autosave.dir.glob("*.json")}
    names = sorted({**loose, **kept}, key=lambda n: -max(kept.get(n, 0), loose.get(n, 0)))
    return [(n, "not saved yet" if n not in kept else "with changes not saved" if loose.get(n, 0) > kept[n] else "") for n in names]


@component
def Songs(d):
    app = use_app()
    rows, set_rows = use_state(lambda: songs(app))         # as they were when it opened: saving one meanwhile doesn't move them
    at, set_at = use_state(0)

    def go(i):
        name = rows[i][0]
        d.stop()
        app.autosave.save()                     # what's open now can be come back to, and may be what's asked for
        app.autosave.settle()
        kept = app.projects_dir / f"{name}.json"
        if kept.is_file():
            app._load_guarded(kept)
        auto = app.autosave.newer_than(kept)
        if auto is not None:
            app.project_name = name
            app.autosave.recover(auto)
        app.pop()
        app.pop()

    def gone(name):
        delete_song(d, name)
        left = songs(app)
        set_rows(left)
        set_at(max(0, min(at, len(left) - 1)))

    def on_button(ev):
        if ev.button != "X" or ev.kind != "press" or not rows:
            return False
        name = rows[at][0]
        app.push(Sure(f"Delete {name}?", "it's open: an empty song takes its place" if name == app.project_name else "it can't be brought back",
                      "Delete it", lambda: gone(name)))
        return True
    return Sheet(List(rows or [("No songs kept yet", "")], index=at, on_change=set_at, on_select=go if rows else lambda i: app.pop()),
                 title="Open a song", hints="A open   X delete   B back" if rows else "B back", on_button=on_button)


@component
def Sure(title, under, yes, do):
    """Asks before something that can't be undone. It starts on no."""
    app = use_app()
    at, set_at = use_state(0)

    def go(i):
        app.pop()
        if i:
            do()
    return Sheet(List([("Keep it", ""), (yes, "")], index=at, on_change=set_at, on_select=go), title=title, under=under, hints="A choose   B back")


def delete_song(d, name: str) -> None:
    """Take a song off the card, and what's not saved of it. If it's what's open, an empty one is there instead."""
    app = d.app
    app.autosave.settle()
    try:
        for path in (app.projects_dir / f"{name}.json", app.autosave.path(name)):
            path.unlink(missing_ok=True)
    except OSError as exc:
        app.toast(f"It couldn't be deleted: {exc}", 5)
        return
    if app.settings.get("open_unsaved") == name:
        app.settings["open_unsaved"] = None
    if app.project_name == name:
        d.fresh()
        untouched(app, "New song")
    app.toast(f"Deleted {name}")


def untouched(app, name: str) -> None:
    """What's open is a song nobody's changed yet: it's not kept until somebody does."""
    app.history.clear()
    app.project_name = unused(app, name)
    app.autosave.dirty = False


MENU_TABS = ("Track", "Song", "Files", "Prismo")


@component
def Settings(d):
    """MENU: L1 and R1 go between its tabs, left and right change a line, A does it."""
    app = use_app()
    use_watch(lambda: (d.version, app.history.undo_label, app.history.redo_label, app.project_name))
    tab, set_tab = use_state(0)
    at, set_at = use_state(0)
    v = d.voices[min(d.col, 6)]

    def key(by):
        d.change("key", lambda: d.key, lambda x: setattr(d, "key", x), (d.key + by) % 12, ("key",))

    def scale(by):
        d.change("scale", lambda: d.scale, lambda x: setattr(d, "scale", x), (d.scale + by) % len(SCALES), ("scale",))

    def tempo(by):
        d.change("tempo", lambda: d.music.transport.bpm, d.music.set_bpm, min(180.0, max(60.0, d.music.transport.bpm + by)), ("tempo",))

    def follow(_by):
        d.follows = not d.follows

    def leave(fn):
        def go():
            app.pop()
            fn()
        return go

    def new():
        app.autosave.save()                     # what's open now can be come back to
        d.fresh()
        untouched(app, "New song")
        app.pop()

    def demo():
        app.autosave.save()
        starter.write(d)
        untouched(app, "Night bus")
        app.pop()

    def test():
        check.start(d, unused(app, check.NAME))

    def opened(path):
        app.pop()
        open_set(d, path)

    def sound(fn):
        def go():
            d.col = v.i
            fn()
        return go

    def instrument(path):
        got = d.bring_instrument(path)
        if len(got) > 1:
            app.push(Sounds(d, got))
        elif got:
            if v.source != got[0][2]["source"]:
                values, source = d.sound_of(got[0])
                d.become(v, values, f"to {got[0][1]}", name=got[0][1], group=got[0][0], edited=False, source=source)
                d.view = d.view if d.view in d.views(v) else d.views(v)[0]
            app.pop()

    def effects():
        if d.rack.all(True):
            app.push(Effects(d))
        else:
            app.toast("Put MPC plugins in user/VST2 Plugins" if d.rack.known.is_set() else "Still looking at the plugins", 5)
    track = [("Sounds", v.name, sound(lambda: app.push(Sounds(d))), None),
             ("A SoundFont, SFZ or MPC kit" if v.drums else "A SoundFont, SFZ or MPC program", "", sound(lambda: app.push(Files(d, "An instrument", instruments.KINDS, instrument))), None),
             *([("Recordings in the drone", f"{len(models.given(v.source))} of {models.TAKES[v.model]}", sound(lambda: app.push(Given(d))), None)]
               if v.model in models.TAKES else []),
             *([("Wavetables", ", ".join(tables.name_of(x) for x in v.tables[:3] if x) or "the usual waves", sound(lambda: app.push(Tables(d))), None)]
               if not v.drums and not v.source else []),
             *([] if v.drums else [("A recording of yours", "WAV, FLAC, MP3 or OGG", sound(lambda: app.push(Files(d, "A recording", tapes.KINDS, d.bring))), None),
                                   ("Unfreeze it" if v.frozen else "Freeze it", "plays live again" if v.frozen else "for less work",
                                    sound(leave(lambda: d.thaw(v) if v.frozen else d.freeze(v))), None)]),
             *([("An Akai effect", v.fx["name"] if v.fx else "none", sound(effects), None)] if not v.drums and (v.fx or flags.on(app, flags.AKAI)) else []),
             ("Surprise me", "a new sound, by chance", sound(leave(d.surprise)), None),
             *([] if v.drums else [("Keep this sound", "", sound(lambda: app.push(TextEntry("Keep this sound", v.name if v.group == "Yours" else f"{v.name} 2", d.keep))), None)])]
    song = [("Key", NOTES[d.key], lambda: key(1), key), ("Scale", SCALES[d.scale][0], lambda: scale(1), scale),
            ("Tempo", f"{d.music.transport.bpm:.0f}", lambda: tempo(1), tempo),
            ("Undo", app.history.undo_label or "nothing", app.undo, None), ("Redo", app.history.redo_label or "nothing", app.redo, None),
            *([("The test song", "plays, and notes what it costs", leave(test), None)] if flags.on(app, flags.TEST_SONG) else [])]
    files = [("Save the song", app.project_name, lambda: app.push(TextEntry("Save as", app.project_name, app.save)), None),
             ("Open a song", "", lambda: app.push(Songs(d)), None), ("New song", "", new, None), ("The song it came with", "", demo, None),
             ("Make a WAV", "the whole song", leave(lambda: render(d)), None),
             ("Open in Prismo on a computer", "makes a .prismo", leave(lambda: to_prismo(d)), None),
             ("Open a set from Prismo", "a .prismo", lambda: app.push(Files(d, "A set from Prismo", (".prismo",), opened)), None)]
    prismo = [("What the buttons do", "", lambda: app.push(Guide()), None),
              ("Grid and Notes follow the music", "yes" if d.follows else "no", lambda: follow(1), follow),
              ("MIDI and the rest", "", app.open_menu, None), ("Early features and testing", "", lambda: app.push(Extras()), None),
              ("Quit", "", app.quit, None)]
    rows = (track, song, files, prismo)[tab]
    at = min(at, len(rows) - 1)

    def on_button(ev):
        if ev.kind == "release":
            return False
        if ev.button in ("L1", "R1"):
            set_tab((tab + (1 if ev.button == "R1" else -1)) % len(MENU_TABS))
            set_at(0)
        elif ev.button in ("LEFT", "RIGHT") and rows[at][3]:
            rows[at][3](1 if ev.button == "RIGHT" else -1)
        elif ev.button == "START" and ev.kind == "press":
            d.toggle(False)
        else:
            return False
        return True
    return Sheet(List([(r[0], f"\u2190   {r[1]}   \u2192" if r[3] and i == at else r[1]) for i, r in enumerate(rows)], index=at, on_change=set_at,
                      on_select=lambda i: rows[i][2]()),
                 title=v.name if tab == 0 else app.project_name, under=f"track {v.i + 1}" if tab == 0 else "", tabs=MENU_TABS, tab=tab,
                 tint=v.tint if tab == 0 else WHITE, hints="A choose" + ("   <> change" if rows[at][3] else "") + "   L1R1 more   B back", on_button=on_button)


def unused(app, name: str) -> str:
    """A name no song has, saved or not."""
    n, out = 2, name
    while (app.projects_dir / f"{out}.json").exists() or app.autosave.path(out).exists():
        out, n = f"{name} {n}", n + 1
    return out


def open_set(d, path) -> None:
    app = d.app
    d.stop()
    app.autosave.save()
    was, dirty = app._doc(), app.autosave.dirty
    try:
        lost = set_reader.read(d, path)
    except Exception as exc:  # a set may be wrong in any way, and what's open mustn't suffer for it
        log.warning("set: %s: %r", path.name, exc)
        with app.history.paused():
            for key, (_dump, load) in app._project_parts.items():
                load(was[key])
        app.history.clear()                     # (what it would undo was the song before it was put back)
        app.autosave.dirty = dirty
        app.toast(f"That set can't be opened: {exc}" if isinstance(exc, (OSError, ValueError)) else "That set can't be opened: it's damaged", 5)
        return
    app.history.clear()
    app.project_name = unused(app, path.stem)
    d.touch()
    app.toast(f"Opened {path.stem}" + (f" (without {', '.join(lost)})" if lost else ""), 6)


def render(d) -> None:
    """The whole song into a WAV, faster than it plays."""
    d.stop()
    d.app.toast("Making the WAV...", 30)
    d.outlet.stand_aside(True)

    def done(result):
        d.outlet.stand_aside(False)
        d.app.toast(f"Made {Path(result[0]).name} in user/bounces" if result and not isinstance(result, BaseException) else "The WAV couldn't be made", 5)
    d.seq.song_mode = True
    for t in d.seq.tracks:
        t.mute = False                          # as the song has it: not as the part on screen does, or a toy
    try:
        d.music.bounce(background=True, done=done, tail=4.0)       # (it plays a copy, taken now)
    except BaseException:
        d.outlet.stand_aside(False)
        raise
    finally:
        d.seq.song_mode = False
        d.sync()


def to_prismo(d) -> None:
    folder = d.app.user_dir / "prismo"
    folder.mkdir(parents=True, exist_ok=True)
    write = None

    def done() -> None:
        try:
            path, lost = write()
        except OSError as exc:
            d.app.toast(f"It couldn't be written: {exc}", 5)
            return
        finally:
            d.writing = None
        d.app.toast(f"Made {path.name} in user/prismo" + (f" (without {', '.join(lost)})" if lost else ""), 6)
    if d.writing:
        d.app.toast("It's still making the last one", 3)
        return
    try:
        write = set_writer.ready(d, folder / f"{d.app.project_name}.prismo")
    except OSError as exc:
        d.app.toast(f"It couldn't be written: {exc}", 5)
        return
    if past.size(d.past_dir, d.past, d.past_from) <= past.SOON:
        done()
        return
    d.app.toast("Making it. It has a long history, so this takes a while...", 60)
    d.writing = threading.Thread(target=done, name="prismo-set", daemon=True)
    d.writing.start()
