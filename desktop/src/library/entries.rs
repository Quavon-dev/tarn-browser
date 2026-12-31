// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the notes, snippets, easels and snapshots shelves do with a row: one way to make, open,
//! rename and delete each, and one menu. All of them belong to a saved profile and stay on this
//! device; a private space has none.

use browser_core::snapshot::{self, SpaceSnapshot};
use browser_core::{easel, notes, snippets, text::bounded_title};
use rune::{Align, FileDialogOptions, Side, Tx};
use store::Id;

use super::editor::Kind;
use super::{Row, Shelf};
use crate::keys::Command;
use crate::menus::{self, Entry, Item};
use crate::state::{State, now};

impl Shelf {
    /// Whether its rows are `Row::Entry`, kept in a saved profile only.
    pub fn holds_entries(self) -> bool {
        matches!(self, Shelf::Notes | Shelf::Snippets | Shelf::Easels | Shelf::Snapshots)
    }

    /// What the shelf says of itself above its rows.
    pub fn intro(self, private: bool) -> Option<&'static str> {
        Some(match (self, private) {
            (Shelf::Notes, false) => notes::INTRO,
            (Shelf::Notes, true) => notes::PRIVATE,
            (Shelf::Snippets, false) => snippets::NOTE,
            (Shelf::Snippets, true) => "Snippets belong to a saved profile. Open them outside a private space.",
            (Shelf::Easels, false) => easel::INTRO,
            (Shelf::Easels, true) => easel::PRIVATE,
            (Shelf::Snapshots, false) => "A snapshot keeps the addresses, titles and groups of this space's tabs. Opening one makes a new space of them.",
            (Shelf::Snapshots, true) => "Snapshots belong to a saved profile. A private space's tabs are never kept.",
            _ => return None,
        })
    }

    pub fn of(c: Command) -> Option<Shelf> {
        Some(match c {
            Command::ShowNotes => Shelf::Notes,
            Command::ShowSnippets => Shelf::Snippets,
            Command::ShowEasels => Shelf::Easels,
            Command::ShowSnapshots => Shelf::Snapshots,
            Command::ShowMemory => Shelf::Memory,
            _ => return None,
        })
    }
}

impl State {
    /// The saved profile whose entries are shown; none in a private space.
    pub fn saved_profile(&self) -> Option<Id> {
        self.model.profile().filter(|(private, _)| !private).map(|(_, id)| id)
    }

    pub(super) fn entry_rows(&self, shelf: Shelf, query: &str) -> Vec<Row> {
        let (Some(profile), disk) = (self.saved_profile(), &self.core.disk) else { return Vec::new() };
        let hit = |title: &str| browser_core::library::matches(query, title, "");
        let entry = |id, title: String, detail, icon| Row::Entry { id, title: bounded_title(&title), detail, icon };
        let time = now();
        let ago = |at| browser_core::library::ago(disk, at, time);
        match shelf {
            Shelf::Notes => {
                let rows = notes::sorted(&disk.notes(profile).unwrap_or_default(), query, notes::Sort::load(disk));
                rows.into_iter()
                    .map(|n| entry(n.id, n.title, format!("{}, {}", ago(n.updated), n.preview).trim_end_matches(", ").to_owned(), "file-text"))
                    .collect()
            }
            Shelf::Snippets => {
                let all = self.core.snippets(Some((false, profile)));
                snippets::matching(query, &all).into_iter().map(|s| entry(s.id, format!(";{}", s.name), snippets::preview(&s.body), "code")).collect()
            }
            Shelf::Easels => {
                let all = disk.easels(profile).unwrap_or_default().into_iter().filter(|e| hit(&e.title));
                all.map(|e| entry(e.id, e.title, ago(e.updated), "palette")).collect()
            }
            Shelf::Snapshots => {
                let all = disk.snapshots(profile).unwrap_or_default().into_iter().filter(|s| hit(&s.name));
                all.map(|s| entry(s.id, s.name, ago(s.created_at), "history")).collect()
            }
            _ => Vec::new(),
        }
    }

    /// Makes a new one: a note or snippet in the editor, an easel or snapshot named in its row.
    pub fn new_entry(&mut self, shelf: Shelf) {
        let Some(profile) = self.saved_profile() else { return self.show_toast(shelf.intro(true).unwrap_or_default()) };
        let made = match shelf {
            Shelf::Notes | Shelf::Snippets => {
                self.show_shelf(shelf);
                return self.edit(if shelf == Shelf::Notes { Kind::Note } else { Kind::Snippet }, None, "", "");
            }
            Shelf::Easels => self.core.disk.save_easel(profile, None, "New Easel").ok().map(|e| e.id),
            _ => {
                let Some(space) = self.model.current_space() else { return };
                let at = now();
                let name = format!("{} {}", space.space.name, browser_core::shield_card::date(at));
                let saved = snapshot::save(&self.core.disk, space, &name, at);
                if saved.is_none() {
                    return self.show_toast("Only a space with unpinned tabs can be saved");
                }
                saved.map(|s| s.id)
            }
        };
        let Some(id) = made else { return self.show_toast("There is no room for another one; delete one first") };
        self.show_shelf(shelf);
        self.begin_rename_entry(id);
    }

    pub fn begin_rename_entry(&mut self, id: Id) {
        let title = self.library.rows.iter().find_map(|r| match r {
            Row::Entry { id: found, title, .. } if *found == id => Some(title.clone()),
            _ => None,
        });
        if let Some(title) = title {
            self.library.query.focused = false;
            self.library.renaming = Some((id, super::selected(title)));
        }
    }

    /// Names an easel or snapshot; false on any other shelf.
    pub(super) fn rename_entry(&mut self, id: Id, title: &str) -> bool {
        let Some(profile) = self.saved_profile() else { return false };
        match self.library.shelf {
            Some(Shelf::Easels) => drop(self.core.disk.save_easel(profile, Some(id), title)),
            Some(Shelf::Snapshots) => drop(self.core.disk.rename_snapshot(profile, id, title)),
            _ => return false,
        }
        true
    }

    pub fn open_entry(&mut self, id: Id) {
        let Some(profile) = self.saved_profile() else { return };
        match self.library.shelf {
            Some(Shelf::Notes) => {
                if let Some(n) = self.core.disk.notes(profile).unwrap_or_default().into_iter().find(|n| n.id == id) {
                    self.edit(Kind::Note, Some(id), &n.title, &n.body);
                    self.library.note = Some(id);
                    if let Some(e) = &mut self.library.editing {
                        e.updated = Some(n.updated);
                    }
                }
            }
            Some(Shelf::Snippets) => {
                if let Some(s) = self.core.snippets(Some((false, profile))).iter().find(|s| s.id == id) {
                    self.edit(Kind::Snippet, Some(id), &s.name, &s.body);
                }
            }
            Some(Shelf::Easels) => self.open_easel(id),
            Some(Shelf::Snapshots) => self.restore_snapshot(id, true),
            _ => {}
        }
    }

    /// Opens a snapshot's tabs in a space of their own, or below the tabs of this one.
    fn restore_snapshot(&mut self, id: Id, new_space: bool) {
        let (Some(profile), Some(here)) = (self.saved_profile(), self.model.current_space().map(|s| s.space.id)) else { return };
        let core = self.core.clone();
        let saved = match SpaceSnapshot::load(&core.disk, profile, id) {
            Ok(saved) => saved,
            Err(why) => return self.show_toast(why.message()),
        };
        let target = if new_space {
            let name = core.disk.snapshots(profile).unwrap_or_default().into_iter().find(|s| s.id == id).map(|s| s.name).unwrap_or_default();
            let Ok(space) = core.disk.create_space(profile, &name, "") else { return self.show_toast("Tarn could not create a space for this snapshot") };
            space.id
        } else {
            here
        };
        let last = saved.restore(&core.disk, target);
        self.model.reload_spaces(&core);
        if let Some(ix) = self.model.spaces.iter().position(|s| !s.private && s.space.id == target).filter(|_| new_space) {
            self.switch_space(ix);
        } else {
            self.model.reload_space(&core);
        }
        self.sync();
        if let Some(id) = last {
            self.select_key(browser_core::tabs::TabKey { private: false, id });
        }
    }

    /// Deletes it at once; Undo puts it back as it was.
    pub fn delete_entry(&mut self, id: Id) {
        let (Some(profile), Some(shelf)) = (self.saved_profile(), self.library.shelf) else { return };
        if self.open_note().is_some_and(|e| e.id == Some(id)) {
            self.leave_editor();
        }
        let core = self.core.clone();
        let disk = &core.disk;
        type Undo = Box<dyn Fn(&mut State)>;
        let undo: Option<(&str, Undo)> = match shelf {
            Shelf::Notes => disk.notes(profile).unwrap_or_default().into_iter().find(|n| n.id == id).map(|n| {
                disk.delete_note(profile, id).ok();
                ("Note deleted", Box::new(move |s: &mut State| drop(s.core.disk.save_note(profile, None, &n.title, &n.body))) as Undo)
            }),
            Shelf::Snippets => core.snippets(Some((false, profile))).iter().find(|s| s.id == id).cloned().map(|sn| {
                disk.delete_snippet(profile, id).ok();
                core.snippets_changed();
                let undo = move |s: &mut State| {
                    snippets::save(&s.core.disk, profile, None, &sn.name, &sn.body).ok();
                    s.core.snippets_changed();
                };
                ("Snippet deleted", Box::new(undo) as Undo)
            }),
            Shelf::Easels => easel::Kept::of(disk, profile, id).map(|kept| {
                disk.delete_easel(profile, id).ok();
                (
                    "Easel deleted",
                    Box::new(move |s: &mut State| {
                        kept.restore(&s.core.disk);
                    }) as Undo,
                )
            }),
            Shelf::Snapshots => disk.snapshots(profile).unwrap_or_default().into_iter().find(|s| s.id == id).and_then(|sn| {
                let data = disk.snapshot_data(profile, id).ok()?;
                disk.delete_snapshot(profile, id).ok();
                let undo = move |s: &mut State| drop(s.core.disk.create_snapshot(profile, &sn.name, sn.created_at, &data));
                Some(("Snapshot deleted", Box::new(undo) as Undo))
            }),
            _ => None,
        };
        if let Some((said, undo)) = undo {
            self.offer(said, "Undo", move |s, _| undo(s));
        }
    }

    pub fn flip_note_sort(&mut self) {
        let next = if notes::Sort::load(&self.core.disk) == notes::Sort::Edited { notes::Sort::Title } else { notes::Sort::Edited };
        next.save(&self.core.disk);
    }

    /// Saves every note of the profile as one Markdown file where the user says.
    pub fn export_notes(&mut self, tx: &mut Tx) {
        let Some(profile) = self.saved_profile() else { return };
        self.keep_note();
        let all = notes::markdown(&self.core.disk.notes(profile).unwrap_or_default());
        if all.is_empty() {
            return self.show_toast(notes::EMPTY);
        }
        let options = FileDialogOptions { title: "Export Notes".into(), file_name: Some(notes::EXPORT_NAME.into()), ..Default::default() };
        tx.save_file(options, move |s: &mut State, picked, _| {
            let Some(path) = s.picked_file(picked) else { return };
            match std::fs::write(&path, &all) {
                Ok(()) => s.offer("Notes exported", "Show", move |_, _| crate::native::reveal_in_finder(&path)),
                Err(e) => s.show_toast(format!("The notes could not be saved: {e}")),
            }
        });
    }

    /// The bookmark folder unused tabs are archived in.
    pub fn show_archived(&mut self) {
        let folder =
            self.bookmarks().iter().find(|b| b.url.is_none() && b.parent_id.is_none() && b.title == browser_core::closed::ARCHIVE_FOLDER).map(|b| b.id);
        if folder.is_none() {
            return self.show_toast("No archived tabs yet");
        }
        self.show_shelf(Shelf::Bookmarks);
        self.open_folder(folder);
        self.refresh_library();
    }
}

fn note(s: &State, id: Id) -> Option<store::Note> {
    s.core.disk.notes(s.saved_profile()?).ok()?.into_iter().find(|n| n.id == id)
}

pub fn menu(s: &mut State, id: Id, anchor: String, tx: &mut Tx) {
    let Some(shelf) = s.library.shelf else { return };
    s.keep_note();
    let mut entries = match shelf {
        Shelf::Snapshots => {
            vec![Entry::Item(Item::new("open", "Open in New Space").icon("plus")), Entry::Item(Item::new("here", "Open in This Space").icon("layout-grid"))]
        }
        Shelf::Easels => vec![Entry::Item(Item::new("open", "Open").icon("palette"))],
        _ => vec![Entry::Item(Item::new("open", "Edit").icon("pencil")), Entry::Item(Item::new("copy", "Copy Text").icon("file-text"))],
    };
    if shelf == Shelf::Notes && s.assistant_allowed() {
        entries.push(Entry::Item(Item::new("ask", "Ask Assistant").icon("sparkles")));
    }
    if matches!(shelf, Shelf::Easels | Shelf::Snapshots) {
        entries.push(Entry::Item(Item::new("rename", "Rename").icon("pencil")));
    }
    entries.extend([Entry::Separator, Entry::Item(Item::new("delete", "Delete").icon("trash").destructive())]);
    menus::open(s, tx, anchor, Side::Bottom, Align::End, 220.0, entries, move |s, picked, tx| match picked {
        "open" => s.open_entry(id),
        "here" => s.restore_snapshot(id, false),
        "rename" => s.begin_rename_entry(id),
        "delete" => s.delete_entry(id),
        "ask" => {
            if let Some(note) = note(s, id) {
                s.close_shelf();
                s.ask_note(&note);
            }
        }
        "copy" => {
            let words = if shelf == Shelf::Snippets { super::snippets::snippet_text(s, id) } else { note(s, id).map(|n| n.body) };
            if let Some(words) = words {
                tx.copy(words);
            }
        }
        _ => {}
    });
}
