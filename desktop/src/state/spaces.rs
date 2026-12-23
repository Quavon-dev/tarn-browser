use super::*;
use browser_core::space_card::SpaceDraft;

pub const ICONS: &[&str] = &["house", "briefcase", "globe", "heart", "star", "bookmark"];
pub const COLOURS: &[&str] = &["blue", "purple", "pink", "red", "orange", "yellow", "green", "teal"];

impl State {
    pub fn edit_space(&mut self, c: Command) {
        let Some(space) = self.model.current_space() else { return };
        let mut draft = SpaceDraft::edit(space);
        let value = match c {
            Command::NewProfile => {
                draft = SpaceDraft::new(&self.model.spaces, Some(space), &self.core.disk.profiles().unwrap_or_default());
                draft.pick_profile(None, &self.model.spaces);
                String::new()
            }
            Command::DeleteProfile => {
                let id = space.space.profile_id;
                if space.private || Some(id) == self.chromium_owner || !browser_core::profiles::deletable(&self.core.disk, id) {
                    return self.show_toast("Only secondary saved profiles can be deleted here");
                }
                let Ok(profile) = self.core.disk.profile(id) else { return };
                draft.profile_name = profile.name;
                String::new()
            }
            Command::EditProfile => {
                if space.private {
                    return self.show_toast("Private profiles cannot be edited");
                }
                let Ok(profile) = self.core.disk.profile(space.space.profile_id) else { return };
                draft.profile_color = profile.color;
                profile.name
            }
            Command::DeleteSpace => {
                if space.private || self.model.space_to_delete(&self.core, space.private, space.space.id).is_none() {
                    return self.show_toast("Keep at least one space in this profile");
                }
                String::new()
            }
            _ => draft.name.clone(),
        };
        self.ask(c, None, value);
        self.draft = Some(draft);
    }

    pub fn save_space(&mut self, c: Command, value: &str) -> bool {
        let Some(draft) = self.draft.as_mut() else { return false };
        if c != Command::NewProfile
            && !self
                .model
                .current_space()
                .is_some_and(|s| s.private == draft.private && Some(s.space.id) == draft.editing && Some(s.space.profile_id) == draft.profile)
        {
            return false;
        }
        let disk = &self.core.disk;
        match c {
            Command::DeleteProfile => {
                let Some(id) = draft.profile else { return false };
                if value != draft.profile_name || Some(id) == self.chromium_owner || !disk.profile(id).is_ok_and(|p| p.name == value) {
                    return false;
                }
                return self.delete_secondary(id);
            }
            Command::DeleteSpace => {
                if value != draft.name {
                    return false;
                }
                let Some((keys, next)) = self.model.delete_space(&self.core, false, draft.editing.unwrap()) else { return false };
                for k in keys {
                    self.drop_page(k);
                    self.model.lifecycle.remove(k);
                    self.live.remove(&k);
                }
                self.save_recent();
                self.switch_space(next.unwrap_or(0));
            }
            Command::EditProfile => {
                let Some(id) = draft.profile else { return false };
                let Some(name) = browser_core::profiles::profile_name(disk, value, Some(id)) else { return false };
                if disk.set_profile(id, &name, &draft.profile_color).is_err() {
                    return false;
                }
                if let Some(rt) = self.core.profiles.borrow_mut().get_mut(&(false, id)) {
                    rt.profile.name = name;
                    rt.profile.color = draft.profile_color.clone();
                }
            }
            Command::EditSpace | Command::NewProfile => {
                if c == Command::NewProfile {
                    draft.name_profile(value.to_owned());
                }
                draft.name = value.to_owned();
                let Ok(id) = draft.save(disk, self.core.store(draft.private), &self.model.spaces, &disk.profiles().unwrap_or_default()) else { return false };
                self.model.reload_spaces(&self.core);
                if let Some(ix) = self.model.spaces.iter().position(|s| s.private == draft.private && s.space.id == id) {
                    self.switch_space(ix);
                }
            }
            _ => return false,
        }
        self.sync();
        true
    }

    pub(super) fn remove_store(&self, uuid: String) {
        let core = self.core.clone();
        engine::DataStore::delete_persistent(&uuid.clone(), move |gone| {
            if gone {
                browser_core::profiles::set_retired(&core.disk, &uuid, false);
            }
        });
    }

    fn delete_secondary(&mut self, id: Id) -> bool {
        let profile = (false, id);
        let keys: Vec<_> = self.live.keys().chain(self.pages.keys()).copied().filter(|k| self.profile_of(*k) == Some(profile)).collect();
        let Some(deleted) = browser_core::profiles::delete(&self.core.disk, id) else { return false };
        for key in keys {
            self.drop_page(key);
            self.live.remove(&key);
            self.model.lifecycle.remove(key);
        }
        self.core.profiles.borrow_mut().remove(&profile);
        self.core.wiped_at.borrow_mut().remove(&profile);
        self.icons.retain(|(p, _), _| *p != profile);
        self.icons_loaded.retain(|p| *p != profile);
        self.history.take();
        self.model.reload_spaces(&self.core);
        self.model.closed_tabs.retain(&self.model.spaces);
        self.save_recent();
        engine::DataStore::wipe_extensions(&deleted.own_store);
        if !deleted.still_used {
            engine::DataStore::wipe_persistent(&deleted.store);
            browser_core::profiles::set_retired(&self.core.disk, &deleted.store, true);
            self.remove_store(deleted.store);
        }
        self.switch_space(0);
        true
    }

    pub fn toggle_space_hidden(&mut self) {
        let ix = self.space();
        let hidden = self.model.spaces[ix].space.hidden;
        match self.model.set_space_hidden(&self.core, ix, !hidden) {
            Some(Some(next)) => self.switch_space(next),
            Some(None) => self.sync(),
            None => self.show_toast("Keep at least one visible space"),
        }
    }
}
