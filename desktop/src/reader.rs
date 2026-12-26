//! The page's article in place of the page: its size and width, and reading it aloud with the
//! system's own voice, on this computer.

use std::time::{Duration, Instant};

use crate::native::speech::{self, Speech};
use browser_core::tabs::TabKey;
use engine::reader::{Article, Block};
use rune::{Color, El, Family, ScrollSpec, TextStyle, Tx, col, el, row, text};

use crate::design::{Palette, radius, space};
use crate::page_bar;
use crate::state::State;
use crate::tip::{self, Tip};
use crate::views::{button, favicon};

const SIZES: [f32; 6] = [14.0, 16.0, 18.0, 20.0, 23.0, 26.0];
const UNSET_SIZE: usize = 2;
const SPEEDS: [f32; 5] = [1.0, 1.25, 1.5, 2.0, 0.75];
const SIZE: &str = "desktop.reader_size";
const WIDE: &str = "desktop.reader_wide";
const SPEED: &str = "desktop.reader_speed";
const POLL: Duration = Duration::from_millis(250);
/// The voice reports speaking a moment after it is asked to; a block never heard within this time
/// counts as read.
const GRACE: Duration = Duration::from_secs(2);
/// Where a serif is found on each system; the interface's own font where none is.
pub const SERIF: Family = Family::Named("Georgia, Cambria, Noto Serif, Liberation Serif, DejaVu Serif");

pub struct Reader {
    pub key: TabKey,
    pub url: String,
    article: Article,
    /// Goes quiet when the reader closes, since dropping it stops it.
    voice: Option<Speech>,
    reading: Option<Reading>,
    paused: bool,
}

struct Reading {
    block: usize,
    since: Instant,
    heard: bool,
}

impl Reader {
    pub fn new(key: TabKey, url: String, mut article: Article) -> Reader {
        article.title = browser_core::text::bounded_title(&article.title);
        Reader { key, url, article, voice: None, reading: None, paused: false }
    }

    fn speak(&mut self, block: usize, speed: f32) {
        self.reading = None;
        let (Some(voice), Some(b)) = (&self.voice, self.article.blocks.get(block)) else { return };
        let (Block::Heading(words) | Block::Paragraph(words)) = b;
        voice.speak(words, speech::DEFAULT_RATE * speed, None);
        self.reading = Some(Reading { block, since: Instant::now(), heard: false });
    }

    fn pause(&mut self, on: bool) {
        if let Some(voice) = self.voice.as_ref().filter(|_| self.paused != on) {
            if on {
                voice.pause()
            } else {
                voice.resume()
            }
            self.paused = on;
        }
    }

    /// Goes on to the next block once this one is read; it, when there is one.
    fn step(&mut self, speed: f32) -> Option<usize> {
        let (voice, reading) = (self.voice.as_ref()?, self.reading.as_mut()?);
        if voice.is_speaking() {
            reading.heard = true;
            return None;
        }
        if self.paused || (!reading.heard && reading.since.elapsed() < GRACE) {
            return None;
        }
        let next = reading.block + 1;
        self.speak(next, speed);
        Some(next)
    }
}

impl State {
    fn reader_choice(&self, key: &str, of: usize, unset: usize) -> usize {
        self.core.disk.setting(key).ok().flatten().and_then(|v| v.parse().ok()).unwrap_or(unset).min(of - 1)
    }

    fn set_reader_choice(&mut self, key: &str, to: usize) {
        self.core.disk.set_setting(key, &to.to_string()).ok();
    }

    fn reader_speed(&self) -> f32 {
        SPEEDS[self.reader_choice(SPEED, SPEEDS.len(), 0)]
    }

    /// Starts reading the shown article aloud, or pauses and goes on.
    pub fn read_aloud(&mut self) {
        let speed = self.reader_speed();
        if !self.reading() {
            return self.show_toast("Open the Reader first");
        }
        let Some(r) = &mut self.tools.reader else { return };
        if r.reading.is_some() {
            return r.pause(!r.paused);
        }
        r.voice = r.voice.take().or_else(Speech::new);
        r.paused = false;
        r.speak(0, speed);
        if r.reading.is_none() {
            self.warn(if cfg!(target_os = "macos") { "This Mac could not start speaking" } else { "This computer could not start speaking" });
        }
    }

    /// Moves the voice on; it pauses while its article is not on screen.
    pub fn poll_reader(&mut self, tx: &mut Tx) {
        let (shown, speed) = (self.reading(), self.reader_speed());
        let Some(r) = self.tools.reader.as_mut().filter(|r| r.reading.is_some()) else { return };
        if !shown {
            return r.pause(true);
        }
        if let Some(block) = r.step(speed) {
            tx.scroll_into_view(format!("block-{block}"));
        }
        tx.wake_after(POLL);
    }
}

/// Whether the shown page has an article, or shows it now.
pub fn offered(s: &State) -> bool {
    let tab = s.model.active.and_then(|key| Some((s.model.tab(key)?, s.live.get(&key)?)));
    s.reading() || tab.is_some_and(|(t, live)| live.article.as_ref() == Some(&t.url))
}

pub fn toolbar_button(s: &State, p: &Palette) -> Option<El> {
    let on = s.reading();
    let b = button("reader-open", "book-open", if on { "Exit Reader" } else { "Reader" }, p)
        .tip(if on { "Exit Reader" } else { "Reader" }, tip::keys(s, crate::keys::Command::Reader));
    offered(s).then(|| if on { b.fill(p.press) } else { b }.on_press(|s: &mut State| s.toggle_reader()))
}

pub fn view(s: &State, r: &Reader, p: &Palette) -> El {
    let px = SIZES[s.reader_choice(SIZE, SIZES.len(), UNSET_SIZE)];
    let wide = s.reader_choice(WIDE, 2, 0) == 1;
    let speed = s.reader_choice(SPEED, SPEEDS.len(), 0);
    let step = |by: isize| {
        move |s: &mut State, _: &mut Tx| {
            let next = s.reader_choice(SIZE, SIZES.len(), UNSET_SIZE).saturating_add_signed(by).min(SIZES.len() - 1);
            s.set_reader_choice(SIZE, next);
        }
    };
    let aloud = match &r.reading {
        None => "Read Aloud",
        Some(_) if r.paused => "Resume",
        Some(_) => "Pause",
    };
    let bar_p = &page_bar::palette(s);
    let voice = if r.reading.is_some() && !r.paused { "pause" } else { "play" };
    let mut items = vec![page_bar::labelled(s, "reader-aloud", voice, aloud, bar_p, |s, _| s.read_aloud())];
    if r.reading.is_some() {
        items.push(page_bar::labelled(s, "reader-stop", "square", "Stop", bar_p, |s, _| {
            if let Some(r) = &mut s.tools.reader {
                (r.voice, r.reading, r.paused) = (None, None, false);
            }
        }));
    }
    let faster = format!("Reading speed {}×", SPEEDS[speed]);
    let letter = |size: f32| vec![text("A").font(TextStyle::new(size, 500.0)).color(bar_p.ink)];
    let width = if wide { "Narrow" } else { "Wide" };
    items.extend([
        page_bar::action("reader-speed", &faster, vec![page_bar::words(&format!("{}×", SPEEDS[speed]), bar_p)], bar_p, move |s, _| {
            s.set_reader_choice(SPEED, (speed + 1) % SPEEDS.len())
        })
        .tip(&faster, None),
        page_bar::line(bar_p),
        page_bar::action("reader-smaller", "Smaller", letter(12.0), bar_p, step(-1)).tip("Smaller", None),
        page_bar::action("reader-larger", "Larger", letter(18.0), bar_p, step(1)).tip("Larger", None),
        page_bar::action("reader-width", width, vec![page_bar::words(width, bar_p)], bar_p, move |s, _| s.set_reader_choice(WIDE, usize::from(!wide))),
        page_bar::action("reader-later", "Save for Later", vec![page_bar::icon("bookmark", bar_p)], bar_p, |s, _| {
            if let Some(key) = s.model.active {
                s.save_for_later(key);
            }
        })
        .tip("Save for Later", None),
        page_bar::line(bar_p),
        page_bar::done(s, "reader-close", "Done", bar_p, |s, tx| {
            s.toggle_reader();
            tx.instant();
        }),
    ]);
    let article = &r.article;
    let serif = |size: f32, weight: f32, line: f32| TextStyle::new(size, weight).lh(line).family(SERIF);
    let tab = s.active_tab();
    let time = format!("{} min read", article.minutes());
    let about = if article.byline.is_empty() { time } else { format!("{}, {time}", article.byline) };
    let about = row()
        .gap(space::S4 + 1.0)
        .center_y()
        .children(tab.map(|t| favicon(t, 18.0, p, s.drawn_dark.get())))
        .child(text(about).font(TextStyle::new(14.0, 400.0)).color(p.ink_muted).wrap().shrink().min_w(0.0));
    let big = px * 2.25;
    let title = text(article.title.clone()).font(serif(big, 700.0, big * 1.12).tracking(big * -0.018)).color(p.ink);
    let mut words = col()
        .w_full()
        .max_w(px * if wide { 54.0 } else { 34.0 } + 2.0 * space::S7)
        .px(space::S7)
        .pt(page_bar::UNDER + 28.0)
        .pb(80.0)
        .children(tab.map(|t| text(t.host.clone()).font(TextStyle::new(14.0, 700.0)).color(p.accent).truncate().mb(space::S4)))
        .child(title.role("heading").wrap().selectable(true))
        .child(about.mt(space::S6))
        .child(el().h(1.0).w_full().fill(p.line).mt(space::S7).mb(px * 1.4));
    let now = r.reading.as_ref().map(|r| r.block);
    let blocks = article.blocks.iter().enumerate().map(|(i, b)| {
        let block = match b {
            Block::Heading(t) => text(t.clone()).font(serif(px * 1.3, 700.0, px * 1.65)).role("heading"),
            Block::Paragraph(t) => text(t.clone()).font(serif(px, 400.0, px * 1.72)),
        };
        // The block being read stands on a tint that reaches a little past its words.
        col()
            .key(format!("block-{i}"))
            .w_full()
            .mx(-space::S4)
            .px(space::S4)
            .radius(radius::row())
            .fill(if now == Some(i) { p.hover } else { Color::TRANSPARENT })
            .child(block.color(p.ink).wrap().selectable(true))
    });
    words = words.child(col().w_full().gap(px * 1.1).children(blocks));
    let page = col().key("reader-scroll").grow(1.0).w_full().min_h(0.0).items_center().scroll(ScrollSpec::default()).child(words);
    let reader = col().key("reader").label("Reader").grow(1.0).w_full().min_h(0.0);
    reader.on_layout(|s: &mut State, [_, _, w, _]: [f32; 4]| s.library.room = Some(w)).child(page).child(page_bar::bar(s, "Reader", items))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::tests::fresh;
    use crate::tools::Answer;

    #[test]
    fn the_toolbar_offers_the_reader_only_on_the_page_that_has_an_article() {
        let mut s = fresh();
        s.new_tab("https://news.test/a");
        let key = s.model.active.unwrap();
        assert!(!offered(&s));
        s.tool_answer(key, Answer::HasArticle("https://news.test/a".into(), true));
        assert!(offered(&s));
        s.tool_answer(key, Answer::HasArticle("https://news.test/old".into(), true));
        assert!(!offered(&s), "an answer of another page");
        s.tool_answer(key, Answer::HasArticle("https://news.test/a".into(), false));
        assert!(!offered(&s));
    }

    #[test]
    fn a_long_title_is_cut_and_the_first_size_is_todays() {
        let s = fresh();
        let article = Article { title: "a".repeat(5000), byline: String::new(), blocks: Vec::new() };
        let r = Reader::new(TabKey { private: false, id: 1 }, "https://a.test/".into(), article);
        assert!(r.article.title.chars().count() < 1000);
        assert_eq!(SIZES[s.reader_choice(SIZE, SIZES.len(), UNSET_SIZE)], 18.0);
    }
}
