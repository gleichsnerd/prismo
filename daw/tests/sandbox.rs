// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! A plugin in its own process: it plays, its parameters and state cross, and when its process
//! dies the player hears silence (never hangs), then it starts again with its state.

use std::path::Path;

use prismo_daw::clap_host;

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

#[test]
fn a_plugin_that_crashes_comes_back() {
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
    proc.process(None, &mut out, 9600, false);
    assert!(rms(&out) > 1e-3, "it plays: {}", rms(&out));

    // a parameter set from here shows there; state crosses both ways
    let i = inst.params.iter().position(|p| p.spec.label.to_lowercase().contains("cutoff")).unwrap_or(0);
    proc.set_param(i, inst.params[i].spec.min);
    proc.process(None, &mut out, 512, false);
    let v = inst.value(inst.params[i].id).unwrap();
    assert!((v - inst.params[i].spec.min).abs() < 1e-3, "{v}");
    let state = inst.save().expect("its state");
    assert!(inst.load_state(&state));

    // its process dies: silence, quickly, not a hang
    unsafe { libc::kill(pid as i32, libc::SIGKILL) };
    std::thread::sleep(std::time::Duration::from_millis(100));
    let t = std::time::Instant::now();
    proc.note_on(64, 1.0);
    proc.process(None, &mut out, 4800, false);
    assert!(t.elapsed() < std::time::Duration::from_millis(500), "{:?}", t.elapsed());
    assert_eq!(rms(&out[..2 * 4800]), 0.0);

    // the next chores start it again, at its last state
    inst.idle();
    assert_eq!(inst.take_restarts(), 1);
    assert_ne!(inst.pid(), Some(pid));
    let v = inst.value(inst.params[i].id).unwrap();
    assert!((v - inst.params[i].spec.min).abs() < 1e-3, "state back: {v}");
    proc.set_param(i, inst.params[i].spec.def);
    proc.note_on(62, 1.0);
    proc.process(None, &mut out, 9600, false);
    assert!(rms(&out) > 1e-3, "it plays again: {}", rms(&out));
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
    // it plays, and answers, with the window up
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
