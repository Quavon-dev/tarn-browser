// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the shell's page tools read from a Chromium page: its article, pictures of it and a PDF.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use image::imageops::{FilterType, resize};
use image::{ImageBuffer, ImageFormat, Rgba};
use serde_json::{Value, json};

use super::*;
use crate::page_scripts::{
    PipMode, SELECTED_TEXT, fetch_icon_script, icon_links_script, insert_text_script, page_text_script, picture_in_picture_script, split_address, with_address,
};
use crate::still;
use crate::view_policy::{SNAPSHOT_MAX_SIDE, snapshot_height};

fn bytes(answer: Option<Value>) -> Option<Vec<u8>> {
    shared::decode(answer?["data"].as_str().map(str::to_owned))
}

type Picture = Option<Vec<u8>>;
type Shrinking = (mpsc::Receiver<Picture>, Box<dyn FnOnce(Picture)>);

thread_local! {
    /// Pictures being made smaller, and who waits for each.
    static SHRINKING: RefCell<Vec<Shrinking>> = RefCell::default();
}

/// Makes a small picture on a thread of its own: a whole page's holds up a frame. `done` hears of it in a
/// later `pump`.
fn shrink(make: impl FnOnce() -> Picture + Send + 'static, done: impl FnOnce(Picture) + 'static) {
    let (tell, small) = mpsc::channel();
    SHRINKING.with_borrow_mut(|all| all.push((small, Box::new(done))));
    std::thread::spawn(move || {
        tell.send(make()).ok();
        wake();
    });
}

fn shrunk(answer: &[u8], wide: u32) -> Picture {
    let answer: Value = serde_json::from_slice(answer).ok()?;
    still::shrunk(STANDARD.decode(answer["data"].as_str()?).ok()?, (wide, u32::MAX))
}

/// A frame over white, as a page without a ground of its own is drawn, at most `wide` pixels wide, as PNG.
fn small(frame: &PageFrame, wide: u32) -> Picture {
    let whole = ImageBuffer::<Rgba<u8>, _>::from_raw(frame.width, frame.height, &frame.rgba[..])?;
    let wide = wide.clamp(1, frame.width);
    let high = (u64::from(frame.height) * u64::from(wide)).div_ceil(u64::from(frame.width)) as u32;
    let mut picture = resize(&whole, wide, high, FilterType::Triangle);
    for Rgba([r, g, b, a]) in picture.pixels_mut() {
        for c in [r, g, b] {
            *c = c.saturating_add(255 - *a);
        }
        *a = 255;
    }
    let mut png = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut png, ImageFormat::Png).ok()?;
    Some(png.into_inner())
}

pub(super) fn hand_on_pictures() {
    let mut ready = Vec::new();
    SHRINKING.with_borrow_mut(|all| {
        for (small, done) in std::mem::take(all) {
            match small.try_recv() {
                Err(mpsc::TryRecvError::Empty) => all.push((small, done)),
                told => ready.push((told.ok().flatten(), done)),
            }
        }
    });
    ready.into_iter().for_each(|(picture, done)| done(picture));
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

    /// What the page shows now, `width` points wide, as PNG. Chromium would scale the page itself for a
    /// smaller picture, and one hidden meanwhile stays that small.
    pub fn thumbnail(&self, width: f64, done: impl FnOnce(Option<Vec<u8>>) + 'static) {
        let Some(host) = self.host() else { return done(None) };
        let wide = (width * f64::from(self.shape.scale.get())).round() as u32;
        let params = json!({ "format": "png", "optimizeForSpeed": true }).to_string();
        call_raw(&host, &self.calls, None, "Page.captureScreenshot", &params, move |answer| match answer {
            Some(answer) => {
                let answer = answer.to_vec();
                shrink(move || shrunk(&answer, wide), done)
            }
            None => done(None),
        });
    }

    /// As `thumbnail`, from the last frame the page painted where there is one: the page itself is not asked,
    /// which would hold up the window's thread.
    pub fn last_picture(&self, width: f64, done: impl FnOnce(Option<Vec<u8>>) + 'static) {
        let Some(frame) = self.page.layers.borrow().view.clone() else { return self.thumbnail(width, done) };
        let wide = (width * f64::from(self.shape.scale.get())).round() as u32;
        shrink(move || small(&frame, wide), done);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_made_smaller_off_the_thread_that_asked_and_handed_on_there() {
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbaImage::new(40, 20).write_to(&mut png, image::ImageFormat::Png).unwrap();
        let answer = json!({ "data": STANDARD.encode(png.get_ref()) });
        let told = Rc::new(RefCell::new(Vec::new()));
        for answer in [answer.to_string(), "{}".into()] {
            let told = told.clone();
            shrink(move || shrunk(answer.as_bytes(), 10), move |small| told.borrow_mut().push(small));
        }
        assert!(told.borrow().is_empty(), "nothing before the next pump");
        let until = Instant::now() + Duration::from_secs(20);
        while told.borrow().len() < 2 && Instant::now() < until {
            hand_on_pictures();
            std::thread::sleep(Duration::from_millis(1));
        }
        let told = told.take();
        assert_eq!((told.len(), told.iter().flatten().count()), (2, 1));
        let small = image::load_from_memory(told.iter().flatten().next().unwrap()).unwrap();
        assert_eq!((small.width(), small.height()), (10, 5));
    }

    #[test]
    fn a_kept_frame_becomes_a_small_picture_over_white() {
        let frame = |px: [u8; 4]| PageFrame { width: 40, height: 20, rgba: px.repeat(800).into() };
        let picture = |px, wide| image::load_from_memory(&small(&frame(px), wide).unwrap()).unwrap().into_rgba8();
        for (px, seen) in [([0; 4], [255; 4]), ([10, 20, 30, 255], [10, 20, 30, 255]), ([0, 0, 0, 100], [155, 155, 155, 255])] {
            let picture = picture(px, 10);
            assert_eq!((picture.dimensions(), picture.get_pixel(5, 2).0), ((10, 5), seen));
        }
        assert_eq!(picture([0; 4], 100).dimensions(), (40, 20), "never made larger");
    }
}
