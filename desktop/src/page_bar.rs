// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The bar that floats over what Tarn shows in a web page's place, such as the reader or a page's
//! source.

use rune::{Color, El, Tx, el, row, text};

use crate::design::{Palette, radius, space, text as type_};
use crate::icons::glyph;
use crate::state::State;
use crate::tip::Tip;

const HEIGHT: f32 = 42.0;
const TOP: f32 = 10.0;
/// Where what lies under the bar begins, clear of it.
pub const UNDER: f32 = TOP + HEIGHT + 18.0;
const ITEM: f32 = 34.0;
/// From this width of the page on, the actions have words.
const ROOMY: f32 = 620.0;

pub fn palette(s: &State) -> Palette {
    s.sheet_palette(HEIGHT, s.drawn_dark.get())
}

pub fn roomy(s: &State) -> bool {
    s.page_room() >= ROOMY
}

pub fn bar(s: &State, label: &'static str, items: Vec<El>) -> El {
    let sheet = row().key("page-bar").role("toolbar").label(label).h(HEIGHT).px(space::S2 + 1.0).gap(space::S2).center_y().shrink().min_w(0.0);
    let sheet = s.glass(Some("page-bar"), sheet, HEIGHT, HEIGHT / 2.0, s.drawn_dark.get()).children(items);
    row().key("page-bar-place").pin(Some(0.0), Some(TOP), Some(0.0), None).h(HEIGHT).px(space::S4).center().child(sheet)
}

/// An action whose `face` is an icon, words or both; `label` says what they do not.
pub fn action(key: impl Into<String>, label: &str, face: Vec<El>, p: &Palette, act: impl Fn(&mut State, &mut Tx) + 'static) -> El {
    let item = row().key(key.into()).role("button").label(label.to_owned()).focusable(true).h(ITEM).min_w(ITEM).px(space::S4 + space::S1);
    item.gap(space::S3).radius(radius::CONTROL).center().hover_fill(p.hover).press_fill(p.press).on_press(act).children(face)
}

pub fn words(says: &str, p: &Palette) -> El {
    text(says.to_owned()).font(type_::STRONG).color(p.ink)
}

pub fn icon(name: &'static str, p: &Palette) -> El {
    glyph(name, 14.0, p.ink)
}

/// An icon with `label` beside it, or in its tip where the bar has no room.
pub fn labelled(s: &State, key: &'static str, name: &'static str, label: &str, p: &Palette, act: impl Fn(&mut State, &mut Tx) + 'static) -> El {
    if roomy(s) {
        return action(key, label, vec![icon(name, p), words(label, p)], p, act);
    }
    action(key, label, vec![icon(name, p)], p, act).tip(label, None)
}

/// The action that leaves.
pub fn done(s: &State, key: &'static str, label: &'static str, p: &Palette, act: impl Fn(&mut State, &mut Tx) + 'static) -> El {
    let shown = s.shown_theme(s.drawn_dark.get());
    let t = &shown.active.parsed.tokens;
    let ink = Color::srgba(t.on_accent());
    action(key, label, vec![text(label).font(type_::STRONG).color(ink)], p, act).fill(Color::srgba(t.accent)).hover_fill(Color::srgba(t.accent_hover()))
}

pub fn line(p: &Palette) -> El {
    el().w(1.0).h(20.0).mx(space::S1).fill(p.line)
}

pub fn title(name: &'static str, words: &'static str, p: &Palette) -> El {
    row().px(space::S4 + space::S1).gap(space::S4).center_y().child(icon(name, p)).child(text(words).font(type_::HEADER).color(p.ink))
}
