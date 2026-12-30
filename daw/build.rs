// Prismo's engines, compiled into the DAW from their sources beside it in the monorepo:
// Prismo Engine (Prism), Prismo Sampler, Prismo Kit and Prismo Instruments, all C11.
use std::path::{Path, PathBuf};

fn sources(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let p = entry.unwrap().path();
        if p.is_dir() {
            out.extend(sources(&p));
        } else if p.extension().is_some_and(|e| e == "c") {
            out.push(p);
        }
    }
    out.sort();
    out
}

fn build(name: &str, src: &str, includes: &[&str]) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut b = cc::Build::new();
    b.std("c11").warnings(false).opt_level(2);
    if !b.get_compiler().is_like_msvc() {
        b.flag("-fno-math-errno").flag("-fno-trapping-math");
    }
    for inc in includes {
        b.include(root.join(inc));
    }
    for s in sources(&root.join(src)) {
        println!("cargo:rerun-if-changed={}", s.display());
        b.file(s);
    }
    b.compile(name);
}

/// Ableton Link, and the little there is between it and the DAW (C++, headers only).
fn link() {
    let target = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let mut b = cc::Build::new();
    b.cpp(true).std("c++17").warnings(false).opt_level(2).file("src/link.cpp");
    b.include("vendor/link/include").include("vendor/asio/include");
    match target.as_str() {
        "macos" => b.define("LINK_PLATFORM_MACOSX", "1").define("LINK_PLATFORM_UNIX", "1"),
        "windows" => b.define("LINK_PLATFORM_WINDOWS", "1").define("_WIN32_WINNT", "0x0A00"),
        _ => b.define("LINK_PLATFORM_LINUX", "1").define("LINK_PLATFORM_UNIX", "1"),
    };
    b.compile("prismo_link");
    if target == "linux" {
        println!("cargo:rustc-link-lib=atomic");
    }
    if target == "windows" {
        for l in ["ws2_32", "iphlpapi", "winmm"] {
            println!("cargo:rustc-link-lib={l}");
        }
    }
    println!("cargo:rerun-if-changed=src/link.cpp");
    println!("cargo:rerun-if-changed=vendor/link/include/ableton/LinkAudio.hpp");
}

/// The instruments' factory sounds, as a table of (instrument, name, JSON).
fn presets() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../instruments/presets");
    println!("cargo:rerun-if-changed={}", dir.display());
    let inside = |dir: &Path| {
        let mut v: Vec<PathBuf> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).collect();
        v.sort();
        v
    };
    let mut table = String::from("pub const FACTORY: &[(&str, &str, &str)] = &[\n");
    for of in inside(&dir).into_iter().filter(|p| p.is_dir()) {
        println!("cargo:rerun-if-changed={}", of.display());
        for file in inside(&of).into_iter().filter(|p| p.extension().is_some_and(|e| e == "json")) {
            let (of, name) = (of.file_name().unwrap().to_str().unwrap(), file.file_stem().unwrap().to_str().unwrap());
            let file = file.canonicalize().unwrap();
            table.push_str(&format!("    ({of:?}, {name:?}, include_str!({:?})),\n", file.to_str().unwrap()));
        }
    }
    table.push_str("];\n");
    std::fs::write(Path::new(&std::env::var("OUT_DIR").unwrap()).join("instrument_presets.rs"), table).unwrap();
}

fn main() {
    link();
    presets();
    build("prismo_engine", "engine/src", &["engine/include", "engine/src"]);
    build("prismo_fonts", "sampler/fonts", &["sampler/include", "sampler/fonts"]);
    build("prismo_sampler", "sampler/src", &["sampler/include", "sampler/src"]);
    build("prismo_kit", "kit/src", &["kit/include", "kit/src", "sampler/include"]);
    build("prismo_instruments", "instruments/src", &["instruments/include", "instruments/src"]);
    println!("cargo:rerun-if-changed=../engine/include/prismo_engine.h");
    println!("cargo:rerun-if-changed=../sampler/include/prismo_sampler.h");
    println!("cargo:rerun-if-changed=../sampler/include/prismo_fonts.h");
    println!("cargo:rerun-if-changed=../kit/include/prismo_kit.h");
    println!("cargo:rerun-if-changed=../instruments/include/prismo_instruments.h");
}
