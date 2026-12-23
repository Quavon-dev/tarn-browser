// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the shell's page tools do in a Chromium page: picking an element, media and calls,
//! translation, saving a picture and the two-finger swipe back and forward.

use objc2::rc::Retained;
use objc2_app_kit::{NSEvent, NSEventMask, NSEventPhase, NSView};

use super::*;
use crate::menu::EventMonitor;
use crate::page_scripts::{self, MediaCommand};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwipePhase {
    Started,
    Moved,
    Ended,
}

/// The site styles' script Chromium runs in each new page, and how often it was replaced.
#[derive(Default)]
pub(super) struct Styles {
    turn: Cell<u32>,
    script: RefCell<Option<String>>,
}

/// Reports the user's two-finger scrolls over the page in `host`, without the glide after them; the
/// page gets every event as before.
pub(super) fn watch_swipes(host: &crate::Host, sink: Rc<dyn Fn(OsrEvent)>) -> Option<EventMonitor> {
    let page = host.view.clone();
    let ours = Cell::new(false);
    let over = move |e: &NSEvent| {
        let Some(content) = page.window().filter(|w| w.windowNumber() == e.windowNumber()).and_then(|w| w.contentView()) else { return false };
        // SAFETY: a main-thread read of the live content view's superview, kept for this call only.
        let Some(frame) = (unsafe { content.superview() }) else { return false };
        content.hitTest(frame.convertPoint_fromView(e.locationInWindow(), None)).is_some_and(|v: Retained<NSView>| v.isDescendantOf(&page))
    };
    EventMonitor::watching(NSEventMask::ScrollWheel, move |e| {
        let phase = e.phase();
        if phase.contains(NSEventPhase::Began) {
            ours.set(over(e));
        }
        // The glide after the fingers lift has no phase of its own.
        if !ours.get() || phase.is_empty() {
            return;
        }
        let at = if phase.contains(NSEventPhase::Began) {
            SwipePhase::Started
        } else if phase.intersects(NSEventPhase::Ended | NSEventPhase::Cancelled) {
            SwipePhase::Ended
        } else {
            SwipePhase::Moved
        };
        ours.set(at != SwipePhase::Ended);
        sink(OsrEvent::Swipe(at, e.scrollingDeltaX() as f32, e.scrollingDeltaY() as f32));
    })
}

impl OsrView {
    /// As `WebView::pick_element`; the page needs the keyboard for its Escape.
    pub fn pick_element(&self, done: impl FnOnce(String) + 'static) {
        self.set_focus(true);
        self.run_isolated(page_scripts::PICKER, false, done);
    }

    /// As `WebView::pick_rect`.
    pub fn pick_rect(&self, done: impl FnOnce(String) + 'static) {
        self.set_focus(true);
        self.run_isolated(&page_scripts::pick_rect_script(), false, done);
    }

    pub fn stop_picking(&self) {
        self.run_isolated(page_scripts::STOP_PICKING, false, |_| {});
    }

    /// Plays, pauses or seeks the media `media_state` reads, as the user's gesture.
    pub fn media_command(&self, command: MediaCommand) {
        self.run_isolated(&page_scripts::media_command_script(command), true, |_| {});
    }

    pub fn meet_chat(&self, done: impl FnOnce(String) + 'static) {
        self.run_isolated(&page_scripts::meet_chat_script(), false, done);
    }

    pub fn meet_send(&self, text: &str, done: impl FnOnce(String) + 'static) {
        self.run_isolated(&page_scripts::meet_send_script(text), true, done);
    }

    pub fn translation_step(&self, step: &crate::translation::Step, done: impl FnOnce(String) + 'static) {
        self.run_isolated(&step.script(), false, done);
    }

    /// Which way the sideways scroll under way may leave the page (`page_scripts::SWIPE_PROBE`).
    pub fn may_swipe(&self, done: impl FnOnce(String) + 'static) {
        self.run_isolated(page_scripts::SWIPE_PROBE, false, done);
    }

    /// Saves `url`, such as a picture of the page, into Downloads through the page's own download
    /// checks; false for an address nothing may be saved from.
    pub fn download(&self, url: &Url) -> bool {
        let (Some(host), Some(shield)) = (self.host(), filter::shield_for(&self.page.seat.profile)) else { return false };
        let site = (shield.site_for)(url);
        let https_only = site.level.policy().https_only;
        let mut url = url.clone();
        if nav_policy::upgrades_to_https(&url, https_only) {
            let _ = url.set_scheme("https");
        }
        if !crate::tarn_ext::download_hop_allowed(&url, https_only, site) {
            return false;
        }
        downloads::shell_started(self.id, url.as_str(), https_only);
        host.start_download(Some(&CefString::from(url.as_str())));
        true
    }

    /// Runs the profile's site styles (`page_scripts::site_styles_script`) in every page this view
    /// shows, in a world the page's own script cannot see, in place of the ones before.
    pub fn set_styles(&self, script: Option<&str>) {
        let Some(host) = self.host() else { return };
        fn forget(host: &BrowserHost, calls: &Rc<Calls>, id: String) {
            call(host, calls, "Page.removeScriptToEvaluateOnNewDocument", serde_json::json!({ "identifier": id }), |_| {});
        }
        let turn = self.styles.turn.get() + 1;
        self.styles.turn.set(turn);
        if let Some(old) = self.styles.script.take() {
            forget(&host, &self.calls, old);
        }
        let Some(script) = script else { return self.run_isolated(page_scripts::REMOVE_SITE_STYLES, false, |_| {}) };
        call(&host, &self.calls, "Page.enable", serde_json::json!({}), |_| {});
        let params = serde_json::json!({ "source": script, "worldName": "tarn", "runImmediately": true });
        let (styles, calls, again) = (self.styles.clone(), Rc::downgrade(&self.calls), host.clone());
        call(&host, &self.calls, "Page.addScriptToEvaluateOnNewDocument", params, move |added| {
            let Some(id) = added.as_ref().and_then(|a| a["identifier"].as_str()).map(str::to_owned) else { return };
            // Another script took this one's place before its id was known.
            match calls.upgrade().filter(|_| styles.turn.get() != turn) {
                Some(calls) => forget(&again, &calls, id),
                None => *styles.script.borrow_mut() = Some(id),
            }
        });
    }
}
