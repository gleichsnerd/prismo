// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Fonts made here, small and by hand, read and played.

use super::*;

const RATE: f64 = 48000.0;

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("prismo-fonts-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A second of a tone.
fn tone(hz: f64) -> Vec<f32> {
    (0..RATE as usize).map(|i| (0.5 * (std::f64::consts::TAU * hz * i as f64 / RATE).sin()) as f32).collect()
}

fn wav(path: &Path, mono: &[f32]) {
    let both: Vec<f32> = mono.iter().flat_map(|x| [*x, *x]).collect();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, crate::audio::wav(&both, RATE as u32)).unwrap();
}

// ---- a SoundFont, written out

type Gens<'a> = &'a [(u16, i16)];

fn chunk(name: &[u8], body: &[u8]) -> Vec<u8> {
    let mut c = [name, &(body.len() as u32).to_le_bytes(), body].concat();
    c.resize(c.len().next_multiple_of(2), 0);
    c
}

fn named(name: &str) -> Vec<u8> {
    let mut n = name.as_bytes().to_vec();
    n.resize(20, 0);
    n
}

/// Rows of names, each with some zones, as the tables have them: names, bags, and what's said.
fn tables(all: &[(Vec<u8>, &[Gens])], after: &[u8]) -> [Vec<u8>; 3] {
    let [mut heads, mut bags, mut gens] = [vec![], vec![], vec![]];
    let (mut bag, mut gn) = (0u16, 0u16);
    for (head, zones) in all {
        heads.extend([head, &bag.to_le_bytes()[..], after].concat());
        for z in *zones {
            bags.extend([gn.to_le_bytes(), [0; 2]].concat());
            z.iter().for_each(|(g, x)| gens.extend([g.to_le_bytes(), x.to_le_bytes()].concat()));
            bag += 1;
            gn += z.len() as u16;
        }
    }
    bags.extend([gn.to_le_bytes(), [0; 2]].concat());
    gens.extend([0; 4]);
    [heads, bags, gens]
}

/// `presets`: name, program, bank and zones. `samples`: a name, its sound, the other side of it and
/// which side it is.
fn soundfont(
    presets: &[(&str, u16, u16, &[Gens])],
    instruments: &[&[Gens]],
    samples: &[(&str, Vec<f32>, u16, u16)],
) -> Vec<u8> {
    let head = |n: &str, p: u16, b: u16| [named(n), p.to_le_bytes().to_vec(), b.to_le_bytes().to_vec()].concat();
    let mut ps: Vec<(Vec<u8>, &[Gens])> = presets.iter().map(|p| (head(p.0, p.1, p.2), p.3)).collect();
    ps.push((head("EOP", 0, 0), &[]));
    let mut is: Vec<(Vec<u8>, &[Gens])> = instruments.iter().map(|z| (named("one"), *z)).collect();
    is.push((named("EOI"), &[]));
    let ([phdr, pbag, pgen], [inst, ibag, igen]) = (tables(&ps, &[0; 12]), tables(&is, &[]));
    let (mut smpl, mut shdr) = (vec![], vec![]);
    for (name, x, link, kind) in samples {
        let from = (smpl.len() / 2) as u32;
        let to = from + x.len() as u32;
        x.iter().for_each(|x| smpl.extend(((x * 32767.0) as i16).to_le_bytes()));
        smpl.extend([0; 92]);
        shdr.extend(named(name));
        // (A hundred turns of 480 Hz, a hundred frames each.)
        [from, to, from + 10000, from + 20000, RATE as u32].iter().for_each(|n| shdr.extend(n.to_le_bytes()));
        shdr.extend([71, 0]);
        shdr.extend([link.to_le_bytes(), kind.to_le_bytes()].concat());
    }
    shdr.extend([0; 46]);
    let list = |kind: &[u8], all: &[(&[u8], &Vec<u8>)]| {
        let body: Vec<u8> = all.iter().flat_map(|(n, b)| chunk(n, b)).collect();
        chunk(b"LIST", &[kind, &body].concat())
    };
    let tables = list(
        b"pdta",
        &[
            (b"phdr", &phdr),
            (b"pbag", &pbag),
            (b"pmod", &vec![0; 10]),
            (b"pgen", &pgen),
            (b"inst", &inst),
            (b"ibag", &ibag),
            (b"imod", &vec![0; 10]),
            (b"igen", &igen),
            (b"shdr", &shdr),
        ],
    );
    chunk(b"RIFF", &[b"sfbk".to_vec(), list(b"sdta", &[(b"smpl", &smpl)]), tables].concat())
}

const LEFT: u16 = 4;
const RIGHT: u16 = 2;

/// A keyboard in stereo that holds its notes, a drum, and one that's quieter in two layers.
fn made(at: &Path) -> PathBuf {
    let x = tone(480.0);
    let loud = |by: i16| -> Vec<(u16, i16)> { vec![(44, i16::from_le_bytes([0, 63])), (48, by), (53, 0)] };
    let bytes = soundfont(
        &[
            ("Keys", 4, 0, &[&[(41, 0)]]),
            ("Kit", 0, 128, &[&[(41, 1)]]),
            // Said for the preset: 100 more of quiet, and an octave up.
            ("Layers", 5, 0, &[&[(48, 100), (51, 12)], &[(41, 2)]]),
        ],
        &[
            &[&[(54, 1), (36, -12000)], &[(17, -500), (53, 0)], &[(17, 500), (53, 1)]],
            &[&[(43, i16::from_le_bytes([36, 36])), (57, 3), (58, 36), (53, 0)]],
            &[&loud(200), &[(44, i16::from_le_bytes([64, 127])), (8, 6000), (53, 0)]],
        ],
        &[("L", x.clone(), 1, LEFT), ("R", x.iter().map(|x| x * 0.5).collect(), 0, RIGHT)],
    );
    let p = at.join("Made.sf2");
    std::fs::write(&p, bytes).unwrap();
    p
}

/// A note for a second, then half of one more: both sides.
fn play(path: &Path, choice: &Choice, note: i32, hit: f32) -> (Vec<f32>, Vec<f32>) {
    let inst = instrument(path, choice);
    let Instrument::Font { path, preset, .. } = &inst else { panic!() };
    let sound = load(path, preset).unwrap();
    let s = unsafe { ffi::prismo_sampler_new(RATE as f32, 128) };
    let mut out = vec![];
    unsafe {
        sound.give(s);
        for (k, v) in inst.values() {
            let k = std::ffi::CString::new(k.as_str()).unwrap();
            let at = ffi::prismo_sampler_param_find(k.as_ptr());
            assert!(at >= 0, "{k:?}");
            ffi::prismo_sampler_set(s, at, *v);
        }
        ffi::prismo_sampler_note_on(s, note, hit);
        for n in [RATE as usize, RATE as usize / 2] {
            let mut b = vec![0f32; n * 2];
            for part in b.chunks_mut(256) {
                ffi::prismo_sampler_render_add(s, part.as_mut_ptr(), part.len() as i32 / 2);
            }
            out.extend(b);
            ffi::prismo_sampler_note_off(s, note);
        }
        ffi::prismo_sampler_free(s);
    }
    (out.iter().step_by(2).copied().collect(), out.iter().skip(1).step_by(2).copied().collect())
}

fn level(x: &[f32]) -> f32 {
    (x.iter().map(|x| x * x).sum::<f32>() / x.len() as f32).sqrt()
}

/// How often it goes up through nothing in a second.
fn hz(x: &[f32]) -> f32 {
    x.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count() as f32 * RATE as f32 / x.len() as f32
}

#[test]
fn a_soundfont() {
    let d = dir("sf2");
    let p = made(&d);
    let all = contents(&p).unwrap();
    let listed: Vec<_> = all.iter().map(|c| (c.id.as_str(), c.name.as_str())).collect();
    assert_eq!(listed, [("0:4", "Keys"), ("0:5", "Layers"), ("128:0", "Kit")]);
    assert!(instrument(&p, &all[2]).is_drums() && !instrument(&p, &all[0]).is_drums());

    // The two sides are one place on the keys, still on their own sides, and held by their loop.
    let keys = parse(&p, "0:4").unwrap();
    assert_eq!((keys.places.len(), keys.missing), (1, 0));
    let (l, r) = play(&p, &all[0], 71, 1.0);
    let late = 40000..47000;
    assert!((hz(&l[late.clone()]) - 480.0).abs() < 8.0, "{}", hz(&l[late.clone()]));
    let sides = level(&l[late.clone()]) / level(&r[late.clone()]);
    assert!((sides - 2.0).abs() < 0.05, "{sides}");
    assert!(level(&l[60000..]) < 1e-3, "let go of, it stops");
    let (up, _) = play(&p, &all[0], 83, 1.0);
    assert!((hz(&up[late.clone()]) - 960.0).abs() < 8.0);

    // Four tenths of the 30 dB that's said in all, for the soft one; and the hard one's darker.
    let layers = parse(&p, "0:5").unwrap();
    let gain = |i: usize| layers.places[i].zone.gain_db - layers.places[1].zone.gain_db;
    assert!((gain(0) + 8.0).abs() < 0.01, "{}", gain(0));
    assert!((layers.places[1].env.cutoff - 261.6).abs() < 1.0);
    assert_eq!(layers.places[0].zone.tune, 12.0);
    let _ = std::fs::remove_dir_all(&d);
}

/// Whatever's cut off or scribbled over, it's said to be damaged or it plays: it never falls over.
#[test]
fn a_damaged_soundfont() {
    let d = dir("damaged");
    let whole = std::fs::read(made(&d)).unwrap();
    let p = d.join("bad.sf2");
    let look = |b: &[u8]| {
        std::fs::write(&p, b).unwrap();
        for c in contents(&p).unwrap_or_default() {
            let _ = settings(&p, &c.id);
            let _ = make(&p, &c.id, ROOM);
        }
    };
    let tables = whole.len() - 1000;
    for cut in (0..200).chain(tables..whole.len()).step_by(7) {
        look(&whole[..cut]);
    }
    let mut n = 1u32;
    for _ in 0..150 {
        let mut b = whole.clone();
        for _ in 0..4 {
            n = n.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            b[tables + (n >> 8) as usize % 1000] = (n >> 24) as u8;
        }
        look(&b);
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn an_sfz() {
    let d = dir("sfz");
    wav(&d.join("Samples/Low One.wav"), &tone(240.0));
    wav(&d.join("Samples/high.wav"), &tone(480.0));
    std::fs::write(d.join("more.txt"), "<region> sample=$HIGH.wav lokey=60 hikey=c6 pitch_keycenter=71\n").unwrap();
    let p = d.join("Two.sfz");
    let text = "// a remark\n#define $HIGH high\n<control> default_path=samples\\\n\
                <global> ampeg_release=0.05 /* and\nmore */ amp_veltrack=0\n<group> volume=-6\n\
                <region> sample=low one.wav hikey=59 pitch_keycenter=b3 loop_mode=loop_continuous loop_start=0 loop_end=47999\n\
                #include \"more.txt\"\n<region> sample=gone.wav key=100\n";
    std::fs::write(&p, text).unwrap();
    let all = contents(&p).unwrap();
    assert_eq!((all.len(), all[0].name.as_str()), (1, "Two"));
    let parsed = parse(&p, "").unwrap();
    assert_eq!((parsed.places.len(), parsed.missing), (2, 1));
    assert_eq!(files_of(&p).len(), 4);
    for (note, want) in [(59, 240.0), (47, 120.0), (71, 480.0)] {
        let (l, _) = play(&p, &all[0], note, 0.3);
        assert!((hz(&l[10000..40000]) - want).abs() < 4.0, "{note}: {}", hz(&l[10000..40000]));
        // However hard it's hit, and six decibels down.
        let db = 20.0 * (level(&l[10000..40000]) / 0.3536).log10();
        assert!((db + 6.0).abs() < 0.5, "{db}");
    }
    let _ = std::fs::remove_dir_all(&d);
}

/// Keys that change what the others do are sounds of their own here.
#[test]
fn ways_to_play_an_sfz() {
    let d = dir("ways");
    wav(&d.join("a.wav"), &tone(240.0));
    let p = d.join("Bow.sfz");
    let text = "<global> sw_lokey=0 sw_hikey=1 sw_default=1\n<group> sw_last=0 sw_label=Pluck\n<region> sample=a.wav key=60\n\
                <group> sw_last=1 sw_label=Long\n<region> sample=a.wav lokey=0 hikey=127\n<region> sample=a.wav trigger=release\n";
    std::fs::write(&p, text).unwrap();
    let all = contents(&p).unwrap();
    assert_eq!(all.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Bow (Long)", "Bow (Pluck)"]);
    assert_eq!(all.iter().map(|c| parse(&p, &c.id).unwrap().places.len()).collect::<Vec<_>>(), [2, 1]);
    // One that includes itself comes to an end.
    std::fs::write(d.join("round.sfz"), "#include \"round.sfz\"\n<region> sample=a.wav\n").unwrap();
    assert!(contents(&d.join("round.sfz")).is_ok());
    std::fs::write(d.join("empty.sfz"), "nothing").unwrap();
    assert!(contents(&d.join("empty.sfz")).is_err());
    let _ = std::fs::remove_dir_all(&d);
}

/// From disk it sounds as it does from memory.
#[test]
fn too_big_for_memory() {
    let d = dir("big");
    let p = d.join("Long.sfz");
    let long: Vec<f32> = (0..5).flat_map(|_| tone(240.0)).collect();
    wav(&d.join("long.wav"), &long);
    std::fs::write(&p, "<region> sample=long.wav").unwrap();
    let small = make(&p, "", ROOM).unwrap();
    let big = make(&p, "", 0).unwrap();
    assert!(big.on_disk() && !small.on_disk());
    let render = |l: &Loaded| {
        let mut b = vec![0f32; 48000];
        unsafe {
            let s = ffi::prismo_sampler_new(RATE as f32, 128);
            l.give(s);
            ffi::prismo_sampler_note_on(s, 60, 1.0);
            for part in b.chunks_mut(256) {
                ffi::prismo_sampler_render_add(s, part.as_mut_ptr(), part.len() as i32 / 2);
            }
            ffi::prismo_sampler_free(s);
        }
        b
    };
    let (a, b) = (render(&small), render(&big));
    assert!(level(&a) > 0.05);
    let off = a.iter().zip(&b).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
    assert!(off < 1e-3, "{off}");
    let _ = std::fs::remove_dir_all(&d);
}

/// Copied beside a song, with its recordings where it looks for them, once.
#[test]
fn brought_along() {
    let d = dir("bring");
    wav(&d.join("lib/Samples/a.wav"), &tone(240.0));
    let p = d.join("lib/programs/One.sfz");
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(&p, "<region> sample=../Samples/a.wav").unwrap();
    let to = d.join("song/Samples");
    let (at, copied) = bring(&p, &to).unwrap();
    assert_eq!((at.as_path(), copied), (to.join("One/programs/One.sfz").as_path(), 2));
    assert_eq!(parse(&at, "").unwrap().missing, 0);
    assert_eq!(bring(&p, &to).unwrap(), (at, 0));
    // Another of the same name is kept apart.
    std::fs::write(&p, "<region> sample=../Samples/a.wav key=60").unwrap();
    assert_eq!(bring(&p, &to).unwrap().0, to.join("One 2/programs/One.sfz"));
    let sf = made(&d);
    assert_eq!(bring(&sf, &to).unwrap(), (to.join("Made.sf2"), 1));
    let _ = std::fs::remove_dir_all(&d);
}
