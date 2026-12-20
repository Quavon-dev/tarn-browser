// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The app switch is global. The vault identifier is private to the saved profile,
//! even if two profiles share cookies. No accounts or passwords go into Store.
use store::{Id, Store};
use uuid::Uuid;

pub const ENABLED: &str = "local_password_autofill";
pub const NOTE: &str = "Suggest saved logins in WebKit. Unlock with Touch ID. Stored in this Mac’s Keychain.";

pub fn vault(store: &Store, id: Id, create: bool) -> Option<String> {
    let profile = store.profile(id).ok()?;
    if profile.is_private || profile.is_dev {
        return None;
    }
    let key = format!("local_vault.{id}");
    let uuid = match store.setting(&key).ok()? {
        Some(value) => Uuid::parse_str(&value).ok()?,
        None if create => {
            let uuid = Uuid::new_v4();
            store.set_setting(&key, &uuid.to_string()).ok()?;
            uuid
        }
        None => return None,
    };
    Some(format!("{id}.{uuid}"))
}

pub fn forget(store: &Store, id: Id) {
    store.delete_setting(&format!("local_vault.{id}")).ok();
}

#[cfg(test)]
mod tests {
    use super::*;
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
        forget(&s, a);
        assert_ne!(first, vault(&s, a, true).unwrap());
    }
}
