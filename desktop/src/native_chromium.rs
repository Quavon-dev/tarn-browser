// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Linux and Windows: every page is Chromium's, drawn offscreen, so WebKit's types exist by name
//! only and no value of them can be made. A profile's website data is a store of Chromium's.

use std::rc::Rc;

use browser_core::WebsiteData;
use browser_core::memory::Usage;
use engine::cookies::Cookie;
use engine::osr::{self, Opening, OsrView, Seat};
use engine::tarn_ext::{ExtensionMenu, ExtensionView, FrameId, Gate, PageSpec, ScriptRun, World, WorldScripts};
use engine::translation::TranslateError;
use engine::{Event, Features, SiteFor};
use rune::NativeView;
use shield::ShieldLevel;
use url::Url;

#[cfg(target_os = "linux")]
pub use crate::native_linux::*;
#[cfg(windows)]
pub use engine::menu::natural_scrolling;
#[cfg(windows)]
pub use engine::share::qr_code;
#[cfg(windows)]
pub use engine::translation::preferred_languages;
pub use engine::{Popup, extensions};
#[cfg(windows)]
pub use engine::{
    app_active, app_icon_png, input_idle, is_default_browser, make_default_browser, open_external, reveal_in_finder, screenshot_location, shift_held, speech,
};

/// Asks over Tarn's front window, as Chromium's pages have none of their own.
#[cfg(windows)]
pub fn confirm_owner(_: Option<&NativeView>, reason: &str, done: impl FnOnce(bool) + Send + 'static) {
    engine::confirm_owner_in_front(reason, done);
}

/// Only GTK's thread, which this build does not start, hears of the power profile.
#[cfg(target_os = "linux")]
pub fn saving_power() -> bool {
    false
}

/// Whether the system asks the owner before a certificate is trusted; Linux has no question that
/// every desktop offers.
pub const ASKS_OWNER: bool = cfg!(windows);
/// Which engines show pages, and whether the shell draws WebKit's itself.
pub const WEBKIT: bool = false;
pub const CHROMIUM: bool = true;
pub const DRAWN: bool = false;
pub const PAUSES: bool = true;
/// Whether the user can trust a certificate the engine refused (S7).
pub const CERT_EXCEPTIONS: bool = true;
/// What texts call the device Tarn runs on, and the place files are shown in.
pub const DEVICE: &str = "this computer";
pub const SHOW_FILE: &str = if cfg!(windows) { "Show in Explorer" } else { "Show in Folder" };

/// Methods of a type without values, which nothing can call.
macro_rules! never {
    ($name:ident { $(fn $method:ident($($arg:ty),*) $(-> $answer:ty)?;)* }) => {
        impl $name {
            $(pub fn $method(&self $(, _: $arg)*) $(-> $answer)? {
                match *self {}
            })*
        }
    };
}

pub enum WebView {}

impl WebView {
    pub fn adopt(_: Popup, _: &Host, _: bool, _: Rc<dyn Fn(Event)>) -> Option<Self> {
        None
    }
}

never!(WebView {
    fn agent(&str, impl Fn(String));
    fn article(&Url, bool, impl Fn(String));
    fn back();
    fn clear_find();
    fn committed_url() -> Option<Url>;
    fn cover(bool);
    fn download(&Url, Option<&str>, impl FnOnce(Result<u64, String>));
    fn drop_back_forward_cache();
    fn exit_fullscreen();
    fn fetch_icon(&Url, &[Url], usize, impl Fn(String));
    fn find(&str, bool, impl Fn(usize, Option<usize>));
    fn find_text(&str, impl Fn(Vec<String>));
    fn filtered() -> bool;
    fn focus();
    fn focused() -> bool;
    fn keys_adrift() -> bool;
    fn unfocus();
    fn forward();
    fn go_to_history(i32, &Url);
    fn history_list(bool) -> Vec<engine::view_policy::HistoryItem>;
    fn icon_links(&Url, impl Fn(String));
    fn insert_text(&str, impl Fn(String));
    fn interaction_state() -> Option<Vec<u8>>;
    fn is_loading() -> bool;
    fn is_muted() -> bool;
    fn json_text(&Url, usize, impl Fn(String));
    fn live_items(&Url, impl Fn(String, String));
    fn read_storage(impl FnOnce(Option<engine::handover::Storage>));
    fn hand_over(engine::handover::Storage);
    fn load(&Url);
    fn load_file(&Url);
    fn load_link(&Url, Option<&Url>);
    fn load_anyway(&Url, &engine::nav_policy::OpenedAnyway);
    fn media_command(engine::page_scripts::MediaCommand);
    fn media_playing(impl Fn(bool));
    fn media_state(impl Fn(String));
    fn meet_chat(impl Fn(String));
    fn meet_send(&str, impl Fn(String));
    fn on_press(impl Fn()) -> Option<EventMonitor>;
    fn page_colour() -> Option<u32>;
    fn page_keep(impl Fn(Option<engine::page_scripts::PageKeep>));
    fn page_scale(impl Fn(f64));
    fn page_source(&Url, usize, impl Fn(String));
    fn page_text(&Url, usize, impl Fn(String, String));
    fn pdf(impl Fn(Option<Vec<u8>>));
    fn pick_element(impl Fn(String));
    fn pick_rect(impl Fn(String));
    fn picture_in_picture(engine::page_scripts::PipMode, impl Fn(String));
    fn ping(impl Fn());
    fn print();
    fn process_id() -> Option<i32>;
    fn reload();
    fn reload_from_origin();
    fn kept_back(&Url) -> bool;
    fn load_apart(&Url, Option<&[u8]>, Option<&engine::nav_policy::OpenedAnyway>);
    fn on_kept_back(impl Fn(Url));
    fn restore_interaction_state(&[u8], Option<&Url>);
    fn scroll_to((f64, f64));
    fn selected_text(impl Fn(String, String));
    fn set_agent_gate(Option<engine::agent_scripts::Gate>);
    fn set_assistant_menu(Option<Vec<String>>);
    fn set_dark(bool);
    fn set_frame(f64, f64, f64, f64);
    fn set_frame_within(f64, f64, f64, f64, (f64, f64));
    fn set_gestures(bool);
    fn set_inspectable(bool);
    fn set_muted(bool);
    fn set_passkeys(bool);
    fn set_page_entries(bool);
    fn set_plain_menu();
    fn set_search_menu(Option<String>);
    fn set_visible(bool);
    fn set_zoom(f64);
    fn snapshot_png(Option<f64>, impl Fn(Option<Vec<u8>>));
    fn snapshot_rect(engine::view_policy::SnapshotArea, impl Fn(Option<Vec<u8>>));
    fn stop();
    fn stop_picking();
    fn take_refused_link(&Url) -> bool;
    fn title() -> String;
    fn toggle_inspector();
    fn undo_typing() -> bool;
    fn translation_step(&engine::translation::Step, impl Fn(String));
    fn url() -> Option<Url>;
    fn zoom() -> f64;
});

/// A page of WebKit's that the shell draws.
pub fn drawn_page(view: &Rc<WebView>) -> Option<Rc<dyn crate::web::Drawn>> {
    match **view {}
}

pub fn keep_hidden(view: &WebView, _: engine::agent_scripts::Gate, _: &Url) {
    match *view {}
}

pub fn follow(_: &Rc<crate::state::Core>, _: (bool, store::Id), _: &DataStore) {}
pub fn choices_changed(_: &crate::state::Core) {}
/// Each view holds the installs' scripts itself here.
pub fn set_scripts<'a>(_: &DataStore, _: impl Iterator<Item = &'a engine::tarn_ext::World>, _: &[Rc<engine::tarn_ext::WorldScripts>]) {}
/// The gate itself asks for the agent's sites here.
pub fn agent_sites(_: &WebView, _: Option<&std::collections::HashSet<String>>) {}
pub fn agent_sites_known() {}
/// A pop-up reaches the shell before its own view is made here.
pub fn keep_openers(_: &WebView, _: bool) {}
pub fn gate_sign_in(view: &WebView, gate: Option<engine::agent_scripts::Gate>, _: Option<&str>) {
    view.set_agent_gate(gate);
}
pub fn quit() {}
/// Closes the stores profiles left (`Core::retire`) whose last download has ended.
pub fn close_retired(core: &crate::state::Core) {
    core.retired_stores.borrow_mut().retain(|data| osr::saves(&data.seat));
}
pub fn pump() {}
pub fn wake_with(_: rune::Waker) {}
pub fn opened_by(_: &WebView, _: &WebView) {}

pub fn page_opened(_: &Rc<WebView>) {}
pub fn shortcuts_first(_: Vec<&'static str>) {}

pub fn page_left(_: &Rc<WebView>) {}

pub fn web_view(host: &Host, _: &DataStore, _: ShieldLevel, _: Features, _: SiteFor, _: Rc<dyn Fn(Event)>) -> Option<WebView> {
    match *host {}
}

impl ExtensionView for WebView {
    fn set_extension_gate(&self, _: Gate) {
        match *self {}
    }
    fn set_extension_menu(&self, _: ExtensionMenu) {
        match *self {}
    }
    fn add_extension_scripts(&self, _: Rc<WorldScripts>) {
        match *self {}
    }
    fn remove_extension_scripts(&self, _: &World) {
        match *self {}
    }
    fn post_extension_message(&self, _: &World, _: Option<FrameId>, _: &str) {
        match *self {}
    }
    fn run_extension_script(&self, _: &World, _: &ScriptRun, _: u64) {
        match *self {}
    }
}

/// A window an engine's own view can sit in.
pub enum Host {}

pub enum EventMonitor {}

never!(Host {
    fn on_escape(impl Fn()) -> Option<EventMonitor>;
    fn on_navigation_buttons(impl Fn(bool)) -> Option<EventMonitor>;
    fn on_page_pinch(impl Fn(Option<f64>)) -> Option<EventMonitor>;
});

impl Host {
    pub fn from_window(_: &NativeView) -> Option<Host> {
        None
    }

    pub fn blur_beneath(&self) {}

    pub fn blur_widely(&self, _: f64, _: f64) -> bool {
        false
    }
}

/// A Chromium page as a view of its own, which only the Mac's windows can hold.
pub fn native_page(host: &Host, _: Opening) -> Option<OsrView> {
    match *host {}
}

/// What holds an extension's own page: nothing, as the shell draws it (`drawn`).
pub struct PageHost;

/// No page has a view of its own here: the shell hears of the pointer over it.
pub fn pointer(_: &NativeView) -> Option<(f32, f32)> {
    None
}

pub fn page_host<'a>(_: impl Iterator<Item = &'a NativeView>) -> Option<PageHost> {
    Some(PageHost)
}

/// An extension's own page, which the window that shows it draws.
pub struct ExtensionPage {
    page: Rc<osr::ExtensionPage>,
    closed: Rc<dyn Fn()>,
}

/// CEF's allowlist for an origin never reaches the part of Chromium that decides what it may read.
pub const PAGE_SERVERS: bool = false;

pub fn drawn(page: &ExtensionPage) -> Option<Rc<dyn crate::web::OwnPage>> {
    Some(page.page.clone())
}

impl ExtensionPage {
    pub fn new(_: &PageHost, data: &DataStore, level: ShieldLevel, spec: PageSpec, sink: Rc<dyn Fn(Event)>, closed: Rc<dyn Fn()>) -> Option<Self> {
        let page = osr::ExtensionPage::new(data.seat.clone(), level, spec, sink, closed.clone())?;
        Some(ExtensionPage { page: Rc::new(page), closed })
    }

    pub fn load(&self, url: &Url) {
        self.page.load(url);
    }

    pub fn post(&self, json: &str) {
        self.page.post(json);
    }

    pub fn set_servers(&self, _: &DataStore, _: ShieldLevel, _: Option<String>, _: &[String]) {}

    pub fn close_popup(&self) {
        (self.closed)();
    }

    pub fn hide_web_search(&self) {}

    pub fn show_popup(&self, _: &PageHost, _: f64, _: f64) {}

    pub fn dock(&self, _: &PageHost, _: Option<(f64, f64, f64, f64)>) {}
}

/// WebKit's compiled rules; Chromium's request filter reads the same lists itself.
pub struct FilterLists;

impl FilterLists {
    pub fn look_up(_: &str, _: &str, _: usize, done: impl FnOnce(Result<FilterLists, String>) + 'static) {
        done(Ok(FilterLists));
    }

    pub fn compile(_: &str, _: &str, _: Vec<String>, done: impl FnOnce(Result<FilterLists, String>) + 'static) {
        done(Ok(FilterLists));
    }

    pub fn compile_beside(_: &str, _: &str, _: Vec<String>, done: impl FnOnce(Result<FilterLists, String>) + 'static) {
        done(Ok(FilterLists));
    }

    pub fn keep_only(_: &str, _: &str) {}

    pub fn remove(_: &str) {}
}

/// A profile's website data: the store in its folder, or one in memory that ends with this value.
pub struct DataStore {
    seat: Seat,
    in_memory: bool,
    cert_exceptions: engine::cert::Exceptions,
}

/// What WebKit is told of a profile and Chromium learns another way: with each page's rules, its
/// `Extended`, or the shield and scripts of its seat.
macro_rules! inert {
    ($($method:ident($($arg:ty),*);)*) => {
        impl DataStore {
            $(pub fn $method(&self $(, _: $arg)*) {})*
        }
    };
}

inert! {
    set_rule_lists(&str, Option<&FilterLists>, bool);
    set_site_styles(&[(String, String)]);
    set_site_scripts(&[(String, String)]);
    set_page_script(Option<&str>);
    set_safe_browsing(bool);
    set_sort_downloads(bool);
    set_extensions(&[extensions::Enabled], &[String], ShieldLevel);
    set_extension_rule_lists(&str, Option<&FilterLists>);
    open_extension_popup(&extensions::Extension, Option<(f64, f64)>);
    open_extension_options(&extensions::Extension);
    pause_download(u64);
    resume_download(u64);
    cancel_download(u64);
    quit_downloads();
}

impl DataStore {
    pub fn ephemeral(_: Rc<dyn Fn(Event)>) -> Option<Self> {
        Some(DataStore { seat: Seat::in_memory(), in_memory: true, cert_exceptions: Default::default() })
    }

    /// Empties the store in `uuid`'s folder; Chromium does not open it again in this run. False
    /// where its data could be neither deleted nor noted for the next start.
    pub fn wipe_persistent(uuid: &str) -> bool {
        Seat::new(uuid, uuid, "").is_none_or(|seat| osr::forget(&seat, true))
    }

    pub fn cert_exceptions(&self) -> engine::cert::Exceptions {
        self.cert_exceptions.clone()
    }

    pub fn running_extensions(&self) -> Vec<String> {
        Vec::new()
    }

    pub fn remove_extension(&self, _: &str, done: impl FnOnce() + 'static) {
        done();
    }

    pub fn remove_extension_data(&self, done: impl FnOnce() + 'static) {
        done();
    }

    pub fn wipe_extensions(_: &str) {}

    pub fn clear_cache(&self) {
        osr::clear_cache(&self.seat);
    }

    /// Deletes a store no profile uses any more; what Chromium still has open goes at quit.
    pub fn delete_persistent(uuid: &str, done: impl FnOnce(bool) + 'static) {
        done(Self::wipe_persistent(uuid));
    }

    pub fn remove_all_data(&self, done: impl FnOnce() + 'static) {
        osr::forget(&self.seat, true);
        done();
    }

    pub fn clear_site_data(&self, host: &str, done: impl FnOnce(usize) + 'static) {
        osr::clear_site(&self.seat, host, false, move || done(1));
    }

    pub fn set_cookie(&self, cookie: &Cookie, done: impl FnOnce(bool) + 'static) {
        osr::set_cookie(&self.seat, cookie.clone(), done);
    }

    pub fn delete_cookie(&self, cookie: &Cookie, done: impl FnOnce() + 'static) {
        osr::delete_cookie(&self.seat, cookie, done);
    }

    pub fn cookies(&self, done: impl FnOnce(Vec<Cookie>) + 'static) {
        osr::cookies(&self.seat, done);
    }
}

impl Drop for DataStore {
    fn drop(&mut self) {
        if self.in_memory {
            osr::forget(&self.seat, true);
        }
    }
}

impl WebsiteData for DataStore {
    type RuleLists = FilterLists;

    fn persistent(uuid: &str, own_store: &str, _: Rc<dyn Fn(Event)>) -> Option<Self> {
        Some(DataStore { seat: Seat::new(own_store, uuid, "")?, in_memory: false, cert_exceptions: Default::default() })
    }

    fn ephemeral(downloads: Rc<dyn Fn(Event)>) -> Option<Self> {
        DataStore::ephemeral(downloads)
    }

    fn wipe_persistent(uuid: &str) {
        DataStore::wipe_persistent(uuid);
    }

    fn import_cookies(&self, cookies: Vec<Cookie>, now: i64, done: Box<dyn FnOnce(usize, usize)>) {
        osr::import_cookies(&self.seat, cookies, now, done);
    }
}

/// No trackpad here plays haptics for a program.
pub fn tap(_: browser_core::haptics::Kind) {}

/// This shell reads no calendar here: Windows has none for it (`docs/windows-plan.md` §8).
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

pub fn seat(data: &DataStore) -> Option<Seat> {
    Some(data.seat.clone())
}

/// Only a Mac's Keychain holds vaults; the retry record stays for it.
pub fn purge_vaults(_: Vec<String>) {}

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

/// Known on macOS only.
pub fn renderer(_: &engine::osr::OsrView) -> Option<i32> {
    None
}

/// Chromium's own task manager measures its pages (`OsrView::cost`).
pub fn usage(_: i32) -> Option<Usage> {
    None
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_store_that_could_not_be_deleted_is_not_called_gone() {
        let root = tempfile::tempdir().unwrap().keep();
        for dir in ["aa-1", "Lock", "Wiped"] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
        }
        assert!(engine::osr::prepare(&root).is_err());
        let said = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        for store in ["aa-1", "bb-2"] {
            let said = said.clone();
            super::DataStore::delete_persistent(store, move |gone| said.borrow_mut().push(gone));
        }
        std::fs::remove_dir_all(root).unwrap();
        assert_eq!(*said.borrow(), [false, true], "bb-2 never had a folder");
    }
}
