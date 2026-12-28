// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The calendar in the sidebar: one row that names the event that runs or comes next, and under it,
//! when opened, the rest of the day as a line with that event below.

use browser_core::calendar::{self, Row, TimeLine};

use super::*;

const LINE: f32 = 26.0;
const LANE: f32 = 16.0;
/// The least width an event keeps on the line, so that it can be hit.
const LEAST: f32 = 10.0;

/// Which event stands under the line: the one picked, by its title and time as the rows change with
/// the clock, else the next one.
pub fn shown(rows: &[Row], picked: Option<&(String, String)>, line: &TimeLine) -> Option<usize> {
    let picked = picked.and_then(|(title, time)| rows.iter().position(|r| (&r.title, &r.time) == (title, time)));
    picked.or(line.next.as_ref().map(|(row, _)| *row)).or((!rows.is_empty()).then_some(0))
}

pub fn row(s: &State, rows: &[Row], line: &TimeLine, open: bool, p: &Palette) -> El {
    let next = line.next.as_ref().and_then(|(row, when)| Some((rows.get(*row)?.title.clone(), when.clone())));
    let next = next.or_else(|| rows.first().map(|r| (r.title.clone(), r.time.to_lowercase())));
    let said = next.as_ref().map_or_else(|| calendar::NONE_LEFT.to_owned(), |(title, when)| format!("{title} {when}"));
    let small = |words: String| text(words).font(type_::LABEL).color(p.ink_quiet);
    let words = match next {
        Some((title, when)) => rune::row().gap(space::S2).center_y().child(small(title).truncate().shrink().min_w(0.0)).child(small(when)),
        None if open => rune::row(),
        None => rune::row().child(small(calendar::NONE_LEFT.into()).truncate()),
    };
    let body = text(calendar::TITLE).font(type_::BODY).color(p.ink);
    sidebar_row(s, "calendar-today".into(), format!("{}, {said}", calendar::TITLE), glyph("calendar", 15.0, p.ink_muted), body, false, p)
        .role("button")
        .expanded(open)
        .on_press(|s: &mut State, tx: &mut Tx| s.toggle_today(tx))
        .child(words.grow(1.0).min_w(0.0).justify_end())
}

pub fn panel(rows: &[Row], line: &TimeLine, shown: Option<usize>, still: bool, p: &Palette) -> El {
    let panel = col().key("calendar-panel").role("group").label("The rest of today").w_full().padding(space::S4).gap(space::S4).radius(radius::row());
    let panel = panel.fill(p.tile).transition(grown(Edge::Bottom, still));
    let Some((ix, event)) = shown.and_then(|ix| Some((ix, rows.get(ix)?))) else {
        return panel.child(text(calendar::NONE_LEFT).font(type_::BODY).color(p.ink_quiet));
    };
    let all_day = rows.iter().enumerate().filter(|(i, _)| !line.blocks.iter().any(|b| b.row == *i) && *i != ix).map(|(i, r)| {
        let words = text(format!("{} · {}", r.time, r.title)).font(type_::LABEL).color(p.ink_quiet).truncate();
        pick(el(), i, r, false).h(18.0).px(space::S2).radius(radius::CONTROL).hover_fill(p.hover).child(words)
    });
    let when = text(event.time.clone()).font(type_::NOTE.lh(16.0)).color(if event.now { p.accent } else { p.ink_quiet });
    let words = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .child(text(event.title.clone()).font(type_::STRONG.lh(18.0)).color(p.ink).truncate().tip_cut(&event.title))
        .child(when);
    let join = event.link.clone().map(|url| {
        rune::row()
            .key("calendar-join")
            .role("button")
            .label(format!("Join {}", event.title))
            .focusable(true)
            .h(size::BUTTON)
            .px(space::S5)
            .radius(radius::CONTROL)
            .center()
            .fill(p.hover)
            .hover_fill(p.press)
            .on_press(move |s: &mut State| s.new_tab(url.as_str()))
            .child(text("Join").font(type_::LABEL).color(p.accent))
    });
    panel
        .children((!line.blocks.is_empty()).then(|| day(rows, line, ix, p)))
        .children(all_day)
        .child(rune::row().key("calendar-event").w_full().gap(space::S4).center_y().child(words).children(join))
}

fn pick(el: El, i: usize, r: &Row, on: bool) -> El {
    let id = (r.title.clone(), r.time.clone());
    el.key(format!("event-{i}"))
        .role("button")
        .label(format!("{}, {}", r.title, r.time))
        .tip(format!("{}, {}", r.title, r.time), None)
        .a11y_selected(on)
        .focusable(true)
        .on_press(move |s: &mut State| s.bar.contents.event = Some(id.clone()))
}

/// The hours over the events' blocks, and a mark for now across them.
fn day(rows: &[Row], line: &TimeLine, shown: usize, p: &Palette) -> El {
    let each = if line.lanes > 1 { LANE } else { LINE };
    let high = each * line.lanes as f32 + space::S1 * (line.lanes - 1) as f32;
    let hours = line
        .hours
        .iter()
        .map(|(at, hour)| el().pin_frac(Some(*at), Some(0.0), None, None).child(text(hour.clone()).font(type_::NOTE.lh(14.0)).color(p.ink_quiet)));
    let blocks = line.blocks.iter().filter_map(|b| {
        let (r, on) = (rows.get(b.row)?, b.row == shown);
        // A short one late in the day is wider than its time, so it grows from its end.
        let (left, right) = if b.from > 0.5 { (None, Some(1.0 - b.to)) } else { (Some(b.from), None) };
        let place = el().pin_frac(left, None, right, None).w_frac(b.to - b.from).mt(b.lane as f32 * (each + space::S1)).min_w(LEAST).h(each);
        Some(pick(place, b.row, r, on).radius(radius::ROW.min(each / 3.0)).fill(p.accent.alpha(if on { 0.62 } else { 0.28 })).hover_fill(p.accent.alpha(0.5)))
    });
    let now = el().key("calendar-now").pin_frac(Some(line.now), Some(0.0), None, Some(0.0)).w(space::S1).radius(1.0).fill(p.danger).a11y_hidden();
    col()
        .key("calendar-line")
        .role("list")
        .label("Time line")
        .w_full()
        .gap(space::S1)
        .child(el().w_full().h(14.0).children(hours).a11y_hidden())
        .child(el().w_full().h(high).children(blocks).child(now))
}
