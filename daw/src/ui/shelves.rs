// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! The Browse page's lists.

use super::*;

impl App {
    /// Lists what the song hasn't got before what it has, the tunes at the very top if it's one of
    /// those that's wanted.
    pub(crate) fn sort_tunes(&mut self, tune: bool) {
        use crate::edit::Role;
        use crate::patterns::Part;
        let has: Vec<Role> = self
            .set
            .tracks
            .iter()
            .filter(|t| t.clips.iter().chain(t.slots.iter().map(|s| &s.clip)).any(|c| !c.notes.is_empty()))
            .map(edit::role)
            .collect();
        let place = |p: &Part| {
            let (role, tuneful) = match p {
                Part::Drums => (Role::Drums, false),
                Part::Bass => (Role::Bass, false),
                Part::Chords => (Role::Bed, true),
                Part::Melody => (Role::Tune, true),
            };
            (tune && !tuneful, has.contains(&role))
        };
        self.tunes_first = Part::ALL;
        self.tunes_first.sort_by_key(place);
    }

    pub(super) fn keep_shelf(&mut self) {
        let _ = std::fs::create_dir_all(data_dir());
        if let Err(e) = std::fs::write(data_dir().join("shelf"), self.shelf.write()) {
            self.status = format!("Couldn't keep that: {e}");
        }
    }

    /// Which of the sound files to list: worked out when something about it changes, as there
    /// can be hundreds of thousands.
    pub(super) fn pick_samples(&mut self) {
        let words = crate::shelf::asked(&self.browse_query);
        let own = self.browse_shelf == "Samples";
        let nearest = own && self.alike.is_some();
        let mut n = 0;
        let mut picked = vec![];
        for (i, f) in self.samples.iter().enumerate() {
            let here = !own
                || self.sample_folder.as_ref().is_none_or(|d| f.path.starts_with(d))
                    && self.sample_kind.is_none_or(|k| f.kind == Some(k));
            if !here
                || !f.has(&words)
                    && (self.shelf.stars.is_empty() || !self.shelf.tagged(&Hear::File(f.path.clone()).key(), &words))
            {
                continue;
            }
            if self.browse_shelf == "Starred" && !self.shows_star(&Hear::File(f.path.clone()).key()) {
                continue;
            }
            n += 1;
            if nearest || picked.len() < 300 {
                picked.push(i);
            }
        }
        (self.picked, self.picked_of) = if nearest { self.nearest(picked) } else { (picked, n) };
    }

    /// Whether something's starred, with the word that's been picked if one has.
    pub(crate) fn shows_star(&self, key: &str) -> bool {
        self.shelf.starred(key)
            && self.star_tag.as_ref().is_none_or(|t| self.shelf.tags(key).any(|x| x.eq_ignore_ascii_case(t)))
    }
}
