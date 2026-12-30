// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a page offers besides itself: reading its article, pictures and a PDF of it, picture in
//! picture, sharing it and opening a file from disk.

use std::cell::Cell;
use std::collections::HashMap;
use std::path::PathBuf;

use browser_core::capture;
use browser_core::tabs::TabKey;
use engine::page_scripts::PipMode;
use engine::reader::{Form, Page as Article};
use engine::view_policy::SnapshotArea;
use rune::{Color, Cursor, Drag, El, FileDialogError, FileDialogOptions, FileDialogResult, Phase, Pixels, Tx, el};
use store::Id;
use url::Url;

use crate::design::Palette;
use crate::picker::Aim;
use crate::reader::Reader;
use crate::state::extensions::Place;
use crate::state::{State, now};
use crate::web::{FilesAsk, Msg, on_view};

const NO_FILE_DIALOG: &str = "Your system offers no file dialog. Drag the file onto the page's field instead.";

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
    pub profile: Id,
    pub url: String,
    pub title: String,
    pub at: i64,
}

pub enum Answer {
    Article(Asked, String),
    /// Whether the page at this address has an article.
    HasArticle(String, bool),
    Pip(String),
    Shot(Shot, Asked, Option<Vec<u8>>),
    /// What the user pointed at: an element's selector or its rectangle, empty for nothing.
    Picked(Aim, Asked, String),
    /// The page's picture, of which a part was asked for in shares of its width.
    Cut([f64; 4], Asked, Option<Vec<u8>>),
    /// Whether a snippet went into a field.
    Typed(String),
    /// Esc while a peek or a mini window is open.
    Leave,
    /// The user clicked in the page.
    Pressed,
    /// A pinch over the page began, or ended with its fingers this much closer together.
    Pinched(Option<f64>),
    /// The mouse's back button, or its forward one.
    Stepped(bool),
    /// The page was at its smallest zoom as the pinch began.
    Unzoomed,
    Meet(String),
    LeftForPip(String),
    /// Which way a sideways scroll may leave the page.
    Ways(String),
    Language(Asked, String, bool),
    Texts(String),
    Done,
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
    /// The dialog for a page's file field is open.
    file_ask_open: bool,
    pub reader: Option<Reader>,
    /// It opened or closed since the last poll.
    pub reader_moves: bool,
    pub picking: Option<crate::picker::Picking>,
    pub peek: Option<crate::peek::Peek>,
    pub peek_pose: crate::peek::Pose,
    /// Where in the window the link of the peek is.
    pub peek_from: Option<(f32, f32)>,
    pub peek_left: Option<crate::peek::Left>,
    pub media: crate::media::Media,
    pub translation: crate::translate::Translating,
    pub swipe: crate::swipe::Swiping,
    pub deck: Option<crate::swipe::Deck>,
    still: Option<Still>,
    /// The Shield card being drawn as a picture.
    pub card: Option<crate::settings::shield_image::Drawn>,
    pub face: std::cell::RefCell<crate::settings::shield_face::Face>,
    /// A picture on its way to the clipboard, which takes a `Tx`.
    copy: Option<Vec<u8>>,
    /// Files the user picked, by the tab showing them: only these load from disk.
    pub files: HashMap<TabKey, Url>,
}

/// Only a web address means something on another device.
pub fn web_link(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

/// The part `[x, y, width, height]` of an RGBA picture, as PNG.
pub fn crop((w, h, rgba): &(u32, u32, Vec<u8>), [x, y, cw, ch]: [f64; 4]) -> Option<Vec<u8>> {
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
    pub fn asked(&self) -> Option<(TabKey, Asked)> {
        let key = self.model.active?;
        Some((key, self.asked_of(key)?))
    }

    pub fn asked_of(&self, key: TabKey) -> Option<Asked> {
        let t = self.model.tab(key)?;
        Some(Asked { profile: self.profile_of(key)?.1, url: t.url.clone(), title: t.title.clone(), at: now() })
    }

    /// Whether the shown page is covered by its article or by a still of it.
    pub fn covers(&self, key: TabKey, url: &str) -> bool {
        self.model.active == Some(key) && self.model.tab(key).is_some_and(|t| t.url == url)
    }

    pub fn reading(&self) -> bool {
        self.tools.reader.as_ref().is_some_and(|r| self.covers(r.key, &r.url))
    }

    /// Whether Measure, the reader or another view shows in the page's place.
    pub fn page_replaced(&self) -> bool {
        self.dev_covers() || self.library.shelf.is_some() || self.reading() || self.tools.still.as_ref().is_some_and(|a| self.covers(a.key, &a.asked.url))
    }

    /// Lets the page show again: a still taken at another size would be stretched.
    pub fn drop_still(&mut self) {
        self.tools.still = None;
    }

    /// Closes what is over the page or waits for a click in it; whether something did.
    pub fn close_tools(&mut self) -> bool {
        if self.close_reader_card() || self.dismiss_peek() || self.stop_picking().is_some() || self.tools.deck.take().is_some() {
            return true;
        }
        let open = self.reading() || self.tools.still.as_ref().is_some_and(|a| self.covers(a.key, &a.asked.url));
        self.tools.reader = None;
        self.tools.still = None;
        open
    }

    pub fn toggle_reader(&mut self) {
        if self.reading() {
            (self.tools.reader, self.tools.reader_moves) = (None, true);
            return;
        }
        let Some((key, asked)) = self.asked() else { return };
        self.ask_article(key, &asked.url.clone(), false, move |json| Answer::Article(asked.clone(), json));
    }

    /// Asks a page that finished loading whether it has an article, for the toolbar's button; never
    /// at Lockdown, where the shortcut still works.
    pub fn probe_article(&mut self, key: TabKey, url: &str) {
        if web_link(url) && !self.locked_down(key, url) {
            let page = url.to_owned();
            self.ask_article(key, url, true, move |found| Answer::HasArticle(page.clone(), found == "1"));
        }
    }

    fn ask_article(&self, key: TabKey, url: &str, probe: bool, wrap: impl Fn(String) -> Answer + 'static) {
        let (Some(page), Ok(url)) = (self.pages.get(&key), Url::parse(url)) else { return };
        let send = self.engine.sink(key, Msg::Tool);
        on_view!(page, v => v.article(&url, probe, move |answer| send(wrap(answer))));
    }

    pub fn picture_in_picture(&mut self) {
        let Some((key, _)) = self.asked() else { return };
        let Some(page) = self.pages.get(&key) else { return };
        let send = self.engine.sink(key, Msg::Tool);
        let done = move |answer: String| send(Answer::Pip(answer));
        on_view!(page, v => v.picture_in_picture(PipMode::Toggle, done));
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
                    (self.tools.reader, self.tools.reader_moves) = (Some(Reader::new(key, asked.url, article)), true);
                }
                None => self.show_toast("No article found on this page"),
            },
            Answer::HasArticle(url, found) => self.live_mut(key).article = found.then_some(url),
            Answer::Pip(answer) => match answer.as_str() {
                "none" => self.hold_warning("This page has no video"),
                "refused" => self.hold_warning("This video cannot play in Picture in Picture"),
                _ => {}
            },
            Answer::Shot(Shot::Area, asked, bytes) => {
                let image = bytes.and_then(|b| rune::image::png_rgba_bytes(&b));
                let Some(image) = image else { return self.hold_warning("The page could not be captured") };
                if self.covers(key, &asked.url) {
                    self.close_overlays();
                    let pixels = Pixels::from_rgba(image.0, image.1, image.2.clone());
                    self.tools.still = Some(Still { key, asked, pixels, image, shown: Cell::default(), drag: None });
                }
            }
            Answer::Shot(shot, asked, bytes) => self.save_capture(key.private, shot, asked, bytes),
            Answer::Picked(aim, asked, picked) => self.picked(key, aim, asked, picked),
            Answer::Cut(part, asked, bytes) => self.cut_out(key, part, asked, bytes),
            Answer::Typed(answer) if browser_core::snippets::inserted(&answer) => {}
            Answer::Typed(_) => self.hold_warning(browser_core::snippets::NO_FIELD),
            Answer::Pressed => self.page_pressed(key),
            Answer::Pinched(scale) => self.page_pinched(key, scale),
            Answer::Stepped(back) => self.step_history(back),
            Answer::Unzoomed => self.pinch_may_summarise(key),
            Answer::Leave if self.mini.is_some() => self.leave_mini(),
            Answer::Leave => drop(self.dismiss_peek()),
            Answer::Meet(chat) => self.heard_meet(key, &chat),
            Answer::LeftForPip(answer) => self.left_for_pip(key, &answer),
            Answer::Ways(ways) => self.heard_ways(key, ways),
            Answer::Language(asked, lang, by_user) => self.heard_language(key, asked, &lang, &crate::native::preferred_languages(), by_user),
            Answer::Texts(json) => self.heard_texts(key, &json),
            Answer::Done => {}
        }
    }

    /// Saves a capture to Downloads and lists it there; a picture is also copied, except from a
    /// private space.
    pub fn save_capture(&mut self, private: bool, shot: Shot, asked: Asked, bytes: Option<Vec<u8>>) {
        let Some(bytes) = bytes else { return self.hold_warning("The page could not be captured") };
        let name = browser_core::text::capture_name(&asked.title, Url::parse(&asked.url).ok().as_ref(), if shot == Shot::Pdf { "pdf" } else { "png" });
        let saved = engine::downloads::default_folder().ok_or(std::io::ErrorKind::NotFound.into()).and_then(|dir| capture::save_new(&dir, &name, &bytes));
        let path = match saved {
            Ok(path) => path,
            Err(e) => return self.hold_warning(format!("The capture could not be saved: {e}")),
        };
        if self.core.keeps_record_since(private, asked.profile, asked.at) {
            self.core.store(private).add_download(asked.profile, &asked.url, &path.to_string_lossy(), "finished", now()).ok();
        }
        let copied = shot != Shot::Pdf && capture::copies(private);
        if copied {
            self.tools.copy = Some(bytes);
        }
        let note = if shot == Shot::Pdf { "Page saved as PDF" } else { capture::saved_note(copied) };
        self.offer(note, "Show", move |_, _| crate::native::reveal_in_finder(&path));
    }

    /// The tools' work of every frame; true when it moved something.
    pub fn poll_tools(&mut self, tx: &mut Tx) -> bool {
        self.poll_peek();
        self.poll_pinch();
        self.poll_media();
        self.poll_translation();
        let read = self.poll_reader(tx);
        self.poll_files_asked(tx);
        self.poll_shield_card(tx);
        if let Some(png) = self.tools.copy.take() {
            tx.copy_formats(rune::ClipboardOffer::new().mime("image/png", png));
        }
        read | self.poll_shield_face()
            | self.poll_setup(tx)
            | self.poll_intro(tx)
            | self.poll_swipe(tx)
            | self.poll_command(tx)
            | self.poll_peek_pose(tx)
            | self.poll_site_card(tx)
            | self.poll_slim(tx)
            | self.poll_ring(tx)
            | crate::views::poll_leaving(self, tx)
            | crate::views::poll_docking(self, tx)
    }

    /// Opens the dialog for the file field of a page this window draws.
    fn poll_files_asked(&mut self, tx: &mut Tx) {
        let own = [Place::Popup, Place::Panel].into_iter().filter_map(|place| Some(self.drawn_page(place)?.1.drawn()));
        let asked: Vec<FilesAsk> = self.pages.values().filter_map(|page| page.drawn()).chain(own).filter_map(|view| view.files_asked()).collect();
        asked.into_iter().for_each(|ask| self.pick_files(ask, tx));
    }

    pub fn pick_files(&mut self, ask: FilesAsk, tx: &mut Tx) {
        if std::mem::replace(&mut self.tools.file_ask_open, true) {
            return;
        }
        let (multiple, types) = (ask.multiple, ask.types.clone());
        let mut options = FileDialogOptions { title: if multiple { "Choose Files" } else { "Choose a File" }.into(), ..Default::default() };
        if !types.is_empty() {
            // WebKitGTK leaves out the file endings a page accepts.
            options.filters = vec![("Accepted Files".into(), types), ("All Files".into(), vec!["*".into()])];
        }
        let done = move |s: &mut State, picked: Result<Option<Vec<PathBuf>>, FileDialogError>| {
            s.tools.file_ask_open = false;
            match picked {
                Ok(Some(files)) if files.iter().any(|f| f.to_str().is_none()) => s.show_toast("A page cannot take a file with this name. Rename it first."),
                Ok(files) => ask.give(files.unwrap_or_default()),
                Err(_) => s.show_toast(NO_FILE_DIALOG),
            }
        };
        if multiple {
            tx.open_files(options, move |s, picked, _| done(s, picked));
        } else {
            tx.open_file(options, move |s, picked, _| done(s, picked.map(|file| file.map(|file| vec![file]))));
        }
    }

    /// The file or folder the user picked; says so where the system's dialog is missing or fails.
    pub fn picked_file(&mut self, picked: FileDialogResult) -> Option<PathBuf> {
        picked.unwrap_or_else(|_| {
            self.show_toast("Your system's file dialog is missing or did not work, so nothing was chosen.");
            None
        })
    }

    pub fn open_file(&mut self, tx: &mut Tx) {
        tx.open_file(FileDialogOptions { title: "Open File".into(), ..Default::default() }, |s: &mut State, picked, _| {
            if let Some(path) = s.picked_file(picked) {
                s.show_file(&path);
            }
        });
    }

    fn show_file(&mut self, path: &std::path::Path) {
        let Some(url) = browser_core::open_file::url_for(path) else { return self.show_toast("This file cannot be opened") };
        if let Some(key) = self.model.active.filter(|_| self.model.burner_shown()) {
            // A burner keeps its one tab. A new page, since the old one could go on reading the
            // folder of the file it showed before.
            self.drop_page(key);
            self.tools.files.insert(key, url.clone());
            return self.load_in(key, url.as_str());
        }
        self.new_tab(url.as_str());
        if let Some(key) = self.model.active {
            self.tools.files.insert(key, url);
        }
    }

    /// Files dropped on the sidebar or the start page open as Open File does.
    pub fn drop_files(&mut self, dropped: &[std::path::PathBuf]) {
        const MOST: usize = 10;
        let files: Vec<_> = dropped.iter().filter(|p| p.is_file()).take(MOST).collect();
        if files.is_empty() {
            return self.show_toast("Tarn opens files, not folders.");
        }
        files.into_iter().for_each(|path| self.show_file(path));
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
}

/// What covers the page instead of its view: a shelf of the library, a still to capture a part of,
/// setup or the page's article.
pub fn cover(s: &State, p: &Palette) -> Option<El> {
    if s.tools.deck.is_some() {
        return crate::swipe::deck(s, p, s.drawn_dark.get());
    }
    if let Some(dev) = crate::dev::cover(s, p) {
        return Some(dev);
    }
    if let Some(still) = s.tools.still.as_ref().filter(|a| s.covers(a.key, &a.asked.url)) {
        return Some(crate::dev::frame(s, area(s, still), p));
    }
    if let Some(shelf) = s.library.shelf {
        return Some(crate::library::view::view(s, shelf, p));
    }
    crate::settings::welcome::view(s).or_else(|| s.tools.reader.as_ref().filter(|_| s.reading()).map(|r| crate::reader::view(s, r, p)))
}

/// The still, dimmed around the part dragged out; letting go saves that part, a click nothing.
fn area(s: &State, still: &Still) -> El {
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
    page.child(crate::picker::banner(s, "capture-hint", "camera", capture::AREA_HINT, |s, tx| {
        s.close_tools();
        tx.instant();
    }))
}

impl State {
    /// An article over the shown tab for the headless `--snap` scene.
    pub fn demo_reader(&mut self) {
        self.demo_tabs();
        let Some((key, asked)) = self.asked() else { return };
        let words = "A tarn is a small mountain lake, most often in a hollow a glacier carved out. Its water is cold and clear, and few people ever see it. ";
        let blocks = [
            (Form::Paragraph, words.repeat(4)),
            (Form::Heading, "Where the name comes from".into()),
            (Form::Item(None), "A hollow in the rock".into()),
            (Form::Item(None), "Meltwater".into()),
            (Form::Quote, words.into()),
            (Form::Code, "if lake.small:\n    tarn(lake)".into()),
            (Form::Paragraph, words.repeat(6)),
        ];
        let article = Article { title: "Tarn (lake)".into(), byline: "The lakes desk".into(), date: "2026-12-24".into(), blocks: blocks.into() };
        self.tools.reader = Some(Reader::new(key, asked.url, article));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::tests::fresh;

    #[test]
    fn a_still_goes_when_the_page_gets_another_size() {
        let mut s = fresh();
        s.new_tab("https://a.test/");
        s.set_developer(true);
        let (key, asked) = s.asked().unwrap();
        let pixels = Pixels::from_rgba(1, 1, vec![255; 4]);
        s.tools.still = Some(Still { key, asked, pixels, image: (1, 1, vec![255; 4]), shown: Cell::default(), drag: None });
        assert!(s.page_replaced());
        s.next_size();
        assert!(s.tools.still.is_none());
    }

    /// Without Rune's `native-file-dialog` this does not compile, and no panel would open.
    #[test]
    fn the_systems_file_panels_are_built_in() {
        let _: rune::FileDialogs = rune::FileDialogs::native();
    }

    #[test]
    fn dropped_files_open_in_tabs_and_a_folder_does_not() {
        let mut s = crate::state::tests::fresh();
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("note.txt");
        std::fs::write(&file, "x").unwrap();
        s.drop_files(&[dir.path().to_owned()]);
        assert!(s.current().tabs.is_empty() && s.toast.is_some());
        s.drop_files(&[dir.path().to_owned(), file]);
        assert_eq!(s.current().tabs.len(), 1);
        let (key, url) = (s.model.active.unwrap(), Url::parse(&s.active_tab().unwrap().url).unwrap());
        assert!(s.opened_file(key, &url));
    }

    #[test]
    fn a_burner_shows_a_file_in_its_one_tab() {
        let mut s = crate::state::tests::fresh();
        let dir = tempfile::tempdir().unwrap();
        s.open_burner();
        s.new_tab("https://a.test/");
        let key = s.model.active.unwrap();
        for name in ["a.txt", "b.txt"] {
            let file = dir.path().join(name);
            std::fs::write(&file, "x").unwrap();
            s.pages.insert(key, crate::web::tests_page());
            let old = std::rc::Rc::downgrade(&s.pages[&key].here);
            s.show_file(&file);
            assert_eq!((s.current().tabs.len(), s.model.active), (1, Some(key)));
            let url = Url::parse(&s.model.tab(key).unwrap().url).unwrap();
            assert!(url.path().ends_with(name) && s.opened_file(key, &url));
            assert!(old.upgrade().is_none(), "the page before keeps no way to read files");
        }
    }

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
