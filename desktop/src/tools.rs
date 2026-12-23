//! What a page offers besides itself: reading its article, pictures and a PDF of it, picture in
//! picture, sharing it and opening a file from disk.

use std::cell::Cell;
use std::collections::HashMap;

use browser_core::capture;
use browser_core::tabs::TabKey;
use engine::page_scripts::PipMode;
use engine::reader::{Article, Block};
use engine::view_policy::SnapshotArea;
use rune::{Color, Cursor, Drag, El, FileDialogOptions, Phase, Pixels, ScrollSpec, TextStyle, Tx, col, el, row, spacer, text};
use store::Id;
use url::Url;

use crate::design::{Palette, radius, size, space, text as type_};
use crate::icons::glyph;
use crate::library::view::pill;
use crate::state::{State, now};
use crate::web::Msg;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shot {
    Visible,
    /// The visible page, held still so the user can drag out a part of it.
    Area,
    FullPage,
    Pdf,
}

/// The page a tool was asked for; its tab may show another once the answer comes.
#[derive(Clone)]
pub struct Asked {
    profile: Id,
    url: String,
    title: String,
    at: i64,
}

pub enum Answer {
    Article(Asked, String),
    Pip(String),
    Shot(Shot, Asked, Option<Vec<u8>>),
}

struct Reader {
    key: TabKey,
    url: String,
    article: Article,
}

/// A still of the page and the part of it dragged out so far, in points.
struct Still {
    key: TabKey,
    asked: Asked,
    pixels: Pixels,
    image: (u32, u32, Vec<u8>),
    shown: Cell<(f32, f32)>,
    drag: Option<([f32; 2], [f32; 2])>,
}

#[derive(Default)]
pub struct Tools {
    reader: Option<Reader>,
    still: Option<Still>,
    /// A picture on its way to the clipboard, which takes a `Tx`.
    copy: Option<Vec<u8>>,
    /// Files the user picked, by the tab showing them: only these load from disk.
    files: HashMap<TabKey, Url>,
}

const READER_SIZES: [f32; 5] = [15.0, 17.0, 19.0, 22.0, 25.0];
const READER_SIZE: &str = "desktop.reader_size";

/// Only a web address means something on another device.
pub fn web_link(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

/// The part `[x, y, width, height]` of an RGBA picture, as PNG.
fn crop((w, h, rgba): &(u32, u32, Vec<u8>), [x, y, cw, ch]: [f64; 4]) -> Option<Vec<u8>> {
    let (left, top) = ((x.round() as u32).min(*w), (y.round() as u32).min(*h));
    let (cw, ch) = ((cw.round() as u32).min(w - left), (ch.round() as u32).min(h - top));
    let row = |y: u32| {
        let start = (y as usize * *w as usize + left as usize) * 4;
        rgba.get(start..start + cw as usize * 4)
    };
    let cut: Vec<u8> = (top..top + ch).map(row).collect::<Option<Vec<_>>>()?.concat();
    rune::image::encode_png_rgba8(cw, ch, &cut).ok()
}

impl State {
    /// The shown tab's page, and what to send an answer about it with.
    fn asked(&self) -> Option<(TabKey, Asked)> {
        let key = self.model.active?;
        let t = self.model.tab(key)?;
        Some((key, Asked { profile: self.profile_of(key)?.1, url: t.url.clone(), title: t.title.clone(), at: now() }))
    }

    /// Whether the shown page is covered by its article or by a still of it.
    fn covers(&self, key: TabKey, url: &str) -> bool {
        self.model.active == Some(key) && self.model.tab(key).is_some_and(|t| t.url == url)
    }

    pub fn reading(&self) -> bool {
        self.tools.reader.as_ref().is_some_and(|r| self.covers(r.key, &r.url))
    }

    /// Closes the reader or the still over the page; whether one was open.
    pub fn close_tools(&mut self) -> bool {
        let open = self.reading() || self.tools.still.as_ref().is_some_and(|a| self.covers(a.key, &a.asked.url));
        self.tools.reader = None;
        self.tools.still = None;
        open
    }

    pub fn toggle_reader(&mut self) {
        if self.reading() {
            self.tools.reader = None;
            return;
        }
        let Some((key, asked)) = self.asked() else { return };
        let (Some(page), Ok(url)) = (self.pages.get(&key), Url::parse(&asked.url)) else { return };
        let send = self.engine.sink(key, Msg::Tool);
        let done = move |json: String| send(Answer::Article(asked.clone(), json));
        if let Some(v) = page.osr() {
            v.article(&url, done);
        } else if let Some(v) = page.webkit() {
            v.article(&url, false, done);
        }
    }

    pub fn picture_in_picture(&mut self) {
        let Some((key, _)) = self.asked() else { return };
        let Some(page) = self.pages.get(&key) else { return };
        let send = self.engine.sink(key, Msg::Tool);
        let done = move |answer: String| send(Answer::Pip(answer));
        if let Some(v) = page.osr() {
            v.picture_in_picture(done);
        } else if let Some(v) = page.webkit() {
            v.picture_in_picture(PipMode::Toggle, done);
        }
    }

    pub fn capture(&mut self, shot: Shot) {
        let Some((key, asked)) = self.asked() else { return };
        let Some(page) = self.pages.get(&key) else { return };
        let send = self.engine.sink(key, Msg::Tool);
        let done = move |bytes: Option<Vec<u8>>| send(Answer::Shot(shot, asked.clone(), bytes));
        if let Some(v) = page.osr() {
            match shot {
                Shot::Visible | Shot::Area => v.snapshot_png(done),
                Shot::FullPage => v.snapshot_full(done),
                Shot::Pdf => v.pdf(done),
            }
        } else if let Some(v) = page.webkit() {
            match shot {
                Shot::Visible | Shot::Area => v.snapshot_png(None, done),
                Shot::FullPage => v.snapshot_rect(SnapshotArea::FullPage, done),
                Shot::Pdf => v.pdf(done),
            }
        }
    }

    pub fn tool_answer(&mut self, key: TabKey, answer: Answer) {
        match answer {
            Answer::Article(asked, _) if !self.covers(key, &asked.url) => {}
            Answer::Article(asked, json) => match Article::parse(&json) {
                Some(article) => {
                    self.close_overlays();
                    self.tools.reader = Some(Reader { key, url: asked.url, article });
                }
                None => self.show_toast("No article found on this page"),
            },
            Answer::Pip(answer) => match answer.as_str() {
                "none" => self.show_toast("This page has no video"),
                "pip" | "open" | "exit" => {}
                _ => self.show_toast("This video cannot play in Picture in Picture"),
            },
            Answer::Shot(Shot::Area, asked, bytes) => {
                let image = bytes.and_then(|b| rune::image::png_rgba_bytes(&b));
                let Some(image) = image else { return self.show_toast("The page could not be captured") };
                if self.covers(key, &asked.url) {
                    self.close_overlays();
                    let pixels = Pixels::from_rgba(image.0, image.1, image.2.clone());
                    self.tools.still = Some(Still { key, asked, pixels, image, shown: Cell::default(), drag: None });
                }
            }
            Answer::Shot(shot, asked, bytes) => self.save_capture(key.private, shot, asked, bytes),
        }
    }

    /// Saves a capture to Downloads and lists it there; a picture is also copied, except from a
    /// private space.
    fn save_capture(&mut self, private: bool, shot: Shot, asked: Asked, bytes: Option<Vec<u8>>) {
        let Some(bytes) = bytes else { return self.show_toast("The page could not be captured") };
        let name = browser_core::text::capture_name(&asked.title, Url::parse(&asked.url).ok().as_ref(), if shot == Shot::Pdf { "pdf" } else { "png" });
        let saved = engine::downloads::default_folder().ok_or(std::io::ErrorKind::NotFound.into()).and_then(|dir| capture::save_new(&dir, &name, &bytes));
        let path = match saved {
            Ok(path) => path,
            Err(e) => return self.show_toast(format!("The capture could not be saved: {e}")),
        };
        if self.core.keeps_record_since(private, asked.profile, asked.at) {
            self.core.store(private).add_download(asked.profile, &asked.url, &path.to_string_lossy(), "finished", now()).ok();
        }
        let copied = shot != Shot::Pdf && capture::copies(private);
        if copied {
            self.tools.copy = Some(bytes);
        }
        let note = if shot == Shot::Pdf { "Page saved as PDF" } else { capture::saved_note(copied) };
        self.offer(note, "Show", move |_, _| engine::reveal_in_finder(&path));
    }

    /// What of the tools needs a `Tx`, every frame.
    pub fn poll_tools(&mut self, tx: &mut Tx) {
        if let Some(png) = self.tools.copy.take() {
            tx.copy_formats(rune::ClipboardOffer::new().mime("image/png", png));
        }
    }

    pub fn open_file(&mut self, tx: &mut Tx) {
        tx.open_file(FileDialogOptions { title: "Open File".into(), ..Default::default() }, |s: &mut State, picked, _| {
            let Ok(Some(path)) = picked else { return };
            let Some(url) = browser_core::open_file::url_for(&path) else { return s.show_toast("This file cannot be opened") };
            s.new_tab(url.as_str());
            if let Some(key) = s.model.active {
                s.tools.files.insert(key, url);
            }
        });
    }

    /// Whether the user picked `url` from disk for this tab; no page or link can put one there.
    pub fn opened_file(&self, key: TabKey, url: &Url) -> bool {
        self.tools.files.get(&key) == Some(url)
    }

    pub fn share_page(&mut self, tx: &mut Tx) {
        let Some(t) = self.active_tab().filter(|t| web_link(&t.url)) else { return self.show_toast("Only web pages can be shared") };
        let share = rune::Share::new().title(t.title.clone()).url(t.url.clone());
        tx.share(share, "page-menu", |s: &mut State, result, _| {
            if let Err(e) = result {
                s.show_toast(format!("Sharing did not work: {e}"));
            }
        });
    }

    fn reader_size(&self) -> usize {
        self.core.disk.setting(READER_SIZE).ok().flatten().and_then(|v| v.parse().ok()).unwrap_or(1usize).min(READER_SIZES.len() - 1)
    }

    fn step_reader_size(&mut self, by: isize) {
        let next = self.reader_size().saturating_add_signed(by).min(READER_SIZES.len() - 1);
        self.core.disk.set_setting(READER_SIZE, &next.to_string()).ok();
    }
}

/// What covers the page instead of its view: a shelf of the library, a still to capture a part of,
/// setup or the page's article.
pub fn cover(s: &State, p: &Palette) -> Option<El> {
    if let Some(still) = s.tools.still.as_ref().filter(|a| s.covers(a.key, &a.asked.url)) {
        return Some(area(still, p));
    }
    if let Some(shelf) = s.library.shelf {
        return Some(crate::library::view::view(s, shelf, p));
    }
    crate::settings::welcome::view(s, p).or_else(|| s.reading().then(|| reader(s, s.tools.reader.as_ref(), p)).flatten())
}

fn reader(s: &State, r: Option<&Reader>, p: &Palette) -> Option<El> {
    let article = &r?.article;
    let px = READER_SIZES[s.reader_size()];
    let bar = row()
        .h(size::TOOLBAR)
        .w_full()
        .px(space::S4)
        .gap(space::S1)
        .center_y()
        .child(spacer())
        .child(pill("reader-smaller", "Smaller", false, p, |s, _| s.step_reader_size(-1)))
        .child(pill("reader-larger", "Larger", false, p, |s, _| s.step_reader_size(1)))
        .child(pill("reader-close", "Done", false, p, |s, tx| {
            s.toggle_reader();
            tx.instant();
        }));
    let mut words = col()
        .w_full()
        .max_w(px * 38.0)
        .px(space::S7)
        .pt(space::S6)
        .pb(64.0)
        .gap(px * 0.9)
        .child(text(article.title.clone()).font(TextStyle::new(px * 1.7, 700.0)).color(p.ink).wrap().selectable(true));
    if !article.byline.is_empty() {
        words = words.child(text(article.byline.clone()).font(type_::BODY).color(p.ink_faint).wrap());
    }
    words = words.children(article.blocks.iter().map(|b| match b {
        Block::Heading(t) => text(t.clone()).font(TextStyle::new(px * 1.2, 600.0)).color(p.ink).wrap().selectable(true),
        Block::Paragraph(t) => text(t.clone()).font(TextStyle::new(px, 400.0).lh(px * 1.6)).color(p.ink).wrap().selectable(true),
    }));
    let page = col().key("reader-scroll").grow(1.0).w_full().min_h(0.0).items_center().scroll(ScrollSpec::default()).child(words);
    Some(col().key("reader").label("Reader").grow(1.0).w_full().min_h(0.0).fill(p.card).child(bar).child(page))
}

/// The still, dimmed around the part dragged out; letting go saves that part, a click nothing.
fn area(still: &Still, p: &Palette) -> El {
    let dim = Color::BLACK.alpha(0.35);
    let mut page = el()
        .key("capture-area")
        .label(capture::AREA_HINT)
        .grow(1.0)
        .w_full()
        .min_h(0.0)
        .clip_rounded(0.0)
        .cursor(Cursor::Crosshair)
        .pixels_fit(&still.pixels, rune::SurfaceFit::Fill)
        .on_layout(|s: &mut State, r: [f32; 4]| {
            if let Some(a) = &s.tools.still {
                a.shown.set((r[2], r[3]));
            }
        })
        .on_drag(|s: &mut State, d: &mut Drag, tx: &mut Tx| {
            let (from, to) = ([d.start_x, d.start_y], [d.start_x + d.dx, d.start_y + d.dy]);
            let Some(a) = s.tools.still.as_mut() else { return };
            a.drag = Some((from, to));
            tx.instant();
            if d.phase != Phase::Up || d.cancelled() {
                return;
            }
            let (w, h) = a.shown.get();
            let point = |v: [f32; 2]| (f64::from(v[0]), f64::from(v[1]));
            let Some(SnapshotArea::Rect { x, y, width, height }) = capture::drag_area(point(from), point(to), (f64::from(w), f64::from(h))) else {
                a.drag = None;
                return;
            };
            let scale = f64::from(a.image.0) / f64::from(w.max(1.0));
            let bytes = crop(&a.image, [x, y, width, height].map(|v| v * scale));
            let (private, asked) = (a.key.private, a.asked.clone());
            s.tools.still = None;
            s.save_capture(private, Shot::Area, asked, bytes);
        });
    let (w, h) = still.shown.get();
    match still.drag {
        Some((from, to)) => {
            let point = |v: [f32; 2]| (f64::from(v[0]), f64::from(v[1]));
            let [x, y, cw, ch] = capture::drag_rect(point(from), point(to), (f64::from(w), f64::from(h))).map(|v| v as f32);
            let shade = |x: f32, y: f32, w: f32, h: f32| el().absolute(x, y).size(w.max(0.0), h.max(0.0)).fill(dim);
            page = page
                .child(shade(0.0, 0.0, w, y))
                .child(shade(0.0, y + ch, w, h - y - ch))
                .child(shade(0.0, y, x, ch))
                .child(shade(x + cw, y, w - x - cw, ch))
                .child(el().absolute(x, y).size(cw, ch).border(1.0, Color::WHITE));
        }
        None => page = page.child(el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).fill(dim)),
    }
    page.child(
        row().key("capture-hint").pin(Some(0.0), Some(space::S5), Some(0.0), None).center().child(
            row()
                .h(34.0)
                .pl(space::S5)
                .pr(space::S2)
                .gap(space::S4)
                .radius(radius::FLOAT)
                .center_y()
                .fill(p.float)
                .border(1.0, p.line)
                .shadow(6.0, 20.0, p.shadow)
                .child(glyph("camera", 14.0, p.ink_muted))
                .child(text(capture::AREA_HINT).font(type_::BODY).color(p.ink))
                .child(pill("capture-cancel", "Cancel", false, p, |s, tx| {
                    s.close_tools();
                    tx.instant();
                })),
        ),
    )
}

impl State {
    /// An article over the shown tab for the headless `--snap` scene.
    pub fn demo_reader(&mut self) {
        self.demo_tabs();
        let Some((key, asked)) = self.asked() else { return };
        let words = "A tarn is a small mountain lake, most often in a hollow a glacier carved out. Its water is cold and clear, and few people ever see it. ";
        let blocks = vec![Block::Paragraph(words.repeat(4)), Block::Heading("Where the name comes from".into()), Block::Paragraph(words.repeat(6))];
        self.tools.reader = Some(Reader { key, url: asked.url, article: Article { title: "Tarn (lake)".into(), byline: "The lakes desk".into(), blocks } });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_crop_is_the_dragged_part_and_never_leaves_the_picture() {
        let image = (3, 2, (0..6u8).flat_map(|n| [n, 0, 0, 255]).collect::<Vec<u8>>());
        let cut =
            |r| crop(&image, r).and_then(|png| rune::image::png_rgba_bytes(&png)).map(|(w, h, px)| (w, h, px.iter().step_by(4).copied().collect::<Vec<_>>()));
        assert_eq!(cut([1.0, 0.0, 2.0, 2.0]), Some((2, 2, vec![1, 2, 4, 5])));
        assert_eq!(cut([2.0, 1.0, 50.0, 50.0]), Some((1, 1, vec![5])));
        assert_eq!(cut([3.0, 2.0, 5.0, 5.0]), None);
    }
}
