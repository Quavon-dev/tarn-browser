// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A row's own menu, which opens beside the menu the row is in while that one stays open.

use std::time::Duration;

use rune::{FocusGroupMove, HasPopup, Key, KeyEvent, PointerEvent, ScrollSpec};

use super::*;

/// How long the pointer rests on a row before its submenu opens, or before another row closes it.
const REST: Duration = Duration::from_millis(120);
/// How long a submenu stays open over other rows after the pointer last moved towards it.
const GRACE: f64 = 0.1;

pub struct Open {
    pub row: usize,
    pointer: Option<(f32, f32)>,
    /// When the pointer last moved towards the submenu.
    towards: Option<f64>,
}

fn key(row: usize) -> String {
    format!("submenu-{row}")
}

fn holds(rect: [f32; 4], (x, y): (f32, f32)) -> bool {
    x >= rect[0] && x <= rect[0] + rect[2] && y >= rect[1] && y <= rect[1] + rect[3]
}

/// Whether the pointer going on from `from` past `to` would meet the near edge of `rect`.
fn towards(from: (f32, f32), to: (f32, f32), rect: [f32; 4]) -> bool {
    const SLACK: f32 = 8.0;
    let edge = if from.0 < rect[0] { rect[0] } else { rect[0] + rect[2] };
    let (step, way) = (to.0 - from.0, edge - from.0);
    if step * way <= 0.0 {
        return false;
    }
    let y = from.1 + (to.1 - from.1) * way / step;
    y >= rect[1] - SLACK && y <= rect[1] + rect[3] + SLACK
}

fn glide(s: &State, tx: &mut Tx) {
    if s.still() { tx.instant() } else { tx.animated() }
}

fn of(m: &OpenMenu, row: usize) -> Option<(&Item, &Submenu)> {
    match m.entries.get(row)? {
        Entry::Item(it) if it.enabled => Some((it, it.submenu.as_ref()?)),
        _ => None,
    }
}

/// Opens the submenu of `row`; `enter` takes the keyboard to its first item.
pub fn show(s: &mut State, row: usize, enter: bool, tx: &mut Tx) {
    let Some(first) = s.menu.as_ref().and_then(|m| of(m, row)).map(|(_, sub)| sub.entries.iter().position(|e| matches!(e, Entry::Item(it) if it.enabled)))
    else {
        return;
    };
    if s.menu.as_ref().is_some_and(|m| m.open.as_ref().is_none_or(|o| o.row != row)) {
        close(s, tx);
        if let Some(m) = &mut s.menu {
            m.open = Some(Open { row, pointer: None, towards: None });
        }
        glide(s, tx);
    }
    if let Some(first) = first.filter(|_| enter) {
        tx.focus_when_shown(format!("sub-item-{first}"), true);
    }
}

/// Closes the open submenu and hands the keyboard back to its row; whether one was open.
pub fn close(s: &mut State, tx: &mut Tx) -> bool {
    let Some(open) = s.menu.as_mut().and_then(|m| m.open.take()) else { return false };
    if tx.focus_within(&key(open.row)) {
        let ring = tx.focus_visible();
        tx.focus(format!("item-{}", open.row), ring);
    }
    glide(s, tx);
    true
}

/// Closes the menu on a press outside it and its submenu.
pub fn outside(open: Option<usize>) -> El {
    el().key("outside").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).a11y_hidden().on_any_press(move |_: &mut State, _, pt: PointerEvent, tx: &mut Tx| {
        if holds([0.0, 0.0, pt.w, pt.h], (pt.x, pt.y)) {
            return;
        }
        let at = (pt.window_x, pt.window_y);
        tx.read_layout(open.map(key).unwrap_or_default(), move |s: &mut State, rect, tx| {
            if !rect.is_some_and(|r| holds(r, at)) {
                close_menu(s);
                tx.instant();
            }
        });
    })
}

/// What keeps the submenu of `open` in step with the menu `list`: Right, the arrows, the pointer.
pub fn tracked(list: El, open: Option<usize>) -> El {
    let list = list.on_key(|s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
        if ev.key == Key::Tab {
            return true;
        }
        let row = tx.focused().and_then(|k| k.strip_prefix("item-")).and_then(|i| i.parse().ok());
        let Some(row) = row.filter(|row| ev.key == Key::Right && s.menu.as_ref().is_some_and(|m| of(m, *row).is_some())) else { return false };
        show(s, row, true, tx);
        true
    });
    let Some(row) = open else { return list };
    list.on_focus_group_move(move |s: &mut State, to: FocusGroupMove, tx: &mut Tx| {
        if to.key.as_deref() != Some(&*format!("item-{row}")) {
            close(s, tx);
        }
    })
    .on_pointer_move_local(move |_: &mut State, pt: PointerEvent, tx: &mut Tx| {
        let at = (pt.window_x, pt.window_y);
        tx.read_layout(key(row), move |s: &mut State, rect, tx| {
            let Some(open) = s.menu.as_mut().and_then(|m| m.open.as_mut()) else { return };
            if open.pointer.replace(at).zip(rect).is_some_and(|(from, rect)| towards(from, at, rect)) {
                open.towards = Some(tx.clock());
            }
        });
    })
}

fn rested(s: &mut State, row: usize, tx: &mut Tx) {
    let Some(m) = &s.menu else { return };
    if m.open.as_ref().is_some_and(|o| o.row == row) {
        return;
    }
    if m.open.as_ref().and_then(|o| o.towards).is_some_and(|at| tx.clock() - at < GRACE) {
        return tx.defer_hover_enter(Duration::from_secs_f64(GRACE));
    }
    if of(m, row).is_some() {
        show(s, row, false, tx);
    } else {
        close(s, tx);
    }
}

/// Makes `r`, the menu's row `i` for `it`, open its submenu or close another row's.
pub fn row(r: El, i: usize, it: &Item, open: bool, p: &Palette) -> El {
    let r = r.hover_delays(REST, Duration::ZERO).on_hover_change(move |s: &mut State, inside: bool, tx: &mut Tx| {
        if inside {
            rested(s, i, tx);
        }
    });
    if it.submenu.is_none() || !it.enabled {
        return r;
    }
    // Reaches past the menu's padding, so the submenu starts at the menu's edge and level with the row.
    let edge = Some(-space::S2);
    let r = r.has_popup(HasPopup::Menu).expanded(open).child(el().key(format!("beside-{i}")).pin(edge, edge, edge, edge).a11y_hidden());
    if open { r.fill(p.hover) } else { r }
}

/// How high the panel of `entries` is, as `rows` draws them.
pub(super) fn tall(entries: &[Entry]) -> f32 {
    let one = |e: &Entry| match e {
        Entry::Separator => 1.0 + 2.0 * space::S2,
        Entry::Header(_) => 26.0,
        Entry::Item(_) | Entry::View(_) => size::BUTTON,
    };
    entries.iter().map(one).sum::<f32>() + 2.0 * space::S2
}

/// The submenu of `row`, beside the menu `m`; one too long for the window scrolls.
pub fn view(s: &State, m: &OpenMenu, row: usize, glass: bool, p: &Palette) -> Option<El> {
    let (it, sub) = of(m, row)?;
    let (long, glass) = (tall(&sub.entries), glass && !guarded(&sub.entries));
    let most = s.size().map_or(f32::MAX, |[_, h]| h - 2.0 * size::HEADER);
    let sheet = Sheet { width: m.width, tall: long.min(most), glass };
    let (list, p) = sheet.panel(s, key(row), p);
    let p = &p;
    let items = rows(s, p, &sub.entries, |i, it| {
        let id = it.id.clone();
        item_row(format!("sub-item-{i}"), it, p, move |s, tx| {
            pick(s, row, &id, tx);
            tx.instant();
        })
    });
    // The glass is laid out with the panel, so what scrolls is a list of its own in it.
    let items = if long > most { vec![col().h(most - 2.0 * space::S2).scroll(ScrollSpec::default()).children(items)] } else { items };
    Some(
        list.label(it.title.clone())
            .anchored(format!("beside-{row}"), Side::Right, Align::Start, space::S1)
            .anchored_in("window")
            .anchored_round()
            .transition(sheet.shows(s, Side::Right, Align::Start))
            .on_escape(|s: &mut State, tx: &mut Tx| {
                close(s, tx);
            })
            .on_key(|s: &mut State, ev: &KeyEvent, tx: &mut Tx| ev.key == Key::Tab || ev.key == Key::Left && close(s, tx))
            .children(items),
    )
}

/// Closes the menus and runs what the item `id` in the submenu of `row` does.
pub fn pick(s: &mut State, row: usize, id: &str, tx: &mut Tx) {
    if let Some(m) = s.menu.take()
        && let Some((_, sub)) = of(&m, row)
    {
        (sub.pick)(s, id, tx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pointer_is_on_its_way_to_a_submenu_on_either_side() {
        let right = [200.0, 50.0, 100.0, 120.0];
        assert!(towards((100.0, 60.0), (110.0, 70.0), right));
        assert!(towards((100.0, 60.0), (110.0, 60.0), right));
        assert!(!towards((100.0, 60.0), (100.0, 70.0), right), "straight down");
        assert!(!towards((100.0, 60.0), (90.0, 70.0), right), "away from it");
        assert!(!towards((100.0, 60.0), (101.0, 70.0), right), "past its lower corner");
        let left = [0.0, 50.0, 80.0, 120.0];
        assert!(towards((100.0, 60.0), (95.0, 65.0), left));
        assert!(!towards((100.0, 60.0), (105.0, 65.0), left));
    }
}
