// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Group with Assistant and Tidy Tab Titles: the answer is checked against the tabs it was sent
//! and shown as a question; nothing moves or is renamed before the user agrees.

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use browser_core::sidebar::{grouping_here, retitle_preview};
use store::Id;

use super::Heard;
use crate::clock::Change;
use crate::data::Platform;
use crate::shell::Shell;

type Space = (bool, Id);
type Groups = Vec<(String, Vec<Id>)>;

pub(crate) struct Asking {
    ticket: u64,
    space: Space,
    groups: bool,
    sent: HashSet<Id>,
    output: String,
    cancel: Arc<AtomicBool>,
}

#[derive(Debug)]
enum Proposed {
    Groups(HashSet<Id>, Groups),
    Titles(Vec<(Id, String)>),
}

pub(crate) struct Proposal {
    pub id: u64,
    space: Space,
    what: Proposed,
}

/// The question a proposal is shown as.
pub(crate) struct Asked {
    pub title: &'static str,
    pub detail: String,
    pub act: &'static str,
}

fn groups(output: &str, sent: &HashSet<Id>) -> Result<Groups, String> {
    let groups = ai::grouping::parse(output, sent).map_err(|e| format!("The assistant's answer was not a usable grouping: {e}"))?;
    Ok(groups.into_iter().map(|g| (g.name.chars().filter(|c| !store::is_invisible(*c)).collect(), g.tab_ids)).collect())
}

fn titles(output: &str, sent: &HashSet<Id>) -> Result<Vec<(Id, String)>, String> {
    ai::titles::parse(output, sent).map_err(|e| format!("The assistant's answer was not usable titles: {e}"))
}

fn waiting(groups: bool) -> &'static str {
    if groups { "Asking the assistant to group the tabs…" } else { "Asking the assistant for shorter titles…" }
}

impl<D: Platform> Shell<D> {
    /// Asks for groups of the loose tabs, or for shorter titles of the pinned ones.
    pub(super) fn propose(&mut self, groups: bool) {
        let (request, nothing) = if groups {
            (self.assistant_grouping(), "The assistant has nothing to group here.")
        } else {
            (self.assistant_titles(), "No pinned web tab to rename.")
        };
        let Some((space, request)) = request else {
            self.notice = Some(nothing.into());
            return;
        };
        self.notice = Some(waiting(groups).into());
        self.drop_asking();
        let (ticket, cancel) = (self.chat.ticket(), Arc::new(AtomicBool::new(false)));
        self.chat.asking = Some(Asking { ticket, space, groups, sent: request.sent, output: String::new(), cancel: cancel.clone() });
        let request = ai::Request { system: request.system.to_owned(), page: None, question: request.prompt };
        self.ask_provider(request, false, cancel, move |s, heard| s.proposal_heard(ticket, heard));
    }

    fn drop_asking(&mut self) {
        if let Some(asking) = self.chat.asking.take() {
            asking.cancel.store(true, Ordering::Relaxed);
        }
    }

    fn proposal_heard(&mut self, ticket: u64, heard: Heard) -> Change {
        let Some(asking) = self.chat.asking.as_mut().filter(|a| a.ticket == ticket) else { return Change::Nothing };
        asking.output.push_str(&heard.text);
        if asking.output.len() > ai::grouping::MAX_OUTPUT_BYTES {
            asking.cancel.store(true, Ordering::Relaxed);
        }
        let Some(end) = heard.end else { return Change::Nothing };
        let Some(Asking { space, groups: grouping, sent, output, .. }) = self.chat.asking.take() else { return Change::Nothing };
        let what =
            end.and_then(|()| if grouping { groups(&output, &sent).map(|g| Proposed::Groups(sent, g)) } else { titles(&output, &sent).map(Proposed::Titles) });
        match what {
            Ok(what) => {
                self.notice.take_if(|n| n == waiting(grouping));
                self.chat.proposal = Some(Proposal { id: ticket, space, what });
            }
            Err(why) => self.notice = Some(why),
        }
        Change::Screen
    }

    /// Drops what was asked or proposed for a space that is no longer shown with the assistant on.
    pub(super) fn follow_proposal(&mut self) {
        let here = |space| grouping_here(&self.model, &self.core, space);
        let (asking, proposal) = (self.chat.asking.as_ref().is_some_and(|a| !here(a.space)), self.chat.proposal.as_ref().is_some_and(|p| !here(p.space)));
        if asking {
            self.drop_asking();
        }
        if proposal {
            self.chat.proposal = None;
        }
    }

    pub(crate) fn proposal_asks(&self) -> Option<Asked> {
        Some(match &self.chat.proposal.as_ref()?.what {
            Proposed::Groups(_, groups) => {
                let names = groups.iter().map(|(name, ids)| format!("{name} ({})", ids.len())).collect::<Vec<_>>().join(", ");
                Asked { title: "Group tabs as the assistant suggests?", detail: format!("{names}. You can undo this."), act: "Group Tabs" }
            }
            Proposed::Titles(renames) => {
                let list = retitle_preview(&self.model.tabs, renames).into_iter().map(|(old, new)| format!("{old} → {new}")).collect::<Vec<_>>().join("\n");
                Asked { title: "Rename the pinned tabs?", detail: format!("{list}\nYou can undo this."), act: "Rename" }
            }
        })
    }

    pub(crate) fn answer_proposal(&mut self, accept: bool) {
        let Some(Proposal { space, what, .. }) = self.chat.proposal.take() else { return };
        if !accept || !grouping_here(&self.model, &self.core, space) {
            return;
        }
        match what {
            Proposed::Groups(sent, groups) => self.group_as_proposed(space, &sent, &groups),
            Proposed::Titles(renames) => self.retitle_as_proposed(space, &renames),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_grouping_answer_is_checked_against_the_tabs_sent() {
        let sent: HashSet<Id> = [1, 2, 3].into();
        assert_eq!(groups("{\"groups\":[{\"name\":\"News\",\"tab_ids\":[1,3]}]}", &sent).unwrap(), [("News".to_owned(), vec![1, 3])]);
        assert!(groups("{\"groups\":[{\"name\":\"News\",\"tab_ids\":[1,9]}]}", &sent).is_err());
        assert!(groups("not json", &sent).is_err());
    }
}
