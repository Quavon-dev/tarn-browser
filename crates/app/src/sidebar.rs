// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::time::{Duration, Instant};

use browser_core::prefs::TileShape;
use gpui::{
    AnyElement, AppContext, Background, Bounds, ClickEvent, Context, Div, DragMoveEvent, Empty, FontWeight, InteractiveElement, IntoElement, KeyDownEvent,
    MouseButton, MouseMoveEvent, ParentElement, Pixels, Point, Render, Rgba, ScrollHandle, SharedString, Stateful, StatefulInteractiveElement, Styled,
    StyledImage, Task, Transformation, Window, canvas, div, img, prelude::FluentBuilder, px, radians, rgb,
};
use store::{Folder, Group, Id, Tab, TabKind};
use ui::controls::{Depth, Type};
use ui::controls::{button, chrome_button, favicon, field, focus_ring, icon_button, spinner, tab_stop, tooltip};
use ui::glass::GlassExt;
use ui::icon::{ICON, ICON_SMALL, Icon, icon};
use ui::motion::{
    EXIT, FADE, GROW, SETTLE, SLIDE, SLIDE_TO, SWEEP, TAB_IN, TAB_OUT, animate, animate_linear, arrive, bounce, hover_fill, phase, progress, spring, transition,
};
use ui::text::OneLine;
use ui::text::bounded_title;
use ui::theme::{Elevation, PROFILE_COLORS, TEXT, TEXT_SMALL, TEXT_TINY, TOOLBAR_HEIGHT, TRAFFIC_LIGHT_INSET, Theme, type_scale};

use crate::browser::{Browser, SpaceRef, TabKey, folder_tree, tab_host};
use crate::gestures::{Step, follow};
use crate::groups::RenameTarget;
use crate::peek::GRACE;
use crate::prefs::Pref;

/// The default; the live width is `Browser::sidebar_width`.
pub const SIDEBAR_WIDTH: f32 = 256.;
const FLOATING_WIDTH: f32 = 244.;
pub const SIDEBAR_MARGIN: f32 = 6.;
pub(crate) const HEADER_HEIGHT: f32 = TOOLBAR_HEIGHT - SIDEBAR_MARGIN;
/// Where the header starts, clear of the window's traffic lights.
const NOTCH_WIDTH: f32 = TRAFFIC_LIGHT_INSET - SIDEBAR_MARGIN - 4.;
pub(crate) const TILE_GAP: f32 = 8.;
/// The room between pinned sites, tighter than the sidebar's margins.
const TILE_SPACING: f32 = 5.;
fn floating_radius() -> f32 {
    Theme::radius_sheet(20.)
}

/// The width a sidebar takes until the user sets one.
pub(crate) fn default_width() -> f32 {
    if Theme::floats() { FLOATING_WIDTH } else { SIDEBAR_WIDTH }
}

/// The open tab's title, which on glass needs more than medium to stand out.
pub(crate) fn active_weight() -> FontWeight {
    if Theme::floats() { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM }
}

/// Tab titles and the address on glass, a touch larger than body text.
pub(crate) fn text_size() -> f32 {
    if Theme::floats() { 13.5 } else { TEXT }
}

/// A tab's icon in the sidebar and the tab strip.
pub(crate) fn tab_glyph() -> f32 {
    if Theme::floats() { 18. } else { 16. }
}

/// The sidebar's distance from the window's edges, its own margins and its header's height, wider
/// while it floats over the page as glass.
pub(crate) fn inset() -> f32 {
    if Theme::floats() { 10. } else { SIDEBAR_MARGIN }
}

pub(crate) fn gap() -> f32 {
    if Theme::floats() { 10. } else { TILE_GAP }
}

pub(crate) fn header_height() -> f32 {
    if Theme::floats() { TOOLBAR_HEIGHT } else { HEADER_HEIGHT }
}

pub(crate) const CLOSE_WIDTH: f32 = 28.;
/// The row's `gap_2p5`.
const CLOSE_GAP: f32 = 10.;
const INNER_PAD: f32 = 3.;
/// A drag the fingers stop feeding (a cancelled gesture, a hidden sidebar) springs back after this.
const DRAG_IDLE: Duration = Duration::from_secs(2);

/// Sidebar rows that are animating in or out, and the group whose open state just changed.
#[derive(Default)]
pub struct Motion {
    pub(crate) entering: Vec<(Id, Instant)>,
    /// Private stores number tabs on their own, so a row is told apart by store and by when it left.
    leaving: Vec<(bool, Instant, Tab)>,
    pub(crate) toggled_group: Option<(Id, Instant)>,
    resizing: bool,
    /// The row whose close button shows, since when, and how far it had grown then.
    pub(crate) hovered: Option<(TabKey, Instant, f32)>,
    /// The row the pointer last left, when, and how far its button had grown.
    pub(crate) unhovered: Option<(TabKey, Instant, f32)>,
    /// Where the pointer last moved over the list.
    pub(crate) pointer: Option<Point<Pixels>>,
    /// Where the pointer rested when rows moved under it; the row there already shows its button.
    pub(crate) rested: Option<Point<Pixels>>,
    loading: HashSet<TabKey>,
    load_flips: Vec<(TabKey, Instant)>,
    /// Each space's list, by index, for where it is scrolled and where its sections were laid out.
    lists: RefCell<HashMap<usize, ScrollHandle>>,
    /// The row the arrow or Tab keys last moved the focus from; it and its neighbours stay built.
    keyboard: Option<TabKey>,
    /// Rows and group cards gliding to their new places after Tidy or its Undo.
    pub(crate) reflow: std::rc::Rc<RefCell<browser_core::motion::Reflow>>,
}

impl Motion {
    fn note(&mut self, loading: HashSet<TabKey>, reduce: bool, now: Instant) {
        self.load_flips.retain(|(_, at)| !reduce && now - *at < TAB_IN);
        if !reduce {
            self.load_flips.extend(loading.symmetric_difference(&self.loading).map(|k| (*k, now)));
        }
        self.loading = loading;
    }

    /// How far `key`'s close button has grown.
    pub(crate) fn grown(&self, key: TabKey) -> f32 {
        match (self.hovered, self.unhovered) {
            (Some((k, at, from)), _) if k == key => from + (1. - from) * progress(at, FADE),
            (_, Some((k, at, reached))) if k == key => reached * (1. - progress(at, FADE)),
            _ => 0.,
        }
    }

    pub(crate) fn leave(&mut self, key: TabKey, now: Instant, reached: f32) {
        self.unhovered = Some((key, now, reached));
        self.hovered = self.hovered.filter(|(k, ..)| *k != key);
    }

    /// Rows moved while the pointer rested: hover events now lag behind what is under it.
    pub(crate) fn forget_pointer(&mut self) {
        if let Some((k, ..)) = self.hovered {
            self.leave(k, Instant::now(), self.grown(k));
        }
        self.rested = self.pointer;
    }

    fn animating(&self, key: TabKey) -> bool {
        self.entering.iter().any(|(id, _)| *id == key.id) || self.load_flips.iter().any(|(k, _)| *k == key) || self.grown(key) > 0.
    }

    pub(crate) fn near_rest(&self, at: Point<Pixels>) -> bool {
        self.rested.is_some_and(|p| (p.x - at.x).abs() + (p.y - at.y).abs() < px(Theme::tab_row() / 2.))
    }

    /// A row laid out under the resting pointer takes the hover no event will report, its button already grown.
    pub(crate) fn settle(&mut self, key: TabKey, row: Bounds<Pixels>, at: Point<Pixels>, now: Instant) -> bool {
        if self.hovered.is_some() || !self.near_rest(at) || !row.contains(&at) {
            return false;
        }
        self.hovered = Some((key, now, 1.));
        self.rested = None;
        true
    }
}

/// Another space's lists beside the current ones during a space switch or a swipe. `offset` is
/// where the current list sits: `base` plus the fingers' travel while dragging, else where its
/// spring to 0 began.
pub struct Slide {
    base: f32,
    offset: f32,
    since: Option<Instant>,
    _expire: Option<Task<()>>,
    ix: Option<usize>,
    tabs: Vec<Tab>,
    folders: Vec<Folder>,
    groups: Vec<Group>,
}

#[derive(Clone)]
struct SidebarResize;

impl Render for SidebarResize {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

#[derive(Clone)]
pub struct DraggedTab {
    pub key: TabKey,
    pub title: SharedString,
}

impl Render for DraggedTab {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        drag_chip(self.title.clone())
    }
}

#[derive(Clone)]
pub struct DraggedGroup {
    id: Id,
    name: SharedString,
}

impl Render for DraggedGroup {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        drag_chip(self.name.clone())
    }
}

#[derive(Clone)]
pub struct DraggedFolder {
    id: Id,
    name: SharedString,
}

impl Render for DraggedFolder {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        drag_chip(self.name.clone())
    }
}

#[derive(Clone)]
pub struct DraggedBookmark {
    id: Id,
    title: SharedString,
    private: bool,
}

impl Render for DraggedBookmark {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        drag_chip(self.title.clone())
    }
}

fn dragging_tabs(cx: &gpui::App) -> bool {
    cx.has_active_drag() && !cx.active_drag_is::<DraggedBookmark>()
}

fn drag_chip(title: SharedString) -> Div {
    div()
        .px_2p5()
        .py_1()
        .rounded(px(Theme::radius_row()))
        .bg(Theme::surface())
        .relative()
        .raised(Theme::radius_row())
        .text_color(Theme::text())
        .text_size(px(TEXT))
        .max_w(px(220.))
        .shadow(Elevation::Popover.shadow())
        .one_line(title)
}

use crate::tabs::display_title as label;

/// The site's own icon once fetched, otherwise its tinted initial.
pub fn site_icon(b: &Browser, url: &str, size: f32) -> AnyElement {
    tab_icon(b, url, size, false)
}

/// The icon of `key`'s site from the tab's own profile, for a tab that may sit in another
/// space than the one shown.
pub(crate) fn tab_site_icon(b: &Browser, key: crate::browser::TabKey, url: &str, size: f32) -> AnyElement {
    match b.profile_of(key).and_then(|profile| b.find_favicon((key.private, profile), url)) {
        Some(image) => img(image).w(px(size)).h(px(size)).flex_none().rounded(px(size * 0.22)).into_any_element(),
        None => favicon(&tab_host(url).unwrap_or_default(), size).into_any_element(),
    }
}

/// Marks a tab out of sight that waits for an answer; it says nothing of what the page asks.
pub(crate) fn waiting_badge(b: &Browser, key: TabKey) -> Option<Stateful<Div>> {
    b.waits_for_answer(key).then(|| {
        let id = ("waiting", key.id as u64);
        div().id(id).flex_none().child(icon(Icon::Bell, 12., Theme::accent_text())).tooltip(tooltip("Waiting for your answer", None))
    })
}

/// A sleeping tab's icon is greyed and faded, so awake tabs stand out at a glance.
pub(crate) fn tab_icon(b: &Browser, url: &str, size: f32, asleep: bool) -> AnyElement {
    let dim = if asleep { 0.4 } else { 1. };
    match b.favicon(url) {
        Some(image) => img(image).w(px(size)).h(px(size)).flex_none().rounded(px(size * 0.22)).grayscale(asleep).opacity(dim).into_any_element(),
        None => favicon(&tab_host(url).unwrap_or_default(), size).opacity(dim).into_any_element(),
    }
}

/// Columns of the tile grid for `count` tiles in a sidebar `sidebar` points wide, and the width
/// of a full row's tiles.
fn tile_grid(sidebar: f32, count: usize, shape: TileShape) -> (u16, f32) {
    use browser_core::tabs::tile_row_sized;
    let width = sidebar - 2. - 2. * gap();
    let min = shape.min_width();
    let columns = tile_row_sized(width, TILE_SPACING, count, min).0;
    (u16::try_from(columns).unwrap_or(u16::MAX), tile_row_sized(width, TILE_SPACING, usize::MAX, min).1)
}

fn space_tint(s: &SpaceRef) -> Option<Rgba> {
    (!s.private).then(|| Theme::profile_color(&s.space.color)).flatten()
}

/// Blends two optional tints; a missing one is the other made transparent, so only the wash fades.
fn mix(from: Option<Rgba>, to: Option<Rgba>, t: f32) -> Option<Rgba> {
    let clear = |c: Rgba| Rgba { a: 0., ..c };
    let (a, b) = (from.or(to.map(clear))?, to.or(from.map(clear))?);
    let lerp = |x: f32, y: f32| x + (y - x) * t;
    Some(Rgba { r: lerp(a.r, b.r), g: lerp(a.g, b.g), b: lerp(a.b, b.b), a: lerp(a.a, b.a) })
}

fn current_tint(b: &Browser) -> Option<Rgba> {
    let tint = |ix: usize| b.model.spaces.get(ix).and_then(space_tint);
    let (other, shown) = b.slide_other().map_or((None, 0.), |(ix, _, shown)| (tint(ix), shown));
    mix(tint(b.model.space_ix), other, shown)
}

pub(crate) fn background(b: &Browser, card: bool) -> Background {
    current_tint(b).map_or_else(|| if card { Theme::sidebar_solid() } else { Theme::sidebar() }, |tint| Theme::sidebar_tinted(tint, card))
}

pub fn group_color(g: &Group) -> Rgba {
    rgb(group_rgb(g))
}

/// A group's colour as `0xRRGGBB`: its pick, or one fixed by its id.
pub fn group_rgb(g: &Group) -> u32 {
    browser_core::tabs::group_color(g, &PROFILE_COLORS)
}

impl Browser {
    /// Called with the previous tab list after a reload; tabs added to the same space slide in.
    pub(crate) fn note_new_tabs(&mut self, old: &[Tab]) {
        self.motion.entering.retain(|(_, at)| at.elapsed() < TAB_IN);
        let row = |tabs: &[Tab], id: Id| tabs.iter().position(|t| t.id == id);
        if self.motion.hovered.is_some_and(|(k, ..)| row(old, k.id) != row(&self.model.tabs, k.id)) {
            self.motion.forget_pointer();
        }
        let same_space = old.first().zip(self.model.tabs.first()).is_some_and(|(a, b)| a.space_id == b.space_id);
        if same_space && !self.pref(Pref::ReduceMotion) {
            let known: HashSet<Id> = old.iter().map(|t| t.id).collect();
            let now = Instant::now();
            self.motion.entering.extend(self.model.tabs.iter().filter(|t| !known.contains(&t.id)).map(|t| (t.id, now)));
        }
    }

    pub(crate) fn note_motion(&mut self) {
        let loading = self.pages.iter().filter(|(_, p)| p.loading).map(|(k, _)| *k).collect();
        self.motion.note(loading, ui::motion::reduced(), Instant::now());
    }

    /// Slides from the space at `from`, whose lists are given, to the current one when a swipe or
    /// its slide is under way; otherwise the switch shows at once.
    pub(crate) fn slide_from(&mut self, from: usize, (tabs, folders, groups): (Vec<Tab>, Vec<Folder>, Vec<Group>)) {
        let start = browser_core::sidebar::slide_start(self.slide_offset(), from, self.model.space_ix, self.sidebar_width, self.pref(Pref::ReduceMotion));
        self.slide = start.filter(|_| from < self.model.spaces.len()).map(|offset| Slide {
            base: 0.,
            offset,
            since: Some(Instant::now()),
            _expire: None,
            ix: Some(from),
            tabs,
            folders,
            groups,
        });
    }

    pub(crate) fn follow_drag(&mut self, dx: f32, cx: &mut Context<Self>) {
        if self.pref(Pref::ReduceMotion) {
            return;
        }
        let width = self.sidebar_width;
        let dragging = self.slide.as_ref().filter(|s| s.since.is_none());
        let base = dragging.map_or_else(|| self.slide_offset().unwrap_or(0.) - dx, |s| s.base);
        let ix = self.neighbour(if base + dx < 0. { Step::Next } else { Step::Previous });
        let offset = follow(base + dx, width, ix.is_some());
        let slide = match self.slide.take() {
            Some(s) if s.since.is_none() && s.ix == ix => s,
            _ => {
                let (tabs, folders, groups) = ix.map(|ix| self.space_lists(ix)).unwrap_or_default();
                Slide { base, offset, since: None, _expire: None, ix, tabs, folders, groups }
            }
        };
        let expire = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DRAG_IDLE).await;
            this.update(cx, |b, cx| b.cancel_drag(cx)).ok();
        });
        self.slide = Some(Slide { base, offset, _expire: Some(expire), ..slide });
        cx.notify();
    }

    pub(crate) fn cancel_drag(&mut self, cx: &mut Context<Self>) {
        if let Some(s) = self.slide.as_mut().filter(|s| s.since.is_none()) {
            s.since = Some(Instant::now());
            cx.notify();
        }
    }

    fn slide_offset(&self) -> Option<f32> {
        let s = self.slide.as_ref()?;
        match s.since {
            None => Some(s.offset),
            Some(at) => (at.elapsed() < SLIDE).then(|| s.offset * (1. - progress(at, SLIDE))),
        }
    }

    /// The other space's index, its list's offset and the share of the sidebar it covers.
    fn slide_other(&self) -> Option<(usize, f32, f32)> {
        let offset = self.slide_offset()?;
        let ix = self.slide.as_ref()?.ix?;
        let side = if ix > self.model.space_ix { self.sidebar_width } else { -self.sidebar_width };
        Some((ix, offset + side, (offset.abs() / self.sidebar_width).min(1.)))
    }

    /// Drops a finished slide, so the other space's tabs go with it; true while one animates.
    pub(crate) fn settle_slide(&mut self) -> bool {
        let animating = self.slide.as_ref().is_some_and(|s| s.since.is_some());
        if animating && self.slide_offset().is_none() {
            self.slide = None;
        }
        animating && self.slide.is_some()
    }

    fn as_other<R>(&mut self, f: impl FnOnce(&Browser) -> R) -> R {
        self.swap_other();
        let out = f(self);
        self.swap_other();
        out
    }

    fn swap_other(&mut self) {
        let Some(s) = self.slide.as_mut() else { return };
        let Some(ix) = s.ix.as_mut() else { return };
        std::mem::swap(&mut self.model.space_ix, ix);
        std::mem::swap(&mut self.model.tabs, &mut s.tabs);
        std::mem::swap(&mut self.model.folders, &mut s.folders);
        std::mem::swap(&mut self.model.groups, &mut s.groups);
    }

    /// Keeps a closed tab's row on screen while it collapses.
    /// Rows close up at once under a pointer over the list, so the next row's close button is
    /// where the last one was.
    pub(crate) fn tab_leaving(&mut self, tab: &Tab, cx: &mut Context<Self>) {
        if self.pref(Pref::ReduceMotion) || tab.kind != TabKind::Ephemeral || self.motion.pointer.is_some() {
            return;
        }
        let at = Instant::now();
        self.motion.leaving.push((self.model.private(), at, tab.clone()));
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(TAB_OUT + EXIT).await;
            this.update(cx, |b, cx| {
                b.motion.leaving.retain(|(_, left, _)| *left != at);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

pub fn render(b: &mut Browser, window: &Window, cx: &mut Context<Browser>) -> AnyElement {
    let bg = background(b, false);
    content(b, if b.lights_hidden() { gap() + 4. } else { NOTCH_WIDTH + 10. }, Some(window), cx)
        .relative()
        .w(px(b.sidebar_width))
        .flex_none()
        .m(px(inset()))
        .mr_0()
        .rounded(px(if Theme::floats() { floating_radius() } else { Theme::radius_tile() }))
        .map(|d| match Theme::floats() {
            true => ui::glass::sheet(d, floating_radius(), floating_fill(b), Theme::ring(), Elevation::Floating.offset_blur()),
            false => d.panel_fill(Theme::radius_tile(), bg, Some(Elevation::Page.offset_blur()), Theme::sidebar_tinted_gradient(current_tint(b), false)),
        })
        .child(resize_handle(cx))
        .into_any_element()
}

/// The floating sidebar's colour with a breath of the space's own.
fn floating_fill(b: &Browser) -> Rgba {
    let bar = gpui::rgba(Theme::floating().bar);
    current_tint(b).map_or(bar, |tint| Rgba { a: bar.a, ..mix(Some(bar), Some(tint), 0.1 * tint.a).unwrap_or(bar) })
}

fn resize_handle(cx: &mut Context<Browser>) -> impl IntoElement {
    let save = |b: &mut Browser, cx: &mut Context<Browser>| {
        if std::mem::take(&mut b.motion.resizing) {
            b.set_sidebar_width(b.sidebar_width, true, cx);
        }
    };
    div()
        .id("sidebar-resize")
        .absolute()
        .top(px(Theme::radius_tile()))
        .bottom(px(Theme::radius_tile()))
        .right(px(-inset()))
        .w(px(inset() + 3.))
        .cursor_col_resize()
        .on_drag(SidebarResize, |d, _, _, cx| cx.new(|_| d.clone()))
        .on_drag_move(cx.listener(|b, e: &DragMoveEvent<SidebarResize>, _, cx| {
            b.motion.resizing = true;
            b.set_sidebar_width(f32::from(e.event.position.x) - inset(), false, cx);
        }))
        .on_mouse_up(MouseButton::Left, cx.listener(move |b, _, _, cx| save(b, cx)))
        .on_mouse_up_out(MouseButton::Left, cx.listener(move |b, _, _, cx| save(b, cx)))
        .on_click(cx.listener(|b, e: &ClickEvent, _, cx| {
            if e.click_count() == 2 {
                b.set_sidebar_width(default_width(), true, cx);
            }
        }))
}

/// The sidebar as a card over the page below the toolbar, so the window's traffic lights stay
/// visible above it. It slides in from the window's left edge and fully back out, fading as it goes.
pub fn floating(b: &mut Browser, height: Pixels, closing: bool, cx: &mut Context<Browser>) -> AnyElement {
    let width = b.sidebar_width;
    let bg = background(b, true);
    let card = content(b, TILE_GAP + 4., None, cx)
        .absolute()
        .top_0()
        .left(px(SIDEBAR_MARGIN))
        .w(px(width))
        .h(height - px(SIDEBAR_MARGIN))
        .rounded(px(Theme::radius_tile()))
        .panel_fill(Theme::radius_tile(), bg, Some((2., GRACE / 3.)), Theme::sidebar_tinted_gradient(current_tint(b), true));
    let away = SIDEBAR_MARGIN + width + GRACE;
    let reduce = ui::motion::reduced();
    if closing {
        animate(card, "peek-out", EXIT, reduce, move |el, t| el.left(px(SIDEBAR_MARGIN - away * t)).opacity(1. - t))
    } else {
        animate_linear(card, "peek-in", SETTLE, reduce, move |el, t| {
            let (shown, ahead) = arrive(t);
            el.left(px(SIDEBAR_MARGIN - away * if ahead < 0. { ahead / 4. } else { ahead })).opacity(shown)
        })
    }
}

/// `inset` keeps the header clear of the traffic lights when they share its row.
/// `window` is `None` for the floating card, shown only while the sidebar is hidden.
fn content(b: &mut Browser, inset: f32, window: Option<&Window>, cx: &mut Context<Browser>) -> Div {
    if !cx.has_active_drag() {
        b.split_drop = None;
        b.bookmark_drop = None;
    }
    let offset = b.slide_offset().unwrap_or(0.);
    // The other space is only shown, so a blocker on top keeps clicks and drops from reaching it.
    let blocker = || div().absolute().size_full().block_mouse_except_scroll();
    let other = b.slide_other().map(|(_, left, shown)| {
        let (title, list) = b.as_other(|b| (title(b, cx).into_any_element(), list(b, cx)));
        (
            div().absolute().inset_0().flex().items_center().justify_center().opacity(shown).child(title).child(blocker()),
            shown,
            [list.left(px(left)).into_any_element(), blocker().left(px(left)).into_any_element()],
        )
    });
    let shown = other.as_ref().map_or(0., |(_, shown, _)| *shown);
    let (other_title, other_list) = other.map(|(title, _, list)| (title, list)).unzip();
    let titles = div()
        .flex_initial()
        .min_w_0()
        .h_full()
        .relative()
        .flex()
        .child(div().size_full().flex().items_center().justify_center().opacity(1. - shown).child(title(b, cx)))
        .children(other_title);
    // The floating card shows while the toolbar is back above the page, so it leaves out its buttons.
    let docked = b.sidebar_shown() > 0.;
    let nav = b.nav_in_sidebar();
    let flat = Theme::floats();
    let address = b.sidebar_chrome() && docked;
    let header = div().h(px(header_height())).flex_none().pl(px(inset)).pr(px(gap())).flex().items_center().gap_1();
    let header = if nav {
        let page = b.model.active.map(|k| b.page(k)).unwrap_or_default();
        header
            .when(!flat, |d| d.child(crate::toolbar::sidebar_toggle(b, cx)))
            .child(div().flex_1().h_full().window_control_area(gpui::WindowControlArea::Drag))
            .when(flat, |d| d.child(crate::toolbar::sidebar_toggle(b, cx)))
            .child(crate::toolbar::history(b, &page, cx))
    } else {
        div().h(px(gap())).flex_none()
    };
    div()
        .flex()
        .flex_col()
        .on_mouse_down(MouseButton::Right, cx.listener(|b, _, w, cx| b.sidebar_menu(w, cx)))
        .on_drop(cx.listener(Browser::drop_files))
        .text_color(Theme::text())
        .text_size(px(text_size()))
        .child(header)
        .when(address, |d| d.child(div().flex_none().px(px(gap())).pb(px(gap())).child(crate::toolbar::sidebar_address(b, cx))))
        .child(
            div()
                .flex_1()
                .min_h_0()
                .relative()
                .overflow_hidden()
                .on_scroll_wheel(cx.listener(|b, e, w, cx| b.sidebar_swipe(e, w, cx)))
                .child(list(b, cx).left(px(offset)))
                .children(other_list.into_iter().flatten()),
        )
        .children(crate::mini_player::render(b, cx))
        .when_some(window, |d, window| d.children(pills(b, window, cx)))
        .child(footer(b, titles, cx))
}

/// What waits on the user outside the page: an agent in this window, an update to restart into.
fn pills(b: &Browser, window: &Window, cx: &mut Context<Browser>) -> Vec<Stateful<Div>> {
    let pill = |id: &'static str| {
        div()
            .id(id)
            .mx(px(gap()))
            .mb_1()
            .h(px(40.))
            .px_3()
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .rounded(px(Theme::radius_control(40.)))
            .relative()
            .bg(Theme::raised())
            .raised(Theme::radius_control(40.))
    };
    let agent = crate::agent::status(window, cx).map(|(text, asking)| {
        pill("agent-pill")
            .tooltip(tooltip(SharedString::from(bounded_title(&text)), None))
            .child(icon(Icon::Sparkles, ICON, if asking { Theme::warning() } else { Theme::muted() }))
            .child(div().flex_1().min_w_0().text_color(if asking { Theme::warning() } else { Theme::text() }).one_line(if asking {
                "Agent needs you"
            } else {
                "Agent at work"
            }))
    });
    let update = b.core.update_ready.borrow().clone().map(|version| {
        pill("update-pill")
            .pr_1()
            .tooltip(tooltip(format!("Tarn {version} is ready to install"), None))
            .child(icon(Icon::ArrowDown, ICON, Theme::muted()))
            .child(div().flex_1().min_w_0().one_line("Update ready"))
            .child(button("update-restart-pill", "Restart", true).on_click(|_, _, cx| crate::shared::restart_to_update(cx)))
    });
    agent.into_iter().chain(update).collect()
}

fn profile_button(b: &Browser, cx: &mut Context<Browser>) -> Stateful<Div> {
    // A private space's profile lives in the private store, so it is not edited from here.
    let private = b.model.current_space().is_some_and(|s| s.private);
    // Shown even without a loaded profile, as it is the way to Settings and the Library.
    let profile = b.current_loaded().map(|rt| ((!private).then_some(rt.profile.id), rt.profile.name.clone(), rt.profile.color.clone()));
    let flat = Theme::floats();
    let mut used = b.model.spaces.iter().filter(|s| !s.private).map(|s| s.space.profile_id);
    let first = used.next();
    let plain = flat && used.all(|p| Some(p) == first);
    let at = std::rc::Rc::<std::cell::Cell<_>>::default();
    let (id, name, color) = profile.unwrap_or_default();
    let color = Theme::profile_color(&color).unwrap_or(Theme::faint());
    let initial = SharedString::from(name.trim().chars().next().map(|c| c.to_uppercase().collect::<String>()).unwrap_or_default());
    if plain { chrome_button("profile-menu", Icon::Person, true) } else { ui::controls::round_button("profile-menu", 30.).child(avatar(color, 22., initial)) }
        .child(crate::address::measure(at.clone()))
        .tooltip(tooltip(SharedString::from(if name.is_empty() { "Profile".to_owned() } else { bounded_title(&name) }), None))
        .on_click(cx.listener(move |b, _, w, cx| {
            b.menu_at = Some(at.get());
            b.profile_menu(id, w, cx);
        }))
}

/// Downloads, the profile and the spaces, at the end of the panel over the page.
pub(crate) fn panel_tools(b: &Browser, cx: &mut Context<Browser>) -> Div {
    div()
        .occlude()
        .flex()
        .flex_none()
        .items_center()
        .gap_1()
        .child(crate::downloads::header_button(b, cx))
        .child(profile_button(b, cx))
        .children(space_dots(b, cx))
}

/// Downloads, the space switcher and the profile, under the list.
fn footer(b: &Browser, titles: Div, cx: &mut Context<Browser>) -> Div {
    let flat = Theme::floats();
    div()
        .h(px(44.))
        .flex_none()
        .px_2()
        .flex()
        .items_center()
        .gap_1()
        .child(div().w(px(30.)).flex_none().child(crate::downloads::header_button(b, cx)))
        .child(div().flex_1().min_w_0().h_full().flex().items_center().justify_center().gap_1().children(space_dots(b, cx)).when(!flat, |d| d.child(titles)))
        .child(div().w(px(30.)).flex_none().child(profile_button(b, cx)))
}

/// One dot per space to switch to, the current one a pill, and "+N" for those left out.
fn space_dots(b: &Browser, cx: &mut Context<Browser>) -> Option<Div> {
    let shown = browser_core::sidebar::space_dots(&b.model, browser_core::sidebar::SPACE_DOTS, |_| true);
    if shown.dots.is_empty() {
        return None;
    }
    let flat = Theme::floats();
    let dim = if flat { Theme::flat(0.15) } else { Theme::faint() };
    let dots = shown.dots.iter().enumerate().map(|(at, &ix)| {
        let space = &b.model.spaces[ix];
        let current = shown.current == Some(at);
        let color = match current || space.private {
            true if flat && !space.private && space.space.color.is_empty() => Theme::accent_text(),
            true => Theme::space_mark(&space.space.color, space.private),
            false => dim,
        };
        let (width, height) = match (flat, current) {
            (true, true) => (10., 9.),
            (true, false) => (7., 7.),
            (false, true) => (16., 6.),
            (false, false) => (6., 6.),
        };
        keyboard_row(div().id(("space-dot", ix)), move |b, w, cx| b.space_menu(ix, w, cx), cx)
            .h(px(20.))
            .px(px(3.))
            .flex()
            .items_center()
            .rounded(px(Theme::radius_row()))
            .cursor_pointer()
            .relative()
            .child(hover_fill(Theme::radius_row()))
            .tooltip(tooltip(SharedString::from(browser_core::sidebar::space_dot_label(&space.space.name, current)), None))
            .on_click(cx.listener(move |b, _, w, cx| b.switch_space(ix, w, cx)))
            .child(div().w(px(width)).h(px(height)).rounded(px(height / 2.)).bg(color))
    });
    let dots: Vec<_> = dots.collect();
    let more = (shown.more > 0).then(|| {
        tab_stop(div().id("space-dots-more"))
            .h(px(20.))
            .px_1()
            .flex()
            .items_center()
            .rounded(px(Theme::radius_row()))
            .cursor_pointer()
            .relative()
            .child(hover_fill(Theme::radius_row()))
            .text_size(px(TEXT_SMALL))
            .text_color(Theme::faint())
            .tooltip(tooltip(SharedString::from(browser_core::sidebar::more_spaces_label(shown.more)), None))
            .on_click(cx.listener(|b, _, w, cx| b.space_menu(b.model.space_ix, w, cx)))
            .child(format!("+{}", shown.more))
    });
    Some(div().flex_none().flex().items_center().children(dots).children(more))
}

/// Keyed by the space, so the two lists of a slide keep apart their scroll and row animations.
/// The tiles stay put above the space's lists, which scroll beneath them.
fn list(b: &Browser, cx: &mut Context<Browser>) -> Stateful<Div> {
    let scroll = b.motion.lists.borrow_mut().entry(b.model.space_ix).or_default().clone();
    let mut rows = div().id(("space-rows", b.model.space_ix));
    // GPUI scrolls a vertical list by a purely horizontal delta, which would scroll it during swipes.
    rows.style().restrict_scroll_to_axis = Some(true);
    let rows = rows
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .track_scroll(&scroll)
        .on_scroll_wheel(cx.listener(|b, _, _, _| b.motion.forget_pointer()))
        .px(px(gap()))
        .pb_2();
    let calendar = crate::calendar::section(b, cx);
    let chats = b.pref(Pref::SidebarChats).then(|| chats(b, cx)).flatten();
    let bookmarks = b.pref(Pref::SidebarBookmarks).then(|| bookmarks(b, cx)).flatten();
    let joined = Theme::floats()
        && calendar.is_none()
        && chats.is_none()
        && bookmarks.is_none()
        && b.model.folders.is_empty()
        && b.model.top_group().is_none()
        && !b.model.tabs.is_empty()
        && b.model.tabs.iter().all(|t| t.kind != TabKind::Pinned);
    let rows = crate::tab_strip::tab_track("sidebar-glide", rows)
        .when(Theme::floats() && !joined, |d| d.child(heading(b, cx)))
        .children(calendar)
        .children(chats)
        .children(bookmarks)
        .child(pinned(b, cx))
        .children(b.model.top_group().and_then(|id| b.model.groups.iter().enumerate().find(|(_, g)| g.id == id)).map(|(ix, g)| group_card(b, ix, g, cx)))
        .when(!browser_core::sidebar::space_empty(&b.model), |d| d.child(tidy(b, joined, cx)))
        .child(ephemeral(b, &scroll, cx));
    div()
        .id(("space-list", b.model.space_ix))
        .absolute()
        .size_full()
        .flex()
        .flex_col()
        .on_mouse_move(cx.listener(|b, e: &MouseMoveEvent, _, _| {
            b.motion.pointer = Some(e.position);
            b.motion.rested = b.motion.rested.filter(|_| b.motion.near_rest(e.position));
        }))
        .on_hover(cx.listener(|b, hovered: &bool, _, _| {
            if !hovered {
                b.motion.pointer = None;
                b.motion.rested = None;
            }
        }))
        .child(div().flex_none().px(px(gap())).child(tiles(b, cx)))
        .child(rows)
}

impl Browser {
    /// Whether `key` plays sound (`Some(false)`) or is muted (`Some(true)`).
    fn sound(&self, key: TabKey) -> Option<bool> {
        let playing = self.playing.contains(&key) || self.mini_player.player.shown(&[]).is_some_and(|(k, m)| k == key && m.playing);
        if self.tab_muted(key) { Some(true) } else { playing.then_some(false) }
    }

    /// The current profile's latest chats, while the profile's AI switch is on and it is not private.
    fn sidebar_chats(&self) -> Option<Vec<browser_core::sidebar::ChatRow>> {
        self.chat_rows.borrow_mut().rows(&self.model, &self.core, browser_core::now()).map(<[_]>::to_vec)
    }
}

/// The profile's latest assistant chats under a header that folds them and starts a new one.
fn chats(b: &Browser, cx: &mut Context<Browser>) -> Option<Div> {
    let rows = b.sidebar_chats()?;
    let open_chat = b.shown_chat();
    let header = keyboard_row(div().id("chats-header"), |b, w, cx| b.chats_menu(w, cx), cx)
        .rounded(px(Theme::radius_row()))
        .cursor_pointer()
        .relative()
        .child(hover_fill(Theme::radius_row()))
        .on_click(cx.listener(|b, _, _, cx| {
            b.chats_open = !b.chats_open;
            cx.notify();
        }))
        .h(px(Theme::tab_row()))
        .pl(px(10.))
        .flex()
        .items_center()
        .gap_1()
        .on_mouse_down(MouseButton::Right, cx.listener(|b, _, w, cx| b.chats_menu(w, cx)))
        .child(div().flex().items_center().gap_1().type_style(type_scale::LABEL).text_color(Theme::faint()).child("Chats").child(icon(
            if b.chats_open { Icon::ChevronDown } else { Icon::ChevronRight },
            ICON_SMALL,
            Theme::faint(),
        )))
        .child(div().flex_1())
        .child(tab_stop(icon_button("new-chat", Icon::SquarePen, true)).tooltip(tooltip("New Chat", None)).on_click(cx.listener(|b, _, window, cx| {
            cx.stop_propagation();
            b.toggle_assistant(true, window, cx);
            b.new_chat(window, cx);
        })));
    let rows = rows.into_iter().filter(|_| b.chats_open).map(|row| {
        let id = row.id;
        let active = open_chat == Some(id);
        keyboard_row(div().id(("chat", id as u64)), |_, _, _| {}, cx)
            .h(px(Theme::tab_row()))
            .pl(px(10.))
            .pr_2p5()
            .flex()
            .flex_none()
            .items_center()
            .gap_2p5()
            .rounded(px(Theme::radius_row()))
            .cursor_pointer()
            .when(active, |d| d.bg(Theme::selected()))
            .when(!active, |d| d.relative().child(hover_fill(Theme::radius_row())))
            .child(div().size(px(16.)).flex_none().flex().items_center().justify_center().child(icon(Icon::MessageCircle, ICON, Theme::muted())))
            .child(div().flex_1().one_line(SharedString::from(bounded_title(&row.title))))
            .child(div().flex_none().text_size(px(TEXT_SMALL)).text_color(Theme::faint()).child(row.when))
            .on_click(cx.listener(move |b, _, window, cx| {
                b.toggle_assistant(true, window, cx);
                b.open_chat(id, window, cx);
            }))
    });
    let header = ui::motion::hover_text("chats-header", header, Theme::muted(), Theme::text());
    Some(div().flex().flex_col().gap(px(Theme::row_gap())).mt_1().child(header).children(rows.collect::<Vec<_>>()))
}

fn bookmarks(b: &Browser, cx: &mut Context<Browser>) -> Option<Div> {
    use browser_core::bookmarks::{SidebarRow, sidebar_rows, title_or_host};
    if b.bookmarks.is_empty() {
        return None;
    }
    let header = keyboard_row(div().id("bookmarks-header"), |b, w, cx| b.bookmarks_menu(w, cx), cx)
        .rounded(px(Theme::radius_row()))
        .cursor_pointer()
        .relative()
        .child(hover_fill(Theme::radius_row()))
        .on_click(cx.listener(|b, _, _, cx| {
            b.bookmarks_open = !b.bookmarks_open;
            cx.notify();
        }))
        .h(px(Theme::tab_row()))
        .pl(px(10.))
        .flex()
        .items_center()
        .gap_1()
        .on_mouse_down(MouseButton::Right, cx.listener(|b, _, w, cx| b.bookmarks_menu(w, cx)))
        .drag_over::<DraggedBookmark>(|s, _, _, _| s.bg(Theme::accent_soft()))
        .on_drop(cx.listener(|b, dragged: &DraggedBookmark, _, cx| {
            if dragged.private == b.model.private() {
                b.bookmark_to_top(dragged.id, cx);
            }
        }))
        .child(div().flex().items_center().gap_1().child("Bookmarks").child(icon(
            if b.bookmarks_open { Icon::ChevronDown } else { Icon::ChevronRight },
            ICON_SMALL,
            Theme::faint(),
        )))
        .child(div().flex_1())
        .child(tab_stop(icon_button("manage-bookmarks", Icon::Library, true)).tooltip(tooltip("Manage Bookmarks", None)).on_click(cx.listener(
            |b, _, window, cx| {
                cx.stop_propagation();
                b.open_library(crate::library::Page::Bookmarks(None), None, window, cx);
            },
        )));
    let header = ui::motion::hover_text("bookmarks-header", header, Theme::muted(), Theme::text());
    let rows = if b.bookmarks_open { sidebar_rows(&b.bookmarks, b.bookmark_folders_open.open()) } else { Vec::new() };
    let child_follows = browser_core::bookmarks::children_below(&rows);
    let rows = rows.into_iter().enumerate().map(|(ix, row)| {
        let mark = match &row {
            SidebarRow::Mark { bookmark, .. } => Some((bookmark.id, child_follows[ix], bookmark.url.is_none())),
            SidebarRow::More { .. } => None,
        };
        let (depth, leading, title, row_id, open): (usize, AnyElement, String, _, _) = match row {
            SidebarRow::Mark { bookmark, depth, open } => match bookmark.url {
                Some(url) => {
                    let title = title_or_host(&bookmark.title, &url);
                    (depth, site_icon(b, &url, 16.), title, ("bookmark", bookmark.id as u64), BookmarkOpen::Page(url))
                }
                None => {
                    let folder = icon(if open { Icon::FolderOpen } else { Icon::Folder }, ICON, Theme::muted()).into_any_element();
                    (depth, folder, bookmark.title, ("bookmark", bookmark.id as u64), BookmarkOpen::Folder(bookmark.id))
                }
            },
            SidebarRow::More { folder, depth, hidden } => {
                let library = icon(Icon::Library, ICON, Theme::faint()).into_any_element();
                (depth, library, format!("{hidden} more in the Library"), ("bookmark-more", ix as u64), BookmarkOpen::Library(folder))
            }
        };
        let shown = SharedString::from(bounded_title(&title));
        keyboard_row(div().id(row_id), |b, w, cx| b.bookmarks_menu(w, cx), cx)
            .h(px(Theme::tab_row()))
            .pl(px(10. + 14. * depth as f32))
            .pr_2p5()
            .flex()
            .flex_none()
            .items_center()
            .gap_2p5()
            .rounded(px(Theme::radius_row()))
            .cursor_pointer()
            .relative()
            .child(hover_fill(Theme::radius_row()))
            .child(div().size(px(16.)).flex_none().flex().items_center().justify_center().child(leading))
            .child(div().flex_1().one_line(shown.clone()))
            .on_mouse_down(MouseButton::Right, cx.listener(|b, _, w, cx| b.bookmarks_menu(w, cx)))
            .on_click(cx.listener(move |b, _, window, cx| match &open {
                BookmarkOpen::Page(url) => b.open_url(url, window, cx),
                BookmarkOpen::Folder(id) => {
                    b.bookmark_folders_open.toggle(*id);
                    cx.notify();
                }
                BookmarkOpen::Library(folder) => b.open_library(crate::library::Page::Bookmarks(*folder), None, window, cx),
            }))
            .when_some(mark, |d, (id, children_below, folder)| bookmark_drag(b, d, id, children_below, folder, shown, cx))
    });
    Some(div().flex().flex_col().gap(px(Theme::row_gap())).mt_1().child(header).children(rows.collect::<Vec<_>>()))
}

fn bookmark_drag(b: &Browser, row: Stateful<Div>, id: Id, children_below: bool, folder: bool, title: SharedString, cx: &mut Context<Browser>) -> Stateful<Div> {
    use browser_core::bookmarks::{Place, drop_place, subtree};
    let private = b.model.private();
    row.on_drag(DraggedBookmark { id, title, private }, |d, _, _, cx| cx.new(|_| d.clone()))
        .map(|d| match b.bookmark_drop.filter(|(t, _)| *t == id).map(|(_, place)| place) {
            None => d,
            Some(Place::Into) => d.bg(Theme::accent_soft()),
            Some(place) => {
                let line = div().absolute().left(px(6.)).right(px(6.)).h(px(2.)).rounded_full().bg(Theme::accent());
                d.child(if place == Place::Before { line.top_0() } else { line.bottom_0() })
            }
        })
        .on_drag_move(cx.listener(move |b, e: &DragMoveEvent<DraggedBookmark>, _, cx| {
            let share = (e.event.position.y - e.bounds.origin.y) / e.bounds.size.height;
            let over = e.bounds.contains(&e.event.position) && !subtree(&b.bookmarks, e.drag(cx).id).contains(&id);
            let target = if over { Some((id, drop_place(folder, children_below, share))) } else { b.bookmark_drop.filter(|(t, _)| *t != id) };
            if b.bookmark_drop != target {
                b.bookmark_drop = target;
                cx.notify();
            }
        }))
        .on_drop(cx.listener(move |b, dragged: &DraggedBookmark, _, cx| {
            if let Some((_, place)) = b.bookmark_drop.take().filter(|(t, _)| *t == id && dragged.private == b.model.private()) {
                b.drop_bookmark(dragged.id, id, place, cx);
            }
        }))
}

enum BookmarkOpen {
    Page(String),
    Folder(Id),
    Library(Option<Id>),
}

/// A rule across the list, with Tidy, which sorts the loose tabs into groups.
fn tidy(b: &Browser, named: bool, cx: &mut Context<Browser>) -> Div {
    let enabled = browser_core::sidebar::cleanable(&b.model);
    let rest = if enabled { Theme::muted() } else { Theme::faint() };
    let button = keyboard_row(div().id("tidy"), |b, w, cx| b.organize_menu(w, cx), cx)
        .h(px(22.))
        .px_1p5()
        .flex()
        .items_center()
        .gap_1()
        .rounded(px(Theme::radius_row()))
        .type_style(type_scale::LABEL)
        .when(Theme::floats(), |d| d.text_size(px(TEXT_SMALL)).font_weight(FontWeight::NORMAL))
        .when(enabled, |d| d.cursor_pointer().relative().child(hover_fill(Theme::radius_row())))
        .when(!Theme::floats(), |d| d.child(icon(Icon::BroomSparkles, 13., rest)))
        .child("Tidy")
        .tooltip(tooltip("Tidy: sort loose tabs into groups — right-click or ⇧F10 for more", None))
        .on_click(cx.listener(move |b, _, _, cx| {
            if enabled {
                b.clean_up_tabs(cx);
            }
        }))
        .on_mouse_down(MouseButton::Right, cx.listener(|b, _, w, cx| b.organize_menu(w, cx)));
    let button = ui::motion::hover_text("tidy", button, rest, if enabled { Theme::text() } else { rest });
    let clear = (Theme::floats() && !b.model.ephemeral_keys().is_empty()).then(|| {
        let clear = keyboard_row(div().id("clear-tabs"), |b, w, cx| b.organize_menu(w, cx), cx)
            .h(px(22.))
            .px_1p5()
            .flex()
            .items_center()
            .rounded(px(Theme::radius_row()))
            .text_size(px(TEXT_SMALL))
            .cursor_pointer()
            .relative()
            .child(hover_fill(Theme::radius_row()))
            .child("Clear")
            .tooltip(crate::shortcuts::tip("Close All Tabs", &crate::CloseAllTabs))
            .on_click(cx.listener(|b, _, w, cx| b.close_all_tabs(w, cx)));
        ui::motion::hover_text("clear-tabs", clear, Theme::muted(), Theme::text())
    });
    div()
        .mx_2()
        .my_1()
        .h(px(24.))
        .flex()
        .items_center()
        .gap_2()
        .when(named, |d| d.mx_0().child(heading(b, cx)))
        .child(div().flex_1().h(px(1.)).bg(Theme::hairline()))
        .child(div().flex().children([Some(button), clear].into_iter().flatten()))
}

/// The space's name above its tabs, where the floating sidebar's footer leaves it out.
fn heading(b: &Browser, cx: &mut Context<Browser>) -> Div {
    div()
        .h(px(24.))
        .flex()
        .items_center()
        .type_style(type_scale::LABEL)
        .when(Theme::floats(), |d| d.text_size(px(TEXT_SMALL)))
        .text_color(Theme::muted())
        .child(title(b, cx))
}

fn title(b: &Browser, cx: &mut Context<Browser>) -> impl IntoElement {
    let (space_id, space_name) = b.model.current_space().map_or((0, String::new()), |s| (s.space.id, s.space.name.clone()));
    let glyph = b.model.current_space().map(|s| match (s.private, space_tint(s)) {
        (true, _) => (if b.model.burner_shown() { Icon::Flame } else { ui::icon::space_icon(&s.space.icon) }, Theme::warning()),
        (false, tint) => (ui::icon::space_icon(&s.space.icon), tint.unwrap_or(Theme::space_label())),
    });
    let heading = Theme::floats();
    let renaming = b.rename_input(RenameTarget::Space(space_id)).is_some();
    let private = b.model.current_space().is_some_and(|s| s.private);
    let separate = b.model.current_space().is_some_and(|s| s.space.data_store_uuid.is_some());
    let at = std::rc::Rc::<std::cell::Cell<_>>::default();
    let menu = move |b: &mut Browser, button: Option<gpui::Bounds<gpui::Pixels>>, w: &mut Window, cx: &mut Context<Browser>| {
        if b.rename_input(RenameTarget::Space(space_id)).is_none() {
            b.menu_at = button;
            b.space_menu(b.model.space_ix, w, cx);
        }
    };
    div()
        .id("space-switcher")
        .min_w_0()
        .h(px(28.))
        .pr_1()
        .flex()
        .items_center()
        .gap_1()
        .rounded(px(Theme::radius_row()))
        .when(renaming, |d| d.flex_1())
        .when(!renaming, |d| d.cursor_pointer().relative().child(hover_fill(Theme::radius_row())))
        .child(crate::address::measure(at.clone()))
        .on_click(cx.listener(move |b, _, w, cx| menu(b, Some(at.get()), w, cx)))
        .on_mouse_down(MouseButton::Right, cx.listener(move |b, _, w, cx| menu(b, None, w, cx)))
        .when(!heading, |d| d.text_size(px(TEXT)))
        .px_2()
        .when_some(glyph.filter(|_| private), |d, (glyph, color)| d.child(icon(glyph, ICON_SMALL, color)))
        .child(name(b, RenameTarget::Space(space_id), &space_name, cx))
        .when(separate, |d| {
            let mark = div().id("space-separate").flex_none().child(icon(Icon::KeyRound, ICON_SMALL, Theme::muted()));
            d.child(mark.tooltip(tooltip(browser_core::space_card::SEPARATE_MARK, None)))
        })
        .when(!renaming && !heading, |d| d.child(icon(Icon::ChevronUp, ICON_SMALL, Theme::muted())))
}

fn tab_drop(
    kind: TabKind,
    folder: Option<Id>,
    group: Option<Id>,
    on: Option<(TabKey, bool)>,
) -> impl Fn(&mut Browser, &DraggedTab, &mut Window, &mut Context<Browser>) {
    move |b, dragged, _, cx| {
        let at = browser_core::sidebar::DropAt { kind, folder, group, before: on.map(|(k, _)| k), below: on.is_some_and(|(_, below)| below) };
        if let Some(old) = browser_core::sidebar::drop_tab(&mut b.model, &b.core, dragged.key, at) {
            b.space_shown(&old);
            cx.notify();
        }
    }
}

/// Makes a sidebar row reachable with Tab and the arrow keys; Return and Space click it, and
/// ⇧F10 or the menu key open its menu. A mouse press leaves the keyboard where it was.
pub(crate) fn keyboard_row(
    row: Stateful<Div>,
    menu: impl Fn(&mut Browser, &mut Window, &mut Context<Browser>) + 'static,
    cx: &mut Context<Browser>,
) -> Stateful<Div> {
    row.tab_index(0).focus(|s| s.shadow(focus_ring())).on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default()).on_key_down(cx.listener(
        move |b, e: &KeyDownEvent, window, cx| {
            if b.renaming.is_some() {
                return;
            }
            let shift = e.keystroke.modifiers.shift;
            match e.keystroke.key.as_str() {
                "down" => window.focus_next(),
                "tab" if !shift => window.focus_next(),
                "up" | "tab" => window.focus_prev(),
                "f10" if shift => menu(b, window, cx),
                "menu" => menu(b, window, cx),
                _ => return,
            }
            cx.stop_propagation();
        },
    ))
}

/// The folder or group name, or its inline name field while it is being renamed; a click
/// anywhere else in the window saves the name.
fn name(b: &Browser, target: RenameTarget, name: &str, cx: &mut Context<Browser>) -> AnyElement {
    match b.rename_input(target) {
        Some(input) => div()
            .flex_1()
            .min_w_0()
            .px_1()
            .rounded(px(Theme::radius_row()))
            .bg(Theme::raised())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down_out(cx.listener(|b, _, window, cx| b.end_rename(true, window, cx)))
            .child(input)
            .into_any_element(),
        None => div().one_line(SharedString::from(bounded_title(name))).into_any_element(),
    }
}

/// The chevron's turn at animation progress `t`, which the bounce carries past 0 and 1. Radians,
/// not a percentage, which asserts on values outside 0 to 1 and once crashed Tarn at start.
fn chevron_turn(open: bool, t: f32) -> gpui::Radians {
    radians(std::f32::consts::FRAC_PI_2 * if open { t } else { 1. - t })
}

/// A chevron that turns between closed and open each time `open` changes, and turns back from
/// wherever it is when clicked again midway.
fn chevron(id: Id, open: bool) -> AnyElement {
    let glyph = icon(Icon::ChevronRight, ICON_SMALL, Theme::muted());
    transition(("chevron", id as u64), open as u8 as f32, GROW, glyph, |g, t| g.with_transformation(Transformation::rotate(chevron_turn(true, t))))
        .into_any_element()
}

fn tiles(b: &Browser, cx: &mut Context<Browser>) -> impl IntoElement {
    let tiles: Vec<&Tab> = b.model.tabs.iter().filter(|t| t.kind == TabKind::Tile).collect();
    let reduce = ui::motion::reduced();
    let shape = TileShape::new(b.pref(Pref::SmallTiles), b.pref(Pref::WideTiles));
    let dim = b.pref(Pref::DimSleeping);
    let (columns, side) = tile_grid(b.sidebar_width, tiles.len(), shape);
    let flat = Theme::floats();
    let (height, glyph) = if flat && shape == TileShape::Square { (42., 20.) } else { (shape.height(side), shape.glyph()) };
    div()
        .id("tiles")
        .grid()
        .grid_cols(columns)
        .gap(px(if flat { 6. } else { TILE_SPACING }))
        .when(!tiles.is_empty(), |d| if flat { d.pb(px(10.)) } else { d.pb_1() })
        .min_h(px(if tiles.is_empty() && dragging_tabs(cx) { 46. } else { 6. }))
        .rounded(px(Theme::radius_tile()))
        .drag_over::<DraggedTab>(|s, _, _, _| s.bg(Theme::accent_soft()))
        .on_drop(cx.listener(tab_drop(TabKind::Tile, None, None, None)))
        .children(tiles.into_iter().map(|t| {
            let key = b.model.key(t);
            let active = b.model.active == Some(key);
            let title: SharedString = label(t).into();
            let radius = if flat || shape == TileShape::Compact { Theme::radius_row() } else { Theme::radius_tile() };
            let tile = keyboard_row(div().id(("tile", t.id as u64)), move |b, w, cx| b.tab_menu(key, w, cx), cx)
                .w_full()
                .h(px(height))
                .flex()
                .items_center()
                .justify_center()
                .relative()
                .rounded(px(radius))
                .map(|d| if flat { d.bg(Theme::flat(0.07)) } else { ui::glass::control(d, radius) })
                // The raised fill gives way to the lifted one as the tile opens; on Liquid Glass the
                // glass is the rest state and the lifted fill marks the open tile without its shadow.
                .when(!Theme::floats(), |d| {
                    d.child(transition(
                        "tile-rest",
                        (!active) as u8 as f32,
                        SLIDE_TO,
                        div().absolute().inset_0().rounded(px(radius)).bg(Theme::well()).border_t_1().border_color(Theme::well_edge()),
                        |d, t| d.opacity(t),
                    ))
                })
                .child(transition(
                    "tile-lift",
                    active as u8 as f32,
                    SLIDE_TO,
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(px(radius))
                        .bg(Theme::lifted())
                        .when(!Theme::floats(), |d| d.raised(radius).shadow(Theme::lifted_shadow())),
                    |d, t| d.opacity(t),
                ))
                .border_1()
                .border_color(match (active, b.in_split(key), b.splits.contains(key)) {
                    (false, true, _) => Theme::accent(),
                    (false, false, true) => Theme::faint(),
                    _ => gpui::rgba(0),
                })
                .when(!active, |d| d.child(hover_fill(radius)))
                .cursor_pointer()
                .child(match (b.loading(key), b.still()) {
                    (true, false) => spinner(18., Theme::space_label()).into_any_element(),
                    _ => tab_icon(b, &t.url, glyph, b.sleeping(key) && dim),
                })
                .children(waiting_badge(b, key).map(|badge| badge.absolute().top(px(4.)).right(px(4.))))
                .on_click(cx.listener(move |b, _, window, cx| b.switch_to(key, window, cx)))
                .on_hover(cx.listener(move |b, hovered: &bool, window, cx| b.hover_tab(key, *hovered, window, cx)))
                .on_mouse_down(MouseButton::Left, cx.listener(|b, _, _, cx| b.hide_hover_card(cx)))
                .on_mouse_down(MouseButton::Right, cx.listener(move |b, _, w, cx| b.tab_menu(key, w, cx)))
                .on_drag(DraggedTab { key, title }, |d, _, _, cx| cx.new(|_| d.clone()))
                .drag_over::<DraggedTab>(|s, _, _, _| s.border_color(Theme::accent()))
                .on_drop(cx.listener(tab_drop(TabKind::Tile, None, None, Some((key, false)))));
            animate_linear(tile, ("tile-in", t.id as u64), TAB_IN, reduce, |el, p| {
                el.opacity(spring(p)).relative().top(px(ui::motion::TILE_RISE * (1. - bounce(p))))
            })
        }))
}

fn tab_row(b: &Browser, t: &Tab, indent: f32, cx: &mut Context<Browser>) -> AnyElement {
    if ui::motion::reduced() {
        return tab_row_in_place(b, t, indent, cx);
    }
    let key = b.model.key(t);
    ui::motion::reflow(b.motion.reflow.clone(), reflow_key(key.private, t.id, false), true, tab_row_in_place(b, t, indent, cx)).into_any_element()
}

/// A tab row or group card's key in `Motion::reflow`.
fn reflow_key(private: bool, id: Id, group: bool) -> u64 {
    (id as u64) << 2 | u64::from(private) << 1 | u64::from(group)
}

fn tab_row_in_place(b: &Browser, t: &Tab, indent: f32, cx: &mut Context<Browser>) -> AnyElement {
    let key = b.model.key(t);
    let active = b.model.active == Some(key);
    let title: SharedString = label(t).into();
    let closable = t.kind != TabKind::Tile;
    let open_close = active && !Theme::floats();
    let loading = b.loading(key);
    let asleep = b.sleeping(key);
    let dim = b.pref(Pref::DimSleeping);
    let drift = b.return_url(key).and_then(|u| u.host_str().map(str::to_owned));
    let drifted = drift.is_some();
    let renaming = b.rename_input(RenameTarget::Tab(t.id)).is_some();
    let entering = b.motion.entering.iter().any(|(id, _)| *id == t.id);
    // The row's fade in sets its opacity too, so the drag's dimming is applied through it.
    let lit = if b.tab_drag == Some(key) { 0.45 } else { 1. };
    let engine = b.tab_web_engine(key);
    let burner = b.model.burner_shown();
    let edge = |color| div().absolute().left_0().top(px(9.)).bottom(px(9.)).w(px(3.)).rounded_full().bg(color);
    // Registered before `keyboard_row`'s handler, which stops the key once it moved the focus.
    let moves_focus = cx.listener(move |b, e: &KeyDownEvent, _, cx| {
        if matches!(e.keystroke.key.as_str(), "up" | "down" | "tab") && b.motion.keyboard != Some(key) {
            b.motion.keyboard = Some(key);
            cx.notify();
        }
    });
    let row = keyboard_row(div().id(("tab", t.id as u64)).on_key_down(moves_focus), move |b, w, cx| b.tab_menu(key, w, cx), cx)
        .group("tab")
        .relative()
        .h(px(Theme::tab_row()))
        .flex_none()
        .overflow_hidden()
        .pl(px(10. + indent))
        .pr_0p5()
        .flex()
        .items_center()
        .gap_2p5()
        .rounded(px(Theme::radius_row()))
        .child(ui::glide::spot(active, Theme::radius_row()).opacity(lit))
        // The other tabs of a split carry the edge too: in the accent for the split on screen.
        .when(!active && b.splits.contains(key) && !Theme::floats(), |d| d.child(edge(if b.in_split(key) { Theme::accent() } else { Theme::faint() })))
        .opacity(lit)
        .when(closable && b.motion.rested.is_some() && b.motion.hovered.is_none(), |d| {
            let this = cx.entity().downgrade();
            d.child(
                canvas(
                    |_, _, _| {},
                    move |row, _, window, cx| {
                        let at = window.mouse_position();
                        window.defer(cx, move |_, cx| {
                            this.update(cx, |b, cx| {
                                if b.motion.settle(key, row, at, Instant::now()) {
                                    cx.notify();
                                }
                            })
                            .ok();
                        });
                    },
                )
                .absolute()
                .inset_0(),
            )
        })
        .cursor_pointer()
        .child({
            let glyph = div().flex_none().size(px(tab_glyph())).flex().items_center().justify_center().child(match (loading, b.still()) {
                (true, false) => spinner(tab_glyph() - 2., Theme::space_label()).into_any_element(),
                (true, true) => div().opacity(0.5).child(tab_icon(b, &t.url, tab_glyph(), asleep && dim)).into_any_element(),
                _ => tab_icon(b, &t.url, tab_glyph(), asleep && dim),
            });
            let flipped = b.motion.load_flips.iter().any(|(k, _)| *k == key);
            animate_linear(glyph, ("tab-icon", t.id as u64 * 2 + u64::from(loading)), TAB_IN, !flipped, |el, p| {
                el.relative().top(px(4. * (1. - bounce(p)))).opacity(spring(p))
            })
        })
        .when(burner, |d| {
            d.child(
                div()
                    .id(("burner", t.id as u64))
                    .flex_none()
                    .child(icon(Icon::Flame, 14., Theme::warning()))
                    .tooltip(tooltip("Burner tab: nothing is kept after it closes", None)),
            )
        })
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .text_color(if asleep && !active { Theme::asleep() } else { Theme::text() })
                .when(active, |d| d.font_weight(active_weight()))
                .child(name(b, RenameTarget::Tab(t.id), &title, cx)),
        )
        .when(engine != b.core.default_web_engine.get() && !renaming, |d| {
            d.child(div().flex_none().text_size(px(TEXT_SMALL)).text_color(Theme::faint()).child(crate::tabs::web_engine_name(engine)))
        })
        .children(waiting_badge(b, key).filter(|_| !renaming).map(|badge| badge.w(px(CLOSE_WIDTH)).flex().justify_center()))
        .when(b.pref(Pref::UnreadDots) && b.model.unread(key) && !renaming, |d| {
            d.child(
                div()
                    .id(("unread", t.id as u64))
                    .flex_none()
                    .size(px(6.))
                    .rounded_full()
                    .bg(Theme::muted())
                    .tooltip(tooltip("Changed since you last looked", None)),
            )
        })
        .when(b.heavy(key) && !renaming, |d| {
            d.child(
                div()
                    .id(("heavy", t.id as u64))
                    .flex_none()
                    .size(px(6.))
                    .rounded_full()
                    .bg(Theme::warning())
                    .tooltip(tooltip("Awake in the background and using memory. Sleep Tab frees it.", None)),
            )
        })
        .children(
            state_glyph(
                t,
                asleep && dim,
                open_close && closable || renaming || closable && b.motion.grown(key) > 0.,
                if asleep { None } else { b.sound(key) },
                !b.pref(Pref::SidebarCards),
            )
            .map(|glyph| {
                let shown = div().flex_none().w(px(CLOSE_WIDTH)).flex().justify_center().child(glyph);
                let shown = if closable { shown.group_hover("tab", |s| s.opacity(0.)) } else { shown };
                animate(shown, ("state", t.id as u64), SLIDE, ui::motion::reduced(), |el, p| el.opacity(p))
            }),
        )
        .when(closable, |d| {
            let hovered = b.motion.hovered.filter(|(k, ..)| *k == key).map(|(_, at, from)| (at, from));
            let leaving = b.motion.unhovered.filter(|(k, at, _)| *k == key && at.elapsed() < FADE).map(|(_, _, reached)| reached);
            // The row's gap goes with the button, so a hidden button leaves the title the whole row.
            let shown = |el: Stateful<Div>, p: f32| el.w(px(CLOSE_WIDTH * p)).ml(px(-CLOSE_GAP * (1. - p))).opacity(p);
            // The row itself is the keyboard stop; ⌘W closes it from there.
            let button = shown(
                icon_button(("close", t.id as u64), if drifted { Icon::Minus } else { Icon::Close }, true).overflow_hidden(),
                if hovered.is_some() || open_close { 1. } else { 0. },
            )
            .tab_stop(false)
            .map(|d| match &drift {
                Some(host) => d.tooltip(tooltip(format!("Return to {}", bounded_title(host)), None)),
                None => d.tooltip(crate::shortcuts::tip("Close Tab", &crate::CloseTab)),
            })
            .on_click(cx.listener(move |b, _, window, cx| {
                cx.stop_propagation();
                if drifted {
                    b.return_to_pinned(key, window, cx);
                } else {
                    b.close_tab(key, window, cx);
                }
            }));
            let reduce = ui::motion::reduced();
            d.child(match (hovered, leaving) {
                _ if open_close => button.into_any_element(),
                (Some((at, from)), _) if at.elapsed() < FADE => {
                    animate(button, ("close-in", t.id as u64), FADE, reduce, move |el, p| shown(el, from + (1. - from) * p))
                }
                // A row under the pointer shows its button even when no hover event has said so yet.
                (None, Some(reached)) => animate(
                    button.group_hover("tab", |s| s.w(px(CLOSE_WIDTH)).ml(px(0.)).opacity(1.)),
                    ("close-out", t.id as u64),
                    FADE,
                    reduce,
                    move |el, p| shown(el, reached * (1. - p)),
                ),
                _ => button.group_hover("tab", |s| s.w(px(CLOSE_WIDTH)).ml(px(0.)).opacity(1.)).into_any_element(),
            })
        })
        .on_click(cx.listener(move |b, event: &ClickEvent, window, cx| {
            b.switch_to(key, window, cx);
            if event.click_count() == 2 {
                b.begin_rename(RenameTarget::Tab(key.id), window, cx);
            }
        }))
        .on_hover(cx.listener(move |b, hovered: &bool, window, cx| b.hover_tab(key, *hovered, window, cx)))
        .on_mouse_down(MouseButton::Left, cx.listener(|b, _, _, cx| b.hide_hover_card(cx)))
        .on_mouse_down(MouseButton::Right, cx.listener(move |b, _, w, cx| b.tab_menu(key, w, cx)))
        .on_drag(DraggedTab { key, title }, |d, _, _, cx| cx.new(|_| d.clone()))
        .map(|d| match b.split_drop.filter(|(k, ..)| *k == key) {
            None => d,
            // A line where the tab will land, above or below this row.
            Some((_, None, below)) => {
                let line = div().absolute().left(px(6.)).right(px(6.)).h(px(2.)).rounded_full().bg(Theme::accent());
                d.child(if below { line.bottom_0() } else { line.top_0() })
            }
            // Outlined and named, so a drop that splits reads apart from one that moves the tab.
            Some((_, Some(does), _)) => d
                .bg(Theme::accent_soft())
                .child(div().absolute().inset_0().rounded(px(Theme::radius_row())).border_1().border_color(Theme::accent()))
                .child(div().flex_none().pr_1p5().text_size(px(TEXT_SMALL)).text_color(Theme::accent_text()).child(does)),
        })
        .on_drag_move(cx.listener(move |b, e: &DragMoveEvent<DraggedTab>, _, cx| {
            let inside = e.bounds.contains(&e.event.position);
            let share = (e.event.position.y - e.bounds.origin.y) / e.bounds.size.height;
            let dragged = e.drag(cx).key;
            let does = b.splits.drop_label(key, dragged).filter(|_| browser_core::split::drops_into(share));
            let below = browser_core::tabs::drops_below(share);
            let target = if inside && dragged != key { Some((key, does, below)) } else { b.split_drop.filter(|(k, ..)| *k != key) };
            if b.split_drop != target {
                b.split_drop = target;
                cx.notify();
            }
        }))
        .on_drop(cx.listener({
            let (kind, folder, group) = (t.kind, t.folder_id, t.group_id);
            move |b, dragged: &DraggedTab, window, cx| match b.split_drop.take().filter(|(k, ..)| *k == key) {
                Some((_, Some(_), _)) => b.drop_on_pane(key, dragged.key, window, cx),
                over => tab_drop(kind, folder, group, Some((key, over.is_some_and(|(.., below)| below))))(b, dragged, window, cx),
            }
        }));
    if !entering {
        return animate(row, ("tab-in", t.id as u64), FADE, ui::motion::reduced(), move |el, p| el.opacity(p * lit));
    }
    animate_linear(row, ("tab-in", t.id as u64), TAB_IN, ui::motion::reduced(), move |el, p| {
        let (open, sweep) = (spring(phase(p, 0., 0.6)), phase(p, 0.15, 1.));
        el.h(px(Theme::tab_row() * open)).opacity(spring(sweep) * lit).left(px(-SWEEP * (1. - bounce(sweep))))
    })
}

fn state_glyph(t: &Tab, asleep: bool, busy: bool, sound: Option<bool>, pin: bool) -> Option<impl IntoElement> {
    let glyph = match (asleep, sound, t.kind) {
        _ if busy => return None,
        (true, ..) => Icon::Moon,
        (false, Some(true), _) => Icon::VolumeX,
        (false, Some(false), _) => Icon::Volume,
        (false, None, TabKind::Pinned) if pin => Icon::Pin,
        _ => return None,
    };
    Some(icon(glyph, 13., Theme::faint()))
}

impl Browser {
    /// The closed loose tabs of this space still folding out of the list.
    pub(crate) fn strip_leaving(&self) -> Vec<&Tab> {
        let space = self.model.current_space().map(|s| s.space.id);
        self.motion.leaving.iter().filter(|(private, _, t)| *private == self.model.private() && Some(t.space_id) == space).map(|(.., t)| t).collect()
    }
}

/// A closed tab's row collapsing out of the list.
fn leaving_row(b: &Browser, t: &Tab) -> AnyElement {
    let row = div()
        .h(px(Theme::tab_row()))
        .flex_none()
        .overflow_hidden()
        .pl(px(10.))
        .flex()
        .items_center()
        .gap_2p5()
        .text_color(Theme::muted())
        .child(site_icon(b, &t.url, 16.))
        .child(div().flex_1().one_line(SharedString::from(label(t))));
    animate_linear(row, ("tab-out", t.id as u64), TAB_OUT, false, |el, p| {
        let (gone, close) = (spring(phase(p, 0., 0.6)), spring(phase(p, 0.35, 1.)));
        el.relative().left(px(-SWEEP * 1.5 * gone)).opacity(1. - gone).h(px(Theme::tab_row() * (1. - close)))
    })
}

/// The unpinned tabs of a group (or of none), with closing tabs kept in their old place.
fn rows(b: &Browser, group: Option<Id>, show: impl Fn(&Tab) -> bool, near: Option<&dyn Fn(f32) -> Range<f32>>, cx: &mut Context<Browser>) -> Vec<AnyElement> {
    let space = b.model.current_space().map(|s| s.space.id);
    let mut tabs: Vec<(&Tab, bool)> = b
        .model
        .tabs
        .iter()
        .filter(|t| t.kind == TabKind::Ephemeral && t.group_id == group && show(t))
        .map(|t| (t, false))
        .chain(
            b.motion
                .leaving
                .iter()
                .filter(|(private, _, t)| *private == b.model.private() && Some(t.space_id) == space && t.group_id == group)
                .map(|(.., t)| (t, true)),
        )
        .collect();
    tabs.sort_by_key(|(t, _)| t.position);
    tab_rows(b, &tabs, 0., near, cx)
}

const SPLIT_CHIP_GAP: f32 = 4.;

/// One row per tab, a split's panes side by side at the place of the first of them. With
/// `near`, which gives the part of the rows worth building from their whole height, the rows
/// outside it are left out for spacers of their height, except the first and last, the active,
/// animating, renamed and dragged ones and the keyboard's, so focus and drops still reach them.
fn tab_rows(b: &Browser, tabs: &[(&Tab, bool)], indent: f32, near: Option<&dyn Fn(f32) -> Range<f32>>, cx: &mut Context<Browser>) -> Vec<AnyElement> {
    let keys: Vec<TabKey> = tabs.iter().filter(|(_, leaving)| !leaving).map(|(t, _)| b.model.key(t)).collect();
    let entries: Vec<(&Tab, Option<Vec<TabKey>>)> =
        tabs.iter().filter_map(|&(t, leaving)| if leaving { Some((t, None)) } else { Some((t, Some(b.splits.entry(b.model.key(t), &keys)?))) }).collect();
    let gap = Theme::row_gap();
    let heights = vec![Theme::tab_row(); entries.len()];
    let whole = heights.iter().map(|h| h + gap).sum::<f32>() - gap;
    let near = near.map_or(f32::NEG_INFINITY..f32::INFINITY, |near| near(whole));
    let focused = b.motion.keyboard.and_then(|k| entries.iter().position(|(_, panes)| panes.as_ref().is_some_and(|p| p.contains(&k))));
    let keep = |ix: usize| {
        let held = entries[ix].1.as_ref().is_none_or(|panes| {
            panes
                .iter()
                .any(|&k| b.model.active == Some(k) || b.tab_drag == Some(k) || b.motion.animating(k) || b.rename_input(RenameTarget::Tab(k.id)).is_some())
        });
        browser_core::sidebar::kept(ix, entries.len(), focused, held)
    };
    browser_core::sidebar::spans(&heights, gap, near, keep)
        .into_iter()
        .map(|span| match span {
            browser_core::sidebar::Span::Gap(height) => div().h(px(height)).flex_none().into_any_element(),
            browser_core::sidebar::Span::Row(ix) => match &entries[ix] {
                (t, None) => leaving_row(b, t),
                (t, Some(panes)) if panes.len() == 1 => tab_row(b, t, indent, cx),
                (_, Some(panes)) => div()
                    .flex()
                    .map(|d| match Theme::floats() {
                        true => d.rounded(px(Theme::radius_row())).bg(Theme::flat(0.07)),
                        false => d.gap(px(SPLIT_CHIP_GAP)),
                    })
                    .children(panes.iter().filter_map(|k| b.model.tab(*k)).map(|t| div().flex_1().min_w_0().child(tab_row(b, t, indent, cx))))
                    .into_any_element(),
            },
        })
        .collect()
}

fn pinned(b: &Browser, cx: &mut Context<Browser>) -> impl IntoElement {
    let mut col = div()
        .id("pinned")
        .flex()
        .flex_col()
        .gap(px(Theme::row_gap()))
        .mt_1()
        .min_h(px(if dragging_tabs(cx) { 12. } else { 0. }))
        .rounded(px(Theme::radius_row()))
        .drag_over::<DraggedTab>(|s, _, _, _| s.bg(Theme::accent_soft()))
        .on_drop(cx.listener(tab_drop(TabKind::Pinned, None, None, None)))
        .when(!b.model.tabs.iter().any(|t| t.kind == TabKind::Pinned) && b.model.folders.is_empty() && dragging_tabs(cx), |d| {
            d.child(
                div()
                    .h(px(Theme::tab_row()))
                    .px_2p5()
                    .flex()
                    .items_center()
                    .rounded(px(Theme::radius_row()))
                    .relative()
                    .sunken(Theme::radius_row())
                    .text_size(px(TEXT_SMALL))
                    .text_color(Theme::faint())
                    .child("Drag tabs here to pin them"),
            )
        });
    let loose: Vec<(&Tab, bool)> = b.model.tabs.iter().filter(|t| t.kind == TabKind::Pinned && t.folder_id.is_none()).map(|t| (t, false)).collect();
    col = col.children(tab_rows(b, &loose, 0., None, cx));
    let folders: Vec<AnyElement> = b.model.folders.iter().filter(|f| f.parent_id.is_none()).map(|f| folder(b, f, 0, cx)).collect();
    col.drag_over::<DraggedFolder>(|s, _, _, _| s.bg(Theme::accent_soft()))
        .on_drop(cx.listener(|b, dragged: &DraggedFolder, _, cx| b.move_folder(dragged.id, None, cx)))
        .children(folders)
}

/// A folder row with its tabs and subfolders, each level indented one step further.
fn folder(b: &Browser, f: &Folder, depth: usize, cx: &mut Context<Browser>) -> AnyElement {
    let id = f.id;
    let chrome = b.pref(Pref::SidebarCards);
    // In a card the top folder's tabs sit flush, so each subfolder steps in one level less.
    let indent = 16. * if chrome { depth.saturating_sub(1) } else { depth } as f32;
    let open = b.model.expanded.contains(&id);
    let renaming = b.rename_input(RenameTarget::Folder(id)).is_some();
    let tree = (!open).then(|| folder_tree(&b.model.folders, id));
    // Inside a card, rows line up with a group card's.
    let inner = if chrome && depth == 0 { 0. } else { indent + 16. };
    let (plain, tint) = match (chrome, open) {
        (true, true) => (Icon::FolderOpen, Theme::muted()),
        (true, false) => (Icon::Folder, Theme::muted()),
        (false, _) => (Icon::Folder, Theme::space_label()),
    };
    let glyph = chosen_icon(&f.icon, ICON, tint).unwrap_or_else(|| icon(plain, ICON, tint).into_any_element());
    let header = keyboard_row(div().id(("folder", id as u64)), move |b, w, cx| b.folder_menu(id, w, cx), cx)
        .h(px(Theme::tab_row()))
        .pl(px(10. + indent))
        .pr_2p5()
        .flex()
        .flex_none()
        .items_center()
        .gap_2p5()
        .rounded(px(Theme::radius_row()))
        .cursor_pointer()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(Theme::text())
        .relative()
        .child(hover_fill(Theme::radius_row()))
        .drag_over::<DraggedTab>(|s, _, _, _| s.bg(Theme::accent_soft()))
        .on_drop(cx.listener(tab_drop(TabKind::Pinned, Some(id), None, None)))
        .drag_over::<DraggedFolder>(|s, _, _, _| s.bg(Theme::accent_soft()))
        .on_drop(cx.listener(move |b, dragged: &DraggedFolder, _, cx| b.move_folder(dragged.id, Some(id), cx)))
        .on_drag(DraggedFolder { id, name: bounded_title(&f.name).into() }, |d, _, _, cx| cx.new(|_| d.clone()))
        .on_click(cx.listener(move |b, event: &ClickEvent, window, cx| match event.click_count() {
            // Synthetic clicks from assistive tools report a count of 0.
            0 | 1 => b.toggle_folder(id, cx),
            2 => b.begin_rename(RenameTarget::Folder(id), window, cx),
            _ => {}
        }))
        .on_mouse_down(MouseButton::Right, cx.listener(move |b, _, w, cx| b.folder_menu(id, w, cx)))
        .when(chrome && depth == 0, |d| d.h(px(Theme::tab_row() - 2.)).pl_1p5().pr_1p5().gap_2().font_weight(FontWeight::MEDIUM))
        .child(div().flex_none().size(px(if chrome && depth == 0 { 18. } else { 16. })).flex().items_center().justify_center().child(glyph))
        .child(name(b, RenameTarget::Folder(id), &f.name, cx))
        .when(!renaming, |d| d.child(chevron(id, open)))
        .when_some(tree.as_ref().filter(|_| chrome && !renaming), |d, tree| {
            d.child(div().flex_1()).child(summary_row(b, browser_core::sidebar::folder_summary(&b.model, tree)))
        });
    let col = div()
        .flex()
        .flex_col()
        .gap(px(Theme::row_gap()))
        .child(header)
        .children(icon_picker(b, RenameTarget::Folder(id), &f.icon, cx))
        .children(live_source_field(b, id, cx));
    let card = |col: Div| {
        if depth > 0 {
            col
        } else if chrome {
            col.my_0p5().p(px(INNER_PAD)).rounded(px(Theme::radius_tile())).bg(Theme::group())
        } else {
            col.my_1().p(px(INNER_PAD)).rounded(px(Theme::radius_tile())).bg(Theme::group())
        }
    };
    if let Some(tree) = tree {
        // A closed folder still shows its active tab, so the selection never disappears.
        let active = b.model.tabs.iter().filter(|t| t.folder_id.is_some_and(|f| tree.contains(&f)) && b.model.active == Some(b.model.key(t)));
        let col = col.children(active.map(|t| tab_row(b, t, inner, cx)).collect::<Vec<_>>());
        return if chrome { card(col) } else { col }.into_any_element();
    }
    let tabs: Vec<(&Tab, bool)> = b.model.tabs.iter().filter(|t| t.kind == TabKind::Pinned && t.folder_id == Some(id)).map(|t| (t, false)).collect();
    let tabs = tab_rows(b, &tabs, inner, None, cx);
    let subfolders: Vec<AnyElement> = b.model.folders.iter().filter(|c| c.parent_id == Some(id)).map(|c| folder(b, c, depth + 1, cx)).collect();
    let empty = tabs.is_empty() && subfolders.is_empty();
    let col = col.children(tabs).children(subfolders).when(chrome && empty, |d| {
        d.child(
            div()
                .id(("folder-empty", id as u64))
                .h(px(Theme::tab_row()))
                .pl(px(10. + inner))
                .flex()
                .items_center()
                .rounded(px(Theme::radius_row()))
                .text_size(px(TEXT_SMALL))
                .text_color(Theme::faint())
                .drag_over::<DraggedTab>(|s, _, _, _| s.bg(Theme::accent_soft()))
                .on_drop(cx.listener(tab_drop(TabKind::Pinned, Some(id), None, None)))
                .child("Drag tabs here"),
        )
    });
    card(col).into_any_element()
}

/// Where `scroll`'s list and its last section were laid out.
fn laid_out(scroll: &ScrollHandle) -> (Bounds<Pixels>, Option<Bounds<Pixels>>) {
    (scroll.bounds(), scroll.children_count().checked_sub(1).and_then(|ix| scroll.bounds_for_item(ix)))
}

/// The last section of `scroll`'s list. Its loose rows are built only near the part of the list on
/// screen, placed from where the list and section were in the last layout; before one, the rows
/// near the list's top are built. A layout that moved them renders again, so no blank shows.
fn ephemeral(b: &Browser, scroll: &ScrollHandle, cx: &mut Context<Browser>) -> impl IntoElement {
    let pad = Theme::tab_row() * 2.;
    let seen = laid_out(scroll);
    let (list, section) = seen;
    let top = f32::from(-scroll.offset().y);
    let height = f32::from(list.size.height);
    let near = move |rows: f32| match section {
        Some(section) => browser_core::sidebar::near(top - (f32::from(section.bottom() - list.top()) - pad - rows), height),
        None => browser_core::sidebar::near(0., 0.),
    };
    div()
        .id("ephemeral")
        .flex()
        .flex_col()
        .gap(px(Theme::row_gap()))
        .min_h(px(120.))
        .pb(px(pad))
        .rounded(px(Theme::radius_row()))
        .drag_over::<DraggedTab>(|s, _, _, _| s.bg(Theme::accent_soft()))
        .on_drop(cx.listener(tab_drop(TabKind::Ephemeral, None, None, None)))
        .child(ui::motion::hover_text(
            "new-tab",
            div()
                .id("new-tab")
                .h(px(Theme::tab_row()))
                .pl(px(10.))
                .pr_0p5()
                .flex()
                .flex_none()
                .items_center()
                .gap_2p5()
                .rounded(px(Theme::radius_row()))
                .cursor_pointer()
                .relative()
                .when(Theme::floats() && b.model.active.is_none(), |d| d.child(crate::tab_strip::pill().absolute().inset_0()))
                .child(hover_fill(Theme::radius_row()))
                .child(div().size(px(tab_glyph())).flex().flex_none().items_center().justify_center().child(icon(Icon::Plus, tab_glyph() - 2., Theme::muted())))
                .child(div().flex_1().child("New tab"))
                .on_click(cx.listener(|b, _, window, cx| b.new_tab_page(window, cx))),
            Theme::muted(),
            Theme::text(),
        ))
        .children(rows(b, None, |_| true, Some(&near), cx))
        .children(
            b.model.groups.iter().enumerate().filter(|(_, g)| Some(g.id) != b.model.top_group()).map(|(ix, g)| group_card(b, ix, g, cx)).collect::<Vec<_>>(),
        )
        .child({
            let (this, scroll) = (cx.entity().downgrade(), scroll.clone());
            canvas(
                move |_, window, cx| {
                    if laid_out(&scroll) != seen {
                        window.defer(cx, move |_, cx| drop(this.update(cx, |_, cx| cx.notify())));
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
        })
}

/// A group's or folder's chosen icon, drawn `size` and `color` when it is a symbol; `None` for none.
fn chosen_icon(stored: &str, size: f32, color: Rgba) -> Option<AnyElement> {
    Some(match browser_core::icon::parse(stored)? {
        browser_core::icon::Icon::Symbol(name) => icon(Icon::named(name)?, size, color).into_any_element(),
        browser_core::icon::Icon::Emoji(emoji) => {
            div().text_size(px(size)).line_height(px(size + 2.)).child(SharedString::from(emoji.to_owned())).into_any_element()
        }
    })
}

/// The address field Make Live Folder… shows under the folder; Enter makes it live, Esc or a click elsewhere leaves it.
fn live_source_field(b: &Browser, id: Id, cx: &mut Context<Browser>) -> Option<AnyElement> {
    let input = b.rename_input(RenameTarget::LiveSource(id))?;
    let field = field(true)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_down_out(cx.listener(|b, _, window, cx| b.end_rename(false, window, cx)))
        .child(input);
    Some(field.into_any_element())
}

/// The icon picker under a group's or folder's row while "Change Icon…" is open.
fn icon_picker(b: &Browser, target: RenameTarget, current: &str, cx: &mut Context<Browser>) -> Option<AnyElement> {
    let input = b.icon_input(target)?;
    let focus = gpui::Focusable::focus_handle(input.read(cx), cx);
    let symbols = browser_core::icon::SYMBOLS.iter().filter_map(|name| {
        let button =
            icon_button(*name, Icon::named(name)?, true).when(*name == current, |d| d.bg(Theme::selected())).on_click(cx.listener(move |b, _, window, cx| {
                b.set_icon(target, name, cx);
                b.end_rename(false, window, cx);
            }));
        Some(button)
    });
    let row = div()
        .flex()
        .items_center()
        .gap_1()
        .child(field(true).flex_1().min_w_0().child(input))
        .when(cfg!(target_os = "macos"), |d| {
            d.child(icon_button("emoji-palette", Icon::Keyboard, true).tooltip(tooltip("Emoji & Symbols", None)).on_click(move |_, window, _| {
                window.focus(&focus);
                window.show_character_palette();
            }))
        })
        .when(!current.is_empty(), |d| {
            d.child(button("remove-icon", "Remove", false).on_click(cx.listener(move |b, _, window, cx| {
                b.set_icon(target, "", cx);
                b.end_rename(false, window, cx);
            })))
        });
    let picker = div()
        .flex()
        .flex_col()
        .gap_1()
        .p_1()
        .rounded(px(Theme::radius_row()))
        .bg(Theme::raised())
        .on_mouse_down_out(cx.listener(|b, _, window, cx| b.end_rename(true, window, cx)))
        .child(div().flex().flex_wrap().children(symbols))
        .child(row);
    Some(picker.into_any_element())
}

fn avatar(color: Rgba, size: f32, mark: impl IntoElement) -> impl IntoElement {
    div()
        .size(px(size))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(color)
        .text_size(px(if size > 20. { TEXT_SMALL } else { TEXT_TINY }))
        .font_weight(FontWeight::BOLD)
        .text_color(Theme::on_fill(color))
        .child(mark)
}

/// A closed folder's or group's first site icons and how many tabs it holds.
fn summary_row(b: &Browser, (urls, count): (Vec<String>, usize)) -> Div {
    div()
        .flex()
        .items_center()
        .gap_1()
        .children(urls.iter().map(|u| site_icon(b, u, 14.)))
        .when(count > 0, |d| d.child(div().pl_1().pr_1p5().text_size(px(TEXT_SMALL)).text_color(Theme::muted()).child(count.to_string())))
}

fn group_avatar(g: &Group, size: f32) -> impl IntoElement {
    let color = group_color(g);
    let initial = || SharedString::from(g.name.trim().chars().next().map(|c| c.to_uppercase().collect::<String>()).unwrap_or_default()).into_any_element();
    avatar(color, size, chosen_icon(&g.icon, ICON_SMALL, Theme::on_fill(color)).unwrap_or_else(initial))
}

/// Height of a group's inner card holding `rows` tabs, border included.
fn inner_height(rows: usize) -> f32 {
    if rows == 0 { 0. } else { rows as f32 * (Theme::tab_row() + Theme::row_gap()) - Theme::row_gap() + 2. * INNER_PAD + 2. }
}

fn group_card(b: &Browser, ix: usize, g: &Group, cx: &mut Context<Browser>) -> AnyElement {
    if ui::motion::reduced() {
        return group_card_in_place(b, ix, g, cx);
    }
    let private = b.model.current_space().is_some_and(|s| s.private);
    ui::motion::reflow(b.motion.reflow.clone(), reflow_key(private, g.id, true), false, group_card_in_place(b, ix, g, cx)).into_any_element()
}

fn group_card_in_place(b: &Browser, ix: usize, g: &Group, cx: &mut Context<Browser>) -> AnyElement {
    let id = g.id;
    let chrome = b.pref(Pref::SidebarCards);
    let name_text: SharedString = bounded_title(&g.name).into();
    let renaming = b.rename_input(RenameTarget::Group(id)).is_some();
    let header = keyboard_row(div().id(("group", id as u64)), move |b, w, cx| b.group_menu(id, w, cx), cx)
        .group("group-head")
        .h(px(Theme::tab_row() - 2.))
        .pl_1p5()
        .pr_0p5()
        .flex()
        .flex_none()
        .items_center()
        .gap_2()
        .rounded(px(Theme::radius_row()))
        .cursor_pointer()
        .font_weight(FontWeight::MEDIUM)
        .relative()
        .child(hover_fill(Theme::radius_row()))
        .on_mouse_down(MouseButton::Right, cx.listener(move |b, _, w, cx| b.group_menu(id, w, cx)))
        .on_click(cx.listener(move |b, event: &ClickEvent, window, cx| match event.click_count() {
            0 | 1 => b.toggle_group(id, cx),
            2 => b.begin_rename(RenameTarget::Group(id), window, cx),
            _ => {}
        }))
        .on_drag(DraggedGroup { id, name: name_text }, |d, _, _, cx| cx.new(|_| d.clone()))
        .map(|d| match chrome {
            true => d.child(
                div().size(px(18.)).flex_none().flex().items_center().justify_center().child(
                    chosen_icon(&g.icon, ICON, group_color(g))
                        .unwrap_or_else(|| icon(if g.collapsed { Icon::Folder } else { Icon::FolderOpen }, ICON, group_color(g)).into_any_element()),
                ),
            ),
            false => d.child(group_avatar(g, 18.)),
        })
        .child(name(b, RenameTarget::Group(id), &g.name, cx))
        .when(!renaming, |d| d.child(chevron(id, !g.collapsed)).child(div().flex_1()))
        .map(|d| match (chrome, g.collapsed) {
            _ if renaming => d,
            (true, true) => d.child(summary_row(b, browser_core::sidebar::group_summary(&b.model, id))),
            _ => d.child(
                icon_button(("close-group", id as u64), Icon::Close, true)
                    .map(|button| if chrome { ui::controls::shown_on_hover(button, "group-head") } else { button })
                    .tooltip(tooltip("Close Group and Its Tabs", None))
                    .on_click(cx.listener(move |b, _, window, cx| {
                        cx.stop_propagation();
                        b.close_group(id, window, cx);
                    })),
            ),
        });
    let is_active = |t: &Tab| b.model.active == Some(b.model.key(t));
    let keys: Vec<TabKey> = b.model.tabs.iter().filter(|t| t.kind == TabKind::Ephemeral && t.group_id == Some(id)).map(|t| b.model.key(t)).collect();
    let reduce = ui::motion::reduced();
    // Open, the rows come in one after another and the last settles after the card has grown.
    let settle = if g.collapsed || reduce { GROW } else { GROW.max(ui::motion::stagger_length(keys.len().saturating_sub(1))) };
    let since = b.motion.toggled_group.filter(|(gid, _)| *gid == id).map(|(_, at)| at.elapsed());
    let toggling = since.is_some_and(|elapsed| elapsed < settle);
    let all = keys.iter().filter(|k| b.splits.entry(**k, &keys).is_some()).count();
    let active = b.model.tabs.iter().filter(|t| t.group_id == Some(id) && is_active(t)).count();
    let tabs = rows(b, Some(id), |t| !g.collapsed || toggling || is_active(t), None, cx);
    let opening = since.filter(|_| toggling && !g.collapsed && !reduce);
    let tabs: Vec<AnyElement> = tabs
        .into_iter()
        .enumerate()
        .map(|(ix, row)| match opening {
            Some(elapsed) => {
                let (shown, below) = ui::motion::staggered(elapsed, ix);
                div().opacity(shown).relative().top(px(below)).child(row).into_any_element()
            }
            None => row,
        })
        .collect();
    let (from, to) = if g.collapsed { (inner_height(all), inner_height(active)) } else { (inner_height(active), inner_height(all)) };
    let inner = (!tabs.is_empty()).then(|| {
        let card = div()
            .flex()
            .flex_col()
            .gap(px(Theme::row_gap()))
            .p(px(INNER_PAD))
            // Clipped only while it opens or closes, so rows Tidy sorts in are seen arriving.
            .when(since.is_some_and(|elapsed| elapsed < GROW), |d| d.overflow_hidden())
            .relative()
            .rounded(px(Theme::radius_row() + INNER_PAD))
            .when(!chrome, |d| d.bg(Theme::raised()))
            .child(ui::glide::surface())
            .children(tabs);
        let key = (if g.collapsed { "group-shut" } else { "group-open" }, id as u64);
        let grown = GROW.as_secs_f32() / settle.as_secs_f32();
        animate_linear(card, key, settle, reduce, move |el, t| if toggling { el.h(px(from + (to - from) * spring((t / grown).min(1.)))) } else { el })
    });
    let tint = Rgba { a: 0.2, ..group_color(g) };
    let card = div()
        .id(("group-card", id as u64))
        .flex()
        .flex_col()
        .gap(px(Theme::row_gap()))
        .my_0p5()
        .p(px(INNER_PAD))
        .rounded(px(Theme::radius_tile()))
        .border_1()
        .border_color(gpui::transparent_black())
        .drag_over::<DraggedTab>(|s, _, _, _| s.border_color(Theme::accent()))
        .on_drop(cx.listener(tab_drop(TabKind::Ephemeral, None, Some(id), None)))
        .drag_over::<DraggedGroup>(|s, _, _, _| s.border_color(Theme::accent()))
        .on_drop(cx.listener(move |b, dragged: &DraggedGroup, _, cx| b.move_group(dragged.id, ix, cx)))
        .child(header)
        .children(icon_picker(b, RenameTarget::Group(id), &g.icon, cx))
        .children(inner);
    // A closing group takes on its colour as it folds, and lets it go as it opens.
    transition(("group-tint", id as u64), (chrome && g.collapsed) as u8 as f32, GROW, card, move |el, t| {
        let fill = ui::motion::mix(Theme::group(), tint, t);
        ui::glass::tinted(el.bg(fill), Theme::radius_tile(), fill)
    })
    .into_any_element()
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::{Motion, SIDEBAR_WIDTH, TAB_IN, TAB_OUT, TileShape, inner_height, mix, tile_grid};
    use crate::browser::TabKey;
    use gpui::{Bounds, Rgba, point, px, size};
    use std::time::{Duration, Instant};
    use ui::theme::Theme;

    #[test]
    fn rows_moved_under_a_resting_pointer_show_their_button_there_only() {
        let (a, b) = (TabKey { private: false, id: 1 }, TabKey { private: false, id: 2 });
        let long_ago = Instant::now() - Duration::from_secs(1);
        let mut motion = Motion { hovered: Some((a, long_ago, 0.)), pointer: Some(point(px(50.), px(100.))), ..Default::default() };
        assert_eq!(motion.grown(a), 1.);
        motion.forget_pointer();
        assert!(motion.hovered.is_none());
        assert_eq!(motion.unhovered.map(|(k, _, reached)| (k, reached)), Some((a, 1.)));
        assert_eq!(motion.grown(b), 0.);
        assert!(motion.near_rest(point(px(52.), px(101.))));
        assert!(!motion.near_rest(point(px(50.), px(100. + Theme::tab_row()))));

        let row = |top: f32| Bounds::new(point(px(0.), px(top)), size(px(240.), px(Theme::tab_row())));
        let now = Instant::now();
        assert!(!motion.settle(a, row(100. + Theme::tab_row()), point(px(52.), px(101.)), now), "a row away from the pointer stays plain");
        assert!(motion.settle(b, row(90.), point(px(52.), px(101.)), now), "the row that slid under the pointer is hovered");
        assert_eq!(motion.grown(b), 1., "its button shows at once");
        assert!(!motion.settle(a, row(90.), point(px(52.), px(101.)), now), "only one row takes the hover");
    }

    #[test]
    fn a_missing_tint_fades_the_wash_not_the_hue() {
        let red = Rgba { r: 1., g: 0., b: 0., a: 1. };
        let blue = Rgba { r: 0., g: 0., b: 1., a: 1. };
        assert_eq!(mix(None, None, 0.5), None);
        assert_eq!(mix(Some(red), None, 0.25), Some(Rgba { a: 0.75, ..red }));
        assert_eq!(mix(None, Some(red), 0.25), Some(Rgba { a: 0.25, ..red }));
        assert_eq!(mix(Some(red), Some(blue), 0.5), Some(Rgba { r: 0.5, g: 0., b: 0.5, a: 1. }));
    }

    #[test]
    fn motion_notes_loading_flips_unless_reduced() {
        let (a, b) = (TabKey { private: false, id: 1 }, TabKey { private: false, id: 2 });
        let now = Instant::now();
        let mut motion = Motion::default();
        motion.note(HashSet::from([a]), false, now);
        assert_eq!(motion.load_flips, vec![(a, now)]);
        motion.note(HashSet::new(), false, now);
        motion.note(HashSet::new(), false, now);
        assert_eq!(motion.load_flips, vec![(a, now), (a, now)]);
        let mut reduced = Motion { load_flips: motion.load_flips.clone(), ..Default::default() };
        reduced.note(HashSet::new(), true, now);
        assert!(reduced.load_flips.is_empty(), "turning on Reduce Motion drops transitions in flight");
        motion.note(HashSet::new(), false, now + TAB_IN.max(TAB_OUT));
        assert!(motion.load_flips.is_empty(), "old entries expire");
        motion.note(HashSet::from([b]), true, now + TAB_IN * 2);
        assert!(motion.load_flips.is_empty(), "reduce records nothing");
    }

    #[test]
    fn tiles_are_four_squares_a_row_at_the_default_width() {
        assert_eq!(tile_grid(SIDEBAR_WIDTH, 9, TileShape::Square), (4, 55.));
        assert_eq!(tile_grid(420., 9, TileShape::Square).0, 7, "a wider sidebar fits more in a row");
        assert_eq!(tile_grid(SIDEBAR_WIDTH, 9, TileShape::Compact).0, 6, "the compact row fits more");
        assert_eq!(tile_grid(SIDEBAR_WIDTH, 2, TileShape::Square), (2, 55.), "two tiles share the row and keep their height");
    }

    #[test]
    fn a_chevron_bouncing_past_either_end_still_turns() {
        assert!(super::chevron_turn(false, 1.12).0 < 0., "a closing bounce overshoots below zero");
        assert!(super::chevron_turn(true, 1.12).0 > std::f32::consts::FRAC_PI_2);
        assert_eq!(super::chevron_turn(true, 0.).0, 0.);
    }

    #[test]
    fn group_inner_card_fits_its_rows() {
        assert_eq!(inner_height(0), 0.);
        assert_eq!(inner_height(1), Theme::tab_row() + 8.);
        assert_eq!(inner_height(3), 3. * Theme::tab_row() + 2. + 8.);
    }
}
