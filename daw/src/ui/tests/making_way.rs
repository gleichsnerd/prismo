// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
use super::*;

fn unsaved(path: Option<PathBuf>) -> App {
    let mut app = App::new(Set::demo(), path, false);
    let _ = app.update(Message::SetName("My masterpiece".into()));
    let _ = app.update(Message::Released);
    app
}

/// A song that isn't saved is asked about before another takes its place, however that's come to.
#[test]
fn it_asks_first() {
    let dir = std::env::temp_dir().join(format!("prismo-way-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let other = dir.join("other.prismo");
    std::fs::write(&other, Set::demo().to_json()).unwrap();
    for m in [Message::New, Message::Template("beat".into()), Message::OpenPath(other)] {
        // Stay
        let mine = dir.join("mine.prismo");
        let mut app = unsaved(Some(mine.clone()));
        app.home = true;
        let _ = app.update(m.clone());
        assert!(app.closing.is_some() && app.set.name == "My masterpiece", "{m:?}");
        let _ = app.update(Message::Close(Close::Stay));
        assert!(app.closing.is_none() && app.leaving.is_none() && app.set.name == "My masterpiece");
        // Save, and go on.
        let _ = app.update(m.clone());
        let _ = app.update(Message::Close(Close::Save));
        assert!(app.closing.is_none() && app.set.name != "My masterpiece", "{m:?}: {}", app.status);
        let kept = Set::from_json(&std::fs::read_to_string(&mine).unwrap()).unwrap();
        assert_eq!(kept.name, "My masterpiece");
        // Go on without: and even so, Undo has it.
        let mut app = unsaved(None);
        let _ = app.update(m.clone());
        let _ = app.update(Message::Close(Close::Lose));
        assert!(app.closing.is_none() && app.set.name != "My masterpiece", "{m:?}");
        let _ = app.update(Message::Undo);
        assert_eq!(app.set.name, "My masterpiece", "{m:?}");
        // With nothing to lose, there's nothing to ask.
        let mut app = App::new(Set::demo(), None, false);
        let _ = app.update(m.clone());
        assert!(app.closing.is_none(), "{m:?}");
    }
    // The autosave isn't written over by the song it's to replace.
    let mut app = unsaved(None);
    app.leaving = Some(Box::new(Message::RestoreAutosave));
    let last = app.last_save;
    let _ = app.update(Message::Autosave);
    assert_eq!(app.last_save, last);
    let _ = app.update(Message::Close(Close::Stay));
    let _ = app.update(Message::RestoreAutosave);
    assert!(app.closing.is_some() && app.set.name == "My masterpiece");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Its sounds come back with it, and none of the other song's under the same number.
#[test]
fn undo_brings_its_sounds_back() {
    let mut app = unsaved(None);
    let _ = app.update(Message::Template("empty".into()));
    let _ = app.update(Message::Close(Close::Lose));
    app.pool.sounds.insert(1, Arc::new(pool::Audio::new(vec![0.0; 8])));
    let _ = app.update(Message::Undo);
    assert!(app.pool.sounds.is_empty());
}

/// Undo leads back to the song before, and to its file: saving goes there, and never over the other.
#[test]
fn undo_goes_back_to_its_file() {
    let dir = std::env::temp_dir().join(format!("prismo-way-back-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (mine, other) = (dir.join("mine.prismo"), dir.join("other.prismo"));
    let theirs = Set { name: "Theirs".into(), ..Set::demo() }.to_json();
    let name = |p: &PathBuf| Set::from_json(&std::fs::read_to_string(p).unwrap()).unwrap().name;
    let wish = dir.join("beat.wish");
    std::fs::write(&wish, "bpm(120)").unwrap();
    let another = Set { name: "Brought in".into(), ..Set::demo() };
    for m in [
        Message::New,
        Message::Template("beat".into()),
        Message::OpenPath(other.clone()),
        Message::OpenPath(wish),
        Message::ImportedProject(Some(Ok((another, vec![])))),
    ] {
        std::fs::write(&other, &theirs).unwrap();
        let _ = std::fs::remove_file(&mine);
        let mut app = unsaved(Some(mine.clone()));
        app.home = true;
        let _ = app.update(m.clone());
        let _ = app.update(Message::Close(Close::Lose));
        let to = app.path.clone();
        assert_ne!(to, Some(mine.clone()), "{m:?}");
        let _ = app.update(Message::Undo);
        assert_eq!((app.set.name.as_str(), &app.path), ("My masterpiece", &Some(mine.clone())), "{m:?}");
        let _ = app.update(Message::Redo);
        assert_eq!(app.path, to, "{m:?}: and there again");
        let _ = app.update(Message::Undo);
        let _ = app.update(Message::Save);
        assert_eq!((name(&mine).as_str(), name(&other).as_str()), ("My masterpiece", "Theirs"), "{m:?}");
    }
    // A step within a song leaves its file be, even one it was saved to since.
    let mut app = unsaved(None);
    let _ = app.update(Message::Saved(Some(mine.clone())));
    let _ = app.update(Message::Undo);
    assert_eq!(app.path, Some(mine));
    let _ = std::fs::remove_dir_all(&dir);
}
