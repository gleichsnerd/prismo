// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Standard MIDI files: a set's instrument tracks out as a type-1 file (with its tempo map and
//! time signatures), and a file's tracks in as clips.

use crate::model::{Ctl, Kind, MeterChange, Moved, Note, Point, Set, TempoChange};
use crate::time;

const PPQ: u32 = 480;

fn vlq(out: &mut Vec<u8>, mut v: u32) {
    let mut buf = [0u8; 5];
    let mut i = 4;
    buf[i] = (v & 0x7f) as u8;
    v >>= 7;
    while v > 0 {
        i -= 1;
        buf[i] = ((v & 0x7f) as u8) | 0x80;
        v >>= 7;
    }
    out.extend_from_slice(&buf[i..]);
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(kind);
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(data);
}

fn track_bytes(mut events: Vec<(u32, u8, Vec<u8>)>) -> Vec<u8> {
    // (tick, order, bytes): note-offs before note-ons at the same tick.
    events.sort_by_key(|e| (e.0, e.1));
    let mut d = Vec::new();
    let mut last = 0;
    for (t, _, bytes) in events {
        vlq(&mut d, t - last);
        d.extend_from_slice(&bytes);
        last = t;
    }
    vlq(&mut d, 0);
    d.extend_from_slice(&[0xff, 0x2f, 0x00]);
    d
}

fn ticks(b: f64) -> u32 {
    (b.max(0.0) * PPQ as f64).round() as u32
}

/// The Kit's drums and the keys everyone else's are on (General MIDI's), its own first.
const DRUMS: &[(u8, &[u8])] = &[
    (36, &[36]),
    (49, &[35]),
    (37, &[37]),
    (38, &[38]),
    (50, &[40]),
    (39, &[39]),
    (40, &[42]),
    (51, &[44]),
    (41, &[46]),
    (42, &[45, 41, 43]),
    (43, &[47, 48]),
    (44, &[50]),
    (45, &[49, 52, 55, 57]),
    (46, &[51, 53, 59]),
    (47, &[56]),
    (48, &[82, 54, 69, 70]),
];

/// The Kit's key for a drum in a file from elsewhere, and the other way about.
pub fn drum_in(key: u8) -> u8 {
    DRUMS.iter().find(|d| d.1.contains(&key)).map_or(key, |d| d.0)
}
pub fn drum_out(key: u8) -> u8 {
    DRUMS.iter().find(|d| d.0 == key).map_or(key, |d| d.1[0])
}

/// A set's instrument tracks as a type-1 MIDI file: a tempo track, then one per track (each on
/// its own channel, the Kit's on 10).
pub fn export(set: &Set) -> Vec<u8> {
    let mut tracks = Vec::new();
    // Tempo and meter
    let mut ev = vec![(0, 0, meta(0x03, set.name.as_bytes()))];
    let tempo = |bpm: f64| {
        let us = (60_000_000.0 / bpm).round() as u32;
        meta(0x51, &us.to_be_bytes()[1..])
    };
    ev.push((0, 1, tempo(set.tempo)));
    let mut was = 0.0;
    for c in &set.tempo_changes {
        // A slide, as steps a quarter of a beat apart.
        let mut b = was;
        while c.smooth && b < c.beat {
            ev.push((ticks(b), 1, tempo(time::tempo_at(set, b + 0.125))));
            b += 0.25;
        }
        ev.push((ticks(c.beat), 1, tempo(c.bpm)));
        was = c.beat;
    }
    let sig = |num: u32, den: u32| meta(0x58, &[num as u8, den.trailing_zeros() as u8, 24, 8]);
    ev.push((0, 1, sig(set.beats_per_bar, 4)));
    for m in &set.meters {
        ev.push((ticks(time::bar_start(set, m.bar)), 1, sig(m.num, m.den)));
    }
    for m in &set.markers {
        ev.push((ticks(m.beat), 2, meta(0x06, m.name.as_bytes())));
    }
    tracks.push(track_bytes(ev));
    let mut channel = 0u8;
    for t in set.tracks.iter().filter(|t| t.kind == Kind::Instrument) {
        let ch = if matches!(t.instrument, crate::model::Instrument::Kit { .. }) {
            9
        } else {
            let c = channel;
            channel = (channel + 1) % 16;
            if channel == 9 {
                channel = 10;
            }
            c
        };
        let mut ev = vec![(0, 0, meta(0x03, t.name.as_bytes()))];
        for c in t.clips.iter().filter(|c| !c.mute).map(|c| c.written_out()) {
            for n in c.notes.iter().filter(|n| n.start < c.length) {
                let s = c.start + n.start;
                let e = c.start + (n.start + n.length).min(c.length);
                let v = ((n.velocity * 127.0).round() as u8).clamp(1, 127);
                let key = if ch == 9 { drum_out(n.key) } else { n.key };
                ev.push((ticks(s), 2, vec![0x90 | ch, key, v]));
                ev.push((ticks(e).max(ticks(s) + 1), 1, vec![0x80 | ch, key, 0]));
            }
            for m in &c.moved {
                // Lines, as steps a thirty-second of a beat apart.
                let mut last = None;
                for k in 0..(c.length * 32.0).ceil() as u32 {
                    let b = k as f64 / 32.0;
                    let Some(v) = crate::model::along(&m.points, b) else { break };
                    let mut bytes = crate::clap_host::midi_bytes(m.ctl, v).to_vec();
                    bytes[0] |= ch;
                    if m.ctl == Ctl::Pressure {
                        bytes.truncate(2);
                    }
                    if last.as_ref() != Some(&bytes) {
                        ev.push((ticks(c.start + b), 1, bytes.clone()));
                        last = Some(bytes);
                    }
                }
            }
        }
        tracks.push(track_bytes(ev));
    }
    let mut out = Vec::new();
    let mut head = Vec::new();
    head.extend_from_slice(&1u16.to_be_bytes());
    head.extend_from_slice(&(tracks.len() as u16).to_be_bytes());
    head.extend_from_slice(&(PPQ as u16).to_be_bytes());
    chunk(&mut out, b"MThd", &head);
    for t in tracks {
        chunk(&mut out, b"MTrk", &t);
    }
    out
}

fn meta(kind: u8, data: &[u8]) -> Vec<u8> {
    let mut v = vec![0xff, kind];
    vlq(&mut v, data.len() as u32);
    v.extend_from_slice(data);
    v
}

/// What a MIDI file holds: its tracks' notes (name, channel, notes in beats from the start),
/// tempo changes and time signatures.
#[derive(Debug, Default)]
pub struct Imported {
    pub tracks: Vec<(String, u8, Vec<Note>)>,
    /// Each track's controllers (over beats from the start), in the same order.
    pub moved: Vec<Vec<Moved>>,
    pub tempos: Vec<TempoChange>,
    pub meters: Vec<(f64, u32, u32)>,
}

fn read_vlq(d: &[u8], i: &mut usize) -> Result<u32, String> {
    let mut v = 0u32;
    for _ in 0..4 {
        let b = *d.get(*i).ok_or("cut short")?;
        *i += 1;
        v = (v << 7) | (b & 0x7f) as u32;
        if b & 0x80 == 0 {
            return Ok(v);
        }
    }
    Err("a bad number".into())
}

pub fn import(bytes: &[u8]) -> Result<Imported, String> {
    if bytes.len() < 14 || &bytes[..4] != b"MThd" {
        return Err("not a MIDI file".into());
    }
    let division = u16::from_be_bytes([bytes[12], bytes[13]]);
    if division & 0x8000 != 0 {
        return Err("SMPTE-timed files aren't read".into());
    }
    let ppq = division.max(1) as f64;
    let mut at = 8 + u32::from_be_bytes(bytes[4..8].try_into().unwrap()) as usize;
    let mut out = Imported::default();
    while at + 8 <= bytes.len() {
        let len = u32::from_be_bytes(bytes[at + 4..at + 8].try_into().unwrap()) as usize;
        let body = bytes.get(at + 8..at + 8 + len).ok_or("cut short")?;
        let is_track = &bytes[at..at + 4] == b"MTrk";
        at += 8 + len;
        if !is_track {
            continue;
        }
        let (mut i, mut tick, mut status) = (0usize, 0u64, 0u8);
        let mut name = String::new();
        let mut open: Vec<(u8, u8, f64, f32)> = Vec::new();
        let mut notes: Vec<(u8, Note)> = Vec::new();
        let mut moves: Vec<(u8, Ctl, Point)> = Vec::new();
        while i < body.len() {
            tick += read_vlq(body, &mut i)? as u64;
            let beat = tick as f64 / ppq;
            let mut b = *body.get(i).ok_or("cut short")?;
            if b & 0x80 != 0 {
                i += 1;
                if b < 0xf0 {
                    status = b;
                }
            } else {
                b = status;
            }
            match b {
                0xff => {
                    let kind = *body.get(i).ok_or("cut short")?;
                    i += 1;
                    let n = read_vlq(body, &mut i)? as usize;
                    let data = body.get(i..i + n).ok_or("cut short")?;
                    i += n;
                    match kind {
                        0x03 => name = String::from_utf8_lossy(data).into_owned(),
                        0x51 if n == 3 => {
                            let us = u32::from_be_bytes([0, data[0], data[1], data[2]]).max(1);
                            out.tempos.push(TempoChange { beat, bpm: 60_000_000.0 / us as f64, smooth: false });
                        }
                        0x58 if n >= 2 => out.meters.push((beat, data[0] as u32, 1 << data[1].min(6))),
                        0x2f => break,
                        _ => {}
                    }
                }
                0xf0 | 0xf7 => {
                    let n = read_vlq(body, &mut i)? as usize;
                    i += n;
                }
                _ => {
                    let kind = b & 0xf0;
                    let ch = b & 0x0f;
                    let size = if kind == 0xc0 || kind == 0xd0 { 1 } else { 2 };
                    let data = body.get(i..i + size).ok_or("cut short")?;
                    i += size;
                    let seven = |x: u8| x as f32 / 127.0;
                    let moved = match kind {
                        0xe0 => {
                            let x = ((data[1] as i32 & 0x7f) << 7 | (data[0] as i32 & 0x7f)) - 8192;
                            Some((Ctl::Bend, x as f32 / 8192.0))
                        }
                        0xd0 => Some((Ctl::Pressure, seven(data[0]))),
                        // Bank and data-entry numbers, and orders, aren't movements.
                        0xb0 if !matches!(data[0], 0 | 6 | 32 | 38 | 96..) => Some((Ctl::Cc(data[0]), seven(data[1]))),
                        _ => None,
                    };
                    if let Some((ctl, value)) = moved {
                        moves.push((ch, ctl, Point { beat, value, bend: 0.0 }));
                    }
                    let on = kind == 0x90 && data[1] > 0;
                    let off = kind == 0x80 || (kind == 0x90 && data[1] == 0);
                    if on {
                        open.push((ch, data[0], beat, data[1] as f32 / 127.0));
                    } else if off && let Some(k) = open.iter().position(|(c, key, ..)| *c == ch && *key == data[0]) {
                        let (c, key, s, v) = open.remove(k);
                        notes.push((
                            c,
                            Note {
                                key,
                                start: s,
                                length: (beat - s).max(1.0 / 64.0),
                                velocity: v,
                                ..Default::default()
                            },
                        ));
                    }
                }
            }
        }
        // One imported track per channel used.
        let mut chans: Vec<u8> = notes.iter().map(|(c, _)| *c).collect();
        chans.sort();
        chans.dedup();
        for ch in chans {
            let ns: Vec<Note> = notes.iter().filter(|(c, _)| *c == ch).map(|(_, n)| n.clone()).collect();
            let label = if name.is_empty() { format!("MIDI {}", ch + 1) } else { name.clone() };
            out.tracks.push((label, ch, ns));
            let mut mine: Vec<Moved> = vec![];
            for (_, ctl, p) in moves.iter().filter(|m| m.0 == ch) {
                match mine.iter_mut().find(|m| m.ctl == *ctl) {
                    Some(m) => {
                        // Steps in the file are steps here.
                        let last = m.points[m.points.len() - 1];
                        if p.beat - last.beat > 0.1 {
                            m.points.push(Point { beat: p.beat - 0.01, value: last.value, bend: 0.0 });
                        }
                        m.points.push(*p);
                    }
                    None => mine.push(Moved { ctl: *ctl, points: vec![*p] }),
                }
            }
            for m in &mut mine {
                crate::edit::thin(&mut m.points, 0.004);
            }
            // One that only says where it rests isn't worth a lane.
            mine.retain(|m| m.points.iter().any(|p| (p.value - m.ctl.rest()).abs() > 0.02));
            out.moved.push(mine);
        }
    }
    out.tempos.sort_by(|a, b| a.beat.total_cmp(&b.beat));
    Ok(out)
}

/// Bring an imported file into a set: a track per part (channel 10 on a Kit, the rest on
/// Prism), each with one clip over its notes; its first tempo becomes the set's if the set has
/// nothing on it yet. Returns the new tracks' ids.
pub fn add_to(set: &mut Set, imp: &Imported, at: f64) -> Vec<u64> {
    let empty = set.tracks.iter().all(|t| t.clips.is_empty());
    if empty {
        if let Some(t) = imp.tempos.first() {
            set.tempo = t.bpm;
        }
        set.tempo_changes =
            imp.tempos.iter().skip(1).map(|t| TempoChange { beat: t.beat, bpm: t.bpm, smooth: false }).collect();
        if let Some((_, num, den)) = imp.meters.first() {
            if *den == 4 {
                set.beats_per_bar = *num;
            } else {
                set.meters = vec![MeterChange { bar: 0, num: *num, den: *den }];
            }
        }
    }
    let mut ids = Vec::new();
    for (i, (name, ch, notes)) in imp.tracks.iter().enumerate() {
        if notes.is_empty() {
            continue;
        }
        let inst =
            if *ch == 9 { crate::model::Instrument::kit() } else { crate::model::Instrument::prism(Some("Pluck")) };
        let t = set.add_player(name, inst);
        let end = notes.iter().map(|n| n.start + n.length).fold(0.0, f64::max);
        let (_, e0, len) = time::bar_of(set, end);
        let length = if (end - e0).abs() < 1e-9 { e0 } else { e0 + len };
        if let Some(c) = set.add_clip(t, at, length.max(len)) {
            let clip = set.clip_mut(c).unwrap();
            clip.name = name.clone();
            clip.notes = notes.clone();
            if *ch == 9 {
                clip.notes.iter_mut().for_each(|n| n.key = drum_in(n.key));
            }
            clip.moved = imp.moved.get(i).cloned().unwrap_or_default();
        }
        ids.push(t);
    }
    // A damaged file can say a note goes on for years.
    crate::mend::mend(set);
    ids
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drums_go_where_others_look_for_them() {
        assert_eq!((drum_out(40), drum_out(41), drum_in(42), drum_in(46)), (42, 46, 40, 41));
        for (key, name) in crate::instrument::kit_pads() {
            assert_eq!(drum_in(drum_out(*key)), *key, "{name}");
        }
    }

    #[test]
    fn bends_go_out_and_come_back() {
        let mut s = Set::default();
        let t = s.add_track("Lead", crate::model::Instrument::prism(None));
        let c = s.add_clip(t, 0.0, 4.0).unwrap();
        let c = s.clip_mut(c).unwrap();
        c.notes = vec![Note { length: 4.0, ..Default::default() }];
        let p = |beat, value| Point { beat, value, bend: 0.0 };
        c.moved = vec![
            Moved { ctl: Ctl::Bend, points: vec![p(0.0, 0.0), p(2.0, 0.0), p(3.0, -1.0)] },
            Moved { ctl: Ctl::WHEEL, points: vec![p(0.0, 0.0), p(1.0, 1.0)] },
        ];
        let back = import(&export(&s)).unwrap();
        let get = |ctl, b| {
            let m = back.moved[0].iter().find(|m: &&Moved| m.ctl == ctl).unwrap();
            assert!(m.points.len() < 12, "{}", m.points.len());
            crate::model::along(&m.points, b).unwrap()
        };
        assert!(get(Ctl::Bend, 1.0).abs() < 0.02 && (get(Ctl::Bend, 2.5) + 0.5).abs() < 0.05);
        assert!((get(Ctl::WHEEL, 0.5) - 0.5).abs() < 0.05 && get(Ctl::WHEEL, 3.0) > 0.98);
    }

    #[test]
    fn round_trip() {
        let mut s = Set::demo();
        s.tempo_changes = vec![TempoChange { beat: 8.0, bpm: 90.0, smooth: false }];
        let bytes = export(&s);
        let imp = import(&bytes).unwrap();
        assert_eq!(imp.tracks.len(), 4);
        assert!((imp.tempos[0].bpm - 112.0).abs() < 0.01);
        assert!((imp.tempos[1].beat - 8.0).abs() < 1e-9);
        let drums = imp.tracks.iter().find(|t| t.1 == 9).unwrap();
        assert_eq!(drums.0, "Drums");
        assert_eq!(drums.2.len(), s.tracks[2].clips[0].notes.len());
        let keys = imp.tracks.iter().find(|t| t.0 == "Keys").unwrap();
        assert_eq!(keys.2[0].start, 8.0, "the melody's clip starts at 8");
        let mut fresh = Set::default();
        let ids = add_to(&mut fresh, &imp, 0.0);
        assert_eq!(ids.len(), 4);
        assert!((fresh.tempo - 112.0).abs() < 0.01);
        assert!(import(b"nope").is_err());
    }
}
