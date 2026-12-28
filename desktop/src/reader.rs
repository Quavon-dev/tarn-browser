// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The page's article in place of the page: its size and width, and reading it aloud with the
//! system's own voice, on this computer.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use crate::native::speech::{self, Speech};
use browser_core::tabs::TabKey;
use engine::reader::{Form, Page as Article};
use rune::{Align, Color, El, Family, ScrollPos, ScrollSpec, Side, SpringPair, TextStyle, Transition, Tx, col, el, row, text};

use crate::design::{Palette, motion, radius, size, space, text as type_};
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
const PAPER: &str = "desktop.reader_paper";
const POLL: Duration = Duration::from_millis(250);
/// The voice reports speaking a moment after it is asked to; a block never heard within this time
/// counts as read.
const GRACE: Duration = Duration::from_secs(2);
/// The press that closes the card may be on the button that opens it.
const REOPEN: Duration = Duration::from_millis(500);
/// How far to scroll before the bar gives way or comes back.
const TURN: f32 = 24.0;
/// The words come once the paper has covered most of the page.
const AFTER: f32 = 0.08;
/// Where a serif is found on each system; the interface's own font where none is.
pub const SERIF: Family = Family::Named("Georgia, Cambria, Noto Serif, Liberation Serif, DejaVu Serif");

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Paper {
    White,
    Sepia,
    Dark,
}

impl Paper {
    const ALL: [(Option<Paper>, &str); 4] = [(None, "Tarn"), (Some(Paper::White), "White"), (Some(Paper::Sepia), "Sepia"), (Some(Paper::Dark), "Dark")];

    pub fn fill(self) -> u32 {
        match self {
            Paper::White => 0xffffffff,
            Paper::Sepia => 0xf4ead5ff,
            Paper::Dark => 0x16181cff,
        }
    }
}

/// Where the bar goes as the article scrolls: away on the way down, back on the way up.
#[derive(Clone, Copy, Default)]
struct Scrolled {
    away: bool,
    turned: f32,
}

impl Scrolled {
    fn to(self, y: f32) -> Scrolled {
        let turned = if self.away { self.turned.max(y) } else { self.turned.min(y) };
        let away = if self.away { y > TURN && y > turned - TURN } else { y > turned + TURN };
        Scrolled { away, turned: if away == self.away { turned } else { y } }
    }
}

pub struct Reader {
    pub key: TabKey,
    pub url: String,
    article: Article,
    /// Goes quiet when the reader closes, since dropping it stops it.
    voice: Option<Speech>,
    reading: Option<Reading>,
    paused: bool,
    scrolled: Rc<Cell<Scrolled>>,
    away: bool,
    /// The pointer or the keyboard is at the bar.
    near: [bool; 2],
    card: bool,
    card_closed: Option<Instant>,
}

struct Reading {
    block: usize,
    since: Instant,
    heard: bool,
}

impl Reader {
    pub fn new(key: TabKey, url: String, mut article: Article) -> Reader {
        article.title = browser_core::text::bounded_title(&article.title);
        let (voice, reading, scrolled) = (None, None, Rc::default());
        Reader { key, url, article, voice, reading, paused: false, scrolled, away: false, near: [false; 2], card: false, card_closed: None }
    }

    #[cfg(test)]
    pub fn open_card(&mut self) {
        self.card = true;
    }

    #[cfg(test)]
    pub fn forget_press(&mut self) {
        self.card_closed = None;
    }

    fn speak(&mut self, block: usize, speed: f32) {
        self.reading = None;
        let (Some(voice), Some((_, words))) = (&self.voice, self.article.blocks.get(block)) else { return };
        voice.speak(words, speech::DEFAULT_RATE * speed, None);
        self.reading = Some(Reading { block, since: Instant::now(), heard: false });
    }

    fn stop(&mut self) {
        (self.voice, self.reading, self.paused) = (None, None, false);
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
            self.cannot_speak();
        }
    }

    pub fn chosen_paper(&self) -> Option<Paper> {
        Paper::ALL[self.reader_choice(PAPER, Paper::ALL.len(), 0)].0.filter(|_| self.takes_paper())
    }

    pub fn close_reader_card(&mut self) -> bool {
        let Some(r) = self.tools.reader.as_mut().filter(|r| r.card) else { return false };
        (r.card, r.card_closed) = (false, Some(Instant::now()));
        true
    }

    fn cannot_speak(&mut self) {
        self.warn(if cfg!(target_os = "macos") { "This Mac could not start speaking" } else { "This computer could not start speaking" });
    }

    /// Moves the voice on; it pauses while its article is not on screen. True when that shows.
    pub fn poll_reader(&mut self, tx: &mut Tx) -> bool {
        let (shown, speed) = (self.reading(), self.reader_speed());
        if std::mem::take(&mut self.tools.reader_moves) {
            tx.animated();
        }
        let Some(r) = self.tools.reader.as_mut() else { return false };
        let away = r.scrolled.get().away;
        let moved = std::mem::replace(&mut r.away, away) != away;
        if moved {
            tx.animated();
        }
        if r.reading.is_none() {
            return moved;
        }
        if r.voice.as_ref().is_some_and(Speech::failed) {
            r.stop();
            self.cannot_speak();
            return true;
        }
        if !shown {
            r.pause(true);
            return moved;
        }
        let next = r.step(speed);
        if let Some(block) = next {
            tx.scroll_into_view(format!("block-{block}"));
        }
        tx.wake_after_key(crate::Wake::ReadAloud.key(), POLL);
        moved | next.is_some()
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

/// How the article comes and goes, and its paper over the page: the words leave before it.
pub fn fades(s: &State, paper: bool) -> Transition {
    if s.still() || !s.reading() {
        return Transition::none();
    }
    fade(paper)
}

pub fn fade(paper: bool) -> Transition {
    Transition::opacity().springs(SpringPair::new(motion::POP_IN, if paper { motion::PANEL } else { motion::EXIT }))
}

fn serif(size: f32, weight: f32, line: f32) -> TextStyle {
    TextStyle::new(size, weight).lh(line).family(SERIF)
}

fn bar(s: &State, r: &Reader) -> El {
    let p = &page_bar::palette(s);
    let aloud = match &r.reading {
        None => "Read Aloud",
        Some(_) if r.paused => "Resume",
        Some(_) => "Pause",
    };
    let voice = if r.reading.is_some() && !r.paused { "pause" } else { "play" };
    let mut items = vec![page_bar::labelled(s, "reader-aloud", voice, aloud, p, |s, _| s.read_aloud())];
    if r.reading.is_some() {
        let speed = s.reader_choice(SPEED, SPEEDS.len(), 0);
        let faster = format!("Reading speed {}×", SPEEDS[speed]);
        let stop = |s: &mut State, _: &mut Tx| {
            if let Some(r) = &mut s.tools.reader {
                r.stop();
            }
        };
        let next = move |s: &mut State, _: &mut Tx| s.set_reader_choice(SPEED, (speed + 1) % SPEEDS.len());
        items.push(page_bar::action("reader-stop", "Stop", vec![page_bar::icon("square", p)], p, stop).tip("Stop", None));
        items.push(page_bar::action("reader-speed", &faster, vec![page_bar::words(&format!("{}×", SPEEDS[speed]), p)], p, next).tip(&faster, None));
    }
    let look = page_bar::action("reader-look", "Text and Paper", vec![text("Aa").font(serif(16.0, 600.0, 20.0)).color(p.ink)], p, |s, _| {
        if let Some(r) = &mut s.tools.reader {
            r.card = !r.card && r.card_closed.take().is_none_or(|at| at.elapsed() > REOPEN);
        }
    });
    let later = page_bar::action("reader-later", "Save for Later", vec![page_bar::icon("bookmark", p)], p, |s, _| {
        if let Some(key) = s.model.active {
            s.save_for_later(key);
        }
    });
    items.extend([
        page_bar::line(p),
        if r.card { look.fill(p.press) } else { look.tip("Text and Paper", None) },
        later.tip("Save for Later", None),
        page_bar::line(p),
        page_bar::done(s, "reader-close", "Done", p, |s, _| s.toggle_reader()),
    ]);
    let near = |at: usize, on: bool, s: &mut State| {
        if let Some(r) = &mut s.tools.reader {
            r.near[at] = on;
        }
    };
    let away = r.away && !r.card && r.reading.is_none() && r.near == [false; 2];
    // It keeps the pointer that brought it back while the bar itself moves.
    el().key("reader-top")
        .pin(Some(0.0), Some(0.0), Some(0.0), None)
        .h(page_bar::UNDER)
        .on_hover_change(move |s: &mut State, inside: bool, _: &mut Tx| near(0, inside, s))
        .on_focus_within_change(move |s: &mut State, inside: bool, tx: &mut Tx| near(1, inside && tx.focus_visible(), s))
        .child(page_bar::bar(s, "Reader", items).offset(0.0, if away { -page_bar::UNDER } else { 0.0 }).offset_motion(motion::PANEL))
}

/// The article's size, width and paper, under the bar's button.
pub fn card(s: &State, dark: bool) -> Option<El> {
    s.tools.reader.as_ref().filter(|r| r.card && s.reading())?;
    let p = &s.sheet_palette(size::FIELD, dark);
    let at = s.reader_choice(SIZE, SIZES.len(), UNSET_SIZE);
    let step = |key: &'static str, label: &str, letter: f32, to: Option<usize>| {
        let ink = if to.is_some() { p.ink } else { p.ink.alpha(0.35) };
        page_bar::action(key, label, vec![text("A").font(serif(letter, 600.0, 24.0)).color(ink)], p, move |s, _| {
            if let Some(to) = to {
                s.set_reader_choice(SIZE, to);
            }
        })
        .grow(1.0)
    };
    let dots = (0..SIZES.len()).map(|i| el().size(5.0, 5.0).radius(2.5).fill(if i <= at { p.ink } else { p.press }));
    let sizes = row()
        .w_full()
        .center_y()
        .radius(radius::CONTROL)
        .fill(p.hover)
        .child(step("reader-smaller", "Smaller", 14.0, at.checked_sub(1)))
        .child(row().gap(space::S2 + 1.0).a11y_hidden().children(dots))
        .child(step("reader-larger", "Larger", 21.0, Some(at + 1).filter(|n| *n < SIZES.len())));
    let wide = s.reader_choice(WIDE, 2, 0);
    let widths = crate::safety::segments("reader-width", &[(0, "Narrow"), (1, "Wide")], wide, p, |s, to, _| s.set_reader_choice(WIDE, to));
    let chosen = s.chosen_paper();
    let papers = Paper::ALL.into_iter().enumerate().map(|(i, (paper, name))| {
        let on = paper == chosen;
        let [fill, ink] = match paper {
            None => s.own_paper(),
            Some(Paper::Dark) => [Paper::Dark.fill(), 0xe8edf4ff],
            Some(paper) => [paper.fill(), 0x14202eff],
        }
        .map(Color::srgba);
        let leaf = el().h(46.0).w_full().radius(radius::row()).fill(fill).center().child(text("Aa").font(serif(18.0, 600.0, 22.0)).color(ink));
        col()
            .key(format!("reader-paper-{i}"))
            .role("radio")
            .label(name)
            .checked(on)
            .focusable(true)
            .grow(1.0)
            .flex_basis(0.0)
            .gap(space::S2)
            .items_center()
            .on_press(move |s: &mut State| s.set_reader_choice(PAPER, i))
            .child(if on { leaf.border(2.0, p.accent) } else { leaf.border(1.0, p.line) })
            .child(text(name).font(type_::LABEL).color(if on { p.ink } else { p.ink_muted }))
    });
    let papers = s.takes_paper().then(|| row().role("radiogroup").label("Paper").w_full().gap(space::S4).children(papers));
    let body = col().w_full().padding(space::S5).gap(space::S5).child(sizes).child(widths).children(papers);
    let card = s.glass(None, el().key("reader-card").w(264.0), size::FIELD, radius::float(), dark).role("dialog").label("Text and Paper");
    let closes = |s: &mut State, tx: &mut Tx| {
        s.close_reader_card();
        tx.instant();
    };
    let card = card.on_key_preview(crate::views::tab_in_card).on_escape(closes).child(crate::views::outside(|s| {
        s.close_reader_card();
    }));
    Some(card.child(body).anchored("reader-look", Side::Bottom, Align::Center, space::S5).transition(crate::menus::pop(Side::Bottom, Align::Center)))
}

fn shaped(form: Form, words: &str, px: f32, p: &Palette) -> El {
    let body = |words: &str| text(words.to_owned()).font(serif(px, 400.0, px * 1.72)).color(p.ink).wrap().selectable(true);
    match form {
        Form::Heading => text(words.to_owned()).font(serif(px * 1.3, 700.0, px * 1.65)).role("heading").color(p.ink).wrap().selectable(true),
        Form::Paragraph => body(words),
        Form::Item(number) => {
            let mark = number.map_or("•".into(), |n| format!("{n}."));
            let wide = px * if mark.len() > 3 { 2.6 } else { 1.7 };
            let mark = text(mark).font(serif(px, 400.0, px * 1.72)).color(p.ink_muted);
            row().w_full().child(el().w(wide).child(mark)).child(body(words).grow(1.0).shrink().min_w(0.0))
        }
        Form::Quote => {
            let line = el().pin(Some(0.0), Some(0.0), None, Some(0.0)).w(3.0).radius(1.5).fill(p.accent);
            el().w_full().pl(px * 1.3).child(line).child(body(words).color(p.ink_muted).grow(1.0).shrink().min_w(0.0))
        }
        Form::Code => {
            let code = text(words.to_owned()).font(TextStyle::new(px * 0.82, 400.0).lh(px * 1.35).mono()).color(p.ink).wrap().selectable(true);
            el().w_full().px(px).py(px * 0.8).radius(radius::row()).fill(p.hover).child(code.grow(1.0).shrink().min_w(0.0))
        }
    }
}

pub fn view(s: &State, r: &Reader, p: &Palette) -> El {
    let px = SIZES[s.reader_choice(SIZE, SIZES.len(), UNSET_SIZE)];
    let wide = s.reader_choice(WIDE, 2, 0) == 1;
    let side = if page_bar::roomy(s) { 48.0 } else { space::S7 };
    let article = &r.article;
    let tab = s.active_tab();
    let date = browser_core::shield_card::long_date(&article.date);
    let about = [article.byline.clone(), date, format!("{} min read", article.minutes())];
    let about = about.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" · ");
    let about = row()
        .gap(space::S4 + 1.0)
        .center_y()
        .children(tab.map(|t| favicon(t, 18.0, p, s.drawn_dark.get())))
        .child(text(about).font(TextStyle::new(14.0, 400.0)).color(p.ink_muted).wrap().shrink().min_w(0.0));
    let big = px * 2.25;
    let title = text(article.title.clone()).font(serif(big, 700.0, big * 1.12).tracking(big * -0.018)).color(p.ink);
    let words = col()
        .w_full()
        .max_w(px * if wide { 44.0 } else { 34.0 } + 2.0 * side)
        .px(side)
        .pt(page_bar::UNDER + 28.0)
        .pb(80.0)
        .children(tab.map(|t| text(t.host.clone()).font(TextStyle::new(14.0, 700.0)).color(p.accent).truncate().mb(space::S4)))
        .child(title.role("heading").wrap().selectable(true))
        .child(about.mt(space::S6))
        .child(el().h(1.0).w_full().fill(p.line).mt(space::S7).mb(px * 1.4));
    let now = r.reading.as_ref().map(|r| r.block);
    let blocks = article.blocks.iter().enumerate().map(|(i, (form, words))| {
        let before = i.checked_sub(1).map(|i| article.blocks[i].0);
        let above = match (before, form) {
            (None, _) => 0.0,
            (Some(Form::Item(_)), Form::Item(_)) => 0.4,
            (Some(Form::Heading), _) => 0.7,
            (_, Form::Heading) => 1.8,
            _ => 1.1,
        };
        // The block being read stands on a tint that reaches a little past its words.
        col()
            .key(format!("block-{i}"))
            .w_full()
            .mt(px * above)
            .mx(-space::S4)
            .px(space::S4)
            .radius(radius::row())
            .fill(if now == Some(i) { p.hover } else { Color::TRANSPARENT })
            .child(shaped(*form, words, px, p))
    });
    let words = words.child(col().w_full().children(blocks));
    let (scrolled, waker) = (r.scrolled.clone(), s.engine.waker.clone());
    let follow = move |at: ScrollPos| {
        let was = scrolled.get();
        let now = was.to(at.offset[1].clamp(0.0, at.max[1].max(0.0)));
        scrolled.set(now);
        if let Some(waker) = waker.as_ref().filter(|_| was.away != now.away) {
            waker();
        }
    };
    let page = col().key("reader-scroll").grow(1.0).w_full().min_h(0.0).items_center().scroll(ScrollSpec::default()).on_scroll_offset(follow);
    let page = page.clip_fade_linear(0.0, page_bar::UNDER, 0.0, 0.0).child(words);
    let reader = col().key("reader").label("Reader").grow(1.0).w_full().min_h(0.0).transition(fades(s, false)).enter_delay(AFTER);
    reader.on_layout(|s: &mut State, [_, _, w, _]: [f32; 4]| s.library.room = Some(w)).child(page).child(bar(s, r))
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
        let article = Article { title: "a".repeat(5000), byline: String::new(), date: String::new(), blocks: Vec::new() };
        let r = Reader::new(TabKey { private: false, id: 1 }, "https://a.test/".into(), article);
        assert!(r.article.title.chars().count() < 1000);
        assert_eq!(SIZES[s.reader_choice(SIZE, SIZES.len(), UNSET_SIZE)], 18.0);
    }
}
