// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tarn extensions in the desktop shell's Chromium pages: the same worlds, gate and bridge as in
//! `chromium::tarn`, over this page's own DevTools channel.

use std::cell::RefCell;
use std::rc::Rc;

use cef::*;

use super::{OsrView, PageState};
use crate::Event;
use crate::chromium::view::tarn::{self, Channel, TarnTab};
use crate::tarn_ext::{ExtensionMenu, ExtensionView, FrameId, Gate, ScriptRun, World, WorldScripts};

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
}

impl OsrView {
    /// Gives the page its extensions, then loads `url`: the scripts and bindings are in place before
    /// its first document. Chromium answers DevTools in order, so the last answer means all are.
    pub(super) fn load_extended(&self, ext: Extended, url: &str) {
        tarn::set_gate(&*self.page, ext.gate);
        for scripts in ext.scripts {
            tarn::add(&self.page, scripts);
        }
        let (weak, link, url) = (Rc::downgrade(&self.page), self.page.link_load.get(), url.to_owned());
        let start = move |_: Option<&[u8]>| {
            let Some(page) = weak.upgrade() else { return };
            page.held.set(false);
            *page.shell_load.borrow_mut() = url::Url::parse(&url).ok();
            page.link_load.set(link);
            let frame = page.browser.borrow().as_ref().and_then(|b| b.main_frame());
            if let Some(frame) = frame {
                frame.load_url(Some(&CefString::from(url.as_str())));
            }
        };
        match self.host() {
            Some(host) => super::call_raw(&host, &self.calls, None, "Page.enable", "{}", start),
            None => start(None),
        }
    }
}

impl ExtensionView for OsrView {
    fn set_extension_gate(&self, gate: Gate) {
        tarn::set_gate(&*self.page, gate);
    }

    /// The shell draws a Chromium page's menu itself and asks the core for the entries.
    fn set_extension_menu(&self, _menu: ExtensionMenu) {}

    fn add_extension_scripts(&self, scripts: Rc<WorldScripts>) {
        tarn::add(&self.page, scripts);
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
