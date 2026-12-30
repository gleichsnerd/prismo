// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! DAWproject: the open project format other DAWs read (Bitwig Studio, Studio One, Cubase and
//! more). A zip holding `project.xml`, `metadata.xml` and the audio the project plays.
//!
//! What crosses over: tempo and time signature changes, markers, tracks (instrument, audio,
//! groups, returns, the master) with their volume, pan, mute, solo, routing and sends, MIDI and
//! audio clips (offset, fades, warp), and volume and pan automation. A Prismo instrument is
//! named as the Prismo CLAP plugin so other DAWs load it; what only Prismo understands (the
//! patch and its values, devices, modulators, the other automation) rides along in the track's
//! comment, so a project made here comes back whole.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use crate::model::{
    AudioPart, Clip, Device, Instrument, Kind, Lane, MASTER, Marker, MeterChange, Modulator, Note, Point, Send, Set,
    Sound, Target, TempoChange, Track,
};

/// The track palette, as the design draws it.
const COLORS: [u32; 6] = [0xb69cff, 0x7aa2ff, 0xffc06b, 0xff7a8a, 0x6fe0b8, 0x8fd3ff];

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&apos;")
}

fn db_to_lin(db: f32) -> f32 {
    if db <= -70.0 { 0.0 } else { 10f32.powf(db / 20.0) }
}
pub(crate) fn lin_to_db(x: f32) -> f32 {
    if x <= 1e-4 { -70.0 } else { (20.0 * x.log10()).max(-70.0) }
}

/// What a track carries that only Prismo reads.
#[derive(serde::Serialize, serde::Deserialize, Default)]
struct Extra {
    #[serde(default)]
    instrument: Option<Instrument>,
    #[serde(default)]
    devices: Vec<Device>,
    #[serde(default)]
    mods: Vec<Modulator>,
    #[serde(default)]
    automation: Vec<Lane>,
}

/// The project as a DAWproject file's bytes. `base` is the set's folder, for its sounds.
pub fn export(set: &Set, base: Option<&Path>) -> Result<Vec<u8>, String> {
    let mut x = String::new();
    let mut files: Vec<(String, PathBuf)> = Vec::new();
    let mut ids = 0u64;
    let mut id = |prefix: &str| {
        ids += 1;
        format!("{prefix}{ids}")
    };
    x.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Project version=\"1.0\">\n");
    x.push_str(&format!("  <Application name=\"Prismo\" version=\"{}\"/>\n", env!("CARGO_PKG_VERSION")));
    let tempo_id = id("tempo");
    let ts_id = id("ts");
    x.push_str(&format!(
        "  <Transport>\n    <Tempo id=\"{tempo_id}\" name=\"Tempo\" unit=\"bpm\" min=\"20\" max=\"666\" value=\"{}\"/>\n    \
         <TimeSignature id=\"{ts_id}\" numerator=\"{}\" denominator=\"4\"/>\n  </Transport>\n",
        set.tempo, set.beats_per_bar
    ));

    // Channels by track id, so routing can name them.
    let chan: HashMap<u64, String> = set.all_tracks().map(|t| (t.id, format!("ch{}", t.id))).collect();
    let track_xml_id = |t: &Track| format!("tr{}", t.id);
    let vol_id = |t: &Track| format!("vol{}", t.id);
    let pan_id = |t: &Track| format!("pan{}", t.id);
    x.push_str("  <Structure>\n");
    for t in set.all_tracks() {
        let (content, role) = match t.kind {
            Kind::Instrument => ("notes", "regular"),
            Kind::Audio => ("audio", "regular"),
            Kind::Group => ("tracks", "submix"),
            Kind::Return => ("audio", "effect"),
            Kind::Master => ("audio notes", "master"),
        };
        let c = COLORS[t.color as usize % COLORS.len()];
        let extra = Extra {
            instrument: (t.kind == Kind::Instrument).then(|| t.instrument.clone()),
            devices: t.devices.clone(),
            mods: t.mods.clone(),
            automation: t
                .automation
                .iter()
                .filter(|l| !matches!(l.target, Target::Volume | Target::Pan))
                .cloned()
                .collect(),
        };
        let comment = format!("prismo:{}", serde_json::to_string(&extra).map_err(|e| e.to_string())?);
        x.push_str(&format!(
            "    <Track id=\"{}\" name=\"{}\" color=\"#{c:06x}\" contentType=\"{content}\" loaded=\"true\" comment=\"{}\">\n",
            track_xml_id(t),
            esc(&t.name),
            esc(&comment)
        ));
        let dest = match t.kind {
            Kind::Master => String::new(),
            _ => {
                let to = t.output.filter(|g| set.track(*g).is_some_and(|g| g.kind == Kind::Group)).unwrap_or(MASTER);
                format!(" destination=\"{}\"", chan[&to])
            }
        };
        x.push_str(&format!(
            "      <Channel id=\"{}\" role=\"{role}\" audioChannels=\"2\" solo=\"{}\"{dest}>\n",
            chan[&t.id], t.solo
        ));
        if t.kind == Kind::Instrument {
            let clap = match &t.instrument {
                Instrument::Prism { .. } => Some(("tech.normalvector.prismo", "Prismo")),
                Instrument::Kit { .. } => Some(("tech.normalvector.prismo.kit", "Prismo Kit")),
                Instrument::Sampler { .. } | Instrument::Font { .. } => {
                    Some(("tech.normalvector.prismo.sampler", "Prismo Sampler"))
                }
                // It's in no plugin: another program gets the notes.
                Instrument::Own { .. } | Instrument::Model { .. } | Instrument::Gear { .. } => {
                    Some(("tech.normalvector.prismo", "Prismo"))
                }
                Instrument::Plugin { .. } => None,
            };
            let (dev_id, dev_name) = match (&t.instrument, clap) {
                (_, Some((i, n))) => (i.to_string(), n.to_string()),
                (Instrument::Plugin { id, name, .. }, None) => (id.clone(), name.clone()),
                _ => unreachable!(),
            };
            x.push_str(&format!(
                "        <Devices>\n          <ClapPlugin id=\"{}\" deviceID=\"{}\" deviceName=\"{}\" deviceRole=\"instrument\" loaded=\"true\" name=\"{}\">\n            <Enabled value=\"true\"/>\n          </ClapPlugin>\n        </Devices>\n",
                id("dev"),
                esc(&dev_id),
                esc(&dev_name),
                esc(&dev_name)
            ));
        }
        x.push_str(&format!(
            "        <Mute value=\"{}\"/>\n        <Pan id=\"{}\" name=\"Pan\" unit=\"normalized\" min=\"0\" max=\"1\" value=\"{}\"/>\n",
            t.mute,
            pan_id(t),
            (t.pan + 1.0) / 2.0,
        ));
        if !t.sends.is_empty() {
            x.push_str("        <Sends>\n");
            for s in &t.sends {
                if let Some(d) = chan.get(&s.to) {
                    x.push_str(&format!(
                        "          <Send id=\"{}\" destination=\"{d}\" type=\"{}\">\n            <Volume id=\"{}\" unit=\"linear\" min=\"0\" max=\"2\" value=\"{}\"/>\n          </Send>\n",
                        id("send"),
                        if s.pre { "pre" } else { "post" },
                        id("sv"),
                        db_to_lin(s.level)
                    ));
                }
            }
            x.push_str("        </Sends>\n");
        }
        x.push_str(&format!(
            "        <Volume id=\"{}\" name=\"Volume\" unit=\"linear\" min=\"0\" max=\"2\" value=\"{}\"/>\n",
            vol_id(t),
            db_to_lin(t.volume)
        ));
        x.push_str("      </Channel>\n    </Track>\n");
    }
    x.push_str("  </Structure>\n");

    // The arrangement
    x.push_str(&format!("  <Arrangement id=\"{}\">\n", id("arr")));
    x.push_str(&format!("    <Lanes id=\"{}\" timeUnit=\"beats\">\n", id("lanes")));
    for t in set.all_tracks() {
        let lanes_auto: Vec<&Lane> = t
            .automation
            .iter()
            .filter(|l| matches!(l.target, Target::Volume | Target::Pan) && !l.points.is_empty())
            .collect();
        if t.clips.is_empty() && lanes_auto.is_empty() {
            continue;
        }
        x.push_str(&format!("      <Lanes id=\"{}\" track=\"{}\">\n", id("tl"), track_xml_id(t)));
        if !t.clips.is_empty() {
            x.push_str(&format!("        <Clips id=\"{}\">\n", id("clips")));
            for c in &t.clips {
                clip_xml(&mut x, set, c, base, &mut files, &mut id);
            }
            x.push_str("        </Clips>\n");
        }
        for l in lanes_auto {
            let (param, unit, map): (String, &str, fn(f32) -> f32) = match l.target {
                Target::Volume => (vol_id(t), "linear", db_to_lin),
                _ => (pan_id(t), "normalized", |p| (p + 1.0) / 2.0),
            };
            x.push_str(&format!(
                "        <Points id=\"{}\" unit=\"{unit}\">\n          <Target parameter=\"{param}\"/>\n",
                id("pts")
            ));
            for p in &l.points {
                x.push_str(&format!(
                    "          <RealPoint time=\"{}\" value=\"{}\" interpolation=\"linear\"/>\n",
                    p.beat,
                    map(p.value)
                ));
            }
            x.push_str("        </Points>\n");
        }
        x.push_str("      </Lanes>\n");
    }
    x.push_str("    </Lanes>\n");
    if !set.markers.is_empty() {
        x.push_str(&format!("    <Markers id=\"{}\">\n", id("mk")));
        for m in &set.markers {
            x.push_str(&format!("      <Marker time=\"{}\" name=\"{}\"/>\n", m.beat, esc(&m.name)));
        }
        x.push_str("    </Markers>\n");
    }
    if !set.tempo_changes.is_empty() {
        x.push_str(&format!(
            "    <TempoAutomation id=\"{}\" unit=\"bpm\">\n      <Target parameter=\"{tempo_id}\"/>\n",
            id("ta")
        ));
        // Each point says how the next is reached.
        let way = |i: usize| if set.tempo_changes.get(i).is_some_and(|c| c.smooth) { "linear" } else { "hold" };
        let mut point = |b: f64, v: f64, i| {
            x.push_str(&format!("      <RealPoint time=\"{b}\" value=\"{v}\" interpolation=\"{}\"/>\n", way(i)));
        };
        point(0.0, set.tempo, 0);
        for (i, c) in set.tempo_changes.iter().enumerate() {
            point(c.beat, c.bpm, i + 1);
        }
        x.push_str("    </TempoAutomation>\n");
    }
    if !set.meters.is_empty() {
        x.push_str(&format!(
            "    <TimeSignatureAutomation id=\"{}\">\n      <Target parameter=\"{ts_id}\"/>\n",
            id("tsa")
        ));
        for m in &set.meters {
            let beat = crate::time::bar_start(set, m.bar);
            x.push_str(&format!(
                "      <TimeSignaturePoint time=\"{beat}\" numerator=\"{}\" denominator=\"{}\"/>\n",
                m.num, m.den
            ));
        }
        x.push_str("    </TimeSignatureAutomation>\n");
    }
    x.push_str("  </Arrangement>\n</Project>\n");

    let meta = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<MetaData>\n  <Title>{}</Title>\n  <Comment>Made in Prismo</Comment>\n</MetaData>\n",
        esc(&set.name)
    );

    let mut out = std::io::Cursor::new(Vec::new());
    {
        let mut z = zip::ZipWriter::new(&mut out);
        let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        z.start_file("project.xml", opts).map_err(|e| e.to_string())?;
        z.write_all(x.as_bytes()).map_err(|e| e.to_string())?;
        z.start_file("metadata.xml", opts).map_err(|e| e.to_string())?;
        z.write_all(meta.as_bytes()).map_err(|e| e.to_string())?;
        let stored = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        let mut done = Vec::new();
        for (name, path) in files {
            if done.contains(&name) {
                continue;
            }
            let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            z.start_file(&name, stored).map_err(|e| e.to_string())?;
            z.write_all(&bytes).map_err(|e| e.to_string())?;
            done.push(name);
        }
        z.finish().map_err(|e| e.to_string())?;
    }
    Ok(out.into_inner())
}

fn clip_xml(
    x: &mut String,
    set: &Set,
    c: &Clip,
    base: Option<&Path>,
    files: &mut Vec<(String, PathBuf)>,
    id: &mut impl FnMut(&str) -> String,
) {
    let name = esc(&c.name);
    match &c.audio {
        Some(a) => {
            let Some(sound) = set.sounds.iter().find(|s| s.id == a.sound) else { return };
            let path = {
                let p = PathBuf::from(&sound.path);
                if p.is_absolute() { p } else { base.map(|b| b.join(&p)).unwrap_or(p) }
            };
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("wav");
            let file = format!("audio/{}-{}.{ext}", sound.id, sanitize(&sound.name));
            files.push((file.clone(), path.clone()));
            let (rate, secs) = probe(&path);
            let bpm = crate::time::tempo_at(set, c.start);
            let fades = format!(" fadeTimeUnit=\"beats\" fadeInTime=\"{}\" fadeOutTime=\"{}\"", a.fade_in, a.fade_out);
            let audio = format!(
                "<Audio id=\"{}\" channels=\"2\" sampleRate=\"{rate}\" duration=\"{secs}\" timeUnit=\"seconds\"><File path=\"{}\"/></Audio>",
                id("au"),
                esc(&file)
            );
            match a.warp {
                Some(w) => {
                    // The sound's own beats line up with the set's.
                    let b = |s: f64| crate::stretch::beat_of(a, s) - crate::stretch::beat_of(a, 0.0);
                    let _ = w;
                    let end_beats = b(secs);
                    let pins: String = a
                        .pins
                        .iter()
                        .filter(|p| p.at > 1e-6 && p.at < secs - 1e-6)
                        .map(|p| format!("              <Warp time=\"{}\" contentTime=\"{}\"/>\n", b(p.at), p.at))
                        .collect();
                    x.push_str(&format!(
                        "          <Clip time=\"{}\" duration=\"{}\" playStart=\"{}\" name=\"{name}\" enable=\"{}\"{fades}>\n            <Warps id=\"{}\" timeUnit=\"beats\" contentTimeUnit=\"seconds\">\n              {audio}\n              <Warp time=\"0\" contentTime=\"0\"/>\n{pins}              <Warp time=\"{end_beats}\" contentTime=\"{secs}\"/>\n            </Warps>\n          </Clip>\n",
                        c.start,
                        c.length,
                        b(a.offset),
                        !c.mute,
                        id("wp")
                    ));
                }
                None => {
                    let _ = bpm;
                    x.push_str(&format!(
                        "          <Clip time=\"{}\" duration=\"{}\" contentTimeUnit=\"seconds\" playStart=\"{}\" name=\"{name}\" enable=\"{}\"{fades}>\n            {audio}\n          </Clip>\n",
                        c.start, c.length, a.offset, !c.mute
                    ));
                }
            }
        }
        None => {
            x.push_str(&format!(
                "          <Clip time=\"{}\" duration=\"{}\" playStart=\"0\" name=\"{name}\" enable=\"{}\">\n            <Notes id=\"{}\">\n",
                c.start,
                c.length,
                !c.mute,
                id("notes")
            ));
            for n in &c.written_out().notes {
                x.push_str(&format!(
                    "              <Note time=\"{}\" duration=\"{}\" channel=\"0\" key=\"{}\" vel=\"{}\" rel=\"0.5\"/>\n",
                    n.start, n.length, n.key, n.velocity
                ));
            }
            x.push_str("            </Notes>\n          </Clip>\n");
        }
    }
}

fn sanitize(s: &str) -> String {
    s.chars().map(|c| if c.is_alphanumeric() || "-_".contains(c) { c } else { '_' }).collect()
}

/// A sound file's rate and length (seconds), if it's a WAV; else a guess.
fn probe(path: &Path) -> (u32, f64) {
    match hound::WavReader::open(path) {
        Ok(r) => {
            let s = r.spec();
            (s.sample_rate, r.duration() as f64 / s.sample_rate.max(1) as f64)
        }
        Err(_) => match crate::pool::load(path, 48000.0) {
            Ok(a) => (48000, a.frames as f64 / 48000.0),
            Err(_) => (48000, 0.0),
        },
    }
}

// ---- reading -------------------------------------------------------------------------------

/// An XML element, read whole.
#[derive(Debug, Default)]
pub(crate) struct El {
    pub name: String,
    attrs: Vec<(String, String)>,
    pub kids: Vec<El>,
}

impl El {
    pub fn attr(&self, k: &str) -> Option<&str> {
        self.attrs.iter().find(|(a, _)| a == k).map(|(_, v)| v.as_str())
    }
    pub fn f(&self, k: &str) -> Option<f64> {
        self.attr(k)?.trim().parse().ok()
    }
    pub fn kid(&self, n: &str) -> Option<&El> {
        self.kids.iter().find(|k| k.name == n)
    }
    pub fn all<'a>(&'a self, n: &'a str) -> impl Iterator<Item = &'a El> {
        self.kids.iter().filter(move |k| k.name == n)
    }
}

fn parse(xml: &str) -> Result<El, String> {
    parse_but(xml, &[])
}

/// The same, leaving out what's in elements of these names: a big file can be mostly those.
pub(crate) fn parse_but(xml: &str, skip: &[&str]) -> Result<El, String> {
    use quick_xml::events::Event;
    let mut r = quick_xml::Reader::from_str(xml);
    r.config_mut().trim_text(true);
    let mut stack: Vec<El> = vec![El::default()];
    let make = |e: &quick_xml::events::BytesStart| -> Result<El, String> {
        let mut el = El { name: String::from_utf8_lossy(e.name().as_ref()).into_owned(), ..El::default() };
        for a in e.attributes() {
            let a = a.map_err(|e| e.to_string())?;
            // A name can hold what XML can't: it's taken as it stands.
            let v = match a.unescape_value() {
                Ok(v) => v.into_owned(),
                Err(_) => String::from_utf8_lossy(&a.value).into_owned(),
            };
            el.attrs.push((String::from_utf8_lossy(a.key.as_ref()).into_owned(), v));
        }
        Ok(el)
    };
    loop {
        match r.read_event().map_err(|e| e.to_string())? {
            Event::Start(e) if skip.iter().any(|s| e.name().as_ref() == s.as_bytes()) => {
                let end = e.to_end().into_owned();
                r.read_to_end(end.name()).map_err(|e| e.to_string())?;
            }
            Event::Start(e) => stack.push(make(&e)?),
            Event::Empty(e) => {
                let el = make(&e)?;
                stack.last_mut().unwrap().kids.push(el);
            }
            Event::End(_) => {
                let el = stack.pop().ok_or("unbalanced")?;
                stack.last_mut().ok_or("unbalanced")?.kids.push(el);
            }
            Event::Eof => break,
            _ => {}
        }
    }
    let root = stack.pop().ok_or("empty")?;
    root.kids.into_iter().next().ok_or_else(|| "no project in it".to_string())
}

pub(crate) fn color_index(hex: Option<&str>) -> u8 {
    let Some(v) = hex.and_then(|h| u32::from_str_radix(h.trim_start_matches('#'), 16).ok()) else { return 0 };
    let rgb = |c: u32| [(c >> 16) as i32 & 255, (c >> 8) as i32 & 255, c as i32 & 255];
    let a = rgb(v);
    COLORS
        .iter()
        .enumerate()
        .min_by_key(|(_, c)| {
            let b = rgb(**c);
            (0..3).map(|i| (a[i] - b[i]).pow(2)).sum::<i32>()
        })
        .map(|(i, _)| i as u8)
        .unwrap_or(0)
}

/// A set from a DAWproject file's bytes. Its audio is written into `into` (a folder made for
/// it), and the set's sounds point there.
pub fn import(bytes: &[u8], into: &Path) -> Result<Set, String> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let mut xml = String::new();
    zip.by_name("project.xml")
        .map_err(|_| "no project.xml in it".to_string())?
        .read_to_string(&mut xml)
        .map_err(|e| e.to_string())?;
    let project = parse(&xml)?;
    if project.name != "Project" {
        return Err("not a DAWproject".into());
    }
    let name = title(&mut zip).unwrap_or("Imported".into());
    let mut set = Set { name, tracks: Vec::new(), ..Set::default() };
    if let Some(transport) = project.kid("Transport") {
        read_transport(transport, &mut set);
    }
    let mut mixer = Mixer::default();
    if let Some(structure) = project.kid("Structure") {
        mixer.read(structure, &mut set);
    }
    std::fs::create_dir_all(into).map_err(|e| e.to_string())?;
    if let Some(arrangement) = project.kid("Arrangement") {
        if let Some(tempos) = arrangement.kid("TempoAutomation") {
            read_tempos(tempos, &mut set);
        }
        if let Some(meters) = arrangement.kid("TimeSignatureAutomation") {
            read_meters(meters, &mut set);
        }
        if let Some(markers) = arrangement.kid("Markers") {
            set.markers.extend(
                markers
                    .all("Marker")
                    .map(|m| Marker { beat: m.f("time").unwrap_or(0.0), name: m.attr("name").unwrap_or("").into() }),
            );
        }
        if let Some(lanes) = arrangement.kid("Lanes") {
            let mut sounds = HashMap::new();
            let (params, tracks) = (&mixer.params, &mixer.tracks);
            Ctx { set: &mut set, zip: &mut zip, into, sounds: &mut sounds, params, tracks }.lanes(lanes, None)?;
        }
    }
    Ok(set)
}

/// What the project's called, if its metadata says.
fn title<R: Read + std::io::Seek>(zip: &mut zip::ZipArchive<R>) -> Option<String> {
    let mut xml = String::new();
    zip.by_name("metadata.xml").ok()?.read_to_string(&mut xml).ok()?;
    parse(&xml).ok()?.kid("Title")?;
    let from = xml.find("<Title>")? + "<Title>".len();
    let to = xml[from..].find("</Title>")? + from;
    let title = &xml[from..to];
    (!title.trim().is_empty()).then(|| title.replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">"))
}

fn read_transport(el: &El, set: &mut Set) {
    if let Some(bpm) = el.kid("Tempo").and_then(|t| t.f("value")) {
        set.tempo = bpm;
    }
    if let Some(beats) = el.kid("TimeSignature").and_then(|t| t.f("numerator")) {
        set.beats_per_bar = beats.max(1.0) as u32;
    }
}

fn read_tempos(el: &El, set: &mut Set) {
    // Whether a point's reached smoothly is said by the point before it.
    let mut smooth = false;
    for (i, p) in el.all("RealPoint").filter(|p| p.f("time").is_some() && p.f("value").is_some()).enumerate() {
        let (beat, bpm) = (p.f("time").unwrap_or(0.0), p.f("value").unwrap_or(120.0));
        if i == 0 && beat <= 0.0 {
            set.tempo = bpm;
        } else {
            set.tempo_changes.push(TempoChange { beat, bpm, smooth });
        }
        smooth = p.attr("interpolation") == Some("linear");
    }
}

fn read_meters(el: &El, set: &mut Set) {
    for t in el.all("TimeSignaturePoint") {
        let beat = t.f("time").unwrap_or(0.0);
        let (num, den) = (t.f("numerator").unwrap_or(4.0) as u32, t.f("denominator").unwrap_or(4.0) as u32);
        if beat <= 0.0 {
            set.beats_per_bar = num.max(1);
        } else {
            let bar = crate::time::bar_of(set, beat).0;
            set.meters.push(MeterChange { bar, num, den });
        }
    }
}

/// A channel's send, to a channel that may not have been read yet.
struct SendTo {
    from: u64,
    to: String,
    pre: bool,
    level: f32,
}

/// The tracks and their channels, as they're read. The file names things by ids of its own, and may
/// name one before it comes to it.
#[derive(Default)]
struct Mixer {
    tracks: HashMap<String, u64>,
    channels: HashMap<String, u64>,
    /// The volumes and pans, for the automation to find.
    params: HashMap<String, (u64, Target)>,
    /// A track, and the channel it plays into.
    outputs: Vec<(u64, String)>,
    sends: Vec<SendTo>,
}

impl Mixer {
    fn read(&mut self, structure: &El, set: &mut Set) {
        self.read_tracks(structure, None, set);
        // A master channel may be outside any track.
        for c in structure.all("Channel").filter(|c| c.attr("role") == Some("master")) {
            if let Some(x) = c.attr("id") {
                self.channels.insert(x.into(), MASTER);
            }
            if let Some(v) = c.kid("Volume") {
                set.master.volume = lin_to_db(v.f("value").unwrap_or(1.0) as f32);
            }
        }
        self.connect(set);
    }

    /// Tracks, flattened: one inside another plays into it.
    fn read_tracks(&mut self, el: &El, parent: Option<u64>, set: &mut Set) {
        for t in el.all("Track") {
            let channel = t.kid("Channel");
            let extra: Extra = t
                .attr("comment")
                .and_then(|c| c.strip_prefix("prismo:"))
                .and_then(|j| serde_json::from_str(j).ok())
                .unwrap_or_default();
            let kind = kind_of(t);
            let id = if kind == Kind::Master {
                MASTER
            } else {
                let instrument = extra.instrument.clone().unwrap_or_else(|| guess_instrument(channel));
                set.add_track_of(t.attr("name").unwrap_or("Track"), kind, instrument)
            };
            let track = if id == MASTER { &mut set.master } else { set.track_mut(id).unwrap() };
            track.color = color_index(t.attr("color"));
            track.devices = extra.devices;
            track.mods = extra.mods;
            track.automation = extra.automation;
            track.output = parent;
            if let Some(x) = t.attr("id") {
                self.tracks.insert(x.into(), id);
            }
            if let Some(c) = channel {
                self.read_channel(c, id, track);
            }
            self.read_tracks(t, (kind == Kind::Group).then_some(id), set);
        }
    }

    fn read_channel(&mut self, c: &El, id: u64, track: &mut Track) {
        if let Some(x) = c.attr("id") {
            self.channels.insert(x.into(), id);
        }
        track.solo = c.attr("solo") == Some("true");
        if let Some(m) = c.kid("Mute") {
            track.mute = m.attr("value") == Some("true");
        }
        if let Some(v) = c.kid("Volume") {
            track.volume = lin_to_db(v.f("value").unwrap_or(1.0) as f32);
            self.keep_param(v, id, Target::Volume);
        }
        if let Some(v) = c.kid("Pan") {
            track.pan = (v.f("value").unwrap_or(0.5) as f32 * 2.0 - 1.0).clamp(-1.0, 1.0);
            self.keep_param(v, id, Target::Pan);
        }
        if let Some(d) = c.attr("destination") {
            self.outputs.push((id, d.into()));
        }
        for s in c.kid("Sends").iter().flat_map(|s| s.all("Send")) {
            if let Some(to) = s.attr("destination") {
                let level = s.kid("Volume").and_then(|v| v.f("value")).unwrap_or(1.0) as f32;
                let pre = s.attr("type") == Some("pre");
                self.sends.push(SendTo { from: id, to: to.into(), pre, level: lin_to_db(level) });
            }
        }
    }

    fn keep_param(&mut self, el: &El, track: u64, target: Target) {
        if let Some(x) = el.attr("id") {
            self.params.insert(x.into(), (track, target));
        }
    }

    /// Outputs and sends, now that every channel's known.
    fn connect(&self, set: &mut Set) {
        for (id, to) in &self.outputs {
            if let Some(&group) = self.channels.get(to)
                && group != MASTER
                && set.track(group).is_some_and(|t| t.kind == Kind::Group)
                && let Some(t) = set.track_mut(*id)
            {
                t.output = Some(group);
            }
        }
        for s in &self.sends {
            if let Some(&to) = self.channels.get(&s.to)
                && let Some(t) = set.track_mut(s.from)
            {
                t.sends.push(Send { to, level: s.level, pre: s.pre });
            }
        }
    }
}

fn kind_of(track: &El) -> Kind {
    let content = track.attr("contentType").unwrap_or("");
    match track.kid("Channel").and_then(|c| c.attr("role")).unwrap_or("regular") {
        "master" => Kind::Master,
        "effect" => Kind::Return,
        "submix" => Kind::Group,
        _ if track.kid("Track").is_some() || content == "tracks" => Kind::Group,
        _ if content.contains("notes") => Kind::Instrument,
        _ => Kind::Audio,
    }
}

struct Ctx<'a, R: Read + std::io::Seek> {
    set: &'a mut Set,
    zip: &'a mut zip::ZipArchive<R>,
    into: &'a Path,
    sounds: &'a mut HashMap<String, u64>,
    params: &'a HashMap<String, (u64, Target)>,
    tracks: &'a HashMap<String, u64>,
}

impl<R: Read + std::io::Seek> Ctx<'_, R> {
    fn lanes(&mut self, el: &El, track: Option<u64>) -> Result<(), String> {
        let track = el.attr("track").and_then(|x| self.find(x)).or(track);
        for k in &el.kids {
            match k.name.as_str() {
                "Lanes" => self.lanes(k, track)?,
                "Clips" => {
                    if let Some(t) = track {
                        for c in k.all("Clip") {
                            self.clip(c, t, 0.0)?;
                        }
                    }
                }
                "Points" => self.points(k),
                _ => {}
            }
        }
        Ok(())
    }

    fn find(&self, xml_id: &str) -> Option<u64> {
        self.tracks.get(xml_id).copied()
    }

    fn points(&mut self, el: &El) {
        let Some(param) = el.kid("Target").and_then(|t| t.attr("parameter")) else { return };
        let Some((tid, target)) = self.params.get(param).cloned() else { return };
        let pts: Vec<Point> = el
            .all("RealPoint")
            .filter_map(|r| {
                let v = r.f("value")? as f32;
                let value = match target {
                    Target::Volume => lin_to_db(v),
                    _ => v * 2.0 - 1.0,
                };
                Some(Point { beat: r.f("time")?, value, bend: 0.0 })
            })
            .collect();
        let t = if tid == MASTER { Some(&mut self.set.master) } else { self.set.track_mut(tid) };
        if let Some(t) = t {
            t.lane_mut(&target).points = pts;
        }
    }

    fn clip(&mut self, c: &El, track: u64, offset: f64) -> Result<(), String> {
        let start = c.f("time").unwrap_or(0.0) + offset;
        let length = c.f("duration").unwrap_or(4.0);
        let play_start = c.f("playStart").unwrap_or(0.0);
        let Some(id) = self.set.add_clip(track, start, length) else { return Ok(()) };
        let mut notes: Vec<Note> = Vec::new();
        let mut audio: Option<AudioPart> = None;
        let fade = |k: &str| c.f(k).unwrap_or(0.0);
        let fade_secs = c.attr("fadeTimeUnit") == Some("seconds");
        let bpm = self.set.tempo;
        let to_beats = |x: f64| if fade_secs { x * bpm / 60.0 } else { x };
        // The clip's content: notes, audio, warped audio, or clips within it.
        let mut collect = |el: &El, me: &mut Self| -> Result<(), String> {
            match el.name.as_str() {
                "Notes" => {
                    for n in el.all("Note") {
                        let t = n.f("time").unwrap_or(0.0) - play_start;
                        let d = n.f("duration").unwrap_or(0.25);
                        if t + d <= 0.0 || t >= length {
                            continue;
                        }
                        notes.push(Note {
                            key: n.f("key").unwrap_or(60.0).clamp(0.0, 127.0) as u8,
                            start: t.max(0.0),
                            length: d.min(length - t.max(0.0)),
                            velocity: n.f("vel").unwrap_or(0.8) as f32,
                            ..Default::default()
                        });
                    }
                }
                "Audio" => {
                    let sound = me.sound(el)?;
                    let secs =
                        if c.attr("contentTimeUnit") == Some("beats") { play_start * 60.0 / bpm } else { play_start };
                    audio = sound.map(|s| AudioPart {
                        sound: s,
                        offset: secs,
                        gain: 0.0,
                        fade_in: to_beats(fade("fadeInTime")),
                        fade_out: to_beats(fade("fadeOutTime")),
                        reverse: false,
                        warp: None,
                        transpose: 0.0,
                        ..Default::default()
                    });
                }
                "Warps" => {
                    let warps: Vec<(f64, f64)> =
                        el.all("Warp").filter_map(|w| Some((w.f("time")?, w.f("contentTime")?))).collect();
                    if let Some(a) = el.kid("Audio") {
                        let sound = me.sound(a)?;
                        // The sound's tempo, from the first and last warp marker.
                        let w = match (warps.first(), warps.last()) {
                            (Some(a), Some(b)) if b.1 > a.1 && b.0 > a.0 => Some((b.0 - a.0) / (b.1 - a.1) * 60.0),
                            _ => None,
                        };
                        // More than two say where it speeds up and slows down.
                        let pins = match warps.len() {
                            0..=2 => vec![],
                            _ => warps.iter().map(|x| crate::model::Pin { at: x.1, beat: x.0 }).collect(),
                        };
                        let along = AudioPart { warp: w, pins, ..Default::default() };
                        audio = sound.map(|s| AudioPart {
                            sound: s,
                            offset: match w {
                                Some(_) => crate::stretch::secs_of(&along, play_start),
                                None => play_start,
                            },
                            gain: 0.0,
                            fade_in: to_beats(fade("fadeInTime")),
                            fade_out: to_beats(fade("fadeOutTime")),
                            reverse: false,
                            warp: w,
                            pins: along.pins.clone(),
                            transpose: 0.0,
                            ..Default::default()
                        });
                    }
                }
                "Clips" => {
                    for inner in el.all("Clip") {
                        let at = inner.f("time").unwrap_or(0.0) - play_start;
                        for k in &inner.kids {
                            if k.name == "Notes" {
                                for n in k.all("Note") {
                                    let t = at + n.f("time").unwrap_or(0.0);
                                    let d = n.f("duration").unwrap_or(0.25);
                                    if t >= 0.0 && t < length {
                                        notes.push(Note {
                                            key: n.f("key").unwrap_or(60.0) as u8,
                                            start: t,
                                            length: d,
                                            velocity: n.f("vel").unwrap_or(0.8) as f32,
                                            ..Default::default()
                                        });
                                    }
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
            Ok(())
        };
        for k in &c.kids {
            if k.name == "Lanes" {
                for kk in &k.kids {
                    collect(kk, self)?;
                }
            } else {
                collect(k, self)?;
            }
        }
        if let Some(cl) = self.set.clip_mut(id) {
            if let Some(n) = c.attr("name") {
                cl.name = n.into();
            }
            cl.mute = c.attr("enable") == Some("false");
            cl.notes = notes;
            cl.audio = audio;
        }
        Ok(())
    }

    /// The sound an Audio element plays, taken out of the zip (once) into the folder.
    fn sound(&mut self, a: &El) -> Result<Option<u64>, String> {
        let Some(path) = a.kid("File").and_then(|f| f.attr("path")) else { return Ok(None) };
        if let Some(&s) = self.sounds.get(path) {
            return Ok(Some(s));
        }
        let external = a.kid("File").and_then(|f| f.attr("external")) == Some("true");
        let file = if external {
            PathBuf::from(path)
        } else {
            let mut bytes = Vec::new();
            match self.zip.by_name(path) {
                Ok(mut f) => {
                    f.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
                }
                Err(_) => return Ok(None),
            }
            let name =
                Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or("sound.wav".into());
            let out = self.into.join(name);
            std::fs::write(&out, bytes).map_err(|e| e.to_string())?;
            out
        };
        let id = self.set.new_id();
        let name = file.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        self.set.sounds.push(Sound { id, name, path: file.to_string_lossy().into_owned() });
        self.sounds.insert(path.into(), id);
        Ok(Some(id))
    }
}

/// A track from elsewhere: a Prismo plugin it names becomes that instrument; anything else
/// plays Prism's Init until a plugin is chosen.
fn guess_instrument(ch: Option<&El>) -> Instrument {
    let dev = ch.and_then(|c| c.kid("Devices")).and_then(|d| d.kids.first());
    match dev.and_then(|d| d.attr("deviceID")) {
        Some("tech.normalvector.prismo.kit") => Instrument::kit(),
        Some("tech.normalvector.prismo.sampler") => Instrument::sampler("Keys"),
        _ => Instrument::prism(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_set_goes_out_and_comes_back() {
        let mut s = Set::demo();
        s.tempo_changes.push(TempoChange { beat: 16.0, bpm: 130.0, smooth: false });
        s.tempo_changes.push(TempoChange { beat: 24.0, bpm: 90.0, smooth: true });
        s.markers.push(Marker { beat: 8.0, name: "Drop & roll".into() });
        let bass = s.tracks[1].id;
        s.track_mut(bass).unwrap().lane_mut(&Target::Volume).points =
            vec![Point { beat: 0.0, value: -12.0, bend: 0.0 }, Point { beat: 4.0, value: -3.0, bend: 0.0 }];
        s.add_device(bass, "delay");
        let g = s.add_track_of("Group", Kind::Group, Instrument::kit());
        s.track_mut(bass).unwrap().output = Some(g);
        // An audio track playing a warped sound.
        let dir = std::env::temp_dir().join(format!("prismo-dp-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let wav = dir.join("loop.wav");
        crate::pool::write_wav(&wav, &vec![0.1f32; 2 * 48000], 48000).unwrap();
        let snd = s.new_id();
        s.sounds.push(Sound { id: snd, name: "loop".into(), path: wav.to_string_lossy().into() });
        let at = s.add_track_of("Loop", Kind::Audio, Instrument::kit());
        let c = s.add_clip(at, 4.0, 2.0).unwrap();
        s.clip_mut(c).unwrap().audio = Some(AudioPart {
            sound: snd,
            offset: 0.25,
            gain: 0.0,
            fade_in: 0.5,
            fade_out: 0.0,
            reverse: false,
            warp: Some(100.0),
            transpose: 0.0,
            ..Default::default()
        });
        let bytes = export(&s, None).unwrap();
        let back = import(&bytes, &dir.join("in")).unwrap();
        assert_eq!(back.name, s.name);
        assert_eq!(back.tempo, s.tempo);
        assert_eq!(back.tempo_changes, s.tempo_changes);
        assert_eq!(back.markers, s.markers);
        assert_eq!(back.tracks.len(), s.tracks.len());
        for (a, b) in s.tracks.iter().zip(&back.tracks) {
            assert_eq!(a.name, b.name);
            assert_eq!(a.kind, b.kind);
            if a.kind == Kind::Instrument {
                assert_eq!(a.instrument, b.instrument);
            }
            assert!((a.volume - b.volume).abs() < 0.01, "{} {}", a.volume, b.volume);
            assert!((a.pan - b.pan).abs() < 1e-4);
            assert_eq!(a.devices, b.devices);
            assert_eq!(a.clips.len(), b.clips.len());
            for (x, y) in a.clips.iter().zip(&b.clips) {
                assert_eq!((x.start, x.length, &x.name), (y.start, y.length, &y.name));
                assert_eq!(x.notes, y.notes);
            }
        }
        let lp = back.tracks.iter().find(|t| t.name == "Loop").unwrap();
        let a = lp.clips[0].audio.as_ref().unwrap();
        assert!((a.warp.unwrap() - 100.0).abs() < 1e-6 && (a.offset - 0.25).abs() < 1e-6 && a.fade_in == 0.5, "{a:?}");
        let file = &back.sounds.iter().find(|x| x.id == a.sound).unwrap().path;
        assert_eq!(std::fs::read(file).unwrap(), std::fs::read(&wav).unwrap());
        let _ = std::fs::remove_dir_all(&dir);
        let bb = back.tracks.iter().find(|t| t.name == "Bass").unwrap();
        assert_eq!(bb.output.and_then(|g| back.track(g)).map(|g| g.name.as_str()), Some("Group"));
        let vol = bb.automation.iter().find(|l| l.target == Target::Volume).unwrap();
        assert_eq!(vol.points.len(), 2);
        assert!((vol.points[0].value + 12.0).abs() < 0.01);
    }
}
