//! Spaces and profiles: making, editing and deleting them, their schedules and space
//! files. The core decides what may be saved and what goes with a profile.

use std::path::{Path, PathBuf};

use browser_core::space_card::{SpaceDraft, custom_color};
use browser_core::{profile_data, profiles, schedule, space_share};
use rune::{FileDialogOptions, Tx};

use super::*;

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

    /// Saves the card and closes it; it stays open while it cannot be saved.
    pub fn save_space_card(&mut self) {
        if !self.space_card_ready() {
            return;
        }
        let Some(e) = self.editor.take() else { return };
        self.leave_card(super::Overlay::Space);
        let core = self.core.clone();
        if e.edits_profile() {
            let Some((id, name)) = e.draft.profile.and_then(|id| Some((id, profiles::profile_name(&core.disk, &e.profile.text, Some(id))?))) else { return };
            if core.disk.set_profile(id, &name, &e.draft.profile_color).is_err() {
                return self.hold_warning("The profile could not be saved");
            }
            if let Some(rt) = core.profiles.borrow_mut().get_mut(&(false, id)) {
                (rt.profile.name, rt.profile.color) = (name, e.draft.profile_color);
            }
            return self.sync();
        }
        let draft = e.draft();
        match draft.save(&core.disk, core.store(draft.private), &self.model.spaces, &core.disk.profiles().unwrap_or_default()) {
            Ok(_) if draft.editing.is_some() => {
                self.model.reload_spaces(&self.core);
                self.relist();
            }
            Ok(id) => self.show_space(draft.private, id),
            Err(_) => self.hold_warning("The space could not be saved"),
        }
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
                true
            }
            _ => false,
        }
    }

    pub(super) fn remove_store(&self, uuid: String) {
        let core = self.core.clone();
        crate::native::DataStore::delete_persistent(&uuid.clone(), move |gone| {
            if gone {
                profiles::set_retired(&core.disk, &uuid, false);
            }
        });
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
    fn delete_profile(&mut self, id: Id) -> bool {
        let core = self.core.clone();
        if !profiles::deletable(&core.disk, id) {
            return false;
        }
        self.forget_profile((false, id));
        let chromium = crate::web::chromium_data(&core, id);
        let Some(deleted) = profiles::delete(&core.disk, id) else { return false };
        self.forget_transfers(|p| p == (false, id));
        self.each_window(|s| s.forget_chat(id));
        core.profiles.borrow_mut().remove(&(false, id));
        core.wiped_at.borrow_mut().remove(&(false, id));
        core.snippets_changed();
        core.quick_links_changed();
        self.model.reload_spaces(&core);
        self.save_recent();
        crate::native::DataStore::wipe_extensions(&deleted.own_store);
        crate::native::FilterLists::remove(&format!("zap.{}", deleted.own_store));
        let left = chromium.as_ref().is_some_and(|data| !crate::web::forget_chromium(&core, data));
        if !deleted.still_used {
            self.retire(&deleted.store);
        }
        self.switch_space(0);
        self.sync();
        if left {
            self.hold_warning(crate::web::DATA_LEFT);
        }
        true
    }

    /// Empties a website data store and deletes it, now or at the next launch.
    fn retire(&self, store: &str) {
        crate::native::DataStore::wipe_persistent(store);
        profiles::set_retired(&self.core.disk, store, true);
        self.remove_store(store.to_owned());
    }

    /// Deletes a store profiles share, in Chromium, and moves them to an empty one together.
    fn empty_shared(&mut self, store: &str) {
        for id in self.core.renew_store(store) {
            self.drop_pages_of((false, id));
            self.core.profiles.borrow_mut().remove(&(false, id));
        }
        self.retire(store);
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
        self.forget_transfers(|p| p == profile);
        if !private {
            self.empty_extensions(id, &reset.own_store, reset.fresh_store.is_none());
            crate::native::FilterLists::remove(&format!("zap.{}", reset.own_store));
        }
        let left = chromium.as_ref().is_some_and(|data| !crate::web::forget_chromium(&core, data));
        if !cfg!(target_os = "macos")
            && reset.fresh_store.is_none()
            && let Some(data) = &chromium
        {
            self.empty_shared(data.store());
        }
        match core.profiles.borrow_mut().remove(&profile) {
            // The profile moved to a store of its own; the old one goes as a whole.
            _ if reset.fresh_store.is_some() => self.retire(&reset.own_store),
            Some(rt) => {
                // Shared with another profile, or private: emptied in place.
                rt.data.cert_exceptions().set(Vec::new());
                // At Lockdown it runs in memory, beside what its store kept from before.
                if !private && rt.profile.shield_level == shield::ShieldLevel::Lockdown {
                    crate::native::DataStore::wipe_persistent(&rt.profile.data_store_uuid);
                }
                let held = rt.data;
                let keep = std::rc::Rc::new(std::cell::RefCell::new(None));
                let done = keep.clone();
                held.remove_all_data(move || drop(done.take()));
                keep.replace(Some(held));
            }
            None if !private && cfg!(target_os = "macos") => {
                let mut shared = core.disk.profile(id).ok();
                if let Some(p) = &mut shared {
                    browser_core::share_store(&core.disk, p);
                    crate::native::DataStore::wipe_persistent(&p.data_store_uuid);
                }
            }
            None => {}
        }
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
            let Ok(Some(path)) = picked else { return };
            match std::fs::write(&path, json) {
                Ok(()) => s.offer(saved, "Show", move |_, _| crate::native::reveal_in_finder(&path)),
                Err(_) => s.show_toast("The file could not be saved"),
            }
        });
    }

    pub fn import_space(&mut self, tx: &mut Tx) {
        let filters = vec![("Tarn Space".to_owned(), vec![space_share::EXTENSION.to_owned()])];
        tx.open_file(FileDialogOptions { title: "Import Space".into(), filters, ..Default::default() }, |s: &mut State, picked, tx| {
            if let Ok(Some(path)) = picked {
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
    use crate::state::tests::fresh;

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
}
