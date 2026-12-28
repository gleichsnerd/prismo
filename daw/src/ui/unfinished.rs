// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The file a take goes to while it's recorded, so that no take is lost: it can be read at any moment,
//! one that can't be written any more says so, and one cut off when Prismo stopped is put back into
//! its song the next time that's opened.

use serde::{Deserialize, Serialize};

use super::recording::{Recorded, Taken};
use super::*;

type Wav = hound::WavWriter<std::io::BufWriter<std::fs::File>>;

/// As many samples as a WAV file can hold, less room for what's around them: some three hours.
const LONGEST: u32 = u32::MAX / 4 - 1000;

/// What a take that can't go on is said to be.
pub(super) const CUT_OFF: &str = "Can't record any more";

/// A track being recorded, and the file its sound goes to.
pub(super) struct TakeFile {
    pub(super) track: u64,
    pub(super) file: PathBuf,
    /// None once it couldn't be written to.
    w: Option<Wav>,
    /// How loud it's been, WAVES times a second, to be seen as it comes; and the one that's coming.
    pub(super) wave: Vec<f32>,
    coming: (f32, usize),
}

impl TakeFile {
    pub(super) fn new(track: u64, file: PathBuf, w: Option<Wav>) -> TakeFile {
        TakeFile { track, file, w, wave: vec![], coming: (0.0, 0) }
    }

    #[cfg(test)]
    pub(super) fn heard(track: u64, wave: Vec<f32>) -> TakeFile {
        TakeFile { wave, ..TakeFile::new(track, PathBuf::new(), None) }
    }

    /// As when there's no room left.
    #[cfg(test)]
    pub(super) fn fill_up(&mut self) {
        self.w = None;
    }

    fn see(&mut self, x: f32, rate: f64) {
        self.coming = (self.coming.0.max(x.abs()), self.coming.1 + 1);
        if self.coming.1 >= rate as usize * 2 / WAVES {
            self.wave.push(std::mem::take(&mut self.coming).0);
        }
    }

    /// Write one more sample. Once a second, what there is so far is made into a file that can be read:
    /// true when that's been done.
    fn write(&mut self, x: f32, rate: f64) -> Result<bool, String> {
        self.see(x, rate);
        let Some(w) = &mut self.w else { return Ok(false) };
        let done = match w.len() {
            n if n >= LONGEST => Err("the file is as long as one can be".into()),
            _ => w.write_sample(x).map_err(|e| e.to_string()),
        };
        let second = rate as u32 * 2;
        let done = done.and_then(|_| match w.len().is_multiple_of(second) {
            true => w.flush().map(|_| true).map_err(|e| e.to_string()),
            false => Ok(false),
        });
        if done.is_err() {
            self.w = None;
        }
        done
    }

    /// Finish the file. False if it stopped before the recording did.
    pub(super) fn finish(&mut self) -> bool {
        let Some(mut w) = self.w.take() else { return false };
        // Whole frames only, or the file can't be finished.
        if w.len() % 2 == 1 {
            let _ = w.write_sample(0.0f32);
        }
        w.finalize().is_ok()
    }
}

/// A take that's being recorded, noted down in case Prismo stops before it's in the song.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Unfinished {
    /// None: the song hasn't been saved.
    song: Option<PathBuf>,
    track: u64,
    file: PathBuf,
    /// The beat it began at, and how many seconds late it came in.
    from: f64,
    late: f64,
}

fn note() -> PathBuf {
    data_dir().join("recording.json")
}

fn noted() -> Vec<Unfinished> {
    std::fs::read_to_string(note()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn note_down(all: &[Unfinished]) {
    if all.is_empty() {
        let _ = std::fs::remove_file(note());
        return;
    }
    let _ = std::fs::create_dir_all(data_dir());
    let _ = write_whole(&note(), &serde_json::to_string(all).unwrap_or_default());
}

/// They're in the song now, or were never to be.
pub(super) fn forget_unfinished(files: &[PathBuf]) {
    let before = noted();
    let left: Vec<Unfinished> = before.iter().filter(|u| !files.contains(&u.file)).cloned().collect();
    if left.len() != before.len() {
        note_down(&left);
    }
}

impl App {
    fn song_file(&self) -> Option<PathBuf> {
        self.path.as_ref().map(|p| p.canonicalize().unwrap_or_else(|_| p.clone()))
    }

    /// What's come from the microphone: a frame of each track in turn, left and right.
    pub(super) fn take_in(&mut self, came: &[f32]) {
        let n = self.rec_files.len();
        if n == 0 {
            return;
        }
        let (mut kept, mut cut) = (false, None);
        for x in came {
            match self.rec_files[self.rec_frames / 2 % n].write(*x, self.rate) {
                Ok(now) => kept |= now,
                Err(e) => cut = Some(e),
            }
            self.rec_frames += 1;
        }
        if kept {
            self.note_takes();
        }
        if let Some(e) = cut {
            self.status = format!("{CUT_OFF} ({e}). What there is so far is kept: press the red button");
        }
    }

    fn note_takes(&self) {
        let song = self.song_file();
        let late = |track: u64| {
            let from = self.set.track(track).map(|t| t.from).unwrap_or_default();
            self.player.as_ref().map_or(0.0, |p| p.shared.late(from))
        };
        let before = noted();
        let ours = |u: &Unfinished| self.rec_files.iter().any(|f| f.file == u.file);
        let mut all: Vec<Unfinished> = before.iter().filter(|u| !ours(u)).cloned().collect();
        all.extend(self.rec_files.iter().map(|f| Unfinished {
            song: song.clone(),
            track: f.track,
            file: f.file.clone(),
            from: self.rec_audio_from,
            late: late(f.track),
        }));
        if all != before {
            note_down(&all);
        }
    }

    /// Put takes that were cut off when Prismo stopped back into their song, now that it's open again.
    pub(super) fn bring_back_takes(&mut self) {
        let song = self.song_file();
        let ours: Vec<Unfinished> = noted().into_iter().filter(|u| u.song == song).collect();
        if ours.is_empty() {
            return;
        }
        let read = |u: &Unfinished| pool::load(&u.file, self.rate).ok().filter(|a| a.frames > 0).map(Arc::new);
        let takes: Vec<(Unfinished, Arc<Audio>)> = ours.iter().filter_map(|u| Some((u.clone(), read(u)?))).collect();
        let folder = self.path.as_ref().and_then(|p| p.parent()).map(Path::to_path_buf);
        let (rate, mut done) = (self.rate, Recorded::default());
        self.edit(|s| {
            for (u, audio) in takes {
                // The track may have been newer than what was saved.
                let there = s.track(u.track).is_some_and(|t| t.kind == Kind::Audio);
                let track = if there { u.track } else { s.add_track_of("Recording", Kind::Audio, Instrument::kit()) };
                let taken = Taken { track, file: u.file, audio, cut: true };
                done.lay_sound(s, &taken, folder.as_deref(), (u.from, u.late, rate));
            }
        });
        forget_unfinished(&ours.iter().map(|u| u.file.clone()).collect::<Vec<_>>());
        let on = done.made.first().and_then(|c| self.set.clip(*c)).map(|(t, _)| t.name.clone());
        if let Some(name) = on {
            self.status = format!("Prismo stopped while you were recording. What you'd recorded is here, on {name}");
        }
        self.pool.sounds.extend(done.sounds);
        self.send_pool();
    }
}
