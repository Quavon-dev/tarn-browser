// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the Mac's own engine and system give the shell. `native_chromium.rs` holds the same names
//! for Linux and Windows, where every page runs in Chromium.

use std::cell::RefCell;
use std::rc::{Rc, Weak};
use std::time::Instant;

pub use engine::extends_background as system_glass;
use engine::lifecycle;
pub use engine::menu::{EventMonitor, bring_all_to_front, natural_scrolling};
pub use engine::share::qr_code;
pub use engine::translation::{language_name, preferred_languages, supported as translates, translate};
pub use engine::{
    DataStore, ExtensionPage, FilterLists, Host, Popup, WebView, app_active, app_icon_png, extensions, input_idle, is_default_browser, make_default_browser,
    open_external, reveal_in_finder, screenshot_location, shift_held, speech,
};

/// Plays on the trackpad under the user's fingers; one without haptics plays nothing.
pub fn tap(kind: browser_core::haptics::Kind) {
    use browser_core::haptics::Kind;
    use platform::haptics::{Pattern, play};
    play(match kind {
        Kind::Selection => Pattern::Alignment,
        Kind::Error => Pattern::LevelChange,
        Kind::Light | Kind::Medium | Kind::Success => Pattern::Generic,
    });
}

/// The system's calendar, read only and after its own permission prompt (threat model S36).
pub mod calendar {
    use browser_core::calendar::{Access, Event, today};
    use platform::calendar as system;
    pub use platform::calendar::{request, utc_offset};

    pub fn access() -> Access {
        match system::access() {
            system::Access::Unasked => Access::Unasked,
            system::Access::Granted => Access::Granted,
            system::Access::Denied => Access::Denied,
            system::Access::Unavailable => Access::Unavailable,
        }
    }

    /// Today's events. Blocks: called off the main thread.
    pub fn events(now: i64) -> Vec<Event> {
        let (from, to) = today(now, utc_offset);
        let own = |e: system::Event| Event { title: e.title, start: e.start, end: e.end, all_day: e.all_day, location: e.location, url: e.url, notes: e.notes };
        system::events(from, to).into_iter().map(own).collect()
    }
}

const ORIGINAL_ICON: &[u8] = include_bytes!("../../packaging/Tarn-original.icns");

/// Shows the original mark, or Tarn's own, as the app's icon while it runs.
pub fn show_logo(original: bool) {
    engine::menu::set_app_icon(original.then_some(ORIGINAL_ICON));
}

/// Whether the system asks the owner before a certificate is trusted.
pub const ASKS_OWNER: bool = true;
/// Which engines show pages, and whether the shell draws WebKit's itself.
pub const WEBKIT: bool = true;
pub const CHROMIUM: bool = true;
pub const DRAWN: bool = false;
pub const PAUSES: bool = true;
/// Whether the user can trust a certificate the engine refused (S7).
pub const CERT_EXCEPTIONS: bool = true;

/// Gives the menu bar's entries their pictures; `icons` are the sites' by host.
pub fn picture_menus(menus: &[(String, Vec<crate::menubar::Mark>)], icons: &std::collections::HashMap<String, Vec<u8>>) {
    use crate::menubar::Picture;
    use engine::menu::{Image, Mark, decorate};
    for (menu, marks) in menus {
        let marks: Vec<Mark> = marks
            .iter()
            .map(|m| {
                let image = m.picture.as_ref().map(|p| match p {
                    Picture::Site(host) => {
                        let icon = icons.get(host.trim_start_matches("www.")).or_else(|| icons.get(host));
                        icon.map_or(Image::Symbol("globe"), |png| Image::Png(png.clone()))
                    }
                    Picture::Folder => Image::Symbol("folder"),
                    Picture::Dot(rgb) => Image::Dot(*rgb),
                });
                Mark { title: m.title.clone(), image, checked: m.checked }
            })
            .collect();
        decorate(menu, &marks);
    }
}

/// Asks the owner over `page`'s window; without a window the answer is no.
pub fn confirm_owner(page: Option<&rune::NativeView>, reason: &str, done: impl FnOnce(bool) + Send + 'static) {
    match page {
        Some(page) => engine::confirm_owner(page, reason, done),
        None => done(false),
    }
}

/// What texts call the device Tarn runs on, and the place files are shown in.
pub const DEVICE: &str = "this Mac";
pub const SHOW_FILE: &str = "Show in Finder";

/// A WebKit page, which the caller shows once it is laid out.
pub fn web_view(
    host: &Host,
    data: &DataStore,
    level: shield::ShieldLevel,
    features: engine::Features,
    site_for: engine::SiteFor,
    sink: std::rc::Rc<dyn Fn(engine::Event)>,
) -> Option<WebView> {
    Some(WebView::new(host, data, level, features, false, site_for, sink))
}

/// A page of WebKit's that the shell draws: none, its view shows it.
pub fn drawn_page(_: &Rc<WebView>) -> Option<Rc<dyn crate::web::Drawn>> {
    None
}

/// Holds a view nobody sees to its caller's `gate`, without downloads and passkeys.
pub fn keep_hidden(view: &WebView, gate: engine::agent_scripts::Gate, _: &url::Url) {
    view.set_agent_gate(Some(gate));
    view.refuse_downloads();
    view.set_passkeys(false);
}

/// Has the pages of `data` follow the profile's stored choices, which its store holds here.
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
pub fn pump() {}
pub fn close_retired(_: &crate::state::Core) {}
pub fn wake_with(_: rune::Waker) {}
/// WebKit itself ties a pop-up to the page that opened it.
pub fn opened_by(_: &WebView, _: &WebView) {}

pub use engine::Host as PageHost;

/// Where the pointer is in the window `slot` is in.
pub fn pointer(slot: &rune::NativeView) -> Option<(f32, f32)> {
    let (x, y) = Host::from_window(slot)?.pointer()?;
    Some((x as f32, y as f32))
}

/// The window that can hold an extension's own page: that of the first of `slots` in one.
pub fn page_host<'a>(mut slots: impl Iterator<Item = &'a rune::NativeView>) -> Option<PageHost> {
    slots.find(|s| s.in_window()).and_then(Host::from_window)
}

/// Whether an extension's own pages can read the servers the user grants them.
pub const PAGE_SERVERS: bool = true;

/// The page where the shell draws it itself: never, WebKit's view shows it.
pub fn drawn(_: &ExtensionPage) -> Option<Rc<dyn crate::web::OwnPage>> {
    None
}

/// A Chromium page as a view of its own.
pub fn native_page(host: &Host, opening: engine::osr::Opening) -> Option<engine::osr::OsrView> {
    engine::osr::OsrView::new_native(host, opening)
}

thread_local! {
    /// Every WebKit view of a page, in whichever window.
    static VIEWS: RefCell<Vec<Weak<WebView>>> = const { RefCell::new(Vec::new()) };
}

fn site(view: &WebView) -> Option<String> {
    view.url().as_ref().and_then(browser_core::agent::site_of)
}

pub fn page_opened(view: &Rc<WebView>) {
    VIEWS.with_borrow_mut(|views| {
        views.retain(|v| v.strong_count() > 0);
        views.push(Rc::downgrade(view));
    });
}

/// The menu bar's entries of these `titles` get their keys before the page. Installed once for the app.
pub fn shortcuts_first(titles: Vec<&'static str>) {
    thread_local! {
        static MONITOR: RefCell<Option<EventMonitor>> = const { RefCell::new(None) };
    }
    let pages = || VIEWS.with_borrow(|views| views.iter().filter_map(Weak::upgrade).collect::<Vec<_>>());
    MONITOR.set(engine::menu::shortcuts_before(
        move |focused| pages().iter().any(|v| v.holds(focused)) || engine::osr::holds(focused),
        move |title| titles.contains(&title),
    ));
}

/// Ends the page process of a view that is about to go if it keeps running a loop: WebKit can leave
/// one behind that ignores the view going away. Not while a view of the same site lives, as the
/// process may host that site's workers.
pub fn page_left(view: &Rc<WebView>) {
    let Some(pid) = view.process_id() else { return };
    let (Some(started), Some(before)) = (platform::memory::started(pid), platform::memory::usage(pid)) else { return };
    let (gone, site_, since) = (Rc::downgrade(view), site(view), Instant::now());
    engine::chromium::after(lifecycle::STUCK_WAIT, move || {
        let shares = |v: Rc<WebView>| v.process_id() == Some(pid) || site_.is_some() && site(&v) == site_;
        let in_use = gone.strong_count() > 0 || VIEWS.with_borrow(|views| views.iter().filter_map(Weak::upgrade).any(shares));
        let page = platform::memory::executable(pid).is_some_and(|e| lifecycle::web_content(&e));
        let Some(after) = platform::memory::usage(pid) else { return };
        if lifecycle::should_end(before.cpu_ns, after.cpu_ns, since.elapsed(), platform::memory::started(pid) == Some(started), page, in_use) {
            platform::memory::kill(pid);
        }
    });
}

pub fn usage(pid: i32) -> Option<browser_core::memory::Usage> {
    platform::memory::usage(pid).map(|u| browser_core::memory::Usage { footprint: u.footprint, cpu_ns: u.cpu_ns })
}

/// The process a Chromium page runs in, once it reported itself.
pub fn renderer(view: &engine::osr::OsrView) -> Option<i32> {
    view.process_id()
}

/// The seat a store of WebKit's has in Chromium: none, which keeps its data beside it.
pub fn seat(_: &DataStore) -> Option<engine::osr::Seat> {
    None
}

/// Revokes the vaults at once and deletes them from the Keychain off the main thread.
pub fn purge_vaults(vaults: Vec<String>) {
    vaults.iter().for_each(|vault| engine::passwords::retire(vault));
    std::thread::spawn(move || {
        if let Some(store) = crate::own::data_dir().and_then(|dir| store::Store::open(&dir).ok()) {
            browser_core::passwords::purge(&store, &vaults, engine::passwords::purge);
        }
    });
}

pub fn modifier_held(_: &rune::Tx) -> bool {
    engine::modifier_held()
}
