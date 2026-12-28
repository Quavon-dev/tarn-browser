// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What else can be done with a row of the search bar: a list in place of the rows, which → opens
//! and Esc leaves.

use browser_core::palette::{self as core, Action as Act, Item};
use browser_core::tabs::TabKey;

use crate::state::{Action, ActionId, Pick, State};

pub struct RowActions {
    pub title: String,
    pub rows: Vec<Pick>,
    query: String,
    /// The row they belong to, picked again on the way back.
    row: usize,
}

impl State {
    /// The actions shown in place of what `query` finds.
    pub fn shown_actions(&self, query: &str) -> Option<&RowActions> {
        self.row_actions.as_ref().filter(|a| a.query == query)
    }

    /// The name of a row and its actions; `None` for one that has none.
    pub fn actions_of(&self, pick: &Pick) -> Option<(String, Vec<Pick>)> {
        let item = match pick {
            Pick::Tab(key) | Pick::Text(key, ..) => Item::Tab(key.id),
            Pick::Visit(url, _) if self.history().iter().any(|h| h.url == *url) => Item::History(url.clone()),
            Pick::Visit(url, _) => Item::Bookmark(url.clone()),
            Pick::Action(Action { id: id @ ActionId::Command(_), title }) => {
                return Some((title.clone(), vec![Pick::Action(Action { id: *id, title: "Run".into() })]));
            }
            _ => return None,
        };
        let (title, spaces) = match pick {
            Pick::Tab(key) | Pick::Text(key, ..) => (self.tab(*key)?.title.clone(), self.model.move_targets(&self.core, *key)),
            Pick::Visit(url, title) => (if title.is_empty() { url.clone() } else { title.clone() }, Vec::new()),
            _ => return None,
        };
        let spaces: Vec<&str> = spaces.into_iter().map(|ix| &*self.model.spaces[ix].space.name).collect();
        Some((title, core::actions(&item, &spaces).into_iter().map(|(label, act)| Pick::Act(item.clone(), act, label)).collect()))
    }

    fn typed(&self) -> &str {
        self.command.as_ref().or(self.address.as_ref()).map_or(&self.start.text, |e| &e.text)
    }

    pub fn open_actions(&mut self, row: usize) -> bool {
        let query = self.typed().to_owned();
        // Only the command bar shows rows before anything is typed.
        let hidden = self.command.is_none() && query.trim().is_empty();
        if hidden || self.shown_actions(&query).is_some() || (self.command.is_some() && self.find_tabs.is_some()) {
            return false;
        }
        let Some((title, rows)) = self.results(&query).get(row).and_then(|pick| self.actions_of(pick)) else { return false };
        self.row_actions = Some(RowActions { title, rows, query, row });
        self.picked = 0;
        true
    }

    pub fn leave_actions(&mut self) -> bool {
        let query = self.typed().to_owned();
        let Some(left) = self.row_actions.take().filter(|a| a.query == query) else { return false };
        self.picked = left.row;
        true
    }

    /// An action as the row that does the same, where there is one.
    pub fn plain_pick(&self, pick: Pick) -> Pick {
        let Pick::Act(item, act, _) = &pick else { return pick };
        let url = self.address_of(item);
        match (item, act, url) {
            (Item::Tab(id), Act::Switch, _) => Pick::Tab(self.tab_key(*id)),
            (_, Act::Open, Some(url)) => Pick::Visit(url, String::new()),
            (_, Act::CopyLink, Some(url)) => Pick::Answer(core::Answer { label: url.clone(), copy: url }),
            _ => pick,
        }
    }

    /// Does what stays in the list: a page taken out of history is gone from the rows, which show again.
    pub fn act_in_place(&mut self, pick: &Pick) -> bool {
        let Pick::Act(Item::History(url), Act::RemoveFromHistory, _) = pick else { return false };
        self.remove_visit(url);
        self.row_actions = None;
        let query = self.typed().to_owned();
        self.picked = self.first_pick(&query);
        true
    }

    /// The rest, once the list has closed.
    pub fn act(&mut self, item: Item, act: Act) {
        match (&item, act) {
            (Item::Tab(id), Act::Close) => self.close_tab(self.tab_key(*id)),
            (Item::Tab(id), Act::MoveToSpace(n)) => {
                let key = self.tab_key(*id);
                if let Some(space) = self.model.move_targets(&self.core, key).get(n).copied() {
                    self.move_to_space(key, space);
                }
            }
            (_, Act::OpenInNewTab) => {
                if let Some(url) = self.address_of(&item) {
                    self.new_tab(&url);
                }
            }
            _ => {}
        }
    }

    fn tab_key(&self, id: store::Id) -> TabKey {
        TabKey { private: self.model.private(), id }
    }

    fn address_of(&self, item: &Item) -> Option<String> {
        match item {
            Item::Tab(id) => self.model.tab(self.tab_key(*id)).map(|t| t.url.clone()).filter(|url| !url.is_empty()),
            Item::Bookmark(url) | Item::History(url) => Some(url.clone()),
            Item::Command(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::tests::fresh;

    fn labels(s: &State, query: &str) -> Vec<String> {
        s.results(query).into_iter().filter_map(|p| if let Pick::Act(_, _, label) = p { Some(label) } else { None }).collect()
    }

    fn type_in(s: &mut State, query: &str) {
        s.open_command();
        s.command = Some(rune::TextEdit::new(query));
        s.complete_search(|s| s.command.as_mut());
        s.command = Some(rune::TextEdit::new(query));
    }

    fn row_of(s: &State, query: &str, wanted: impl Fn(&Pick) -> bool) -> usize {
        s.results(query).iter().position(wanted).unwrap()
    }

    fn act(s: &mut State, query: &str, label: &str) {
        let pick = s.results(query).into_iter().find(|p| matches!(p, Pick::Act(_, _, l) if l == label)).unwrap();
        s.run(pick);
    }

    #[test]
    fn a_tabs_actions_take_the_rows_place_until_left_or_typed_over() {
        let mut s = fresh();
        s.new_tab("https://alpine.test/");
        let key = s.model.active.unwrap();
        s.new_tab("https://b.test/");
        type_in(&mut s, "alpine");
        let row = row_of(&s, "alpine", |p| *p == Pick::Tab(key));
        assert!(s.open_actions(row));
        assert_eq!(labels(&s, "alpine"), ["Switch to Tab", "Close Tab", "Copy Link"]);
        assert!(!s.open_actions(0), "an action has none of its own");
        assert!(s.leave_actions());
        assert_eq!(s.picked, row, "back on its row");
        assert!(s.open_actions(row));
        assert!(labels(&s, "alpine l").is_empty(), "typing on finds rows again");
        act(&mut s, "alpine", "Close Tab");
        assert!(s.model.tab(key).is_none() && s.command.is_none() && s.row_actions.is_none());
    }

    #[test]
    fn a_page_of_history_is_copied_or_removed_from_the_list() {
        let mut s = fresh();
        s.new_tab("https://b.test/");
        s.record_visit(s.model.active.unwrap(), "https://alpine.test/lake", "Alpine lake");
        type_in(&mut s, "alpine");
        let visit = |p: &Pick| matches!(p, Pick::Visit(url, _) if url == "https://alpine.test/lake");
        let row = row_of(&s, "alpine", visit);
        s.open_actions(row);
        assert_eq!(labels(&s, "alpine"), ["Open", "Open in New Tab", "Copy Link", "Remove from History"]);
        act(&mut s, "alpine", "Remove from History");
        assert!(s.command.is_some(), "the list stays open");
        assert!(!s.results("alpine").iter().any(visit) && labels(&s, "alpine").is_empty());
        let copy = s.plain_pick(Pick::Act(Item::Bookmark("https://a.test/".into()), Act::CopyLink, String::new()));
        assert!(matches!(copy, Pick::Answer(a) if a.copy == "https://a.test/"));
    }

    #[test]
    fn the_address_field_opens_a_page_in_its_own_tab_or_a_new_one() {
        for (label, more) in [("Open", 0), ("Open in New Tab", 1)] {
            let mut s = fresh();
            s.new_tab("https://b.test/");
            s.record_visit(s.model.active.unwrap(), "https://alpine.test/lake", "Alpine lake");
            let tabs = s.model.tabs.len();
            s.edit_address();
            s.address = Some(rune::TextEdit::new("alpine"));
            let row = row_of(&s, "alpine", |p| matches!(p, Pick::Visit(..)));
            s.open_actions(row);
            s.picked = labels(&s, "alpine").iter().position(|l| l == label).unwrap();
            s.submit_address();
            assert_eq!(s.model.tabs.len(), tabs + more, "{label}");
        }
    }
}
