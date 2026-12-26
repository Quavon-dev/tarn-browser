//! The history: a day at a time beside a line in the colours of the sky, the newest first, with the
//! last seven days as a strip to pick one from.

use browser_core::history_days::{self as days, Day, WeekDay};
use rune::{Color, El, GrowthSpec, TextEdit, TextStyle, Tx, col, el, row, text};

use super::view::{self, acts, page_menu, row_tool, search, site_tile};
use super::{Row, Shelf, frame};
use crate::design::{Palette, space, text as type_};
use crate::menus::{more, shared::opens_here};
use crate::state::State;
use crate::tip::Tip;

/// The widest the page gets, with its margins.
const WIDTH: f32 = 864.0;
const TITLE: TextStyle = TextStyle::new(38.0, 700.0).tracking(-1.0);
const DAY: TextStyle = TextStyle::new(22.0, 700.0).tracking(-0.4);
/// The line beside a day's pages, and how far before them it stands.
const LINE: f32 = 6.0;
const BEFORE: f32 = 33.0;
const DOT: f32 = 14.0;
const VISIT: f32 = 57.0;
/// A further page of a site, and where it stands under the first one's title.
const UNDER: f32 = 28.0;
const INDENT: f32 = 60.0;
/// The tallest bar of the week, and the one of a day without pages.
const BAR: f32 = 36.0;
const LEAST: f32 = 4.0;

impl State {
    /// Shows one day of the history alone, or all of it again.
    pub fn pick_day(&mut self, day: Option<i64>) {
        self.library.day = day;
        self.library.query = TextEdit::new("");
        self.library.query.focused = true;
        self.library.picked = None;
        self.refresh_library();
    }

    fn searches_history(&self) -> bool {
        !self.library.query.text.trim().is_empty()
    }
}

/// The rows for `days`, each day's heading first.
pub fn rows(days: Vec<Day>, page: impl Fn(usize) -> (String, String)) -> Vec<Row> {
    let mut rows = Vec::new();
    for day in days {
        rows.push(Row::Day { start: day.start, name: day.name, note: day.note() });
        for (part, stays) in day.parts {
            rows.push(Row::Part(day.start, part.label()));
            for stay in stays {
                let mut note = Some(stay.note());
                rows.extend(stay.pages.into_iter().map(|(ix, clock)| {
                    let (url, title) = page(ix);
                    Row::Visit { url, title, clock, note: note.take() }
                }));
            }
        }
    }
    rows
}

/// How wide the times are, with the line after them.
fn times(s: &State) -> f32 {
    if s.narrow_page() { 84.0 } else { 118.0 }
}

fn week(s: &State, p: &Palette) -> El {
    let most = s.library.week.iter().map(|d| d.pages).max().unwrap_or(0).max(1) as f32;
    let (picked, shown) = (s.library.day, titled(s).map(|d| d.start));
    let day = |d: &WeekDay| {
        let (start, on) = (d.start, shown == Some(d.start));
        let bar = el().size(10.0, LEAST + (BAR - LEAST) * d.pages as f32 / most).radius(5.0).fill(p.accent);
        let words = text(d.letter()).font(if on { type_::STRONG } else { type_::NOTE }).color(if on { p.ink } else { p.ink_muted });
        let b = col().key(format!("week-{start}")).role("button").label(d.label()).focusable(true).a11y_selected(picked == Some(start));
        let b = b.w(42.0).h(BAR + 33.0).pt(6.0).pb(7.0).gap(5.0).items_center().justify_end();
        let b = if on { s.sheet_of_page(b, 13.0) } else { b.radius(13.0) };
        b.hover_fill(p.hover)
            .tip(d.label(), None)
            .on_press(move |s: &mut State, tx: &mut Tx| {
                s.pick_day((s.library.day != Some(start)).then_some(start));
                tx.instant();
            })
            .child(if on { bar } else { bar.opacity(0.38) })
            .child(words)
    };
    row().key("week").role("group").label("The last seven days").gap(space::S3).items_end().children(s.library.week.iter().map(day))
}

/// The day the page's title names: the one picked, else today; none over what a search found.
fn titled(s: &State) -> Option<&WeekDay> {
    let week = &s.library.week;
    if s.searches_history() { None } else { week.iter().find(|d| s.library.day == Some(d.start)).or(week.last()) }
}

fn head(s: &State, p: &Palette) -> El {
    let (title, note) = titled(s).map_or_else(
        || {
            let found = s.library.rows.iter().filter(|r| matches!(r, Row::Visit { .. })).count();
            (Shelf::History.label(), format!("{} found", browser_core::space_share::plural(found, "page")))
        },
        |d| (d.name, d.note()),
    );
    let back = s.library.day.map(|_| {
        frame::back("all-days", "All Days".into(), "Back to all days", p, |s, tx| {
            s.pick_day(None);
            tx.instant();
        })
    });
    let words = col()
        .min_w(0.0)
        .children(back)
        .child(text(title).font(TITLE.lh(40.0)).color(p.ink).role("heading").truncate())
        .child(text(note).font(TextStyle::new(15.0, 400.0).lh(20.0)).color(p.ink_muted).truncate());
    let head = if s.narrow_page() {
        col().gap(space::S5).child(words.w_full()).child(week(s, p))
    } else {
        row().items_end().child(words.grow(1.0).shrink()).child(week(s, p))
    };
    head.w_full().mt(30.0).mb(18.0)
}

/// The pages of one day, only those in sight built, beside its line.
fn day(s: &State, start: i64, range: std::ops::Range<usize>, p: &Palette) -> El {
    let (from, ink, left) = (range.start, *p, times(s));
    let shown = s.shown_theme(s.drawn_dark.get());
    let line = col().a11y_hidden().pin(Some(left - BEFORE - LINE / 2.0), Some(6.0), None, Some(6.0)).w(LINE).clip_rounded(LINE / 2.0);
    let line = if shown.active.parsed.tokens.outlined() {
        line.fill(p.line)
    } else {
        let of = |c: u32| Color::srgba(c << 8 | 0xff);
        line.children(days::SKY.map(|(share, top, bottom)| el().w_full().min_h(0.0).grow(share).gradient(of(top), of(bottom))))
    };
    let rows = col().key(format!("day-{start}-rows")).w_full().growth(GrowthSpec::default()).virtual_rows(
        range.len(),
        VISIT,
        move |s: &State, i| view::row_key(s, from + i).into(),
        move |s: &State, i| view::draw_row(s, from + i, &ink),
    );
    col().w_full().child(line).child(rows)
}

pub fn part(s: &State, words: &'static str, p: &Palette) -> El {
    let words = text(words).font(type_::HEADER).color(p.ink_muted).role("heading");
    row().w_full().h(38.0).pt(10.0).pl(times(s)).center_y().child(words)
}

/// A page visited: its time, a mark on the day's line, and its row. Without a `note` it is a further
/// page of the site above it.
pub fn visit(s: &State, key: String, item: &Row, on: bool, p: &Palette, open: impl Fn(&mut State, &mut Tx) + 'static) -> El {
    let Row::Visit { url, title, clock, note } = item else { return el() };
    let (gone, left) = (url.clone(), times(s));
    let anchor = format!("{key}-row");
    let (from, name) = (url.clone(), title.clone());
    let tools = vec![
        row_tool(format!("{key}-more"), "ellipsis", "Page options", p, page_menu(anchor.clone(), url, title, None)),
        row_tool(format!("{key}-remove"), "close", "Remove from history", p, move |s, tx| {
            s.remove_visit(&gone);
            s.refresh_library();
            tx.instant();
        }),
    ];
    let says = format!("{title}, {clock}");
    let time = |words: &str| text(words.to_owned()).font(type_::NOTE).color(p.ink_muted);
    let hears = |r: El| opens_here(s, r.label(says).on_press(open), &anchor, move |s, at, tx| more::page(s, &from, &name, None, at, tx));
    let Some(note) = note else {
        let r = row()
            .key(format!("{key}-row"))
            .role("listitem")
            .focusable(true)
            .hover_group()
            .grow(1.0)
            .min_w(0.0)
            .h(UNDER)
            .pl(space::S5)
            .pr(space::S5)
            .gap(space::S3)
            .radius(9.0)
            .center_y()
            .fill(if on { p.press } else { Color::TRANSPARENT })
            .hover_fill(p.hover)
            .child(text(title.clone()).font(type_::BODY).color(p.ink_muted).truncate().grow(1.0).shrink().min_w(0.0))
            .child(row().center_y().gap(space::S1).group_opacity(0.0, 1.0).child(time(clock)).children(tools));
        let aside = el().size(1.5, UNDER).fill(p.line);
        return row().w_full().h(UNDER).pl(left + INDENT).child(aside).child(hears(r));
    };
    let ([ground, _], _) = crate::backdrop::ground(s, p);
    let dot = el().absolute(left - BEFORE - DOT / 2.0, (VISIT - DOT) / 2.0).size(DOT, DOT).radius(DOT / 2.0).fill(ground).border(3.0, p.ink);
    let r = view::line(key, site_tile(s, url, "globe", view::TILE, p), title.clone(), (note.clone(), p.ink_muted), on, p, tools);
    let time = row().w(left - space::S3).pl(space::S4).center_y().child(time(clock));
    row().w_full().h(VISIT).center_y().child(dot).child(time).child(col().grow(1.0).min_w(0.0).child(hears(r)))
}

pub fn page(s: &State, p: &Palette) -> El {
    let find = row().w_full().gap(10.0).mb(space::S5).center_y().child(search(s, Shelf::History, p).grow(1.0)).children(acts(s, Shelf::History, p));
    let mut content = vec![head(s, p), find];
    let rows = &s.library.rows;
    if let [Row::Note(note)] = &rows[..] {
        content.push(frame::empty(s, if s.searches_history() { "search" } else { "history" }, note, None, p));
    }
    let titled = titled(s).map(|d| d.start);
    let starts: Vec<usize> = (0..rows.len()).filter(|i| matches!(rows[*i], Row::Day { .. })).collect();
    for (n, at) in starts.iter().enumerate() {
        let Row::Day { start, name, note } = &rows[*at] else { continue };
        if titled != Some(*start) {
            let name = text(*name).font(DAY.lh(28.0)).color(p.ink).role("heading");
            content.push(
                row()
                    .w_full()
                    .mt(space::S7)
                    .mb(space::S2)
                    .gap(10.0)
                    .items_end()
                    .child(name)
                    .child(text(note.clone()).font(type_::BODY).color(p.ink_muted).pb(3.0)),
            );
        }
        content.push(day(s, *start, at + 1..starts.get(n + 1).copied().unwrap_or(rows.len()), p));
    }
    frame::page(s, Shelf::History, WIDTH, content)
}
