// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The Import page: one glass card over the lake with the browsers found here and, for the one
//! picked, what comes with it.

use browser_core::import::confirm;
use rune::{Align, Color, El, ScrollSpec, TextStyle, Tx, col, el, row, text};

use super::{Shelf, frame};
use crate::design::{Palette, space, text as type_};
use crate::settings::welcome::{arrows, browser_tile};
use crate::state::State;

const WIDTH: f32 = 640.0;
/// What the card takes at the usual text size.
const TALL: f32 = 430.0;
const CORNER: f32 = 34.0;
const EDGE: f32 = 12.0;
/// How far below the middle the card stands, so that the mountain's peak shows over it.
const PEAK: f32 = 0.09;
const TILE: f32 = 76.0;
const HEAD: TextStyle = TextStyle::new(30.0, 700.0).tracking(-0.7).lh(36.0);
const NOTE: TextStyle = TextStyle::new(14.5, 400.0).lh(20.0);

fn says(s: &State) -> String {
    let import = &s.library.import;
    if let Some(name) = import.running() {
        return format!("Importing from {name}… You can keep browsing meanwhile.");
    }
    let refused = s.import_refused().map(str::to_owned);
    refused.or_else(|| import.note.clone()).unwrap_or_else(|| "Choose a browser to bring its data into this profile.".into())
}

fn browsers(s: &State, picked: usize, p: &Palette) -> El {
    let sources = &s.library.import.sources;
    let tiles = sources.iter().enumerate().map(|(ix, source)| {
        let (name, on) = (source.browser.name(), ix == picked);
        let several = sources.iter().filter(|other| other.browser == source.browser).count() > 1;
        let profile = browser_core::text::bounded_title(&source.label);
        let ring = el().padding(6.0).radius(TILE * 0.32 + 6.0).border(3.0, if on { p.accent } else { Color::TRANSPARENT });
        let tile = col().key(format!("source-{ix}")).role("radio").label(format!("{name} {profile}").trim().to_owned()).checked(on);
        let tile = tile.w(116.0).py(space::S4).gap(space::S2).items_center().radius(26.0).child(ring.child(browser_tile(
            s.library.import.icons.get(&source.browser),
            source.browser,
            TILE,
        )));
        let tile = tile.child(text(name).font(type_::STRONG).color(p.ink).truncate().max_w(108.0));
        let tile = tile.children(several.then(|| text(profile).font(type_::LABEL).color(p.ink_muted).truncate().max_w(108.0)));
        let tile = tile.focusable(true).hover_fill(p.hover).on_press(move |s: &mut State| s.library.import.picked = ix);
        arrows(tile, "source", ix, sources.len(), |s, to| s.library.import.picked = to)
    });
    row().key("import-sources").role("radiogroup").label("Browser").w_full().flex_wrap().justify_center().gap(space::S2).children(tiles)
}

fn from_file(s: &State, p: &Palette) -> Option<El> {
    let takes = s.import_refused().is_none() && s.library.import.running().is_none();
    takes.then(|| frame::button(s, "import-file", None, "Bookmark File…", p, |s, tx| s.pick_bookmark_file(tx)).label("Import a bookmark file"))
}

/// What comes from the picked browser, and the ways to bring it.
fn choices(s: &State, ix: usize, p: &Palette) -> Option<El> {
    let source = s.library.import.sources.get(ix)?;
    let profile = s.model.profile().and_then(|(_, id)| s.core.disk.profile(id).ok()).map(|p| p.name).unwrap_or_default();
    let ask = confirm(source, &profile, crate::native::DEVICE);
    let name = source.browser.name();
    let start = move |everything: bool| {
        move |s: &mut State, tx: &mut Tx| {
            s.start_import(ix, everything);
            if s.library.import.running().is_some() {
                tx.focus(format!("source-{ix}"), tx.focus_visible());
            }
            tx.instant();
        }
    };
    let all = if ask.cookies { format!("Import All from {name}") } else { format!("Import from {name}") };
    let ways = row().w_full().flex_wrap().justify_center().gap(10.0).child(frame::main_button(s, "import-all", None, &all, start(true)));
    let ways = ways.children(ask.cookies.then(|| frame::button(s, "import-some", None, "History and Bookmarks Only", p, start(false))));
    let ways = ways.children(from_file(s, p));
    let centred = |words: String| text(words).color(p.ink).align(Align::Center).wrap();
    let words = col().w_full().gap(space::S2).items_center().child(centred(ask.message).font(type_::STRONG.lh(18.0)));
    let words = words.child(centred(ask.detail).font(type_::BODY.lh(18.0)).color(p.ink_muted).max_w(520.0));
    Some(col().key("import-choices").w_full().gap(space::S6).child(words).child(ways))
}

pub fn page(s: &State, p: &Palette) -> El {
    let import = &s.library.import;
    if import.sources.is_empty() {
        let sub = if import.running().is_some() || import.note.is_some() || s.import_refused().is_some() {
            says(s)
        } else {
            "Copied on this device and sent nowhere".into()
        };
        let empty =
            frame::empty(s, Shelf::Import.icon(), "No supported browser found", Some("Install or open another browser on this device, then come back."), p);
        return frame::page(
            s,
            Shelf::Import,
            frame::WIDTH,
            vec![frame::head(s, Shelf::Import.label(), Some(sub), None, from_file(s, p).into_iter().collect(), p), empty],
        );
    }
    let dark = s.drawn_dark.get();
    // Light glass over a pale ground is only a grey stain on it.
    let raised = !dark && !s.shows_lake() && !s.has_backdrop();
    let p = &if raised { *p } else { s.sheet_palette(TALL, dark) };
    let picked = import.picked.min(import.sources.len() - 1);
    let refused = s.import_refused().is_some();
    let open = !refused && import.running().is_none();
    let head = text("Bring your things over").font(HEAD).color(p.ink).role("heading").align(Align::Center).wrap();
    let note = text(says(s)).key("import-note").role("status").font(NOTE).color(p.ink_muted).align(Align::Center).wrap();
    let (side, rim, gap) = if s.narrow_page() { (space::S6, 14.0, 10.0) } else { (34.0, 30.0, 20.0) };
    let body = col().w_full().px(side).gap(gap).items_center();
    let body = body.child(col().w_full().gap(6.0).items_center().child(head).child(note));
    let body = body.children((!refused).then(|| browsers(s, picked, p))).children(open.then(|| choices(s, picked, p)).flatten());
    let scroll = col().key("import-body").w_full().shrink().min_h(0.0).pt(rim).pb(rim + 2.0).scroll(ScrollSpec::default()).child(body);
    let card = col().key("import-card").w_full().max_w(WIDTH).shrink().min_h(0.0);
    let card = if raised { s.sheet_of_page(card, 20.0).fill(p.float) } else { s.glass(Some("import-card"), card, TALL, CORNER, dark) }.child(scroll);
    let room = s.size().map_or(0.0, |[_, h]| h) - frame::TOP;
    let above = (room * PEAK).min(room - TALL - 2.0 * EDGE).max(0.0);
    let place = col().grow(1.0).w_full().min_h(0.0).center().px(EDGE).pt(frame::TOP + above + EDGE).pb(EDGE);
    frame::shell(s, Shelf::Import, place.child(card))
}
