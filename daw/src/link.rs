// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The way in for agents to the song that's open in the window. While it's open ([`Door`]), `prismo --mcp` comes in
//! by it ([`Way`]) and sends requests as lines of JSON, each answered with a line.
//!
//! It's a socket in a folder that only its owner can open, or on Windows a pipe that takes nobody from elsewhere.
//! Nothing's on the network.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::{oneshot, watch};

use crate::ask::Wrong;
use crate::mcp::Asked;

/// The longest line there can be.
const LONGEST: u64 = 16 << 20;
/// The most agents at once.
const MOST: usize = 8;

/// Why an agent's been let go of. It's told, in the last line it gets.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Bye {
    #[default]
    Not,
    /// It was disconnected, and isn't to come back by itself.
    SentAway,
    /// The door's shut.
    Shut,
}

/// Where the way in is.
pub fn place() -> PathBuf {
    crate::ui::data_dir().join("agents.d").join("socket")
}

/// The way in, while it's open. Letting go of it shuts it.
pub struct Door {
    came: Receiver<Asked>,
    inside: Arc<AtomicUsize>,
    /// Those told to go so far, and why the last were.
    bye: watch::Sender<(usize, Bye)>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Door {
    pub fn open(at: &Path) -> Result<Door, String> {
        let (to, came) = channel();
        let (bye, told) = watch::channel((0, Bye::Not));
        let (ready, is_ready) = channel();
        let inside = Arc::new(AtomicUsize::new(0));
        let (at, count) = (at.to_path_buf(), inside.clone());
        let go = move || {
            let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build();
            let runtime = match runtime {
                Ok(r) => r,
                Err(e) => {
                    let _ = ready.send(Err(e.to_string()));
                    return;
                }
            };
            runtime.block_on(async {
                match ways::Listener::at(&at).await {
                    Ok(l) => {
                        let _ = ready.send(Ok(()));
                        answer_the_door(l, to, told, count).await;
                    }
                    Err(e) => {
                        let _ = ready.send(Err(e));
                    }
                }
            });
            runtime.shutdown_timeout(Duration::from_millis(200));
        };
        let thread = std::thread::Builder::new().name("agents".into()).spawn(go).map_err(|e| e.to_string())?;
        is_ready.recv().unwrap_or(Err("it stopped".into()))?;
        Ok(Door { came, inside, bye, thread: Some(thread) })
    }

    /// The next request, if one's come.
    pub fn next(&self) -> Option<Asked> {
        self.came.try_recv().ok()
    }

    /// How many agents are connected.
    pub fn agents(&self) -> usize {
        self.inside.load(Ordering::Relaxed)
    }

    /// Disconnect them all. Others can still come.
    pub fn send_away(&self) {
        self.bye.send_modify(|b| *b = (b.0 + 1, Bye::SentAway));
    }
}

impl Drop for Door {
    fn drop(&mut self) {
        self.bye.send_modify(|b| *b = (b.0 + 1, Bye::Shut));
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

async fn answer_the_door(
    mut l: ways::Listener,
    to: Sender<Asked>,
    told: watch::Receiver<(usize, Bye)>,
    inside: Arc<AtomicUsize>,
) {
    let mut all = tokio::task::JoinSet::new();
    let mut shut = told.clone();
    loop {
        tokio::select! {
            came = l.accept() => match came {
                Ok(io) if inside.load(Ordering::Relaxed) < MOST => {
                    inside.fetch_add(1, Ordering::Relaxed);
                    let (to, told, inside) = (to.clone(), told.clone(), inside.clone());
                    all.spawn(async move {
                        let _ = look_after(io, to, told).await;
                        inside.fetch_sub(1, Ordering::Relaxed);
                    });
                }
                Ok(_) => {}
                // Too many files open, say. It may be better in a moment.
                Err(_) => tokio::time::sleep(Duration::from_millis(200)).await,
            },
            _ = shut.wait_for(|b| b.1 == Bye::Shut) => break,
            Some(_) = all.join_next(), if !all.is_empty() => {}
        }
    }
    drop(l);
    // They're told, and it doesn't wait long for any that aren't listening.
    let _ = tokio::time::timeout(Duration::from_millis(300), async { while all.join_next().await.is_some() {} }).await;
}

/// One agent, for as long as it's here.
async fn look_after(
    io: impl AsyncRead + AsyncWrite,
    to: Sender<Asked>,
    mut told: watch::Receiver<(usize, Bye)>,
) -> std::io::Result<()> {
    told.mark_unchanged();
    let (from, mut back) = tokio::io::split(io);
    let mut from = BufReader::new(from);
    let work = async {
        loop {
            let mut line = vec![];
            // (A line that's too long is cut, and then it isn't JSON.)
            if (&mut from).take(LONGEST).read_until(b'\n', &mut line).await? == 0 {
                return std::io::Result::Ok(());
            }
            let (answer, came) = oneshot::channel();
            let line = String::from_utf8_lossy(&line).trim().to_string();
            if to.send(Asked { line, answer }).is_err() {
                return Ok(());
            }
            let Ok(said) = came.await else { return Ok(()) };
            back.write_all(format!("{said}\n").as_bytes()).await?;
            back.flush().await?;
        }
    };
    tokio::select! {
        done = work => return done,
        _ = told.changed() => {}
    }
    let why = if told.borrow().1 == Bye::SentAway { "sent_away" } else { "shut" };
    back.write_all(format!("{}\n", json!({"bye": why})).as_bytes()).await?;
    back.shutdown().await
}

/// An agent's end of it. It comes in when there's something to ask, and again if Prismo's been closed and opened.
pub struct Way {
    at: PathBuf,
    runtime: tokio::runtime::Runtime,
    io: Option<BufReader<ways::Client>>,
    /// It was disconnected from the window: that's not for it to undo.
    sent_away: bool,
}

impl Way {
    pub fn to(at: PathBuf) -> std::io::Result<Way> {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
        Ok(Way { at, runtime, io: None, sent_away: false })
    }

    /// Ask something, and wait for the answer.
    pub fn ask(&mut self, line: &str) -> String {
        let Way { at, runtime, io, sent_away } = self;
        runtime.block_on(async {
            if io.is_none() && !*sent_away {
                *io = ways::connect(at).await.ok().map(BufReader::new);
            }
            let Some(to) = io.as_mut().filter(|_| !*sent_away) else {
                return if *sent_away { was_sent_away() } else { no_way_in() };
            };
            let mut said = String::new();
            // If it can't be written, there may still be a last word to read.
            let _ = to.write_all(format!("{line}\n").as_bytes()).await;
            let _ = to.flush().await;
            let read = to.read_line(&mut said).await;
            let answer: Value = serde_json::from_str(&said).unwrap_or_default();
            let end = match answer["bye"].as_str() {
                None if matches!(read, Ok(n) if n > 0) => return said.trim_end().into(),
                Some("sent_away") => {
                    *sent_away = true;
                    was_sent_away()
                }
                Some(_) => no_way_in(),
                None => refusal(
                    "Prismo has closed",
                    "Ask again once it's open. If this was to change the song, read it to see whether it did",
                ),
            };
            // Whichever it was, that's the end of this one.
            *io = None;
            end
        })
    }
}

fn refusal(what: &str, hint: &str) -> String {
    json!({"ok": false, "wrong": Wrong::new(what, Some(hint))}).to_string()
}

fn no_way_in() -> String {
    refusal(
        "Prismo isn't open, or it doesn't let agents in",
        "In Prismo, open Setup and switch on Let agents use Prismo. Then ask again",
    )
}

fn was_sent_away() -> String {
    refusal(
        "You were disconnected from Prismo's window",
        "Leave the song alone. Whoever's it is can let you back by starting this server again",
    )
}

#[cfg(unix)]
mod ways {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    use std::path::{Path, PathBuf};

    use tokio::net::{UnixListener, UnixStream};

    pub type Client = UnixStream;

    pub async fn connect(at: &Path) -> std::io::Result<Client> {
        UnixStream::connect(at).await
    }

    pub struct Listener {
        l: UnixListener,
        at: PathBuf,
        /// Which file it is: another Prismo may have put its own there since.
        id: Option<u64>,
    }

    fn id(at: &Path) -> Option<u64> {
        use std::os::unix::fs::MetadataExt;
        std::fs::metadata(at).ok().map(|m| m.ino())
    }

    impl Listener {
        pub async fn at(at: &Path) -> Result<Listener, String> {
            let dir = at.parent().ok_or("it has no folder")?;
            let said = |e: std::io::Error| format!("{}: {e}", at.display());
            std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir).map_err(said)?;
            // (It may have been there already, open to others.)
            std::fs::set_permissions(dir, PermissionsExt::from_mode(0o700)).map_err(said)?;
            if UnixStream::connect(at).await.is_ok() {
                return Err("another Prismo that's open has them".into());
            }
            // One left behind by a Prismo that didn't get to tidy up.
            let _ = std::fs::remove_file(at);
            let l = UnixListener::bind(at).map_err(said)?;
            std::fs::set_permissions(at, PermissionsExt::from_mode(0o600)).map_err(said)?;
            Ok(Listener { l, id: id(at), at: at.into() })
        }

        pub async fn accept(&mut self) -> std::io::Result<UnixStream> {
            self.l.accept().await.map(|c| c.0)
        }
    }

    impl Drop for Listener {
        fn drop(&mut self) {
            if self.id.is_some() && id(&self.at) == self.id {
                let _ = std::fs::remove_file(&self.at);
            }
        }
    }
}

#[cfg(windows)]
mod ways {
    use std::path::Path;

    use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeClient, NamedPipeServer, PipeMode, ServerOptions};

    pub type Client = NamedPipeClient;

    /// The pipe for a place: they've names of their own, not files'.
    fn name(at: &Path) -> String {
        let plain = |c: char| if c.is_alphanumeric() { c } else { '-' };
        format!(r"\\.\pipe\prismo-{}", at.to_string_lossy().chars().map(plain).collect::<String>())
    }

    pub async fn connect(at: &Path) -> std::io::Result<Client> {
        ClientOptions::new().open(name(at))
    }

    pub struct Listener {
        next: NamedPipeServer,
        name: String,
    }

    /// Windows lets only its owner (and the computer's administrators) write to one unless it's told otherwise.
    fn another(name: &str, first: bool) -> std::io::Result<NamedPipeServer> {
        ServerOptions::new()
            .pipe_mode(PipeMode::Byte)
            .first_pipe_instance(first)
            .reject_remote_clients(true)
            .create(name)
    }

    impl Listener {
        pub async fn at(at: &Path) -> Result<Listener, String> {
            let name = name(at);
            let next = another(&name, true).map_err(|_| "another Prismo that's open has them".to_string())?;
            Ok(Listener { next, name })
        }

        pub async fn accept(&mut self) -> std::io::Result<NamedPipeServer> {
            self.next.connect().await?;
            Ok(std::mem::replace(&mut self.next, another(&self.name, false)?))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("prismo-link-{name}-{}", std::process::id())).join("socket")
    }

    /// Asks, on a thread of its own, while the door's end answers.
    fn ask(door: Option<&Door>, mut way: Way, line: &'static str) -> (Way, Value) {
        let asking = std::thread::spawn(move || {
            let said = way.ask(line);
            (way, serde_json::from_str(&said).unwrap())
        });
        while !asking.is_finished() {
            if let Some(a) = door.and_then(Door::next) {
                a.answer.send(json!({"ok": true, "heard": a.line}).to_string()).unwrap();
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        asking.join().unwrap()
    }

    fn agents(door: &Door, n: usize) {
        for _ in 0..1000 {
            if door.agents() == n {
                return;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        panic!("{} agents, not {n}", door.agents());
    }

    fn why(v: &Value) -> &str {
        v["wrong"]["what"].as_str().unwrap()
    }

    #[test]
    fn an_agent_comes_and_goes() {
        let at = place("goes");
        let way = Way::to(at.clone()).unwrap();
        let (way, said) = ask(None, way, "hello");
        assert!(why(&said).contains("isn't open") && said["wrong"]["try"].as_str().unwrap().contains("Setup"));

        let door = Door::open(&at).unwrap();
        let (way, said) = ask(Some(&door), way, "hello");
        assert_eq!(said["heard"], "hello");
        agents(&door, 1);
        assert!(Door::open(&at).err().unwrap().contains("another Prismo"));

        // Shut, it's told so, and there's nothing there. Open again, it can come back.
        drop(door);
        assert!(!at.exists());
        let (way, said) = ask(None, way, "hello");
        assert!(why(&said).contains("doesn't let agents in"));
        let door = Door::open(&at).unwrap();
        let (way, said) = ask(Some(&door), way, "again");
        assert_eq!(said["heard"], "again");

        // Sent away, it stays away, though another can come.
        door.send_away();
        agents(&door, 0);
        for _ in 0..2 {
            let (_, said) = ask(Some(&door), Way::to(at.clone()).unwrap(), "another");
            assert_eq!(said["heard"], "another");
        }
        let (way, said) = ask(Some(&door), way, "hello");
        assert!(why(&said).contains("disconnected"));
        let (way, said) = ask(Some(&door), way, "hello");
        assert!(why(&said).contains("disconnected"));
        drop(way);
        agents(&door, 0);
    }

    /// Even in the middle of something.
    #[test]
    fn shutting_it_doesnt_wait_for_an_answer() {
        let at = place("shut");
        let door = Door::open(&at).unwrap();
        let mut way = Way::to(at).unwrap();
        let asking = std::thread::spawn(move || way.ask("slow"));
        let slow = loop {
            if let Some(a) = door.next() {
                break a;
            }
            std::thread::sleep(Duration::from_millis(2));
        };
        let began = std::time::Instant::now();
        drop(door);
        assert!(asking.join().unwrap().contains("doesn't let agents in"));
        assert!(began.elapsed() < Duration::from_secs(1));
        let _ = slow.answer.send(String::new());
    }

    #[cfg(unix)]
    #[test]
    fn only_its_owner_can_open_it() {
        use std::os::unix::fs::PermissionsExt;
        let at = place("owner");
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        let _door = Door::open(&at).unwrap();
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!((mode(&at), mode(at.parent().unwrap())), (0o600, 0o700));
    }
}
