// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
use super::*;

#[test]
fn names_make_files() {
    for (name, file) in [
        ("Don't Stop (é) & 夜", "Don't Stop (é) & 夜"),
        ("AC/DC: live?", "AC-DC- live-"),
        ("  .hidden. ", "hidden"),
        ("...", "Song"),
        ("", "Song"),
    ] {
        assert_eq!(file_safe(name), file);
    }
    assert_eq!(of_kind("/a/My song v1.2".into(), "mp3"), PathBuf::from("/a/My song v1.2.mp3"));
    assert_eq!(of_kind("/a/My song.MP3".into(), "mp3"), PathBuf::from("/a/My song.MP3"));
    let mut s = Set::demo();
    s.name = "AC/DC".into();
    for (t, n) in s.tracks.iter_mut().zip(["Synth", "synth", "Synth", "Kick/Snare"]) {
        t.name = n.into();
    }
    let ids: Vec<u64> = s.tracks.iter().map(|t| t.id).collect();
    let names = stem_names(&s, &ids);
    assert_eq!(
        names[..],
        ["AC-DC - Synth.wav", "AC-DC - synth 2.wav", "AC-DC - Synth 3.wav", "AC-DC - Kick-Snare.wav"]
    );
}
