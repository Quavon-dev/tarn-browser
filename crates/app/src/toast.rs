// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use browser_core::motion::{STACK_SHOWN, stacked};
use browser_core::toast::{Countdown, Tone};
use gpui::{
    Bounds, Context, FontWeight, InteractiveElement, IntoElement, MouseButton, ParentElement, Render, Rgba, SharedString, StatefulInteractiveElement, Styled,
    Subscription, WeakEntity, Window, WindowHandle, actions, div, point, prelude::FluentBuilder, px, size,
};
use ui::controls::Depth;
use ui::controls::{POPOVER_INSET, open_popup, popover};
use ui::icon::{Icon, icon};
use ui::motion::hover_fill_with;
use ui::motion::{EXIT, POPUP_TRAVEL, SETTLE, animate, animate_linear, arrive, transition};
use ui::theme::{Elevation, SYSTEM_FONT, Secure, TEXT, Theme};

use crate::browser::Browser;
use crate::prefs::Pref;
use crate::sidebar::SIDEBAR_MARGIN;

actions!(tarn, [ToastAction]);

const TOAST_TIME: Duration = Duration::from_secs(5);
/// How often a toast under the pointer checks whether the pointer left.
const HOVER_CHECK: Duration = Duration::from_secs(1);
/// A toast with a button stays longer, so the action is still there after a glance away.
const ACTION_TIME: Duration = Duration::from_secs(10);
/// The widest a toast grows before its message wraps to a second line.
const MAX_WIDTH: f32 = 440.;
const HEIGHT: f32 = 44.;
const LINE: f32 = 18.;
/// The most lines a message wraps to; a download warning needs three at `MAX_WIDTH`.
const MAX_LINES: usize = 3;
const WRAP_MARGIN: f32 = 1.15;
const INSET: f32 = 9.;
const GAP: f32 = 10.;
const DOT: f32 = 24.;
const CLOSE: f32 = 26.;
const BUTTON_PAD: f32 = 11.;
const BUTTON_HEIGHT: f32 = 26.;
const BUTTON_EDGE: f32 = 1.;
/// The card's left and right border, and a pixel so rounding never cuts the message.
const EDGES: f32 = 3.;
/// Between the toast and the window's bottom edge.
const MARGIN: f32 = 24.;

#[derive(Clone, PartialEq, Debug)]
pub enum Action {
    /// Reopens the closed-tab entry with this serial.
    Undo(u64),
    /// Puts back what Clean Up sorted, in the private or normal space it sorted.
    UndoSort(Box<(bool, browser_core::cleanup::Undo)>),
    Reveal(PathBuf),
    RestartToUpdate,
    /// Turns Nightly builds off, so updates come from the latest release again.
    UseReleaseChannel,
    /// Opens the release page of a later version in a new tab, for a portable Tarn.
    Download(url::Url),
    /// Puts back the download list Clear removed from the private or normal store's profile.
    RestoreDownloads(Box<(bool, store::Id, Vec<store::Download>)>),
    /// Takes a held warning away.
    Dismiss,
    /// An extension's notification: profile, install and notification id. A click on it, or its
    /// going away unclicked, reaches the extension (`Runtime::notification_event`).
    Notification(Box<(store::Id, String, String)>),
}

impl Action {
    pub(crate) fn label(&self) -> &'static str {
        match self {
            Action::Undo(_) => "Undo",
            Action::UndoSort(undo) => undo.1.label(),
            Action::Reveal(_) => ui::controls::REVEAL,
            Action::RestartToUpdate => "Restart to Update",
            Action::UseReleaseChannel => "Use Release Builds",
            Action::Download(_) => "Download",
            Action::RestoreDownloads(_) => "Undo",
            Action::Dismiss => "Dismiss",
            Action::Notification(_) => "Open",
        }
    }
}

type TabKey = crate::browser::TabKey;
/// A profile's store: private or not, and its id.
type Owner = (bool, store::Id);

#[derive(Debug)]
pub struct Toast {
    pub text: SharedString,
    pub tone: Tone,
    pub action: Option<Action>,
    serial: u64,
    pub closing: bool,
    /// The tab it belongs to: it shows only while that tab is the active one.
    pub tab: Option<TabKey>,
    /// The profile whose download or capture it reports: security UI (S29), dropped with that
    /// profile's data, and without a tab shown while that profile's space is.
    pub owner: Option<Owner>,
    clock: Option<Countdown>,
}

/// The window's toasts and the PopUp window they show in at the bottom centre of the page, since
/// GPUI cannot draw over the page. A passing toast shows first; download warnings wait behind it
/// until dismissed, so nothing replaces them (S11).
#[derive(Default)]
pub struct Toasts {
    current: Option<Toast>,
    held: Vec<Toast>,
    serial: u64,
    pub(crate) window: Option<WindowHandle<ToastWindow>>,
    pub(crate) popup: Option<engine::Host>,
    /// Where the popup sits in the window, so it follows the sidebar and window size.
    placed: (f32, f32, f32, f32),
    opening: bool,
    /// The pointer is over the toast, which then stays.
    pub(crate) hovered: bool,
    /// The pointer is over the stack, which then spreads.
    over: bool,
}

impl Toasts {
    /// Replaces any passing toast, or with `held` adds one that waits until dismissed; returns its serial.
    fn show(&mut self, tone: Tone, text: SharedString, action: Option<Action>, place: (Option<TabKey>, Option<Owner>), held: bool) -> u64 {
        self.serial += 1;
        let toast = Toast { text, tone, action, serial: self.serial, closing: false, tab: place.0, owner: place.1, clock: None };
        if held {
            self.held.push(toast)
        } else {
            self.current = Some(toast)
        }
        self.serial
    }

    /// Starts fading the toast `serial` out, unless a newer one replaced it or the pointer `held` it.
    fn fade(&mut self, serial: u64, held: bool) -> bool {
        let Some(toast) = self.current.as_mut().filter(|t| t.serial == serial && !held) else { return false };
        toast.closing = true;
        true
    }

    /// Drops the toast `serial`, unless a newer one replaced it.
    fn expire(&mut self, serial: u64) -> bool {
        let current = self.current.as_ref().is_some_and(|t| t.serial == serial);
        if current {
            self.current = None;
        }
        current
    }

    /// Drops the passing toast whose button is `action`, as when an extension clears its notification.
    fn withdraw(&mut self, action: &Action) -> bool {
        self.current.take_if(|t| t.action.as_ref() == Some(action)).is_some()
    }

    /// Whether the pointer holds the toast `serial`: it is over the stack and that toast is in it.
    fn holds(&self, serial: u64, newest_closed: Option<u64>, active: Option<TabKey>, space: Option<Owner>) -> bool {
        self.hovered && self.stack(newest_closed, active, space).iter().any(|t| t.serial == serial)
    }

    /// Takes the toast `serial` away if it is in the stack, or the front one without a serial.
    fn take_shown(&mut self, serial: Option<u64>, newest_closed: Option<u64>, active: Option<TabKey>, space: Option<Owner>) -> Option<Toast> {
        let stack = self.stack(newest_closed, active, space);
        let serial = match serial {
            Some(serial) => stack.iter().find(|t| t.serial == serial)?.serial,
            None => stack.first()?.serial,
        };
        self.take(serial)
    }

    /// Takes the toast `serial` away, passing or held.
    fn take(&mut self, serial: u64) -> Option<Toast> {
        if self.current.as_ref().is_some_and(|t| t.serial == serial) {
            return self.current.take();
        }
        let ix = self.held.iter().position(|t| t.serial == serial)?;
        Some(self.held.remove(ix))
    }

    /// The toast to show; an Undo toast only while its closed-tab entry is still the newest, so
    /// Undo always reopens something; a tab's toast only while that tab is `active`, and an
    /// owner's toast without a tab only while the window shows that owner's `space`.
    pub fn live(&self, newest_closed: Option<u64>, active: Option<TabKey>, space: Option<Owner>) -> Option<&Toast> {
        let shown = |t: &&Toast| shown(t, active, space);
        let passing = self.current.as_ref().filter(|t| !matches!(t.action, Some(Action::Undo(serial)) if newest_closed != Some(serial)));
        passing.filter(shown).or_else(|| self.held.iter().find(shown))
    }

    /// The toasts on screen, the live one first and the held ones waiting behind it.
    pub fn stack(&self, newest_closed: Option<u64>, active: Option<TabKey>, space: Option<Owner>) -> Vec<&Toast> {
        let Some(front) = self.live(newest_closed, active, space) else { return Vec::new() };
        let behind = self.held.iter().filter(|t| t.serial != front.serial && shown(t, active, space));
        std::iter::once(front).chain(behind).take(STACK_SHOWN).collect()
    }

    /// The tabs held warnings belong to.
    fn held_tabs(&self) -> Vec<TabKey> {
        self.held.iter().filter_map(|t| t.tab).collect()
    }

    /// Held warnings on tabs that closed or left the window wait for their profile's space instead.
    fn release(&mut self, gone: &[TabKey]) {
        self.held.iter_mut().filter(|t| t.tab.is_some_and(|k| gone.contains(&k))).for_each(|t| t.tab = None);
    }

    /// Drops the toasts of a profile whose data was deleted, which may name its files.
    pub(crate) fn forget(&mut self, owner: Owner) {
        self.current.take_if(|t| t.owner == Some(owner));
        self.held.retain(|t| t.owner != Some(owner));
    }
}

fn shown(t: &Toast, active: Option<TabKey>, space: Option<Owner>) -> bool {
    match t.tab {
        Some(tab) => active == Some(tab) && t.owner.is_none_or(|owner| space == Some(owner)),
        None => t.owner.is_none_or(|owner| space == Some(owner)),
    }
}

pub fn listen(root: gpui::Div, cx: &mut Context<Browser>) -> gpui::Div {
    root.on_action(cx.listener(|b, _: &ToastAction, w, cx| b.take_toast_action(None, w, cx)))
}

impl Browser {
    pub(crate) fn show_toast(&mut self, text: impl Into<SharedString>, action: Option<Action>, cx: &mut Context<Self>) {
        self.show_toast_as(Tone::Info, text, action, cx);
    }

    /// After `command` ran from the command bar: a toast naming its `keys`, if the profile's
    /// hint throttle allows one and the command showed no toast of its own; none in a private
    /// space, a burner tab or while a text field has the keyboard.
    pub(crate) fn offer_hint(&mut self, command: &str, keys: &str, window: &Window, cx: &mut Context<Self>) {
        if self.live_toast().is_some() {
            return;
        }
        let field = window.context_stack().iter().any(|c| c.contains("TextInput"));
        let typing = self.command_mode.is_some() || self.renaming.is_some() || field;
        if let Some(text) = self.core.feature_hint(self.model.profile(), command, keys, browser_core::now(), typing) {
            self.show_toast_as(Tone::Info, text, None, cx);
        }
    }

    pub(crate) fn show_toast_as(&mut self, tone: Tone, text: impl Into<SharedString>, action: Option<Action>, cx: &mut Context<Self>) {
        let wait = if action.is_some() { ACTION_TIME } else { TOAST_TIME };
        self.show_toast_for(tone, text.into(), action, (None, None), wait, cx);
    }

    /// A toast about `owner`'s download or capture over the active tab's page, shown only while
    /// that tab is active, for `TOAST_TIME`.
    pub(crate) fn show_tab_toast(&mut self, tone: Tone, text: impl Into<SharedString>, action: Option<Action>, owner: Owner, cx: &mut Context<Self>) {
        self.show_toast_for(tone, text.into(), action, (self.model.active, Some(owner)), TOAST_TIME, cx);
    }

    /// A download warning that stays until dismissed: on `tab`, or without one while the window
    /// shows `owner`'s space.
    pub(crate) fn hold_toast(&mut self, text: impl Into<SharedString>, tab: Option<TabKey>, owner: Owner, cx: &mut Context<Self>) {
        self.toast.show(Tone::Warning, text.into(), Some(Action::Dismiss), (tab, Some(owner)), true);
        cx.notify();
    }

    /// Whether the tab still exists in one of this window's spaces, shown or not.
    fn tab_in_window(&self, key: TabKey) -> bool {
        let space = self.store(key.private).tab(key.id).map(|t| t.space_id);
        space.is_ok_and(|id| self.model.spaces.iter().any(|s| s.private == key.private && s.space.id == id))
    }

    pub(crate) fn live_toast(&self) -> Option<&Toast> {
        let space = self.model.current_space().map(|s| (s.private, s.space.profile_id));
        self.toast.live(self.model.closed_tabs.newest(), self.model.active, space)
    }

    fn toast_holds(&self, serial: u64) -> bool {
        let space = self.model.current_space().map(|s| (s.private, s.space.profile_id));
        self.toast.holds(serial, self.model.closed_tabs.newest(), self.model.active, space)
    }

    fn toast_stack(&self) -> Vec<&Toast> {
        let space = self.model.current_space().map(|s| (s.private, s.space.profile_id));
        self.toast.stack(self.model.closed_tabs.newest(), self.model.active, space)
    }

    fn show_toast_for(
        &mut self,
        tone: Tone,
        text: SharedString,
        action: Option<Action>,
        place: (Option<TabKey>, Option<Owner>),
        wait: Duration,
        cx: &mut Context<Self>,
    ) {
        if let Some(Action::Notification(n)) = self.toast.current.as_ref().and_then(|t| t.action.as_ref()).filter(|a| Some(*a) != action.as_ref()) {
            let (profile, install, id) = (**n).clone();
            self.core.tarn.borrow().send(crate::tarn_ext::Msg::Notification { profile, install, id, clicked: false });
        }
        let serial = self.toast.show(tone, text, action, place, false);
        if let Some(toast) = self.toast.current.as_mut() {
            toast.clock = Some(Countdown::start(wait, Instant::now()));
        }
        cx.notify();
        cx.spawn(async move |this, cx| {
            loop {
                match this.update(cx, |b, _| b.toast_clock(serial)) {
                    Ok(Some(left)) if !left.is_zero() => cx.background_executor().timer(left).await,
                    _ => break,
                }
            }
            let fade = this.update(cx, |b, cx| {
                cx.notify();
                let held = b.toast_holds(serial);
                (b.toast.fade(serial, held) && !b.pref(Pref::ReduceMotion)).then_some(EXIT)
            });
            if let Ok(Some(fade)) = fade {
                cx.background_executor().timer(fade).await;
            }
            this.update(cx, |b, cx| {
                if let Some(Action::Notification(n)) = b.toast.current.as_ref().filter(|t| t.serial == serial).and_then(|t| t.action.as_ref()) {
                    let (profile, install, id) = (**n).clone();
                    b.core.tarn.borrow().send(crate::tarn_ext::Msg::Notification { profile, install, id, clicked: false });
                }
                // Closed here too, since a minimised window does not render to close it.
                if b.toast.expire(serial) {
                    b.close_toast_window(cx);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// The live toast's button as a command row: its label and the toast's message.
    pub(crate) fn toast_command(&self) -> Option<String> {
        let toast = self.live_toast()?;
        Some(format!("{} — {}", toast.action.as_ref()?.label(), toast.text))
    }

    /// Runs the button of the toast `serial`, or of the front one without a serial.
    pub fn take_toast_action(&mut self, serial: Option<u64>, window: &mut Window, cx: &mut Context<Self>) {
        self.toast.hovered = false;
        let space = self.model.current_space().map(|s| (s.private, s.space.profile_id));
        let Some(toast) = self.toast.take_shown(serial, self.model.closed_tabs.newest(), self.model.active, space) else { return };
        match toast.action {
            Some(Action::Undo(serial)) if self.model.closed_tabs.newest() == Some(serial) => {
                self.run_undo(browser_core::undo::Step::Closed(serial), false, window, cx)
            }
            Some(Action::UndoSort(record)) => {
                let (private, undo) = *record;
                self.run_undo(browser_core::undo::Step::CleanUp(undo), private, window, cx)
            }
            Some(Action::Reveal(path)) => engine::reveal_in_finder(&path),
            Some(Action::RestartToUpdate) => crate::shared::restart_to_update(cx),
            Some(Action::UseReleaseChannel) => self.set_pref(crate::prefs::Pref::NightlyUpdates, false, cx),
            Some(Action::Download(page)) => self.new_tab(&page, window, cx),
            Some(Action::RestoreDownloads(cleared)) => {
                let (private, profile_id, list) = *cleared;
                self.core.restore_downloads(private, profile_id, &list);
                self.downloads_popover.changed += 1;
            }
            Some(Action::Notification(n)) => {
                let (profile, install, id) = *n;
                self.core.tarn.borrow().send(crate::tarn_ext::Msg::Notification { profile, install, id, clicked: true });
            }
            _ => {}
        }
        cx.notify();
    }

    /// Stops the passing toast `serial`'s clock while the pointer holds it and restarts it after;
    /// how long until it is due, or until it is checked again while held.
    fn toast_clock(&mut self, serial: u64) -> Option<Duration> {
        let held = self.toast_holds(serial);
        let clock = self.toast.current.as_mut().filter(|t| t.serial == serial)?.clock.as_mut()?;
        let now = Instant::now();
        if held {
            clock.hold(now);
            Some(HOVER_CHECK)
        } else {
            clock.resume(now);
            Some(clock.left(now))
        }
    }

    fn dismiss_toast(&mut self, serial: u64, cx: &mut Context<Self>) {
        self.toast.hovered = false;
        let Some(toast) = self.toast.take(serial) else { return };
        if let Some(Action::Notification(n)) = toast.action {
            let (profile, install, id) = *n;
            self.core.tarn.borrow().send(crate::tarn_ext::Msg::Notification { profile, install, id, clicked: false });
        }
        cx.notify();
    }

    /// Opens the toast's popup while a toast is live and closes it once none is.
    pub(crate) fn sync_toast(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let gone: Vec<TabKey> = self.toast.held_tabs().into_iter().filter(|key| !self.tab_in_window(*key) || crate::shared::live_elsewhere(*key, cx)).collect();
        self.toast.release(&gone);
        let sizes: Vec<(f32, usize)> = self.toast_stack().into_iter().map(|t| toast_size(t, window)).collect();
        let Some(&(_, lines)) = sizes.first() else {
            (self.toast.hovered, self.toast.over) = (false, false);
            return self.close_toast_window(cx);
        };
        let width = sizes.iter().map(|(w, _)| *w).fold(0., f32::max);
        let tallest = sizes.iter().map(|(_, l)| card_height(*l)).fold(0., f32::max);
        if self.toast.opening {
            return;
        }
        let frame = window.bounds();
        let left = (self.sidebar_width + SIDEBAR_MARGIN) * self.sidebar_shown();
        let x = (left + (f32::from(frame.size.width) - left - width) / 2.).clamp(0., (f32::from(frame.size.width) - width).max(0.)) - POPOVER_INSET;
        let card = card_height(lines) + stacked(sizes.len() - 1, tallest, self.toast.over).0;
        let y = f32::from(frame.size.height) - card - MARGIN - POPOVER_INSET;
        let (width, height) = (width + 2. * POPOVER_INSET, card + 2. * POPOVER_INSET);
        if self.toast.window.is_some() {
            if let (Some(host), Some(popup)) = (self.host.clone(), self.toast.popup.clone())
                && self.toast.placed != (x, y, width, height)
            {
                self.toast.placed = (x, y, width, height);
                // GPUI handles the resize this causes only outside an update, so the frame is set from a task.
                cx.spawn(async move |_, _| host.place(&popup, x.into(), y.into(), width.into(), height.into())).detach();
            }
            return;
        }
        let Some(main) = window.window_handle().downcast::<Browser>() else { return };
        self.toast.placed = (x, y, width, height);
        let bounds = Bounds::new(point(frame.origin.x + px(x), frame.origin.y + px(y)), size(px(width), px(height)));
        let display = window.display(cx).map(|d| d.id());
        let browser = cx.entity().downgrade();
        self.toast.opening = true;
        cx.defer(move |cx| {
            let (handle, popup) =
                open_popup(cx, bounds, display, false, [POPOVER_INSET; 4], Theme::radius_control(HEIGHT), |_, cx| ToastWindow::new(browser.clone(), main, cx));
            let kept = browser.update(cx, |b, cx| {
                b.toast.opening = false;
                let live = b.live_toast().is_some();
                if let (Some(handle), true) = (handle, live) {
                    if let (Some(host), Some(popup)) = (&b.host, &popup) {
                        host.follow(popup);
                    }
                    (b.toast.window, b.toast.popup) = (Some(handle), popup);
                    cx.notify();
                }
                live
            });
            if let (Ok(false) | Err(_), Some(handle)) = (kept, handle) {
                handle.update(cx, |_, window, _| window.remove_window()).ok();
            }
        });
    }

    pub(crate) fn withdraw_toast(&mut self, action: &Action, cx: &mut Context<Self>) {
        if self.toast.withdraw(action) {
            self.close_toast_window(cx);
            cx.notify();
        }
    }

    fn close_toast_window(&mut self, cx: &mut Context<Self>) {
        self.toast.popup = None;
        if let Some(popup) = self.toast.window.take() {
            cx.defer(move |cx| {
                popup.update(cx, |_, window, _| window.remove_window()).ok();
            });
        }
    }
}

fn card_height(lines: usize) -> f32 {
    HEIGHT + LINE * (lines - 1) as f32
}

fn tone_icon(tone: Tone) -> (Icon, Rgba) {
    match tone {
        Tone::Info => (Icon::Info, Theme::muted()),
        Tone::Undo => (Icon::Undo, Theme::accent_text()),
        Tone::Success => (Icon::CircleCheck, Theme::success()),
        Tone::Warning => (Icon::TriangleAlert, Theme::warning()),
    }
}

/// The pill's width for its message, icon and button, so the pop-up hugs the pill and covers no
/// more of the page, and its lines: a message too wide for `MAX_WIDTH` wraps once.
fn toast_size(toast: &Toast, window: &Window) -> (f32, usize) {
    let measure = |text: SharedString, weight: FontWeight| {
        let mut style = window.text_style();
        let font = if toast.owner.is_some() { SYSTEM_FONT.into() } else { Theme::font() };
        (style.font_family, style.font_weight) = (font, weight);
        let run = style.to_run(text.len());
        f32::from(window.text_system().shape_line(text, px(TEXT), &[run], None).width)
    };
    let action = toast.action.as_ref().map_or(0., |a| 2. * (BUTTON_PAD + BUTTON_EDGE) + measure(a.label().into(), FontWeight::MEDIUM) + GAP);
    let (text, rest) = (measure(toast.text.clone(), FontWeight::NORMAL), INSET + DOT + GAP + GAP + action + CLOSE + INSET + EDGES);
    let width = (text + rest).ceil();
    // Words wrap short of the edge, hence the margin on the text's width.
    let lines = (text * WRAP_MARGIN / (MAX_WIDTH - rest)).ceil().clamp(1., MAX_LINES as f32) as usize;
    (width.min(MAX_WIDTH), if width > MAX_WIDTH { lines.max(2) } else { 1 })
}

/// The toast's card. It never takes keyboard focus; its button acts on mouse-down.
pub struct ToastWindow {
    browser: WeakEntity<Browser>,
    main: WindowHandle<Browser>,
    _observe: Option<Subscription>,
}

impl ToastWindow {
    fn new(browser: WeakEntity<Browser>, main: WindowHandle<Browser>, cx: &mut Context<Self>) -> Self {
        let observe = browser.upgrade().map(|b| cx.observe(&b, |_, _, cx| cx.notify()));
        ToastWindow { browser, main, _observe: observe }
    }
}

impl Render for ToastWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let under = ui::glass::page_under(self.main.window_id(), window.bounds());
        ui::glass::over_page(browser_core::theme::GlassPopup::Small, under, || self.stack(window, cx))
    }
}

impl ToastWindow {
    fn stack(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(browser) = self.browser.upgrade() else { return div().into_any_element() };
        let b = browser.read(cx);
        let stack = b.toast_stack();
        if stack.is_empty() {
            return div().into_any_element();
        }
        let main = self.main;
        let reduce = ui::motion::reduced();
        let area = window.viewport_size();
        let (inner_width, total) = (f32::from(area.width) - 2. * POPOVER_INSET, f32::from(area.height));
        let heights: Vec<f32> = stack.iter().map(|t| card_height(toast_size(t, window).1)).collect();
        let (front, tallest) = (heights[0], heights.iter().copied().fold(0., f32::max));
        let (spread, stacked_up) = (b.toast.over, stack.len() > 1);
        if stack.iter().any(|t| t.clock.is_some_and(|c| c.running())) {
            window.request_animation_frame();
        }
        let cards = stack.iter().zip(heights).enumerate().rev().map(|(depth, (toast, height))| {
            let id = toast.serial;
            let place = Place { inner_width, total, front, tallest, height };
            let secure = toast.owner.is_some();
            let build = || {
                let card = Rc::new(RefCell::new(Some(if secure { secure_card(toast, main) } else { card(toast, main) })));
                transition(("toast-depth", id), depth as f32, SETTLE, div().absolute().inset_0(), move |deck, at| {
                    let card = card.borrow_mut().take().expect("laid out once");
                    deck.child(transition(("toast-spread", id), spread as u8 as f32, SETTLE, card, move |card, open| place.card(card, at, open)))
                })
            };
            let build = || if secure { ui::glass::on_fill(build).into_any_element() } else { build().into_any_element() };
            let deck = div().absolute().inset_0().child(if stacked_up { Theme::without_liquid(build) } else { build() });
            let (closing, id) = (toast.closing, id as usize);
            if closing {
                animate(deck, ("toast-out", id), EXIT, reduce, |el, t| shifted(el.opacity(1. - t), POPUP_TRAVEL * t)).into_any_element()
            } else {
                animate_linear(deck, ("toast-in", id), SETTLE, reduce, |el, t| {
                    let (shown, ahead) = arrive(t);
                    shifted(el.opacity(shown), POPUP_TRAVEL * ahead)
                })
                .into_any_element()
            }
        });
        // The cards' insets need a parent of the window's size; as the root it would grow to its text.
        div().id("toast-stack").size_full().on_hover(move |hovered, _, cx| hover(main, *hovered, cx)).children(cards).into_any_element()
    }
}

/// Where a card goes in the stack, by the window's size and the cards' heights.
#[derive(Clone, Copy)]
struct Place {
    inner_width: f32,
    total: f32,
    front: f32,
    tallest: f32,
    height: f32,
}

impl Place {
    /// The card at `depth` behind the front one, `open` of the way to spread, both eased.
    fn card(self, card: gpui::Stateful<gpui::Div>, depth: f32, open: f32) -> gpui::Stateful<gpui::Div> {
        let at = |d: usize| {
            let (closed, spread) = (stacked(d, self.tallest, false), stacked(d, self.tallest, true));
            let mix = |a: f32, b: f32| a + (b - a) * open;
            (mix(closed.0, spread.0), mix(closed.1, spread.1), mix(closed.2, spread.2))
        };
        let (below, above, share) = (at(depth.floor() as usize), at(depth.ceil() as usize), depth.fract());
        let blend = |a: f32, b: f32| a + (b - a) * share;
        let (rise, scale, opacity) = (blend(below.0, above.0), blend(below.1, above.1), blend(below.2, above.2));
        let height = self.front + (self.height - self.front) * open.min(depth);
        let bottom = POPOVER_INSET + rise;
        let side = POPOVER_INSET + self.inner_width * (1. - scale) / 2.;
        card.top(px(self.total - bottom - height)).bottom(px(bottom)).left(px(side)).right(px(side)).opacity(opacity)
    }
}

/// The pointer on the stack spreads it and holds the passing toast's timer; a held one has none.
fn hover(main: WindowHandle<Browser>, hovered: bool, cx: &mut gpui::App) {
    main.update(cx, |b, _, cx| {
        (b.toast.hovered, b.toast.over) = (hovered, hovered);
        if let Some(serial) = b.toast.current.as_ref().map(|t| t.serial) {
            b.toast_clock(serial);
        }
        cx.notify();
    })
    .ok();
}

fn card(toast: &Toast, main: WindowHandle<Browser>) -> gpui::Stateful<gpui::Div> {
    let (glyph, color) = tone_icon(toast.tone);
    let look = Look {
        text: Theme::text(),
        glyph: (glyph, color),
        chip: (Theme::control(), Theme::accent_text(), Theme::ring(), Theme::lit()),
        ring: (Theme::hairline(), Theme::accent_text(), Theme::muted()),
        press: (Theme::hover(), Theme::pressed()),
    };
    pill(popover(Theme::radius_control(HEIGHT), POPOVER_INSET), toast, main, look)
}

struct Look {
    text: Rgba,
    glyph: (Icon, Rgba),
    chip: (Rgba, Rgba, Rgba, Rgba),
    ring: (Rgba, Rgba, Rgba),
    press: (Rgba, Rgba),
}

fn pill(card: gpui::Div, toast: &Toast, main: WindowHandle<Browser>, look: Look) -> gpui::Stateful<gpui::Div> {
    let (label, serial) = (toast.action.as_ref().map(Action::label), toast.serial);
    let left = toast.clock.map(|clock| clock.share(Instant::now()));
    let (glyph, tint) = look.glyph;
    let (fill, chip_text, edge, lit) = look.chip;
    let (track, arc, close) = look.ring;
    let dot = div().size(px(DOT)).flex().flex_none().items_center().justify_center().rounded_full().bg(Rgba { a: 0.16, ..tint }).child(icon(glyph, 13., tint));
    let ring = div()
        .id("toast-close")
        .size(px(CLOSE))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .relative()
        .rounded_full()
        .cursor_pointer()
        .child(hover_fill_with(999., look.press.0, look.press.1))
        .child(ui::controls::arc(1., 11., 2., track))
        .children(left.map(|left| ui::controls::arc(left, 11., 2., arc)))
        .child(icon(Icon::Close, 11., close))
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            main.update(cx, |b, _, cx| b.dismiss_toast(serial, cx)).ok();
        });
    card.id("toast")
        .px(px(INSET))
        .flex()
        .items_center()
        .gap(px(GAP))
        .text_size(px(TEXT))
        .text_color(look.text)
        .child(dot)
        .child(div().flex_1().min_w_0().overflow_hidden().line_clamp(MAX_LINES).text_ellipsis().child(toast.text.clone()))
        .when_some(label, |d, label| {
            d.child(
                div()
                    .id("toast-action")
                    .flex_none()
                    .h(px(BUTTON_HEIGHT))
                    .px(px(BUTTON_PAD))
                    .flex()
                    .items_center()
                    .rounded(px(Theme::radius_control(BUTTON_HEIGHT)))
                    .bg(fill)
                    .raised_in(Theme::radius_control(BUTTON_HEIGHT), edge, lit)
                    .cursor_pointer()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(chip_text)
                    .relative()
                    .child(hover_fill_with(Theme::radius_control(BUTTON_HEIGHT), look.press.0, look.press.1))
                    .child(label)
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        main.update(cx, |b, window, cx| b.take_toast_action(Some(serial), window, cx)).ok();
                    }),
            )
        })
        .child(ring)
}

fn shifted(deck: gpui::Div, down: f32) -> gpui::Div {
    deck.top(px(down)).bottom(px(-down))
}

/// An owner's toast reports a download, which is security UI (S29): it draws only from `Secure`.
fn secure_card(toast: &Toast, main: WindowHandle<Browser>) -> gpui::Stateful<gpui::Div> {
    let color = match toast.tone {
        Tone::Info => Secure::muted(),
        Tone::Undo => Secure::accent(),
        Tone::Success => Secure::success(),
        Tone::Warning => Secure::warning(),
    };
    let card = ui::controls::raised_secure_surface(Theme::radius_control(HEIGHT), Elevation::Popover.offset_blur())
        .absolute()
        .top(px(POPOVER_INSET))
        .left(px(POPOVER_INSET))
        .right(px(POPOVER_INSET))
        .bottom(px(POPOVER_INSET));
    let look = Look {
        text: if toast.tone == Tone::Warning { color } else { Secure::text() },
        glyph: (tone_icon(toast.tone).0, color),
        chip: (Secure::control(), Secure::text(), Secure::ring(), Secure::lit()),
        ring: (Secure::hairline(), Secure::accent(), Secure::muted()),
        press: (Secure::hover(), Secure::pressed()),
    };
    pill(card, toast, main, look)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_old_timer_leaves_a_newer_toast_alone() {
        let mut toasts = Toasts::default();
        let first = toasts.show(Tone::Info, "Link copied".into(), None, (None, None), false);
        let second = toasts.show(Tone::Info, "Screenshot saved".into(), Some(Action::Reveal(PathBuf::from("/tmp/a.png"))), (None, None), false);
        assert!(!toasts.fade(first, false) && !toasts.expire(first));
        assert_eq!(toasts.live(None, None, None).map(|t| (t.text.as_ref(), t.closing)), Some(("Screenshot saved", false)));
        assert!(toasts.fade(second, false));
        assert!(toasts.live(None, None, None).is_some_and(|t| t.closing));
        assert!(toasts.expire(second));
        assert!(toasts.live(None, None, None).is_none());
    }

    #[test]
    fn a_cleared_notification_takes_only_its_own_toast_away() {
        let mut toasts = Toasts::default();
        let note = |id: &str| Action::Notification(Box::new((1, "ext".to_owned(), id.to_owned())));
        toasts.show(Tone::Info, "Ext: hi".into(), Some(note("n1")), (None, None), false);
        assert!(!toasts.withdraw(&note("n2")));
        assert!(toasts.live(None, None, None).is_some());
        assert!(toasts.withdraw(&note("n1")));
        assert!(toasts.live(None, None, None).is_none());
    }

    #[test]
    fn a_tab_toast_shows_only_on_its_tab() {
        let (a, b) = (TabKey { private: false, id: 1 }, TabKey { private: false, id: 2 });
        let mut toasts = Toasts::default();
        toasts.show(Tone::Success, "Downloaded “a.pdf”".into(), None, (Some(a), Some((false, 1))), false);
        assert!(toasts.live(None, Some(a), Some((false, 1))).is_some());
        assert!(toasts.live(None, Some(b), None).is_none() && toasts.live(None, None, None).is_none());
        toasts.forget((false, 2));
        assert!(toasts.live(None, Some(a), Some((false, 1))).is_some(), "another profile's wipe leaves it");
        toasts.forget((false, 1));
        assert!(toasts.live(None, Some(a), Some((false, 1))).is_none());
    }

    #[test]
    fn a_download_warning_waits_behind_passing_toasts_until_dismissed() {
        let a = TabKey { private: false, id: 1 };
        let mut toasts = Toasts::default();
        let warning = toasts.show(Tone::Warning, "Downloaded “a.app”".into(), Some(Action::Dismiss), (Some(a), Some((false, 1))), true);
        let copied = toasts.show(Tone::Success, "Link copied".into(), None, (None, None), false);
        assert_eq!(toasts.live(None, Some(a), Some((false, 1))).map(|t| t.serial), Some(copied));
        assert!(toasts.fade(copied, false) && toasts.expire(copied));
        assert!(!toasts.fade(warning, false) && !toasts.expire(warning), "no timer takes a warning away");
        assert_eq!(toasts.live(None, Some(a), Some((false, 1))).map(|t| t.serial), Some(warning));
        assert!(toasts.take(warning).is_some() && toasts.live(None, Some(a), Some((false, 1))).is_none());
    }

    #[test]
    fn a_tab_toast_shows_only_in_its_profiles_space() {
        let a = TabKey { private: false, id: 1 };
        let mut toasts = Toasts::default();
        toasts.show(Tone::Success, "Screenshot saved".into(), None, (Some(a), Some((true, 1))), false);
        assert!(toasts.live(None, Some(a), Some((false, 2))).is_none(), "a private profile's toast never shows over another profile");
        assert!(toasts.live(None, Some(a), Some((true, 1))).is_some());
    }

    #[test]
    fn a_warning_whose_tab_closed_waits_for_its_profiles_space() {
        let a = TabKey { private: false, id: 1 };
        let mut toasts = Toasts::default();
        toasts.show(Tone::Warning, "Download failed".into(), Some(Action::Dismiss), (Some(a), Some((false, 1))), true);
        toasts.release(&[TabKey { private: false, id: 2 }]);
        assert_eq!(toasts.held_tabs(), [a], "another tab's closing leaves it on its tab");
        toasts.release(&[a]);
        assert!(toasts.live(None, None, Some((false, 1))).is_some());
    }

    #[test]
    fn a_warning_without_a_tab_waits_for_its_profiles_space() {
        let mut toasts = Toasts::default();
        toasts.show(Tone::Warning, "Download failed".into(), Some(Action::Dismiss), (None, Some((true, 3))), true);
        assert!(toasts.live(None, None, Some((false, 3))).is_none());
        assert!(toasts.live(None, None, Some((true, 3))).is_some());
    }

    #[test]
    fn a_toast_under_the_pointer_stays() {
        let mut toasts = Toasts::default();
        let serial = toasts.show(Tone::Info, "Tab closed".into(), Some(Action::Undo(1)), (None, None), false);
        toasts.hovered = true;
        assert!(!toasts.fade(serial, toasts.holds(serial, Some(1), None, None)));
        toasts.hovered = false;
        assert!(toasts.fade(serial, toasts.holds(serial, Some(1), None, None)));
    }

    #[test]
    fn a_hidden_toast_is_not_held_by_the_pointer_on_the_stack() {
        let (a, b) = (TabKey { private: false, id: 1 }, TabKey { private: false, id: 2 });
        let mut toasts = Toasts::default();
        toasts.show(Tone::Warning, "Blocked a.exe".into(), None, (None, Some((false, 1))), true);
        let other_tab = toasts.show(Tone::Info, "Copied".into(), None, (Some(b), Some((false, 1))), false);
        toasts.hovered = true;
        assert!(!toasts.holds(other_tab, None, Some(a), Some((false, 1))), "the front card is the held warning");
        assert!(toasts.holds(other_tab, None, Some(b), Some((false, 1))));
        assert!(toasts.fade(other_tab, toasts.holds(other_tab, None, Some(a), Some((false, 1)))));
    }

    #[test]
    fn a_card_behind_the_front_one_takes_its_own_action() {
        let a = TabKey { private: false, id: 1 };
        let mut toasts = Toasts::default();
        let warning = toasts.show(Tone::Warning, "Blocked a.exe".into(), Some(Action::Dismiss), (Some(a), Some((false, 1))), true);
        let undo = toasts.show(Tone::Info, "Tab closed".into(), Some(Action::Undo(4)), (None, None), false);
        let seen = (Some(4), Some(a), Some((false, 1)));
        assert_eq!(toasts.take_shown(Some(warning), seen.0, seen.1, seen.2).map(|t| t.serial), Some(warning));
        assert_eq!(toasts.live(seen.0, seen.1, seen.2).map(|t| t.serial), Some(undo), "the front toast stays");
        assert!(toasts.take_shown(Some(99), seen.0, seen.1, seen.2).is_none(), "a toast not on screen does nothing");
        assert_eq!(toasts.take_shown(None, seen.0, seen.1, seen.2).map(|t| t.serial), Some(undo), "no serial takes the front one");
    }

    #[test]
    fn undo_shows_only_while_its_entry_is_the_newest() {
        let mut toasts = Toasts::default();
        toasts.show(Tone::Info, "Tab closed".into(), Some(Action::Undo(7)), (None, None), false);
        assert!(toasts.live(Some(7), None, None).is_some());
        assert!(toasts.live(Some(8), None, None).is_none());
        assert!(toasts.live(None, None, None).is_none());
        toasts.show(Tone::Warning, "Could not save to Reading List".into(), None, (None, None), false);
        assert_eq!(toasts.live(None, None, None).map(|t| t.tone), Some(Tone::Warning));
    }

    #[test]
    fn undo_sort_goes_with_its_toast() {
        let store = store::Store::open_in_memory().unwrap();
        let profile = store.create_profile("P", "uuid", false).unwrap();
        let space = store.create_space(profile.id, "S", "").unwrap();
        let record = browser_core::cleanup::apply(&store, space.id, &browser_core::cleanup::plan(&[], &[], |t| t.url.clone())).unwrap();
        let mut toasts = Toasts::default();
        let serial =
            toasts.show(Tone::Info, "Sorted 2 tabs into groups".into(), Some(Action::UndoSort(Box::new((false, record.clone())))), (None, None), false);
        assert!(matches!(toasts.live(None, None, None).and_then(|t| t.action.as_ref()), Some(Action::UndoSort(_))));
        assert!(toasts.expire(serial) && toasts.live(None, None, None).is_none());
        toasts.show(Tone::Info, "Sorted 2 tabs into groups".into(), Some(Action::UndoSort(Box::new((false, record)))), (None, None), false);
        toasts.show(Tone::Info, "Link copied".into(), None, (None, None), false);
        assert!(toasts.live(None, None, None).is_some_and(|t| t.action.is_none()), "a newer toast takes the undo with the old one");
    }

    #[test]
    fn held_warnings_stack_behind_the_passing_toast() {
        let (a, b) = (TabKey { private: false, id: 1 }, TabKey { private: false, id: 2 });
        let mut toasts = Toasts::default();
        let mine = toasts.show(Tone::Warning, "Blocked a.exe".into(), None, (Some(a), Some((false, 1))), true);
        toasts.show(Tone::Warning, "Blocked b.exe".into(), None, (Some(b), Some((false, 1))), true);
        let passing = toasts.show(Tone::Info, "Link copied".into(), None, (None, None), false);
        let serials = |t: &Toasts| t.stack(None, Some(a), Some((false, 1))).iter().map(|t| t.serial).collect::<Vec<_>>();
        assert_eq!(serials(&toasts), [passing, mine], "another tab's warning stays out of the stack");
        for n in 0..STACK_SHOWN {
            toasts.show(Tone::Warning, format!("Blocked {n}.exe").into(), None, (None, Some((false, 1))), true);
        }
        assert_eq!(serials(&toasts).len(), STACK_SHOWN);
        assert_eq!(
            toasts.stack(None, Some(b), Some((false, 2))).iter().map(|t| t.serial).collect::<Vec<_>>(),
            [passing],
            "another profile's warnings stay out"
        );
    }
}
