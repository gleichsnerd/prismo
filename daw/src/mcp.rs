// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Prismo as an MCP server (`prismo --mcp`), for Claude and other agents that speak it. Each of its tools is one of
//! the requests in `docs/agents.md`, sent as a line of JSON to whoever has the song, and what's answered put in words.
//! So there's nothing an agent can do here that it can't there, and the same limits hold.

use std::sync::Arc;
use std::sync::mpsc::{Sender, channel};

use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation, ListResourcesResult,
    ListToolsResult, PaginatedRequestParams, ReadResourceRequestParams, ReadResourceResponse, ReadResourceResult,
    Resource, ResourceContents, ServerCapabilities, ServerConfig, Tool, ToolAnnotations,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer, ServerHandler, ServiceExt};
use serde_json::{Map, Value, json};
use tokio::sync::oneshot;

use crate::headless;
use crate::ui::App;

/// The most an answer's to be, in letters: agents are told about ten thousand words at a time, and no more.
const MOST: usize = 40_000;
const REFERENCE: &str = "prismo://wish-reference";

const ABOUT: &str = "Prismo is a music program, and one song is open in it. To make or change music or sounds in Prismo, use these \
tools and not the prismo command, which only makes files. Read the song before changing it. Change it \
by running Wish, a small language for music based on Lua: read wish_reference first, and try code with check_wish. \
Each change is one step in Undo, and one that goes wrong changes nothing. report says what the song sounds like, by \
measuring it: whoever's song it is has the last word on whether it's any good. For a clean slate run \
host.clear(), and don't remove the tracks one by one. Save when they ask you to. Opening, exporting and recording are \
left to them.";

/// A request, and where its answer's to go.
pub struct Asked {
    pub line: String,
    pub answer: oneshot::Sender<String>,
}

/// Serve the song that `app` has, until whoever's asking has gone. The app stays on this thread, as plugins like.
pub fn on_a_song(app: App, out: std::fs::File) {
    let (to, asked) = channel();
    std::thread::spawn(move || serve(to, out));
    let _ = headless::keep(app, &asked, |app, a: Asked| {
        // (`quit` isn't one of the tools.)
        let (answer, _) = headless::answer(app, &a.line);
        let _ = a.answer.send(answer.to_string());
        Ok(true)
    });
}

/// Serve the song that's open in Prismo's window, if agents are let in to it.
pub fn on_the_open_one(out: std::fs::File) -> std::io::Result<()> {
    let mut way = crate::link::Way::to(crate::link::place())?;
    let (to, asked) = channel::<Asked>();
    std::thread::spawn(move || serve(to, out));
    for a in asked {
        let said = way.ask(&a.line);
        let _ = a.answer.send(said);
    }
    Ok(())
}

/// Speak MCP on standard input and `out`, passing on what's asked.
pub fn serve(to: Sender<Asked>, out: std::fs::File) {
    let Ok(at) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return };
    at.block_on(async {
        let io = (tokio::io::stdin(), tokio::fs::File::from_std(out));
        if let Ok(serving) = (Server { to }).serve(io).await {
            let _ = serving.waiting().await;
        }
    });
    // (One last read of the input may still be waiting.)
    at.shutdown_background();
}

struct Server {
    to: Sender<Asked>,
}

impl Server {
    async fn ask(&self, what: &Value) -> Option<Value> {
        let (answer, came) = oneshot::channel();
        self.to.send(Asked { line: what.to_string(), answer }).ok()?;
        serde_json::from_str(&came.await.ok()?).ok()
    }

    async fn call(&self, name: &str, args: Map<String, Value>) -> CallToolResult {
        if name == "wish_reference" {
            return words(wish::reference::page());
        }
        let what = match request(name, args) {
            Ok(what) => what,
            Err(e) => return CallToolResult::error(vec![ContentBlock::text(e)]),
        };
        let Some(mut a) = self.ask(&what).await else {
            return CallToolResult::error(vec![ContentBlock::text(
                "Prismo has closed, so there's no song to work on.",
            )]);
        };
        let picture = a["answer"].as_object_mut().and_then(|a| a.remove("picture"));
        let ok = a["ok"] == true;
        let said = in_words(name, a);
        let mut content = vec![ContentBlock::text(said)];
        if let Some(Value::String(png)) = picture {
            content.push(ContentBlock::image(png, "image/png"));
        }
        if ok { CallToolResult::success(content) } else { CallToolResult::error(content) }
    }
}

fn words(said: impl Into<String>) -> CallToolResult {
    CallToolResult::success(vec![ContentBlock::text(said)])
}

/// The request that a tool stands for.
fn request(tool: &str, args: Map<String, Value>) -> Result<Value, String> {
    let known = TOOLS.iter().find(|t| t.name == tool).ok_or_else(|| format!("There's no tool called {tool}"))?;
    if let Some(odd) = args.keys().find(|k| !known.takes.iter().any(|t| t.0 == **k)) {
        let takes: Vec<&str> = known.takes.iter().map(|t| t.0).collect();
        let takes = if takes.is_empty() { "nothing".into() } else { takes.join(", ") };
        return Err(format!("{tool} doesn't take {odd}. It takes {takes}"));
    }
    // What's left out, some agents send as nothing.
    let mut what: Map<String, Value> = args.into_iter().filter(|(_, v)| !v.is_null()).collect();
    let as_code = tool == "read_song" && what.remove("as_wish") == Some(true.into());
    let what_it_does = if as_code { "code" } else { known.does };
    what.insert("do".into(), what_it_does.into());
    Ok(what.into())
}

/// An answer, for reading.
fn in_words(tool: &str, mut a: Value) -> String {
    let lines = |v: &Value| -> Vec<String> {
        v.as_array().into_iter().flatten().filter_map(Value::as_str).map(Into::into).collect()
    };
    let mut out = vec![];
    if a["ok"] != true {
        let w = &a["wrong"];
        let mut what = w["what"].as_str().unwrap_or("It couldn't be done").trim_end_matches('.').to_string();
        if let Some(n) = w["line"].as_u64() {
            what += &format!(" (line {n})");
        }
        if let Some(l) = w["loop"].as_str() {
            what += &format!(" (in the loop {l})");
        }
        out.push(format!("Not done: {what}."));
        if let Some(hint) = w["try"].as_str() {
            out.push(format!("{}.", hint.trim_end_matches('.')));
        }
        // (Not from Prismo itself, if it can't be reached.)
        if a["bar"].is_u64() {
            out.push("The song is as it was.".into());
        }
    }
    let changed = lines(&a["changed"]);
    if !changed.is_empty() {
        out.push(format!("{}:", if tool == "check_wish" { "It would change" } else { "Changed" }));
        out.extend(changed.into_iter().map(|c| format!("- {c}")));
    } else if a["ok"] == true
        && matches!(tool, "run_wish" | "check_wish" | "do_command" | "go_back_to_version" | "run_script")
    {
        out.push(
            if tool == "check_wish" {
                "It would run, and change nothing in the song."
            } else {
                "Done. Nothing in the song is different."
            }
            .into(),
        );
    }
    let said = lines(&a["said"]);
    if !said.is_empty() {
        out.push("It said:".into());
        out.extend(said.into_iter().map(|c| format!("- {c}")));
    }
    if let Some(answer) = a.get_mut("answer").map(Value::take) {
        out.push(told(answer));
    }
    let loops = lines(&a["loops"]);
    if !loops.is_empty() {
        out.push(format!("Your loops that are going: {}.", loops.join(", ")));
    }
    if let Some(bar) = a["bar"].as_u64() {
        out.push(format!("({}, at bar {bar}.)", if a["playing"] == true { "Playing" } else { "Stopped" }));
    }
    out.join("\n")
}

/// What was asked to be told, if it isn't too much at once.
fn told(mut answer: Value) -> String {
    // A report's words have all of it that's to be read.
    if let Some(Value::String(w)) = answer.as_object_mut().and_then(|a| a.remove("words")) {
        return w.trim_end().into();
    }
    let long = |v: &Value| v.as_str().map_or_else(|| v.to_string(), Into::into);
    let mut said = long(&answer);
    if said.len() <= MOST {
        return said;
    }
    if let Some(tracks) = answer.get_mut("tracks").and_then(Value::as_array_mut) {
        for t in tracks {
            for part in ["clips", "effects"] {
                t[part] = t[part].as_array().map_or(0, Vec::len).into();
            }
        }
        said = format!(
            "It's a big song, so this has only how many clips and effects each track has. Ask for some tracks or bars \
             to see them.\n{}",
            long(&answer)
        );
        if said.len() <= MOST {
            return said;
        }
        // Then what they're called, and no more.
        let names: Vec<&str> =
            answer["tracks"].as_array().into_iter().flatten().filter_map(|t| t["name"].as_str()).collect();
        said = format!("It's a very big song. Ask for some of its {} tracks: {}", names.len(), names.join(", "));
    } else {
        said = format!("That's {} letters, too much to read at once. Ask for some tracks, or fewer bars.", said.len());
    }
    said.chars().take(MOST).collect()
}

/// A tool: what it's called, the request it sends, what it's for, and what it takes (with a `!` if it has to have it).
struct Kind {
    name: &'static str,
    does: &'static str,
    about: &'static str,
    takes: &'static [(&'static str, &'static str, &'static str)],
    /// Whether it leaves the song as it is.
    reads: bool,
}

const BARS: (&str, &str, &str) = ("bars", "string", "Some bars, like 9-16, or one, like 9. Left out: all of them.");
const TRACKS: (&str, &str, &str) = ("tracks", "strings", "The names of some tracks. Left out: all of them.");

const TOOLS: &[Kind] = &[
    Kind {
        name: "read_song",
        does: "song",
        about: "What's in the song: its tempo, key and parts, and each track with its sound, effects and clips. Ask \
                for some tracks or bars of a big one. With as_wish you get it as code, with every note and setting.",
        takes: &[TRACKS, BARS, ("as_wish", "boolean", "As Wish code, with the notes.")],
        reads: true,
    },
    Kind {
        name: "wish_reference",
        does: "",
        about: "Everything that can be written in Wish, each with an example. Read it before writing any.",
        takes: &[],
        reads: true,
    },
    Kind {
        name: "find_sounds",
        does: "sounds",
        about: "The names of sounds that a track can have, for host.add(name, sound) and track.instrument in Wish. With \
                no words it says what kinds there are.",
        takes: &[("find", "string", "Words that are in the name, like bass or warm.")],
        reads: true,
    },
    Kind {
        name: "find_effects",
        does: "effects",
        about: "The effects there are, for track:device(kind) in Wish. With a kind it gives that one's knobs, what they \
                go from and to, and in what.",
        takes: &[("kind", "string", "An effect's kind, like eq4.")],
        reads: true,
    },
    Kind {
        name: "check_wish",
        does: "check",
        about: "Try some Wish on a copy of the song: what it'd change and say, or what's wrong with it. The song isn't \
                touched.",
        takes: &[("wish", "string!", "The code.")],
        reads: true,
    },
    Kind {
        name: "run_wish",
        does: "wish",
        about: "Run some Wish on the song. It's all done or none of it is, and it's one step in Undo. The code itself \
                isn't shown to them: for a script they'll see and work on, it's write_script.",
        takes: &[("wish", "string!", "The code.")],
        reads: false,
    },
    Kind {
        name: "read_script",
        does: "script",
        about: "The script in Prismo's Wish tab, the code editor in the window that they write in too: what's in it, its \
                mistakes, and which of its loops are playing.",
        takes: &[],
        reads: true,
    },
    Kind {
        name: "write_script",
        does: "write_script",
        about: "Write in the Wish tab, where they see it and can go on with it. Read it first, as it may be theirs. Give \
                the whole of the new script, or only a piece to replace and what with. With run it's run as well, and if \
                it can't be, it isn't written. It's one step in Undo.",
        takes: &[
            ("script", "string", "All of the script, in place of what's there."),
            ("replace", "string", "Or a piece of what's there, just as it's written and only there once."),
            ("with", "string", "What goes in its place. Left out: nothing."),
            ("run", "boolean", "Run it too."),
        ],
        reads: false,
    },
    Kind {
        name: "run_script",
        does: "run_script",
        about: "Run what's in the Wish tab, as their Run does. Its loops play once the song does. The command \
                \"Stop the script's loops\" stops them.",
        takes: &[],
        reads: false,
    },
    Kind {
        name: "find_commands",
        does: "commands",
        about: "The names of the program's own commands that you may use, for do_command. Most things are easier in \
                Wish.",
        takes: &[("find", "string", "Words for what it does, like duplicate.")],
        reads: true,
    },
    Kind {
        name: "do_command",
        does: "command",
        about: "Do one of the program's commands, by the name find_commands gives.",
        takes: &[
            ("name", "string!", "Its name, just as it's given."),
            ("track", "string", "The track it's for, if it's for one."),
        ],
        reads: false,
    },
    Kind { name: "play", does: "play", about: "Play the song, from where it's got to.", takes: &[], reads: true },
    Kind { name: "stop", does: "stop", about: "Stop playing.", takes: &[], reads: true },
    Kind {
        name: "go_to_bar",
        does: "go_to",
        about: "Go to the start of a bar.",
        takes: &[("bar", "integer!", "Which, from 1.")],
        reads: true,
    },
    Kind {
        name: "undo",
        does: "undo",
        about: "Take back the last step, whoever did it. read_song has what that was, as last_done.",
        takes: &[],
        reads: false,
    },
    Kind { name: "redo", does: "redo", about: "Do again what was just undone.", takes: &[], reads: false },
    Kind {
        name: "stop_loops",
        does: "stop_loops",
        about: "Stop the loops that your code started. The song's own aren't touched.",
        takes: &[],
        reads: false,
    },
    Kind {
        name: "report",
        does: "report",
        about: "Listen to the song, and say what it sounds like: how loud, how bright and how wide it is, each part and \
                track, the chords, and what might be worth a listen (clipping, tracks in each other's way, too much \
                bass). With against, only what's different from before.",
        takes: &[
            BARS,
            (
                "picture",
                "boolean",
                "A picture of the sound too: low to high up the side, and the bars along the bottom.",
            ),
            ("track", "string", "Have the picture be of this track."),
            ("against", "start|last_change", "Say what's different: from when you started, or before the last change."),
        ],
        reads: true,
    },
    Kind {
        name: "list_versions",
        does: "versions",
        about: "The song's saved versions, the latest first: each one's number, when it was saved, and its name if it \
                has one. With a version it says what going back to that one would change, and changes nothing.",
        takes: &[("version", "integer", "One of them, by its number.")],
        reads: true,
    },
    Kind {
        name: "go_back_to_version",
        does: "go_back",
        about: "Have the song as it was at one of its saves, when they've asked for it. It's one step, and undo brings \
                back what was there, unsaved changes too. The file isn't written: save does that, if they want to keep it.",
        takes: &[("version", "integer!", "Which, by the number list_versions gives.")],
        reads: false,
    },
    Kind {
        name: "save",
        does: "save",
        about: "Save the song, when they've asked for it to be saved. With no `to` it goes to its own file, as their Save \
                does. With `to` it goes to a new file, which is the song's own from then on; it never writes over another \
                song. After a clean slate it needs a new file. A song that was opened with no window always needs `to`.",
        takes: &[(
            "to",
            "string",
            "A new file, ending in .prismo: a whole path, or a name to go beside the song's file.",
        )],
        reads: false,
    },
];

fn tools() -> Vec<Tool> {
    let shape = |k: &Kind| {
        let mut all = Map::new();
        for (name, what, about) in k.takes {
            let mut of = match what.trim_end_matches('!') {
                "strings" => json!({"type": "array", "items": {"type": "string"}}),
                w if w.contains('|') => json!({"type": "string", "enum": w.split('|').collect::<Vec<_>>()}),
                w => json!({"type": w}),
            };
            of["description"] = (*about).into();
            all.insert((*name).into(), of);
        }
        let needs: Vec<&str> = k.takes.iter().filter(|t| t.1.ends_with('!')).map(|t| t.0).collect();
        let shape = json!({"type": "object", "properties": all, "required": needs, "additionalProperties": false});
        let Value::Object(shape) = shape else { unreachable!("it's in braces") };
        Arc::new(shape)
    };
    // Nothing here is lost for good, and none of it goes anywhere but the song.
    let kind = |k: &Kind| ToolAnnotations::new().read_only(k.reads).destructive(false).open_world(false);
    TOOLS.iter().map(|k| Tool::new(k.name, k.about, shape(k)).with_annotations(kind(k))).collect()
}

impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        let mut info = ServerConfig::new(ServerCapabilities::builder().enable_tools().enable_resources().build());
        info.server_info = Implementation::new("prismo", env!("CARGO_PKG_VERSION"));
        info.with_instructions(ABOUT)
    }

    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(tools()))
    }

    async fn call_tool(
        &self,
        call: CallToolRequestParams,
        _: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        Ok(self.call(&call.name, call.arguments.unwrap_or_default()).await.into())
    }

    async fn list_resources(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, ErrorData> {
        let page = Resource::new(REFERENCE, "Wish reference")
            .with_description("Everything that can be written in Wish")
            .with_mime_type("text/markdown");
        Ok(ListResourcesResult::with_all_items(vec![page]))
    }

    async fn read_resource(
        &self,
        which: ReadResourceRequestParams,
        _: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, ErrorData> {
        if which.uri != REFERENCE {
            return Err(ErrorData::resource_not_found(format!("There's nothing at {}", which.uri), None));
        }
        let page = ResourceContents::text(wish::reference::page(), REFERENCE).with_mime_type("text/markdown");
        Ok(ReadResourceResult::new(vec![page]).into())
    }
}
