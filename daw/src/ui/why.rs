//! Why something didn't work, in words that say what to do about it: what the computer and the
//! readers of files say is for whoever wrote them.

/// What a part of the reason says, and what's said in its place.
const PLAIN: &[(&[&str], &str)] = &[
    (&["os error 2)", "os error 3)"], "it isn't there any more. Has it been moved or renamed?"),
    (&["os error 13)", "os error 1)", "os error 5)"], "the computer won't let Prismo in there. Try another folder"),
    (&["os error 28)", "os error 112)"], "the disk is full. Make some room and try again"),
    (&["os error 30)"], "that disk can only be read from. Try another folder"),
    (&["os error 21)"], "that's a folder"),
    (&["stream did not contain valid UTF-8"], "it isn't a Prismo song"),
    (&["newer than this Prismo"], "it was made with a newer Prismo. Get the latest one to open it"),
    // JSON that stops short, or isn't what a song is made of.
    (&["EOF while parsing"], "it's damaged, and the end of it is missing"),
    (&[" at line ", "invalid type", "missing field", "unknown variant"], "it's damaged, or isn't a Prismo song"),
    (
        &["no suitable format reader", "can't read it:", "no audio in it", "no sample rate"],
        "it isn't a sound Prismo can read. WAV, MP3, FLAC, AIFF, OGG and M4A are",
    ),
    (
        &["that isn't a Live set", "no project in it", "not a DAWproject", "unbalanced"],
        "it's damaged, or isn't from another DAW",
    ),
    (&["not a MIDI file", "a bad number", "cut short", "SMPTE"], "it's damaged, or isn't a MIDI file"),
    (
        &["no audio output device"],
        "there's nothing to play through. Plug in headphones or speakers, then look in Setup",
    ),
];

/// A reason in plain words, or as it was.
pub fn why(said: &str) -> String {
    if let Some((_, plain)) = PLAIN.iter().find(|(of, _)| of.iter().any(|o| said.contains(o))) {
        return plain.to_string();
    }
    match said.find(" (os error") {
        Some(i) => said[..i].to_lowercase(),
        None => said.to_string(),
    }
}

/// A line of status with its reason, after the first colon, in plain words.
pub fn line(status: &str) -> Option<String> {
    let bad = ["Couldn't", "Can't", "No audio"].iter().any(|w| status.starts_with(w));
    let (what, said) = status.split_once(": ").filter(|_| bad)?;
    let plain = why(said);
    (plain != said).then(|| format!("{what}: {plain}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reasons_are_plain() {
        for e in [2, 13, 28] {
            let said = std::io::Error::from_raw_os_error(e).to_string();
            assert!(!why(&said).contains("os error"), "{said}");
        }
        let l = line("Couldn't open it: EOF while parsing a value at line 1 column 0").unwrap();
        assert_eq!(l, "Couldn't open it: it's damaged, and the end of it is missing");
        // Said once is enough, and what's already plain stays.
        assert_eq!(line(&l), None);
        assert_eq!(line("Couldn't make the sounds: it needs a name"), None);
        assert_eq!(line("Opened"), None);
        for (_, plain) in PLAIN {
            assert_eq!(why(plain), *plain);
        }
    }
}
