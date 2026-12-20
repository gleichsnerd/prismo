// Prismo's engines, compiled into the DAW from their sources beside it in the monorepo:
// Prismo Engine (Prism), Prismo Sampler and Prismo Kit, all C11.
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

fn main() {
    build("prismo_engine", "engine/src", &["engine/include", "engine/src"]);
    build("prismo_sampler", "sampler/src", &["sampler/include", "sampler/src"]);
    build("prismo_kit", "kit/src", &["kit/include", "kit/src", "sampler/include"]);
    println!("cargo:rerun-if-changed=../engine/include/prismo_engine.h");
    println!("cargo:rerun-if-changed=../sampler/include/prismo_sampler.h");
    println!("cargo:rerun-if-changed=../kit/include/prismo_kit.h");
}
