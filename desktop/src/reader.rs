//! The page's article in place of the page: its size and width, and reading it aloud with the
//! system's own voice, on this computer.

use std::time::{Duration, Instant};

use browser_core::tabs::TabKey;
use engine::reader::{Article, Block};
use engine::speech::{self, Speech};
use rune::{Color, El, ScrollSpec, TextStyle, Tx, col, row, spacer, text};

use crate::design::{Palette, radius, size, space, text as type_};
use crate::library::view::pill;
use crate::state::State;

const SIZES: [f32; 5] = [15.0, 17.0, 19.0, 22.0, 25.0];
const SPEEDS: [f32; 5] = [1.0, 1.25, 1.5, 2.0, 0.75];
const SIZE: &str = "desktop.reader_size";
const WIDE: &str = "desktop.reader_wide";
const SPEED: &str = "desktop.reader_speed";
const POLL: Duration = Duration::from_millis(250);
/// The voice reports speaking a moment after it is asked to; a block never heard within this time
/// counts as read.
const GRACE: Duration = Duration::from_secs(2);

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
    pub fn new(key: TabKey, url: String, article: Article) -> Reader {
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
            self.show_toast("This Mac could not start speaking");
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

pub fn view(s: &State, r: &Reader, p: &Palette) -> El {
    let px = SIZES[s.reader_choice(SIZE, SIZES.len(), 1)];
    let wide = s.reader_choice(WIDE, 2, 0) == 1;
    let speed = s.reader_choice(SPEED, SPEEDS.len(), 0);
    let step = |by: isize| {
        move |s: &mut State, _: &mut Tx| {
            let next = s.reader_choice(SIZE, SIZES.len(), 1).saturating_add_signed(by).min(SIZES.len() - 1);
            s.set_reader_choice(SIZE, next);
        }
    };
    let aloud = match &r.reading {
        None => "Read Aloud",
        Some(_) if r.paused => "Resume",
        Some(_) => "Pause",
    };
    let mut bar = row().h(size::TOOLBAR).w_full().px(space::S4).gap(space::S1).center_y().child(pill("reader-aloud", aloud, false, p, |s, _| s.read_aloud()));
    if r.reading.is_some() {
        bar = bar.child(pill("reader-stop", "Stop", false, p, |s, _| {
            if let Some(r) = &mut s.tools.reader {
                (r.voice, r.reading, r.paused) = (None, None, false);
            }
        }));
    }
    bar = bar
        .child(
            pill("reader-speed", &format!("{}×", SPEEDS[speed]), false, p, move |s, _| s.set_reader_choice(SPEED, (speed + 1) % SPEEDS.len()))
                .label(format!("Reading speed {}×", SPEEDS[speed])),
        )
        .child(spacer())
        .child(pill("reader-smaller", "Smaller", false, p, step(-1)))
        .child(pill("reader-larger", "Larger", false, p, step(1)))
        .child(pill("reader-width", if wide { "Narrow" } else { "Wide" }, false, p, move |s, _| s.set_reader_choice(WIDE, usize::from(!wide))))
        .child(pill("reader-close", "Done", false, p, |s, tx| {
            s.toggle_reader();
            tx.instant();
        }));
    let article = &r.article;
    let mut words = col()
        .w_full()
        .max_w(px * if wide { 54.0 } else { 38.0 })
        .px(space::S7)
        .pt(space::S6)
        .pb(64.0)
        .gap(px * 0.9)
        .child(text(article.title.clone()).font(TextStyle::new(px * 1.7, 700.0)).color(p.ink).wrap().selectable(true));
    if !article.byline.is_empty() {
        words = words.child(text(article.byline.clone()).font(type_::BODY).color(p.ink_faint).wrap());
    }
    let now = r.reading.as_ref().map(|r| r.block);
    words = words.children(article.blocks.iter().enumerate().map(|(i, b)| {
        let block = match b {
            Block::Heading(t) => text(t.clone()).font(TextStyle::new(px * 1.2, 600.0)),
            Block::Paragraph(t) => text(t.clone()).font(TextStyle::new(px, 400.0).lh(px * 1.6)),
        };
        // The block being read stands on a tint that reaches a little past its words.
        col()
            .key(format!("block-{i}"))
            .w_full()
            .mx(-space::S4)
            .px(space::S4)
            .radius(radius::ROW)
            .fill(if now == Some(i) { p.hover } else { Color::TRANSPARENT })
            .child(block.color(p.ink).wrap().selectable(true))
    }));
    let page = col().key("reader-scroll").grow(1.0).w_full().min_h(0.0).items_center().scroll(ScrollSpec::default()).child(words);
    col().key("reader").label("Reader").grow(1.0).w_full().min_h(0.0).fill(p.card).child(bar).child(page)
}
