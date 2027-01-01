# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""Songs and sounds that go to the DAW and come back as they were.
make test        (in pocket/)
"""
import ctypes
import json
import math
import time
import tracemalloc
import unittest
import zipfile
from pathlib import Path
from unittest import mock

from playing import ROOT, Playing, render   # it says where the app is, so it comes first


import band
import kits
import menu
import models
import past
import player
import set_reader
import set_writer
import tables


class Daw(Playing):
    def test_a_set_for_prismo(self):
        d = self.d
        path, lost = set_writer.save(d, Path(self.tmp.name) / "x.prismo")
        doc = json.loads(path.read_text())
        self.assertEqual(lost, [])
        bent = [n for t in doc["tracks"] for c in t["clips"] for n in c["notes"] if "touch" in n]
        self.assertTrue(any(n["touch"]["bend"][0]["value"] == -5 for n in bent))
        self.assertEqual([t["kind"] for t in doc["tracks"]], ["instrument"] * 8 + ["return"] * 2)
        ids = [t["id"] for t in doc["tracks"]] + [c["id"] for t in doc["tracks"] for c in t["clips"]]
        self.assertEqual(len(ids), len(set(ids)))
        self.assertGreater(doc["next_id"], max(ids))
        kick = doc["tracks"][0]["clips"]
        self.assertEqual(kick[0]["start"], 32.0)             # it comes in with the third part
        self.assertEqual([n["start"] for n in kick[0]["notes"]][:4], [0, 2, 4, 6])
        for t in doc["tracks"]:
            for a in t["automation"]:
                beats = [p["beat"] for p in a["points"]]
                self.assertEqual(beats, sorted(beats))
            for c in t["clips"]:
                self.assertTrue(all(0 <= n["start"] < c["length"] and n["length"] > 0 for n in c["notes"]))

    def test_what_came_before_goes_along(self):
        """A set's versions and steps aren't for here, but they're in the file again when it's made a set again."""
        d, home = self.d, Path(self.tmp.name)
        path, _lost = set_writer.save(d, home / "x.prismo")
        doc = json.loads(path.read_text())
        self.assertNotIn("history", doc)
        before = {"saved": "eJw=", "versions": [{"when": 5, "name": "Before the é", "patch": None}], "undo": []}
        path.write_text(json.dumps({**doc, "history": before}))
        self.assertEqual(set_reader.read(d, path), [])
        self.app.save("Carried on")
        path.unlink()                                                    # the set it was needn't be there any more
        set_reader.read(d, set_writer.save(d, home / "other.prismo")[0])
        again = json.loads(set_writer.save(d, home / "y.prismo")[0].read_text())
        self.assertEqual(again["history"], before)
        bare = home / "bare.prismo"
        bare.write_text(json.dumps(doc))
        set_reader.read(d, bare)
        self.assertNotIn("history", json.loads(set_writer.save(d, home / "z.prismo")[0].read_text()), "nor is it another song's")
        self.app.load(self.app.projects_dir / "Carried on.json")
        again = json.loads(set_writer.save(d, home / "y.prismo")[0].read_text())
        self.assertEqual(again["history"], before, "it's with the song, however that's opened")
        for f in d.past_dir.iterdir():
            f.unlink()
        self.assertIn("its history", set_writer.save(d, home / "y.prismo")[1])

    def test_a_long_history_isnt_read(self):
        """Only the song is, however much there is after it; and that's copied beside it, and goes back as it was."""
        d, home = self.d, Path(self.tmp.name)
        path, _lost = set_writer.save(d, home / "long.prismo")
        song = json.dumps(json.loads(path.read_text()), indent=2)
        line = '      {"did":"Turn it","to":"","patch":{"is":"%s"}}' % ("x" * 1_000_000)
        tail = '{\n    "saved": "eJw=",\n    "undo": [\n' + ",\n".join([line] * 30) + "\n    ]\n  }\n}"
        path.write_text(song[:-2] + ',\n  "history": ' + tail)
        self.assertGreater(len(tail), past.SOON)
        tracemalloc.start()
        self.assertEqual(set_reader.read(d, path), [])
        most = tracemalloc.get_traced_memory()[1]
        tracemalloc.stop()
        self.assertLess(most, 12_000_000)
        # Over the file it came from, as good as over another.
        again, lost = set_writer.save(d, path)
        self.assertEqual(lost, [])
        self.assertTrue(again.read_text().endswith(tail))
        self.assertEqual(json.loads(again.read_text())["history"], json.loads(tail[:-2]))
        # Closed before it was copied, it's taken from where it was.
        for f in d.past_dir.iterdir():
            f.unlink()
        self.assertTrue(set_writer.save(d, home / "z.prismo")[0].read_text().endswith(tail))
        d.load(d.to_dict())
        for _ in range(100):
            if list(d.past_dir.glob("*.past")):
                break
            time.sleep(.05)
        path.unlink()
        self.assertEqual(set_writer.save(d, home / "z.prismo")[1], [])
        # Cut short, or with its parts in another order, it's read as any other.
        path.write_text(song[:-2] + ',\n  "history": ' + tail[:5000])
        self.assertRaises(ValueError, set_reader.read, d, path)
        with path.open("r+b") as f:
            f.truncate(past.BIG + 1)
        with self.assertRaisesRegex(ValueError, "too big for here"):
            set_reader.read(d, path)
        doc = json.loads(song)
        path.write_text(json.dumps({"version": doc.pop("version"), "history": {"saved": "eJw="}, **doc}, indent=2))
        self.assertEqual(set_reader.read(d, path), [])
        self.assertEqual(json.loads(set_writer.save(d, path)[0].read_text())["history"], {"saved": "eJw="})

    def test_histories_nobody_needs_are_tidied_away(self):
        d, home = self.d, Path(self.tmp.name)
        tidy = lambda: past.tidy(d.past_dir, home, home)
        later = mock.patch.object(past, "_used", set())          # as if Prismo had been closed and opened
        path, _lost = set_writer.save(d, home / "a.prismo")
        song = json.dumps(json.loads(path.read_text()), indent=2)
        whole = song[:-2] + ',\n  "history": {\n    "saved": "' + "eJw=" * 1_000_000 + '"\n  }\n}'
        path.write_text(whole)
        set_reader.read(d, path)
        copy = d.past_dir / f"{d.past}.past"
        self.assertEqual(tidy(), [])                             # it's open
        with later:
            # A song has it: kept, deleted but in the trash, or in a bundle.
            kept = home / "song.json"
            kept.write_text(json.dumps(d.to_dict()))
            self.assertEqual(tidy(), [])
            (home / ".trash").mkdir()
            kept = kept.rename(home / ".trash" / "1_song.json")
            self.assertEqual(tidy(), [])
            with zipfile.ZipFile(home / "b.zip", "w", zipfile.ZIP_DEFLATED) as z:
                z.write(kept, "project.json")
            kept.unlink()
            self.assertEqual(tidy(), [])
            (home / "b.zip").write_bytes(b"cut short")           # there's no telling
            self.assertEqual(tidy(), [])
            (home / "b.zip").unlink()
            # Its set is gone, or isn't the same in the middle, where its name doesn't tell.
            path.unlink()
            self.assertEqual(tidy(), [])
            middle = len(whole) - 2_000_000
            path.write_text(whole[:middle] + "x" + whole[middle + 1:])
            self.assertEqual(past._name(path, past.split(path)[1]), d.past)
            self.assertEqual(tidy(), [])
            self.assertTrue(copy.exists())
            # It's all in the set, and no song's: this and what was left of another try can go.
            path.write_text(whole)
            copy.with_suffix(".part").write_bytes(copy.read_bytes()[:5000])
            self.assertEqual(sorted(tidy()), [f"{d.past}.part", f"{d.past}.past"])
            self.assertEqual(path.read_text(), whole)
            # Opened again, it's copied again.
            set_reader.read(d, path)
            self.assertTrue(copy.exists())
            self.assertEqual(tidy(), [])

    def test_the_effects_go_to_the_daw_and_back_as_they_are(self):
        d = self.d
        d.page, d.col = band.MIX, 7
        for i, x in enumerate((1.0, .8, .3, .6)):
            d._turn_mix(0, i, x)
        d.params.set("room_bus.level", -21)
        was = {k: x for k, x in d.params.to_dict().items() if k.partition(".")[0] in ("echo", "room", "glue", "ceiling")}
        path, _lost = set_writer.save(d, Path(self.tmp.name) / "x.prismo")
        doc = json.loads(path.read_text())
        chain = {x["kind"]: x["params"] for t in [*doc["tracks"], doc["master"]] for x in t["devices"]}
        self.assertTrue({"delay", "hall", "comp", "limiter"} <= set(chain))
        self.assertEqual([len(chain[k]) for k in ("delay", "hall", "comp", "limiter")], [11, 11, 11, 3])
        self.assertAlmostEqual(chain["delay"][6], 12 / 15, 5)                    # two beats, as the DAW counts them
        self.assertAlmostEqual(chain["comp"][1], (10 + .6 * 14) / 60, 5)         # its threshold goes down as it's turned up
        set_reader.read(d, path)
        for k, x in was.items():
            self.assertAlmostEqual(d.params[k].value, x, delta=max(.001, abs(x) * .001), msg=k)
        self.assertEqual(d.params["room_bus.level"].value, -21)

    def test_a_song_from_before_keeps_its_echo_and_room(self):
        """Songs from when these were Pocketry's effects: the dials are where they were, and its levels are matched."""
        d = self.d
        self.app.save("Before")
        path = self.app.projects_dir / "Before.json"
        doc = json.loads(path.read_text())
        del doc["desk"]["effects"]
        old = doc["parameters"]
        for k in [k for k in old if k.partition(".")[0] in ("echo", "room", "glue", "ceiling")]:
            del old[k]
        old.update({"echo.mix": 1, "echo.sync": 6, "echo.feedback": .63, "echo.tone": 2600, "echo.pingpong": 1, "echo.time": 350,
                    "room.mix": 1, "room.size": .5, "room.damp": .5, "room.predelay": 24, "glue.threshold": -17, "glue.ratio": 2,
                    "glue.attack": 22, "glue.release": 160, "glue.makeup": 4.5, "ceiling.ceiling": -.8,
                    "echo_bus.level": -5, "room_bus.level": -4})
        path.write_text(json.dumps(doc))
        for _ in range(2):                                   # and once it's saved again it's left as it is
            self.app.load(path)
            d.page, d.col = band.MIX, 7
            self.assertEqual([round(q.at, 3) for q in d._mix_dials(0)], [.2, .7, .5, .5])
            self.assertEqual((d.params["echo_bus.level"].value, d.params["room_bus.level"].value), (-6.5, -18))
            self.app.save("Before")

    def test_a_drones_recordings_go_to_the_daw_and_back(self):
        d, v = self.drone()
        d.give(self.wav("Bell C4", 261.63), 2)
        d.page = band.CLOSE
        self.press("A")
        was = json.loads(json.dumps(v.source)), dict(v.sound)
        folder = Path(self.tmp.name) / "there"
        folder.mkdir()
        path, lost = set_writer.save(d, folder / "Hum.prismo")
        self.assertFalse([x for x in lost if "sound" in x], lost)
        inst = next(t["instrument"] for t in json.loads(path.read_text())["tracks"] if t["instrument"].get("model") == "drone")
        self.assertEqual(inst["samples"], [{"n": 2, "path": "Recordings/Bell C4.wav", "note": 60.0}])
        self.assertTrue((folder / "Recordings" / "Bell C4.wav").is_file())
        self.assertEqual(set_reader.read(d, path), [])
        back = next(x for x in d.voices if x.model == "drone")
        self.assertEqual((back.source, back.sound), was)
        self.assertGreater(self.engine.readout(self.engine.slot(back.slot).index, 11), .5)
        (folder / "Recordings" / "Bell C4.wav").unlink()        # gone: it opens all the same, and says so
        self.assertEqual(set_reader.read(d, path), ["Bell C4.wav"])

    def test_tables_go_to_the_daw_and_back(self):
        d, v = self.d, self.d.voices[1]
        d.become(v, {**self.BARE, "b_level": .5}, "own", own=(None, self.table("Bee"), None))
        d.become(d.voices[2], self.BARE, "own", own=(self.table("Ay"), None, None))
        for col in (1, 2):
            d.col, d.page = col, band.CLOSE
            self.press("A")
        path, _lost = set_writer.save(d, Path(self.tmp.name) / "Own.prismo")
        doc = json.loads(path.read_text())
        got = [t["instrument"] for t in doc["tracks"] if t["instrument"].get("drawn") or t["instrument"].get("others")]
        self.assertEqual([(i.get("drawn"), i.get("others")) for i in got], [(None, [self.table("Bee"), None]), (self.table("Ay"), None)])
        self.assertEqual(set_reader.read(d, path), [])
        self.assertEqual([x.tables for x in d.voices[1:3]], [(None, self.table("Bee"), None), (self.table("Ay"), None, None)])
        first = next(t for t in doc["tracks"] if t["instrument"].get("others"))
        first["instrument"].update(drawn=[.5] * 32 + [-.5] * 32, others=["w1.broken", None], samples=[{"n": 3, "path": "x.wav", "note": 60}])      # one drawing, as they first were
        path.write_text(json.dumps(doc))
        self.assertEqual(set_reader.read(d, path), [f"one of {first['name']}'s wavetables", "x.wav"])
        self.assertEqual((tables.name_of(v.tables[0]), v.tables[1:3]), ("Drawn", (None, None)))

    def daw_only(self, path="Recordings/Choir.wav"):
        """What a sound from the DAW can have besides its tables."""
        return {"samples": [{"n": 1, "path": path, "note": 57.0}], "shapes": [{"lfo": 2, "points": [0.0, 1.0, -0.25]}],
                "morphs": [{"n": 2, "table": self.table("Bells")}]}

    def test_all_of_a_daws_sound_goes_there_and_back(self):
        d, v = self.d, self.d.voices[1]
        d.become(v, {**self.BARE, "a_type": 2.0, "b_level": .5, "b_morph": .5, "lfo2_shape": 7.0, "lfo2_fast": 1.0}, "own", own=(None, self.table("Bee"), None))
        d.col, d.page = 1, band.CLOSE
        self.press("A")
        away = Path(self.tmp.name) / "away"
        (away / "Recordings").mkdir(parents=True)
        self.wav("Choir").rename(away / "Recordings" / "Choir.wav")
        path, _lost = set_writer.save(d, away / "Song.prismo")
        doc = json.loads(path.read_text())
        sound = lambda doc: next(t["instrument"] for t in doc["tracks"] if t["instrument"].get("others"))
        sound(doc).update(self.daw_only())
        path.write_text(json.dumps(doc))
        self.assertEqual(set_reader.read(d, path), [])
        self.assertEqual(tables.name_of(v.tables[1]), "Bee")
        self.assertTrue(tables.recorded(v.tables, 0) and not tables.recorded(v.tables, 1))
        self.assertLessEqual(render(self.engine, 4), 1.0)
        # Turned here, kept as a song of ours, and opened again: all of it's still there.
        d.become(v, {**v.sound, "f1_cutoff": 900.0}, "turned")
        self.app.save("Kept")
        d.fresh()
        self.app.load(self.app.projects_dir / "Kept.json")
        home = Path(self.tmp.name) / "home"
        home.mkdir()
        back, lost = set_writer.save(d, home / "Song.prismo")
        got = sound(json.loads(back.read_text()))
        self.assertEqual((lost, {k: got[k] for k in tables.REST}, got["others"]), ([], self.daw_only(), sound(doc)["others"]))
        self.assertTrue((home / "Recordings" / "Choir.wav").is_file())
        values = dict(got["values"])
        self.assertEqual([values[k] for k in ("a_type", "b_morph", "lfo2_shape", "lfo2_fast", "f1_cutoff")], [2.0, .5, 7.0, 1.0, 900.0])

    def test_all_of_a_daws_sound_stays_with_it(self):
        d, v = self.d, self.d.voices[1]
        d.col = 1
        own = tables.with_rest((self.table("Ay"), None, None), self.daw_only())
        d.become(v, {**self.BARE, "a_type": 1.0}, "own", own=own)
        d.keep("Mine")
        d.use(d.voices[2], "Mine", "Yours")
        self.assertEqual(d.voices[2].tables, own)
        d.corners[1] = ("Mine", dict(v.sound), own)
        d.load(json.loads(json.dumps(d.to_dict())))
        self.assertEqual((v.tables, d.corners[1][2]), (own, own))
        self.app.push(menu.Tables(d))
        self.frames(1)
        self.app._draw(time.monotonic())
        d.give_table(self.table_file("New"), 2)                    # another wave's table leaves it be
        self.assertEqual((tables.name_of(v.tables[2]), tables.rest(v.tables)), ("New", self.daw_only()))
        self.app.undo()
        self.assertEqual(v.tables, own)
        d.use(v, "Glass keys", "Keys")                             # and another sound hasn't got it
        self.assertEqual(v.tables, tables.NONE)

    def test_what_makes_no_sense_isnt_kept(self):
        bad = {"samples": [{"n": 4, "path": "x", "note": 60}, {"n": 1}, 3], "shapes": [{"lfo": 0, "points": [0, 1]}, {"lfo": 1, "points": [0, 9]}, {"lfo": 1, "points": "no"}],
               "morphs": [{"n": 1, "table": "w1.zz"}], "else": [1]}
        self.assertEqual(tables.with_rest(tables.NONE, bad), tables.NONE)
        for x in ("{", 4, "[1]", None):
            self.assertEqual(tables.clean([None, None, None, x]), tables.NONE)

    def test_a_recording_that_isnt_there_is_still_looked_for(self):
        d, v = self.d, self.d.voices[1]
        d.become(v, {**self.BARE, "a_type": 1.0}, "own", own=(self.table(), None, None))
        d.col, d.page = 1, band.CLOSE
        self.press("A")
        path, _lost = set_writer.save(d, Path(self.tmp.name) / "Song.prismo")
        doc = json.loads(path.read_text())
        next(t for t in doc["tracks"] if t["instrument"].get("drawn"))["instrument"].update(self.daw_only("Recordings/Gone.wav"))
        path.write_text(json.dumps(doc))
        self.assertEqual(set_reader.read(d, path), ["Gone.wav"])
        path, _lost = set_writer.save(d, path)
        got = next(t["instrument"] for t in json.loads(path.read_text())["tracks"] if t["instrument"].get("samples"))
        self.assertEqual(got["samples"], self.daw_only("Recordings/Gone.wav")["samples"])

    def daw_set(self, *tracks):
        """A set as the DAW writes one: (name, instrument, keys), a key a beat, over a bar."""
        out = Path(self.tmp.name) / "set" / "From there.prismo"
        out.parent.mkdir(exist_ok=True)
        note = lambda i, k: {"key": k, "start": float(i % 4), "length": .9, "velocity": .8}
        out.write_text(json.dumps({"version": 3, "tempo": 120, "tracks": [
            {"id": n + 1, "name": name, "kind": "instrument", "instrument": i, "volume": -6.0,
             "clips": [{"id": 50 + n, "start": 0.0, "length": 4.0, "notes": [note(k, x) for k, x in enumerate(keys)]}]}
            for n, (name, i, keys) in enumerate(tracks)]}))
        return out

    def test_the_daws_soundfonts_play_here_and_go_back(self):
        import test_instruments as ti
        d = self.d
        home = Path(self.tmp.name) / "set"
        (home / "Samples").mkdir(parents=True)
        ti.font(home / "Samples" / "Box.sf2")
        font = lambda preset, name, values=(): {"kind": "font", "path": "/Users/me/Box.sf2", "preset": preset, "name": name, "values": list(values)}
        path = self.daw_set(("Halves", font("0:0", "Two halves", [["amp_attack", .25], ["polyphony", 96.0]]), [60, 72]),
                            ("Beat", font("128:0", "Kit"), [36, 38, 57, 90]))
        self.assertEqual(set_reader.read(d, path), ["some of Kit's drums"])
        v = d.voices[1]
        self.assertEqual((v.name, v.source["preset"], v.sound["amp_attack"]), ("Two halves", "0:0", .25))
        self.assertNotEqual(v.sound.get("polyphony"), 96.0)
        self.assertEqual(d.voices[0].source["preset"], "128:0")
        on = [i for i, t in enumerate(d.voices[0].lanes) if any(st.on for st in t.steps)]
        self.assertEqual([kits.PADS[i] for i in on], ["Kick", "Snare", "Crash"])
        self.assertIn(("Box", "Two halves"), [(s[0], s[1]) for s in d.all_sounds()])
        self.engine.note_on(60, .9, slot=self.engine.slot(v.slot).index)
        self.assertGreater(render(self.engine, 60), .02)
        # And back: the file beside the set, each sound its own, the drums on the keys they had.
        there = Path(self.tmp.name) / "back" / "Again.prismo"
        there.parent.mkdir()
        _path, lost = set_writer.save(d, there)
        self.assertEqual(lost, [])
        doc = json.loads(there.read_text())
        fonts = {t["name"]: t for t in doc["tracks"] if t["instrument"]["kind"] == "font"}
        self.assertEqual({t["instrument"]["path"] for t in fonts.values()}, {"Samples/Box.sf2"})
        self.assertTrue((there.parent / "Samples" / "Box.sf2").is_file())
        self.assertEqual(dict(fonts["Two halves"]["instrument"]["values"])["amp_attack"], .25)
        keys = {n["key"] for name, t in fonts.items() if name != "Two halves" for c in t["clips"] for n in c["notes"]}
        self.assertEqual(keys, {36, 38, 49})
        self.assertEqual(set_reader.read(d, there), [])       # once more, both halves of the drums are one again
        self.assertEqual((d.voices[0].source["preset"], d.voices[1].name, d.voices[2].source), ("128:0", "Two halves", None))

    def test_an_sfz_goes_with_all_it_plays(self):
        import test_instruments as ti
        d, home = self.d, Path(self.tmp.name) / "lib"
        ti.wav(home / "Samples" / "a.wav", 200)
        (home / "programs").mkdir()
        (home / "programs" / "One.sfz").write_text('<control> default_path=../Samples/\n#include "more.txt"\n')
        (home / "programs" / "more.txt").write_text("<region> sample=a.wav pitch_keycenter=60\n")
        i = {"kind": "font", "path": str(home / "programs" / "One.sfz"), "preset": "", "name": "One", "values": []}
        path = self.daw_set(("One", i, [60, 64]))
        self.assertEqual(set_reader.read(d, path), [])
        for _ in range(2):                                    # again changes nothing
            set_writer.save(d, path)
            self.assertEqual(sorted(str(f.relative_to(path.parent)) for f in (path.parent / "Samples").rglob("*") if f.is_file()),
                             ["Samples/One/Samples/a.wav", "Samples/One/programs/One.sfz", "Samples/One/programs/more.txt"])
        # Gone from everywhere, it's said to be, and the notes are still here.
        gone = self.daw_set(("One", {**i, "path": "/nowhere/Two.sfz"}, [60, 64]))
        self.assertEqual(set_reader.read(d, gone), ["One's sound"])
        self.assertEqual(d.voices[1].name, "Glass keys")

    def test_a_fonts_own_vibrato_wheel_and_ways(self):
        import test_instruments as ti
        from pocketry.audio.host.midi import MidiMessage
        d, home = self.d, Path(self.tmp.name) / "lib"
        ti.wav(home / "a.wav", 400, seconds=2)
        ti.wav(home / "b.wav", 800, seconds=2)
        (home / "Reed.sfz").write_text("<global> sw_lokey=24 sw_hikey=25 sw_default=24\n"
                                       "<region> sample=a.wav sw_last=24 sw_label=Plain lfo01_freq=6 lfo01_pitch_oncc1=100\n"
                                       "<region> sample=b.wav sw_last=25 sw_label=Shaking lfo01_freq=6 lfo01_pitch=100\n")
        i = {"kind": "font", "path": str(home / "Reed.sfz"), "name": "Reed", "values": []}
        path = self.daw_set(("Reed", {**i, "preset": "24"}, [60]), ("Shaking", {**i, "preset": "25"}, [60]), ("Gone", {**i, "preset": "26"}, [60]))
        self.assertEqual(set_reader.read(d, path), ["Reed's way of playing"])
        self.assertEqual([v.source["preset"] for v in d.voices[1:4]], ["24", "25", ""])

        def spread(v):
            """How far its pitch goes, in cents, and about where it is."""
            slot = self.engine.slot(v.slot).index
            self.engine.reset()
            self.engine.note_on(60, .9, slot=slot)
            buf, left = (ctypes.c_float * 1024)(), []
            for _ in range(90):
                self.engine.render_f32(buf, 512)
                left += buf[0::2]
            left = left[4800:]
            ups = [i + a / (a - b) for i, (a, b) in enumerate(zip(left, left[1:])) if a < 0 <= b]
            hz = sorted(48000 * 8 / (b - a) for a, b in zip(ups, ups[8:]))
            return 1200 * math.log2(hz[-1] / hz[0]), hz[len(hz) // 2]
        self.assertLess(spread(d.voices[1])[0], 10)
        shaking, hz = spread(d.voices[2])
        self.assertGreater(shaking, 120)
        self.assertAlmostEqual(hz, 800, delta=60)
        d.audio.note_slot = d.voices[1].slot
        d.audio._midi_note(MidiMessage("cc", 0, 1, 127))
        self.assertGreater(spread(d.voices[1])[0], 120)

    # -- sets, there and back -----------------------------------------------------------------------------
    def notes(self):
        """Every note of the song as it plays: (track, key, step)."""
        d, out = self.d, set()
        at = 0.0
        for k, e in enumerate(d.seq.song):
            for v in d.voices:
                for lane in v.lanes:
                    got, _locks = set_writer.notes_of(d, v, lane, k, at)
                    out |= {(v.i, n["key"], round((at + n["start"]) * 8)) for n in got}
            at += d.seq.entry_beats(e)
        return out

    def test_a_set_comes_back(self):
        d = self.d
        d.use(d.voices[4], "Saxophone", "Real")
        d.col = 5
        d.bring(self.wav("Beat", 180, 1.6, hits=4))
        was, sounds = self.notes(), [(dict(v.sound), v.source) for v in d.voices]
        mix = {k: v for k, v in d.params.to_dict().items() if k.endswith(("_ch.level", "_ch.pan", "_ch.send_a"))}
        path, _lost = set_writer.save(d, Path(self.tmp.name) / "There.prismo")
        d.fresh()
        lost = set_reader.read(d, path)
        self.assertEqual(lost, [])
        self.assertEqual(self.notes(), was)
        self.assertEqual((d.key, player.SCALES[d.scale][0], d.music.transport.bpm), (9, "Minor", 104))
        for v, (sound, source) in zip(d.voices[1:], sounds[1:]):
            self.assertEqual(v.source and v.source.get("name", v.source.get("chops")), source and source.get("name", source.get("chops")), v.name)
            for k, x in sound.items():
                self.assertAlmostEqual(v.sound.get(k, x + 1), x, 3, (v.name, k))
        for k, x in mix.items():
            self.assertAlmostEqual(d.params[k].value, x, 1, k)
        locks = [st.locks for st in d.voices[3].lanes[0].pattern_steps(1) if st.locks]
        self.assertGreater(len(locks), 10)
        self.assertTrue(all("t3.f1_cutoff" in x for x in locks))

    def test_instruments_go_to_the_daw_and_back(self):
        d = self.d
        self.song()
        for v, (group, name) in zip(d.voices[1:], (("Strings", "Elven court"), ("Wind", "War horn"), ("Synth", "Plain digital"), ("Drone", "Monastery"))):
            d.use(v, name, group)
        d.become(d.voices[1], {**d.voices[1].sound, "shimmer": .9}, "shimmer")
        path = Path(self.tmp.name) / "Band.prismo"
        _path, lost = set_writer.save(d, path)
        self.assertFalse([x for x in lost if "sound" in x], lost)
        doc = json.loads(path.read_text())
        self.assertEqual(doc["version"], 3)
        got = [t["instrument"] for t in doc["tracks"] if t["instrument"]["kind"] == "model"]
        self.assertEqual(got[0], {"kind": "model", "model": "harp", "sound": "Elven court", "values": [["shimmer", .9]]})
        self.assertEqual(got[2], {"kind": "model", "model": "digital", "values": [["level", models.MODELS["digital"]["level"]]]})
        was = {v.model: dict(v.sound) for v in d.voices[1:5]}
        self.assertEqual(set_reader.read(d, path), [])
        self.assertEqual({v.model: v.sound for v in d.voices[1:] if v.model}, was)

    def test_a_song_of_the_daws(self):
        """What the DAW saves now: one of its own synth sounds by name, an instrument, and one that's no use here."""
        def track(i, name, instrument):
            return {"id": i, "name": name, "kind": "instrument", "instrument": instrument, "volume": -6.0, "pan": 0.0,
                    "clips": [{"id": 10 + i, "name": "", "start": 0.0, "length": 4.0, "notes": [{"key": 60, "start": 0.0, "length": 1.0, "velocity": .8}]}]}
        path = Path(self.tmp.name) / "Daw.prismo"
        path.write_text(json.dumps({"version": 3, "name": "Daw", "tempo": 100.0, "tracks": [
            track(1, "Low", {"kind": "prism", "patch": "Round bass", "values": []}),
            track(2, "Horn", {"kind": "model", "model": "carnyx", "sound": "War horn", "values": [["growl", 9.0], ["nothing", 1.0]]}),
            track(3, "Robot", {"kind": "model", "model": "vocoder", "values": []})]}))
        d = self.d
        self.assertEqual(set_reader.read(d, path), ["Robot's sound"])
        low, horn = d.voices[1:3]
        round_bass = next(x for _g, n, x in d.sounds if n == "Round bass")
        self.assertAlmostEqual(d.studio.at(low.sound, "out_gain"), d.studio.at(round_bass, "out_gain"), places=3)
        self.assertEqual((horn.model, horn.name, horn.sound["growl"]), ("carnyx", "War horn", 1.0))

    def test_prismos_own_example_opens(self):
        for bad in ("[]", "{}", '{"version": 9, "tracks": []}', '{"version": 2, "tracks": []}'):
            f = Path(self.tmp.name) / "bad.prismo"
            f.write_text(bad)
            with self.assertRaises(ValueError):
                set_reader.read(self.d, f)

    def test_the_village_fair_is_all_here(self):
        self.assertEqual(set_reader.read(self.d, ROOT.parent / "daw" / "examples" / "village-fair.prismo"), [])
        self.assertEqual([v.model for v in self.d.voices[1:]], ["harp", "shawm", "gurdy", "field", "carnyx", "moo"])
        self.assertEqual(self.d.pump, 0)              # nothing in it makes room for the kick

    def test_the_pump_goes_to_the_daw_and_back_and_is_undone(self):
        d = self.d
        d.set_pump(.3)
        d.params.set("t4_ch.duck", 9.0)
        ducks = {f"{s}.duck": d.params[f"{s}.duck"].value for s in ("t1_ch", "t2_ch", "t3_ch", "t4_ch", "room_bus")}
        path, _lost = set_writer.save(d, Path(self.tmp.name) / "p.prismo")
        self.app.history.clear()
        d.page = band.SONG
        for x in (.8, .85, .9):
            d.turn(3, x)
        self.assertNotAlmostEqual(d.params["t4_ch.duck"].value, 9.0)
        self.app.undo()
        self.assertAlmostEqual(d.pump, .3)
        for pid, x in ducks.items():
            self.assertAlmostEqual(d.params[pid].value, x, 3)
        self.app.redo()
        self.assertAlmostEqual(d.pump, .9)
        set_reader.read(d, path)
        for pid, x in ducks.items():
            self.assertAlmostEqual(d.params[pid].value, x, 3, pid)


if __name__ == "__main__":
    unittest.main()
