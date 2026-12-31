# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 River Gleichsner and the Prismo contributors
"""The app with a song open and nothing to hear it on, and the buttons to press: what the tests here begin from."""
import ctypes
import json
import math
import os
import struct
import sys
import tempfile
import time
import unittest
import wave
from pathlib import Path
from unittest import mock

os.environ.setdefault("SDL_VIDEODRIVER", "dummy")
os.environ.setdefault("PK_AUDIO", "null")
ROOT = Path(__file__).resolve().parent.parent
APP = ROOT / "app"
POCKETRY = ROOT / "build" / "pocketry"
sys.path[:0] = [str(APP), str(POCKETRY)]
sys.path.append(str(POCKETRY / "tests"))       # it makes small SoundFonts and plugins to try

import numpy as np
import pygame

import band
import buttons
import main
import menu
import pages
import tables

from pocketry.core.input import InputEvent
from pocketry.core.settings import Settings

BUF = (ctypes.c_float * 1024)()


def render(engine, blocks):
    top = 0.0
    for _ in range(blocks):
        engine.render_f32(BUF, 512)
        top = max(top, max(map(abs, BUF)))
    return top


class Playing(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        real, here = main.App.__init__, Path(self.tmp.name)

        def init(app, *a, **kw):
            real(app, *a, **kw)
            app.user_dir = app.projects_dir = here
            app.settings = Settings(here / "settings.json")
            app.autosave.dir = here / "autosave"     # nothing kept in the example's own folder
        with mock.patch.object(main.App, "__init__", init):
            self.app, self.d = main.make_app()
        self.d.audio.backend.pause()
        self.d.outlet.stand_aside(True)                    # these listen to the song as it's mixed
        self.d.patient = True                              # what's done beside is done when it's asked for
        self.engine = self.d.audio.engine
        self.app.push(pages.Main(self.d, buttons.Pad(self.d)))
        self.stick = {"left": (0.0, 0.0), "right": (0.0, 0.0)}
        self.app.input.stick = lambda side: self.stick[side]

    def tearDown(self):
        self.app.shutdown()
        pygame.init()
        pygame.font.init()
        self.tmp.cleanup()

    def down(self, b):
        self.app.handle(InputEvent(b, "press"))

    def up(self, b):
        self.app.handle(InputEvent(b, "release"))

    def press(self, *buttons):
        for b in buttons:
            self.down(b)
            self.up(b)

    def holding(self, button, *buttons):
        self.down(button)
        self.press(*buttons)
        self.up(button)

    def frames(self, n, dt=.02):
        for _ in range(n):
            self.d.now = time.monotonic() - dt
            self.d.frame()

    def blank(self, col=1, page=None):
        self.d.fresh()
        self.app.history.clear()
        self.d.col = col
        self.d.page = page or band.GRID
        self.d.settle()

    def song(self):
        d = self.d
        return json.loads(json.dumps([d.seq.to_dict()["tracks"], [e.to_dict() for e in d.seq.song], d.to_dict()["voices"],
                                      {k: v for k, v in d.params.to_dict().items() if "_ch." in k}]))

    # -- recordings -----------------------------------------------------------------------------------
    def wav(self, name="Bell C4", freq=261.63, seconds=1.2, hits=1):
        import struct
        path = Path(self.tmp.name) / f"{name}.wav"
        n = int(seconds * 48000)
        each = n // hits
        with wave.open(str(path), "wb") as w:
            w.setnchannels(1), w.setsampwidth(2), w.setframerate(48000)
            w.writeframes(b"".join(struct.pack("<h", int(20000 * math.exp(-(i % each) / each * 5) * math.sin(2 * math.pi * freq * i / 48000)))
                                   for i in range(n)))
        return path

    def drone(self, **values):
        """A drone on track 1 with nothing in it but what's said, and dry."""
        d = self.d
        self.blank(1, band.SOUND)
        d.use(d.voices[1], "Monastery", "Drone")
        none = ("_type", "_beat", "_swell", "_pitch", "_mode")
        off = {k: 0.0 for k in d.model_specs["drone"] if k.endswith(none) or k.startswith("bed") or k in ("reverb_mix", "delay_mix", "comb_mix", "tape_wow", "tape_drive")}
        d.become(d.voices[1], {**d.voices[1].sound, **off, "s1_octave": 0.0, "s1_interval": 0.0, "env_attack": 1.0, **values}, "plain")
        return d, d.voices[1]

    # -- wavetables of one's own ---------------------------------------------------------------------------
    @staticmethod
    def table(name="Two", count=2):
        """A table as text: a sine, then its harmonics one by one."""
        at = np.arange(tables.POINTS) / tables.POINTS * 2 * np.pi
        return tables.to_text(name, [list(.9 * np.sin(at * (k + 1))) for k in range(count)])

    def table_file(self, name, each=2048, count=4, clm=None, extra=0):
        """Waves end to end, each a sine of one more turn than the last."""
        at = np.arange(each) / each * 2 * np.pi
        x = np.concatenate([.8 * np.sin(at * (k + 1)) for k in range(count)] + [np.zeros(extra)])
        data = (x * 32767).astype("<i2").tobytes()
        said = b"clm " + struct.pack("<I", 48) + (b"<!>%d 10000000 wavetable" % clm).ljust(48) if clm else b""
        body = b"WAVEfmt " + struct.pack("<IHHIIHH", 16, 1, 1, 44100, 88200, 2, 16) + said + b"data" + struct.pack("<I", len(data)) + data
        path = Path(self.tmp.name) / f"{name}.wav"
        path.write_bytes(b"RIFF" + struct.pack("<I", len(body)) + body)
        return path

    BARE = {"a_level": .8, "b_level": 0.0, "c_level": 0.0, "a_random": 0.0, "b_random": 0.0, "c_random": 0.0, "f1_type": 0.0, "env_sustain": 1.0}

    def listed(self):
        return [name for name, _how in menu.songs(self.app) if name != "settings"]      # (they share a folder here)

    @staticmethod
    def recorded(path, hz):
        path.parent.mkdir(parents=True, exist_ok=True)
        with wave.open(str(path), "wb") as w:
            w.setparams((1, 2, 48000, 0, "NONE", ""))
            w.writeframes(b"".join(int(9000 * math.sin(i * hz / 48000 * 2 * math.pi)).to_bytes(2, "little", signed=True) for i in range(9600)))
