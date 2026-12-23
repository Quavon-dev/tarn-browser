// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the shell's page tools read from a Chromium page: its article, pictures of it and a PDF.

use std::collections::HashSet;

use serde_json::{Value, json};

use super::*;
use crate::chromium::jar;
use crate::page_scripts::{PipMode, picture_in_picture_script};
use crate::view_policy::{SNAPSHOT_MAX_SIDE, snapshot_height};

fn bytes(answer: Option<Value>) -> Option<Vec<u8>> {
    view::decode(answer?["data"].as_str().map(str::to_owned))
}

impl OsrView {
    /// The page's article for `reader::Article::parse`; empty when it has none.
    pub fn article(&self, origin: &Url, done: impl FnOnce(String) + 'static) {
        self.run_isolated(&crate::reader::script(&origin.origin().ascii_serialization(), false), false, done);
    }

    /// The user's own command, so the page's video gets the gesture it needs; answers as
    /// `page_scripts::picture_in_picture_script` does.
    pub fn picture_in_picture(&self, done: impl FnOnce(String) + 'static) {
        self.run_isolated(&picture_in_picture_script(PipMode::Toggle), true, done);
    }

    /// The visible page as PNG.
    pub fn snapshot_png(&self, done: impl FnOnce(Option<Vec<u8>>) + 'static) {
        let Some(host) = self.host() else { return done(None) };
        call(&host, &self.calls, "Page.captureScreenshot", json!({ "format": "png" }), move |shot| done(bytes(shot)));
    }

    /// The whole document as PNG, cut to `SNAPSHOT_MAX_SIDE` and `SNAPSHOT_MAX_PIXELS`.
    pub fn snapshot_full(&self, done: impl FnOnce(Option<Vec<u8>>) + 'static) {
        let Some(host) = self.host() else { return done(None) };
        let calls = self.calls.clone();
        call(&host.clone(), &self.calls, "Page.getLayoutMetrics", json!({}), move |metrics| {
            let number = |of: &str, side: &str| metrics.as_ref().and_then(|m| m[of][side].as_f64()).filter(|v| *v >= 1.);
            let scale = number("contentSize", "width").zip(number("cssContentSize", "width")).map_or(1., |(device, css)| device / css);
            let sides = number("cssContentSize", "width").zip(number("cssContentSize", "height"));
            let size = sides.map(|(w, h)| (w.min(SNAPSHOT_MAX_SIDE), h.min(SNAPSHOT_MAX_SIDE))).and_then(|(w, h)| Some((w, snapshot_height(w, h, scale)?)));
            let Some((width, height)) = size else { return done(None) };
            let clip = json!({ "x": 0, "y": 0, "width": width, "height": height, "scale": 1 });
            let params = json!({ "format": "png", "captureBeyondViewport": true, "clip": clip });
            call(&host, &calls, "Page.captureScreenshot", params, move |shot| done(bytes(shot)));
        });
    }

    /// The page printed to PDF.
    pub fn pdf(&self, done: impl FnOnce(Option<Vec<u8>>) + 'static) {
        let Some(host) = self.host() else { return done(None) };
        call(&host, &self.calls, "Page.printToPDF", json!({ "printBackground": true }), move |pdf| done(bytes(pdf)));
    }
}

/// Writes cookies from another browser into Chromium's jar under the same rules as
/// `DataStore::import_cookies`: what Tarn already holds wins.
pub fn import_cookies(cookies: Vec<crate::cookies::Cookie>, now: i64) {
    if !STARTED.load(Ordering::Relaxed) {
        return;
    }
    let manager = cookie_manager_get_global_manager(None);
    jar::visit(manager.clone(), HashSet::new(), move |existing| {
        let (Some(existing), Some(manager)) = (existing, manager) else { return };
        for cookie in crate::cookies::admit_imported(cookies, &existing, now).0 {
            manager.set_cookie(Some(&jar::url(&cookie)), Some(&jar::to_cef(&cookie)), None);
        }
    });
}
