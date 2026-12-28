// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use browser_core::WebsiteData;
use engine::Event;
use engine::cookies::Cookie;

use crate::device::{Device, Recorder};

/// What the shell needs from a platform beyond `WebsiteData`.
pub trait Platform: WebsiteData + 'static {
    type Device: Device;

    /// The `profile` prop of `tarn.webview`: the canonical store UUID for a persistent store,
    /// `private:<32 hex digits>` for an ephemeral one, new for every ephemeral store.
    fn store_id(&self) -> String;

    /// Where the shell keeps its own data; `None` uses NSH's data directory.
    fn data_dir() -> Option<PathBuf> {
        None
    }

    /// The app's own cache folder, the only one files the user picked are read from.
    fn cache_dir() -> Option<PathBuf> {
        None
    }

    /// Whether this process is the private space and shows nothing else.
    fn private_process() -> bool {
        false
    }

    /// The filter lists another process installed and keeps up to date; this one only reads them.
    fn lists_dir() -> Option<PathBuf> {
        None
    }

    /// Opens the private space in another process, which takes `looks` (`prefs::looks`):
    /// `Some(started)`, or `None` when the shell opens it in place.
    fn open_private_space(_looks: &str) -> Option<bool> {
        None
    }

    fn page_world_scripts() -> bool {
        false
    }

    /// Closes this process's private space: `Some(closed)`, or `None` when the shell closes it in
    /// place.
    fn close_private_space() -> Option<bool> {
        None
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Memory(String);

static MEMORY_STORES: AtomicU64 = AtomicU64::new(0);

impl Platform for Memory {
    type Device = Recorder;

    fn store_id(&self) -> String {
        self.0.clone()
    }

    fn cache_dir() -> Option<PathBuf> {
        Some(std::env::temp_dir())
    }
}

impl WebsiteData for Memory {
    type RuleLists = ();

    fn persistent(uuid: &str, _: &str, _: Rc<dyn Fn(Event)>) -> Option<Self> {
        Some(Memory(uuid.to_ascii_lowercase()))
    }

    fn ephemeral(_: Rc<dyn Fn(Event)>) -> Option<Self> {
        Some(Memory(format!("private:{:032x}", MEMORY_STORES.fetch_add(1, Ordering::Relaxed))))
    }

    fn wipe_persistent(_: &str) {}

    fn import_cookies(&self, cookies: Vec<Cookie>, _: i64, done: Box<dyn FnOnce(usize, usize)>) {
        done(0, cookies.len());
    }
}
