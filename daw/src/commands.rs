// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! What `prismo` does without a window: `prismo --bounce SONG.prismo OUT.wav`, and the rest.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use prismo_daw::export::{self, Format, Options};
use prismo_daw::model::Set;
use prismo_daw::pool::{self, Pool};
use prismo_daw::{als, audio, clap_host, dawproject, library, mine, sandbox, script};

const RATE: f64 = 48000.0;

const HELP: &str = "\
prismo [SONG.prismo|SONG.wish|SET.als|SONG.dawproject|SOUND.wav|NOTES.mid]
prismo --bounce SONG.prismo OUT.wav|.flac|.mp3|.ogg [--lufs N]
prismo --wish SONG.wish [OUT.wav|OUT.prismo] [--beats N]
prismo --library FOLDER
prismo --write-demo OUT.prismo
prismo --convert IN.prismo|IN.als|IN.dawproject OUT.dawproject|OUT.prismo
prismo --plugins [PLUGIN.clap|PLUGIN.vst3]";

/// Do what was asked for, if it's one of these. What went wrong is for whoever typed it to read.
pub fn run(args: &[String]) -> Option<Result<(), String>> {
    let (name, rest) = args.split_first()?;
    Some(match name.as_str() {
        "--bounce" => bounce(rest),
        "--wish" => wish(rest),
        "--library" => make_library(rest),
        "--write-demo" => {
            let out = rest.first().map_or("first-light.prismo", String::as_str);
            write(out, Set::demo().to_json())
        }
        "--plugin-host" => sandbox::host_main(rest),
        "--plugins" => plugins(rest.first()),
        "--convert" => convert(rest),
        "-h" | "--help" => {
            println!("{HELP}");
            Ok(())
        }
        _ => return None,
    })
}

/// Render a song to a file, in the format its name ends with. A `.wav` is 32-bit float.
fn bounce(args: &[String]) -> Result<(), String> {
    let [input, output, ..] = args else { usage("--bounce") };
    let mut set = open(input)?;
    let folder = Path::new(input).parent().map(Path::to_path_buf).unwrap_or_default();
    for name in mine::locate(&mut set, &folder) {
        eprintln!("prismo: the recording {name} plays couldn't be found");
    }
    let mut pool = Pool { rate: RATE, ..Default::default() };
    for sound in &set.sounds {
        // One beside the project is written without its folder.
        let path = folder.join(&sound.path);
        match pool::load(&path, RATE) {
            Ok(audio) => {
                pool.sounds.insert(sound.id, Arc::new(audio));
            }
            Err(e) => eprintln!("prismo: {}: {e}", path.display()),
        }
    }
    set.settle(|id| pool.sounds.get(&id).map(|a| a.frames as f64 / pool.rate));
    let format = match Path::new(output).extension().and_then(|e| e.to_str()) {
        Some("flac") => Format::Flac24,
        Some("mp3") => Format::Mp3(320),
        Some("ogg") => Format::Ogg(8),
        _ => Format::WavFloat,
    };
    let options = Options { format, lufs: option(args, "--lufs").map(|n| n as f32), ..Options::default() };
    let (audio, _) = export::render(&set, &pool, &options);
    write(output, export::encode(&audio, &options).map_err(|e| format!("{output}: {e}"))?)?;
    say_length(output, &audio);
    Ok(())
}

/// Run a Wish script into a new song: its calls build it, and its loops are written out over `--beats`
/// (32). Then render it, or save the song, or print it.
fn wish(args: &[String]) -> Result<(), String> {
    let Some(input) = args.first() else { usage("--wish") };
    let text = read(input)?;
    let name = Path::new(input).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let mut set = Set { name, ..Set::default() };
    let beats = option(args, "--beats").unwrap_or(32.0);
    let log = script::bake(&mut set, &text, 0.0, beats).map_err(|e| format!("{input}: {e}"))?;
    log.iter().for_each(|line| println!("{line}"));
    set.script = text;
    match args.get(1).filter(|a| !a.starts_with("--")) {
        Some(out) if out.ends_with(".prismo") || out.ends_with(".json") => {
            write(out, set.to_json())?;
            println!("{out}: {} tracks", set.tracks.len());
        }
        Some(out) => {
            let audio = audio::bounce(&set, &Pool { rate: RATE, ..Default::default() }, RATE, 2.0);
            write(out, audio::wav(&audio, RATE as u32))?;
            say_length(out, &audio);
        }
        None => println!("{}", set.to_json()),
    }
    Ok(())
}

fn make_library(args: &[String]) -> Result<(), String> {
    let Some(folder) = args.first() else { usage("--library") };
    let made = library::make(Path::new(folder), &Default::default()).map_err(|e| format!("{folder}: {e}"))?;
    println!("{folder}: {made} sounds made");
    Ok(())
}

/// What a plugin's file offers, or every plugin in the usual folders.
fn plugins(file: Option<&String>) -> Result<(), String> {
    let found = match file {
        Some(f) => clap_host::list(Path::new(f)).map_err(|e| format!("{f}: {e}"))?,
        None => prismo_daw::ui::scan_safely(),
    };
    for p in found {
        let kind = if p.instrument { "\tinstrument" } else { "" };
        println!("{}#{}\t{}\t{}{kind}", p.path.display(), p.id, p.name, p.vendor);
    }
    Ok(())
}

/// A song from one kind of file to another, by what their names end with.
fn convert(args: &[String]) -> Result<(), String> {
    let [input, output, ..] = args else { usage("--convert") };
    let (from, to) = (PathBuf::from(input), PathBuf::from(output));
    let kind = |p: &Path| p.extension().and_then(|e| e.to_str()).unwrap_or("").to_string();
    let set = match kind(&from).as_str() {
        "dawproject" => {
            let name = to.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let sounds = to.with_file_name(format!("{name} audio"));
            let bytes = std::fs::read(&from).map_err(|e| format!("{input}: {e}"))?;
            dawproject::import(&bytes, &sounds).map_err(|e| format!("{input}: {e}"))?
        }
        "als" => {
            let (set, left) = als::open(&from).map_err(|e| format!("{input}: {e}"))?;
            left.iter().for_each(|l| eprintln!("couldn't bring over: {l}"));
            set
        }
        _ => open(input)?,
    };
    if kind(&to) == "dawproject" {
        write(output, dawproject::export(&set, from.parent()).map_err(|e| format!("{output}: {e}"))?)
    } else {
        write(output, set.to_json())
    }
}

pub fn open(path: &str) -> Result<Set, String> {
    Set::from_json(&read(path)?).map_err(|e| format!("{path}: {e}"))
}

fn read(path: &str) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))
}

fn write(path: &str, what: impl AsRef<[u8]>) -> Result<(), String> {
    std::fs::write(path, what).map_err(|e| format!("{path}: {e}"))
}

/// The number after an option, if it's there.
fn option(args: &[String], name: &str) -> Option<f64> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).and_then(|v| v.parse().ok())
}

/// Say how a command's used, when it wasn't used like that.
fn usage(name: &str) -> ! {
    let line = HELP.lines().find(|l| l.contains(name)).unwrap_or_default();
    eprintln!("usage: {line}");
    std::process::exit(2)
}

fn say_length(path: &str, audio: &[f32]) {
    println!("{path}: {:.2} s", audio.len() as f64 / 2.0 / RATE);
}
