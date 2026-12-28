// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The browser core's `Platform` and `Device` on iOS.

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

use crate::{Data, calendar, filter_lists, folders, shell, system, tarn_ext, transfers};

impl Platform for Data {
    type Device = Phone;

    fn store_id(&self) -> String {
        Data::store_id(self)
    }

    fn cache_dir() -> Option<PathBuf> {
        std::env::home_dir().map(|home| home.join("Library/Caches"))
    }
}

pub struct Phone;

impl Device for Phone {
    fn fetch(url: &str, max: u64) -> Fetched {
        system::fetch(url, max)
    }

    fn brand_tile(slug: &str, rgb: u32) -> Option<Vec<u8>> {
        shell::brand_tile(slug, rgb)
    }

    fn delete_store(uuid: &str) {
        crate::stores::remove_store(uuid.to_owned());
    }

    fn store_deleted(uuid: &str) -> Option<bool> {
        crate::stores::store_removed(uuid)
    }

    fn end_download(id: &str) {
        transfers::end(id);
    }

    #[cfg(feature = "foundation-models")]
    fn on_device() -> Option<(&'static dyn ai::LocalModel, &'static str)> {
        Some((&engine::foundation_models::FoundationModel, browser_core::assistant::settings::ON_DEVICE))
    }

    fn calendar_access() -> Access {
        calendar::access()
    }

    fn ask_calendar() {
        let (answered, answer) = std::sync::mpsc::channel();
        calendar::request(Box::new(move |_| {
            let _ = answered.send(());
        }));
        let _ = answer.recv();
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

    fn secrets() -> &'static dyn ai::Secrets {
        &ai::secrets::Keyring
    }

    fn transport() -> Arc<dyn ai::Transport> {
        Arc::new(ai::UreqTransport)
    }

    const LISTENS: bool = true;

    fn listen() {
        system::listen();
    }

    fn stop_listening() {
        system::stop_listening();
    }

    fn heard() -> Vec<engine::listen::Heard> {
        system::take_heard()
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

    const RULE_LISTS: bool = true;

    fn look_up_lists(group: &str, key: &str, count: usize) -> Result<(), String> {
        filter_lists::look_up(group, key, count)
    }

    fn compile_lists(group: &str, key: &str, chunks: Vec<String>) -> Result<(), String> {
        filter_lists::compile(group, key, chunks)
    }

    fn commit_lists() {
        filter_lists::commit();
    }

    fn discard_lists() {
        filter_lists::discard();
    }

    fn sets_live() -> Result<(), String> {
        filter_lists::sets_live()
    }

    fn install_matcher(matcher: Option<Matcher>) {
        drop(matcher);
    }

    fn install_sets(sets: Sets, keep: &[Category]) {
        filter_lists::install_sets(sets, keep.to_vec());
    }
}
