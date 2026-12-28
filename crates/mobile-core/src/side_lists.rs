// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The profile's latest chats and its bookmarks in a tablet's sidebar, each folded under its header.

use std::cell::RefCell;

use browser_core::bookmarks::{self as marks, Place, SidebarFolders, SidebarRow};
use browser_core::haptics::Event as Haptic;
use browser_core::prefs;
use browser_core::sidebar::{ChatList, Snap};
use browser_core::text::bounded_title;
use serde_json::{Value, json};
use store::{Bookmark, Id};

use crate::clock::Change;
use crate::data::Platform;
use crate::session::{Out, Session, haptic, show};
use crate::shell::Shell;
use crate::state;

const CUSTOMIZE: (&str, &str) = ("customize", "Customize in Settings\u{2026}");

type Signature = (Option<(bool, Id)>, Option<(i64, (i64, i64))>);

/// What is folded, until Tarn quits, and the bookmarks as last read.
#[derive(Default)]
pub(crate) struct Lists {
    chats_shut: bool,
    marks_open: bool,
    folders: SidebarFolders,
    chats: RefCell<ChatList>,
    read: RefCell<Option<(Signature, Vec<Bookmark>)>>,
}

impl Lists {
    fn marks<D: Platform, T>(&self, s: &Shell<D>, with: impl FnOnce(&[Bookmark]) -> T) -> T {
        let now = (s.model.profile(), s.bookmarks_signature());
        let mut read = self.read.borrow_mut();
        if read.as_ref().is_none_or(|(before, _)| *before != now) {
            *read = Some((now, s.bookmarks()));
        }
        with(read.as_ref().map_or(&[], |(_, all)| all))
    }

    fn rows(&self, marks: &[Bookmark]) -> Vec<SidebarRow> {
        if self.marks_open { marks::sidebar_rows(marks, self.folders.open()) } else { Vec::new() }
    }
}

fn act(on: &str, act: &str, id: Option<Id>) -> Value {
    json!({ "do": "sidebarCommand", "on": on, "act": act, "id": id })
}

pub(crate) fn chats<D: Platform>(s: &Shell<D>, lists: &Lists) -> Value {
    if !s.switch_on(prefs::SIDEBAR_CHATS) || s.model.burner_shown() {
        return Value::Null;
    }
    let mut kept = lists.chats.borrow_mut();
    let Some(chats) = kept.rows(&s.model, &s.core, browser_core::now()) else { return Value::Null };
    let rows = chats.iter().filter(|_| !lists.chats_shut).map(|chat| {
        json!({ "id": format!("c{}", chat.id), "kind": "chat", "glyph": "message-circle", "icon": null, "title": bounded_title(&chat.title), "detail": chat.when, "depth": 0, "call": act("chats", "open", Some(chat.id)) })
    });
    json!({
        "title": "Chats", "open": !lists.chats_shut, "fold": act("chats", "fold", None), "rows": rows.collect::<Vec<_>>(),
        "more": { "label": "New Chat", "glyph": "square-pen", "call": act("chats", "new", None) },
    })
}

pub(crate) fn bookmarks<D: Platform>(s: &Shell<D>, lists: &Lists) -> Value {
    if !s.switch_on(prefs::SIDEBAR_BOOKMARKS) || s.model.burner_shown() {
        return Value::Null;
    }
    lists.marks(s, |marks| {
        if marks.is_empty() {
            return Value::Null;
        }
        let rows = lists.rows(marks).into_iter().map(|row| match row {
            SidebarRow::Mark { bookmark, depth, open } => {
                let url = bookmark.url.as_deref();
                json!({
                    "id": format!("m{}", bookmark.id), "kind": "mark", "mark": bookmark.id, "depth": depth, "detail": "",
                    "title": bounded_title(&url.map_or_else(|| bookmark.title.clone(), |url| marks::title_or_host(&bookmark.title, url))),
                    "icon": url.map_or(Value::Null, |url| state::icon(s, url)), "glyph": if url.is_some() { "globe" } else if open { "folder-open" } else { "folder" },
                    "open": url.is_none().then_some(open), "call": act("mark", "open", Some(bookmark.id)),
                })
            }
            SidebarRow::More { folder, depth, hidden } => json!({
                "id": format!("more{}", folder.unwrap_or_default()), "kind": "more", "glyph": "library", "icon": null, "depth": depth, "detail": "",
                "title": format!("{hidden} more in the Library"), "call": act("marks", "manage", folder),
            }),
        });
        json!({
            "title": "Bookmarks", "open": lists.marks_open, "fold": act("marks", "fold", None), "rows": rows.collect::<Vec<_>>(),
            "more": { "label": "Manage Bookmarks", "glyph": "library", "call": act("marks", "manage", None) },
        })
    })
}

/// The menu of a header or of a bookmark; those that cannot run now are left out.
pub(crate) fn menu<D: Platform>(s: &Shell<D>, call: &Value) -> Option<Vec<(&'static str, &'static str)>> {
    let id = call["id"].as_i64().unwrap_or_default();
    Some(match call["on"].as_str()? {
        "chats" => vec![("new", "New Chat"), ("hide", "Hide Chats in Sidebar"), CUSTOMIZE],
        "marks" => vec![("manage", "Manage Bookmarks"), ("hide", "Hide Bookmarks in Sidebar"), CUSTOMIZE],
        "mark" => {
            let all = s.bookmarks();
            let steps = [("up", "Move Up", true), ("down", "Move Down", false)];
            let steps = steps.into_iter().filter(|(.., up)| marks::step(&all, id, *up).is_some()).map(|(act, label, _)| (act, label));
            steps.chain([("manage", "Manage Bookmarks")]).collect()
        }
        _ => return None,
    })
}

pub(crate) fn run<D: Platform>(session: &mut Session<D>, call: &Value) -> Option<Out> {
    let (on, id) = (call["on"].as_str()?, call["id"].as_i64());
    let lists = &mut session.lists;
    Some(match (on, call["act"].as_str()?) {
        ("chats", "fold") => {
            lists.chats_shut = !lists.chats_shut;
            Out::of(Change::Data)
        }
        ("marks", "fold") => {
            lists.marks_open = !lists.marks_open;
            Out::of(Change::Data)
        }
        ("chats", "new") => session.done(|s| s.show_chat(None)).ask(show("page")),
        ("chats", "open") => session.done(|s| s.show_chat(id)).ask(show("page")),
        ("chats" | "marks", "hide") => session.done(|s| s.set_switch(if on == "chats" { prefs::SIDEBAR_CHATS } else { prefs::SIDEBAR_BOOKMARKS }, false)),
        ("chats" | "marks", "customize") => Out::of(Change::Screen).ask(show("settings:window")),
        ("marks", "manage") => crate::panels::open_marks(session, id),
        ("mark", "manage") => crate::panels::open_marks(session, None),
        ("mark", "open") => {
            let profile = session.shell.model.profile();
            let mark = session.shell.bookmarks().into_iter().find(|mark| Some(mark.id) == id)?;
            match mark.url {
                Some(url) => session.act(|s| s.open_bookmark(&url)).ask(show("page")),
                None => {
                    session.lists.folders.shown(profile);
                    session.lists.folders.toggle(mark.id);
                    Out::of(Change::Data)
                }
            }
        }
        ("mark", step @ ("up" | "down")) => session.done(|s| s.step_bookmark(id.unwrap_or_default(), step == "up")),
        ("mark", drag @ ("over" | "drop")) => {
            let Some(aim) = session.shell.drop_aim(&session.lists, id?, call["target"].as_i64(), call["share"].as_f64().unwrap_or_default() as f32) else {
                return Some(session.snapped(None));
            };
            if drag == "over" {
                let folder = match aim {
                    (Some(target), Place::Into | Place::First) => Some(target),
                    (target, _) => {
                        session.lists.marks(&session.shell, |marks| marks.iter().find(|mark| Some(mark.id) == target).and_then(|mark| mark.parent_id))
                    }
                };
                let place = match aim.1 {
                    Place::Before => "before",
                    Place::After => "after",
                    Place::Into | Place::First => "into",
                };
                return Some(Out { result: json!(place), ..session.snapped(folder.map(Snap::Folder)) });
            }
            session.snap = None;
            let out = session.done(|s| match aim {
                (Some(target), place) => s.drop_bookmark(id.unwrap_or_default(), target, place),
                (None, _) => s.bookmark_to_top(id.unwrap_or_default()),
            });
            out.ask(haptic(Haptic::Snap))
        }
        _ => return None,
    })
}

impl<D: Platform> Shell<D> {
    /// Where bookmark `id` let go at `share` of the height of `target`'s row lands, or of the header's without one;
    /// `None` on itself and inside its own folders.
    fn drop_aim(&self, lists: &Lists, id: Id, target: Option<Id>, share: f32) -> Option<(Option<Id>, Place)> {
        let Some(target) = target else { return Some((None, Place::Into)) };
        lists.marks(self, |marks| {
            if marks::subtree(marks, id).contains(&target) {
                return None;
            }
            let rows = lists.rows(marks);
            let below = marks::children_below(&rows);
            let (ix, folder) = rows.iter().enumerate().find_map(|(ix, row)| match row {
                SidebarRow::Mark { bookmark, .. } if bookmark.id == target => Some((ix, bookmark.url.is_none())),
                _ => None,
            })?;
            Some((Some(target), marks::drop_place(folder, below[ix], share)))
        })
    }
}
