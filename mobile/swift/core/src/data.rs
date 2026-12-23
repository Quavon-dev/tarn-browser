// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A profile's website data as the core sees it: a name the Swift side opens its
//! `WKWebsiteDataStore` by (the profile's store UUID), or a private store that never reaches disk.

use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use browser_core::WebsiteData;
use engine::Event;
use engine::cookies::Cookie;

static PRIVATE_STORES: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Data {
    /// The UUID of a persistent store, or `private:<n>` for one kept in memory.
    pub store: String,
}

impl Data {
    pub fn private(&self) -> bool {
        self.store.starts_with("private:")
    }
}

impl WebsiteData for Data {
    type RuleLists = ();

    fn persistent(uuid: &str, _: &str, _: Rc<dyn Fn(Event)>) -> Option<Self> {
        Some(Data { store: uuid.to_ascii_lowercase() })
    }

    fn ephemeral(_: Rc<dyn Fn(Event)>) -> Option<Self> {
        Some(Data { store: format!("private:{}", PRIVATE_STORES.fetch_add(1, Ordering::Relaxed)) })
    }

    fn wipe_persistent(uuid: &str) {
        crate::ffi::wipe_store(uuid);
    }

    fn import_cookies(&self, cookies: Vec<Cookie>, _: i64, done: Box<dyn FnOnce(usize, usize)>) {
        done(0, cookies.len());
    }
}
