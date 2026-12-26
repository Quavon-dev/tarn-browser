// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the shell's page tools read from a Chromium page: its article, pictures of it and a PDF.

use serde_json::{Value, json};

use super::*;
use crate::page_scripts::{
    PipMode, SELECTED_TEXT, fetch_icon_script, icon_links_script, insert_text_script, page_text_script, picture_in_picture_script, split_address, with_address,
};
use crate::view_policy::{SNAPSHOT_MAX_SIDE, snapshot_height};

fn bytes(answer: Option<Value>) -> Option<Vec<u8>> {
    shared::decode(answer?["data"].as_str().map(str::to_owned))
}

impl OsrView {
    /// The page's article for `reader::Article::parse`, or "1" with `probe` when it has one; empty
    /// when it has none.
    pub fn article(&self, origin: &Url, probe: bool, done: impl FnOnce(String) + 'static) {
        self.run_isolated(&crate::reader::script(&origin.origin().ascii_serialization(), probe), false, done);
    }

    /// The page's pinch zoom, 1 while it is not zoomed in.
    pub fn page_scale(&self, done: impl FnOnce(f64) + 'static) {
        self.run_isolated(crate::page_scripts::PAGE_SCALE, false, move |answer| done(crate::page_scripts::page_scale(&answer)));
    }

    /// The icons the page names, as `favicon::candidates` reads them.
    pub fn icon_links(&self, origin: &Url, done: impl Fn(String) + 'static) {
        match icon_links_script(origin) {
            Some(script) => self.run_isolated(&script, false, done),
            None => done(String::new()),
        }
    }

    pub fn fetch_icon(&self, origin: &Url, urls: &[Url], max_bytes: usize, done: impl Fn(String) + 'static) {
        match fetch_icon_script(origin, urls, max_bytes) {
            Some(script) => self.run_isolated(&script, false, done),
            None => done(String::new()),
        }
    }

    /// The page's visible text with the address it was read from, while it shows `origin`'s origin;
    /// both empty otherwise.
    pub fn page_text(&self, origin: &Url, max_chars: usize, done: impl Fn(String, String) + 'static) {
        match page_text_script(origin, max_chars) {
            Some(script) => self.run_isolated(&with_address(&script), false, split_address(done)),
            None => done(String::new(), String::new()),
        }
    }

    /// The selected text with the address it was read from.
    pub fn selected_text(&self, done: impl Fn(String, String) + 'static) {
        self.run_isolated(&with_address(SELECTED_TEXT), false, split_address(done));
    }

    /// Runs an agent's snapshot, action or wait (`agent_scripts`).
    pub fn agent(&self, source: &str, done: impl FnOnce(String) + 'static) {
        self.run_isolated(source, false, done);
    }

    /// Types `text` into the page's focused field; "1" when it did.
    pub fn insert_text(&self, text: &str, done: impl FnOnce(String) + 'static) {
        self.run_isolated(&insert_text_script(text), false, done);
    }

    /// Runs as the user's gesture, which the page's video needs; answers as
    /// `page_scripts::picture_in_picture_script` does.
    pub fn picture_in_picture(&self, mode: PipMode, done: impl FnOnce(String) + 'static) {
        self.run_isolated(&picture_in_picture_script(mode), true, done);
    }

    /// The page's memory in bytes and its CPU use in percent of one core, from Chromium's own task
    /// manager; `None` until it measured the page.
    pub fn cost(&self) -> Option<(u64, f64)> {
        let tasks = task_manager_get()?;
        let task = tasks.task_id_for_browser_id(self.browser.identifier());
        let mut info = TaskInfo::default();
        let known = task >= 0 && tasks.task_info(task, Some(&mut info)) == 1;
        let memory = u64::try_from(info.memory).ok().filter(|m| known && *m > 0)?;
        Some((memory, info.cpu_usage.max(0.0)))
    }

    /// The visible page as PNG.
    pub fn snapshot_png(&self, done: impl FnOnce(Option<Vec<u8>>) + 'static) {
        let Some(host) = self.host() else { return done(None) };
        call(&host, &self.calls, "Page.captureScreenshot", json!({ "format": "png" }), move |shot| done(bytes(shot)));
    }

    /// What the page shows now, scaled to `width` CSS pixels, as PNG.
    pub fn thumbnail(&self, width: f64, done: impl FnOnce(Option<Vec<u8>>) + 'static) {
        let Some(host) = self.host() else { return done(None) };
        let calls = self.calls.clone();
        call(&host.clone(), &self.calls, "Page.getLayoutMetrics", json!({}), move |metrics| {
            let side = |name: &str| metrics.as_ref().and_then(|m| m["cssVisualViewport"][name].as_f64()).filter(|v| v.is_finite());
            let (Some(x), Some(y), Some(w), Some(h)) = (side("pageX"), side("pageY"), side("clientWidth"), side("clientHeight")) else { return done(None) };
            if w < 1. || h < 1. {
                return done(None);
            }
            let clip = json!({ "x": x, "y": y, "width": w, "height": h, "scale": width / w });
            call(&host, &calls, "Page.captureScreenshot", json!({ "format": "png", "clip": clip }), move |shot| done(bytes(shot)));
        });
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
