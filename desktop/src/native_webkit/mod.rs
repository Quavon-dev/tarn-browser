// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Linux: every page is WebKitGTK's (`linux/webkit`). GTK draws it on a display of Tarn's own
//! (`desktop/display`), from where the shell takes the picture and to where the user's input goes.

mod data;
mod event;
mod extend;
mod own;
mod rules;
mod thread;
mod view;

use std::collections::HashSet;
use std::rc::{Rc, Weak};

use browser_core::memory::Usage;
use engine::osr::{Opening, OsrView, Seat};
use engine::tarn_ext::{ExtensionMenu, ExtensionView, FrameId, Gate, PageEntries, ScriptRun, World, WorldScripts};
use engine::translation::TranslateError;
use engine::{Event, Features, SiteFor};
use rune::NativeView;
use shield::ShieldLevel;
use store::Id;
use tarn_webkit::ext;
use url::Url;

pub use crate::native_linux::*;
pub use data::{DataStore, FilterLists};
#[cfg(test)]
pub use data::{Props, extension_parts};
pub use engine::{Popup, extensions};
pub use own::{ExtensionPage, drawn};
pub use thread::{saving_power, start, wake_with};
pub use view::{EventMonitor, WebView, pump};

use crate::state::Core;

pub const ASKS_OWNER: bool = false;
/// Which engines show pages, and whether the shell draws WebKit's itself.
pub const WEBKIT: bool = true;
pub const CHROMIUM: bool = false;
pub const DRAWN: bool = true;
pub const PAUSES: bool = false;
/// Whether the user can trust a certificate the engine refused (S7); WebKitGTK offers no safe way (`docs/nsh-plan.md`).
pub const CERT_EXCEPTIONS: bool = false;
/// What texts call the device Tarn runs on, and the place files are shown in.
pub const DEVICE: &str = "this computer";
pub const SHOW_FILE: &str = "Show in Folder";

/// Has pages keep their data under `root`, which only this Tarn uses now.
pub fn open(root: std::path::PathBuf) {
    tarn_webkit::data::set_root(root);
    tarn_webkit::scratch::sweep();
    thread::run(tarn_webkit::filters::prepare_builtin);
}

pub fn page_opened(_: &Rc<WebView>) {}
pub fn shortcuts_first(_: Vec<&'static str>) {}
pub fn page_left(_: &Rc<WebView>) {}
pub fn close_retired(_: &crate::state::Core) {}

/// Counts the pop-ups of a page together with those of the page that opened it.
pub fn opened_by(view: &WebView, opener: &WebView) {
    view.opened_by(opener);
}

/// Hands the pages of `data`, those opened later included, a profile's `scripts` and takes those of
/// `gone`; another profile that shares `data` keeps its own.
pub fn set_scripts<'a>(data: &DataStore, gone: impl Iterator<Item = &'a World>, scripts: &[Rc<WorldScripts>]) {
    gone.for_each(|world| extend::remove(data.key(), world));
    scripts.iter().for_each(|s| extend::add(data.key(), s.clone()));
}

pub fn drawn_page(view: &Rc<WebView>) -> Option<Rc<dyn crate::web::Drawn>> {
    Some(view.clone())
}

/// Holds a view nobody sees to the rules of a link from a page to `url`, at every address and hop;
/// it saves nothing.
pub fn keep_hidden(view: &WebView, _: engine::agent_scripts::Gate, url: &Url) {
    view.hide(url);
}

pub fn web_view(_: &Host, data: &DataStore, level: ShieldLevel, features: Features, _: SiteFor, sink: Rc<dyn Fn(Event)>) -> Option<WebView> {
    WebView::new(data, level, features, sink)
}

/// Has the pages of `data` follow what `profile` chose.
pub fn follow(core: &Rc<Core>, (private, profile): (bool, Id), data: &DataStore) {
    let core: Weak<Core> = Rc::downgrade(core);
    data.follow(move || rules::of(&*core.upgrade()?, private, profile));
}

/// After a Shield choice or the filter lists changed: the domain sets go to GTK's thread, and every
/// page learns its profile's choices again.
pub fn choices_changed(core: &Core) {
    let (sets, youtube) = (core.sets.borrow().clone(), core.youtube_script.borrow().clone());
    thread::run(move || tarn_webkit::filters::install_update(sets, youtube, || {}));
    data::changed();
}

/// The gate of an agent's page holds a list, as its closure stays on the shell's thread.
pub fn agent_sites(view: &WebView, sites: Option<&HashSet<String>>) {
    view.set_agent_sites(sites);
}

/// Waits a moment for GTK's thread to know the agent's sites, so what it decides from here on
/// follows them.
pub fn agent_sites_known() {
    thread::settle();
}

/// Whether the page's pop-ups come as views of their own, which keep their opener, or as addresses.
pub fn keep_openers(view: &WebView, on: bool) {
    view.keep_openers(on);
}

pub fn gate_sign_in(view: &WebView, _: Option<engine::agent_scripts::Gate>, redirect: Option<&str>) {
    view.set_agent_gate(None);
    view.set_auth_redirect(redirect);
}

/// As Tarn quits.
pub fn quit() {
    tarn_webkit::scratch::clear();
}

impl ExtensionView for WebView {
    fn set_extension_gate(&self, gate: Gate) {
        self.gate_extensions(gate);
    }

    /// GTK's thread builds the menu, so the page is handed its entries instead (`set_page_menu`).
    fn set_extension_menu(&self, _: ExtensionMenu) {}

    fn set_page_menu(&self, entries: PageEntries) {
        self.menu_entries(entries);
    }

    fn add_extension_scripts(&self, scripts: Rc<WorldScripts>) {
        extend::add(&self.store(), scripts);
    }

    fn remove_extension_scripts(&self, world: &World) {
        extend::remove(&self.store(), world);
    }

    fn post_extension_message(&self, world: &World, frame: Option<FrameId>, json: &str) {
        ext::post(Some(self.page()), world.clone(), frame, json.to_owned());
    }

    fn run_extension_script(&self, world: &World, run: &ScriptRun, request: u64) {
        let (page, view, from, to, run) = (self.page(), self.clone(), world.clone(), world.clone(), run.clone());
        let job = move |reply: thread::Reply<Option<String>>| ext::run_then(page, to, run, move |result| reply.send(result));
        thread::ask(None, job, move |result| view.say(Event::ExtensionScriptDone { world: from, request, results: vec![(FrameId::MAIN, result)] }));
    }
}

/// A window an engine's own view can sit in; every page here is drawn, so any will do.
pub struct Host;

impl Host {
    pub fn from_window(_: &NativeView) -> Option<Host> {
        Some(Host)
    }

    pub fn blur_beneath(&self) {}

    pub fn blur_widely(&self, _: f64, _: f64) -> bool {
        false
    }

    pub fn on_escape(&self, _: impl Fn()) -> Option<EventMonitor> {
        None
    }

    pub fn on_navigation_buttons(&self, _: impl Fn(bool)) -> Option<EventMonitor> {
        None
    }

    pub fn on_page_pinch(&self, _: impl Fn(Option<f64>)) -> Option<EventMonitor> {
        None
    }
}

/// The shell hears of the pointer over a page it draws.
pub fn pointer(_: &NativeView) -> Option<(f32, f32)> {
    None
}

pub fn native_page(_: &Host, _: Opening) -> Option<OsrView> {
    None
}

pub struct PageHost;

pub fn page_host<'a>(_: impl Iterator<Item = &'a NativeView>) -> Option<PageHost> {
    Some(PageHost)
}

pub const PAGE_SERVERS: bool = true;

pub fn purge_vaults(_: Vec<String>) {}

/// No trackpad here plays haptics for a program.
pub fn tap(_: browser_core::haptics::Kind) {}

/// This shell reads no calendar here yet.
pub mod calendar {
    use browser_core::calendar::{Access, Event};

    pub fn access() -> Access {
        Access::Unavailable
    }

    pub fn request(done: impl FnOnce(bool) + Send + 'static) {
        done(false)
    }

    pub fn utc_offset(_at: i64) -> i64 {
        0
    }

    pub fn events(_now: i64) -> Vec<Event> {
        Vec::new()
    }
}

pub fn system_glass() -> bool {
    true
}

pub fn seat(_: &DataStore) -> Option<Seat> {
    None
}

pub fn modifier_held(tx: &rune::Tx) -> bool {
    tx.mods() != rune::Mods::default()
}

pub fn translates() -> bool {
    false
}

pub fn language_name(code: &str) -> String {
    code.to_owned()
}

pub fn translate(_: &[String], _: &str, _: &str, done: impl FnOnce(Result<Vec<String>, TranslateError>) + Send + 'static) {
    done(Err(TranslateError::Failed));
}

pub fn renderer(_: &OsrView) -> Option<i32> {
    None
}

/// What a page's process uses, which must be one Tarn started.
pub fn usage(pid: i32) -> Option<Usage> {
    let usage = tarn_webkit::processes::usage(std::path::Path::new("/proc"), pid, std::process::id().try_into().ok()?)?;
    Some(Usage { footprint: usage.footprint, cpu_ns: usage.cpu_ns })
}
