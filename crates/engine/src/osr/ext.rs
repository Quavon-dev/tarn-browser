// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tarn extensions in the desktop shell's Chromium pages: the same worlds, gate and bridge as in
//! `chromium::tarn`, over this page's own DevTools channel, and an install's own pages.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::time::Duration;

use cef::*;
use shield::ShieldLevel;
use url::Url;

use super::{By, Cursor, Opening, OsrEvent, OsrView, PageState, Rules, Seat, wake};
use crate::Event;
use crate::chromium::tarn::{self, Channel, TarnTab};
use crate::page_scripts;
use crate::tarn_ext::{ExtensionMenu, ExtensionView, FrameId, Gate, PageSpec, SCHEME, ScriptRun, World, WorldScripts};

/// What a page of a profile with extensions is made with, so its first document has them too.
pub struct Extended {
    pub gate: Gate,
    pub scripts: Vec<Rc<WorldScripts>>,
}

impl Channel for PageState {
    fn tarn(&self) -> &RefCell<TarnTab> {
        &self.tarn
    }

    fn browser_host(&self) -> Option<BrowserHost> {
        self.browser.borrow().as_ref()?.host()
    }

    fn event(&self, event: Event) {
        self.emit(event);
    }

    fn send(&self, host: &BrowserHost, session: Option<&str>, method: &str, params: &str, reply: Box<dyn FnOnce(Option<Value>)>) {
        let parsed = |raw: Option<&[u8]>| raw.and_then(|r| parse_json_buffer(Some(r), JsonParserOptions::default()));
        super::call_raw(host, &self.calls, session, method, params, move |raw| reply(parsed(raw)));
    }

    fn ended(&self, sessions: &[Option<String>]) {
        self.calls.end_sessions(sessions);
    }
}

/// None of it reaches a Lockdown page.
impl ExtensionView for OsrView {
    fn set_extension_gate(&self, gate: Gate) {
        if !self.page.lockdown {
            tarn::set_gate(&*self.page, gate);
        }
    }

    /// The shell draws a Chromium page's menu itself and asks the core for the entries.
    fn set_extension_menu(&self, _menu: ExtensionMenu) {}

    fn add_extension_scripts(&self, scripts: Rc<WorldScripts>) {
        if !self.page.lockdown {
            tarn::add(&self.page, scripts);
        }
    }

    fn remove_extension_scripts(&self, world: &World) {
        tarn::remove(&self.page, world);
    }

    fn post_extension_message(&self, world: &World, frame: Option<FrameId>, json: &str) {
        tarn::post(&self.page, world, frame, json);
    }

    fn run_extension_script(&self, world: &World, run: &ScriptRun, request: u64) {
        tarn::run(&self.page, world, run, request);
    }
}

/// A popup's size in points until its page was measured.
const POPUP_SIZE: (f32, f32) = (360.0, 480.0);

struct Shown {
    popup: Cell<bool>,
    size: Cell<(f32, f32)>,
    cursor: Cell<Cursor>,
}

/// One of an install's own pages (`tarn_ext::PageKind`), drawn by the shell where it shows it. It
/// loads only the install's `tarn-extension://` origin and tells the shell only of messages, of
/// links for new tabs and of its end; every question it raises is declined.
pub struct ExtensionPage {
    view: Rc<OsrView>,
    origin: String,
    shown: Rc<Shown>,
}

impl ExtensionPage {
    /// `closed` runs when the page closes itself or its process ends. A Lockdown `level` makes no
    /// page, and neither does a seat that is not ready.
    pub fn new(seat: Seat, level: ShieldLevel, spec: PageSpec, sink: Rc<dyn Fn(Event)>, closed: Rc<dyn Fn()>) -> Option<Self> {
        if level == ShieldLevel::Lockdown {
            return None;
        }
        let origin = spec.origin.clone();
        let shown = Rc::new(Shown { popup: Cell::default(), size: Cell::new(POPUP_SIZE), cursor: Cell::default() });
        let page = Rc::new(RefCell::new(Weak::<OsrView>::new()));
        let (measured, seen) = (page.clone(), shown.clone());
        let hear = move |event| match event {
            OsrEvent::Engine(event @ (Event::ExtensionMessage { .. } | Event::OpenTab { .. })) => sink(event),
            OsrEvent::Engine(Event::Closed | Event::ContentProcessTerminated) => closed(),
            OsrEvent::Loading { loading: false, .. } => fit(&measured.borrow(), &seen),
            OsrEvent::Cursor(cursor) => {
                seen.cursor.set(cursor);
                wake();
            }
            _ => {}
        };
        let rules = Rules { refuse_downloads: true, refuse_passkeys: true, ..Default::default() };
        let opening = Opening { seat, url: "about:blank", by: By::User, size: POPUP_SIZE, ext: None, rules, sink: Rc::new(hear), downloads: Rc::new(|_| {}) };
        let view = Rc::new(OsrView::own_page(opening, spec)?);
        page.replace(Rc::downgrade(&view));
        view.set_hidden(true);
        Some(ExtensionPage { view, origin, shown })
    }

    /// Loads one of the install's pages; nothing else loads.
    pub fn load(&self, url: &Url) {
        if url.scheme() == SCHEME && url.host_str() == Some(self.origin.as_str()) {
            self.view.load(url.as_str());
        }
    }

    pub fn post(&self, json: &str) {
        let world = self.view.page.tarn.borrow().page.as_ref().map(|spec| spec.world.clone());
        if let Some(world) = world {
            tarn::post(&self.view.page, &world, None, json);
        }
    }

    /// Shows the page, as a `popup` sized to its document (`popup_size`), or hides it.
    pub fn show(&self, visible: bool, popup: bool) {
        self.view.set_hidden(!visible);
        if visible && popup && !self.shown.popup.replace(true) {
            fit(&Rc::downgrade(&self.view), &self.shown);
        }
    }

    pub fn popup_size(&self) -> (f32, f32) {
        self.shown.size.get()
    }

    pub fn cursor(&self) -> Cursor {
        self.shown.cursor.get()
    }

    pub fn view(&self) -> &Rc<OsrView> {
        &self.view
    }
}

/// Sizes a popup to its document, now and again once the page's own script has drawn it.
fn fit(page: &Weak<OsrView>, shown: &Rc<Shown>) {
    if !shown.popup.get() {
        return;
    }
    for delay in [0, 300] {
        let (page, shown) = (page.clone(), shown.clone());
        crate::chromium::after(Duration::from_millis(delay), move || {
            let Some(page) = page.upgrade() else { return };
            page.run_isolated(page_scripts::POPUP_SIZE_SCRIPT, false, move |answer| {
                if let Some((width, height)) = page_scripts::popup_size(&answer) {
                    shown.size.set((width as f32, height as f32));
                    wake();
                }
            });
        });
    }
}
