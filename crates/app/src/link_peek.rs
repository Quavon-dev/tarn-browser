// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::rc::Rc;
use std::time::Instant;

use browser_core::https_page::{Failure, HttpsPage, Upgrade};
use browser_core::tabs::Opened;
use engine::{Event, Host, PromptKind, WebView};
use futures::StreamExt;
use futures::channel::mpsc;
use gpui::{
    AppContext, Bounds, Context, CursorStyle, DragMoveEvent, Empty, FocusHandle, FontWeight, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, Pixels, Point, Render, SharedString, Size, StatefulInteractiveElement, Styled, Subscription, WeakEntity, Window, WindowHandle, actions, div,
    point, prelude::FluentBuilder, px, size,
};
use store::{Id, TabKind};
use ui::controls::{button, icon_button, open_movable_popup, tooltip};
use ui::icon::Icon;
use ui::motion::{EXIT, POPUP_TRAVEL, pop_in, pop_out, progress};
use ui::text::OneLine;
use ui::text::bounded_title;
use ui::theme::{Secure, TEXT, TEXT_SMALL, TOOLBAR_HEIGHT, Theme};
use url::Url;

use browser_core::assistant::commands::SUMMARIZE;
use browser_core::assistant::{Origin, Pill};

use crate::browser::{Browser, Home, SpaceRef, TabKey, page_corner};
use crate::prefs::Pref;

actions!(tarn, [OpenInTarn]);

const MAX_WIDTH: f32 = 1100.;
/// The mini window's card at most, for a link from another app.
const MINI: (f32, f32) = (880., 640.);
const MARGIN: f32 = 80.;
const MIN_CARD: (f32, f32) = (320., 240.);
pub(crate) const HEADER: f32 = 44.;
pub(crate) const PAD: f32 = 8.;
/// Room around the card for its own shadow; the window has none.
pub(crate) const SHADOW: f32 = 24.;

/// Where the page sits in the peek window: x, y, width and height.
pub(crate) type Frame = (f64, f64, f64, f64);

/// A link opened over the page in its own web view, in the opener's profile and data store; or a
/// link from another app in a mini window of its own, in the space it would open in as a tab.
#[derive(Default)]
pub struct LinkPeek {
    pub(crate) window: Option<WindowHandle<LinkPeekWindow>>,
    /// The closed card while it fades out, so it still goes with its browser.
    pub(crate) leaving: Option<WindowHandle<LinkPeekWindow>>,
    pub(crate) view: Option<Rc<WebView>>,
    host: Option<Host>,
    page: (f64, f64, f64, f64),
    profile: Option<(bool, Id)>,
    /// The store of the space it was opened from or belongs to, when that keeps its own.
    store: Option<String>,
    /// The origin the peeked link was judged from, which also judges the peek's first load (S10).
    opener: Option<Url>,
    web_engine: Option<store::WebEngine>,
    generation: u64,
    url: Option<Url>,
    /// Whether `url` is the user's own first load (`nav_policy::app_link_typed`), until a page commits.
    typed: bool,
    /// Whether the header offers Summarise for the page now (`Browser::peek_summary_origin`),
    /// judged again on each of the peek's events.
    pub(crate) summary: bool,
    title: String,
    /// Why the page's last request was refused, shown in place of its title until a page commits.
    notice: Option<String>,
    /// The space a mini window's page moves to; `None` for a peek.
    space: Option<Id>,
    _escape: Option<engine::menu::EventMonitor>,
}

/// The peek window's frame over the main window's page area (right of a `left` wide sidebar), and
/// where its web view sits inside it.
fn layout(main: Bounds<Pixels>, left: f32) -> (Bounds<Pixels>, Frame) {
    let main = Bounds::new(point(main.origin.x + px(left), main.origin.y), size(main.size.width - px(left), main.size.height));
    let (w, h) = (f32::from(main.size.width), f32::from(main.size.height));
    let card_w = (w - 2. * MARGIN).clamp(320., MAX_WIDTH);
    let card_h = (h - TOOLBAR_HEIGHT - MARGIN / 2.).max(240.);
    card_frame(point(main.origin.x + px((w - card_w) / 2.), main.origin.y + px(TOOLBAR_HEIGHT)), card_w, card_h)
}

/// The mini window's frame, centred on the part of the screen a window may cover.
pub(crate) fn mini_layout(screen: Bounds<Pixels>) -> (Bounds<Pixels>, Frame) {
    let (w, h) = (f32::from(screen.size.width), f32::from(screen.size.height));
    let (card_w, card_h) = (MINI.0.min(w - 2. * MARGIN).max(320.), MINI.1.min(h - MARGIN).max(240.));
    card_frame(point(screen.origin.x + px((w - card_w) / 2.), screen.origin.y + px((h - card_h) / 2.)), card_w, card_h)
}

/// The window around a `card_w` by `card_h` card at `card`, with room for its shadow.
fn card_frame(card: Point<Pixels>, card_w: f32, card_h: f32) -> (Bounds<Pixels>, Frame) {
    let bounds = Bounds::new(point(card.x - px(SHADOW), card.y - px(SHADOW / 2.)), size(px(card_w + 2. * SHADOW), px(card_h + 1.5 * SHADOW)));
    (bounds, page_frame(bounds.size))
}

fn page_frame(window: Size<Pixels>) -> Frame {
    let (w, h) = (f32::from(window.width), f32::from(window.height));
    let page = (SHADOW + PAD, SHADOW / 2. + HEADER, w - 2. * SHADOW - 2. * PAD, h - 1.5 * SHADOW - HEADER - PAD);
    (page.0.into(), page.1.into(), page.2.into(), page.3.into())
}

/// The window size a resize that started at `from` with the window `start` big reaches at
/// `to`, along the axes that `edges` (right, bottom) name: at most `max` unless it started larger,
/// and never below the smallest card or the start, whichever is smaller.
fn resized(start: Size<Pixels>, from: Point<Pixels>, to: Point<Pixels>, (right, bottom): (bool, bool), max: Size<Pixels>) -> Size<Pixels> {
    let min = size(px(MIN_CARD.0 + 2. * SHADOW).min(start.width), px(MIN_CARD.1 + 1.5 * SHADOW).min(start.height));
    let width = if right { (start.width + to.x - from.x).min(max.width.max(start.width)).max(min.width) } else { start.width };
    let height = if bottom { (start.height + to.y - from.y).min(max.height.max(start.height)).max(min.height) } else { start.height };
    size(width, height)
}

impl LinkPeek {
    /// The page shown, or the link asked for while none has committed yet.
    pub(crate) fn page_url(&self) -> Option<Url> {
        self.view.as_ref().and_then(|v| v.url()).or_else(|| self.url.clone())
    }

    pub(crate) fn mini_window(&self) -> bool {
        self.space.is_some()
    }

    pub(crate) fn set_dark(&self, dark: bool) {
        if let Some(view) = &self.view {
            view.set_dark(dark);
        }
    }
}

impl Browser {
    fn sidebar_inset(&self) -> f32 {
        (self.sidebar_width + crate::sidebar::inset()) * self.sidebar_shown()
    }

    pub fn open_link_peek(&mut self, opener: TabKey, url: Url, from: Option<Url>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(profile_id) = self.profile_of(opener) else { return };
        // Only WebKit views peek links, so an opener with an engine of its own ran in WebKit.
        let web_engine = self.model.tab(opener).and_then(|t| t.web_engine).map(|_| store::WebEngine::WebKit);
        let peek = LinkPeek { opener: from, profile: Some((opener.private, profile_id)), web_engine, store: self.space_store(opener), ..Default::default() };
        let (bounds, page) = layout(window.bounds(), self.sidebar_inset());
        self.show_link_peek(peek, (url, false), bounds, page, window, cx);
    }

    /// Shows a link from another app in a mini window, in the space a routing rule names for it or
    /// the current one, which is where it would open as a tab; false, showing nothing, while one
    /// already shows a page or when the tab would open in Chromium, since the mini window is WebKit.
    pub(crate) fn open_mini_window(&mut self, url: &Url, typed: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let ix = self.routed_space(url).unwrap_or(self.model.space_ix);
        let (Some(space), Some(display)) = (self.model.spaces.get(ix), window.display(cx)) else { return false };
        let (private, profile_id, space_id) = (space.private, space.space.profile_id, space.space.id);
        let store = space.space.data_store_uuid.clone();
        if self.link_peek.mini_window() {
            return false;
        }
        #[cfg(feature = "chromium")]
        if !private && store.is_none() && self.web_engine_in(private, profile_id, self.saved.web_engine, Some(url)) == store::WebEngine::Chromium {
            return false;
        }
        let peek = LinkPeek { profile: Some((private, profile_id)), space: Some(space_id), web_engine: self.saved.web_engine, store, ..Default::default() };
        let (bounds, page) = mini_layout(crate::shared::usable_bounds(&*display));
        self.show_link_peek(peek, (url.clone(), typed), bounds, page, window, cx);
        true
    }

    fn show_link_peek(&mut self, peek: LinkPeek, link: (Url, bool), bounds: Bounds<Pixels>, page: Frame, window: &mut Window, cx: &mut Context<Self>) {
        let Some((private, profile_id)) = peek.profile else { return };
        if self.link_peek.view.is_some() {
            // The open peek's page would judge the new link's redirects (S10), so it gets a view of its own.
            self.close_link_peek(cx);
        }
        let (space, store) = (peek.space, peek.store.clone());
        let mini = space.is_some();
        let LinkPeek { window: pending, leaving, .. } = std::mem::take(&mut self.link_peek);
        self.link_peek = LinkPeek { window: pending, leaving, ..peek };
        let display = window.display(cx).map(|d| d.id());
        let reduce = self.pref(Pref::ReduceMotion);
        let browser = cx.entity().downgrade();
        // The new window renders from the browser at once, so it must open after this update ends.
        cx.defer(move |cx| {
            let inset = [SHADOW / 2., SHADOW, SHADOW, SHADOW];
            let (handle, popup) = open_movable_popup(cx, bounds, display, inset, Theme::radius_panel(), |window, cx| {
                LinkPeekWindow::new(browser.clone(), reduce, mini, window, cx)
            });
            let attached = match (handle, popup) {
                (Some(handle), Some(popup)) => {
                    browser.update(cx, |b, cx| b.attach_link_peek(handle, &popup, (private, profile_id, store.as_deref()), link, page, cx)).unwrap_or(false)
                }
                (handle, _) => {
                    handle.into_iter().for_each(|h| drop(h.update(cx, |_, window, _| window.remove_window())));
                    false
                }
            };
            if !attached {
                // Unless a newer request took its place, a mini window that never opened stops counting as open.
                browser.update(cx, |b, _| b.link_peek.space = b.link_peek.space.filter(|s| b.link_peek.view.is_some() || Some(*s) != space)).ok();
            } else if mini && let Some(handle) = handle {
                // Windows keeps a new window behind the app in front unless it is activated this way.
                handle.update(cx, |_, window, _| window.activate_window()).ok();
            }
        });
    }

    fn attach_link_peek(
        &mut self,
        handle: WindowHandle<LinkPeekWindow>,
        popup: &Host,
        home: Home,
        (url, typed): (Url, bool),
        page: (f64, f64, f64, f64),
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((generation, view)) = self.peek_view(popup, home, &url, typed, page) else {
            cx.defer(move |cx| drop(handle.update(cx, |_, window, _| window.remove_window())));
            return false;
        };
        // A second peek asked for before the first one's window opened replaces it.
        if let Some(old) = self.link_peek.window.take() {
            cx.defer(move |cx| drop(old.update(cx, |_, window, _| window.remove_window())));
        }
        let (tx, mut rx) = mpsc::unbounded();
        self.link_peek._escape = popup.on_escape(move || drop(tx.unbounded_send(())));
        cx.spawn(async move |this, cx| {
            if rx.next().await.is_some() {
                this.update(cx, |b, cx| b.close_link_peek(cx)).ok();
            }
        })
        .detach();
        self.link_peek = LinkPeek {
            window: Some(handle),
            view: Some(Rc::new(view)),
            host: Some(popup.clone()),
            page,
            url: Some(url),
            typed,
            generation,
            ..std::mem::take(&mut self.link_peek)
        };
        cx.notify();
        true
    }

    /// `typed` loads the first page as the user's own, as a tab does for `nav_policy::app_link_typed`.
    fn peek_view(&mut self, popup: &Host, home: Home, url: &Url, typed: bool, (x, y, w, h): Frame) -> Option<(u64, WebView)> {
        let (generation, sink) = self.peek_sink();
        let view = self.web_view(popup, home, url.as_str(), sink)?;
        view.set_corner_radius(page_corner());
        view.set_dark(crate::themes::pages_dark());
        view.set_passkeys(self.pref(Pref::Passkeys) && self.model.agent_profile.is_none());
        view.set_frame(x, y, w, h);
        view.set_visible(true);
        if typed {
            view.load(url);
        } else {
            view.load_link(url, self.link_peek.opener.as_ref());
        }
        view.focus();
        Some((generation, view))
    }

    pub(crate) fn sync_peek_inspectable(&self) {
        if let Some(view) = &self.link_peek.view {
            let (private, profile) = self.link_peek.profile.map_or((false, None), |(p, id)| (p, Some(id)));
            view.set_inspectable(self.inspectable_in(private, profile, view.committed_url().as_ref()));
        }
    }

    /// The peek may be inspected only from its own window and at its committed page.
    pub(crate) fn peek_inspector(&self, id: gpui::WindowId) -> Option<Rc<WebView>> {
        let peek = &self.link_peek;
        peek.window.filter(|w| w.window_id() == id)?;
        let (private, profile) = peek.profile?;
        peek.view.as_ref().filter(|view| self.inspectable_in(private, Some(profile), view.committed_url().as_ref())).cloned()
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn focused_peek_inspector(&self) -> Option<Option<Rc<WebView>>> {
        self.link_peek.host.as_ref().filter(|host| host.holds_key())?;
        Some(self.link_peek.window.and_then(|w| self.peek_inspector(w.window_id())))
    }

    pub(crate) fn on_peek_event(&mut self, generation: u64, event: Event, window: &mut Window, cx: &mut Context<Self>) {
        if generation != self.link_peek.generation {
            self.on_auth_event(generation, &event, cx);
            return;
        }
        if matches!(event, Event::Committed { .. }) {
            self.link_peek.notice = None;
        }
        match event {
            Event::Committed { url, title, .. } | Event::Finished { url, title, .. } => {
                self.sync_peek_inspectable();
                // From here on the peek's own page judges what it loads, also after a rebuild.
                self.link_peek.opener = Some(url.clone());
                self.link_peek.url = Some(url);
                self.link_peek.typed = false;
                self.link_peek.title = title;
            }
            Event::TitleChanged(title) => self.link_peek.title = title,
            Event::UrlChanged { url, .. } => self.link_peek.url = Some(url),
            Event::Closed => self.close_link_peek(cx),
            Event::OnlyDownloaded => {
                if let Some(((private, profile), message)) = self.link_peek.profile.zip(self.link_peek.notice.take()) {
                    self.core.downloads.unbounded_send((private, profile, Event::DownloadFailed { id: None, message })).ok();
                }
                self.close_link_peek(cx);
            }
            // A page dialog needs the tab's prompt card and origin chip, so a peek over this
            // window's page moves into a tab first. A mini window or a burner would need the page to
            // raise a window or replace a tab on its own, so there the prompt declines when dropped.
            Event::Prompt(prompt)
                if matches!(prompt.kind, PromptKind::Alert | PromptKind::Confirm | PromptKind::Text { .. })
                    && self.link_peek.space.is_none()
                    && !self.model.burner_shown() =>
            {
                if let Some(key) = self.move_link_peek_to_tab(window, cx) {
                    self.queue_prompt(key, prompt, window, cx);
                }
            }
            Event::OpenTab { url, from, .. } if !self.model.burner_shown() && self.model.agent_profile.is_none() => self.peek_link_tab(&url, from, cx),
            Event::PeekLink(url, from) | Event::OpenTab { url, from, .. } => {
                self.link_peek.opener = from;
                if let Some(view) = &self.link_peek.view {
                    view.load_link(&url, None);
                }
            }
            Event::Blocked { url, category: Some(category), .. } if category.warns() => {
                if let Some(key) = self.peek_to_tab(&url, window, cx) {
                    self.show_blocked(key, url, category);
                }
            }
            // A mini window's link that only HTTPS may open loads again in its tab, where a refusal or
            // failed upgrade shows the HTTPS page.
            Event::HttpsRefused(url) if self.link_peek.space.is_some() && self.refused_in_peek(&url) => {
                self.peek_to_tab(&url, window, cx);
            }
            Event::Blocked { url, message, category: None }
                if self.link_peek.space.is_some() && message == engine::nav_policy::HTTPS_ONLY_BLOCKED && self.refused_in_peek(&url) =>
            {
                self.peek_to_tab(&url, window, cx);
            }
            Event::Failed { url: Some(url), code, message } if self.link_peek.space.is_some() => {
                let level = self.peek_level(&url);
                let asked = self.link_peek.url.clone().filter(|a| Upgrade::asked(a).failed(&url, level, Failure::from_code(code as i64), &message).is_some());
                if let Some(asked) = asked {
                    self.peek_to_tab(&asked, window, cx);
                }
            }
            Event::Blocked { message, .. } | Event::DownloadFailed { id: None, message } if !message.is_empty() => self.link_peek.notice = Some(message),
            Event::PopupBlocked(url) => self.link_peek.notice = Some(engine::nav_policy::popup_blocked_notice(url.as_ref())),
            Event::ShieldLevelChanged(url) | Event::RebuildForLink(url) => {
                let store = self.link_peek.store.clone();
                if let (Some(host), Some((private, profile_id))) = (self.link_peek.host.clone(), self.link_peek.profile)
                    && let Some((generation, view)) = self.peek_view(&host, (private, profile_id, store.as_deref()), &url, false, self.link_peek.page)
                {
                    self.link_peek.view = Some(Rc::new(view));
                    self.link_peek.generation = generation;
                }
            }
            _ => {}
        }
        self.link_peek.summary = self.peek_summary_origin().is_some();
        cx.notify();
    }

    /// A link of the peeked page the user asked to open in a tab: behind the page the window shows,
    /// or for a mini window in the space its page moves to.
    fn peek_link_tab(&mut self, url: &Url, from: Option<Url>, cx: &mut Context<Self>) {
        let current = self.model.current_space().filter(|s| Some((s.private, s.space.profile_id)) == self.link_peek.profile).map(|s| s.space.id);
        let (engine, mini, active) = (self.link_peek.web_engine, self.link_peek.space, self.model.active);
        let Some((private, _)) = self.link_peek.profile else { return };
        let key = if let Some(space) = mini.filter(|space| current != Some(*space)) {
            let Ok(tab) = self.store(private).create_tab(space, TabKind::Ephemeral, None, url.as_str(), "") else { return };
            // A Chromium view of another profile would take the engine's filter and exceptions from the tabs on screen.
            let engine = if current.is_none() { Some(store::WebEngine::WebKit) } else { engine };
            self.store(private).set_tab_web_engine(tab.id, engine).ok();
            Some(TabKey { private, id: tab.id })
        } else {
            let opened = active.filter(|_| mini.is_none()).map_or(Opened::Typed, Opened::Link);
            current.and_then(|_| self.model.open_tab(&self.core, url.as_str(), engine, opened, self.tab_placement))
        };
        let Some(key) = key else { return };
        if let Some(active) = active {
            self.model.note_opener(key, active);
        }
        self.reload_space();
        self.link_loads.insert(key, from.clone());
        if let Some(view) = self.create_view(key, url.as_str(), cx) {
            view.set_visible(false);
            view.load_link(url, from.as_ref());
        }
        Self::sync_other_windows(cx);
    }

    /// The peek's profile and kind with its page's level, and that page, where its Summarise is
    /// offered: a peek over this window's page, not a mini window (S39).
    pub(crate) fn peek_summary_origin(&self) -> Option<(Origin, Url)> {
        let url = self.link_peek.view.as_ref().filter(|_| !self.link_peek.mini_window()).and_then(|v| v.url())?;
        let (_, profile) = self.link_peek.profile.filter(|(private, _)| !private)?;
        let (window, _) = self.assistant_origin().filter(|(o, _)| o.profile == profile && browser_core::assistant::allowed(*o))?;
        let origin = Origin { level: self.peek_level(&url), ..window };
        browser_core::ai_features::summary_offered(&self.core.disk, origin, &url).then_some((origin, url))
    }

    /// Summarise in a link peek: reads the page it shows, in its isolated world, for the chat.
    pub(crate) fn summarise_peek(&mut self) {
        let (Some((origin, url)), Some(view)) = (self.peek_summary_origin(), self.link_peek.view.clone()) else { return };
        let (events, generation, title, page) = (self.events.clone(), self.link_peek.generation, self.link_peek.title.clone(), url.to_string());
        view.page_text(&url, browser_core::assistant::MAX_PILL_BYTES, move |read, text| {
            if browser_core::assistant::read_here(&read, Some(&page)) {
                events.unbounded_send(crate::browser::Msg::PeekSummary(generation, origin, Pill::Page { url: page.clone(), title: title.clone(), text })).ok();
            }
        });
    }

    /// Opens the chat with the peeked page as a pill and runs Summarize on it, while the same peek
    /// still shows that page and still offers Summarise.
    pub(crate) fn peek_summary(&mut self, generation: u64, origin: Origin, pill: Pill, window: &mut Window, cx: &mut Context<Self>) {
        let Pill::Page { url, .. } = &pill else { return };
        let shown = self.peek_summary_origin().filter(|_| generation == self.link_peek.generation).map(|(_, u)| u.to_string());
        if !browser_core::assistant::read_here(url, shown.as_deref()) {
            return;
        }
        self.summarise_in_chat(origin, pill, window, cx);
    }

    pub(crate) fn peek_level(&self, url: &Url) -> shield::ShieldLevel {
        self.link_peek.profile.and_then(|(private, p)| self.core.level(private, p, Some(url))).unwrap_or(shield::ShieldLevel::Lockdown)
    }

    fn refused_in_peek(&self, url: &Url) -> bool {
        HttpsPage::refused(url, self.peek_level(url)).is_some()
    }

    /// A peek has no page to warn over: the tab under it, or for a mini window a new tab of its own
    /// space that loads `url`, shows what it needs.
    fn peek_to_tab(&mut self, url: &Url, window: &mut Window, cx: &mut Context<Self>) -> Option<TabKey> {
        let mini = self.link_peek.space.is_some();
        let typed = self.link_peek.typed && self.link_peek.url.as_ref() == Some(url);
        let home = mini && self.switch_to_mini_space(window, cx);
        if home {
            window.activate_window();
        }
        self.close_link_peek(cx);
        match (mini, home) {
            (false, _) => self.model.active,
            (true, true) => self.open_link_tab(url, typed, window, cx),
            (true, false) => None,
        }
    }

    /// Gives the peek's page the warning `check_blocked` gives a tab's, through its own `Blocked` event.
    pub(crate) fn check_link_peek_blocked(&self) {
        let Some((url, profile)) = self.link_peek.view.as_ref().and_then(|v| v.url()).zip(self.link_peek.profile) else { return };
        let Some(category) = self.warning_for(&url, profile) else { return };
        let blocked = Event::Blocked { url, message: String::new(), category: Some(category) };
        drop(self.events.unbounded_send(crate::browser::Msg::Peek(self.link_peek.generation, blocked)));
    }

    /// Moves the peeked page, with its history, into a new tab of the current space, or of the
    /// space a mini window's page belongs to.
    pub fn link_peek_to_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.move_link_peek_to_tab(window, cx);
    }

    /// As `link_peek_to_tab`; the new tab's key when the page itself moved.
    fn move_link_peek_to_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<TabKey> {
        if self.link_peek.space.is_some() {
            self.switch_to_mini_space(window, cx);
            window.activate_window();
        }
        if self.model.burner_shown() {
            let url = self.link_peek.url.clone();
            self.close_link_peek(cx);
            url.into_iter().for_each(|url| self.navigate(&url, window, cx));
            return None;
        }
        let store = self.link_peek.store.clone();
        let target = self.model.current_space().filter(|s| s.space.data_store_uuid == store).map(|s| (s.private, s.space.profile_id, s.space.id));
        let view = self.link_peek.view.take().and_then(|v| Rc::try_unwrap(v).ok());
        let url = view.as_ref().and_then(|v| v.url()).or(self.link_peek.url.clone());
        let title = self.link_peek.title.clone();
        let space = target.filter(|(private, profile, _)| Some((*private, *profile)) == self.link_peek.profile);
        let web_engine = self.link_peek.web_engine;
        self.close_link_peek(cx);
        let (Some(view), Some(host), Some(url), Some((private, _, space_id))) = (view, self.host.clone(), url, space) else { return None };
        let tab = self.store(private).create_tab(space_id, TabKind::Ephemeral, None, url.as_str(), &title).ok()?;
        self.store(private).set_tab_web_engine(tab.id, web_engine).ok();
        let key = TabKey { private, id: tab.id };
        let view = view.rehost(&host, self.sink(key));
        self.view_prefs(key, &view, cx);
        self.views.insert(key, Rc::new(view));
        self.pages.entry(key).or_default().store = store;
        self.sync_inspectable(key);
        self.attach_tarn(key);
        self.reload_space();
        self.activate(key, window, cx);
        Some(key)
    }

    /// Closes the peek or mini window of `profile`, whose data is about to go.
    pub(crate) fn close_link_peek_of(&mut self, profile: (bool, Id), cx: &mut Context<Self>) {
        if self.link_peek.profile == Some(profile) {
            self.close_link_peek(cx);
        }
    }

    /// Closes a mini window whose space no longer exists, and a peek whose store no space of its
    /// profile uses any more.
    pub(crate) fn close_orphan_peek(&mut self, cx: &mut Context<Self>) {
        let peek = &self.link_peek;
        let home = |s: &SpaceRef| {
            Some((s.private, s.space.profile_id)) == peek.profile && s.space.data_store_uuid == peek.store && peek.space.is_none_or(|id| s.space.id == id)
        };
        if peek.profile.is_some() && !self.model.spaces.iter().any(home) {
            self.close_link_peek(cx);
        }
    }

    /// Switches to the space a mini window's page belongs to; false when it no longer exists.
    fn switch_to_mini_space(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let profile = self.link_peek.profile;
        let home =
            self.link_peek.space.and_then(|id| self.model.spaces.iter().position(|s| s.space.id == id && Some((s.private, s.space.profile_id)) == profile));
        if let Some(ix) = home.filter(|ix| *ix != self.model.space_ix) {
            self.switch_space(ix, window, cx);
        }
        home.is_some()
    }

    /// The card fades out with its page, unless motion is reduced, the peek is private or its page
    /// moved to a tab; the keyboard returns to the main window at once.
    pub fn close_link_peek(&mut self, cx: &mut Context<Self>) {
        let peek = std::mem::take(&mut self.link_peek);
        self.link_peek.leaving = peek.leaving;
        let instant = self.pref(Pref::ReduceMotion) || peek.profile.is_some_and(|(private, _)| private);
        if let Some(handle) = peek.window {
            let leaving = peek.view.filter(|_| !instant).zip(peek.host.clone()).map(|(view, host)| (view, host, peek.page));
            let older = if leaving.is_some() { self.link_peek.leaving.replace(handle) } else { None };
            cx.defer(move |cx| {
                if let Some(older) = older {
                    older.update(cx, |_, window, _| window.remove_window()).ok();
                }
                drop(handle.update(cx, |card, window, cx| card.leave(leaving, window, cx)))
            });
        }
        if let Some(main) = self.peek.main.filter(|_| peek.host.as_ref().is_some_and(Host::holds_key)) {
            cx.defer(move |cx| drop(main.update(cx, |_, window, _| window.activate_window())));
        }
        if let Some(view) = self.active_view() {
            view.focus();
        }
        cx.notify();
    }
}

pub struct LinkPeekWindow {
    browser: WeakEntity<Browser>,
    reduce: bool,
    mini: bool,
    focus: FocusHandle,
    /// What the header showed, kept while the card fades out.
    header: (Option<String>, bool, String),
    /// Whether the header offers Summarise (S39).
    summary: bool,
    /// The page, its frame and since when, while the card fades out with it.
    leaving: Option<(Rc<WebView>, Frame, Instant)>,
    resizing: Option<(Point<Pixels>, Size<Pixels>)>,
    host: Option<Host>,
    _subscriptions: Vec<Subscription>,
}

#[derive(Clone)]
struct PeekResize(bool, bool);

impl Render for PeekResize {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

impl LinkPeekWindow {
    fn new(browser: WeakEntity<Browser>, reduce: bool, mini: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus);
        let closes = (!mini).then(|| {
            cx.observe_window_activation(window, |this, window, cx| {
                let peek = window.window_handle().window_id();
                if !window.is_window_active() {
                    // A peek already closing, or replaced by a newer one, leaves the open one alone.
                    this.browser
                        .update(cx, |b, cx| {
                            if b.link_peek.window.is_some_and(|w| w.window_id() == peek) {
                                b.close_link_peek(cx);
                            }
                        })
                        .ok();
                }
            })
        });
        // A system close, such as Alt+F4, would otherwise remove the window behind the browser's back.
        let weak = browser.clone();
        window.on_window_should_close(cx, move |window, cx| {
            let peek = window.window_handle().window_id();
            let current = weak.update(cx, |b, cx| {
                let current = b.link_peek.window.is_some_and(|w| w.window_id() == peek);
                if current {
                    b.close_link_peek(cx);
                }
                current
            });
            !current.unwrap_or(false)
        });
        let resized = cx.observe_window_bounds(window, |this, window, cx| {
            let peek = window.window_handle().window_id();
            let page = page_frame(window.viewport_size());
            this.browser
                .update(cx, |b, _| {
                    if b.link_peek.window.is_some_and(|w| w.window_id() == peek) && b.link_peek.page != page {
                        b.link_peek.page = page;
                        if let Some(view) = &b.link_peek.view {
                            view.set_frame(page.0, page.1, page.2, page.3);
                        }
                    }
                })
                .ok();
        });
        #[cfg(target_os = "macos")]
        let activation = cx.observe_window_activation(window, |_, window, cx| {
            cx.refresh_windows();
            cx.on_next_frame(window, |_, _, cx| cx.refresh_windows());
        });
        let subscriptions = closes.into_iter().chain([resized]).chain(browser.upgrade().map(|b| cx.observe(&b, |_, _, cx| cx.notify())));
        #[cfg(target_os = "macos")]
        let subscriptions = subscriptions.chain([activation]);
        let subscriptions = subscriptions.collect();
        let host = Host::from_window(window);
        LinkPeekWindow {
            browser,
            reduce,
            mini,
            focus,
            header: Default::default(),
            summary: false,
            leaving: None,
            resizing: None,
            host,
            _subscriptions: subscriptions,
        }
    }

    fn resize_to(&mut self, to: Point<Pixels>, edges: (bool, bool), window: &Window, cx: &mut Context<Self>) {
        let (Some((from, start)), Some(host)) = (self.resizing, self.host.clone()) else { return };
        let max = window.display(cx).map_or(size(Pixels::MAX, Pixels::MAX), |display| {
            let (screen, at) = (crate::shared::usable_bounds(&*display), window.bounds().origin);
            size(screen.right() - at.x, screen.bottom() - at.y)
        });
        let target = resized(start, from, to, edges, max);
        cx.spawn(async move |this, _| {
            if this.upgrade().is_some() {
                host.resize_keeping_top(f32::from(target.width).into(), f32::from(target.height).into());
            }
        })
        .detach();
    }

    fn resize_edge(&self, id: &'static str, edges: (bool, bool), cursor: CursorStyle, cx: &mut Context<Self>) -> impl IntoElement {
        let edge = div().id(id).absolute().cursor(cursor);
        let edge = match edges {
            (true, false) => edge.top(px(SHADOW / 2. + HEADER)).bottom(px(SHADOW + 2. * PAD)).right(px(SHADOW)).w(px(PAD)),
            (false, true) => edge.left(px(SHADOW + 2. * PAD)).right(px(SHADOW + 2. * PAD)).bottom(px(SHADOW)).h(px(PAD)),
            _ => edge.right(px(SHADOW)).bottom(px(SHADOW)).size(px(2. * PAD)),
        };
        edge.on_mouse_down(MouseButton::Left, cx.listener(|this, e: &MouseDownEvent, window, _| this.resizing = Some((e.position, window.viewport_size()))))
            .on_drag(PeekResize(edges.0, edges.1), |d, _, _, cx| cx.new(|_| d.clone()))
    }

    fn move_to_tab(&mut self, cx: &mut Context<Self>) {
        self.with_main(cx, |b, w, cx| b.link_peek_to_tab(w, cx));
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self.browser.update(cx, |b, cx| b.close_link_peek(cx)).ok();
    }

    /// Fades the card out over its page, which stays until the window goes; without a page the
    /// window goes at once, so no empty card shows.
    fn leave(&mut self, leaving: Option<(Rc<WebView>, Host, Frame)>, window: &mut Window, cx: &mut Context<Self>) {
        let Some((view, host, page)) = leaving else { return window.remove_window() };
        host.ignore_mouse();
        self.leaving = Some((view, page, Instant::now()));
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(EXIT).await;
            this.update_in(cx, |card, window, _| {
                card.leaving = None;
                window.remove_window();
            })
            .ok();
        })
        .detach();
    }

    fn with_main(&self, cx: &mut Context<Self>, run: impl FnOnce(&mut Browser, &mut Window, &mut Context<Browser>) + 'static) {
        let Some(main) = self.browser.upgrade().and_then(|b| b.read(cx).peek.main) else { return };
        cx.defer(move |cx| drop(main.update(cx, run)));
    }
}

impl Render for LinkPeekWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(browser) = self.browser.upgrade() else { return div().into_any_element() };
        let exit = self.leaving.as_ref().map(|(view, (x, y, w, h), since)| {
            let t = progress(*since, EXIT);
            view.set_alpha(f64::from(1. - t));
            view.set_frame(*x, y + f64::from(t * POPUP_TRAVEL), *w, *h);
            if t < 1. {
                window.request_animation_frame();
            }
            t
        });
        if exit.is_none() {
            let b = browser.read(cx);
            let crate::toolbar::Site { host, insecure, .. } = crate::toolbar::site_of(b.link_peek.url.clone());
            let insecure = insecure || b.link_peek.profile.zip(b.link_peek.url.as_ref()).is_some_and(|(profile, url)| b.cert_excepted_in(profile, url));
            self.header = (host, insecure, bounded_title(b.link_peek.notice.as_ref().unwrap_or(&b.link_peek.title)));
            self.summary = b.link_peek.summary;
        }
        let (host, insecure, title) = self.header.clone();
        let header = div()
            .h(px(HEADER))
            .flex_none()
            .pl_3()
            .pr_2()
            .flex()
            .items_center()
            .gap_2()
            .child(drag_title(self.host.clone(), host, insecure, title))
            .when(self.summary, |d| {
                d.child(
                    button("peek-summarise", SUMMARIZE, false)
                        .tooltip(tooltip("Summarize this page with the assistant", None))
                        .on_click(cx.listener(|this, _, _, cx| this.with_main(cx, |b, _, _| b.summarise_peek()))),
                )
            })
            .child(
                button("peek-open", if self.mini { "Open in Tarn" } else { "Open in Tab" }, true)
                    .tooltip(crate::shortcuts::tip(if self.mini { "Open in Tarn" } else { "Open in Tab" }, &crate::OpenFile))
                    .on_click(cx.listener(|this, _, _, cx| this.move_to_tab(cx))),
            )
            .child(
                icon_button("peek-close", Icon::Close, true)
                    .tooltip(tooltip("Close", Some("Esc".into())))
                    .on_click(cx.listener(|this, _, _, cx| this.close(cx))),
            );
        let card = ui::controls::raised_surface(Theme::radius_panel(), (2., SHADOW / 3.))
            .absolute()
            .top(px(SHADOW / 2.))
            .left(px(SHADOW))
            .right(px(SHADOW))
            .bottom(px(SHADOW))
            .flex()
            .flex_col()
            .text_size(px(TEXT))
            .text_color(Theme::text())
            .child(header)
            .child(div().flex_1().mx(px(PAD)).mb(px(PAD)).rounded(px(page_corner() as f32)).bg(Theme::page()));
        let inspector = browser.read(cx).peek_inspector(window.window_handle().window_id()).is_some();
        let card = div()
            .size_full()
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &crate::OpenFile, _, cx| this.move_to_tab(cx)))
            .on_action(cx.listener(|this, _: &OpenInTarn, _, cx| this.move_to_tab(cx)))
            .on_action(cx.listener(|this, _: &crate::CloseTab, _, cx| this.close(cx)))
            .when(inspector, |d| {
                d.on_action(cx.listener(|this, _: &crate::capture::ToggleInspector, window, cx| {
                    let id = window.window_handle().window_id();
                    this.browser
                        .read_with(cx, |b, _| {
                            if let Some(view) = b.peek_inspector(id) {
                                view.toggle_inspector();
                            }
                        })
                        .ok();
                }))
            })
            .on_drag_move(cx.listener(|this, e: &DragMoveEvent<PeekResize>, window, cx| {
                let PeekResize(right, bottom) = *e.drag(cx);
                this.resize_to(e.event.position, (right, bottom), window, cx);
            }))
            .child(card)
            .when(exit.is_none(), |d| {
                d.child(self.resize_edge("peek-resize-right", (true, false), CursorStyle::ResizeLeftRight, cx))
                    .child(self.resize_edge("peek-resize-bottom", (false, true), CursorStyle::ResizeUpDown, cx))
                    .child(self.resize_edge("peek-resize-corner", (true, true), CursorStyle::ResizeUpLeftDownRight, cx))
            });
        match exit {
            Some(t) => pop_out(card, t).into_any_element(),
            None => pop_in(card, "link-peek", self.reduce),
        }
    }
}

pub(crate) fn drag_title(window: Option<Host>, host: Option<String>, insecure: bool, title: String) -> gpui::Stateful<gpui::Div> {
    div()
        .id("card-title")
        .flex_1()
        .min_w_0()
        .h_full()
        .flex()
        .items_center()
        .gap_2()
        .window_control_area(gpui::WindowControlArea::Drag)
        .on_mouse_down(MouseButton::Left, move |_, _, _| {
            if let Some(window) = &window {
                window.drag_window();
            }
        })
        .child(peek_origin(host, insecure))
        .child(div().flex_1().min_w_0().text_size(px(TEXT_SMALL)).text_color(Theme::muted()).one_line(SharedString::from(title)))
}

/// The peeked page's origin on a chip in the fixed security palette and the system font (threat
/// model S29), as in the toolbar.
pub(crate) fn peek_origin(host: Option<String>, insecure: bool) -> gpui::Div {
    div()
        .flex_none()
        .px_2()
        .py_0p5()
        .rounded(px(Theme::radius_small()))
        .bg(Secure::chip())
        .font_family(ui::theme::SYSTEM_FONT)
        .font_weight(FontWeight::MEDIUM)
        .text_color(if insecure { Secure::warning() } else { Secure::text() })
        .child(SharedString::from(match (insecure, host) {
            (true, Some(h)) => format!("Not Secure — {h}"),
            (_, h) => h.unwrap_or_default(),
        }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_fits_inside_the_card() {
        let main = Bounds::new(point(px(100.), px(50.)), size(px(1280.), px(820.)));
        let (bounds, (x, y, w, h)) = layout(main, 0.);
        assert_eq!(f32::from(bounds.size.width), MAX_WIDTH + 2. * SHADOW);
        assert_eq!(f32::from(bounds.origin.x) + f32::from(bounds.size.width) / 2., 100. + 640.);
        assert!(x + w <= f64::from(f32::from(bounds.size.width) - SHADOW) && y + h <= f64::from(f32::from(bounds.size.height) - SHADOW));
        let small = layout(Bounds::new(point(px(0.), px(0.)), size(px(720.), px(480.))), 0.).0;
        assert_eq!(f32::from(small.size.width), 720. - 2. * MARGIN + 2. * SHADOW);
        let beside = layout(main, 260.).0;
        assert_eq!(f32::from(beside.origin.x) + f32::from(beside.size.width) / 2., 100. + 260. + 510.);
    }

    #[test]
    fn a_resize_moves_only_the_dragged_edges_and_keeps_the_smallest_card() {
        const NONE: Size<Pixels> = size(Pixels::MAX, Pixels::MAX);
        let start = size(px(800.), px(600.));
        let from = point(px(790.), px(590.));
        assert_eq!(resized(start, from, point(px(890.), px(640.)), (true, true), NONE), size(px(900.), px(650.)));
        assert_eq!(resized(start, from, point(px(890.), px(640.)), (true, false), NONE), size(px(900.), px(600.)));
        assert_eq!(resized(start, from, point(px(0.), px(0.)), (true, true), NONE), size(px(MIN_CARD.0 + 2. * SHADOW), px(MIN_CARD.1 + 1.5 * SHADOW)));
        let small = size(px(300.), px(200.));
        assert_eq!(resized(small, from, point(px(789.), px(589.)), (true, true), NONE), small);
        let room = size(px(850.), px(500.));
        assert_eq!(resized(start, from, point(px(990.), px(790.)), (true, false), room), size(px(850.), px(600.)), "only the dragged edge stops at the screen");
        assert_eq!(
            resized(start, from, point(px(990.), px(790.)), (false, true), room),
            size(px(800.), px(600.)),
            "a window already past the screen keeps its size"
        );
        let (_, (_, _, w, h)) = card_frame(point(px(0.), px(0.)), 500., 400.);
        assert_eq!((w, h), (f64::from(500. - 2. * PAD), f64::from(400. - HEADER - PAD)));
    }

    #[test]
    fn the_mini_window_is_centred_on_the_screen_and_fits_a_small_one() {
        let screen = Bounds::new(point(px(0.), px(25.)), size(px(1440.), px(875.)));
        let (bounds, (x, y, w, h)) = mini_layout(screen);
        assert_eq!(f32::from(bounds.size.width), MINI.0 + 2. * SHADOW);
        assert_eq!(f32::from(bounds.origin.x) + f32::from(bounds.size.width) / 2., 720.);
        assert_eq!(f32::from(bounds.origin.y) + SHADOW / 2. + MINI.1 / 2., 25. + 875. / 2.);
        assert!(x + w <= f64::from(f32::from(bounds.size.width) - SHADOW) && y + h <= f64::from(f32::from(bounds.size.height) - SHADOW));
        let small = mini_layout(Bounds::new(point(px(0.), px(0.)), size(px(800.), px(600.)))).0;
        assert_eq!((f32::from(small.size.width), f32::from(small.size.height)), (800. - 2. * MARGIN + 2. * SHADOW, 600. - MARGIN + 1.5 * SHADOW));
    }
}
