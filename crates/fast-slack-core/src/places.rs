//! Where a conversation is filed: one place only. Moves are shown at once and
//! confirmed by Slack one after the other.

use std::collections::VecDeque;

#[derive(Debug, Clone, PartialEq)]
pub enum Place {
    /// The default list: no custom section, not a favorite.
    Default,
    Favorites,
    /// A custom section, by id.
    Section(String),
}

#[derive(Debug)]
pub struct Places {
    confirmed: Place,
    /// Moves not answered yet, oldest first; `None` is a section still being
    /// created, whose id is not known.
    pending: VecDeque<Option<Place>>,
}

impl Places {
    pub fn new(confirmed: Place) -> Self {
        Self {
            confirmed,
            pending: VecDeque::new(),
        }
    }

    pub fn push(&mut self, target: Option<Place>) {
        self.pending.push_back(target);
    }

    /// What to show: the latest move asked for, else what Slack last accepted.
    pub fn shown(&self) -> &Place {
        self.pending
            .iter()
            .rev()
            .find_map(Option::as_ref)
            .unwrap_or(&self.confirmed)
    }

    /// Slack accepted the oldest move; `created` is the id of its new section.
    pub fn done(&mut self, created: Option<String>) {
        if let Some(target) = self.pending.pop_front()
            && let Some(place) = created.map(Place::Section).or(target)
        {
            self.confirmed = place;
        }
    }

    /// Slack refused the oldest move; `star_done` when its favorite half had
    /// already gone through.
    pub fn failed(&mut self, star_done: bool) {
        let target = self.pending.pop_front().flatten();
        if !star_done {
            return;
        }
        if target == Some(Place::Favorites) {
            self.confirmed = Place::Favorites;
        } else if self.confirmed == Place::Favorites {
            self.confirmed = Place::Default;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn section(id: &str) -> Place {
        Place::Section(id.into())
    }

    #[test]
    fn rapid_moves_show_the_latest_and_survive_refusals() {
        let mut p = Places::new(Place::Default);
        p.push(Some(section("A")));
        p.push(Some(Place::Favorites));
        assert_eq!(p.shown(), &Place::Favorites);
        // An older answer does not bring back an older place.
        p.done(None);
        assert_eq!(p.shown(), &Place::Favorites);
        p.failed(false);
        assert_eq!(p.shown(), &section("A"));

        p.push(Some(section("B")));
        p.push(Some(section("C")));
        p.failed(false);
        assert_eq!(p.shown(), &section("C"));
        p.done(None);
        assert_eq!(p.shown(), &section("C"));
    }

    #[test]
    fn new_sections_and_half_done_moves() {
        let mut p = Places::new(Place::Favorites);
        p.push(None);
        assert_eq!(p.shown(), &Place::Favorites);
        p.done(Some("N".into()));
        assert_eq!(p.shown(), &section("N"));

        p.push(Some(Place::Favorites));
        p.failed(true);
        assert_eq!(p.shown(), &Place::Favorites);
        p.push(Some(section("A")));
        p.failed(true);
        assert_eq!(p.shown(), &Place::Default);
    }
}
