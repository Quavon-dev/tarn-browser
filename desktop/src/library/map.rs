// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The Memory page: the open pages as tiles, the larger the more memory each uses, and below them the
//! tabs that use none.

use browser_core::library::memory_size;
use browser_core::memory::{GAP, Map, besides};
use browser_core::snapshot::tone;
use browser_core::tabs::TabKey;
use rune::{Color, El, ScrollSpec, TextStyle, Tx, col, el, row, text};

use super::view::{acts, page_menu, row_tool, search, site_tile, tool};
use super::{Row, Shelf, frame};
use crate::design::{Palette, motion, space, text as type_};
use crate::menus::{more as more_menu, shared::opens_here};
use crate::sidebar::letter_ink;
use crate::state::State;
use crate::tip::Tip;

const BUTTON: f32 = 36.0;
const RADIUS: f32 = 20.0;
/// The least the tiles get however low the window is.
const LEAST: f32 = 260.0;
/// Below this height a tile says everything in one line.
const LOW: f32 = 104.0;
/// How tall up to three tiles beside each other get, and what each further page adds.
const FEW: f32 = 200.0;
const FURTHER: f32 = 60.0;
/// How much of its site's colour a tile takes in a dark and in a light theme.
const TINT: [f32; 2] = [0.08, 0.3];
/// The words' room at the top of a tile, which the site's icon stays clear of.
const WORDS: f32 = 128.0;
/// A tab that uses no memory: how tall its row is and the least it needs across.
const QUIET: f32 = 46.0;
const QUIET_WIDE: f32 = 230.0;

/// The cuts of the room for the tabs shown, kept until these or the room change.
pub struct Shown {
    tabs: Vec<TabKey>,
    room: (f32, f32),
    map: Map,
}

impl State {
    /// Whether the tab has a tile: its page is open and was measured.
    pub(super) fn uses_memory(&self, key: TabKey) -> bool {
        self.library.memory.costs.contains_key(&key) && !self.sleeping(key)
    }

    fn tiled(&self) -> (Vec<TabKey>, usize) {
        let tabs = self.library.rows.iter().filter_map(|r| if let Row::Tab { key, .. } = r { Some(*key) } else { None });
        let (tiled, quiet): (Vec<_>, Vec<_>) = tabs.partition(|key| self.uses_memory(*key));
        (tiled, quiet.len())
    }

    /// Cuts the room again once other tabs or another room show; true when it did.
    pub(super) fn poll_map(&mut self) -> bool {
        if self.library.shelf != Some(Shelf::Memory) {
            self.library.memory.shown = None;
            return false;
        }
        let (tabs, quiet) = self.tiled();
        let across = self.page_width(frame::WIDTH);
        let tall = self.library.memory.tall.or_else(|| self.size().map(|[_, h]| h)).unwrap_or(LEAST);
        let head = frame::HEAD + if self.narrow_page() { BUTTON + space::S5 } else { 0.0 };
        let below = quiet.div_ceil(quiet_across(across)).min(2) as f32 * (QUIET + GAP);
        let third = (across - 2.0 * GAP) / 3.0;
        let wide = if self.narrow_page() || tabs.len() > 2 { across } else { tabs.len() as f32 * (third + GAP) - GAP };
        let most = FEW + FURTHER * tabs.len().saturating_sub(3) as f32;
        let room = (wide, (tall - frame::TOP - head - below - frame::SIDE).max(LEAST).min(most));
        if self.library.memory.shown.as_ref().is_some_and(|shown| shown.tabs == tabs && shown.room == room) {
            return false;
        }
        let sizes: Vec<u64> = tabs.iter().map(|key| self.page_share(*key)).collect();
        let had = self.library.memory.shown.is_some();
        self.library.memory.shown = Map::new(&sizes, room).map(|map| Shown { tabs, room, map });
        had || self.library.memory.shown.is_some()
    }

    /// The colours of the space's sites, from their icons.
    pub(super) fn read_tints(&mut self) {
        let tint = |url: &str| {
            let host = browser_core::command::host_of(url)?;
            let own = self.host_icon(&host).and_then(|px| px.with_rgba(|_, _, rgba| tone(rgba)).flatten());
            own.or_else(|| browser_core::pages::letter_tile(&host).map(|(_, colour)| colour << 8 | 0xff))
        };
        let tints = self.model.tabs.iter().filter_map(|t| Some((self.model.key(t), tint(&t.url)?))).collect();
        self.library.memory.tints = tints;
    }
}

fn quiet_across(room: f32) -> usize {
    (((room + GAP) / (QUIET_WIDE + GAP)) as usize).max(1)
}

/// A tab as a button that shows it, with its menu.
fn button(s: &State, ix: usize, el: El) -> Option<El> {
    let Row::Tab { key, url, title, detail } = s.library.rows.get(ix)? else { return None };
    let tab = *key;
    let anchor = format!("cost-{}-row", crate::views::key_id(tab));
    let (url, name) = (url.clone(), title.clone());
    let shown = if s.model.active == Some(tab) { ", shown now" } else { "" };
    let b = el.key(anchor.clone()).role("button").label(format!("{title}, {detail}{shown}")).focusable(true).hover_group();
    let b = b.on_press(move |s: &mut State, tx: &mut Tx| {
        s.select_key(tab);
        tx.instant();
    });
    Some(opens_here(s, b, &anchor, move |s, at, tx| more_menu::page(s, &url, &name, Some(tab), at, tx)))
}

fn more(s: &State, ix: usize, p: &Palette) -> Option<El> {
    let Row::Tab { key, url, title, .. } = s.library.rows.get(ix)? else { return None };
    let id = crate::views::key_id(*key);
    Some(row_tool(format!("cost-{id}-more"), "ellipsis", "Tab options", p, page_menu(format!("cost-{id}-more"), url, title, Some(*key))))
}

fn tile(s: &State, ix: usize, [x, y, w, h]: [f32; 4], p: &Palette) -> Option<El> {
    let Row::Tab { key, url, title, detail } = s.library.rows.get(ix)? else { return None };
    let (tab, id) = (*key, crate::views::key_id(*key));
    let memory = &s.library.memory;
    let cost = *memory.costs.get(&tab)?;
    let (active, picked) = (s.model.active == Some(tab), s.library.picked == Some(ix));
    let [fill, edge] = super::easel::card(s);
    let dark = s.drawn_dark.get();
    let tint = memory.tints.get(&tab).filter(|_| !s.outlined(dark)).map(|tint| fill.mix(Color::srgba(*tint), TINT[usize::from(!dark)]));
    let (fill, ink) = tint.map_or((fill, p.ink), |tint| (tint, letter_ink(tint)));
    let on = &Palette { ink, ink_faint: ink, hover: ink.alpha(0.16), press: ink.alpha(0.28), ..*p };
    let low = h < LOW;
    let pad = if low { 14.0 } else { 19.0 };

    let sleep = (!active).then(|| {
        let sleep = tool(format!("cost-{id}-sleep"), "moon", "Put tab to sleep", on, move |s, tx| {
            s.sleep(vec![tab]);
            tx.instant();
        });
        sleep.size(30.0, 30.0).radius(15.0).fill(on.hover)
    });
    let kept = if sleep.is_some() { 32.0 } else { 0.0 };
    let options = more(s, ix, on).map(|more| el().radius(15.0).fill(fill).group_opacity(0.0, 1.0).child(more.size(30.0, 30.0).radius(15.0)));
    let tools = row().pin(None, Some(11.0), Some(11.0), None).gap(space::S2).children(options).children(sleep);

    let name = text(title.clone()).font(TextStyle::new(14.5, 600.0).lh(18.0)).color(ink).truncate().max_w((w - 2.0 * pad - kept).max(0.0)).tip_cut(title);
    let mut words = col().w_full().min_w(0.0).child(name);
    if low {
        words = words.child(text(detail.clone()).font(type_::LABEL).color(ink).truncate().max_w((w - 2.0 * pad - kept).max(0.0)));
    } else {
        let number = ((w * h).sqrt() * 0.12).min((w - 2.0 * pad) / 4.6).min((h - 2.0 * pad - 38.0) / 1.1).clamp(17.0, 58.0);
        let number = TextStyle::new(number, 700.0).tracking(-0.02 * number).lh(number * 1.1);
        let rest = besides(cost).chain(active.then(|| "Shown now".to_owned())).collect::<Vec<_>>().join(" · ");
        words = words.child(text(memory_size(cost.footprint)).font(number).color(ink).mt(3.0));
        words = words.child(text(rest).font(TextStyle::new(12.5, 400.0).lh(17.0)).color(ink).truncate().mt(2.0));
    }
    // Large and faint in the corner, never under the words.
    let side = (w * 0.45).min(h - WORDS).min(150.0);
    let icon = browser_core::command::host_of(url).filter(|_| side >= 48.0 && tint.is_some()).and_then(|host| s.host_icon(&host));
    let icon =
        icon.as_ref().map(|px| el().pin(None, None, Some(0.0), Some(0.0)).size(side, side).opacity(0.28).a11y_hidden().pixels_fit(px, rune::SurfaceFit::Fit));
    let corner = RADIUS.min(h / 3.0);
    // The tile itself is not clipped, which would take its focus ring away.
    let icon = icon.map(|icon| el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).clip_rounded(corner).child(icon));

    let b = el().size(w, h).radius(corner).fill(fill).border(if picked { 3.0 } else { 1.0 }, if picked { ink } else { edge });
    let b = button(s, ix, b)?.children(icon).child(words.padding(pad)).child(tools);
    let soft = if s.still() { motion::INSTANT } else { motion::PANEL };
    Some(el().key(format!("cost-{id}")).absolute(x, y).size(w, h).motion(soft).child(b.motion(soft)))
}

fn quiet(s: &State, ix: usize, wide: f32, p: &Palette) -> Option<El> {
    let Row::Tab { key, url, title, detail } = s.library.rows.get(ix)? else { return None };
    let picked = s.library.picked == Some(ix);
    let words = text(title.clone()).font(type_::STRONG).color(p.ink).truncate().grow(1.0).shrink().min_w(0.0).tip_cut(title);
    let b = s.sheet_of_page(row().size(wide, QUIET).px(space::S5).gap(10.0).center_y(), 15.0);
    let b = if picked { b.border(2.5, p.accent) } else { b.hover_fill(p.hover) };
    let more = more(s, ix, p).map(|more| el().group_opacity(0.0, 1.0).child(more));
    let b = button(s, ix, b)?.child(site_tile(s, url, "globe", 24.0, p)).child(words);
    let b = b.child(text(detail.clone()).font(type_::LABEL).color(p.ink_muted)).children(more);
    Some(el().key(format!("cost-{}", crate::views::key_id(*key))).child(b))
}

fn head(s: &State, p: &Palette) -> El {
    let (used, says) = match s.library.memory.total {
        Some(total) => (memory_size(total), "for this window's pages together"),
        None => (Shelf::Memory.label().to_owned(), "read every few seconds while you look"),
    };
    let beside = std::iter::once(search(s, Shelf::Memory, p)).chain(acts(s, Shelf::Memory, p)).collect();
    frame::head(s, &used, Some(says.to_owned()), None, beside, p)
}

pub fn page(s: &State, p: &Palette) -> El {
    if let [Row::Note(note)] = &s.library.rows[..] {
        let fresh = s.library.query.text.trim().is_empty();
        let mut beside = acts(s, Shelf::Memory, p);
        beside.insert(0, search(s, Shelf::Memory, p));
        let says = fresh.then_some("Open a page and its memory use shows here.");
        let empty = frame::empty(s, if fresh { Shelf::Memory.icon() } else { "search" }, note, says, p);
        return frame::page(
            s,
            Shelf::Memory,
            frame::WIDTH,
            vec![frame::head(s, Shelf::Memory.label(), fresh.then(|| "No pages are open".into()), None, beside, p), empty],
        );
    }
    let tiles = s.library.memory.shown.as_ref().map(|shown| {
        let sizes: Vec<u64> = shown.tabs.iter().map(|key| s.page_share(*key)).collect();
        let (areas, tall) = shown.map.tiles(&sizes, shown.room);
        let row_of = |tab: TabKey| s.library.rows.iter().position(|r| matches!(r, Row::Tab { key, .. } if *key == tab));
        let tiles = shown.tabs.iter().zip(areas).filter_map(|(tab, area)| tile(s, row_of(*tab)?, area, p));
        el().key("memory-map").size(shown.room.0, tall).children(tiles)
    });
    let room = s.page_width(frame::WIDTH);
    let across = quiet_across(room);
    let wide = (room - GAP * (across - 1) as f32) / across as f32;
    let still = s.library.rows.iter().enumerate().filter(|(_, r)| matches!(r, Row::Tab { key, .. } if !s.uses_memory(*key)));
    let mut still = still.filter_map(|(ix, _)| quiet(s, ix, wide, p)).peekable();
    let rows = std::iter::from_fn(move || {
        let next: Vec<El> = still.by_ref().take(across).collect();
        (!next.is_empty()).then(|| row().gap(GAP).children(next))
    });
    let body = col().w_full().gap(GAP).children(tiles).children(rows);
    let inner = col().w_full().max_w(frame::WIDTH).px(s.page_side()).child(head(s, p)).child(body);
    let scroll = col().key("shelf-list-Memory").grow(1.0).w_full().min_h(0.0).items_center().pt(frame::TOP).pb(frame::SIDE).scroll(ScrollSpec::default());
    let scroll = scroll.on_layout(|s: &mut State, [_, _, _, h]: [f32; 4]| s.library.memory.tall = Some(h));
    frame::shell(s, Shelf::Memory, scroll.child(inner))
}
