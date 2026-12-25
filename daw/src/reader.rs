// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Screen readers (VoiceOver, NVDA, Narrator, Orca), by way of AccessKit: what's in the window
//! (`ui::say`) told to the system, and what a reader asks for brought back. Nothing's told
//! until one's there to listen.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use accesskit::{
    Action, ActionData, ActionHandler, ActionRequest, ActivationHandler, Affine, DeactivationHandler, Live, NodeId,
    Rect, Role as Kind, Toggled, TreeId, TreeInfo, TreeUpdate,
};
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};

use crate::ui::say::{Ask, Node, Role};

const WINDOW: NodeId = NodeId(0);
/// what Prismo has to say for itself
const STATUS: NodeId = NodeId(u64::MAX);

/// What comes from a reader.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Heard {
    /// one's listening, or has stopped
    Here(bool),
    /// it's come to a control
    At(u64),
    Asked(u64, Ask),
}

type Ends = (UnboundedSender<Heard>, Option<UnboundedReceiver<Heard>>);
static ENDS: Mutex<Option<Ends>> = Mutex::new(None);
static LAST: Mutex<Option<TreeUpdate>> = Mutex::new(None);
static LISTENING: AtomicBool = AtomicBool::new(false);

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn push(h: Heard) {
    let (tx, rx) = unbounded();
    let _ = lock(&ENDS).get_or_insert((tx, Some(rx))).0.unbounded_send(h);
}

/// What readers ask for, as they do. For one listener.
pub fn heard() -> UnboundedReceiver<Heard> {
    let (tx, rx) = unbounded();
    let mut ends = lock(&ENDS);
    ends.get_or_insert((tx, Some(rx))).1.take().unwrap_or_else(|| unbounded().1)
}

pub fn listening() -> bool {
    LISTENING.load(Ordering::Relaxed)
}

struct Ear;

impl ActivationHandler for Ear {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        LISTENING.store(true, Ordering::Relaxed);
        push(Heard::Here(true));
        // (there may be nothing to tell yet: then it's told as soon as there is)
        Some(lock(&LAST).clone().unwrap_or_else(|| tree(&[], None, "", 1.0)))
    }
}

impl DeactivationHandler for Ear {
    fn deactivate_accessibility(&mut self) {
        LISTENING.store(false, Ordering::Relaxed);
        push(Heard::Here(false));
    }
}

impl ActionHandler for Ear {
    fn do_action(&mut self, r: ActionRequest) {
        if let Some(h) = asked(r.action, r.target_node, r.data.as_ref()) {
            push(h);
        }
    }
}

fn asked(action: Action, node: NodeId, data: Option<&ActionData>) -> Option<Heard> {
    let key = node.0;
    if [WINDOW, STATUS].contains(&node) {
        return None;
    }
    let ask = match (action, data) {
        (Action::Focus, _) => return Some(Heard::At(key)),
        (Action::Click, _) => Ask::Press,
        (Action::Increment, _) => Ask::Step(1.0),
        (Action::Decrement, _) => Ask::Step(-1.0),
        (Action::SetValue, Some(ActionData::NumericValue(v))) => Ask::Set(*v as f32),
        _ => return None,
    };
    Some(Heard::Asked(key, ask))
}

/// The window as it's told: every control under the group it's in.
pub fn tree(nodes: &[Node], at: Option<u64>, status: &str, scale: f64) -> TreeUpdate {
    let mut under: Vec<Vec<NodeId>> = vec![vec![]; nodes.len() + 1];
    for n in nodes {
        under[n.group.map_or(0, |g| g + 1)].push(NodeId(n.key));
    }
    let mut out = vec![];
    for (i, n) in nodes.iter().enumerate() {
        let mut a = accesskit::Node::new(match n.role {
            Role::Button => Kind::Button,
            Role::Slider => Kind::Slider,
            Role::Choice => Kind::ComboBox,
            Role::Field => Kind::TextInput,
            Role::Editor => Kind::MultilineTextInput,
            Role::Item => Kind::ListItem,
            Role::Text => Kind::Label,
            Role::Group | Role::End | Role::Inside => Kind::Group,
            Role::Dialog => Kind::Dialog,
        });
        let b = n.bounds;
        a.set_bounds(Rect::new(b.x as f64, b.y as f64, (b.x + b.width) as f64, (b.y + b.height) as f64));
        if n.role == Role::Text {
            a.set_value(n.name.clone());
        } else {
            a.set_label(n.name.clone());
        }
        if !n.about.is_empty() {
            a.set_description(n.about.clone());
        }
        if !n.value.is_empty() {
            a.set_value(n.value.clone());
        }
        match (n.role, n.on) {
            (Role::Item, Some(on)) => a.set_selected(on),
            (_, Some(on)) => a.set_toggled(if on { Toggled::True } else { Toggled::False }),
            _ => {}
        }
        if n.off {
            a.set_disabled();
        } else if n.does() {
            a.add_action(Action::Focus);
            a.add_action(Action::Click);
        }
        if let Some((lo, hi, now)) = n.range {
            a.set_min_numeric_value(lo as f64);
            a.set_max_numeric_value(hi as f64);
            a.set_numeric_value(now as f64);
            a.add_action(Action::SetValue);
        }
        if matches!(n.role, Role::Slider | Role::Choice) && !n.off {
            a.add_action(Action::Increment);
            a.add_action(Action::Decrement);
        }
        if n.role == Role::Dialog {
            a.set_modal();
        }
        a.set_children(std::mem::take(&mut under[i + 1]));
        out.push((NodeId(n.key), a));
    }
    let mut window = accesskit::Node::new(Kind::Window);
    window.set_label("Prismo");
    window.set_transform(Affine::scale(scale));
    let mut all = std::mem::take(&mut under[0]);
    all.push(STATUS);
    window.set_children(all);
    let mut said = accesskit::Node::new(Kind::Status);
    said.set_value(status);
    said.set_live(Live::Polite);
    out.push((WINDOW, window));
    out.push((STATUS, said));
    TreeUpdate {
        nodes: out,
        tree: Some(TreeInfo::new(WINDOW)),
        tree_id: TreeId::ROOT,
        focus: at.filter(|k| nodes.iter().any(|n| n.key == *k)).map_or(WINDOW, NodeId),
    }
}

/// Keep it for a reader that comes, and tell the one that's there. On the window's own thread.
pub fn tell(t: TreeUpdate) {
    *lock(&LAST) = Some(t.clone());
    system::update(t);
}

/// Begin, with the window's native handle, on its own thread, before it's been shown. If the
/// system won't have it, there's no reader, but there's still Prismo.
pub fn attach(window: Option<usize>) {
    if std::env::var("PRISMO_READER").as_deref() == Ok("0") {
        return;
    }
    let _ = std::panic::catch_unwind(|| system::attach(window));
}

/// The window's come to the front, or gone from it.
pub fn front(is: bool) {
    system::front(is);
}

#[cfg(all(unix, not(target_os = "macos")))]
mod system {
    use super::*;
    static ADAPTER: Mutex<Option<accesskit_unix::Adapter>> = Mutex::new(None);
    pub fn attach(_: Option<usize>) {
        *lock(&ADAPTER) = Some(accesskit_unix::Adapter::new(Ear, Ear, Ear));
    }
    pub fn update(t: TreeUpdate) {
        if let Some(a) = lock(&ADAPTER).as_mut() {
            a.update_if_active(|| t);
        }
    }
    pub fn front(is: bool) {
        if let Some(a) = lock(&ADAPTER).as_mut() {
            a.update_window_focus_state(is);
        }
    }
}

#[cfg(any(target_os = "macos", windows))]
mod system {
    use super::*;
    #[cfg(target_os = "macos")]
    use accesskit_macos::SubclassingAdapter;
    #[cfg(windows)]
    use accesskit_windows::SubclassingAdapter;
    use std::cell::RefCell;

    thread_local! {
        static ADAPTER: RefCell<Option<SubclassingAdapter>> = const { RefCell::new(None) };
    }
    #[cfg(target_os = "macos")]
    pub fn attach(window: Option<usize>) {
        let Some(view) = window else { return };
        // (it's the window's own view, on the main thread, and outlives this)
        let a = unsafe { SubclassingAdapter::new(view as *mut std::ffi::c_void, Ear, Ear) };
        ADAPTER.with(|x| *x.borrow_mut() = Some(a));
    }
    #[cfg(windows)]
    pub fn attach(window: Option<usize>) {
        let Some(h) = window else { return };
        let a = SubclassingAdapter::new(accesskit_windows::HWND(h as *mut std::ffi::c_void), Ear, Ear);
        ADAPTER.with(|x| *x.borrow_mut() = Some(a));
    }
    pub fn update(t: TreeUpdate) {
        // (raising these can have the system ask for things: not while it's borrowed)
        let events = ADAPTER.with(|x| x.borrow_mut().as_mut().and_then(|a| a.update_if_active(|| t)));
        if let Some(e) = events {
            e.raise();
        }
    }
    #[cfg(target_os = "macos")]
    pub fn front(is: bool) {
        let events = ADAPTER.with(|x| x.borrow_mut().as_mut().and_then(|a| a.update_view_focus_state(is)));
        if let Some(e) = events {
            e.raise();
        }
    }
    // (there, the window tells it itself)
    #[cfg(windows)]
    pub fn front(_: bool) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_reader_asks_is_understood() {
        let k = NodeId(7);
        assert_eq!(asked(Action::Click, k, None), Some(Heard::Asked(7, Ask::Press)));
        assert_eq!(asked(Action::Decrement, k, None), Some(Heard::Asked(7, Ask::Step(-1.0))));
        let v = ActionData::NumericValue(0.5);
        assert_eq!(asked(Action::SetValue, k, Some(&v)), Some(Heard::Asked(7, Ask::Set(0.5))));
        assert_eq!(asked(Action::Focus, k, None), Some(Heard::At(7)));
        assert_eq!(asked(Action::Click, WINDOW, None), None);
    }
}
