// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The app switch is global. The vault identifier is private to the saved profile,
//! even if two profiles share cookies. No accounts or passwords go into Store.
use shield::ShieldLevel;
use store::{Id, Store};
use uuid::Uuid;

use crate::{Core, WebsiteData};

pub const AUTOFILL: crate::prefs::Switch = crate::prefs::Switch { key: "local_password_autofill", default: false };
pub const NOTE: &str = "Suggest saved logins in WebKit. Tarn asks for Touch ID or your Mac password before it fills one. Stored in this Mac’s Keychain.";

/// What decides whether a tab may offer saved logins at all.
pub struct Tab {
    pub enabled: bool,
    pub private: bool,
    /// An agent's own window or profile, or a tab of the user's it controls.
    pub agent: bool,
    /// The level of the page shown; `None` for the tab's view, which checks each page itself.
    pub level: Option<ShieldLevel>,
}

impl Tab {
    pub fn offers_logins(&self) -> bool {
        self.enabled && !self.private && !self.agent && self.level != Some(ShieldLevel::Lockdown)
    }
}

pub fn vault(store: &Store, id: Id, create: bool) -> Option<String> {
    let profile = store.profile(id).ok()?;
    if profile.is_private || profile.is_dev {
        return None;
    }
    // Never adopt an experimental local_vault.<rowid> setting. A recycled
    // SQLite rowid cannot establish ownership of an older Keychain service.
    let token = match store.password_vault(id).ok()? {
        Some(token) => token,
        None if create => {
            store.bind_password_vault(id, &Uuid::new_v4().to_string()).ok()?;
            store.password_vault(id).ok()??
        }
        None => return None,
    };
    canonical(&token).then_some(token)
}

/// The numbers the picker is drawn with: fill, text, quiet text, accent and highlight in sRGB, each laid
/// over the fill, then the corner radius and the two text sizes.
pub fn picker_look(colours: [[f32; 4]; 5], sizes: [f32; 3]) -> [f32; 18] {
    let mut look = [0.; 18];
    for (slot, [r, g, b, a]) in look.as_chunks_mut::<3>().0.iter_mut().zip(colours) {
        let over = |ix: usize, c: f32| c * a + colours[0][ix] * (1. - a);
        *slot = [over(0, r), over(1, g), over(2, b)];
    }
    look[15..].copy_from_slice(&sizes);
    look
}

impl<D: WebsiteData> Core<D> {
    /// What Settings offers for a profile's saved logins: nothing, or their list and whether an import too.
    pub fn manages_logins(&self, private: bool, id: Id) -> Option<bool> {
        self.disk.profile(id).ok().filter(|p| !private && !p.is_private && !p.is_dev)?;
        let on = AUTOFILL.on(&self.disk);
        (on || vault(&self.disk, id, false).is_some()).then(|| on && self.import_target(false, id).is_ok())
    }

    /// The vault Settings opens to list its logins, or to import into while it takes new ones.
    pub fn managed_vault(&self, id: Id, import: bool) -> Option<String> {
        vault(&self.disk, id, AUTOFILL.on(&self.disk)).filter(|vault| !import || self.takes_logins(vault))
    }

    /// Whether logins may be written into `vault` from Settings now. An import asks before each one.
    pub fn takes_logins(&self, vault: &str) -> bool {
        AUTOFILL.on(&self.disk) && self.imports_logins(vault)
    }

    /// Whether logins may be imported into `vault`, by the rule of every import (`import_target`).
    pub fn imports_logins(&self, vault: &str) -> bool {
        let owns = |id| self.disk.password_vault(id).is_ok_and(|token| token.as_deref() == Some(vault));
        self.disk.profiles().unwrap_or_default().iter().any(|p| owns(p.id) && self.import_target(false, p.id).is_ok())
    }
}

fn canonical(token: &str) -> bool {
    Uuid::parse_str(token).is_ok_and(|uuid| uuid.to_string() == token)
}

pub fn retired(store: &Store) -> Vec<String> {
    store.retired_password_vaults().unwrap_or_default().into_iter().filter(|token| canonical(token)).collect()
}

/// Drops the retry record of each vault `delete` removed; the others are tried again at the next launch.
pub fn purge(store: &Store, vaults: &[String], delete: impl Fn(&str) -> bool) {
    for vault in vaults.iter().filter(|vault| delete(vault)) {
        store.forget_retired_password_vault(vault).ok();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tab_offers_logins_only_when_on_below_lockdown_and_neither_private_nor_an_agents() {
        for enabled in [false, true] {
            for private in [false, true] {
                for agent in [false, true] {
                    for level in [None, Some(ShieldLevel::Standard), Some(ShieldLevel::Strict), Some(ShieldLevel::Lockdown)] {
                        let expected = (enabled, private, agent) == (true, false, false) && level != Some(ShieldLevel::Lockdown);
                        assert_eq!(Tab { enabled, private, agent, level }.offers_logins(), expected);
                    }
                }
            }
        }
    }

    #[test]
    fn separate_vaults_even_when_the_website_store_is_shared() {
        let s = Store::open_in_memory().unwrap();
        let a = s.create_profile("A", "shared", false).unwrap().id;
        let b = s.create_profile("B", "separate", false).unwrap().id;
        s.set_setting(&crate::shared_key(b), "shared").unwrap();
        let mut effective = s.profile(b).unwrap();
        crate::share_store(&s, &mut effective);
        assert_eq!(s.profile(a).unwrap().data_store_uuid, effective.data_store_uuid);
        let dev = crate::profiles::dev_space(&s, "dev").unwrap().profile_id;
        assert!(vault(&s, dev, true).is_none());
        let p = s.create_profile("P", "private", true).unwrap().id;
        assert!(vault(&s, p, true).is_none());
        assert!(vault(&s, a, false).is_none());
        let first = vault(&s, a, true).unwrap();
        assert_eq!(vault(&s, a, false).as_deref(), Some(first.as_str()));
        assert_ne!(first, vault(&s, b, true).unwrap());
        s.reset_profile(a, "Home").unwrap();
        assert!(vault(&s, a, false).is_none());
        let next = vault(&s, a, true).unwrap();
        assert_ne!(first, next);
        assert_eq!(retired(&s), [first.as_str()]);
        s.forget_retired_password_vault(&first).unwrap();
        assert!(retired(&s).is_empty());
        s.delete_profile(a).unwrap();
        assert_eq!(retired(&s), [next]);
        assert!(vault(&s, b, false).is_some());
    }

    #[test]
    fn logins_are_imported_only_into_a_profile_that_keeps_data() {
        let dir = tempfile::tempdir().unwrap();
        let core = crate::TestCore::open(dir.path(), false);
        let normal = core.disk.profiles().unwrap()[0].id;
        let lockdown = core.disk.create_profile("L", "uuid-l", false).unwrap().id;
        let sharing = core.disk.create_profile("S", "uuid-s", false).unwrap().id;
        core.disk.set_setting(&crate::shared_key(sharing), "uuid-l").unwrap();
        let [normal_vault, lockdown_vault, sharing_vault] = [normal, lockdown, sharing].map(|id| vault(&core.disk, id, true).unwrap());
        assert!(core.imports_logins(&normal_vault) && core.imports_logins(&lockdown_vault) && core.imports_logins(&sharing_vault));
        core.disk.set_profile_shield_level(lockdown, ShieldLevel::Lockdown).unwrap();
        assert!(core.imports_logins(&normal_vault));
        assert!(!core.imports_logins(&lockdown_vault) && !core.imports_logins(&sharing_vault), "Lockdown chosen while the file was picked");
        core.disk.reset_profile(normal, "Home").unwrap();
        assert!(!core.imports_logins(&normal_vault), "a retired vault");
    }

    #[test]
    fn settings_lists_logins_while_on_or_saved_and_imports_only_while_on_and_below_lockdown() {
        let dir = tempfile::tempdir().unwrap();
        let core = crate::TestCore::open(dir.path(), false);
        let id = core.disk.profiles().unwrap()[0].id;
        let dev = crate::profiles::dev_space(&core.disk, "dev").unwrap().profile_id;
        assert_eq!((core.manages_logins(false, id), core.managed_vault(id, false)), (None, None), "off and nothing saved");
        AUTOFILL.set(&core.disk, true);
        assert_eq!((core.manages_logins(false, id), core.manages_logins(true, id), core.manages_logins(false, dev)), (Some(true), None, None));
        let own = core.managed_vault(id, true).unwrap();
        assert!(core.takes_logins(&own) && !core.takes_logins("another"));
        core.disk.set_profile_shield_level(id, ShieldLevel::Lockdown).unwrap();
        assert_eq!((core.manages_logins(false, id), core.managed_vault(id, true)), (Some(false), None));
        assert_eq!(core.managed_vault(id, false).as_deref(), Some(own.as_str()), "what was saved can still be deleted");
        core.disk.set_profile_shield_level(id, ShieldLevel::Standard).unwrap();
        AUTOFILL.set(&core.disk, false);
        assert!(!core.takes_logins(&own), "switched off while an import runs");
        assert_eq!((core.manages_logins(false, id), core.managed_vault(id, true)), (Some(false), None));
        assert_eq!(core.managed_vault(id, false), Some(own));
    }

    #[test]
    fn the_picker_is_drawn_in_opaque_colours() {
        let fill = [0.2, 0.4, 0.6, 1.];
        let look = picker_look([fill, [1., 1., 1., 1.], [1., 1., 1., 0.5], fill, [0., 0., 0., 0.]], [22., 13., 12.]);
        assert_eq!(look[..6], [0.2, 0.4, 0.6, 1., 1., 1.]);
        assert!(look[6..9].iter().zip([0.6, 0.7, 0.8]).all(|(got, want)| (got - want).abs() < 1e-6));
        assert_eq!((&look[12..15], &look[15..]), (&fill[..3], &[22., 13., 12.][..]));
    }

    #[test]
    fn a_vault_that_could_not_be_deleted_is_tried_again() {
        let s = Store::open_in_memory().unwrap();
        let [gone, kept, used] = ["a", "b", "c"].map(|n| s.create_profile(n, n, false).unwrap().id);
        let [gone_vault, kept_vault, used_vault] = [gone, kept, used].map(|id| vault(&s, id, true).unwrap());
        s.delete_profile(gone).unwrap();
        s.delete_profile(kept).unwrap();
        purge(&s, &retired(&s), |vault| {
            assert_ne!(vault, used_vault);
            vault == gone_vault
        });
        assert_eq!(retired(&s), [kept_vault]);
        purge(&s, &retired(&s), |_| true);
        assert!(retired(&s).is_empty());
        assert_eq!(vault(&s, used, false), Some(used_vault));
    }

    #[test]
    fn never_adopt_an_unbound_rowid_setting() {
        let s = Store::open_in_memory().unwrap();
        let id = s.create_profile("B", "new", false).unwrap().id;
        let old = Uuid::new_v4().to_string();
        s.set_setting(&format!("local_vault.{id}"), &old).unwrap();
        assert!(vault(&s, id, false).is_none());
        assert_ne!(vault(&s, id, true).unwrap(), old);
    }
}
