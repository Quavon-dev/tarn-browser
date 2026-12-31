// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Two-finger swipes: over a Chromium page back and forward, with an arrow that follows the fingers
//! (WebKit has its own); over the sidebar to the next space; over the address to the next tab. And
//! the deck, every open tab as a card, with the bar under the page that opens it. On the Mac a pinch-in
//! over a page summarises it.

use std::time::{Duration, Instant};

use browser_core::assistant::commands;
use browser_core::deck::{self, Rows, Veil};
use browser_core::gesture::{DeckKey, opens_deck, summarises, unzoomed};
use browser_core::sidebar::{Drag, Pan, Phase, Step, Swipe, follow, neighbour_space};
use browser_core::tabs::TabKey;
use engine::osr::SwipePhase;
use rune::{Color, El, GesturePhase, Key, KeyEvent, Pixels, ScrollSpec, SurfaceFit, TextStyle, Tx, WheelEvent, col, el, row, text};

use crate::design::{Palette, motion, size, space, text as type_};
use crate::icons::glyph;
use crate::keys::Command;
use crate::state::{Layout, State};
use crate::tip::{self, Tip};
use crate::tools::Answer;
use crate::views::{button, favicon, key_id};
use crate::web::{Msg, on_view};

/// How far the fingers move sideways before letting go steps, and the arrow is all there.
const REACH: f32 = 110.0;
const START: f32 = 12.0;

#[derive(Default)]
pub struct Swiping {
    page: Option<PageSwipe>,
    pan: Pan,
    /// Where the fingers have the sidebar's list.
    pub shift: f32,
    /// The list goes back to its place with the next frame.
    settles: bool,
    /// How far the colours are pulled towards a neighbouring space, in points of the sidebar, and
    /// what of that an ended swipe left, which settles.
    pulled: f32,
    fingers: f32,
    rest: Option<(f32, Instant)>,
    /// The space shown before the last switch, whose mark gives its width to the new one's.
    marks: Option<(usize, Instant)>,
    bar: Swipe,
    /// How far the fingers went over the bar under the page.
    pull: (f32, f32),
    /// Reports pinches over the shown page.
    pinch: Option<(TabKey, crate::native::EventMonitor)>,
    /// Reports the mouse's back and forward buttons, which WebKit's pages ignore.
    buttons: Option<crate::native::EventMonitor>,
    /// The page a pinch began over at its smallest zoom.
    pinch_from: Option<TabKey>,
}

/// How long the colours take to settle once the fingers let go, as the list does.
const SETTLE: Duration = Duration::from_millis(180);

/// What is left of `from` on its way to nothing since then.
fn settled(from: f32, since: Instant) -> f32 {
    from * (1.0 - (since.elapsed().as_secs_f32() / SETTLE.as_secs_f32()).min(1.0)).powi(3)
}

struct PageSwipe {
    key: TabKey,
    dx: f32,
    dy: f32,
    /// The page's answer which way it lets go; none yet.
    ways: Option<String>,
    natural: bool,
}

impl PageSwipe {
    /// Which way the swipe goes, once it is sideways and the page and its history allow it.
    fn way(&self, s: &State) -> Option<bool> {
        let (back, sideways) = (self.dx > 0.0, self.dx.abs() > START && self.dx.abs() > 1.5 * self.dy.abs());
        let history = s.live.get(&self.key).is_some_and(|l| if back { l.back } else { l.forward });
        (sideways && history && self.ways.as_ref()?.contains(if back { 'b' } else { 'f' })).then_some(back)
    }
}

fn gestures(s: &State) -> bool {
    browser_core::prefs::GESTURES.on(&s.core.disk)
}

fn phase(w: &WheelEvent) -> Phase {
    match w.phase {
        GesturePhase::Began => Phase::Started,
        GesturePhase::Moved => Phase::Moved,
        GesturePhase::Ended => Phase::Ended,
    }
}

/// Rune gives a finger's way on a Wayland touchpad twelvefold, as far as Chromium scrolls by it; a
/// swipe goes by the way itself.
pub const WAY: f32 = if cfg!(target_os = "linux") { 1.0 / 12.0 } else { 1.0 };

impl State {
    /// The fingers scroll over a page drawn offscreen.
    pub fn page_wheel(&mut self, key: TabKey, w: &WheelEvent) {
        if w.momentum || !w.precise {
            return;
        }
        if w.cancelled {
            self.tools.swipe.page = None;
            return;
        }
        let phase = match w.phase {
            GesturePhase::Began => SwipePhase::Started,
            GesturePhase::Moved => SwipePhase::Moved,
            GesturePhase::Ended => SwipePhase::Ended,
        };
        self.page_swipe(key, phase, w.dx * WAY, w.dy * WAY);
    }

    /// The fingers scroll over a Chromium page.
    pub fn page_swipe(&mut self, key: TabKey, phase: SwipePhase, dx: f32, dy: f32) {
        match phase {
            SwipePhase::Started => {
                self.tools.swipe.page = None;
                let Some(v) = self.pages.get(&key).and_then(|p| p.osr()).filter(|_| gestures(self)) else { return };
                let send = self.engine.sink(key, Msg::Tool);
                v.may_swipe(move |ways| send(Answer::Ways(ways)));
                self.tools.swipe.page = Some(PageSwipe { key, dx: 0.0, dy: 0.0, ways: None, natural: crate::native::natural_scrolling() });
            }
            SwipePhase::Moved => {
                if let Some(p) = self.tools.swipe.page.as_mut().filter(|p| p.key == key) {
                    p.dx += if p.natural { dx } else { -dx };
                    p.dy += dy;
                }
            }
            SwipePhase::Ended => {
                let Some(p) = self.tools.swipe.page.take().filter(|p| p.key == key && p.dx.abs() >= REACH) else { return };
                if let (Some(back), Some(page)) = (p.way(self), self.pages.get(&key)) {
                    if back { page.back() } else { page.forward() }
                }
            }
        }
    }

    /// Watches the page in sight for a pinch.
    pub fn poll_pinch(&mut self) {
        let active = self.model.active;
        let shown = active.and_then(|key| Some((key, self.pages.get(&key)?.slot().filter(|s| s.in_window())?)));
        let watched = self.tools.swipe.pinch.as_ref().map(|(key, _)| *key);
        if watched.is_some() && watched == shown.map(|(key, _)| key) {
            return;
        }
        let pinch = shown.and_then(|(key, slot)| {
            let send = self.engine.sink(key, Msg::Tool);
            let monitor = crate::native::Host::from_window(slot)?.on_page_pinch(move |scale| send(Answer::Pinched(scale)))?;
            Some((key, monitor))
        });
        self.tools.swipe.pinch = pinch;
        self.tools.swipe.buttons = shown.and_then(|(key, slot)| {
            let send = self.engine.sink(key, Msg::Tool);
            crate::native::Host::from_window(slot)?.on_navigation_buttons(move |back| send(Answer::Stepped(back)))
        });
    }

    pub fn page_pinched(&mut self, key: TabKey, scale: Option<f64>) {
        let from = self.tools.swipe.pinch_from.take();
        if !self.summarises_page(key) {
            return;
        }
        match (scale, self.pages.get(&key)) {
            (Some(scale), _) if from == Some(key) && summarises(scale) => self.ask_page(Some(commands::SUMMARIZE)),
            (None, Some(page)) => {
                let send = self.engine.sink(key, Msg::Tool);
                let done = move |scale: f64| {
                    if unzoomed(scale) {
                        send(Answer::Unzoomed);
                    }
                };
                on_view!(page, v => v.page_scale(done));
            }
            _ => {}
        }
    }

    pub fn pinch_may_summarise(&mut self, key: TabKey) {
        self.tools.swipe.pinch_from = Some(key);
    }

    fn summarises_page(&self, key: TabKey) -> bool {
        let url = self.model.tab(key).map(|t| t.url.as_str()).filter(|_| self.model.active == Some(key));
        url.is_some_and(|url| crate::tools::web_link(url) && self.assistant_allowed())
    }

    /// Lets the sidebar's list spring into place after a swipe; true when it does.
    pub fn poll_swipe(&mut self, tx: &mut Tx) -> bool {
        let settles = std::mem::take(&mut self.tools.swipe.settles);
        if settles {
            self.tools.swipe.shift = 0.0;
            tx.animated();
            tx.color_motion(motion::INSTANT);
        }
        let colours = self.tools.swipe.rest.is_some();
        if colours {
            self.tools.swipe.pulled = self.tools.swipe.fingers + self.settling();
            tx.wake_after(Duration::ZERO);
        }
        if self.tools.swipe.rest.is_some_and(|(_, since)| since.elapsed() >= SETTLE) {
            (self.tools.swipe.pulled, self.tools.swipe.rest) = (self.tools.swipe.fingers, None);
        }
        let marks = self.tools.swipe.marks.is_some();
        if marks {
            self.tools.swipe.marks.take_if(|(_, since)| since.elapsed() >= SETTLE);
            tx.wake_after(Duration::ZERO);
        }
        settles || colours || marks
    }

    /// How much of the shown space's mark `ix` has, which follows a swipe and settles after any other switch.
    pub fn space_share(&self, ix: usize) -> f32 {
        let from = self.pulled_space().or_else(|| {
            let (from, since) = self.tools.swipe.marks.filter(|_| !self.still())?;
            Some((from, settled(1.0, since)))
        });
        match from {
            Some((from, share)) if from == ix => share,
            Some((_, share)) if ix == self.space() => 1.0 - share,
            _ => f32::from(ix == self.space()),
        }
    }

    /// The mark of the space the user leaves gives its width to the next one's.
    pub fn hand_pill_on(&mut self, from: usize) {
        self.tools.swipe.marks = Some((from, Instant::now()));
    }

    /// What is left of the pull of a swipe that ended.
    fn settling(&self) -> f32 {
        self.tools.swipe.rest.map_or(0.0, |(from, since)| settled(from, since))
    }

    /// The space whose colours a swipe mixes into the shown one's, and how much of them.
    pub fn pulled_space(&self) -> Option<(usize, f32)> {
        let pulled = self.tools.swipe.pulled;
        if self.still() || pulled == 0.0 {
            return None;
        }
        let step = if pulled < 0.0 { Step::Next } else { Step::Previous };
        Some((neighbour_space(&self.model, step, |_| true)?, (pulled.abs() / self.sidebar_width).min(1.0)))
    }

    /// The fingers pull the list by `dx`.
    fn pull_space(&mut self, dx: f32) {
        let step = if dx < 0.0 { Step::Next } else { Step::Previous };
        let shift = follow(dx, self.sidebar_width, neighbour_space(&self.model, step, |_| true).is_some());
        (self.tools.swipe.shift, self.tools.swipe.fingers) = (shift, shift);
        self.tools.swipe.pulled = shift + self.settling();
    }

    /// The fingers let go, for the next space or to stay; true when another space shows.
    fn let_go_space(&mut self, step: Option<Step>) -> bool {
        let to = step.and_then(|step| Some((step, neighbour_space(&self.model, step, |_| true)?)));
        let mut pulled = self.tools.swipe.pulled;
        if let Some((step, ix)) = to {
            // The next space's list comes in from the side the fingers pull it from.
            let from = if step == Step::Next { self.sidebar_width } else { -self.sidebar_width };
            self.tools.swipe.shift += from;
            pulled += from;
            self.switch_space(ix);
        }
        self.tools.swipe.settles = true;
        let pulled = if self.still() { 0.0 } else { pulled };
        (self.tools.swipe.fingers, self.tools.swipe.pulled) = (0.0, pulled);
        self.tools.swipe.rest = (pulled != 0.0).then(|| (pulled, Instant::now()));
        to.is_some()
    }

    /// A space shown any other way has its own colours at once.
    pub fn drop_pull(&mut self) {
        (self.tools.swipe.fingers, self.tools.swipe.pulled, self.tools.swipe.rest) = (0.0, 0.0, None);
        self.tools.swipe.marks = None;
    }

    pub fn heard_ways(&mut self, key: TabKey, ways: String) {
        if let Some(p) = self.tools.swipe.page.as_mut().filter(|p| p.key == key) {
            p.ways = Some(ways);
        }
    }

    /// Over the sidebar: its list follows the fingers, and letting go far enough shows the next
    /// space. True takes the scroll from the list.
    pub fn sidebar_wheel(&mut self, w: &WheelEvent, tx: &mut Tx) -> bool {
        if w.momentum || !w.precise || !gestures(self) {
            return false;
        }
        if w.phase == GesturePhase::Began {
            self.tools.swipe.pan = Pan::new(crate::native::natural_scrolling());
        }
        match self.tools.swipe.pan.feed(phase(w), w.dx * WAY, w.dy * WAY, self.sidebar_width) {
            Some(Drag::Follow(dx)) => {
                self.pull_space(dx);
                tx.instant();
                true
            }
            Some(Drag::Release(step)) => {
                if self.let_go_space(step.filter(|_| !w.cancelled)) {
                    tx.instant();
                }
                true
            }
            // A swipe whose first small steps nobody takes is not offered again.
            None => w.phase == GesturePhase::Moved && self.tools.swipe.pan.undecided(),
        }
    }

    /// Over the toolbar: the next or previous tab.
    pub fn toolbar_wheel(&mut self, w: &WheelEvent, tx: &mut Tx) -> bool {
        if w.momentum || !w.precise || !gestures(self) {
            return false;
        }
        if w.phase == GesturePhase::Began {
            self.tools.swipe.bar = Swipe::natural(crate::native::natural_scrolling());
        }
        // Nothing scrolls here, and a swipe whose first small steps nobody takes is not offered again.
        let Some(step) = self.tools.swipe.bar.touch(phase(w), w.dx * WAY, w.dy * WAY) else { return w.phase == GesturePhase::Moved };
        let keys = if self.layout == Layout::Sidebar { self.model.visible_tab_order() } else { browser_core::sidebar::deck(&self.model) };
        let at = keys.iter().position(|k| Some(*k) == self.model.active);
        let next = at.and_then(|at| if step == Step::Next { at.checked_add(1) } else { at.checked_sub(1) });
        if let Some(key) = next.and_then(|ix| keys.get(ix)) {
            self.select_key(*key);
            tx.instant();
        }
        true
    }

    /// Over the bar under the page: sideways as over the toolbar, and upwards the deck.
    fn bar_wheel(&mut self, w: &WheelEvent, tx: &mut Tx) -> bool {
        if w.momentum || !w.precise || !gestures(self) {
            return false;
        }
        let (dx, dy) = (w.dx * WAY, if crate::native::natural_scrolling() { WAY } else { -WAY } * w.dy);
        match w.phase {
            GesturePhase::Began => self.tools.swipe.pull = (dx, dy),
            GesturePhase::Moved => {
                let pull = &mut self.tools.swipe.pull;
                *pull = (pull.0 + dx, pull.1 + dy);
            }
            GesturePhase::Ended => {
                let pull = std::mem::take(&mut self.tools.swipe.pull);
                if !w.cancelled && self.tools.deck.is_none() && opens_deck(pull) {
                    self.toggle_deck(tx);
                }
            }
        }
        self.toolbar_wheel(w, tx);
        true
    }

    /// Shows every open tab of the space as a card, or the page again.
    pub fn toggle_deck(&mut self, tx: &mut Tx) {
        if self.tools.deck.take().is_some() {
            return;
        }
        self.close_overlays();
        self.close_tools();
        self.close_shelf();
        let keys = browser_core::sidebar::deck(&self.model);
        if keys.is_empty() {
            return self.show_toast("No open tabs");
        }
        self.tools.deck = Some(Deck::on(keys.iter().position(|k| Some(*k) == self.model.active).unwrap_or(0)));
        for key in keys {
            self.ask_picture(key, PICTURE);
        }
        tx.focus_when_shown("deck", false);
        self.show_card(tx);
    }

    /// Scrolls the picked card into sight, and the title with one of the first row.
    fn show_card(&self, tx: &mut Tx) {
        let Some(deck) = &self.tools.deck else { return };
        let keys = browser_core::sidebar::deck(&self.model);
        if let Some(key) = keys.get(deck.at) {
            tx.scroll_into_view_in("deck", format!("deck-{}", key_id(*key)));
        }
        if deck.rows(keys.len(), self.bar.page).0.iter().next().is_some_and(|(_, first)| first.contains(&deck.at)) {
            tx.scroll_into_view_in("deck", "deck-head");
        }
    }

    /// Asks an awake page for its picture, `width` points wide: never a private one or one at Lockdown, nor one the user
    /// cannot see now.
    pub fn ask_picture(&self, key: TabKey, width: f32) {
        let Some(page) = self.pages.get(&key).filter(|_| self.may_picture(key) && self.page_usable(key) && !self.awaits_page(key)) else { return };
        let send = self.engine.sink(key, Msg::Picture);
        page.last_picture(width, move |png| send(png));
    }

    fn may_picture(&self, key: TabKey) -> bool {
        self.bar.previews && !key.private && self.model.tab(key).is_some_and(|t| !self.locked_down(key, &t.url))
    }

    /// A page's picture came, for the switcher or the deck; the shown one's is what lies blurred
    /// behind the deck too.
    pub fn took_picture(&mut self, key: TabKey, png: Option<Vec<u8>>) {
        let allowed = (self.tools.deck.is_some() || self.switcher.is_some()) && self.may_picture(key);
        let Some((w, h, rgba)) = png.filter(|_| allowed).and_then(|png| page_rgba(&png)) else { return };
        if let Some((_, crate::switcher::Cards { pictures, .. })) = &mut self.switcher {
            pictures.retain(|(k, _)| *k != key);
            pictures.push((key, Pixels::from_rgba(w, h, rgba.clone())));
        }
        let shown = self.model.active == Some(key);
        let Some(deck) = &mut self.tools.deck else { return };
        if let Some(parts) = shown.then(|| deck::soften((w, h), &rgba)).flatten() {
            deck.ground = Some((Pixels::from_rgba(deck::PARTS.0, deck::PARTS.1, parts.clone()), deck::veil(&parts)));
        }
        deck.pictures.retain(|(k, _)| *k != key);
        deck.pictures.push((key, Pixels::from_rgba(w, h, rgba)));
    }

    /// Whether the page the deck covers may lie blurred behind it.
    fn deck_glass(&self) -> bool {
        let dark = self.drawn_dark.get();
        self.liquid() && !self.outlined(dark)
    }

    fn deck_pressed(&mut self, key: &str, held: bool) -> bool {
        let Some(deck) = &self.tools.deck else { return false };
        let keys = browser_core::sidebar::deck(&self.model);
        match deck.rows(keys.len(), self.bar.page).0.key(key, held, deck.at) {
            Some(DeckKey::Select(ix)) => self.pick_card(ix),
            Some(DeckKey::Open(ix)) => self.select_key(keys[ix]),
            Some(DeckKey::Close(ix)) => self.close_from_deck(keys[ix]),
            None => return false,
        }
        true
    }

    fn pick_card(&mut self, ix: usize) {
        if let Some(deck) = &mut self.tools.deck {
            deck.at = ix;
        }
    }

    /// Closing a tab shows another one, which would leave the deck.
    fn close_from_deck(&mut self, key: TabKey) {
        let deck = self.tools.deck.take();
        self.close_tab(key);
        let left = browser_core::sidebar::deck(&self.model).len();
        self.tools.deck = deck.filter(|_| left > 0).map(|mut deck| {
            deck.at = deck.at.min(left - 1);
            deck.pictures.retain(|(k, _)| *k != key);
            deck
        });
    }

    /// The arrow half way out, for the `--snap` scene.
    pub fn demo_swipe(&mut self) {
        self.demo_tabs();
        if let Some(key) = self.model.active {
            self.live_mut(key).back = true;
            self.tools.swipe.page = Some(PageSwipe { key, dx: REACH, dy: 0.0, ways: Some("bf".into()), natural: true });
        }
    }
}

/// The arrow that comes in from the page's edge under a swipe; full, letting go steps.
pub fn arrow(s: &State, key: TabKey, p: &Palette) -> Option<El> {
    const SIDE: f32 = 40.0;
    let swipe = s.tools.swipe.page.as_ref().filter(|w| w.key == key)?;
    let back = swipe.way(s)?;
    let share = ((swipe.dx.abs() - START) / (REACH - START)).clamp(0.0, 1.0);
    let ready = share >= 1.0;
    let at = Some(share * (SIDE + space::S5) - SIDE);
    let chip = el()
        .key("swipe-arrow")
        .size(SIDE, SIDE)
        .radius(SIDE / 2.0)
        .center()
        .fill(if ready { p.ink } else { p.float })
        .border(1.0, p.line)
        .shadow(4.0, 14.0, p.shadow)
        .child(glyph(if back { "chevron-left" } else { "chevron-right" }, 18.0, if ready { p.card } else { p.ink_muted }));
    let (left, right) = if back { (at, None) } else { (None, at) };
    Some(col().key("swipe-place").a11y_hidden().motion(motion::INSTANT).pin(left, Some(0.0), right, Some(0.0)).w(SIDE).justify_center().child(chip))
}

/// The bar under the page: every tab, the shown one and a new one.
pub fn bar(s: &State, dark: bool) -> El {
    const SIDE: f32 = size::HEADER - 2.0 * size::INSET;
    let p = &s.sheet_palette(SIDE, dark);
    let shown = s.active_tab().map(|t| {
        let title = text(t.title.clone()).font(type_::BODY).color(p.ink).truncate().shrink().min_w(0.0);
        row().gap(space::S4).center().shrink().min_w(0.0).child(favicon(t, size::FAVICON, p, dark)).child(title)
    });
    let title = s.active_tab().map_or("New Tab".to_owned(), |t| t.title.clone());
    let current = row()
        .key("gestures-active")
        .role("button")
        .label(title)
        .focusable(true)
        .h(size::TAB)
        .grow(1.0)
        .min_w(0.0)
        .px(space::S5)
        .radius(size::TAB / 2.0)
        .center()
        .hover_fill(p.hover)
        .on_press(|s: &mut State, tx: &mut Tx| s.toggle_deck(tx))
        .children(shown);
    let count = browser_core::sidebar::deck(&s.model).len();
    let sheet = s.glass(Some("gestures-bar"), row().key("gestures-bar").w_full().h(SIDE).px(space::S4).gap(space::S2).center_y(), SIDE, SIDE / 2.0, dark);
    let sheet = sheet
        .on_wheel(|s: &mut State, w: WheelEvent, tx: &mut Tx| s.bar_wheel(&w, tx))
        .child(
            button("gestures-deck", "layout-grid", "Show all tabs", p)
                .label(format!("Show all tabs ({count})"))
                .tip(format!("Show All Tabs ({count})"), tip::keys(s, Command::AllTabs))
                .on_press(|s: &mut State, tx: &mut Tx| s.toggle_deck(tx)),
        )
        .child(current)
        .child(button("gestures-new", "plus", "New tab", p).tip("New Tab", tip::keys(s, Command::NewTab)).on_press(|s: &mut State| s.new_tab_key()));
    row().w_full().padding(size::INSET).child(sheet)
}

/// How wide, in points, the pictures of the pages in the deck are.
const PICTURE: f32 = 480.0;
/// The room around the deck's cards at the sides and under them, and around a card within its ring.
const SIDE: f32 = 34.0;
const FOOT: f32 = 30.0;
const RING: f32 = 4.0;
const HEAD: f32 = 36.0;
const HEAD_TOP: f32 = 26.0;
const CARD_RADIUS: f32 = 20.0;
const GROUND_BLUR: f32 = 46.0;

/// Every open tab as a card, while it is shown. The pictures of the pages go with it.
#[derive(Default)]
pub struct Deck {
    /// The card picked.
    pub at: usize,
    area: [f32; 4],
    pictures: Vec<(TabKey, Pixels)>,
    ground: Option<(Pixels, Veil)>,
}

impl Deck {
    pub fn on(at: usize) -> Self {
        Deck { at, ..Default::default() }
    }

    /// The cards' rows, and the room for two of them.
    fn rows(&self, count: usize, page: [f32; 4]) -> (Rows, (f32, f32)) {
        let [_, _, w, h] = if self.area[2] > 0.0 { self.area } else { page };
        let width = (w - 2.0 * SIDE).max(0.0);
        (Rows::of(count, width), (width, h - HEAD_TOP - HEAD - space::S7 - FOOT))
    }
}

/// The colours of the deck: white over the blurred page, the window's own without it.
fn deck_palette(p: &Palette, ground: Option<&Veil>) -> (Palette, Color) {
    let Some(veil) = ground else { return (*p, p.hover) };
    let [ink, hover, press] = [0xffffffff, 0x0000004d, 0x00000066].map(Color::srgba);
    (Palette { ink, ink_muted: ink, ink_faint: ink, accent: ink, hover, press, ..*p }, Color::srgba(veil.button))
}

/// The shown page, blurred, under the deck and all that lies over the window.
pub fn deck_ground(s: &State) -> Option<El> {
    let (pixels, veil) = s.tools.deck.as_ref()?.ground.as_ref().filter(|_| s.deck_glass())?;
    let all = |el: El| el.pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).a11y_hidden();
    let blur = all(el().key("deck-veil")).backdrop_blur(GROUND_BLUR).fill(Color::srgba(veil.ground));
    Some(all(el().key("deck-ground")).clip_rounded(0.0).pixels_fit(pixels, SurfaceFit::Stretch).child(blur))
}

/// A page's picture over white, as a page that sets no ground of its own is drawn.
pub fn page_rgba(png: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let (w, h, mut rgba) = rune::image::png_rgba_bytes(png)?;
    for px in rgba.as_chunks_mut::<4>().0 {
        let a = u32::from(px[3]);
        for c in &mut px[..3] {
            *c = ((u32::from(*c) * a + 255 * (255 - a)) / 255) as u8;
        }
        px[3] = 255;
    }
    Some((w, h, rgba))
}

/// A page's picture over all of a `w` × `h` box that clips it, from the page's top left corner.
pub fn page_picture(pixels: &Pixels, (w, h): (f32, f32)) -> El {
    let (pw, ph) = pixels.size();
    let (pw, ph) = (pw.max(1) as f32, ph.max(1) as f32);
    let scale = (w / pw).max(h / ph);
    el().absolute(0.0, 0.0).size(pw * scale, ph * scale).pixels_fit(pixels, SurfaceFit::Stretch)
}

/// A tab's page, or its icon where there is no picture of it.
fn deck_face(s: &State, key: TabKey, (w, h): (f32, f32), (p, fill): (&Palette, Color), dark: bool) -> Option<El> {
    let face = col().size(w, h).radius(CARD_RADIUS).clip_rounded(CARD_RADIUS).shadow(14.0, 40.0, p.shadow);
    let picture = s.tools.deck.as_ref()?.pictures.iter().find(|(k, _)| *k == key);
    Some(match picture {
        Some((_, pixels)) => face.child(page_picture(pixels, (w, h)).key(format!("deck-picture-{}", key_id(key)))),
        None => {
            let t = s.tab(key)?;
            let host = text(t.host.clone()).font(type_::BODY).color(p.ink_muted).truncate().max_w(w - 2.0 * space::S6);
            face.fill(fill).border(1.0, p.ink.alpha(0.14)).center().gap(space::S5).child(favicon(t, 48.0, p, dark)).child(host)
        }
    })
}

fn deck_card(s: &State, t: &crate::state::Tab, (w, h): (f32, f32), picked: bool, (p, fill): (&Palette, Color), dark: bool) -> Option<El> {
    let (key, kid) = (t.key, key_id(t.key));
    let open = s.model.active == Some(key);
    let out = Some(-RING - 3.0);
    let ring = el().pin(out, out, out, out).radius(CARD_RADIUS + RING + 3.0).a11y_hidden();
    let ring = match (picked, open) {
        (true, _) => ring.key("deck-ring").border(3.0, p.accent),
        (false, true) => ring.border(2.0, p.accent.alpha(0.6)),
        (false, false) => ring.border(2.0, p.accent.alpha(0.6)).group_opacity(0.0, 1.0),
    };
    let title = text(t.title.clone()).font(type_::STRONG).color(p.ink).truncate_fade().tip_cut(&t.title).grow(1.0).flex_basis(0.0).min_w(0.0);
    let close = button(format!("deck-close-{kid}"), "close", "Close tab", p)
        .tip("Close Tab", tip::keys(s, Command::CloseTab))
        .size(24.0, 24.0)
        .focusable(false)
        .on_press(move |s: &mut State, tx: &mut Tx| {
            s.close_from_deck(key);
            tx.animated();
        });
    let line = row().h(deck::LINE).px(space::S3).gap(space::S4).center_y().child(favicon(t, size::FAVICON, p, dark)).child(title);
    Some(
        col()
            .key(format!("deck-{kid}"))
            .role("option")
            .label(t.title.clone())
            .checked(picked)
            .w(w)
            .hover_group()
            .on_press(move |s: &mut State, tx: &mut Tx| {
                s.select_key(key);
                tx.instant();
            })
            .child(el().size(w, h).child(deck_face(s, key, (w, h), (p, fill), dark)?).child(ring))
            .child(line.children(crate::sidebar::waiting(t, p)).child(close)),
    )
}

pub fn deck(s: &State, own: &Palette, dark: bool) -> Option<El> {
    let deck = s.tools.deck.as_ref()?;
    let (p, button) = deck_palette(own, deck.ground.as_ref().filter(|_| s.deck_glass()).map(|(_, veil)| veil));
    let p = &p;
    let keys = browser_core::sidebar::deck(&s.model);
    let (rows, area) = deck.rows(keys.len(), s.bar.page);
    let rows = rows.iter().map(|(n, tabs)| {
        let cards = tabs.filter_map(|i| deck_card(s, s.tab(keys[i])?, rows.card(n, area), i == deck.at, (p, button), dark));
        row().gap(deck::GAP.0).children(cards)
    });
    let done = row()
        .key("deck-done")
        .role("button")
        .label("Done")
        .focusable(true)
        .h(HEAD)
        .px(space::S6 + space::S1)
        .radius(HEAD / 2.0)
        .center()
        .fill(button)
        .hover_fill(p.press)
        .on_press(|s: &mut State, tx: &mut Tx| {
            s.tools.deck = None;
            tx.instant();
        })
        .child(text("Done").font(type_::STRONG).color(p.ink));
    let name = text(browser_core::text::bounded_title(&s.current().name)).font(TextStyle::new(22.0, 700.0)).color(p.ink);
    let count = text(browser_core::space_share::plural(keys.len(), "tab")).font(TextStyle::new(15.0, 400.0)).color(p.ink);
    let head = row()
        .key("deck-head")
        .h(HEAD)
        .gap(space::S5)
        .center_y()
        .child(
            row()
                .grow(1.0)
                .min_w(0.0)
                .gap(space::S4 + space::S1)
                .items_baseline()
                .child(name.truncate().shrink().min_w(0.0))
                .children(crate::sidebar::separate_mark(s, p))
                .child(count),
        )
        .child(done);
    Some(
        col()
            .key("deck")
            .role("listbox")
            .label("Open tabs")
            .focusable(true)
            .no_focus_ring()
            .grow(1.0)
            .w_full()
            .min_h(0.0)
            .px(SIDE)
            .pt(HEAD_TOP)
            .pb(FOOT)
            .gap(space::S7)
            .scroll(ScrollSpec::default())
            .scroll_edge_fade(space::S7)
            .scroll_margin(space::S7)
            .on_layout(|s: &mut State, r: [f32; 4]| {
                if let Some(deck) = &mut s.tools.deck {
                    deck.area = r;
                }
            })
            .on_key(|s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
                let name = match &ev.key {
                    Key::Left => "left",
                    Key::Right => "right",
                    Key::Up => "up",
                    Key::Down => "down",
                    Key::Home => "home",
                    Key::End => "end",
                    Key::Enter => "enter",
                    Key::Backspace => "backspace",
                    Key::Delete => "delete",
                    Key::Escape => {
                        s.tools.deck = None;
                        return true;
                    }
                    Key::Text(t) if t == " " => "space",
                    _ => return false,
                };
                tx.instant();
                let taken = ev.mods == rune::Mods::default() && s.deck_pressed(name, tx.key_repeat());
                s.show_card(tx);
                taken
            })
            .child(head)
            .child(col().gap(deck::GAP.1).children(rows)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::tests::fresh;

    #[test]
    fn a_new_tab_closes_the_overview() {
        let mut s = fresh();
        s.new_tab("https://a.test/");
        s.toggle_deck(&mut Tx::default());
        assert!(s.tools.deck.is_some());
        s.focus_start();
        assert!(s.tools.deck.is_none() && s.start_open);
    }

    #[test]
    fn the_colours_of_two_spaces_follow_the_fingers_and_settle_from_where_they_are() {
        use browser_core::theme::ThemeRef;
        let mut s = fresh();
        s.new_space();
        s.theme = crate::state::Theme::Dark;
        s.drawn_dark.set(true);
        s.draws_dark(true);
        let id = s.model.spaces[1].space.id;
        s.core.disk.set_space_theme(id, Some(&ThemeRef::BuiltIn("high-contrast").key())).unwrap();
        s.model.reload_spaces(&s.core);
        s.switch_space(0);
        let text = |s: &State| s.palette(true).card;
        let first = text(&s);
        s.switch_space(1);
        let second = text(&s);
        s.switch_space(0);
        assert_ne!(first, second);
        let secure = s.secure_palette_in(true).float;
        let wide = s.sidebar_width;
        s.pull_space(-wide / 2.0);
        assert_eq!(s.pulled_space(), Some((1, 0.5)));
        let half = text(&s);
        assert!(half != first && half != second);
        assert_eq!(s.secure_palette_in(true).float, secure, "security surfaces wait for the space");
        assert!(!s.let_go_space(None));
        assert!(s.pulled_space().is_some_and(|(ix, share)| ix == 1 && share == 0.5), "it goes back from there");
        s.pull_space(-20.0);
        assert!(s.pulled_space().is_some_and(|(_, share)| share > 20.0 / wide), "caught again on its way");
        s.drop_pull();
        s.pull_space(-wide / 2.0);
        assert!(s.let_go_space(Some(Step::Next)));
        assert_eq!(s.space(), 1);
        assert!(s.pulled_space().is_some_and(|(ix, share)| ix == 0 && share == 0.5), "no jump as the space changes");
        std::thread::sleep(SETTLE);
        s.poll_swipe(&mut Tx::default());
        assert!(s.pulled_space().is_none() && text(&s) == second);
        s.pull_space(wide / 2.0);
        s.switch_space(0);
        assert!(s.pulled_space().is_none() && text(&s) == first, "a click or a key switches at once");
        s.prefs.reduce_motion = true;
        s.pull_space(-wide / 2.0);
        assert!(s.pulled_space().is_none() && text(&s) == first);
        s.let_go_space(Some(Step::Next));
        assert!(s.pulled_space().is_none() && text(&s) == second);
    }

    #[test]
    fn a_private_space_never_shares_its_colours() {
        let mut s = fresh();
        s.drawn_dark.set(true);
        let first = s.palette(true).card;
        s.private_space();
        let private = s.space();
        s.switch_space(0);
        s.pull_space(if private > 0 { -100.0 } else { 100.0 });
        assert_eq!(s.palette(true).card, first);
    }

    #[test]
    fn a_swipe_steps_only_where_the_page_and_its_history_let_go() {
        let mut s = fresh();
        s.new_tab("https://a.test/");
        let key = s.model.active.unwrap();
        s.live_mut(key).back = true;
        let swipe = |dx: f32, dy: f32, ways: Option<&str>| PageSwipe { key, dx, dy, ways: ways.map(str::to_owned), natural: true };
        assert_eq!(swipe(REACH, 0.0, Some("bf")).way(&s), Some(true));
        assert_eq!(swipe(REACH, 0.0, None).way(&s), None, "the page has not answered");
        assert_eq!(swipe(REACH, 0.0, Some("f")).way(&s), None, "the page scrolls that way itself");
        assert_eq!(swipe(-REACH, 0.0, Some("bf")).way(&s), None, "no page forward");
        assert_eq!(swipe(REACH, REACH, Some("bf")).way(&s), None, "a slanted scroll");
    }

    fn wheel(phase: GesturePhase, dx: f32, dy: f32) -> WheelEvent {
        let mut w = WheelEvent::default();
        (w.phase, w.dx, w.dy, w.precise) = (phase, dx, dy, true);
        w
    }

    #[test]
    fn a_swipe_the_system_calls_off_steps_nowhere() {
        let mut s = fresh();
        s.new_tab("https://a.test/");
        let key = s.model.active.unwrap();
        s.live_mut(key).back = true;
        let begun = || Some(PageSwipe { key, dx: 0.0, dy: 0.0, ways: Some("bf".into()), natural: true });
        let way = |s: &State| s.tools.swipe.page.as_ref().map(|p| p.way(s));
        s.tools.swipe.page = begun();
        s.page_wheel(key, &wheel(GesturePhase::Moved, REACH / WAY, 0.0));
        assert_eq!(way(&s), Some(Some(true)));
        let mut glide = wheel(GesturePhase::Moved, -2.0 * REACH / WAY, 0.0);
        glide.momentum = true;
        s.page_wheel(key, &glide);
        assert_eq!(way(&s), Some(Some(true)), "the glide is not the fingers'");
        let mut off = wheel(GesturePhase::Ended, 0.0, 0.0);
        off.cancelled = true;
        s.page_wheel(key, &off);
        assert!(s.tools.swipe.page.is_none());
        s.tools.swipe.page = begun();
        let mut notch = wheel(GesturePhase::Moved, REACH / WAY, 0.0);
        notch.precise = false;
        s.page_wheel(key, &notch);
        assert_eq!(way(&s), Some(None), "a mouse's wheel never swipes");
    }

    /// What Rune reports for a finger's way of one point: twelvefold on Linux.
    const GIVEN: f32 = if cfg!(target_os = "linux") { 12.0 } else { 1.0 };

    #[test]
    fn a_page_swipe_counts_the_fingers_own_way() {
        let mut s = fresh();
        s.new_tab("https://a.test/");
        let key = s.model.active.unwrap();
        s.tools.swipe.page = Some(PageSwipe { key, dx: 0.0, dy: 0.0, ways: None, natural: true });
        for _ in 0..10 {
            s.page_wheel(key, &wheel(GesturePhase::Moved, 5.0 * GIVEN, 1.0 * GIVEN));
        }
        let p = s.tools.swipe.page.as_ref().unwrap();
        assert!((p.dx - 50.0).abs() < 0.01 && (p.dy - 10.0).abs() < 0.01, "{} {}", p.dx, p.dy);
    }

    #[test]
    fn a_swipe_called_off_over_the_sidebar_or_the_bar_changes_nothing() {
        let ends = |cancelled: bool| {
            let mut w = wheel(GesturePhase::Ended, 0.0, 0.0);
            w.cancelled = cancelled;
            w
        };
        let natural = if crate::native::natural_scrolling() { 1.0 } else { -1.0 };
        for cancelled in [true, false] {
            let tx = &mut Tx::default();
            let mut s = fresh();
            s.private_space();
            let private = s.space();
            s.switch_space(0);
            let way = if private > 0 { -natural } else { natural };
            s.sidebar_wheel(&wheel(GesturePhase::Began, 0.0, 0.0), tx);
            for _ in 0..10 {
                s.sidebar_wheel(&wheel(GesturePhase::Moved, way * s.sidebar_width / 10.0 * GIVEN, 0.0), tx);
            }
            s.sidebar_wheel(&ends(cancelled), tx);
            assert_eq!(s.space() == 0, cancelled, "the space");
            assert!(s.pulled_space().is_none() || s.tools.swipe.rest.is_some(), "the colours go back");

            let mut s = fresh();
            s.new_tab("https://a.test/");
            s.set_layout(Layout::Gestures);
            s.bar_wheel(&wheel(GesturePhase::Began, 0.0, 0.0), tx);
            for _ in 0..10 {
                s.bar_wheel(&wheel(GesturePhase::Moved, 0.0, -natural * 6.0 * GIVEN), tx);
            }
            s.bar_wheel(&ends(cancelled), tx);
            assert_eq!(s.tools.deck.is_none(), cancelled, "the deck");
        }
    }

    #[test]
    fn a_swipe_on_the_bar_opens_the_deck_or_changes_the_tab() {
        let mut s = fresh();
        for host in ["a", "b"] {
            s.new_tab(&format!("https://{host}.test/"));
        }
        s.set_layout(Layout::Gestures);
        let up = if crate::native::natural_scrolling() { -1.0 } else { 1.0 };
        let swipe = |s: &mut State, dx: f32, dy: f32| {
            let tx = &mut Tx::default();
            s.bar_wheel(&wheel(GesturePhase::Began, 0.0, 0.0), tx);
            for _ in 0..10 {
                s.bar_wheel(&wheel(GesturePhase::Moved, dx / WAY / 10.0, dy / WAY / 10.0), tx);
            }
            s.bar_wheel(&wheel(GesturePhase::Ended, 0.0, 0.0), tx);
        };
        let shown = s.model.active;
        swipe(&mut s, 0.0, up * 20.0);
        assert!(s.tools.deck.is_none() && s.model.active == shown, "too short");
        swipe(&mut s, -up * 200.0, 0.0);
        assert_ne!(s.model.active, shown, "sideways, the tab before");
        swipe(&mut s, 0.0, up * 60.0);
        assert_eq!(s.tools.deck.as_ref().map(|d| d.at), Some(0));
        s.tools.deck = None;
        browser_core::prefs::GESTURES.set(&s.core.disk, false);
        swipe(&mut s, 0.0, up * 60.0);
        assert!(s.tools.deck.is_none(), "swipes are off");
    }

    #[test]
    fn the_deck_closes_cards_and_stays_open() {
        let mut s = fresh();
        for host in ["a", "b", "c"] {
            s.new_tab(&format!("https://{host}.test/"));
        }
        s.tools.deck = Some(Deck::on(2));
        assert!(s.deck_pressed("backspace", false));
        assert_eq!((s.current().tabs.len(), s.tools.deck.as_ref().map(|d| d.at)), (2, Some(1)));
        assert!(!s.deck_pressed("backspace", true), "a held key closes nothing");
        assert!(s.deck_pressed("enter", false));
        assert!(s.tools.deck.is_none());
    }

    #[test]
    fn a_page_without_a_ground_of_its_own_is_white_in_its_picture() {
        let png = rune::image::encode_png_rgba8(3, 1, &[0, 0, 0, 0, 9, 9, 9, 255, 0, 0, 0, 51]).unwrap();
        assert_eq!(page_rgba(&png), Some((3, 1, vec![255, 255, 255, 255, 9, 9, 9, 255, 204, 204, 204, 255])));
    }

    #[test]
    fn no_picture_is_taken_of_a_private_or_a_lockdown_page_nor_kept_past_the_deck() {
        let png = |v: u8| rune::image::encode_png_rgba8(48, 30, &[v, v, v, 255].repeat(48 * 30)).ok();
        let mut s = fresh();
        s.new_tab("https://a.test/");
        let key = s.model.active.unwrap();
        s.took_picture(key, png(9));
        assert!(s.tools.deck.is_none(), "no deck");
        s.tools.deck = Some(Deck::on(0));
        s.took_picture(key, png(255));
        let deck = s.tools.deck.as_ref().unwrap();
        assert!(deck.pictures.len() == 1 && deck.ground.is_some());
        s.bar.previews = false;
        assert!(!s.may_picture(key), "page previews are off");
        s.bar.previews = true;
        let profile = s.profile_of(key).unwrap().1;
        s.core.disk.set_site_override(profile, "a.test", Some(shield::ShieldLevel::Lockdown)).unwrap();
        assert!(!s.may_picture(key), "Lockdown");
        s.private_space();
        s.new_tab("https://a.test/");
        let private = s.model.active.unwrap();
        s.tools.deck = Some(Deck::on(0));
        s.took_picture(private, png(9));
        let deck = s.tools.deck.as_ref().unwrap();
        assert!(private.private && deck.pictures.is_empty() && deck.ground.is_none());
        s.tools.deck = None;
        s.press_switcher(true);
        s.took_picture(private, png(9));
        s.took_picture(key, png(9));
        assert!(s.switcher.as_ref().is_none_or(|(_, cards)| cards.pictures.is_empty()), "nor for the switcher");
    }
}
