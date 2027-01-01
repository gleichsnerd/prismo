// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Where Wish is written: the code in its colours, and what could come next in a list by the caret,
//! each with what it does and an example. What's in the list is up to `wish::suggest`; this is
//! what the song has for it, and how it's shown. What's marked in the code is in [`super::marks`], and a number in it is
//! turned by dragging it from side to side.

use iced::advanced::text::highlighter::{Format, Highlighter};
use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, InputMethod, Layout, Shell, Widget, layout, mouse, overlay, renderer};
use iced::keyboard::{self, Key, Modifiers, key::Named as K};
use iced::widget::text_editor::{self, Binding, KeyPress};
use iced::widget::{Space, column, container, mouse_area, rich_text, row, span, text};
use iced::{Alignment, Color, Element, Event, Fill, Length, Point, Rectangle, Renderer, Size, Theme, Vector, window};
use wish::code::{self, Kind, Within};
use wish::numbers::{self, Number};
use wish::suggest::{Known, Named, Sort, Suggestions};

use super::arrange::{color, small};
use super::live::Turn;
use super::marks::{Code, Mark, Onlooker, Why};
use super::say::{self, button};
use super::style::*;
use super::{App, Message, PRISM_PATCHES, choices, update};
use crate::model::{Instrument, Kind as Plays};
use crate::params::ParamSpec;
use crate::preview::Hear;

/// How many are in sight at once.
pub const ROWS: usize = 8;
const ROW: f32 = 22.0;

/// What could be written next, in the script or in the open clip's code.
#[derive(Clone, Debug)]
pub struct Suggest {
    pub clip: bool,
    /// Where the caret was: it's of no use anywhere else.
    pub line: usize,
    pub column: usize,
    pub found: Suggestions,
    /// The one that's picked out, and the first that's in sight.
    pub at: usize,
    pub top: usize,
    /// How far back from the caret what's being written begins, in letters.
    pub back: usize,
    /// One of them's been heard.
    pub heard: bool,
}

/// What's done with the list.
#[derive(Clone, Debug)]
pub enum Pick {
    /// Show it, though there's nothing written to go by. True: in the open clip's code.
    Open(bool),
    /// So many down, or up, hearing each that has a sound.
    Step(i32),
    /// This one's pointed at.
    Look(usize),
    Scroll(i32),
    Hear,
    Take(usize),
    Close,
}

impl Suggest {
    /// To another one, and the list with it.
    pub fn go(&mut self, to: usize) {
        self.at = to.min(self.found.all.len() - 1);
        self.top = self.top.clamp((self.at + 1).saturating_sub(ROWS), self.at);
    }

    /// The list alone.
    pub fn scroll(&mut self, by: i32) {
        let most = self.found.all.len().saturating_sub(ROWS);
        self.top = self.top.saturating_add_signed(by as isize).min(most);
        self.at = self.at.clamp(self.top, self.top + ROWS - 1).min(self.found.all.len() - 1);
    }
}

// ---- what the song has -----------------------------------------------------------------------

pub struct Song<'a> {
    pub app: &'a App,
    pub clip: bool,
}

fn number(v: f32) -> String {
    let s = format!("{v:.3}");
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').into() } else { s }
}

/// A control, and what it can be set to.
fn control(p: &ParamSpec, by_name: bool) -> Named {
    named(p, p.id.as_str(), by_name, |v| v)
}

/// One of an effect's knobs, by what it's called in a script.
fn knob(p: &ParamSpec, name: &str) -> Named {
    named(p, name, true, |v| p.said(v))
}

fn named(p: &ParamSpec, name: &str, by_name: bool, said: impl Fn(f32) -> f32) -> Named {
    let of = if p.group.is_empty() || p.label.starts_with(&p.group) { String::new() } else { format!("{}: ", p.group) };
    let mut what = format!("{of}{}.", p.label);
    if p.choices.is_empty() {
        what += &format!(
            " From {} to {}, and {} to begin with.",
            number(said(p.min)),
            number(said(p.max)),
            number(said(p.def))
        );
    } else {
        let few = p.choices.iter().take(6).enumerate();
        let few: Vec<String> = few.map(|(i, c)| if by_name { c.clone() } else { format!("{i} is {c}") }).collect();
        let more = if p.choices.len() > 6 { " and more" } else { "" };
        what += &format!(" {}{more}.", few.join(", "));
    }
    if !p.about.is_empty() {
        what += &format!(" {}", p.about);
    }
    Named::new(name, what)
}

impl Song<'_> {
    fn track(&self, name: Option<&str>) -> Option<&crate::model::Track> {
        self.app.set.tracks.iter().find(|t| Some(t.name.as_str()) == name)
    }
}

impl Known for Song<'_> {
    fn tracks(&self) -> Vec<Named> {
        let all = self.app.set.tracks.iter().map(|t| {
            let what = match t.kind {
                Plays::Instrument => format!("It plays {}.", t.instrument.label()),
                Plays::Audio => "It's for recordings.".into(),
                _ => "Other tracks go through it.".into(),
            };
            Named::new(t.name.as_str(), what)
        });
        all.chain([Named::new("Master", "All of the song goes through it.")]).collect()
    }
    fn sounds(&self) -> Vec<Named> {
        choices().into_iter().map(|c| Named::new(c, "")).collect()
    }
    fn patches(&self) -> Vec<Named> {
        let listed = crate::sounds::SYNTH.iter().map(|s| Named::new(format!("{} · {}", s.0, s.1), ""));
        PRISM_PATCHES.iter().map(|p| Named::new(p.0, "")).chain(listed).collect()
    }
    fn effects(&self) -> Vec<Named> {
        crate::devices::all().iter().map(|d| Named::new(d.kind, format!("{} · {}.", d.family, d.name))).collect()
    }
    fn commands(&self) -> Vec<Named> {
        super::palette::names(self.app).into_iter().map(|n| Named::new(n, "")).collect()
    }
    fn loops(&self) -> Vec<String> {
        self.app.loops.clone()
    }
    fn controls(&self, track: Option<&str>) -> Vec<Named> {
        let (specs, by_name) = match track {
            None => (crate::params::prism(), true),
            Some(_) => match self.track(track) {
                Some(t) => (crate::params::instrument(&t.instrument), false),
                None => return vec![],
            },
        };
        specs.iter().filter(|p| !p.hidden).map(|p| control(p, by_name)).collect()
    }
    fn choices(&self, control: &str) -> Vec<String> {
        crate::params::prism().iter().find(|p| p.id == control).map(|p| p.choices.clone()).unwrap_or_default()
    }
    fn knobs(&self, kind: Option<&str>) -> Vec<Named> {
        let Some(spec) = kind.and_then(crate::devices::spec) else { return vec![] };
        let all = spec.params.iter().zip(spec.knob_names());
        all.filter_map(|(p, name)| Some(knob(p, &name?))).collect()
    }
    fn knob_choices(&self, kind: Option<&str>, knob: &str) -> Vec<String> {
        let Some(spec) = kind.and_then(crate::devices::spec) else { return vec![] };
        let at = spec.knob_names().iter().position(|n| n.as_deref() == Some(knob));
        at.map(|i| spec.params[i].choices.clone()).unwrap_or_default()
    }
    fn clips(&self, track: Option<&str>) -> Vec<Named> {
        let Some(t) = self.track(track) else { return vec![] };
        t.clips.iter().map(|c| Named::new(c.name.as_str(), format!("From beat {}.", number(c.start as f32)))).collect()
    }
    fn drums(&self, track: Option<&str>) -> Vec<Named> {
        if !self.track(track).is_some_and(|t| matches!(t.instrument, Instrument::Kit { .. })) {
            return vec![];
        }
        let pads = crate::instrument::kit_pads().iter();
        pads.map(|(key, name)| Named::new(crate::script::note_name(*key), format!("{name}."))).collect()
    }
    fn here(&self) -> Option<String> {
        self.clip.then(|| self.app.open_clip().map(|(t, _)| t.name.clone())).flatten()
    }
}

/// What one of them sounds like, if it's a sound.
pub fn sound_of(s: &wish::suggest::Suggestion) -> Option<Hear> {
    match s.sort {
        Sort::Sound if !matches!(s.name.as_str(), "Audio" | "Group" | "Return") => Some(Hear::Sound(s.name.clone())),
        Sort::Patch => Some(Hear::Sound(Instrument::prism(Some(&s.name)).label())),
        _ => None,
    }
}

// ---- the colours -----------------------------------------------------------------------------

/// Follows the code down, for what a line begins in the middle of.
pub struct Colours(Vec<Within>);

impl Highlighter for Colours {
    /// Whether it's on paper, where the colours are others.
    type Settings = bool;
    type Highlight = Kind;
    type Iterator<'a> = std::vec::IntoIter<(std::ops::Range<usize>, Kind)>;

    fn new(_: &bool) -> Self {
        Colours(vec![Within::Nothing])
    }
    fn update(&mut self, _: &bool) {
        self.change_line(0);
    }
    fn change_line(&mut self, line: usize) {
        self.0.truncate(line + 1);
    }
    fn highlight_line(&mut self, line: &str) -> Self::Iterator<'_> {
        let (pieces, next) = code::line(line, *self.0.last().unwrap_or(&Within::Nothing));
        self.0.push(next);
        pieces.into_iter().map(|p| (p.at, p.kind)).collect::<Vec<_>>().into_iter()
    }
    fn current_line(&self) -> usize {
        self.0.len() - 1
    }
}

fn colour(k: Kind) -> Color {
    match k {
        Kind::Comment => DIM(),
        Kind::Text => MINT(),
        Kind::Number => AMBER(),
        Kind::Word => VIOLET(),
        Kind::Known => BLUE(),
        Kind::Name => TEXT(),
        Kind::Sign => alpha(TEXT(), 0.7),
    }
}

/// Some code to read, in its colours.
pub fn coloured<'a>(source: &str, size: f32) -> Element<'a, Message> {
    let mut spans = vec![];
    let mut within = Within::Nothing;
    for (n, line) in source.lines().enumerate() {
        let (pieces, next) = code::line(line, within);
        within = next;
        let mut at = 0;
        let mut gap = if n > 0 { "\n".to_string() } else { String::new() };
        for p in pieces {
            gap += &line[at..p.at.start];
            at = p.at.end;
            spans.push(span::<(), _>(std::mem::take(&mut gap) + &line[p.at]).color(colour(p.kind)));
        }
        if !gap.is_empty() {
            spans.push(span(gap));
        }
    }
    let words = source.to_string();
    say::says(rich_text(spans).size(size).font(MONO), move |_| say::Talk::new(say::Role::Text, words.clone()))
}

// ---- the box, and the list -------------------------------------------------------------------

/// What a key does where code's written: with the list up, some are for that.
fn keys(press: KeyPress, clip: bool, list: Option<usize>) -> Option<Binding<Message>> {
    if !matches!(press.status, text_editor::Status::Focused { .. }) {
        return None;
    }
    let does = |p| Some(Binding::Custom(Message::Suggest(p)));
    let m = press.modifiers;
    match (&press.key, list) {
        (Key::Named(K::Space), _) if m.control() => return does(Pick::Open(clip)),
        (Key::Named(K::Enter), _) if m.command() || m.control() => {
            return Some(Binding::Custom(if clip { Message::ClipRun(false) } else { Message::ScriptRun }));
        }
        (Key::Named(key), Some(at)) if m.is_empty() => match key {
            K::ArrowDown => return does(Pick::Step(1)),
            K::ArrowUp => return does(Pick::Step(-1)),
            K::PageDown => return does(Pick::Step(ROWS as i32)),
            K::PageUp => return does(Pick::Step(-(ROWS as i32))),
            K::Enter | K::Tab => return does(Pick::Take(at)),
            K::Escape => return does(Pick::Close),
            _ => {}
        },
        (Key::Named(key @ (K::ArrowUp | K::ArrowDown)), _) if m == Modifiers::ALT => {
            let by = if *key == K::ArrowUp { 1 } else { -1 };
            return Some(Binding::Custom(Message::TurnNumber(Turn::Nudge(clip, by))));
        }
        _ => {}
    }
    Binding::from_key_press(press)
}

fn tint(s: Sort) -> Color {
    match s {
        Sort::Function | Sort::Value => BLUE(),
        Sort::Word => VIOLET(),
        Sort::Option | Sort::Control | Sort::Choice => AMBER(),
        Sort::Yours => TEXT(),
        _ => MINT(),
    }
}

fn sort_name(s: Sort) -> &'static str {
    match s {
        Sort::Function | Sort::Value => "",
        Sort::Option => "option",
        Sort::Word => "",
        Sort::Yours => "yours",
        Sort::Track => "track",
        Sort::Sound | Sort::Patch => "sound",
        Sort::Note => "note",
        Sort::Control => "control",
        Sort::Choice => "",
        Sort::Effect => "effect",
        Sort::Clip => "clip",
        Sort::Loop => "loop",
        Sort::Command => "command",
    }
}

impl App {
    /// Where the script's written, or the open clip's code.
    pub(super) fn code_editor(&self, clip: bool, height: impl Into<Length>) -> Element<'_, Message> {
        let (content, id) = match clip {
            true => (&self.clip_code, update::scripts::CLIP_CODE),
            false => (&self.editor, update::scripts::SCRIPT),
        };
        let size = if clip { 12.0 } else { 13.0 };
        let list = self.suggest.as_ref().filter(|s| s.clip == clip);
        let at = list.map(|s| s.at);
        let editor = iced::widget::text_editor(content)
            .id(id)
            .on_action(if clip { Message::ClipCode } else { Message::ScriptEdit })
            .key_binding(move |press| keys(press, clip, at))
            .font(MONO)
            .size(size)
            .height(height)
            .padding(if clip { 6 } else { 10 })
            .highlight_with::<Colours>(paper(), |kind, _| Format { color: Some(colour(*kind)), font: None })
            .style(|_, _| text_editor::Style {
                background: iced::Background::Color(color(0x090b10)),
                border: iced::Border { color: LINE(), width: 1.0, radius: 6.0.into() },
                placeholder: DIM(),
                value: TEXT(),
                selection: alpha(VIOLET(), 0.35),
            });
        // (Each of the font's letters is as wide as the next.)
        let back = list.map_or(0.0, |s| s.back as f32 * size * 0.6);
        let shown = list.is_some();
        let list = list.map_or_else(|| Space::new().into(), |s| self.suggestions(s));
        let name = if clip { "This clip's notes as Wish" } else { "The song's Wish script" };
        let marks = self.marks(clip);
        say::page(name, content, Element::new(ByCaret { page: editor.into(), content, clip, marks, list, shown, back }))
    }

    fn suggestions<'a>(&'a self, s: &'a Suggest) -> Element<'a, Message> {
        let all = &s.found.all;
        let rows = all.iter().enumerate().skip(s.top).take(ROWS).map(|(i, x)| {
            let on = i == s.at;
            let name = text(x.name.as_str()).size(12).font(MONO).color(tint(x.sort)).wrapping(text::Wrapping::None);
            let line =
                row![container(name).width(Fill).clip(true), text(sort_name(x.sort)).size(10).font(SANS).color(DIM()),];
            let b = button(container(line.spacing(8).align_y(Alignment::Center)).center_y(Fill))
                .named(x.name.as_str())
                .width(Fill)
                .height(ROW)
                .padding([0, 8])
                .on_press(Message::Suggest(Pick::Take(i)))
                .style(move |_, _| button_style(on));
            mouse_area(b).on_enter(Message::Suggest(Pick::Look(i))).into()
        });
        let mut list = column![iced::widget::Column::with_children(rows)].width(270);
        if all.len() > ROWS {
            let last = (s.top + ROWS).min(all.len());
            list = list.push(container(dim(format!("{} to {last} of {}", s.top + 1, all.len()))).padding([4, 8]));
        }
        let x = &all[s.at];
        let how = x.entry.map_or(x.name.as_str(), |e| e.how);
        let mut about = column![coloured(how, 12.0)].spacing(7).width(330);
        if !x.what.is_empty() {
            about = about.push(text(x.what.as_str()).size(12).font(SANS).color(TEXT()));
        }
        if let Some(e) = x.entry {
            for (name, what) in e.options {
                about = about.push(row![
                    text(*name).size(11).font(MONO).color(AMBER()).width(52),
                    text(*what).size(11).font(SANS).color(DIM()).width(Fill)
                ]);
            }
            let example = container(coloured(e.example, 11.0)).padding([6, 8]).width(Fill);
            about = about.push(example.style(fill(LANE_BG())));
        }
        if sound_of(x).is_some() || x.sort == Sort::Note && !self.playing {
            about = about.push(small("Hear it", false, AMBER(), Message::Suggest(Pick::Hear)));
        }
        let keys = if all.len() > 1 { "Up and Down to choose, " } else { "" };
        about = about.push(dim(format!("{keys}Enter to write it, Escape to close")));
        container(row![list, container(about).padding([8, 10])])
            .padding(4)
            .style(|_| container::Style {
                background: Some(iced::Background::Color(PANEL())),
                border: iced::Border { color: alpha(VIOLET(), 0.6), width: 1.0, radius: 6.0.into() },
                shadow: iced::Shadow {
                    color: Color { a: 0.5, ..Color::BLACK },
                    offset: Vector::new(0.0, 4.0),
                    blur_radius: 16.0,
                },
                ..Default::default()
            })
            .into()
    }
}

fn button_style(on: bool) -> iced::widget::button::Style {
    iced::widget::button::Style {
        background: on.then(|| iced::Background::Color(alpha(VIOLET(), 0.2))),
        border: iced::Border { radius: 4.0.into(), ..Default::default() },
        text_color: TEXT(),
        ..Default::default()
    }
}

/// The number at a place in some code, if there's one to turn.
pub(super) fn number_in(code: &Code, line: usize, column: usize) -> Option<Number> {
    let within = code.lines().take(line).fold(Within::Nothing, |within, l| code::line(&l.text, within).1);
    numbers::number_at(&code.line(line)?.text, within, column)
}

/// A page that's written in, with what's marked in it, and a list by its caret.
struct ByCaret<'a> {
    page: Element<'a, Message, Theme, Onlooker>,
    content: &'a Code,
    clip: bool,
    marks: Vec<Mark>,
    list: Element<'a, Message>,
    shown: bool,
    back: f32,
}

#[derive(Default)]
struct Caret {
    /// Where it is, while this is what's being written in.
    at: Option<Rectangle>,
    /// How much of a row a trackpad has rolled the list.
    rolled: f32,
    /// The number the pointer's on: its line, and where it is there.
    over: Option<(usize, std::ops::Range<usize>)>,
    held: Option<Held>,
    /// The mouse is down, and it's not a number that's held.
    selecting: bool,
    keys: Modifiers,
}

/// A number that's been pressed, and may be turned.
struct Held {
    line: usize,
    number: Number,
    /// As it was written, and as it is now.
    was: String,
    now: String,
    x: f32,
    turning: bool,
}

/// How far the pointer goes for each step of a number, and before it's taken to be turning one.
const STEP: f32 = 3.0;

impl ByCaret<'_> {
    /// Where everything on the page is.
    fn look(&self, tree: &Tree, layout: Layout<'_>) -> Onlooker {
        let mut seen = Onlooker::default();
        // (The colours it's in don't matter here.)
        let style = renderer::Style { text_color: Color::BLACK };
        let all = layout.bounds();
        let (theme, away) = (Theme::Dark, mouse::Cursor::Unavailable);
        self.page.as_widget().draw(&tree.children[0], &mut seen, &theme, &style, layout, away, &all);
        seen
    }

    fn number_under(&self, tree: &Tree, layout: Layout<'_>, cursor: mouse::Cursor) -> Option<(usize, Number)> {
        let p = cursor.position_over(layout.bounds())?;
        let (line, column) = self.look(tree, layout).letter_at(p)?;
        // (A letter's own place, so that what's just after a number isn't on it.)
        let n = number_in(self.content, line, column).filter(|n| n.at.contains(&column))?;
        Some((line, n))
    }

    /// See to a number being turned. True if that's all that what's happened is for.
    fn turn(
        &self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        shell: &mut Shell<'_, Message>,
    ) -> bool {
        let to = |h: &mut Held, s: String, shell: &mut Shell<'_, Message>| {
            if s != h.now {
                let at = h.number.at.start..h.number.at.start + h.now.len();
                h.now.clone_from(&s);
                shell.publish(Message::TurnNumber(Turn::To(self.clip, h.line, at, s)));
            }
        };
        match event {
            Event::Keyboard(keyboard::Event::ModifiersChanged(m)) => tree.state.downcast_mut::<Caret>().keys = *m,
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let under = self.number_under(tree, layout, cursor).zip(cursor.position());
                let s = tree.state.downcast_mut::<Caret>();
                // (With Shift it's the end of what's selected.)
                s.held = under.filter(|_| !s.keys.shift()).map(|((line, number), p)| {
                    let text = self.content.line(line).map(|l| l.text.into_owned()).unwrap_or_default();
                    let was = text[number.at.clone()].to_string();
                    Held { line, number, now: was.clone(), was, x: p.x, turning: false }
                });
                s.selecting = s.held.is_none();
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                let s = tree.state.downcast_mut::<Caret>();
                let fine = s.keys.shift();
                if let Some(h) = &mut s.held {
                    let by = cursor.land().position().map_or(0.0, |p| p.x - h.x) / STEP;
                    h.turning |= by.abs() >= 1.0;
                    if h.turning {
                        let now = if by as i32 == 0 { h.was.clone() } else { h.number.turned(by as i32, fine) };
                        to(h, now, shell);
                    }
                    // The page would take it for selecting.
                    return true;
                }
                if s.selecting {
                    return false;
                }
                let over = self.number_under(tree, layout, cursor).map(|(line, n)| (line, n.at));
                let s = tree.state.downcast_mut::<Caret>();
                if s.over != over {
                    s.over = over;
                    shell.request_redraw();
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                let s = tree.state.downcast_mut::<Caret>();
                s.selecting = false;
                if s.held.take().is_some_and(|h| h.turning) {
                    shell.publish(Message::TurnNumber(Turn::Done(self.clip)));
                }
            }
            // As it was.
            Event::Keyboard(keyboard::Event::KeyPressed { key: Key::Named(K::Escape), .. }) => {
                let s = tree.state.downcast_mut::<Caret>();
                if let Some(mut h) = s.held.take_if(|h| h.turning) {
                    let was = h.was.clone();
                    to(&mut h, was, shell);
                    shell.publish(Message::TurnNumber(Turn::Done(self.clip)));
                    shell.capture_event();
                    return true;
                }
            }
            _ => {}
        }
        false
    }
}

impl Widget<Message, Theme, Renderer> for ByCaret<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Caret>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(Caret::default())
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.page), Tree::new(&self.list)]
    }
    fn diff(&self, tree: &mut Tree) {
        tree.children[0].diff(&self.page);
        tree.children[1].diff(&self.list);
    }
    fn size(&self) -> Size<Length> {
        self.page.as_widget().size()
    }
    fn size_hint(&self) -> Size<Length> {
        self.page.as_widget().size_hint()
    }
    fn layout(&mut self, tree: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        self.page.as_widget_mut().layout(&mut tree.children[0], &Onlooker::default(), limits)
    }
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        if self.turn(tree, event, layout, cursor, shell) {
            return;
        }
        let (page, seen) = (self.page.as_widget_mut(), Onlooker::default());
        page.update(&mut tree.children[0], event, layout, cursor, &seen, clipboard, shell, viewport);
        // The page tells the system where its caret is, for the lists that some languages are
        // written with. This one goes in the same place.
        if let Event::Window(window::Event::RedrawRequested(_)) = event {
            let caret = match shell.input_method() {
                InputMethod::Enabled { cursor, .. } if layout.bounds().intersects(cursor) => Some(*cursor),
                _ => None,
            };
            let was = tree.state.downcast_mut::<Caret>();
            if was.at != caret {
                was.at = caret;
                if self.shown {
                    shell.invalidate_layout();
                    shell.request_redraw();
                }
            }
        }
    }
    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        _: &Renderer,
    ) -> mouse::Interaction {
        let s = tree.state.downcast_ref::<Caret>();
        if s.held.as_ref().is_some_and(|h| h.turning) || s.over.is_some() && cursor.is_over(layout.bounds()) {
            return mouse::Interaction::ResizingHorizontally;
        }
        let seen = Onlooker::default();
        self.page.as_widget().mouse_interaction(&tree.children[0], layout, cursor, viewport, &seen)
    }
    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let mut seen = Onlooker::default();
        self.page.as_widget().draw(&tree.children[0], &mut seen, theme, style, layout, cursor, viewport);
        let s = tree.state.downcast_ref::<Caret>();
        let held = s.held.as_ref().map(|h| (h.line, h.number.at.start..h.number.at.start + h.now.len()));
        let under = held.or(s.over.clone().filter(|_| cursor.is_over(layout.bounds())));
        let turns = under.map(|(line, at)| Mark { line, at, why: Why::Turns });
        let marks: Vec<Mark> = self.marks.iter().cloned().chain(turns).collect();
        seen.pass_on(renderer, &marks);
    }
    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, _: &Renderer, operation: &mut dyn Operation) {
        self.page.as_widget_mut().operate(&mut tree.children[0], layout, &Onlooker::default(), operation);
    }
    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        _: Layout<'b>,
        _: &Renderer,
        _: &Rectangle,
        by: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        let Caret { at, rolled, .. } = tree.state.downcast_mut::<Caret>();
        let caret = at.filter(|_| self.shown)?;
        let beside = Rectangle { x: caret.x - self.back, ..caret } + by;
        let tree = &mut tree.children[1];
        Some(overlay::Element::new(Box::new(List { list: &mut self.list, tree, beside, rolled })))
    }
}

struct List<'a, 'b> {
    list: &'b mut Element<'a, Message>,
    tree: &'b mut Tree,
    beside: Rectangle,
    rolled: &'b mut f32,
}

/// Under the line that's being written, or over it where there's more room: never on it.
fn place(size: Size, beside: Rectangle, window: Size) -> Point {
    const GAP: f32 = 4.0;
    let (under, over) = (beside.y + beside.height + GAP, beside.y - size.height - GAP);
    let y = if under + size.height <= window.height || over < 0.0 { under } else { over };
    let within = |v: f32, size: f32, all: f32| v.min(all - size - GAP).max(GAP);
    Point::new(within(beside.x - 12.0, size.width, window.width), within(y, size.height, window.height))
}

impl overlay::Overlay<Message, Theme, Renderer> for List<'_, '_> {
    fn layout(&mut self, renderer: &Renderer, window: Size) -> layout::Node {
        let node = self.list.as_widget_mut().layout(self.tree, renderer, &layout::Limits::new(Size::ZERO, window));
        let to = place(node.size(), self.beside, window);
        node.move_to(to)
    }
    fn update(
        &mut self,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
    ) {
        let all = layout.bounds();
        self.list.as_widget_mut().update(self.tree, event, layout, cursor, renderer, clipboard, shell, &all);
        if !cursor.is_over(all) {
            return;
        }
        match event {
            Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                *self.rolled -= match delta {
                    mouse::ScrollDelta::Lines { y, .. } => *y,
                    mouse::ScrollDelta::Pixels { y, .. } => *y / ROW,
                };
                let rows = self.rolled.trunc();
                if rows != 0.0 {
                    *self.rolled -= rows;
                    shell.publish(Message::Suggest(Pick::Scroll(rows as i32)));
                }
                shell.capture_event();
            }
            // The page behind it isn't what's pressed, and goes on being written in.
            Event::Mouse(mouse::Event::ButtonPressed(_)) => shell.capture_event(),
            _ => {}
        }
    }
    fn mouse_interaction(&self, layout: Layout<'_>, cursor: mouse::Cursor, renderer: &Renderer) -> mouse::Interaction {
        let all = layout.bounds();
        let list = self.list.as_widget().mouse_interaction(self.tree, layout, cursor, &all, renderer);
        if cursor.is_over(all) { list.max(mouse::Interaction::Idle) } else { list }
    }
    fn draw(
        &self,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
    ) {
        let all = layout.bounds();
        self.list.as_widget().draw(self.tree, renderer, theme, style, layout, cursor, &all);
    }
    fn operate(&mut self, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        self.list.as_widget_mut().operate(self.tree, layout, renderer, operation);
    }
}
