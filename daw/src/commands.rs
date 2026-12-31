// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! What `prismo` does without a window: `prismo --bounce SONG.prismo OUT.wav`, and the rest.

use std::path::{Path, PathBuf};

use prismo_daw::export::{self, Format, Options};
use prismo_daw::model::Set;
use prismo_daw::pool::Pool;
use prismo_daw::report::against::Changes;
use prismo_daw::report::{Bars, Listening};
use prismo_daw::ui::App;
use prismo_daw::{als, audio, clap_host, dawproject, library, load, sandbox};

const RATE: f64 = 48000.0;
/// How long a script's loops are written out for, in beats.
const BEATS: f64 = 32.0;

const HELP: &str = "\
prismo [SONG.prismo|SONG.wish|SET.als|SONG.dawproject|SOUND.wav|NOTES.mid]
prismo --bounce SONG.prismo OUT.wav|.flac|.mp3|.ogg [--lufs N]
prismo --wish SONG.wish [OUT.wav|OUT.prismo] [--beats N]
prismo --report SONG.prismo|SONG.wish [--bars 9-16] [--json] [--picture OUT.png [--track NAME]] [--against OLD.prismo]
prismo --headless [SONG.prismo] [--silent]
prismo --mcp [SONG.prismo [--silent]]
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
        "--report" => report(rest),
        "--headless" => headless(rest),
        "--mcp" => mcp(rest),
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
    let load::Song { set, pool, lost } = load::song(Path::new(input), RATE)?;
    lost.iter().for_each(|l| eprintln!("prismo: {l}"));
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
    let (set, said) = load::script(Path::new(input), option(args, "--beats").unwrap_or(BEATS))?;
    said.iter().for_each(|line| println!("{line}"));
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

/// Say what a song sounds like, or what's different in it from how it was. The words go to standard output, and
/// whatever's to be said about making them to standard error.
fn report(args: &[String]) -> Result<(), String> {
    const TAKES: [&str; 5] = ["--bars", "--picture", "--track", "--against", "--beats"];
    let mut input = None;
    let mut rest = args.iter();
    while let Some(a) = rest.next() {
        match a.as_str() {
            "--json" => {}
            a if TAKES.contains(&a) => {
                rest.next().filter(|v| !v.starts_with("--")).ok_or(format!("{a} needs something after it"))?;
            }
            a if a.starts_with("--") => return Err(format!("--report has no {a}")),
            _ if input.is_some() => return Err(format!("one song at a time: what's {a} for?")),
            _ => input = Some(a),
        }
    }
    let Some(input) = input else { usage("--report") };
    let bars = match word(args, "--bars") {
        Some(said) => Some(Bars::read(said).ok_or(format!("--bars {said}: say it like 9-16, or 9"))?),
        None => None,
    };
    let beats = match word(args, "--beats") {
        Some(said) => said.parse().map_err(|_| format!("--beats {said}: it's to be a number"))?,
        None => BEATS,
    };
    let (picture, track) = (word(args, "--picture"), word(args, "--track").map(String::as_str));
    if picture.is_none() && track.is_some() {
        return Err("--track is for a picture: say where that's to go, with --picture OUT.png".into());
    }
    // So that a slip can't write over the song.
    if let Some(out) = picture.filter(|out| !out.to_lowercase().ends_with(".png")) {
        return Err(format!("--picture {out}: its name has to end with .png"));
    }
    clap_host::set_main_thread();
    let listen = |file: &String| {
        let song = if file.ends_with(".wish") {
            let (set, said) = load::script(Path::new(file), beats)?;
            said.iter().for_each(|line| eprintln!("{line}"));
            load::Song { set, pool: Pool { rate: RATE, ..Default::default() }, lost: vec![] }
        } else {
            load::song(Path::new(file), RATE)?
        };
        Listening::to(song, bars).map_err(|e| format!("{file}: {e}"))
    };
    let heard = listen(input)?;
    if let Some(out) = picture {
        write(out, heard.picture(track)?)?;
        eprintln!("{out}: a picture of it");
    }
    let json = args.iter().any(|a| a == "--json");
    let now = heard.report();
    match word(args, "--against") {
        Some(old) => {
            let changes = Changes::between(&now, &listen(old)?.report());
            say(&changes, json)
        }
        None => say(&now, json),
    }
}

/// In words, or as data.
fn say(what: &(impl serde::Serialize + std::fmt::Display), json: bool) -> Result<(), String> {
    let all = if json { serde_json::to_string_pretty(what).map_err(|e| e.to_string())? } else { what.to_string() };
    println!("{}", all.trim_end());
    Ok(())
}

/// Keep a song open with no window, and do what's asked for on standard input. An empty song, if none's named.
fn headless(args: &[String]) -> Result<(), String> {
    let (song, silent) = song_to_keep("--headless", args)?;
    let out = prismo_daw::headless::only_answers().map_err(|e| format!("nowhere to answer: {e}"))?;
    let app = kept_open(song, silent)?;
    let from = std::io::BufReader::new(std::io::stdin());
    // Whoever was asking has gone, if it can't be answered.
    let _ = prismo_daw::headless::run(app, from, out);
    Ok(())
}

/// A song for an agent that speaks MCP: one of its own, or the one that's open in the window.
fn mcp(args: &[String]) -> Result<(), String> {
    let (song, silent) = song_to_keep("--mcp", args)?;
    let out = prismo_daw::headless::only_answers().map_err(|e| format!("nowhere to answer: {e}"))?;
    if song.is_none() {
        if silent {
            return Err("--silent is for a song of its own: say which".into());
        }
        return prismo_daw::mcp::on_the_open_one(out).map_err(|e| e.to_string());
    }
    let app = kept_open(song, silent)?;
    prismo_daw::mcp::on_a_song(app, out);
    Ok(())
}

/// Which song, and whether it's to be silent.
fn song_to_keep<'a>(command: &str, args: &'a [String]) -> Result<(Option<&'a String>, bool), String> {
    let mut song = None;
    let mut silent = false;
    for a in args {
        match a.as_str() {
            "--silent" => silent = true,
            a if a.starts_with("--") => return Err(format!("{command} has no {a}")),
            _ if song.is_some() => return Err(format!("one song at a time: what's {a} for?")),
            _ => song = Some(a),
        }
    }
    Ok((song, silent))
}

fn kept_open(song: Option<&String>, silent: bool) -> Result<App, String> {
    let set = song.map_or(Ok(Set::default()), |s| open(s))?;
    prismo_daw::ui::load_sandbox();
    clap_host::set_main_thread();
    Ok(App::headless(set, song.map(PathBuf::from), silent))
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

/// What comes after an option, if it's there.
fn word<'a>(args: &'a [String], name: &str) -> Option<&'a String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1))
}

/// The same, if it's a number.
fn option(args: &[String], name: &str) -> Option<f64> {
    word(args, name).and_then(|v| v.parse().ok())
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
