// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Spaces and profiles: making, editing and deleting them, their schedules and space
//! files. The core decides what may be saved and what goes with a profile.

use std::cell::Cell;
use std::path::{Path, PathBuf};

use browser_core::space_card::{SpaceDraft, custom_color};
use browser_core::tabs::SpaceRef;
use browser_core::{profile_data, profiles, schedule, space_share};
use rune::{Align, FileDialogOptions, Side, Tx};

use super::*;
use crate::menus::{Entry, Item, more};

pub const ICONS: &[&str] = &browser_core::icon::SYMBOLS;
pub const COLOURS: &[&str] = &["red", "vermilion", "orange", "yellow", "green", "teal", "blue", "indigo", "purple", "pink", "graphite"];
/// What a temporary window answers to anything about other spaces.
const ONE_SPACE: &str = "A temporary window keeps to its one space";

/// The open card for a space or profile: what is being made and its fields.
pub struct Editor {
    pub command: Command,
    pub draft: SpaceDraft,
    pub name: TextEdit,
    /// The new profile's name, or the edited one's.
    pub profile: TextEdit,
    /// A colour of the user's own, as `#rrggbb`.
    pub colour: TextEdit,
    /// All of a new profile's first space is in the card, not its name alone.
    pub more: bool,
}

impl Editor {
    /// The draft with what the fields hold now.
    pub fn draft(&self) -> SpaceDraft {
        let mut draft = self.draft.clone();
        draft.name.clone_from(&self.name.text);
        draft.profile_name.clone_from(&self.profile.text);
        draft
    }

    pub fn edits_profile(&self) -> bool {
        self.command == Command::EditProfile
    }

    /// The colour the card is about.
    pub fn colour_slot(&mut self) -> &mut String {
        if self.edits_profile() { &mut self.draft.profile_color } else { &mut self.draft.color }
    }

    pub fn pick_colour(&mut self, colour: &str) {
        colour.clone_into(self.colour_slot());
        self.colour = TextEdit::new(if colour.starts_with('#') { colour } else { "" });
    }

    /// A colour typed in full applies at once; anything shorter changes nothing yet.
    pub fn typed_colour(&mut self) {
        if let Some(colour) = custom_color(&self.colour.text) {
            *self.colour_slot() = colour;
        }
    }
}

fn selected(text: &str) -> TextEdit {
    let mut edit = TextEdit::new(text);
    edit.set_selection(0, text.len());
    edit.focused = true;
    edit
}

impl State {
    /// Opens the card for New Space, Edit Space, New Profile or Edit Profile, or asks for the name
    /// of what Delete Space or Delete Profile deletes.
    pub fn edit_space(&mut self, c: Command) {
        self.edit_space_at(c, self.space());
    }

    /// `edit_space` for the space at `ix`, or its profile.
    pub fn edit_space_at(&mut self, c: Command, ix: usize) {
        if self.model.confined.is_some() {
            return self.show_toast(ONE_SPACE);
        }
        let Some(space) = self.model.spaces.get(ix) else { return };
        let (private, profile_id) = (space.private, space.space.profile_id);
        // A profile goes with its last space.
        let c = if c == Command::DeleteSpace && self.model.profile_deleted_with(ix).is_some() { Command::DeleteProfile } else { c };
        let disk = &self.core.disk;
        let mut draft = match c {
            Command::NewSpace | Command::NewProfile => SpaceDraft::new(&self.model.spaces, Some(space), &disk.profiles().unwrap_or_default()),
            _ => SpaceDraft::edit(space),
        };
        match c {
            Command::NewProfile => draft.pick_profile(None, &self.model.spaces),
            Command::EditProfile | Command::DeleteProfile => {
                if private {
                    return self.show_toast("A private space has no profile of its own to change");
                }
                let Ok(profile) = disk.profile(profile_id) else { return };
                if c == Command::DeleteProfile && !profiles::deletable(disk, profile_id) {
                    return self.show_toast("Tarn keeps at least one profile");
                }
                (draft.profile_name, draft.profile_color) = (profile.name, profile.color);
            }
            Command::DeleteSpace if self.model.space_to_delete(&self.core, private, space.space.id).is_none() => {
                return self.show_toast("This space cannot be deleted");
            }
            Command::EditSpace if private && self.model.burner == Some(space.space.id) => return self.show_toast("A burner tab has no settings to keep"),
            _ => {}
        }
        if matches!(c, Command::DeleteSpace | Command::DeleteProfile) {
            self.ask(c, None, String::new());
            self.draft = Some(draft);
            return;
        }
        self.close_overlays();
        let on_profile = matches!(c, Command::EditProfile | Command::NewProfile);
        let colour = if c == Command::EditProfile { &draft.profile_color } else { &draft.color };
        let field = |text: &str, focused: bool| if focused { selected(text) } else { TextEdit::new(text) };
        self.editor = Some(Editor {
            command: c,
            name: field(&draft.name, !on_profile),
            profile: field(&draft.profile_name, on_profile),
            colour: TextEdit::new(if colour.starts_with('#') { colour.as_str() } else { "" }),
            more: false,
            draft,
        });
    }

    /// Whether the card can be saved as it stands.
    pub fn space_card_ready(&self) -> bool {
        let Some(e) = &self.editor else { return false };
        let disk = &self.core.disk;
        match e.edits_profile() {
            true => profiles::profile_name(disk, &e.profile.text, e.draft.profile).is_some(),
            false => e.draft().ready(&self.model.spaces, &disk.profiles().unwrap_or_default()).is_some(),
        }
    }

    /// Saves the card and closes it; it stays open while it cannot be saved. Returns the space the
    /// user wants to share its profile's sign-ins again, which `set_separate` does once confirmed.
    pub fn save_space_card(&mut self) -> Option<SpaceRef> {
        if !self.space_card_ready() {
            return None;
        }
        let e = self.editor.take()?;
        self.leave_card(super::Overlay::Space);
        let core = self.core.clone();
        if e.edits_profile() {
            let id = e.draft.profile?;
            let name = profiles::profile_name(&core.disk, &e.profile.text, Some(id))?;
            if core.disk.set_profile(id, &name, &e.draft.profile_color).is_err() {
                self.hold_warning("The profile could not be saved");
                return None;
            }
            if let Some(rt) = core.profiles.borrow_mut().get_mut(&(false, id)) {
                (rt.profile.name, rt.profile.color) = (name, e.draft.profile_color);
            }
            self.sync();
            return None;
        }
        let mut draft = e.draft();
        let share = draft.separation() == Some(false);
        draft.separate |= share;
        let Ok(id) = core.save_space(&draft, &self.model.spaces, &core.disk.profiles().unwrap_or_default()) else {
            self.hold_warning("The space could not be saved");
            return None;
        };
        self.model.reload_spaces(&core);
        let saved = self.model.spaces.iter().find(|s| s.private == draft.private && s.space.id == id).cloned();
        if let Some(space) = saved.as_ref().filter(|_| draft.separation() == Some(true)) {
            self.restore_pages(space.space.profile_id);
        }
        if draft.editing.is_some() {
            self.relist()
        } else {
            self.show_space(draft.private, id)
        }
        saved.filter(|s| share && s.space.data_store_uuid.is_some())
    }

    /// Gives a saved space sign-ins of its own, or deletes those and shares its profile's again.
    pub fn set_separate(&mut self, space: &SpaceRef, on: bool) {
        if self.model.confined.is_some() {
            return self.show_toast(ONE_SPACE);
        }
        if let Err(e) = self.core.set_space_isolated(space, on) {
            return self.hold_warning(format!("The space's website data could not be changed ({e})"));
        }
        self.restore_pages(space.space.profile_id);
    }

    /// Prepares the profile's stores after one opened and moves every page to the store its space uses now.
    fn restore_pages(&mut self, profile: Id) {
        crate::web::prepare_stores(&self.core, false, profile);
        self.renew_rules(profile);
        self.each_window(|s| {
            s.model.reload_spaces(&s.core);
            s.relist();
        });
        self.settle_stores();
    }

    /// Reads the spaces again and shows the one with `id`.
    fn show_space(&mut self, private: bool, id: Id) {
        self.model.reload_spaces(&self.core);
        match self.model.spaces.iter().position(|s| s.private == private && s.space.id == id) {
            Some(ix) if ix != self.space() => self.switch_space(ix),
            // The same row, though perhaps of a space made anew.
            _ => {
                self.model.reload_space(&self.core);
                self.sync();
            }
        }
    }

    /// Acts on what was typed in the command bar for `c`; false when it does not fit.
    pub fn save_space(&mut self, c: Command, value: &str) -> bool {
        let Some(draft) = self.draft.clone() else { return false };
        let mut spaces = self.model.spaces.iter().map(|s| (s.private, s.space.id, s.space.profile_id));
        let Some((private, space, profile)) = spaces.find(|(p, s, id)| (*p, Some(*s), Some(*id)) == (draft.private, draft.editing, draft.profile)) else {
            return false;
        };
        match c {
            Command::DeleteProfile if value == draft.profile_name => self.delete_profile(profile),
            Command::DeleteSpace if value == draft.name => {
                let Some((keys, next)) = self.model.delete_space(&self.core, private, space) else { return false };
                self.each_window(|s| keys.iter().for_each(|k| s.forget_tab(*k)));
                self.save_recent();
                if let Some(next) = next {
                    self.switch_space(next);
                }
                self.relist();
                self.settle_stores();
                true
            }
            _ => false,
        }
    }

    /// Deletes a store and takes it off the list the next launch works off once it is gone. False
    /// where it could not be deleted; WebKit answers later, while a page or download may still use it.
    pub(super) fn remove_store(&self, uuid: &str) -> bool {
        let (core, store, kept) = (self.core.clone(), uuid.to_owned(), Rc::new(Cell::new(false)));
        let tell = kept.clone();
        let done = move |gone: bool| {
            tell.set(!gone);
            if gone {
                profiles::set_retired(&core.disk, &store, false);
            }
        };
        (self.delete_store)(uuid, Box::new(done));
        !kept.get()
    }

    /// Whether the space at `ix` closes with everything in it rather than being deleted: a private
    /// one that is its profile's only one, or the burner.
    pub fn closes(&self, ix: usize) -> bool {
        let of = |ix: usize| self.model.spaces.get(ix).filter(|s| s.private && self.model.confined.is_none()).map(|s| s.space.profile_id);
        of(ix).is_some_and(|profile| (0..self.model.spaces.len()).filter(|i| of(*i) == Some(profile)).count() == 1)
    }

    /// Closes the private space at `ix` and clears its profile at once, asking first while a download
    /// of it runs.
    pub fn close_private(&mut self, ix: usize, tx: &mut Tx) {
        let Some(space) = self.model.spaces.get(ix).filter(|s| s.private && self.model.confined.is_none()) else { return };
        if self.model.burner == Some(space.space.id) {
            return self.switch_space(self.model.way_back(self.burner_from));
        }
        let profile = space.space.profile_id;
        if !self.library.transfers.iter().any(|t| t.profile == (true, profile)) {
            return self.end_private(profile);
        }
        let anchor = if self.model.private() { "close-private" } else { "page-menu" };
        let entries = vec![
            more::words("A download is still running. Closing the private space stops it.".into()),
            Entry::Item(Item::new("close", "Stop and Close").destructive()),
            more::cancel(),
        ];
        crate::menus::open(self, tx, anchor, Side::Bottom, Align::Start, 240.0, entries, move |s, picked, _| {
            if picked == "close" {
                s.end_private(profile);
            }
        });
    }

    fn end_private(&mut self, id: Id) {
        self.forget_profile((true, id));
        self.forget_transfers(|p| p == (true, id));
        let core = self.core.clone();
        self.model.close_private(&core, id);
        self.tools.face.take();
        self.forget_private_offers();
        self.each_window(|s| {
            s.model.reload_spaces(&core);
            // A mini window over it closes by itself.
            if s.open && s.model.current_space().is_none() && s.mini.is_none() {
                s.switch_space(s.model.way_back_from_private());
            }
            s.sync();
        });
    }

    /// Deletes the saved logins deleted profiles left behind.
    pub(super) fn purge_passwords(&self) {
        let vaults = browser_core::passwords::retired(&self.core.disk);
        if !vaults.is_empty() {
            (self.purge_vaults)(vaults);
        }
    }

    /// Drops what every window holds in memory of a profile: its pages, recently closed tabs,
    /// history and icons.
    fn forget_profile(&mut self, profile: (bool, Id)) {
        self.each_window(|s| {
            let keys: Vec<_> = s.live.keys().chain(s.pages.keys()).copied().filter(|k| s.profile_of(*k) == Some(profile)).collect();
            keys.into_iter().for_each(|k| s.forget_tab(k));
            s.model.closed_tabs.clear_profile(profile.0, profile.1);
            if s.model.profile() == Some(profile) {
                s.model.active = None;
            }
        });
        self.icons.retain(|(p, _), _| *p != profile);
        self.icons_loaded.retain(|p| *p != profile);
        crate::web::settle_downloads(self, |p| p == profile);
        self.history.take();
    }

    /// Deletes a profile with its spaces, tabs and history, and its website data unless another
    /// profile shares it.
    pub(super) fn delete_profile(&mut self, id: Id) -> bool {
        let core = self.core.clone();
        if !profiles::deletable(&core.disk, id) {
            return false;
        }
        self.forget_profile((false, id));
        let chromium = crate::web::chromium_data(&core, id);
        let Some(deleted) = profiles::delete(&core.disk, id) else { return false };
        self.purge_passwords();
        let saving = self.saves_in((false, id));
        self.forget_transfers(|p| p == (false, id));
        self.each_window(|s| s.forget_chat(id));
        self.empty_extensions(id, &deleted.own_store, false);
        let old = core.profiles.borrow_mut().remove(&(false, id));
        old.into_iter().flat_map(|rt| rt.into_stores()).for_each(|data| drop(core.retire(data, saving)));
        core.wiped_at.borrow_mut().remove(&(false, id));
        core.snippets_changed();
        core.quick_links_changed();
        self.model.reload_spaces(&core);
        self.save_recent();
        crate::native::FilterLists::remove(&format!("zap.{}", deleted.own_store));
        let mut left = chromium.as_ref().is_some_and(|data| !crate::web::forget_chromium(&core, data));
        if !deleted.still_used {
            left |= !self.retire(&deleted.store);
        }
        self.settle_stores();
        self.switch_space(0);
        self.sync();
        if left {
            self.hold_warning(crate::web::DATA_LEFT);
        }
        true
    }

    /// Empties a website data store and deletes it, now or at the next launch; false where it stays on disk.
    pub(super) fn retire(&self, store: &str) -> bool {
        crate::native::DataStore::wipe_persistent(store);
        profiles::set_retired(&self.core.disk, store, true);
        self.remove_store(store)
    }

    /// Deletes a store profiles share, where Chromium runs, and moves them to an empty one together.
    /// `id` is the profile being emptied, with `saving` as `leave_store` takes it. False where the
    /// store stays on disk.
    pub(super) fn empty_shared(&mut self, store: &str, id: Id, saving: bool) -> bool {
        let moved = if crate::native::WEBKIT { self.core.renew_store_beside(store) } else { self.core.renew_store(store) };
        for other in &moved {
            self.leave_store(*other, *other == id && saving);
        }
        let gone = crate::web::empty_chromium(&self.core, store) & self.retire(store);
        moved.into_iter().filter(|other| *other != id).for_each(|other| self.renew_extensions(other));
        gone
    }

    /// Closes a profile that has another store now, with what runs of it.
    fn leave_store(&mut self, id: Id, saving: bool) {
        self.stop_extensions(id);
        self.let_store_go(id, saving);
        crate::web::part_chromium(&self.core, id);
    }

    /// Closes a profile's pages and lets its stores go, unless a download needs them: one still
    /// listed, or with `saving` one that is not any more. Its pages open on the store it has then.
    pub(super) fn let_store_go(&mut self, id: Id, saving: bool) {
        self.drop_pages_of((false, id));
        crate::web::settle_downloads(self, |p| p == (false, id));
        let saving = saving || self.saves_in_store(id);
        let old = self.core.profiles.borrow_mut().remove(&(false, id));
        old.into_iter().flat_map(|rt| rt.into_stores()).for_each(|data| drop(self.core.retire(data, saving)));
    }

    /// Has the profiles that share the store of one at Lockdown go on with their own at once.
    pub(crate) fn part_from_lockdown(&mut self) {
        for id in self.core.part_from_lockdown() {
            self.leave_store(id, false);
            self.fail_transfers((false, id), true);
            self.renew_extensions(id);
        }
    }

    /// Deletes everything in the shown space's profile: spaces, tabs, history, cookies, site data
    /// and site settings. The profile itself, its name and its Shield level stay.
    pub fn delete_profile_data(&mut self) {
        let Some(profile @ (private, id)) = self.model.profile().filter(|_| self.model.confined.is_none()) else { return };
        let core = self.core.clone();
        self.forget_profile(profile);
        let chromium = if private { None } else { crate::web::chromium_data(&core, id) };
        let reset = match core.reset_profile_data(private, id) {
            Ok(reset) => reset,
            Err(e) => return self.hold_warning(format!("Deleting failed ({e})")),
        };
        self.purge_passwords();
        let saving = self.saves_in(profile);
        self.forget_transfers(|p| p == profile);
        if !private {
            self.empty_extensions(id, &reset.own_store, reset.fresh_store.is_none());
            crate::native::FilterLists::remove(&format!("zap.{}", reset.own_store));
        }
        let mut left = chromium.as_ref().is_some_and(|data| !crate::web::forget_chromium(&core, data));
        if crate::native::CHROMIUM
            && reset.fresh_store.is_none()
            && let Some(data) = &chromium
        {
            left |= !self.empty_shared(data.store(), id, saving);
        }
        match core.profiles.borrow_mut().remove(&profile) {
            // The profile moved to a store of its own; the old one goes as a whole.
            old if reset.fresh_store.is_some() => {
                old.into_iter().flat_map(|rt| rt.into_stores()).for_each(|data| drop(core.retire(data, saving)));
                left |= !self.retire(&reset.own_store);
            }
            Some(rt) => {
                // Shared with another profile, or private: emptied in place.
                // At Lockdown it runs in memory, beside what its store kept from before.
                if !private && rt.profile.shield_level == shield::ShieldLevel::Lockdown {
                    crate::native::DataStore::wipe_persistent(&rt.profile.data_store_uuid);
                }
                for held in rt.into_stores() {
                    held.cert_exceptions().set(Vec::new());
                    let keep = std::rc::Rc::new(std::cell::RefCell::new(None));
                    let done = keep.clone();
                    held.remove_all_data(move || drop(done.take()));
                    keep.replace(core.retire(held, saving && !private));
                }
            }
            None if !private && !crate::native::CHROMIUM => {
                let mut shared = core.disk.profile(id).ok();
                if let Some(p) = &mut shared {
                    browser_core::share_store(&core.disk, p);
                    crate::native::DataStore::wipe_persistent(&p.data_store_uuid);
                }
            }
            None => {}
        }
        left |= !self.settle_stores();
        self.save_recent();
        self.show_space(private, reset.space.id);
        self.focus_start();
        if left {
            return self.hold_warning(crate::web::DATA_LEFT);
        }
        self.show_toast("Everything in this profile was deleted");
    }

    /// Writes the profile's data as JSON to Downloads, readable by this user only.
    pub fn export_profile(&mut self) {
        let Some((private, id)) = self.model.profile() else { return };
        if private {
            return self.show_toast("Private data is never saved");
        }
        match self.write_export(id) {
            Ok(path) => self.offer("Profile exported to Downloads", "Show", move |_, _| crate::native::reveal_in_finder(&path)),
            Err(e) => self.hold_warning(format!("Export failed: {e}")),
        }
    }

    fn write_export(&self, id: Id) -> Result<PathBuf, String> {
        use std::io::Write;
        let disk = &self.core.disk;
        let name = disk.profile(id).map_err(|e| e.to_string())?.name;
        let json = disk.export_profile(id).map_err(|e| e.to_string())?;
        let dir = engine::downloads::default_folder().ok_or("no home folder")?;
        let path = engine::downloads::free_path(&dir, &profile_data::export_name(&name), |_| false);
        let mut options = std::fs::OpenOptions::new();
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        options.write(true).create_new(true).open(&path).and_then(|mut f| f.write_all(json.as_bytes())).map_err(|e| e.to_string())?;
        Ok(path)
    }

    /// Shows the Developer profile's space, making the profile on first use.
    pub fn developer_profile(&mut self) {
        if self.model.confined.is_some() {
            return self.show_toast(ONE_SPACE);
        }
        match profiles::open_dev_space(&self.core.disk) {
            Some(space) => self.show_space(false, space.id),
            None => self.show_toast("The Developer profile could not be made"),
        }
    }

    pub fn toggle_space_hidden(&mut self, ix: usize) {
        let Some(hidden) = self.model.spaces.get(ix).map(|s| s.space.hidden) else { return };
        match self.model.set_space_hidden(&self.core, ix, !hidden) {
            Some(Some(next)) => self.switch_space(next),
            Some(None) => self.sync(),
            None => self.show_toast("Keep at least one visible space"),
        }
    }

    // Schedules.

    /// Once a minute: shows the space scheduled for now, unless the user is in the middle of
    /// something, in a private space, or changed space by hand within the last hour.
    pub fn poll_schedule(&mut self) {
        const EVERY: std::time::Duration = std::time::Duration::from_secs(60);
        if self.scheduled.is_none_or(|at| at.elapsed() >= EVERY) {
            self.scheduled = Some(std::time::Instant::now());
            self.follow_schedule();
        }
    }

    fn follow_schedule(&mut self) {
        let busy = self.editor.is_some() || self.command.is_some() || self.address.is_some() || self.menu.is_some() || self.page_fullscreen.is_some();
        if busy || !self.open || self.model.private() || self.model.confined.is_some() {
            return;
        }
        let Ok((weekday, hour)) = self.core.disk.local_time() else { return };
        if let Some(ix) = schedule::due(&self.model.spaces, self.space(), weekday, hour, self.space_switched_at, now()) {
            self.switch_space(ix);
            self.space_switched_at = None;
        }
    }

    // Space files.

    /// Saves the space at `ix`, or every space of the profile, as a file where the user picks. Nothing
    /// leaves this computer unless they pass the file on.
    pub fn share_space(&mut self, ix: Option<usize>, tx: &mut Tx) {
        let Some(space) = self.model.spaces.get(ix.unwrap_or(self.space())) else { return };
        let disk = &self.core.disk;
        let file = match (ix.is_none(), space_share::target(&self.model, disk)) {
            (false, _) => space_share::export(self.core.store(space.private), space).map(|json| (json, space_share::file_name(&space.space.name))),
            (true, Some((profile, name))) => space_share::export_all(disk, &self.model.spaces, profile).map(|json| (json, space_share::file_name_all(&name))),
            (true, None) => Err("Switch to a space of the profile to share its spaces."),
        };
        let (json, name) = match file {
            Ok(file) => file,
            Err(e) => return self.show_toast(e),
        };
        let saved = if ix.is_some() {
            "Space saved. Whoever opens the file in Tarn can add it, and a newer file updates it."
        } else {
            "Spaces saved. Whoever opens the file in Tarn can add them, and a newer file updates them."
        };
        let options =
            FileDialogOptions { title: "Share Space".into(), file_name: Some(name), directory: engine::downloads::default_folder(), ..Default::default() };
        tx.save_file(options, move |s: &mut State, picked, _| {
            let Some(path) = s.picked_file(picked) else { return };
            match std::fs::write(&path, json) {
                Ok(()) => s.offer(saved, "Show", move |_, _| crate::native::reveal_in_finder(&path)),
                Err(_) => s.show_toast("The file could not be saved"),
            }
        });
    }

    pub fn import_space(&mut self, tx: &mut Tx) {
        let filters = vec![("Tarn Space".to_owned(), vec![space_share::EXTENSION.to_owned()])];
        tx.open_file(FileDialogOptions { title: "Import Space".into(), filters, ..Default::default() }, |s: &mut State, picked, tx| {
            if let Some(path) = s.picked_file(picked) {
                s.open_space_file(&path, tx);
            }
        });
    }

    /// Asks before a space file is added to the shown space's profile.
    pub fn open_space_file(&mut self, path: &Path, tx: &mut Tx) {
        if self.model.confined.is_some() {
            return self.show_toast(ONE_SPACE);
        }
        let Some((profile, name)) = space_share::target(&self.model, &self.core.disk) else {
            return self.show_toast("Switch to a space of the profile to add it to");
        };
        match space_share::read_file(path) {
            Ok(shared) => crate::spaces::confirm_import(self, profile, &name, shared, tx),
            Err(e) => self.show_toast(e),
        }
    }

    pub fn add_shared(&mut self, profile: Id, shared: &[space_share::Shared], update: bool) {
        match self.core.import_spaces(profile, shared, update) {
            Ok(ids) => {
                if let Some(&id) = ids.first() {
                    self.show_space(false, id);
                }
            }
            Err(e) => self.show_toast(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::tests::{fresh, new_profile};

    #[test]
    fn the_card_saves_a_colour_schedule_and_icon_and_refuses_a_taken_name() {
        let mut s = fresh();
        let first = s.current().name.clone();
        s.edit_space(Command::NewSpace);
        s.editor.as_mut().unwrap().name = TextEdit::new(&first);
        s.save_space_card();
        assert!(s.editor.is_some(), "a taken name stays open");
        let e = s.editor.as_mut().unwrap();
        e.name = TextEdit::new("Work");
        e.colour = TextEdit::new("#3A7");
        e.typed_colour();
        e.draft.icon = "code".into();
        s.save_space_card();
        assert_eq!((s.spaces.len(), s.current().name.as_str(), s.current().rgb), (2, "Work", Some(0x33aa77)));
        s.edit_space(Command::EditSpace);
        s.editor.as_mut().unwrap().draft.schedule = store::Schedule { days: 0b111_1111, start: 0, end: 0 };
        s.save_space_card();
        s.switch_space(0);
        s.follow_schedule();
        assert_eq!(s.space(), 0, "a change by hand holds for an hour");
        s.space_switched_at = None;
        s.follow_schedule();
        assert_eq!(s.current().name, "Work");
    }

    #[test]
    fn a_shared_space_is_added_and_a_newer_file_updates_it() {
        let mut s = fresh();
        s.new_tab("https://pin.test/");
        s.toggle_pin(s.model.active.unwrap());
        let json = space_share::export(&s.core.disk, s.model.current_space().unwrap()).unwrap();
        let shared = space_share::read(json.as_bytes()).unwrap();
        let profile = s.model.profile().unwrap().1;
        s.add_shared(profile, &shared, false);
        assert_eq!((s.spaces.len(), s.current().pinned.len()), (2, 1));
        s.add_shared(profile, &shared, true);
        assert_eq!(s.spaces.len(), 2);
    }

    #[test]
    fn a_deleted_or_emptied_profiles_saved_logins_go_and_no_others() {
        thread_local!(static PURGED: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) });
        let mut s = fresh();
        s.purge_vaults = |vaults| PURGED.with_borrow_mut(|purged| purged.extend(vaults));
        let vault = |s: &State, id| browser_core::passwords::vault(&s.core.disk, id, true).unwrap();
        s.purge_passwords();
        let home = s.model.profile().unwrap().1;
        let first = vault(&s, home);
        s.delete_profile_data();
        assert_eq!(PURGED.take(), [first.as_str()]);
        browser_core::passwords::purge(&s.core.disk, &[first], |_| true);
        let kept = vault(&s, home);
        new_profile(&mut s, "Work");
        let work = s.model.profile().unwrap().1;
        let second = vault(&s, work);
        s.edit_space(Command::DeleteProfile);
        s.submit_prompt("Work");
        assert_eq!(PURGED.take(), [second]);
        assert_eq!(vault(&s, home), kept);
    }

    #[test]
    fn a_download_that_has_just_begun_is_known_before_its_store_goes() {
        let mut s = fresh();
        let profile = s.model.profile().unwrap();
        let begun = engine::Event::DownloadProgress { id: 1, retry: None, path: "/tmp/a.pdf".into(), done: 1, total: None, paused: false };
        s.engine.download_sink(profile, crate::web::Msg::Download)(begun);
        assert_eq!(s.transfers().count(), 0);
        s.leave_store(profile.1, false);
        assert_eq!(s.transfers().count(), 1);
    }

    #[test]
    fn deleting_everything_empties_the_profile_in_every_window_and_keeps_its_name() {
        let mut s = fresh();
        s.new_tab("https://a.test/");
        s.new_tab("https://b.test/");
        s.close_active();
        let profile = s.model.profile().unwrap();
        s.core.disk.add_history(profile.1, "https://a.test/", "A", now(), true).unwrap();
        s.open_window(crate::state::windows::Start::New, &mut Tx::default());
        s.delete_profile_data();
        assert_eq!((s.spaces.len(), s.current().tabs.len(), s.model.profile()), (1, 0, Some(profile)));
        assert!(s.core.disk.history(profile.1, 10).unwrap().is_empty() && s.model.closed_tabs.newest().is_none());
        let other = s.front.clone();
        s.show(&other);
        s.follow_others();
        assert_eq!(s.current().tabs.len(), 0);
    }

    #[test]
    fn the_first_profile_can_go_too_but_never_the_last() {
        let mut s = fresh();
        let first = s.model.profile().unwrap().1;
        s.edit_space(Command::DeleteProfile);
        assert!(s.prompt.is_none(), "the only profile stays");
        s.developer_profile();
        let dev = s.model.profile().unwrap().1;
        s.developer_profile();
        assert_eq!(s.core.disk.profiles().unwrap().len(), 2, "it is made once");
        s.switch_space(0);
        let name = s.core.disk.profile(first).unwrap().name;
        s.edit_space(Command::DeleteProfile);
        s.submit_prompt(&name);
        assert_eq!((s.core.disk.profiles().unwrap().len(), s.model.profile()), (1, Some((false, dev))));
    }

    // On the Mac a store opens on the main thread only, where no test runs.
    #[cfg(not(target_os = "macos"))]
    #[test]
    fn crossing_lockdown_keeps_an_old_store_only_while_a_download_of_it_runs() {
        for saving in [false, true] {
            let mut s = fresh();
            let profile = s.model.profile().unwrap();
            for level in [shield::ShieldLevel::Lockdown, shield::ShieldLevel::Strict] {
                s.engine.open_profile(&s.core, false, profile.1);
                if saving {
                    let wrap = if crate::native::WEBKIT { crate::web::Msg::Download } else { crate::web::Msg::ChromiumDownload };
                    let progress = engine::Event::DownloadProgress { id: 1, retry: None, path: "/tmp/1.zip".into(), done: 1, total: None, paused: false };
                    s.engine.download_sink(profile, wrap)(progress);
                }
                s.set_shield(level);
                assert_eq!(s.core.retired_stores.take().len(), usize::from(saving), "{level:?}");
            }
        }
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn a_download_outlives_lockdown_with_its_store_and_no_longer_and_ends_where_lockdown_begins() {
        use crate::web::{Msg, settle_downloads};
        let mut s = fresh();
        let profile = s.model.profile().unwrap();
        let progress = |id| engine::Event::DownloadProgress {
            id,
            retry: "https://a.test/1.zip".parse().ok(),
            path: "/tmp/1.zip".into(),
            done: 1,
            total: None,
            paused: false,
        };
        s.set_shield(shield::ShieldLevel::Lockdown);
        let tell = s.engine.download_sink(profile, if crate::native::WEBKIT { Msg::Download } else { Msg::ChromiumDownload });
        tell(progress(1));
        s.set_shield(shield::ShieldLevel::Strict);
        assert_eq!((s.library.transfers.len(), s.core.retired_stores.borrow().len()), (1, 1), "it goes on");
        tell(engine::Event::DownloadCancelled(1));
        settle_downloads(&mut s, |_| true);
        assert_eq!(s.core.retired_stores.borrow().len(), usize::from(crate::native::WEBKIT), "Chromium's store went with it");

        let tell = s.engine.download_sink(profile, Msg::ChromiumDownload);
        tell(progress(2));
        s.toast = None;
        s.set_shield(shield::ShieldLevel::Lockdown);
        assert_eq!(s.toast.take().unwrap().text, "A download was stopped. Start it again from its page.");
        tell(progress(2));
        tell(engine::Event::DownloadCancelled(2));
        settle_downloads(&mut s, |_| true);
        let failed: Vec<_> = s.saved_downloads().into_iter().filter(|d| d.state == "failed").map(|d| d.url).collect();
        assert_eq!((s.library.transfers.len(), failed), (0, vec!["https://a.test/1.zip".to_owned()]));
        assert_eq!((s.saved_downloads().len(), s.toast.is_none()), (2, true), "told and listed once");
    }

    #[test]
    fn a_download_in_a_store_of_its_spaces_own_goes_on_when_the_shared_store_goes() {
        let mut s = fresh();
        let profile = s.model.profile().unwrap();
        for id in [7, 8] {
            let path = format!("/tmp/{id}.zip").into();
            s.download_event(profile, true, engine::Event::DownloadProgress { id, retry: None, path, done: 1, total: None, paused: false });
        }
        s.library.transfers.iter_mut().find(|t| t.id == 8).unwrap().store = Some("0c0c".into());
        s.fail_transfers(profile, true);
        let running = |s: &State| s.library.transfers.iter().map(|t| t.id).collect::<Vec<_>>();
        assert_eq!((running(&s), s.saved_downloads().len()), (vec![8], 1));
        s.fail_transfers(profile, false);
        assert_eq!((running(&s), s.saved_downloads().len()), (vec![], 2));
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn a_download_whose_store_or_profile_goes_is_cancelled_and_listed_as_failed() {
        use shield::ShieldLevel::{Lockdown, Strict};
        type Ends = fn(&mut State, Id, Id);
        let down: Ends = |s, _, _| s.set_shield(Lockdown);
        let again: Ends = |s, _, _| [Strict, Lockdown].into_iter().for_each(|level| s.set_shield(level));
        let owner: Ends = |s, owner, borrower| {
            s.core.disk.set_profile_shield_level(owner, Lockdown).unwrap();
            s.part_from_lockdown();
            assert_ne!(s.core.disk.setting(&browser_core::shared_key(borrower)).unwrap().as_deref(), Some("0b0b"));
        };
        let everything: Ends = |s, _, _| s.delete_profile_data();
        let cases = [
            ("its borrower at Lockdown", false, down, true),
            ("back at Lockdown", true, again, true),
            ("its owner at Lockdown", false, owner, true),
            ("emptied", false, everything, false),
        ];
        for (what, locked, ends, listed) in cases {
            let mut s = fresh();
            let profile = s.model.profile().unwrap();
            let lender = s.core.disk.create_profile("Owner", "0b0b", false).unwrap().id;
            if locked {
                s.set_shield(Lockdown);
            } else {
                s.core.disk.set_setting(&browser_core::shared_key(profile.1), "0b0b").unwrap();
            }
            s.engine.open_profile(&s.core, false, profile.1);
            let tell = s.engine.download_sink(profile, crate::web::Msg::ChromiumDownload);
            let progress = engine::Event::DownloadProgress {
                id: 7,
                retry: "https://a.test/7.zip".parse().ok(),
                path: "/tmp/7.zip".into(),
                done: 1,
                total: None,
                paused: false,
            };
            tell(progress);
            crate::web::settle_downloads(&mut s, |_| true);
            s.toast = None;
            ends(&mut s, lender, profile.1);
            assert_eq!(s.library.stopped.borrow().iter().map(|(id, _)| *id).collect::<Vec<_>>(), [7], "{what}");
            tell(engine::Event::DownloadCancelled(7));
            crate::web::settle_downloads(&mut s, |_| true);
            let rows: Vec<_> = s.saved_downloads().into_iter().map(|d| (d.state, d.url)).collect();
            let expected = if listed { vec![("failed".to_owned(), "https://a.test/7.zip".to_owned())] } else { Vec::new() };
            assert_eq!((rows, s.library.transfers.len()), (expected, 0), "{what}");
            assert_eq!(s.toast.take().is_some_and(|t| t.text.starts_with("A download was stopped.")), listed, "{what}");
            crate::web::poll(&mut s);
            assert!(crate::native::WEBKIT || s.core.retired_stores.borrow().is_empty(), "{what}: its store closes");
        }
    }

    #[test]
    fn a_download_stopped_with_its_store_is_listed_once_whatever_it_reports_late() {
        for heard in [true, false] {
            let mut s = fresh();
            let profile = s.model.profile().unwrap();
            let owner = s.core.disk.create_profile("Owner", "0b0b", false).unwrap().id;
            s.core.disk.set_setting(&browser_core::shared_key(profile.1), "0b0b").unwrap();
            s.engine.open_profile(&s.core, false, profile.1);
            let tell = s.engine.download_sink(profile, crate::web::Msg::ChromiumDownload);
            let progress = |done| engine::Event::DownloadProgress {
                id: 7,
                retry: "https://a.test/7.zip".parse().ok(),
                path: "/tmp/7.zip".into(),
                done,
                total: None,
                paused: false,
            };
            tell(progress(1));
            if heard {
                crate::web::settle_downloads(&mut s, |_| true);
            }
            s.core.disk.set_profile_shield_level(owner, shield::ShieldLevel::Lockdown).unwrap();
            s.part_from_lockdown();
            tell(progress(2));
            tell(engine::Event::DownloadCancelled(7));
            crate::web::settle_downloads(&mut s, |_| true);
            let rows: Vec<_> = s.saved_downloads().into_iter().map(|d| (d.state, d.url)).collect();
            assert_eq!((rows, s.library.transfers.len()), (vec![("failed".to_owned(), "https://a.test/7.zip".to_owned())], 0), "heard before: {heard}");
        }
    }

    #[test]
    fn leaving_lockdown_gives_a_space_a_store_the_engine_can_open() {
        let mut s = fresh();
        let profile = s.model.profile().unwrap();
        s.engine.open_profile(&s.core, false, profile.1);
        s.set_separate(&s.model.current_space().unwrap().clone(), true);
        s.new_tab("https://a.test/");
        let key = s.model.active.unwrap();
        let before = s.space_store(key).unwrap();
        s.set_shield(shield::ShieldLevel::Lockdown);
        s.set_shield(shield::ShieldLevel::Strict);
        let after = s.space_store(key).unwrap();
        assert_eq!(after == before, crate::native::WEBKIT, "Chromium does not open a wiped store again");
        if cfg!(not(target_os = "macos")) {
            assert!(s.core.profiles.borrow()[&profile].data_of(Some(&after)).is_some());
        }
    }

    #[test]
    fn a_space_s_store_that_stays_on_disk_is_named_and_tried_again() {
        let mut s = fresh();
        let share = |s: &mut State| {
            let space = s.model.current_space().unwrap().clone();
            s.set_separate(&space, true);
            let store = s.model.current_space().unwrap().space.data_store_uuid.clone().unwrap();
            s.set_separate(&s.model.current_space().unwrap().clone(), false);
            store
        };
        s.delete_store = |_, done| done(true);
        share(&mut s);
        assert!(profiles::retired_stores(&s.core.disk).is_empty() && s.toast.is_none());
        s.delete_store = |_, done| done(false);
        let kept = share(&mut s);
        assert_eq!(profiles::retired_stores(&s.core.disk), [kept]);
        assert_eq!(s.toast.take().unwrap().text, crate::web::DATA_LEFT);
        s.set_separate(&s.model.current_space().unwrap().clone(), true);
        s.delete_profile_data();
        assert_eq!(s.toast.take().unwrap().text, crate::web::DATA_LEFT, "in place of the word that all is gone");
    }
}
