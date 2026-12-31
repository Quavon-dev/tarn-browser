// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The snapshots as hands of cards, one card for each of the first sites with its icon. The system's
//! screenshots run below as a film strip: their names and dates only, as Tarn never opens them.

use std::collections::HashMap;

use browser_core::pages::letter_tile;
use browser_core::snapshot::{SpaceSnapshot, tone};
use rune::{Color, El, ScrollSpec, TextStyle, Tx, col, el, row, text};
use store::Id;

use super::view::{acts, rename_field, search, tool};
use super::{Row, Shelf, Stamp, entries, frame};
use crate::design::{Palette, space, text as type_};
use crate::icons::glyph;
use crate::menus::shared::opens_here;
use crate::state::State;
use crate::tip::Tip;

const GAP: f32 = 20.0;
/// The least room a hand needs, and how tall it is.
const HAND: f32 = 270.0;
const TALL: f32 = 200.0;
const NAME: TextStyle = TextStyle::new(18.0, 650.0).tracking(-0.2);
const FRAME: (f32, f32) = (222.0, 134.0);
/// Each card's width and height, how far it lies from the middle and from the top, its turn in degrees and the
/// tile its icon has. The last one lies on top.
const CARDS: [[f32; 6]; 3] = [[150.0, 116.0, -62.0, 34.0, -9.0, 50.0], [154.0, 120.0, 60.0, 30.0, 9.0, 50.0], [168.0, 130.0, 0.0, 16.0, 0.0, 62.0]];

/// What each snapshot shows of itself, read while the page shows.
#[derive(Default)]
pub struct Hands {
    read: Option<Stamp>,
    /// How many tabs, and the addresses of its first sites; none for one that cannot be read.
    of: HashMap<Id, (usize, Vec<String>)>,
    /// The hand under the pointer or with the keyboard, which spreads.
    spread: Option<Id>,
}

impl State {
    pub(super) fn poll_hands(&mut self) -> bool {
        let shown = self.library.shelf == Some(Shelf::Snapshots);
        let Some(profile) = self.saved_profile().filter(|_| shown) else {
            self.library.hands = Hands::default();
            return false;
        };
        let (disk, hands) = (&self.core.disk, &mut self.library.hands);
        if hands.read == self.library.stamp {
            return false;
        }
        hands.read = self.library.stamp.clone();
        let ids = self.library.rows.iter().filter_map(|r| if let Row::Entry { id, .. } = r { Some(*id) } else { None });
        hands.of = ids
            .filter_map(|id| {
                let saved = SpaceSnapshot::load(disk, profile, id).ok()?;
                Some((id, (saved.tabs.len(), saved.sites(CARDS.len()).into_iter().map(str::to_owned).collect())))
            })
            .collect();
        true
    }

    fn spread_hand(&mut self, id: Id, on: bool, tx: &mut Tx) {
        let spread = &mut self.library.hands.spread;
        *spread = if on { Some(id) } else { spread.filter(|open| *open != id) };
        tx.animated();
    }
}

fn card(s: &State, url: Option<&str>, at: usize, spread: bool, room: f32, p: &Palette) -> El {
    let [w, h, x, y, turn, side] = CARDS[at];
    let reach = if spread { 1.25 } else { 1.0 };
    let host = url.and_then(browser_core::command::host_of);
    let icon = host.as_deref().and_then(|host| s.host_icon(host));
    let letter = host.as_deref().filter(|_| icon.is_none()).and_then(letter_tile).map(|(letter, colour)| (letter, colour << 8 | 0xff));
    let own = icon.as_ref().and_then(|px| px.with_rgba(|_, _, rgba| tone(rgba)).flatten()).or(letter.map(|(_, colour)| colour));
    let own = own.filter(|_| !s.outlined(s.drawn_dark.get()));
    let [fill, edge] = super::easel::card(s);
    let ring = if own.is_some() { Color::WHITE.alpha(0.3) } else { edge };
    let mark = match (&icon, letter) {
        (Some(px), _) => el().size(side * 0.52, side * 0.52).pixels_fit(px, rune::SurfaceFit::Fit),
        (_, Some((letter, _))) => text(letter.to_string()).font(TextStyle::new(side * 0.44, 700.0)).color(Color::WHITE),
        _ => glyph("globe", side * 0.45, p.ink_muted),
    };
    let tile = el()
        .size(side, side)
        .radius(side * 0.29)
        .fill(letter.map_or(fill, |(_, colour)| Color::srgba(colour)))
        .border(1.5, ring)
        .shadow(4.0, 12.0, p.shadow)
        .center()
        .child(mark);
    let card = el().absolute((room - w) / 2.0, y).size(w, h).radius(14.0).fill(own.map_or(fill, Color::srgba)).border(0.5, edge);
    let card = card.shadow(8.0, 24.0, p.shadow).center().child(tile).offset(x * reach, 0.0).rotate((turn * reach).to_radians());
    let motion = if s.still() { crate::design::motion::INSTANT } else { crate::design::motion::PANEL };
    card.offset_motion(motion).rotate_motion(motion)
}

fn hand(s: &State, ix: usize, room: f32, p: &Palette) -> Option<El> {
    let Row::Entry { id, title, detail, .. } = s.library.rows.get(ix)? else { return None };
    let (id, anchor) = (*id, format!("entry-{id}-row"));
    let hands = &s.library.hands;
    let (tabs, sites) = hands.of.get(&id).map_or((None, &[][..]), |(tabs, sites)| (Some(*tabs), sites.as_slice()));
    let says = tabs.map_or_else(|| detail.clone(), |n| format!("{n} {}, {detail}", if n == 1 { "tab" } else { "tabs" }));
    let picked = s.library.picked == Some(ix);
    let spread = picked || hands.spread == Some(id);
    // The first site lies on top, in the middle.
    let cards = [(0, sites.get(1)), (1, sites.get(2))].into_iter().filter(|(_, site)| site.is_some()).chain([(2, sites.first())]);
    let fan = el().w_full().h(TALL).a11y_hidden().children(cards.map(|(at, site)| card(s, site.map(String::as_str), at, spread, room, p)));
    let name = if s.library.renaming.as_ref().is_some_and(|(r, _)| *r == id) {
        rename_field(s, p).max_w(room)
    } else {
        text(title.clone()).font(NAME).color(p.ink).truncate().max_w(room)
    };
    let more = tool(format!("entry-{id}-more"), "ellipsis", "Options", p, move |s, tx| entries::menu(s, id, format!("entry-{id}-more"), tx));
    let more = el().pin(None, Some(0.0), Some(space::S2), None).radius(12.0).fill(p.float).shadow(2.0, 10.0, p.lift).group_opacity(0.0, 1.0).child(more);
    let b = col().key(anchor.clone()).role("button").label(format!("{title}, {says}")).focusable(true).hover_group().w_full().pb(space::S5).gap(space::S1);
    let b = b.items_center().radius(20.0).border(2.0, if picked { p.accent } else { Color::TRANSPARENT }).on_press(move |s: &mut State, tx: &mut Tx| {
        s.open_entry(id);
        tx.instant();
    });
    let b = opens_here(s, b, &anchor, move |s, at, tx| entries::menu(s, id, at, tx))
        .on_hover_change(move |s: &mut State, on: bool, tx: &mut Tx| s.spread_hand(id, on, tx))
        .on_focus_change(move |s: &mut State, on: bool, tx: &mut Tx| s.spread_hand(id, on, tx));
    let b = b.child(fan).child(name).child(text(says).font(type_::BODY).color(p.ink_muted).truncate().max_w(room)).child(more);
    Some(el().key(format!("entry-{id}")).w(room).child(b))
}

/// The screenshots of the system, or nothing while their switch is off.
fn film(s: &State, side: f32, p: &Palette) -> Option<El> {
    let shots: Vec<_> =
        s.library.rows.iter().enumerate().filter_map(|(ix, r)| if let Row::Shot(shot, when) = r { Some((ix, shot, when)) } else { None }).collect();
    if shots.is_empty() {
        return None;
    }
    let frames = shots.into_iter().map(|(ix, shot, when)| {
        let (path, on) = (shot.path.clone(), s.library.picked == Some(ix));
        let [fill, edge] = super::easel::card(s);
        let face = el().size(FRAME.0, FRAME.1).radius(14.0).fill(fill).border(if on { 2.5 } else { 1.0 }, if on { p.accent } else { edge });
        let face = face.shadow(4.0, 14.0, p.lift).center().child(glyph("file-image", 34.0, p.ink_muted));
        let name = text(shot.name.clone()).font(type_::STRONG).color(p.ink).truncate().shrink().min_w(0.0).tip_cut(&shot.name);
        let words = row().w(FRAME.0).gap(space::S2).center_y().child(name).child(text(when.clone()).font(type_::LABEL).color(p.ink_muted));
        let label = format!("{}, {when}. {}", shot.name, crate::native::SHOW_FILE);
        let frame = col().key(format!("shot-{}", shot.name)).role("button").label(label).focusable(true).gap(space::S4).radius(14.0);
        frame.on_press(move |_: &mut State| crate::native::reveal_in_finder(&path)).child(face).child(words)
    });
    let strip = row().key("shots-film").w_full().scroll_x().child(row().px(side).pt(18.0).pb(20.0).gap(14.0).children(frames));
    let head = text("System screenshots").font(TextStyle::new(15.0, 600.0)).color(p.ink).role("heading");
    let strip = col().w_full().fill(p.hover).child(el().w_full().h(1.0).fill(p.line)).child(strip);
    Some(col().w_full().pt(44.0).pb(frame::SIDE).gap(space::S5).child(row().px(side).child(head)).child(strip))
}

pub fn page(s: &State, p: &Palette) -> El {
    let private = s.model.private();
    let side = if s.narrow_page() { space::S6 } else { frame::SIDE };
    let room = s.page_room().min(frame::WIDTH) - 2.0 * side;
    let mut beside = acts(s, Shelf::Snapshots, p);
    beside.insert(0, search(s, Shelf::Snapshots, p));
    let saved = s.library.rows.iter().filter(|r| matches!(r, Row::Entry { .. })).count();
    let title = if saved > 0 { "Pick up where you were" } else { Shelf::Snapshots.label() };
    let intro = Shelf::Snapshots.intro(private);
    let fresh = saved == 0 && s.library.query.text.trim().is_empty() && !private;
    let says = if private { intro } else { fresh.then_some("Saved copies of a space and its tabs") };
    let says = says.map(str::to_owned).or_else(|| (saved > 0).then(|| browser_core::space_share::plural(saved, "snapshot")));
    let head = frame::head(s, title, says, None, beside, p);
    let body = if saved > 0 {
        let across = (((room + GAP) / (HAND + GAP)) as usize).clamp(1, 3);
        let each = (room - GAP * (across - 1) as f32) / across as f32;
        let hands: Vec<El> = (0..s.library.rows.len()).filter_map(|ix| hand(s, ix, each, p)).collect();
        let mut hands = hands.into_iter();
        let rows = std::iter::from_fn(move || {
            let next: Vec<El> = hands.by_ref().take(across).collect();
            (!next.is_empty()).then(|| row().gap(GAP).children(next))
        });
        col().key("snapshot-hands").w_full().gap(space::S6).children(rows)
    } else {
        match &s.library.rows[..] {
            [Row::Note(note)] => {
                let icon = if fresh || private { Shelf::Snapshots.icon() } else { "search" };
                frame::empty(s, icon, note.trim_end_matches('.'), intro.filter(|_| fresh), p)
            }
            _ if !s.library.query.text.trim().is_empty() => el(),
            _ => frame::empty(s, Shelf::Snapshots.icon(), "No snapshots yet", intro, p),
        }
    };
    let inner = col().w_full().max_w(frame::WIDTH).px(side).child(head).child(body);
    let scroll = col().key("shelf-list-Snapshots").grow(1.0).w_full().min_h(0.0).items_center().pt(frame::TOP).pb(frame::SIDE).scroll(ScrollSpec::default());
    frame::shell(s, Shelf::Snapshots, scroll.child(inner).children(film(s, side, p)))
}
