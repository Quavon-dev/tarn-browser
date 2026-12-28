// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use shield::ShieldLevel;
use store::{Id, Profile, Space, Store};

use crate::{Core, WebsiteData, now, shared_key};

pub fn store_is_shared(disk: &Store, id: Id, own_store: &str) -> bool {
    disk.setting(&shared_key(id)).ok().flatten().is_some_and(|u| !u.is_empty()) || !borrowers(disk, id, own_store).is_empty()
}

/// The store a profile lends in place of its own (`Core::renew_store_beside`).
pub(crate) fn lent_key(id: Id) -> String {
    format!("lent_store.{id}")
}

fn lent(disk: &Store, id: Id) -> Option<String> {
    disk.setting(&lent_key(id)).ok().flatten()
}

/// Whether `store` is the profile's to lend: its own, or the one it has lent since that was renewed.
pub fn lends(disk: &Store, profile: &Profile, store: &str) -> bool {
    profile.data_store_uuid == store || lent(disk, profile.id).as_deref() == Some(store)
}

/// The other profiles that keep their website data in a store of the profile `id`: `own_store` or the one it lends.
pub fn borrowers(disk: &Store, id: Id, own_store: &str) -> Vec<Profile> {
    let lent = lent(disk, id);
    let borrows = |p: &Profile| {
        let used = disk.setting(&shared_key(p.id)).ok().flatten();
        p.id != id && used.is_some_and(|used| used == own_store || lent.as_ref() == Some(&used))
    };
    disk.profiles().unwrap_or_default().into_iter().filter(borrows).collect()
}

pub fn export_name(profile_name: &str) -> String {
    engine::downloads::sanitize_filename(&format!("Tarn export {profile_name}.json"))
}

/// Whether another profile than `id` owns `store` or keeps its website data there, which one at
/// Lockdown does not. Yes where that cannot be read, as a store nobody holds is emptied.
pub fn store_is_held(disk: &Store, id: Id, store: &str) -> bool {
    let borrows = |p: &Profile| p.shield_level != ShieldLevel::Lockdown && disk.setting(&shared_key(p.id)).map_or(true, |used| used.as_deref() == Some(store));
    disk.profiles().map_or(true, |all| all.iter().any(|p| p.id != id && (lends(disk, p, store) || borrows(p))))
}

#[derive(Debug)]
pub struct Reset {
    pub space: Space,
    pub own_store: String,
    pub fresh_store: Option<String>,
}

impl<D: WebsiteData> Core<D> {
    pub fn reset_profile_data(&self, private: bool, profile_id: Id) -> Result<Reset, store::Error> {
        let store = self.store(private);
        let space = store.reset_profile(profile_id, if private { "Private" } else { "Home" })?;
        if !private {
            crate::sync::forget_profile(store, profile_id);
        }
        self.wiped_at.borrow_mut().insert((private, profile_id), now());
        self.snippets_changed();
        self.quick_links_changed();
        let own_store = store.profile(profile_id).map(|p| p.data_store_uuid).unwrap_or_default();
        let fresh_store = (!private && !store_is_shared(&self.disk, profile_id, &own_store))
            .then(|| uuid::Uuid::new_v4().to_string())
            .filter(|fresh| self.disk.set_profile_store(profile_id, fresh).is_ok());
        Ok(Reset { space, own_store, fresh_store })
    }

    /// Keeps the store of a deleted or emptied profile while it still saves downloads, which go on, so that
    /// quitting reaches them. Gives any other back.
    pub fn retire(&self, data: D, saving: bool) -> Option<D> {
        if !saving {
            return Some(data);
        }
        self.retired_stores.borrow_mut().push(data);
        None
    }

    /// Moves every profile that uses `store` to one empty store, for an engine that cannot reuse a
    /// store wiped in the same run. Returns the profiles moved.
    pub fn renew_store(&self, store: &str) -> Vec<Id> {
        let fresh = uuid::Uuid::new_v4().to_string();
        let mut moved = Vec::new();
        for mut profile in self.disk.profiles().unwrap_or_default() {
            let own = profile.data_store_uuid.clone();
            crate::share_store(&self.disk, &mut profile);
            if own == store {
                self.disk.set_profile_store(profile.id, &fresh).ok();
            }
            if profile.data_store_uuid != store {
                continue;
            }
            if self.disk.setting(&shared_key(profile.id)).ok().flatten().is_some_and(|shared| shared == store) {
                self.disk.set_setting(&shared_key(profile.id), &fresh).ok();
            }
            moved.push(profile.id);
        }
        moved
    }

    /// As `renew_store`, but the profile that lends `store` keeps the name of its own, which WebKit also
    /// knows its extensions' data by: it uses the empty store like the others and lends them that.
    pub fn renew_store_beside(&self, store: &str) -> Vec<Id> {
        let lender = self.disk.profiles().unwrap_or_default().into_iter().find(|p| lends(&self.disk, p, store));
        let renewed = self.disk.batch(|disk| {
            let moved = self.renew_store(store);
            if let (Some(lender), Some(&first)) = (&lender, moved.first()) {
                let mut user = disk.profile(first)?;
                crate::share_store(disk, &mut user);
                let fresh = user.data_store_uuid;
                disk.set_setting(&lent_key(lender.id), &fresh)?;
                if moved.contains(&lender.id) {
                    disk.set_setting(&shared_key(lender.id), &fresh)?;
                }
                disk.set_profile_store(lender.id, &lender.data_store_uuid)?;
            }
            Ok(moved)
        });
        renewed.unwrap_or_else(|_| self.renew_store(store))
    }

    /// Has the profiles that share the store of one at Lockdown, which is emptied whenever that one
    /// opens, go on with their own. Returns them; shells open them again before the store is emptied.
    pub fn part_from_lockdown(&self) -> Vec<Id> {
        let locked = self.disk.profiles().unwrap_or_default().into_iter().filter(|p| p.shield_level == ShieldLevel::Lockdown);
        let shared = locked.flat_map(|p| borrowers(&self.disk, p.id, &p.data_store_uuid));
        shared.filter(|p| self.disk.set_setting(&shared_key(p.id), "").is_ok()).map(|p| p.id).collect()
    }

    /// As `renew_store`, for each store a space of the profile keeps for itself. Shells read their
    /// spaces again; `take_retired_stores` then has the old ones.
    pub fn renew_space_stores(&self, profile_id: Id) {
        for store in self.disk.space_stores(profile_id).unwrap_or_default() {
            self.disk.renew_space_store(&store, &uuid::Uuid::new_v4().to_string()).ok();
        }
    }

    pub fn set_site_override(&self, private: bool, profile_id: Id, host: &str, level: Option<ShieldLevel>) -> Result<(), store::Error> {
        self.store(private).set_site_override(profile_id, host, level)?;
        if let Some(rt) = self.profiles.borrow().get(&(private, profile_id)) {
            let mut overrides = rt.overrides.borrow_mut();
            match level {
                Some(level) => overrides.insert(host.to_owned(), level),
                None => overrides.remove(host),
            };
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TestCore;

    #[test]
    fn a_reset_keeps_the_profile_and_moves_an_unshared_store() {
        let dir = tempfile::tempdir().unwrap();
        let core = TestCore::open(dir.path(), false);
        let p = core.disk.profiles().unwrap().remove(0);
        core.disk.add_history(p.id, "https://a.test/", "A", now(), false).unwrap();
        core.disk.set_site_zoom(p.id, "a.test", Some(1.5)).unwrap();
        core.disk.set_setting("sync_profile", &p.id.to_string()).unwrap();
        core.disk.set_setting("sync_folder", "folder").unwrap();
        let reset = core.reset_profile_data(false, p.id).unwrap();
        assert!(crate::sync::config(&core.disk).is_none(), "a reset turns sync off");
        assert_eq!(reset.own_store, p.data_store_uuid);
        let fresh = reset.fresh_store.unwrap();
        assert_ne!(fresh, p.data_store_uuid);
        assert_eq!(core.disk.profile(p.id).unwrap().data_store_uuid, fresh);
        assert!(core.disk.history(p.id, 10).unwrap().is_empty());
        assert!(core.disk.site_zooms(p.id).unwrap().is_empty());
        assert_eq!(core.disk.spaces(p.id).unwrap().iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Home"]);
        assert!(core.wiped_at.borrow().contains_key(&(false, p.id)));
    }

    #[test]
    fn a_shared_or_private_store_stays() {
        let dir = tempfile::tempdir().unwrap();
        let core = TestCore::open(dir.path(), false);
        let a = core.disk.profiles().unwrap().remove(0);
        let b = core.disk.create_profile("B", "uuid-b", false).unwrap();
        core.disk.set_setting(&shared_key(b.id), &a.data_store_uuid).unwrap();
        assert!(store_is_shared(&core.disk, a.id, &a.data_store_uuid) && store_is_shared(&core.disk, b.id, "uuid-b"));
        assert!(core.reset_profile_data(false, a.id).unwrap().fresh_store.is_none(), "another profile borrows it");
        assert!(core.reset_profile_data(false, b.id).unwrap().fresh_store.is_none(), "it borrows another's");
        let private = core.store(true).create_profile("P", "uuid-p", true).unwrap();
        let reset = core.reset_profile_data(true, private.id).unwrap();
        assert!(reset.fresh_store.is_none());
        assert_eq!(reset.space.name, "Private");
    }

    #[test]
    fn a_store_that_still_saves_is_kept_when_its_profile_goes_first() {
        for saving in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let core = TestCore::open(dir.path(), false);
            let id = core.disk.profiles().unwrap()[0].id;
            core.open_profile(false, id, || std::rc::Rc::new(|_| {})).unwrap();
            let data = core.profiles.borrow_mut().remove(&(false, id)).unwrap().data;
            assert_eq!(core.retire(data, saving).is_none(), saving);
            assert_eq!(core.retired_stores.borrow().len(), usize::from(saving));
        }
    }

    #[test]
    fn a_shared_store_that_still_saves_is_kept_when_it_is_renewed_first() {
        let dir = tempfile::tempdir().unwrap();
        let core = TestCore::open(dir.path(), false);
        let a = core.disk.profiles().unwrap().remove(0);
        let b = core.disk.create_profile("B", "uuid-b", false).unwrap();
        core.disk.set_setting(&shared_key(b.id), &a.data_store_uuid).unwrap();
        for id in [a.id, b.id] {
            core.open_profile(false, id, || std::rc::Rc::new(|_| {})).unwrap();
        }
        for id in core.renew_store(&a.data_store_uuid) {
            let data = core.profiles.borrow_mut().remove(&(false, id)).unwrap().data;
            drop(core.retire(data, id == b.id));
        }
        assert!(core.profiles.borrow().is_empty());
        let kept: Vec<_> = core.retired_stores.borrow().iter().map(|d| d.persistent.clone()).collect();
        assert_eq!(kept, [Some(a.data_store_uuid)], "only the one that saves, under the store it opened with");
    }

    #[test]
    fn a_profile_that_shared_a_store_keeps_its_data_once_the_other_is_at_lockdown() {
        let dir = tempfile::tempdir().unwrap();
        let core = TestCore::open(dir.path(), false);
        let a = core.disk.profiles().unwrap().remove(0);
        let b = core.disk.create_profile("B", "uuid-parted", false).unwrap();
        let c = core.disk.create_profile("C", "uuid-c", false).unwrap();
        core.disk.set_setting(&shared_key(b.id), &a.data_store_uuid).unwrap();
        assert!(core.part_from_lockdown().is_empty(), "nobody is at Lockdown");
        core.disk.set_setting(&shared_key(a.id), &c.data_store_uuid).unwrap();
        core.disk.set_profile_shield_level(a.id, ShieldLevel::Lockdown).unwrap();
        let parted = core.part_from_lockdown();
        let open = |id| core.open_profile(false, id, || std::rc::Rc::new(|_| {})).unwrap();
        open(b.id);
        let used = core.profiles.borrow()[&(false, b.id)].data.persistent.clone().unwrap();
        for _ in 0..2 {
            open(a.id);
            assert!(core.profiles.borrow_mut().remove(&(false, a.id)).unwrap().data.persistent.is_none());
        }
        let wiped = crate::data::fake::WIPED.with(|w| w.borrow().clone());
        assert!(wiped.contains(&a.data_store_uuid), "nothing of the profile at Lockdown stays");
        assert!(!wiped.contains(&used), "the other one's data is not emptied under it");
        assert_eq!((parted, used.as_str()), (vec![b.id], "uuid-parted"));
        assert_eq!(core.disk.setting(&shared_key(a.id)).unwrap().as_deref(), Some("uuid-c"), "what it shares of a third stays there");
        assert!(core.part_from_lockdown().is_empty());
    }

    #[test]
    fn a_renewed_store_stays_shared_by_the_profiles_that_used_it() {
        let dir = tempfile::tempdir().unwrap();
        let core = TestCore::open(dir.path(), false);
        let a = core.disk.profiles().unwrap().remove(0);
        let b = core.disk.create_profile("B", "uuid-b", false).unwrap();
        let c = core.disk.create_profile("C", "uuid-c", false).unwrap();
        core.disk.set_setting(&shared_key(b.id), &a.data_store_uuid).unwrap();
        let used = |id| {
            let mut profile = core.disk.profile(id).unwrap();
            crate::share_store(&core.disk, &mut profile);
            profile.data_store_uuid
        };
        assert_eq!(core.renew_store(&a.data_store_uuid), [a.id, b.id]);
        assert_ne!(used(a.id), a.data_store_uuid);
        assert_eq!(used(a.id), used(b.id));
        assert_eq!(used(c.id), "uuid-c");
        assert_eq!(core.disk.profile(b.id).unwrap().data_store_uuid, "uuid-b");
    }

    #[test]
    fn a_store_renewed_beside_its_owner_leaves_the_owners_extensions_their_data() {
        for owner_uses_it in [true, false] {
            let dir = tempfile::tempdir().unwrap();
            let core = TestCore::open(dir.path(), false);
            let a = core.disk.profiles().unwrap().remove(0);
            let b = core.disk.create_profile("B", "uuid-b", false).unwrap();
            core.disk.set_setting(&shared_key(b.id), &a.data_store_uuid).unwrap();
            if !owner_uses_it {
                core.disk.set_setting(&shared_key(a.id), "uuid-c").unwrap();
            }
            let used = |id| {
                let mut profile = core.disk.profile(id).unwrap();
                crate::share_store(&core.disk, &mut profile);
                profile.data_store_uuid
            };
            assert_eq!(core.renew_store_beside(&a.data_store_uuid).contains(&a.id), owner_uses_it);
            assert_eq!(core.disk.profile(a.id).unwrap().data_store_uuid, a.data_store_uuid);
            assert_ne!(used(b.id), a.data_store_uuid);
            assert_eq!(used(a.id), if owner_uses_it { used(b.id) } else { "uuid-c".into() });
            let first = used(b.id);
            assert_eq!(core.renew_store_beside(&first).contains(&a.id), owner_uses_it, "and again with a store nobody owns");
            assert!(used(b.id) != first && core.disk.profile(a.id).unwrap().data_store_uuid == a.data_store_uuid);
        }
    }

    #[test]
    fn a_profile_still_lends_the_store_renewed_beside_its_own() {
        for times in [1, 2] {
            let dir = tempfile::tempdir().unwrap();
            let core = TestCore::open(dir.path(), false);
            let a = core.disk.profiles().unwrap().remove(0);
            let b = core.disk.create_profile("B", "uuid-lent-b", false).unwrap();
            core.disk.set_setting(&shared_key(b.id), &a.data_store_uuid).unwrap();
            let used = |id| core.disk.setting(&shared_key(id)).unwrap().unwrap_or_default();
            core.renew_store_beside(&a.data_store_uuid);
            if times == 2 {
                core.renew_store_beside(&used(b.id));
            }
            let lent = used(a.id);
            assert_eq!(borrowers(&core.disk, a.id, &a.data_store_uuid).iter().map(|p| p.id).collect::<Vec<_>>(), [b.id]);
            assert!(crate::profiles::lockdown_wipe(&core.disk, a.id).contains("B"), "the question names who loses it too");
            core.disk.set_profile_shield_level(a.id, ShieldLevel::Lockdown).unwrap();
            assert_eq!(core.part_from_lockdown(), [b.id]);
            for id in [a.id, b.id] {
                core.open_profile(false, id, || std::rc::Rc::new(|_| {})).unwrap();
            }
            assert!(crate::data::fake::WIPED.with(|w| w.borrow().contains(&lent)), "Lockdown empties what it lent");
            assert_eq!(core.profiles.borrow()[&(false, b.id)].data.persistent.as_deref(), Some("uuid-lent-b"));
            let share = crate::profiles::NewProfile { name: "C", color: "", level: ShieldLevel::Standard, engine: "", share: Some(a.id), space: ["C", "", ""] };
            let (c, _) = crate::profiles::create(&core.disk, &share, "uuid-lent-c").unwrap();
            assert_eq!(used(c), "", "a profile at Lockdown has no data to share");
            assert!(crate::profiles::delete(&core.disk, a.id).is_some_and(|gone| gone.store == lent && !gone.still_used));
            assert_eq!(core.disk.setting(&lent_key(a.id)).unwrap(), None);
        }
    }

    #[test]
    fn renewed_space_stores_stay_shared_by_their_spaces_and_the_old_ones_are_retired() {
        let dir = tempfile::tempdir().unwrap();
        let core = TestCore::open(dir.path(), false);
        let p = core.disk.profiles().unwrap().remove(0);
        let other = core.disk.create_profile("B", "uuid-b", false).unwrap();
        let [home, a, b] = ["H", "A", "B"].map(|name| core.disk.create_space(p.id, name, "").unwrap().id);
        let elsewhere = core.disk.create_space(other.id, "E", "").unwrap().id;
        for (space, store) in [(a, "sa"), (b, "sb"), (elsewhere, "se")] {
            core.disk.set_space_store(space, store).unwrap();
        }
        let torn = core.disk.create_temporary_space(p.id, "T", Some("sa")).unwrap().id;
        core.renew_space_stores(p.id);
        let store = |profile, id| core.disk.spaces(profile).unwrap().into_iter().find(|s| s.id == id).unwrap().data_store_uuid;
        let (fresh_a, fresh_b) = (store(p.id, a).unwrap(), store(p.id, b).unwrap());
        assert!(fresh_a != fresh_b && ![&fresh_a, &fresh_b].iter().any(|s| ["sa", "sb"].contains(&s.as_str())));
        assert_eq!(core.disk.temporary_space(torn).unwrap().data_store_uuid, Some(fresh_a), "with the window torn off it");
        assert_eq!((store(p.id, home), store(other.id, elsewhere).as_deref()), (None, Some("se")));
        let mut retired: Vec<_> = core.take_retired_stores().into_iter().map(|r| r.uuid).collect();
        retired.sort();
        assert_eq!(retired, ["sa", "sb"]);
        assert_eq!(core.disk.profile(p.id).unwrap().data_store_uuid, p.data_store_uuid, "the profile's own is another matter");
    }

    #[test]
    fn a_site_override_reaches_the_store_and_an_open_profile() {
        let dir = tempfile::tempdir().unwrap();
        let core = TestCore::open(dir.path(), false);
        let p = core.disk.profiles().unwrap().remove(0);
        core.open_profile(false, p.id, || std::rc::Rc::new(|_| {})).unwrap();
        core.set_site_override(false, p.id, "a.test", Some(ShieldLevel::Strict)).unwrap();
        assert!(core.has_override(false, p.id, "a.test"));
        assert_eq!(core.disk.site_overrides(p.id).unwrap(), [("a.test".to_owned(), ShieldLevel::Strict)]);
        core.set_site_override(false, p.id, "a.test", None).unwrap();
        assert!(!core.has_override(false, p.id, "a.test") && core.disk.site_overrides(p.id).unwrap().is_empty());
    }

    #[test]
    fn export_names_are_safe_file_names() {
        assert_eq!(export_name("Work"), "Tarn export Work.json");
        assert!(!export_name("../x/y").contains('/'));
    }
}
