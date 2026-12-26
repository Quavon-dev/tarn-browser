// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the shell's page tools do in a Chromium page: picking an element, media and calls,
//! translation and saving a picture.

use super::*;
use crate::page_scripts::{self, MediaCommand};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwipePhase {
    Started,
    Moved,
    Ended,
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
    /// checks; `started` gets the download's id once it saves, or why it did not.
    pub fn download(&self, url: &Url, name: Option<&str>, started: impl FnOnce(Result<u64, String>) + 'static) {
        let (Some(host), Some(shield)) = (self.host(), filter::shield_for(&self.page.seat.profile)) else {
            return started(Err("The tab is not ready to download.".into()));
        };
        let site = (shield.site_for)(url);
        let https_only = site.level.policy().https_only;
        let mut url = url.clone();
        if nav_policy::upgrades_to_https(&url, https_only) {
            let _ = url.set_scheme("https");
        }
        if !crate::tarn_ext::download_hop_allowed(&url, https_only, site) {
            return started(Err("This address cannot be downloaded.".into()));
        }
        let Some(request) = request_create() else {
            return started(Err("The tab is not ready to download.".into()));
        };
        request.set_url(Some(&CefString::from(url.as_str())));
        let url = CefString::from(&request.url()).to_string();
        downloads::shell_started(self.id, &url, https_only);
        self.page.shell_downloads.borrow_mut().push((downloads::without_fragment(&url).to_owned(), crate::downloads::Requested::new(name, started)));
        host.start_download(Some(&CefString::from(url.as_str())));
    }

    /// Runs the profile's site styles (`page_scripts::site_styles_script`) in every page this view
    /// shows, in a world the page's own script cannot see, in place of the ones before.
    pub fn set_styles(&self, script: Option<&str>) {
        let Some(host) = self.host().filter(|_| !self.page.lockdown) else { return };
        if script.is_none() {
            self.run_isolated(page_scripts::REMOVE_SITE_STYLES, false, |_| {});
        }
        let params = script.map(|source| serde_json::json!({ "source": source, "worldName": "tarn", "runImmediately": true }));
        self.styles.replace(&host, &self.calls, params);
    }
}
