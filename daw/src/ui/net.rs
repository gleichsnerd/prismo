// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! Sound over the network, beside keeping time by Link: what's shared, what others share, and
//! which of it the tracks record.

use super::early::Early;
use super::panel::line;
use super::say::pick_list;
use super::style::*;
use super::{App, Message, Shares};
use crate::audio::Command;
use crate::model::{From, Kind, Shared};
use crate::network::{self, Channel, NETS, Sink, Source};
use crate::together::{Lead, Link};
use iced::Element;
use iced::widget::{column, text};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Others' that no track records yet are offered by numbers from here.
const OFFERED: u8 = 100;

#[derive(Default)]
pub struct Net {
    pub shares: Shares,
    /// What others share, as last looked.
    pub there: Vec<Channel>,
    /// What the player's been given: the Link it's by, its own sounds by track, others' by place.
    by: Option<Arc<Link>>,
    sinks: BTreeMap<u64, String>,
    heard: [Option<Channel>; NETS],
    looked: Option<Instant>,
}

impl Net {
    /// The player's a new one: it's been given nothing.
    pub fn over_again(&mut self) {
        (self.by, self.looked) = (None, None);
        self.sinks.clear();
        self.heard = Default::default();
    }
    /// Which that is, if it's one that no track records yet.
    pub fn offered(&self, from: From) -> Option<&Channel> {
        let From::Net(i) = from else { return None };
        self.there.get(i.checked_sub(OFFERED)? as usize)
    }
}

impl App {
    fn uses_net(&self, i: usize) -> bool {
        self.set.tracks.iter().any(|t| t.kind == Kind::Audio && t.from == From::Net(i as u8))
    }

    /// Others' sounds, to record.
    pub(super) fn net_choices(&self) -> impl Iterator<Item = (From, String)> {
        let place = |c: &Channel| self.set.network.iter().position(|n| n.what == c.what && n.who == c.who);
        self.net.there.iter().enumerate().take(100).map(move |(k, c)| {
            let i = place(c).map_or(OFFERED + k as u8, |i| i as u8);
            (From::Net(i), format!("{} from {}", c.what, c.who))
        })
    }

    /// Have a track record one that none does yet.
    pub(super) fn record_net(&mut self, track: u64, from: From) {
        let Some(c) = self.net.offered(from).cloned() else { return };
        let free = (0..NETS).find(|i| *i >= self.set.network.len() || !self.uses_net(*i));
        let Some(i) = free else {
            self.status = format!("That's {NETS} from the network already, as many as there can be at once");
            return;
        };
        self.edit(|s| {
            let n = Shared { what: c.what.clone(), who: c.who.clone() };
            match s.network.get_mut(i) {
                Some(at) => *at = n,
                None => s.network.push(n),
            }
            if let Some(t) = s.track_mut(track) {
                t.from = From::Net(i as u8);
            }
        });
        self.net_tick(true);
    }

    /// Whether sound goes over the network at all: it's asked for, or the song records some.
    fn net_wanted(&self) -> bool {
        self.early.has(Early::Network) || (0..self.set.network.len()).any(|i| self.uses_net(i))
    }

    /// See what others share, and give the player what's wanted of it, and what's to be shared.
    pub(super) fn net_tick(&mut self, now: bool) {
        let link = match &self.lead {
            Some(Lead::Link(l)) if self.net_wanted() => Some(l.clone()),
            _ => None,
        };
        let same = match (&link, &self.net.by) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => return,
            _ => false,
        };
        if same && !now && self.net.looked.is_some_and(|t| t.elapsed() < Duration::from_millis(500)) {
            return;
        }
        self.net.looked = Some(Instant::now());
        if !same {
            // Whatever there was went by another.
            for (id, _) in std::mem::take(&mut self.net.sinks) {
                self.send(Command::Share(id, None));
            }
            for i in 0..NETS {
                if self.net.heard[i].take().is_some() {
                    self.send(Command::Hear(i as u8, None));
                }
            }
            self.net.there.clear();
            if let Some(was) = &self.net.by {
                network::on(was, false);
            }
            if let Some(l) = &link {
                network::on(l, true);
            }
            self.net.by = link.clone();
        }
        let Some(link) = link else { return };
        self.net.there = network::channels(&link);
        if self.player.is_none() {
            return;
        }

        let mut share: BTreeMap<u64, String> = BTreeMap::new();
        if self.net.shares != Shares::Nothing {
            share.insert(0, "Song".into());
        }
        if self.net.shares == Shares::Tracks {
            share.extend(self.set.tracks.iter().map(|t| (t.id, t.name.clone())));
        }
        let had = std::mem::take(&mut self.net.sinks);
        for id in had.keys().filter(|id| !share.contains_key(id)) {
            self.send(Command::Share(*id, None));
        }
        for (id, name) in share {
            if had.get(&id) != Some(&name) {
                self.send(Command::Share(id, Sink::new(&link, &name).map(Box::new)));
            }
            self.net.sinks.insert(id, name);
        }

        for i in 0..NETS {
            let want = self
                .set
                .network
                .get(i)
                .filter(|_| self.uses_net(i))
                .and_then(|n| self.net.there.iter().find(|c| c.what == n.what && c.who == n.who))
                .cloned();
            if want != self.net.heard[i] {
                let s = want.as_ref().and_then(|c| Source::new(&link, c, self.rate)).map(Box::new);
                self.send(Command::Hear(i as u8, s));
                self.net.heard[i] = want;
            }
        }
    }

    /// What's shared, and what there is to take in.
    pub(super) fn net_view(&self) -> Option<Element<'_, Message>> {
        (self.net_wanted() && matches!(self.lead, Some(Lead::Link(_)))).then(|| {
            let there = &self.net.there;
            let says = match &there[..] {
                [] => "Nobody's sharing any sound yet. In Live, that's Link Audio".into(),
                [c] => format!(
                    "There's {} from {} to record: pick it on an audio track, where it says Records",
                    c.what, c.who
                ),
                [c, ..] => format!(
                    "There are {} sounds to record, like {} from {}: pick one on an audio track, where it says Records",
                    there.len(),
                    c.what,
                    c.who
                ),
            };
            column![
                line(
                    "Let them hear",
                    pick_list(
                        [Shares::Nothing, Shares::Song, Shares::Tracks],
                        Some(self.net.shares),
                        Message::ShareSound
                    )
                    .named("Let them hear")
                    .text_size(12)
                    .padding([4, 8])
                    .width(260)
                    .style(picker)
                    .into(),
                    "",
                ),
                text(says).size(11).font(SANS).color(if there.is_empty() { DIM() } else { MINT() }),
            ]
            .spacing(6)
            .into()
        })
    }
}
