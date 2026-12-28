// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Setup on a fresh install (`browser_core::onboarding`): five scenes over the whole window, then,
//! for who wants them, every detail beside the sidebar. Browsing past it is fine; it waits on the
//! start page until finished or skipped.

mod details;
mod flow;
pub mod intro;
mod look;
mod preview;
pub mod scenes;

use browser_core::focus::arrow_choice;
use browser_core::onboarding::tour::{self, Bring, Look, SAMPLE_LABEL, START_FRESH, Scene};
use browser_core::onboarding::{Client, Source, Step, pin_label, shield_note};
use browser_core::shield_card::thousands;
use rune::{Anim, Key, KeyEvent, Pixels, Shape, SurfaceFit, Transition};

use super::*;
use crate::icons::brand as brand_glyph;
use flow::Origin;
pub use flow::Setup;

/// Below this room for the questions, choices beside each other wrap.
const NARROW: f32 = 300.0;

/// Setup's detail steps in place of the start page, while they show.
pub fn view(s: &State) -> Option<El> {
    let setup = s.setup_shown().filter(|setup| setup.flow.scene().is_none())?;
    let dark = s.drawn_dark.get();
    let shown = s.shown_theme(dark);
    let age = if s.still() { f32::MAX } else { setup.since.elapsed().as_secs_f32() };
    let d = details::Draw { s, setup, t: &shown.active.parsed.tokens, light: !dark, age };
    let below = if s.layout == Layout::Gestures { size::HEADER } else { 0.0 };
    let left = if s.docked() { 0.0 } else { size::INSET };
    let (w, h) = setup.room.unwrap_or_else(|| {
        let [_, _, w, h] = s.bar.page;
        ((w - left - size::INSET).max(0.0), (h - 2.0 * size::INSET - below).max(0.0))
    });
    let page = el().key("setup").on_key_preview(flow::stage_key).label("Set up Tarn").grow(1.0).w_full().min_h(0.0);
    let page = page.on_layout(|s: &mut State, [_, _, w, h]: [f32; 4]| {
        s.library.room = Some(w);
        if let Some(setup) = &mut s.setup {
            setup.room = Some((w, h));
        }
    });
    let place = col().grow(1.0).w_full().min_h(0.0).pl(left).pr(size::INSET).pt(size::INSET).pb(below + size::INSET);
    Some(place.child(page.child(details::page(&d, w, h))))
}

/// `items` in rows of `most`, each as wide as the others.
fn grid(items: Vec<El>, most: usize) -> El {
    let mut rows = Vec::new();
    let mut items = items.into_iter().peekable();
    while items.peek().is_some() {
        let line: Vec<El> = items.by_ref().take(most).collect();
        let left = most - line.len();
        rows.push(row().w_full().gap(12.0).children(line).children((0..left).map(|_| el().grow(1.0).w(0.0))));
    }
    col().w_full().gap(12.0).children(rows)
}

/// Arrow keys on the `at`th of `len` choices pick its neighbour and move the keyboard to it, as in
/// a radio group.
pub fn arrows(el: El, group: &'static str, at: usize, len: usize, pick: impl Fn(&mut State, usize) + 'static) -> El {
    el.on_key(move |s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
        let name = match ev.key {
            Key::Left => "left",
            Key::Right => "right",
            Key::Up => "up",
            Key::Down => "down",
            _ => return false,
        };
        let Some(to) = arrow_choice(name, at, len).filter(|_| ev.mods == Mods::default()) else { return false };
        pick(s, to);
        tx.focus(format!("{group}-{to}"), true);
        true
    })
}

/// `logo` for a browser found on this device.
pub fn browser_tile(icon: Option<&Pixels>, browser: import::Browser, side: f32) -> El {
    use import::Browser;
    let (brand, colour) = match browser {
        Browser::Chrome => (Source::Chrome.brand(), Source::Chrome.monogram().1),
        Browser::Brave => (Source::BraveOrEdge.brand(), Source::BraveOrEdge.monogram().1),
        Browser::Arc => (Source::Arc.brand(), Source::Arc.monogram().1),
        Browser::Dia => (None, Source::Dia.monogram().1),
        Browser::Firefox => (Source::Firefox.brand(), Source::Firefox.monogram().1),
        Browser::Edge => (None, 0x2a8fd6),
        Browser::Chromium => (None, 0x4a78d8),
    };
    logo(icon, brand, (browser.name().chars().next().unwrap_or_default(), colour), side)
}

/// The app's own icon where the device has it, else its mark on its colour, else its letter.
fn logo(icon: Option<&Pixels>, brand: Option<&'static str>, (letter, colour): (char, u32), side: f32) -> El {
    if let Some(icon) = icon {
        return el().size(side, side).radius(side * 0.22).a11y_hidden().pixels_fit(icon, SurfaceFit::Fit);
    }
    let letter = || text(letter.to_string()).font(TextStyle::new(side * 0.5, 700.0)).color(Color::WHITE);
    let mark = brand.and_then(|name| brand_glyph(name, side * 0.58, Color::WHITE)).unwrap_or_else(letter);
    el().size(side, side).radius(side * 0.28).fill(Color::srgb(colour)).center().a11y_hidden().child(mark)
}

/// A browser on a white square as large as the one in an app's icon: its icon where it is installed,
/// else its mark. Firefox shows its mark, as its icon brings a dark square of its own.
fn source_tile(setup: &Setup, (source, only): Origin, side: f32) -> El {
    use import::Browser;
    let (brand, (letter, colour)) = if only == Some(Browser::Edge) { (None, ('E', 0x2a8fd6)) } else { (source.brand(), source.monogram()) };
    let (square, colour) = (side * 0.8, Color::srgb(colour));
    let ground = el().absolute(side * 0.1, side * 0.1).size(square, square).radius(side * 0.18).fill(Color::WHITE).center();
    let tile = el().size(side, side).a11y_hidden();
    if let Some(icon) = setup.browser_icon((source, only)).filter(|_| source != Source::Firefox) {
        return tile.child(ground).child(el().absolute(0.0, 0.0).size(side, side).pixels_fit(icon, SurfaceFit::Fit));
    }
    let letter = || text(letter.to_string()).font(TextStyle::new(square * 0.6, 700.0)).color(colour);
    tile.child(ground.child(brand.and_then(|name| brand_glyph(name, square * 0.74, colour)).unwrap_or_else(letter)))
}
