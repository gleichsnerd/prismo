// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! A plugin in its own process: it plays, its parameters and state cross, and when its process
//! dies the player hears silence (never hangs), then it starts again with its state.

use std::path::Path;

use prismo_daw::clap_host;

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

/// One at a time: they're timed, and a machine can be busy.
static ALONE: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn a_plugin_that_crashes_comes_back() {
    // A busy computer can miss a block or two.
    let plays = |p: &mut clap_host::Processor, out: &mut [f32]| {
        let heard = (0..20).any(|_| {
            p.process(None, out, 9600, false);
            std::thread::sleep(std::time::Duration::from_millis(5));
            rms(out) > 1e-3
        });
        assert!(heard, "it plays");
    };
    let _alone = ALONE.lock();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../plugin/build/prismo.clap");
    if !path.exists() {
        eprintln!("skipped: build plugin/ first");
        return;
    }
    prismo_daw::sandbox::set_exe(env!("CARGO_BIN_EXE_prismo").into());
    prismo_daw::sandbox::set_enabled(true);
    let list = clap_host::list(&path).unwrap();
    let synth = list.iter().find(|i| i.name == "Prismo").unwrap_or(&list[0]);
    let (inst, mut proc) = clap_host::load(&path, &synth.id, 48000.0, 512).unwrap();
    let pid = inst.pid().expect("a process of its own");
    assert!(inst.params.len() > 100);

    let mut out = vec![0f32; 2 * 9600];
    proc.note_on(60, 1.0);
    plays(&mut proc, &mut out);

    // A parameter set from here shows there; state crosses both ways.
    let i = inst.params.iter().position(|p| p.spec.label.to_lowercase().contains("cutoff")).unwrap_or(0);
    proc.set_param(i, inst.params[i].spec.min);
    proc.process(None, &mut out, 512, false);
    let v = inst.value(inst.params[i].id).unwrap();
    assert!((v - inst.params[i].spec.min).abs() < 1e-3, "{v}");
    let state = inst.save().expect("its state");
    assert!(inst.load_state(&state));

    // Its process dies: silence, quickly, not a hang.
    unsafe { libc::kill(pid as i32, libc::SIGKILL) };
    std::thread::sleep(std::time::Duration::from_millis(100));
    let t = std::time::Instant::now();
    proc.note_on(64, 1.0);
    proc.process(None, &mut out, 4800, false);
    assert!(t.elapsed() < std::time::Duration::from_millis(1500), "{:?}", t.elapsed());
    assert_eq!(rms(&out[..2 * 4800]), 0.0);

    // The next chores start it again, at its last state.
    inst.idle();
    assert_eq!(inst.take_restarts(), 1);
    assert_ne!(inst.pid(), Some(pid));
    let v = inst.value(inst.params[i].id).unwrap();
    assert!((v - inst.params[i].spec.min).abs() < 1e-3, "state back: {v}");
    proc.set_param(i, inst.params[i].spec.def);
    proc.note_on(62, 1.0);
    plays(&mut proc, &mut out);
    prismo_daw::sandbox::set_enabled(false);
}

/// One of Apple's Audio Units in its own process, its window opened by that process.
#[cfg(target_os = "macos")]
#[test]
fn a_mac_plugin_opens_a_window_of_its_own() {
    use std::time::{Duration, Instant};
    prismo_daw::sandbox::set_exe(env!("CARGO_BIN_EXE_prismo").into());
    let (inst, mut proc) = prismo_daw::sandbox::load(Path::new("AudioUnit"), "aumu:dls :appl", 48000.0, 512).unwrap();
    assert_eq!(inst.gui().map(|g| g.1), Some(true), "a window of its own");
    let (w, h) = inst.open_gui(None).expect("it opens");
    eprintln!("its window: {w} x {h}");
    assert!(w > 50 && h > 50);
    // It plays, and answers, with the window up.
    let mut out = vec![0f32; 2 * 512];
    let (mut loud, mut slowest) = (0f32, Duration::ZERO);
    proc.note_on(60, 1.0);
    for _ in 0..200 {
        let t = Instant::now();
        proc.process(None, &mut out, 512, false);
        slowest = slowest.max(t.elapsed());
        loud = loud.max(rms(&out));
        std::thread::sleep(Duration::from_millis(5));
    }
    eprintln!("loudest block {loud}, slowest {slowest:?}");
    assert!(loud > 1e-4, "it plays: {loud}");
    assert!(inst.save().is_some_and(|s| !s.is_empty()), "it answers");
    inst.close_gui();
    inst.open_gui(None).expect("it opens again");
}

mod plugins;

/// Its other outputs, the notes it makes and the time cross too.
#[test]
fn everything_crosses() {
    let _alone = ALONE.lock();
    let Some(path) = plugins::parts() else { return };
    prismo_daw::sandbox::set_exe(env!("CARGO_BIN_EXE_prismo").into());
    prismo_daw::sandbox::set_enabled(true);
    let (inst, mut p) = clap_host::load(&path, "test.parts", 48000.0, 256).unwrap();
    assert!(inst.pid().is_some());
    // The first answer can be slow in coming on a busy machine.
    warm(&mut p);
    assert_eq!(inst.offers.outs, ["Snare", "Output 3", "Room"]);
    assert!(inst.offers.notes);
    let now = prismo_daw::wire::Now { tempo: 90.0, beat: 8.0, per_frame: 0.001, playing: 1, ..Default::default() };
    p.begin(now);
    let mut out = vec![0f32; 2 * 256];
    p.note_on(127, 1.0);
    p.process(None, &mut out[..200], 100, false);
    p.note_on(61, 1.0);
    p.process(None, &mut out[200..], 156, false);
    assert!((out[0] - 0.09).abs() < 1e-6 && (out[1] - 0.008).abs() < 1e-6, "{:?}", &out[..4]);
    assert!((out[201] - 0.0081).abs() < 1e-6, "the second piece is further on: {}", out[201]);
    let w = p.wired();
    assert_eq!((w.outs[0][199], w.outs[0][200], w.outs[0][511], w.outs[1][300]), (0.0, 0.25, 0.25, 0.0));
    assert_eq!(w.notes.iter().map(|e| (e.frame, e.on, e.key)).collect::<Vec<_>>(), [(100, true, 73)]);
}

/// Play until it answers.
fn warm(p: &mut clap_host::Processor) {
    let mut out = [0f32; 64];
    p.note_on(60, 1.0);
    let from = std::time::Instant::now();
    while out[0] == 0.0 {
        assert!(from.elapsed().as_secs() < 5, "it never answered");
        p.begin(Default::default());
        p.process(None, &mut out, 32, false);
        // As a sound card would: leaving the processor to it in between.
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    p.note_off(60);
    p.begin(Default::default());
    p.process(None, &mut out, 32, false);
}

/// Held up for a while, it's not taken for dead: it goes on where it was, with what was played.
#[cfg(unix)]
#[test]
fn slow_is_not_dead() {
    let _alone = ALONE.lock();
    let Some(path) = plugins::parts() else { return };
    prismo_daw::sandbox::set_exe(env!("CARGO_BIN_EXE_prismo").into());
    prismo_daw::sandbox::set_enabled(true);
    let (inst, mut p) = clap_host::load(&path, "test.parts", 48000.0, 256).unwrap();
    warm(&mut p);
    let pid = inst.pid().unwrap();
    let kill = |how: &str| std::process::Command::new("kill").args([how, &pid.to_string()]).status().unwrap();
    kill("-STOP");
    let mut out = [0f32; 64];
    p.process(None, &mut out, 32, false);
    p.note_on(64, 1.0);
    // While it's held up, nobody waits for it.
    let from = std::time::Instant::now();
    for _ in 0..50 {
        p.process(None, &mut out, 32, false);
    }
    assert!(from.elapsed().as_millis() < 500 && out[0] == 0.0);
    kill("-CONT");
    std::thread::sleep(std::time::Duration::from_millis(50));
    let mut heard = false;
    for _ in 0..50 {
        p.process(None, &mut out, 32, false);
        heard |= out[0] == 0.25;
    }
    assert!(heard, "the note that was played meanwhile");
    assert_eq!(inst.pid(), Some(pid), "and it wasn't started again");
}

/// A control turned in a plugin's own window is told of once it's been let go of, from either side of a process.
#[test]
fn what_its_window_moved() {
    let _alone = ALONE.lock();
    let Some(path) = plugins::parts() else { return };
    prismo_daw::sandbox::set_enabled(false);
    let (inst, mut proc) = clap_host::load(&path, "test.parts", 48000.0, 512).unwrap();
    let mut out = vec![0f32; 2 * 512];
    proc.note_on(126, 1.0);
    proc.process(None, &mut out, 512, false);
    inst.idle();
    assert!(inst.take_moves().is_empty(), "it may not be done yet");
    std::thread::sleep(std::time::Duration::from_millis(250));
    assert_eq!(inst.take_moves(), [(7, 0.75)]);
    assert!(inst.take_moves().is_empty(), "once is enough");
}
