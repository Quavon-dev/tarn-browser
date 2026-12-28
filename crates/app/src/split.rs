// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Instant;

use browser_core::split::{self, Divider};
use futures::StreamExt;
use futures::channel::mpsc;
use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, AppContext, ClickEvent, Context, Div, DragMoveEvent, Empty, FontWeight, InteractiveElement, IntoElement, MouseButton, ParentElement, Render,
    SharedString, StatefulInteractiveElement, Styled, Task, Window, actions, canvas, div, px, relative,
};
use ui::controls::{icon_frame, tooltip};
use ui::icon::{Icon, icon};
use ui::motion::{SLIDE, SLIDE_TO, phase, progress, transition};
use ui::text::OneLine;
use ui::theme::{Elevation, TEXT_SMALL, Theme};
use url::Url;

use crate::browser::{Browser, TabKey};
use crate::sidebar::DraggedTab;

actions!(tarn, [ToggleSplitView, FocusNextPane, FocusPreviousPane, SwapPanes, RotateSplitLayout, RemoveFromSplitView, CloseSplitView]);

pub const GAP: f32 = 8.;
const HEADER: f32 = 30.;
/// Remove from Split View and Close Tab, side by side; the header's gap before them; and the
/// extra room the title keeps from the edge while they are hidden.
const BUTTONS: f32 = 56.;
const BUTTONS_GAP: f32 = 8.;
const REST_INSET: f32 = 8.;
fn pane_radius() -> f32 {
    Theme::radius_sheet(16.)
}
const PILL: f32 = 32.;
/// The room a floating pane's page keeps clear for the pill with its origin.
const PILL_ROOM: f32 = 44.;
/// How much further floating panes stand in from the window's edges and the sidebar.
const FLOAT_INSET: f32 = 4.;
/// The narrowest pane whose header names the host beside the title.
const HOST_ROOM: f32 = 380.;

/// What the shell keeps of the split on screen: its panes, their page rects in window points and
/// the watcher of clicks into them.
#[derive(Default)]
pub struct Shown {
    panes: Vec<TabKey>,
    rects: Rc<RefCell<Vec<split::Rect>>>,
    /// The floating panes' pills and then a question's card, whose clicks are the shell's own.
    pills: Rc<RefCell<Vec<split::Rect>>>,
    /// A card over floating panes takes the clicks.
    carded: Rc<Cell<bool>>,
    _clicks: Option<(engine::menu::EventMonitor, Task<()>)>,
    /// Where the panes on screen belong, a page outside a split filling the whole area.
    target: Vec<(TabKey, split::Share)>,
    /// Where the panes were when they last started to move, and when.
    moving: Option<(Vec<(TabKey, split::Share)>, Instant)>,
    /// Panes new to the screen and when they came; a move that changes course keeps them coming.
    arrivals: Vec<(TabKey, Instant)>,
    /// A divider was dragged: the panes follow the pointer instead of moving after it.
    pub(crate) resized: bool,
}

#[derive(Clone)]
struct DividerDrag(Divider);

impl Render for DividerDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

impl Shown {
    pub(crate) fn moving(&self) -> bool {
        self.moving.as_ref().is_some_and(|(_, at)| at.elapsed() < SLIDE)
    }

    pub(crate) fn shares(&self) -> Vec<(TabKey, split::Share)> {
        match self.moving.as_ref().filter(|_| self.moving()) {
            Some((from, at)) => split::tween(from, &self.target, progress(*at, SLIDE)),
            None => self.target.clone(),
        }
    }

    /// How far `key`'s page has faded in: late in its pane's growth, so it does not reflow in sight through every width.
    fn shown(&self, key: TabKey) -> f32 {
        self.arrivals.iter().find(|(k, _)| *k == key).map_or(1., |(_, at)| phase(at.elapsed().as_secs_f32() / SLIDE.as_secs_f32(), 0.6, 1.))
    }

    /// Moves the panes towards `target` from where they are drawn, unless `still` or the eye
    /// could not follow; a pane new to the screen keeps coming in when the move changes course.
    fn retarget(&mut self, target: Vec<(TabKey, split::Share)>, still: bool, now: Instant) {
        if target == self.target {
            return;
        }
        let from = self.shares();
        let follow = !still && split::follows(&from, &target);
        self.arrivals.retain(|(k, at)| follow && now - *at < SLIDE && target.iter().any(|(t, _)| t == k));
        if follow {
            let new: Vec<TabKey> =
                target.iter().map(|(k, _)| *k).filter(|k| !from.iter().any(|(f, _)| f == k) && !self.arrivals.iter().any(|(a, _)| a == k)).collect();
            self.arrivals.extend(new.into_iter().map(|k| (k, now)));
        }
        self.moving = follow.then_some((from, now));
        self.target = target;
    }

    pub(crate) fn pane_rect(&self, key: TabKey) -> Option<split::Rect> {
        let ix = self.panes.iter().position(|k| *k == key)?;
        self.rects.borrow().get(ix).copied()
    }
}

pub fn listen(root: Div, cx: &mut Context<Browser>) -> Div {
    root.on_action(cx.listener(|b, _: &ToggleSplitView, w, cx| match b.model.active.filter(|a| b.splits.contains(*a)) {
        Some(active) => b.close_split(active, cx),
        None => b.open_split(w, cx),
    }))
    .on_action(cx.listener(|b, _: &FocusNextPane, w, cx| b.focus_pane(true, w, cx)))
    .on_action(cx.listener(|b, _: &FocusPreviousPane, w, cx| b.focus_pane(false, w, cx)))
    .on_action(cx.listener(|b, _: &SwapPanes, _, cx| {
        if let Some((active, next)) = b.model.active.and_then(|a| Some((a, b.splits.of(a)?.next(a, true)?))) {
            b.swap_panes(active, next, cx);
        }
    }))
    .on_action(cx.listener(|b, _: &RotateSplitLayout, _, cx| {
        if let Some(active) = b.model.active {
            b.rotate_split(active, cx);
        }
    }))
    .on_action(cx.listener(|b, _: &RemoveFromSplitView, w, cx| {
        if let Some(active) = b.model.active {
            b.leave_split(active, w, cx);
        }
    }))
    .on_action(cx.listener(|b, _: &CloseSplitView, _, cx| {
        if let Some(active) = b.model.active {
            b.close_split(active, cx);
        }
    }))
}

impl Browser {
    /// The split on screen: the active tab's, or the one the start page covers for a moment.
    pub(crate) fn shown_split(&self) -> Option<&split::Split<TabKey>> {
        self.model.active.or(self.launcher_from).and_then(|k| self.splits.of(k))
    }

    /// Whether `key` is a pane of the split on screen; a split out of sight sleeps like any tab.
    pub fn in_split(&self, key: TabKey) -> bool {
        self.shown_split().is_some_and(|s| s.panes().contains(&key))
    }

    /// The other panes of `key`'s split, once those whose tab is gone or shown in another window
    /// have left it.
    pub(crate) fn split_partners(&mut self, key: TabKey, cx: &mut Context<Self>) -> Vec<TabKey> {
        let (model, views) = (&self.model, &self.views);
        self.splits.partners(key, |pane| model.tab(pane).is_some() && (views.contains_key(&pane) || !crate::shared::live_elsewhere(pane, cx)))
    }

    /// Splits the active tab with the space's most recently used tab outside a split, else with a
    /// copy of the active tab, and focuses the new pane.
    pub fn open_split(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(active) = self.model.active.filter(|a| !self.splits.contains(*a)) else { return };
        let tabs = self.model.tabs.iter().map(|t| (self.model.key(t), t.last_active));
        let recent = self.splits.partner(active, tabs.filter(|(k, _)| self.views.contains_key(k) || !crate::shared::live_elsewhere(*k, cx)));
        let partner = match recent {
            Some(partner) => partner,
            // The burner has one tab, and a copy would load in it instead of beside it.
            None if self.model.burner_shown() => return self.show_toast("Split View needs a second tab", None, cx),
            None => {
                self.duplicate_tab(active, window, cx);
                match self.model.active.filter(|k| *k != active) {
                    Some(copy) => copy,
                    None => return,
                }
            }
        };
        self.join_split(active, partner, false, window, cx);
    }

    /// Adds `key` to the active tab's split or starts one with the two; the active tab itself gets
    /// a partner.
    pub fn split_with(&mut self, key: TabKey, window: &mut Window, cx: &mut Context<Self>) {
        match self.model.active.filter(|a| *a != key) {
            Some(active) => self.join_split(active, key, false, window, cx),
            None => self.open_split(window, cx),
        }
    }

    /// Opens the new tab `key`, a link from `opener`, beside it in split view.
    pub(crate) fn split_link(&mut self, opener: TabKey, key: TabKey, window: &mut Window, cx: &mut Context<Self>) {
        // A full split takes no more panes; the link still opens, as a tab of its own.
        if self.model.active == Some(opener) || self.in_split(opener) {
            self.splits.join(opener, key);
        }
        self.activate(key, window, cx);
    }

    /// Puts `key` into `anchor`'s split, or starts one with the two, and focuses `key`.
    fn join_split(&mut self, anchor: TabKey, key: TabKey, before: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.splits.join_at(anchor, key, before) {
            self.activate(key, window, cx);
        }
    }

    /// A tab dropped on a pane, or on the middle of its row: two panes of one split swap, any
    /// other tab joins.
    pub(crate) fn drop_on_pane(&mut self, target: TabKey, dragged: TabKey, window: &mut Window, cx: &mut Context<Self>) {
        if self.in_main(window, cx, move |b, window, cx| b.drop_on_pane(target, dragged, window, cx)) {
            return;
        }
        if !self.swap_panes(dragged, target, cx) {
            self.join_split(target, dragged, false, window, cx);
        }
    }

    /// A tab dropped on one side of the page outside a split: the two split there.
    pub(crate) fn drop_beside(&mut self, dragged: TabKey, before: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.in_main(window, cx, move |b, window, cx| b.drop_beside(dragged, before, window, cx)) {
            return;
        }
        if let Some(active) = self.model.active.filter(|a| self.splits.can_join(*a, dragged) && !crate::shared::live_elsewhere(dragged, cx)) {
            self.join_split(active, dragged, before, window, cx);
            // The page already stands where the drop puts it; its move starts there.
            if let Some(stands) = self.splits.of(active).and_then(|s| s.shares().into_iter().find(|(k, _)| *k == active)) {
                self.split_shown.target = vec![stands];
                self.split_shown.moving = None;
            }
        }
        cx.notify();
    }

    /// Takes `key` out of its split; the tab stays open and a split left with one pane ends.
    pub fn leave_split(&mut self, key: TabKey, window: &mut Window, cx: &mut Context<Self>) {
        let heir = self.splits.leave(key).filter(|_| self.model.active == Some(key));
        if let Some(heir) = heir {
            self.activate(heir, window, cx);
        }
        self.split_moved(cx);
    }

    pub fn close_split(&mut self, key: TabKey, cx: &mut Context<Self>) {
        if self.splits.close(key) {
            self.split_moved(cx);
        }
    }

    pub fn rotate_split(&mut self, key: TabKey, cx: &mut Context<Self>) {
        if self.splits.rotate(key) {
            self.split_moved(cx);
        }
    }

    fn swap_panes(&mut self, a: TabKey, b: TabKey, cx: &mut Context<Self>) -> bool {
        let swapped = self.splits.swap(a, b);
        if swapped {
            self.split_moved(cx);
        }
        swapped
    }

    fn focus_pane(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(next) = self.model.active.and_then(|a| self.splits.of(a)?.next(a, forward)) {
            self.switch_to(next, window, cx);
        }
    }

    /// Redraws after panes moved; a blocking page's guarded button waits for the layout to rest.
    pub(crate) fn split_moved(&mut self, cx: &mut Context<Self>) {
        self.layout_changed();
        cx.notify();
    }

    /// Focuses the pane whose page is clicked: a web view takes the click itself, so GPUI never
    /// sees it.
    pub(crate) fn watch_split_clicks(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (tx, mut rx) = mpsc::unbounded();
        let (rects, pills, carded) = (self.split_shown.rects.clone(), self.split_shown.pills.clone(), self.split_shown.carded.clone());
        let Some(clicks) = self.host.as_ref().and_then(|h| {
            h.on_mouse_down(move |x, y| {
                let (x, y) = (x as f32, y as f32);
                if carded.get() || split::pane_at(&pills.borrow(), x, y).is_some() {
                    return;
                }
                if let Some(ix) = split::pane_at(&rects.borrow(), x, y) {
                    tx.unbounded_send(ix).ok();
                }
            })
        }) else {
            return;
        };
        let task = cx.spawn_in(window, async move |this, cx| {
            while let Some(ix) = rx.next().await {
                let focused = this.update_in(cx, |b, window, cx| {
                    let key = b.shown_split().and_then(|s| s.panes().get(ix).copied()).filter(|k| b.model.active != Some(*k) && !b.overlay_open());
                    if let Some(key) = key {
                        b.activate(key, window, cx);
                    }
                });
                if focused.is_err() {
                    break;
                }
            }
        });
        self.split_shown._clicks = Some((clicks, task));
    }

    /// Hides the panes that left the screen, and moves the rest out of sight while something
    /// covers the page.
    pub(crate) fn settle_split(&mut self) {
        let shown: Vec<TabKey> = self.shown_split().map(|s| s.panes().to_vec()).unwrap_or_default();
        let focus = self.model.active.or(self.launcher_from);
        let fading = self.page_fade.as_ref().map(|(view, _)| view);
        for key in self.split_shown.panes.iter().filter(|k| !shown.contains(k) && Some(**k) != focus) {
            if let Some(view) = self.views.get(key).filter(|v| !fading.is_some_and(|f| Rc::ptr_eq(f, v))) {
                view.set_visible(false);
            }
        }
        self.split_shown.carded.set(self.panes_float() && (self.float.is_some() || self.inline_editing()));
        self.split_shown.pills.borrow_mut().clear();
        self.split_shown.pills.borrow_mut().resize(shown.len() + 1, (0., 0., 0., 0.));
        if shown.is_empty() || self.overlay_open() {
            self.split_shown.rects.borrow_mut().clear();
            for key in shown.iter().filter(|k| Some(**k) != focus) {
                if let Some(view) = self.views.get(key) {
                    view.set_frame(0., 0., 0., 0.);
                }
            }
        }
        self.split_shown.panes = shown;
        let target = if self.overlay_open() { Vec::new() } else { split::on_screen(self.shown_split(), self.model.active) };
        let resized = std::mem::take(&mut self.split_shown.resized);
        let still = resized || ui::motion::reduced();
        self.split_shown.retarget(target, still, Instant::now());
        if !self.split_shown.moving() {
            self.split_shown.moving = None;
        }
    }

    /// Whether the split's pages lie under the shell's drawing, each with its origin on a pill over it.
    pub(crate) fn panes_float(&self) -> bool {
        Theme::liquid().is_some() && self.shown_split().is_some_and(|s| s.panes().iter().all(|k| self.views.get(k).is_none_or(|v| v.goes_beneath())))
    }

    /// Where the active page outside a split is drawn while it moves out of one.
    pub(crate) fn page_share(&self) -> Option<split::Share> {
        let key = self.model.active?;
        self.split_shown.shares().into_iter().find(|(k, _)| *k == key).map(|(_, share)| share).filter(|share| *share != split::WHOLE)
    }
}

pub fn render(b: &Browser, window: &Window, cx: &mut Context<Browser>) -> Option<AnyElement> {
    let split = b.shown_split()?;
    b.split_shown.rects.borrow_mut().resize(split.panes().len(), (0., 0., 0., 0.));
    let width = f32::from(window.viewport_size().width) - b.sidebar_width * b.sidebar_shown();
    let splits = Rc::new(b.splits.clone());
    let shares = b.split_shown.shares();
    let moving = b.split_shown.moving();
    let cells: Vec<Div> = split
        .panes()
        .iter()
        .enumerate()
        .map(|(ix, key)| {
            let (x, y, w, h) = shares.iter().find(|(k, _)| k == key).map_or(split::WHOLE, |(_, share)| *share);
            // A pane at the right edge keeps its width while the sidebar slides; one left of another would cover it.
            let share = (x + w >= 0.999).then_some(w);
            place((x, y, w, h), pane(b, &splits, ix, *key, w * width >= HOST_ROOM, share, cx))
        })
        .collect();
    let grips: Vec<AnyElement> = if moving { Vec::new() } else { split.dividers().into_iter().map(|(divider, line)| grip(divider, line, cx)).collect() };
    let area = area()
        .when(b.panes_float(), |d| d.m(px(FLOAT_INSET - GAP / 2.)))
        .id("split")
        .on_drag_move(cx.listener(|b, e: &DragMoveEvent<DividerDrag>, _, cx| {
            let (at, size) = (e.event.position - e.bounds.origin, e.bounds.size);
            let divider = e.drag(cx).0;
            let share = match divider {
                Divider::Column => split::ratio_at(f32::from(at.x), f32::from(size.width)),
                Divider::Row => split::ratio_at(f32::from(at.y), f32::from(size.height)),
            };
            if b.model.active.is_some_and(|a| b.splits.resize(a, divider, share)) {
                b.split_shown.resized = true;
                b.split_moved(cx);
            }
        }))
        .children(cells)
        .children(grips);
    Some(area.into_any_element())
}

/// The area the panes are laid out in: the page's own, widened by half a gap on each side so
/// the gaps between panes fall inside it.
pub(crate) fn area() -> Div {
    div().flex_1().min_h_0().relative().mx(px(-GAP / 2.)).my(px(-GAP / 2.))
}

/// A pane's card at its place in the area.
pub(crate) fn place((x, y, w, h): split::Share, card: impl IntoElement) -> Div {
    div().absolute().left(relative(x)).top(relative(y)).w(relative(w)).h(relative(h)).p(px(GAP / 2.)).flex().flex_col().child(card)
}

/// The handle on a divider: dragging resizes, a double click evens the panes out again.
fn grip(divider: Divider, (x, y, w, h): split::Share, cx: &mut Context<Browser>) -> AnyElement {
    let column = divider == Divider::Column;
    let name = if column { "split-column" } else { "split-row" };
    let pill =
        div().rounded_full().bg(Theme::faint()).group_hover(name, |s| s.bg(Theme::accent())).group_drag_over::<DividerDrag>(name, |s| s.bg(Theme::accent()));
    div()
        .id(name)
        .group(name)
        .absolute()
        .left(relative(x))
        .top(relative(y))
        .flex()
        .items_center()
        .justify_center()
        .map(|d| match column {
            true => d.w(px(GAP)).h(relative(h)).ml(px(-GAP / 2.)).cursor_col_resize().child(pill.w(px(3.)).h(px(32.))),
            false => d.w(relative(w)).h(px(GAP)).mt(px(-GAP / 2.)).cursor_row_resize().child(pill.w(px(32.)).h(px(3.))),
        })
        .on_drag(DividerDrag(divider), |d, _, _, cx| cx.new(|_| d.clone()))
        .on_click(cx.listener(|b, e: &ClickEvent, _, cx| {
            if e.click_count() == 2 && b.model.active.is_some_and(|a| b.splits.equalise(a)) {
                b.split_moved(cx);
            }
        }))
        .into_any_element()
}

/// A pane's origin, which the floating chrome shows on every pane, in the fixed security colours.
fn origin_label(b: &Browser, ix: usize, key: TabKey, url: Url) -> Div {
    let excepted = b.cert_excepted(key, &url);
    let mut site = crate::toolbar::site_of(Some(url));
    site.insecure |= excepted;
    let room = b.split_shown.rects.borrow().get(ix).map_or(0., |r| r.2 - 60.);
    let (lead, host, color) = crate::toolbar::address_parts(&site, Some(room));
    let host = crate::toolbar::tail_first(div(), host, color);
    div().flex_auto().min_w_0().flex().items_center().gap_1p5().font_family(ui::theme::SYSTEM_FONT).children(lead).child(host)
}

/// A tab dropped on `el` joins the pane `key`.
fn drops<E: InteractiveElement>(el: E, splits: &Rc<split::Splits<TabKey>>, key: TabKey, cx: &mut Context<Browser>) -> E {
    let splits = splits.clone();
    el.drag_over::<DraggedTab>(move |s, dragged, _, _| if splits.drop_label(key, dragged.key).is_some() { s.border_color(Theme::accent()) } else { s })
        .on_drop(cx.listener(move |b, dragged: &DraggedTab, window, cx| b.drop_on_pane(key, dragged.key, window, cx)))
}

/// Keeps a click on the question's card from focusing the pane beneath it.
pub(crate) fn card_area(b: &Browser) -> impl IntoElement {
    pill_area(b.split_shown.pills.clone(), b.split_shown.panes.len())
}

fn pill_area(pills: Rc<RefCell<Vec<split::Rect>>>, ix: usize) -> impl IntoElement {
    canvas(
        move |bounds, _, _| {
            if let Some(pill) = pills.borrow_mut().get_mut(ix) {
                *pill = (bounds.origin.x.into(), bounds.origin.y.into(), bounds.size.width.into(), bounds.size.height.into());
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
}

/// One pane's card: its header, then the page. A web view is a native view above GPUI, so the
/// header has a height of its own and the page starts below it.
/// `share`: the pane's fraction of the split's width, when it may keep its width during a slide.
fn pane(b: &Browser, splits: &Rc<split::Splits<TabKey>>, ix: usize, key: TabKey, roomy: bool, share: Option<f32>, cx: &mut Context<Browser>) -> Div {
    let focused = b.model.active == Some(key);
    let glass = Theme::floats();
    let floats = b.panes_float();
    let tab = b.model.tab(key);
    let title: SharedString = tab.map(crate::tabs::display_title).unwrap_or_default().into();
    let url = b.tab_url(key).and_then(|u| Url::parse(&u).ok());
    let host = url.as_ref().map(|u| browser_core::command::address(u).0).filter(|_| roomy && !glass);
    let origin = url.filter(|_| glass).map(|u| origin_label(b, ix, key, u));
    let keys = |action: &dyn gpui::Action| focused.then(|| SharedString::from(crate::shortcuts::keys(action, cx)));
    // Hidden at rest so the title and host keep the width; on hover they slide aside for the buttons.
    let shown = b.pane_hovered == Some(key);
    // Keyboard focus only while shown; they keep their colour as they fade out.
    let button = |id: &'static str, glyph: Icon| icon_frame((id, ix), shown).child(icon(glyph, 16., Theme::muted()));
    let leave = button("pane-leave", Icon::ArrowUpRight).tooltip(tooltip("Remove from Split View", keys(&RemoveFromSplitView)));
    let close = button("pane-close", Icon::Close).tooltip(tooltip("Close Tab", keys(&crate::CloseTab)));
    let buttons = div()
        .flex()
        .flex_none()
        .justify_end()
        .overflow_hidden()
        .child(leave.on_click(cx.listener(move |b, _, window, cx| {
            cx.stop_propagation();
            b.leave_split(key, window, cx);
        })))
        .child(close.on_click(cx.listener(move |b, _, window, cx| {
            cx.stop_propagation();
            b.close_tab(key, window, cx);
        })));
    let header = div()
        .id(("pane-header", ix))
        .relative()
        .flex_none()
        .flex()
        .items_center()
        .gap_2()
        .map(|d| match floats {
            true => ui::glass::over_page_layer(true, || {
                crate::toolbar::secure_field(d.h(px(PILL)).max_w_full().occlude().pl_3().pr_1p5().rounded(px(PILL / 2.)), PILL / 2.)
            })
            .child(pill_area(b.split_shown.pills.clone(), ix))
            .font_weight(FontWeight::MEDIUM)
            .child(icon(Icon::Shield, 14., ui::theme::Secure::text())),
            false => d
                .h(px(HEADER))
                .pl_2p5()
                .pr_0p5()
                .rounded_t(px((Theme::radius_page() - 1.).max(0.)))
                .border_b_1()
                .border_color(Theme::hairline())
                .text_color(if focused { Theme::text() } else { Theme::muted() })
                .when(focused, |d| d.bg(Theme::accent_soft()).font_weight(FontWeight::MEDIUM))
                .children(tab.map(|t| crate::sidebar::site_icon(b, &t.url, 14.))),
        })
        .cursor_pointer()
        .map(|d| match origin {
            Some(origin) => d.child(origin),
            None => d.child(div().flex_1().one_line(title.clone())),
        })
        .children(host.map(|host| crate::toolbar::tail_first(div().flex_none().max_w(relative(0.4)).text_size(px(TEXT_SMALL)), host, Theme::faint())))
        .child(transition(("pane-buttons", ix), shown as u8 as f32, SLIDE_TO, buttons, |d, t| {
            d.w(px(BUTTONS * t)).ml(px(-BUTTONS_GAP * (1. - t))).mr(px(REST_INSET * (1. - t))).opacity(t)
        }))
        .child(crate::address::hover_watch(b, shown, move |b, on| crate::address::hover_key(&mut b.pane_hovered, key, on), cx))
        .on_click(cx.listener(move |b, _, window, cx| b.switch_to(key, window, cx)))
        .on_mouse_down(MouseButton::Right, cx.listener(move |b, _, window, cx| b.tab_menu(key, window, cx)))
        .on_drag(DraggedTab { key, title }, |d, _, _, cx| cx.new(|_| d.clone()));

    let view = b.views.get(&key).cloned();
    let blocked = b.pages.get(&key).and_then(|p| p.blocked.as_ref());
    let json = b.dev_pages.get(&key);
    let capture = crate::capture_overlay::render(b, key, cx);
    let cert = if blocked.is_none() { crate::blocking::render_cert_page(b, key, cx) } else { None };
    let warned = blocked.is_some() || cert.is_some();
    let covered = warned || json.is_some() || capture.is_some();
    let rects = b.split_shown.rects.clone();
    let splits = splits.clone();
    let slide = share.and_then(|share| b.sidebar_slide().map(|(shown, full)| (shown, full * share)));
    let held = b.sidebar_held.clone();
    let alpha = b.split_shown.shown(key);
    let open = floats && !covered && !b.inline_editing() && b.float.is_none();
    let page = canvas(
        move |bounds, window, _| {
            let (x, y) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
            let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
            if let Some(rect) = rects.borrow_mut().get_mut(ix)
                && *rect != (x, y, w, h)
            {
                *rect = (x, y, w, h);
                // A refresh during prepaint is dropped; what follows the pane redraws on the next frame.
                window.on_next_frame(|window, _| window.refresh());
            }
            let Some(view) = &view else { return };
            view.set_alpha(alpha.into());
            view.set_corner_radius(if floats { pane_radius().into() } else { crate::browser::page_corner() });
            // The pane draws a page the gate stopped, and JSON, itself; the web view stays out of sight.
            if covered {
                view.set_frame(0., 0., 0., 0.);
            } else {
                let w = crate::content::held_width(&held, view, w, slide);
                match floats {
                    true => view.set_pane_frame(x.into(), y.into(), w.into(), h.into(), PILL_ROOM.into()),
                    false => view.set_frame(x.into(), y.into(), w.into(), h.into()),
                }
            }
        },
        move |mut bounds, _, window, _| {
            if open {
                bounds.origin.y += px(PILL_ROOM);
                bounds.size.height -= px(PILL_ROOM);
                window.show_page_layer(bounds);
            }
        },
    )
    .absolute()
    .size_full();
    let body = div()
        .relative()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .when(floats && covered, |d| d.pt(px(PILL_ROOM)))
        .child(page)
        .children(match (blocked, json) {
            (Some(blocked), _) => Some(crate::blocking::render_blocked(b, blocked, cx)),
            _ if cert.is_some() => cert,
            (None, Some(json)) => Some(crate::devtools::render(key, json, cx)),
            (None, None) => None,
        })
        .children(capture)
        // A warning's buttons act on the focused pane, so a click on another pane's warning only focuses it.
        .when(warned && !focused, |d| {
            d.child(div().id(("pane-cover", ix)).absolute().inset_0().occlude().on_click(cx.listener(move |b, _, window, cx| b.switch_to(key, window, cx))))
        });
    let card = div().size_full().flex().flex_col();
    if floats {
        let ring = drops(div().absolute().inset_0().rounded(px(pane_radius())), &splits, key, cx);
        return card
            .relative()
            .rounded(px(pane_radius()))
            .when(covered || !b.views.contains_key(&key), |d| d.bg(Theme::page()))
            .child(body)
            .child(if focused {
                ring.inset(px(-2.5)).rounded(px(pane_radius() + 2.5)).border(px(2.5)).border_color(Theme::accent())
            } else {
                ring.border_1().border_color(Theme::hairline())
            })
            .child(div().absolute().top(px(10.)).left(px(12.)).right(px(12.)).flex().justify_center().child(drops(header, &splits, key, cx)));
    }
    drops(card, &splits, key, cx)
        .rounded(px(Theme::radius_page()))
        .bg(Theme::page())
        .border_1()
        .border_color(if focused { Theme::accent() } else { Theme::hairline() })
        .shadow(Elevation::Page.shadow())
        .child(header)
        .child(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pane_still_coming_in_keeps_coming_when_the_move_changes_course() {
        let (a, b, c) = (TabKey { private: false, id: 1 }, TabKey { private: false, id: 2 }, TabKey { private: false, id: 3 });
        let (left, right) = ((0., 0., 0.5, 1.), (0.5, 0., 0.5, 1.));
        let mut shown = Shown::default();
        let start = Instant::now();
        shown.retarget(vec![(a, split::WHOLE)], false, start);
        shown.retarget(vec![(a, left), (b, right)], false, start);
        assert_eq!(shown.arrivals, [(b, start)], "the new pane comes in");
        shown.retarget(vec![(b, left), (a, right)], false, start + SLIDE / 4);
        assert_eq!(shown.arrivals, [(b, start)], "a swap mid-way keeps it coming from when it started");
        shown.retarget(vec![(c, split::WHOLE)], false, start + SLIDE / 2);
        assert!(shown.arrivals.is_empty() && shown.moving.is_none(), "a switch to another tab is no move");
        shown.retarget(vec![(c, left), (a, right)], true, start + SLIDE);
        assert!(shown.arrivals.is_empty() && shown.moving.is_none(), "a still change moves nothing in");
    }
}
