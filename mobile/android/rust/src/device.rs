// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The browser core's `Platform` and `Device` on Android.

use std::cell::RefCell;
use std::collections::HashSet;
use std::io;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use browser_core::calendar::{Access, Event};
use browser_core::site::Sets;
use engine::tarn_ext::{Resources, ScriptRun, WorldScripts};
use mobile_core::data::Platform;
use mobile_core::device::{Device, Fetched};
use shield::Category;
use shield::matcher::Matcher;

use crate::{Data, HostTransport, Keystore, Space, calendar, folders, host, system, tarn_ext};

impl Platform for Data {
    type Device = Phone;

    fn store_id(&self) -> String {
        Data::store_id(self)
    }

    fn data_dir() -> Option<PathBuf> {
        host().map(|h| h.data_dir.clone())
    }

    fn cache_dir() -> Option<PathBuf> {
        crate::host::call_text("cacheDir", &[]).map(PathBuf::from)
    }

    fn private_process() -> bool {
        matches!(crate::space(), Space::Private { .. })
    }

    fn page_world_scripts() -> bool {
        true
    }

    fn lists_dir() -> Option<PathBuf> {
        Self::private_process().then(|| crate::host::call_text("filesDir", &[]).map(|dir| PathBuf::from(dir).join("filters"))).flatten()
    }

    fn open_private_space(looks: &str) -> Option<bool> {
        Some(crate::open_private_space(looks))
    }

    fn close_private_space() -> Option<bool> {
        Self::private_process().then(crate::close_private_space)
    }
}

pub struct Phone;

thread_local! {
    static DELETED: RefCell<Vec<(String, bool)>> = const { RefCell::new(Vec::new()) };
}

impl Device for Phone {
    fn fetch(url: &str, max: u64) -> Fetched {
        system::fetch(url, max)
    }

    fn warm_up(store: String) {
        system::warm_up(&store);
    }

    fn delete_store(uuid: &str) {
        DELETED.with_borrow_mut(|deleted| deleted.push((uuid.to_owned(), system::delete_store(uuid))));
    }

    fn store_deleted(uuid: &str) -> Option<bool> {
        DELETED.with_borrow_mut(|deleted| {
            let at = deleted.iter().position(|(asked, _)| asked == uuid)?;
            Some(deleted.swap_remove(at).1)
        })
    }

    fn set_app_icon(original: bool) {
        system::set_app_icon(original);
    }

    fn take_links() -> Vec<String> {
        std::iter::from_fn(system::take_link).take(browser_core::incoming::MAX_INCOMING * 2).collect()
    }

    fn end_download(id: &str) {
        host::end_download(id);
    }

    fn release_free() {
        system::release_free();
    }

    fn brand_tile(slug: &str, rgb: u32) -> Option<Vec<u8>> {
        engine::favicon::png_of(&crate::host::call_text("brandTile", &[slug, &format!("#{rgb:06x}")])?)
    }

    fn calendar_access() -> Access {
        calendar::access()
    }

    fn ask_calendar() {
        calendar::ask();
    }

    fn calendar_events(from: i64, to: i64) -> Vec<Event> {
        calendar::events(from, to)
    }

    fn calendar_offset(at: i64) -> i64 {
        calendar::utc_offset(at)
    }

    fn translates() -> bool {
        system::translates()
    }

    fn preferred_languages() -> Vec<String> {
        system::preferred_languages()
    }

    fn language_name(code: &str) -> String {
        system::language_name(code)
    }

    type Folder = folders::Dir;

    fn open_folder(grant: &str) -> io::Result<folders::Dir> {
        folders::Dir::new(grant)
    }

    fn folder_name(folder: &folders::Dir) -> io::Result<String> {
        folder.name()
    }

    fn packed(folder: &folders::Dir) -> io::Result<Vec<u8>> {
        folder.packed()
    }

    fn release_folder(grant: &str) {
        folders::release(grant);
    }

    fn secrets() -> &'static dyn ai::Secrets {
        &Keystore
    }

    fn transport() -> Arc<dyn ai::Transport> {
        Arc::new(HostTransport)
    }

    const EXTENSION_COOKIES: bool = tarn_ext::COOKIES;

    fn worlds_supported() -> bool {
        tarn_ext::worlds_supported()
    }

    fn hold_loads(store_id: &str, installs: HashSet<String>) {
        tarn_ext::hold_loads(store_id, installs);
    }

    fn release_loads(store_id: &str) {
        tarn_ext::release_loads(store_id);
    }

    fn serve(store_id: &str, resources: Resources) {
        tarn_ext::serve(store_id, resources);
    }

    fn set_scripts(store_id: &str, worlds: Vec<Rc<WorldScripts>>) {
        tarn_ext::set_scripts(store_id, worlds);
    }

    fn set_rule_lists(store_id: &str, lists: Vec<(String, String)>) {
        tarn_ext::set_rule_lists(store_id, lists);
    }

    fn run_scripts(run: &ScriptRun) -> Vec<String> {
        tarn_ext::run_scripts(run)
    }

    fn subframe_scripts(sources: &[String]) -> Vec<String> {
        tarn_ext::subframe_scripts(sources)
    }

    fn install_matcher(matcher: Option<Matcher>) {
        crate::install_filters(matcher);
    }

    fn install_sets(sets: Sets, keep: &[Category]) {
        crate::install_sets(sets, keep);
    }
}
