// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The tests' own plugins, built as they're needed (None where there's no C compiler to hand).

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

/// parts.c: several outputs, notes of its own.
pub fn parts() -> Option<PathBuf> {
    static BUILT: OnceLock<Option<PathBuf>> = OnceLock::new();
    BUILT
        .get_or_init(|| {
            let here = Path::new(env!("CARGO_MANIFEST_DIR"));
            let to = std::env::temp_dir().join(format!("prismo-parts-{}.clap", std::process::id()));
            let ok = Command::new("cc")
                .args(["-std=c11", "-O1", "-shared", "-fPIC", "-o"])
                .arg(&to)
                .arg(here.join("tests/plugins/parts.c"))
                .arg("-I")
                .arg(here.join("../plugin/third_party/clap/include"))
                .status()
                .is_ok_and(|s| s.success());
            ok.then_some(to)
        })
        .clone()
}
