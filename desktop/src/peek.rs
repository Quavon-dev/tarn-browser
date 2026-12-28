// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A link opened over the page it is on: a tab of its own that the sidebar does not list until the
//! user keeps it. Closing it leaves nothing behind.

use std::time::{Duration, Instant};

use browser_core::command::Connection;
use browser_core::tabs::{Opened, TabKey};
use browser_core::tarn_ext::{router::auth_stops, runtime::Policy};
use engine::agent_scripts::Gate;
use engine::{AuthStep, Event};
use rune::{Align, Color, El, Transition, Tx, col, el, row, text};
use store::Id;
use url::Url;

use crate::design::{Palette, motion, radius, size, space, text as type_};
use crate::grow::then;
use crate::keys::Command;
use crate::library::view::pill;
use crate::state::{Layout, State, Tab};
use crate::themes::{Cover, pane};
use crate::tip::{self, Tip};
use crate::views::{button, favicon, page_view, page_wait, tab_page};
use crate::web::{Msg, Page, View};

pub struct Peek {
    pub key: TabKey,
    /// The tab as the views draw it; `State::sync` keeps it.
    pub tab: Option<Tab>,
    auth: Option<Auth>,
    /// The tab a sign-in shows over. Another tab hides its page, not the sign-in.
    over: Option<TabKey>,
    /// Esc closes the peek also while its page has the keyboard.
    escape: Option<crate::native::EventMonitor>,
}

/// The sign-in of an extension's `identity.launchWebAuthFlow`, over when its page heads for
/// `redirect` (`auth_stops`), which never loads.
pub struct Auth {
    pub profile: Id,
    pub request: u64,
    redirect: String,
    /// Why the page's last request was refused, shown in place of its title until a page commits.
    notice: Option<String>,
}

/// How the peek comes out of its link and becomes a tab.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Pose {
    #[default]
    New,
    Growing(Instant),
    Open,
    /// Growing over the page it was opened on, whose place it then takes.
    Keeping(Instant),
}

/// A closed peek, which goes back to its link.
pub struct Left {
    narrow: bool,
    /// Its page, which stays under the empty card: its view would go before that is on screen.
    page: Option<Page>,
    since: Option<Instant>,
}

/// How long the way out takes, the way back and the way into a tab.
const OUT: Duration = Duration::from_millis(250);
const BACK: Duration = Duration::from_millis(150);
const KEEP: Duration = Duration::from_millis(280);
/// What it grows from and goes back to, around the pointer.
const SEED: (f32, f32) = (48.0, 32.0);
const DIM: f32 = 0.28;
/// Over what the dimming goes out beside a sheet.
const FALLS_OFF: f32 = 64.0;
const MAX_W: f32 = 1100.0;
/// A sign-in has the size of a sign-in window.
const SIGN_IN: (f32, f32) = (520.0, 720.0);
const MARGIN: f32 = 48.0;
/// The bar of a page outside the tabs: its height, how far it stays from the edges around it, and
/// the height of what is on it.
pub const BAR: f32 = 46.0;
pub const EDGE: f32 = 8.0;
/// Where the page under that bar begins.
pub const UNDER: f32 = BAR + 2.0 * EDGE;
const FIELD: f32 = 30.0;
/// The least room in which that bar's button has words, and its keys.
const WORDS: f32 = 420.0;
const KEYS: f32 = 500.0;
/// The width of the bar that stands for a sign-in left for another tab.
const WAITING_W: f32 = 560.0;

impl State {
    pub fn peeks(&self, key: TabKey) -> bool {
        self.tools.peek.as_ref().is_some_and(|p| p.key == key)
    }

    /// Whether the peek is on its way out of its link, its page under a cover.
    pub fn peek_grows(&self) -> bool {
        matches!(self.tools.peek_pose, Pose::New | Pose::Growing(_))
    }

    /// Opens `url` over the page of `opener`. Its first load is that page's link (S10), as a tab's
    /// opened from it is; `None` for a link the user gave Tarn. The burner and a mini window keep to
    /// their one tab.
    pub fn open_peek(&mut self, opener: Option<TabKey>, url: &str, from: Option<Option<Url>>) {
        if let (Some(key), Some(from)) = (opener, &from)
            && self.refuses_link(key, url, from.as_ref())
        {
            return;
        }
        self.leave_peek();
        if let Some(key) = self.model.active.filter(|_| self.model.burner_shown() || self.mini.is_some()) {
            return self.follow_here(key, url, from);
        }
        if self.auth().is_some() {
            return self.open_beside_auth(opener.map_or(Opened::Typed, Opened::Link), url, from);
        }
        self.show_peek(opener, url, from, None);
    }

    fn show_peek(&mut self, opener: Option<TabKey>, url: &str, from: Option<Option<Url>>, auth: Option<Auth>) -> bool {
        let opened = opener.map_or(Opened::Typed, Opened::Link);
        let Some(key) = self.model.open_tab(&self.core, url, self.window.web_engine, opened, browser_core::layout::TabPlacement::Top) else { return false };
        self.close_overlays();
        self.tools.peek_from = self.page_pointer_in_window();
        (self.tools.peek_pose, self.tools.peek_left) = (Pose::New, None);
        self.tools.peek = Some(Peek { key, tab: None, auth, over: self.model.active, escape: None });
        self.set_link(key, from);
        self.model.reload_space(&self.core);
        self.sync();
        true
    }

    /// Opens an extension's sign-in page over the page, as the extension's link (S10); a link shown
    /// there becomes a tab first.
    pub fn open_auth(&mut self, profile: Id, request: u64, url: &Url, redirect: String) -> bool {
        self.keep_peek(false);
        self.show_peek(None, url.as_str(), Some(None), Some(Auth { profile, request, redirect, notice: None }))
    }

    /// The peek, unless it is a sign-in the user left for another tab.
    pub fn shown_peek(&self) -> Option<&Peek> {
        self.tools.peek.as_ref().filter(|p| p.auth.is_none() || p.over == self.model.active)
    }

    /// Shows a sign-in the user left over the tab they are on now.
    fn return_to_auth(&mut self) {
        let Some(key) = self.tools.peek.as_ref().map(|p| p.key) else { return };
        self.close_overlays();
        let space = self.core.store(key.private).tab(key.id).ok().map(|t| t.space_id);
        if let Some(ix) = self.model.spaces.iter().position(|s| s.private == key.private && Some(s.space.id) == space) {
            self.switch_space(ix);
        }
        let active = self.model.active;
        if let Some(peek) = self.tools.peek.as_mut() {
            peek.over = active;
        }
        self.sync();
    }

    /// Opens `url` as a tab in the background: only the user or the page ends a sign-in.
    fn open_beside_auth(&mut self, opened: Opened, url: &str, from: Option<Option<Url>>) {
        if let Some(key) = self.model.open_tab(&self.core, url, self.window.web_engine, opened, browser_core::layout::TabPlacement::Top) {
            self.set_link(key, from);
            self.model.reload_space(&self.core);
            self.sync();
        }
    }

    pub fn auth(&self) -> Option<&Auth> {
        self.tools.peek.as_ref()?.auth.as_ref()
    }

    pub fn auth_redirect(&self, key: TabKey) -> Option<&str> {
        self.auth().filter(|_| self.peeks(key)).map(|a| a.redirect.as_str())
    }

    /// Where a sign-in page may go: anywhere but the extension's redirect.
    pub fn auth_gate(&self, key: TabKey) -> Option<Gate> {
        let redirect = self.auth_redirect(key)?.to_owned();
        Some(std::rc::Rc::new(move |url: &Url| !auth_stops(&redirect, url)))
    }

    /// Takes what a sign-in page asks for, and gives back what is its tab's. The rest is dropped,
    /// which declines it.
    pub fn auth_event(&mut self, key: TabKey, event: Event) -> Option<Event> {
        let Some(gate) = self.auth_gate(key) else { return Some(event) };
        let (notice, passed) = match event.auth_step(|url| !gate(url)) {
            AuthStep::Pass if !matches!(event, Event::Committed { .. }) => return Some(event),
            AuthStep::Pass => (None, Some(event)),
            AuthStep::Load(url) => return Some(Event::RebuildForLink(url)),
            AuthStep::End(redirect) => {
                self.end_peek(redirect.as_ref());
                return None;
            }
            AuthStep::Notice(notice) => (Some(notice), None),
            AuthStep::Ignore => return None,
        };
        if let Some(auth) = self.tools.peek.as_mut().and_then(|p| p.auth.as_mut()) {
            auth.notice = notice;
        }
        passed
    }

    /// Loads `url` in `key`'s own tab in place of its page, as the link of the page `from` names.
    pub fn follow_here(&mut self, key: TabKey, url: &str, from: Option<Option<Url>>) {
        self.drop_page(key);
        self.load_in(key, url);
        self.set_link(key, from);
    }

    /// Opens an address the user chose on `key`'s page in a new tab beside it, `from` as for
    /// `open_peek`, in split view with it for `split`; the burner follows it in its one tab, and a mini window's
    /// opens in the space its page belongs to.
    pub fn open_beside(&mut self, key: TabKey, url: &str, from: Option<Option<Url>>, split: bool) {
        if let Some(from) = &from
            && self.refuses_link(key, url, from.as_ref())
        {
            return;
        }
        if self.model.burner_shown() {
            return self.follow_here(key, url, from);
        }
        if self.mini.is_some() {
            return self.open_from_mini(key, url, from, None);
        }
        if let Some(new) = self.model.open_tab(&self.core, url, self.window.web_engine, Opened::Link(key), browser_core::layout::TabPlacement::Top) {
            self.model.reload_space(&self.core);
            self.set_link(new, from);
            if split { self.split_link(key, new) } else { self.select_key(new) }
        }
    }

    /// Opens a link of `key`'s page into the local network in a new tab, as Open Anyway opens one in
    /// place; a window that keeps one page shows it there.
    pub fn open_anyway_beside(&mut self, key: TabKey, url: &Url) {
        if self.model.burner_shown() || self.mini.is_some() {
            return self.load_anyway(key, url);
        }
        let from = self.pages.get(&key).and_then(|p| p.committed_url());
        let placed = browser_core::layout::TabPlacement::Top;
        if let Some(new) = self.model.open_tab(&self.core, url.as_str(), self.window.web_engine, Opened::Link(key), placed) {
            self.model.reload_space(&self.core);
            self.set_link(new, Some(from));
            self.live_mut(new).safety.anyway = Some(engine::nav_policy::OpenedAnyway::new(url.clone()));
            self.select_key(new);
        }
    }

    /// Closes the peek and its tab; whether one was open.
    pub fn close_peek(&mut self) -> bool {
        self.end_peek(None)
    }

    /// Ends a sign-in of the profile once it or the page it is on is at Lockdown.
    pub fn end_locked_auth(&mut self, profile: Id, policy: &Policy) {
        let Some(key) = self.tools.peek.as_ref().filter(|p| p.auth.as_ref().is_some_and(|a| a.profile == profile)).map(|p| p.key) else { return };
        let Some(tab) = self.model.stored_tab(&self.core, key) else { return };
        if policy.level == shield::ShieldLevel::Lockdown || Url::parse(&tab.url).is_ok_and(|url| policy.locks(&url)) {
            self.close_peek();
        }
    }

    /// Closes the peek in sight, as Esc does; whether there was one.
    pub fn dismiss_peek(&mut self) -> bool {
        self.shown_peek().is_some() && self.close_peek()
    }

    /// The user went on to another page: a link's peek closes, a sign-in waits.
    pub fn leave_peek(&mut self) {
        if self.auth().is_none() {
            self.close_peek();
        }
        self.tools.peek_left = None;
    }

    /// `close_peek`; the extension that waits for a sign-in hears `redirect`, or that the user did
    /// not approve.
    fn end_peek(&mut self, redirect: Option<&Url>) -> bool {
        let goes = self.shown_peek().is_some() && !self.still() && self.tools.peek_pose != Pose::New;
        let Some(peek) = self.tools.peek.take() else { return false };
        if goes {
            self.tools.peek_left = Some(Left { narrow: peek.auth.is_some(), page: self.pages.remove(&peek.key), since: None });
        }
        self.want_page_keys();
        self.core.store(peek.key.private).delete_tab(peek.key.id).ok();
        self.forget_tab(peek.key);
        self.model.reload_space(&self.core);
        self.sync();
        if let Some(auth) = peek.auth {
            self.auth_done(auth.profile, auth.request, redirect);
        }
        true
    }

    /// Makes the peek a tab like any other, shown now or beside the page it was opened from.
    pub fn keep_peek(&mut self, split: bool) {
        let Some(peek) = self.tools.peek.take_if(|p| p.auth.is_none()) else { return };
        let opener = self.model.active;
        self.give_logins(peek.key);
        self.sync();
        self.sync_page_menus();
        self.select_key(peek.key);
        if split && let Some(opener) = opener {
            self.split_with(Some(opener));
        }
        if let Some((url, title)) = self.model.tab(peek.key).map(|t| (t.url.clone(), t.title.clone())) {
            self.record_visit(peek.key, &url, &title);
        }
    }

    /// Open as Tab: the peek grows over the page and is a tab once it covers it.
    pub fn grow_peek(&mut self, tx: &mut Tx) {
        match self.tools.peek_pose {
            Pose::Keeping(_) => {}
            Pose::Open if self.shown_peek().is_some() && self.auth().is_none() && !self.still() => {
                self.tools.peek_pose = Pose::Keeping(Instant::now());
                tx.animated();
                tx.motion(motion::PANEL);
                tx.wake_after(KEEP);
            }
            _ => {
                self.keep_peek(false);
                tx.instant();
            }
        }
    }

    /// Ends what the peek was on its way to; true when it is there.
    pub fn poll_peek_pose(&mut self, tx: &mut Tx) -> bool {
        let (since, takes) = match (&self.tools.peek_left, self.tools.peek_pose) {
            (Some(Left { since: Some(since), .. }), _) => (*since, BACK),
            (None, Pose::Growing(since)) => (since, OUT),
            (None, Pose::Keeping(since)) if self.tools.peek.is_some() => (since, KEEP),
            _ => return false,
        };
        if let Some(left) = takes.checked_sub(since.elapsed()).filter(|left| !left.is_zero()) {
            tx.wake_after(left);
            return false;
        }
        if self.tools.peek_left.take().is_none() {
            match std::mem::replace(&mut self.tools.peek_pose, Pose::Open) {
                Pose::Keeping(_) => {
                    self.place_as_tab();
                    self.keep_peek(false);
                }
                _ => tx.animated(),
            }
        }
        true
    }

    /// Lays the peek's page out where its tab has it, as the view around it moves there at once and
    /// tells of it a frame later.
    fn place_as_tab(&self) {
        let Some(page) = self.tools.peek.as_ref().filter(|p| runs_under(self, p.key)).and_then(|p| self.pages.get(&p.key)) else { return };
        let [x, y, w, h] = self.bar.page;
        page.size.set((w, h));
        page.within.set(Some((x, y)));
        page.sheet.set(size::INSET);
        if let Some(view) = page.webkit() {
            page.place(&view);
        }
    }

    /// Where the pointer is in the window, over the page.
    fn page_pointer_in_window(&self) -> Option<(f32, f32)> {
        let page = self.pages.get(&self.model.active?)?;
        let [x, y, w, h] = self.bar.page;
        let at = page.slot().and_then(crate::native::pointer).unwrap_or((x + self.page_pointer.0, y + self.page_pointer.1));
        ((x..x + w).contains(&at.0) && (y..y + h).contains(&at.1)).then_some(at)
    }

    /// Whether Esc is the peek's: it is in sight, and nothing of Tarn's is open over it.
    fn peek_takes_escape(&self) -> bool {
        self.shown_peek().is_some() && self.top_overlay().is_none()
    }

    /// A question or a stopped load needs a tab's own card and address, so the peek becomes one.
    pub fn poll_peek(&mut self) {
        let Some(key) = self.tools.peek.as_ref().map(|p| p.key) else { return };
        let asks = self.live.get(&key).is_some_and(|l| l.safety.asks());
        if self.core.store(key.private).tab(key.id).is_err() || asks && self.auth().is_some() {
            if asks {
                self.show_toast("The sign-in ended because its page was stopped.");
            }
            self.close_peek();
            return;
        }
        if asks {
            return self.keep_peek(false);
        }
        let takes = self.peek_takes_escape();
        if let Some(peek) = self.tools.peek.as_mut().filter(|_| !takes) {
            peek.escape = None;
            return;
        }
        let send = self.engine.sink(key, Msg::Tool);
        let slot = self.pages.get(&key).and_then(|p| p.slot()).filter(|s| s.in_window());
        if let (Some(peek), Some(slot)) = (self.tools.peek.as_mut().filter(|p| p.escape.is_none()), slot) {
            peek.escape = crate::native::Host::from_window(slot).and_then(|h| h.on_escape(move || send(crate::tools::Answer::Leave)));
        }
    }
}

fn drop_peek(s: &mut State) {
    s.close_peek();
}

/// The bar's address field: the site a page shown outside the tabs is on, its connection and a `note`.
pub fn field(s: &State, t: &Tab, note: Option<&str>, side: f32, dark: bool) -> El {
    let look = row().key("site").h(FIELD).grow(1.0).min_w(0.0).px(space::S4).gap(space::S3).center();
    let (look, p) = s.address_shape("site", look, t.connection, Some(side), dark, FIELD / 2.0);
    let (icon, ink, said) = crate::views::connection_mark(t.connection, &p);
    let insecure = t.connection == Connection::NotSecure;
    let mark = el().child(crate::icons::glyph(icon, 14.0, ink));
    let mark = if t.connection == Connection::Unknown { mark } else { mark.role("img").label(said) };
    let host = browser_core::command::host_tail(&browser_core::command::history_detail(&t.url).0, 60);
    let words = Palette { ink: if insecure { p.not_secure } else { p.ink }, ..p };
    let note = note.map(|note| text(note.to_owned()).font(type_::BODY).color(p.ink_faint).truncate().shrink().min_w(0.0));
    look.child(favicon(t, size::FAVICON, &p, dark)).child(mark).child(crate::views::host_text(&host, true, &words)).children(note)
}

/// The bar's one filled button; with little `room` it goes without its `keys`, then without words.
pub fn primary(s: &State, key: &'static str, label: &'static str, keys: Option<String>, room: f32, act: impl Fn(&mut State, &mut Tx) + 'static) -> El {
    let shown = s.shown_theme(s.drawn_dark.get());
    let t = &shown.active.parsed.tokens;
    let ink = rune::Color::srgba(t.on_accent());
    let says = |words: &str, font| text(words.to_owned()).font(font).color(ink);
    let button = row().key(key).role("button").label(label).focusable(true).h(FIELD).min_w(FIELD).gap(space::S3).radius(FIELD / 2.0).center();
    let button = button.fill(rune::Color::srgba(t.accent)).hover_fill(rune::Color::srgba(t.accent_hover())).on_press(act);
    let button = button.tip(label, keys.clone());
    if room < WORDS {
        return button.child(crate::icons::glyph("arrow-up-right", 14.0, ink));
    }
    button.px(space::S5).child(says(label, type_::STRONG)).children(keys.filter(|_| room >= KEYS).map(|keys| says(&keys, type_::LABEL)))
}

/// Whether the peek's page runs on under its bar, whose glass then has it to blur.
pub fn runs_under(s: &State, key: TabKey) -> bool {
    s.peeks(key)
        && s.pages.get(&key).is_some_and(|page| match page.view {
            View::WebKit { .. } if !crate::native::DRAWN => s.over_page(),
            View::Chromium(_) | View::WebKit { .. } => s.liquid() && !s.over_page(),
            View::ChromiumNative { .. } => false,
        })
}

/// The page behind the peek, a little darker, and less so towards the sheets beside it. A page in
/// a view above what this shell draws stays as it is.
fn dim(s: &State, on: bool) -> Option<El> {
    if s.on_screen().iter().any(|key| s.pages.get(key).is_some_and(|page| matches!(page.view, View::ChromiumNative { .. }))) {
        return None;
    }
    let beside = |sheet: bool| if sheet { (-size::INSET, FALLS_OFF) } else { (0.0, 0.0) };
    let ((left, fade_left), (right, fade_right)) = (beside(s.docked()), beside(s.beside_page() > 0.0));
    let (top, fade_top) = beside(s.layout == Layout::TopTabs);
    let shade = el().key("peek-shade").w_full().h_full().fill(Color::BLACK.alpha(if on { DIM } else { 0.0 })).motion(motion::PANEL);
    let place = el().key("peek-dim").pin(Some(left), Some(top), Some(right), Some(0.0)).inert().a11y_hidden().transition(Transition::none());
    Some(place.clip_fade_linear(fade_left, fade_top, fade_right, 0.0).child(shade))
}

/// Where the peek stands in a `room` of this size.
fn stands([_, _, w, h]: [f32; 4], narrow: bool) -> [f32; 4] {
    let (most_w, most_h) = if narrow { SIGN_IN } else { (MAX_W, f32::MAX) };
    let high = (h - size::HEADER - space::S7).max(0.0);
    let (wide, tall) = ((w - 2.0 * MARGIN).clamp(0.0, most_w), high.min(most_h));
    [((w - wide) / 2.0).round(), size::HEADER + ((high - tall) / 2.0).round(), wide, tall]
}

/// Where it comes from: the pointer, which is at its link, or else its own middle.
fn seed(s: &State, room: [f32; 4], [x, y, w, h]: [f32; 4]) -> [f32; 4] {
    let (at_x, at_y) = s.tools.peek_from.map_or((x + w / 2.0, y + h / 2.0), |at| (at.0 - room[0], at.1 - room[1]));
    [(at_x - SEED.0 / 2.0).round(), (at_y - SEED.1 / 2.0).round(), SEED.0, SEED.1]
}

/// The empty card on its way back to the link.
fn going(s: &State, left: &Left, room: [f32; 4], page: &Palette) -> El {
    let stood = stands(room, left.narrow);
    let [x, y, w, h] = if left.since.is_some() { seed(s, room, stood) } else { stood };
    let back = then("peek-back", |s, tx| {
        if let Some(left) = &mut s.tools.peek_left {
            left.since = Some(Instant::now());
        }
        tx.animated();
        tx.motion(motion::EXIT);
        tx.wake_after(BACK);
    });
    let card = el().key("peek").absolute(x, y).size(w, h).radius(radius::float()).inert().a11y_hidden().transition(Transition::none());
    let card = card.clip_rounded(radius::float()).fill(s.secure_ground()).shadow(16.0, 56.0, page.shadow).shadow_outside();
    let (slot, colour) = left.page.as_ref().map_or((None, None), |page| (page.slot(), page.colour()));
    let bed = slot.map(|slot| pane("peek-bed", radius::float(), 0).inert().transition(Transition::none()).native_view_under(slot));
    let cover = pane("peek-left", radius::float(), 0).fill(colour.map_or(page.card, |c| Color::srgba(c | 0xff))).transition(Transition::none());
    card.children(bed).child(cover).children(left.since.is_none().then_some(back))
}

/// The bar of the peek, with what it is on as a mini window's.
fn bar(s: &State, t: &Tab, stopped: bool, dark: bool) -> El {
    let glass = runs_under(s, t.key);
    let p = &if glass { s.sheet_palette(BAR, dark) } else { s.secure_palette() };
    let act = |f: fn(&mut State)| move |s: &mut State, _: &mut Tx| f(s);
    let round =
        |key, icon, label: &'static str, keys, f: fn(&mut State)| button(key, icon, label, p).radius(size::BUTTON / 2.0).tip(label, keys).on_press(act(f));
    let auth = s.auth();
    let site = field(s, t, auth.and_then(|a| a.notice.as_deref()).filter(|_| !stopped), BAR, dark);
    let items = row().key("peek-items").w_full().h_full().px(EDGE).gap(space::S3).center_y();
    let items = match auth {
        Some(_) => items.child(site).children((!stopped).then(|| pill("peek-close", "Cancel", false, p, act(drop_peek)))),
        None => items
            .child(site)
            .children(s.peek_summary().map(|_| round("peek-summarise", "sparkles", "Summarize this page with the assistant", None, State::summarise_peek)))
            .child(round("peek-split", "columns-2", "Split View", None, |s| s.keep_peek(true)))
            .child(primary(s, "peek-tab", "Open as Tab", tip::keys(s, Command::KeepPeek), s.page_room() - 2.0 * MARGIN, State::grow_peek))
            .child(round("peek-close", "close", "Close", Some("Esc".into()), drop_peek)),
    };
    let pose = s.tools.peek_pose;
    let place = row().key("peek-bar").pin(Some(EDGE), Some(EDGE), Some(EDGE), None).h(BAR).transition(Transition::none());
    let place = place.opacity(if matches!(pose, Pose::New | Pose::Keeping(_)) { 0.0 } else { 1.0 }).motion(motion::EXIT);
    let cover = if pose == Pose::Open { Cover::Open } else { Cover::Alone };
    let place = if glass { s.moving_glass("peek-bar", place, BAR, BAR / 2.0, dark, cover) } else { place };
    place.child(items)
}

/// Why a sign-in shows no page, and the way out.
fn stopped(why: &str, p: &Palette) -> El {
    let cancel = pill("peek-close", "Cancel", true, p, |s, _| drop_peek(s));
    let words = |said: String, font, ink| text(said).font(font).color(ink).wrap().align(Align::Center);
    col()
        .key("sign-in-stopped")
        .role("status")
        .grow(1.0)
        .px(space::S7)
        .pb(UNDER)
        .center()
        .gap(space::S4)
        .child(crate::icons::glyph("shield-alert", 28.0, p.ink_muted))
        .child(words("The sign-in page did not open".into(), type_::HEADER, p.ink))
        .child(words(why.to_owned(), type_::BODY, p.ink_muted).max_w(320.0))
        .child(el().pt(space::S4).child(cancel))
}

/// A sign-in left for another tab.
fn waits(s: &State, t: &Tab, dark: bool) -> El {
    let p = &s.secure_palette();
    let act = |f: fn(&mut State)| {
        move |s: &mut State, tx: &mut Tx| {
            f(s);
            tx.instant();
        }
    };
    let host = browser_core::command::history_detail(&t.url).0;
    let said = browser_core::prompts::sign_in_waits(&browser_core::command::host_tail(&host, 60));
    let buttons = row().gap(space::S2).child(pill("peek-return", "Show Sign-In", true, p, act(State::return_to_auth))).child(pill(
        "peek-close",
        "Cancel",
        false,
        p,
        act(drop_peek),
    ));
    let waits = row()
        .key("sign-in-waits")
        .role("status")
        .label(said.clone())
        .w_full()
        .max_w(WAITING_W)
        .radius(radius::float())
        .fill(s.secure_ground())
        .border(1.0, p.line)
        .shadow(8.0, 28.0, p.shadow)
        .pl(space::S5)
        .pr(space::S3)
        .py(space::S3)
        .gap(space::S3)
        .center_y()
        .flex_wrap()
        .child(favicon(t, size::FAVICON, p, dark))
        .child(text(said).font(type_::BODY).color(p.ink).wrap().grow(1.0).shrink().min_w(160.0))
        .child(buttons);
    row().key("peek-place").pin(Some(MARGIN), None, Some(MARGIN), Some(space::S7)).justify_center().child(waits)
}

/// The peek over the card. It takes real places on its way, which the page's own view follows.
/// `room` is where in the window it may.
pub fn view(s: &State, room: Option<[f32; 4]>, page: &Palette, dark: bool) -> Vec<El> {
    let room = room.unwrap_or([0.0, 0.0, s.page_room(), s.size().map_or(800.0, |[_, h]| h)]);
    let Some(t) = s.tools.peek.as_ref().and_then(|peek| peek.tab.as_ref()) else {
        let left = s.tools.peek_left.as_ref();
        return left.map(|left| dim(s, false).into_iter().chain([going(s, left, room, page)]).collect()).unwrap_or_default();
    };
    if s.shown_peek().is_none() {
        return vec![waits(s, t, dark)];
    }
    let (auth, pose, key) = (s.auth(), s.tools.peek_pose, t.key);
    let stood = stands(room, auth.is_some());
    let keeping = matches!(pose, Pose::Keeping(_));
    let [x, y, w, h] = match pose {
        Pose::New if !s.still() => seed(s, room, stood),
        Pose::Keeping(_) => {
            let [x, y, w, h] = s.bar.page;
            [x - room[0], y - room[1], w, h]
        }
        _ => stood,
    };
    let step = (pose == Pose::New).then(|| {
        then("peek-grow", |s, tx| {
            if s.still() {
                s.tools.peek_pose = Pose::Open;
                return;
            }
            s.tools.peek_pose = Pose::Growing(Instant::now());
            tx.animated();
            tx.motion(motion::POP_IN);
            tx.wake_after(OUT);
        })
    });
    let covered = s.peek_grows();
    let why = auth.and_then(|a| a.notice.as_deref()).filter(|_| s.page_covered(key));
    // The system moves its views a frame ahead of what this shell draws, so the page would come out from under the cover.
    // WebKit loads nothing in a view that cannot be seen at all.
    let hidden = |el: El| el.opacity(if covered && why.is_none() { 0.01 } else { 1.0 }).motion(motion::INSTANT);
    let (glass, lift) = (runs_under(s, key), if keeping { -UNDER } else { 0.0 });
    let corner = if keeping { 0.0 } else { radius::float() };
    let bed = s.pages.get(&key).filter(|_| glass && why.is_none()).map(|web| match web.slot() {
        Some(slot) => page_view(s, key, "peek-bed", |at| hidden(at.pin(Some(0.0), Some(lift), Some(0.0), Some(0.0)).radius(corner).native_view_under(slot))),
        None => {
            let top = web.within.get().map_or(0.0, |(_, top)| top);
            let above = web.echo.get(2).filter(|echo| echo.size().0 > 0);
            let above = above.map(|echo| el().absolute(0.0, UNDER - top).size(echo.size().0 as f32 / web.scale, top).pixels_fit(echo, rune::SurfaceFit::Fill));
            el().key("peek-bed").pin(Some(0.0), Some(lift), Some(0.0), None).h(UNDER).clip_rounded(0.0).a11y_hidden().children(above)
        }
    });
    let body = match why {
        Some(why) => stopped(why, &s.secure_palette()),
        None => tab_page(s, t, page).radius(corner).clip_corners([0.0, 0.0, corner, corner]),
    };
    let [_, _, wide, tall] = if covered { stood } else { [x, y, w, h - lift] };
    let inside = col().key("peek-inside").transition(Transition::none()).absolute(0.0, lift).size(wide, tall);
    let inside = hidden(inside).child(el().h(UNDER)).child(body);
    let cover = covered.then(|| {
        pane("peek-cover", radius::float(), 0)
            .fill(if why.is_some() { s.secure_ground() } else { page.card })
            .transition(Transition::asymmetric(Transition::none(), Transition::opacity()))
    });
    let host = browser_core::command::history_detail(&t.url).0;
    let card = el()
        .key("peek")
        .role("dialog")
        .label(if auth.is_some() { format!("Sign in at {host}") } else { format!("Link from {host}") })
        .absolute(x, y)
        .size(w, h)
        .radius(corner)
        .clip_rounded(corner)
        .fill(s.secure_ground())
        .shadow(16.0, 56.0, page.shadow)
        .shadow_outside()
        .transition(Transition::none())
        .children(auth.is_none().then(|| crate::views::outside(drop_peek)))
        .children(bed)
        .children(page_wait(s, key).filter(|_| glass && why.is_none()).map(|wait| wait.radius(corner)))
        .child(inside)
        .children(cover)
        .child(el().key("peek-top").transition(Transition::none()).pin(Some(0.0), Some(lift), Some(0.0), None).h(UNDER).child(bar(s, t, why.is_some(), dark)))
        .child(pane("peek-edge", corner, 0).transition(Transition::none()).border(1.0, s.secure_palette().line).inert())
        .children(step);
    dim(s, !keeping && pose != Pose::New).into_iter().chain([card]).collect()
}

#[cfg(test)]
mod tests {
    use rune::Tx;
    use url::Url;

    use crate::state::{State, tests::fresh};

    #[test]
    fn a_peek_is_off_the_sidebar_until_kept_and_leaves_nothing_when_closed() {
        let mut s = fresh();
        s.new_tab("https://a.test/");
        let opener = s.model.active;
        s.open_peek(opener, "https://b.test/", None);
        let peek = s.tools.peek.as_ref().unwrap().key;
        assert_eq!((s.current().tabs.len(), s.model.active), (1, opener));
        assert!(s.tab(peek).is_some() && s.on_screen().contains(&peek));
        assert!(!s.bar.tabs.iter().any(|l| l.item.holds(peek)));
        assert!(s.close_tools(), "Esc closes it");
        assert!(s.model.tab(peek).is_none() && s.model.closed_tabs.newest().is_none());

        s.open_peek(opener, "https://b.test/", None);
        let peek = s.tools.peek.as_ref().unwrap().key;
        s.keep_peek(false);
        assert_eq!((s.current().tabs.len(), s.model.active), (2, Some(peek)));
    }

    #[test]
    fn a_peek_out_of_sight_or_under_the_command_bar_leaves_esc_alone() {
        let mut s = fresh();
        s.demo_sign_in();
        assert!(s.peek_takes_escape());
        s.open_command();
        assert!(!s.peek_takes_escape());
        s.close_overlays();
        assert!(s.peek_takes_escape());
        s.new_tab("https://b.test/");
        assert!(s.auth().is_some() && !s.peek_takes_escape(), "the page in sight, its question or its video has it");
    }

    #[test]
    fn esc_closes_what_is_on_top_and_only_then_ends_the_sign_in() {
        type Open = fn(&mut State);
        let over: [(&str, Open); 6] = [
            ("the site card", |s| s.safety.site_card = true),
            ("an extension's question", |s| s.demo_ask()),
            ("the switcher", |s| s.press_switcher(true)),
            ("a folder's icons", |s| s.begin_style(crate::state::sidebar::Subject::Folder(1))),
            ("the find bar", |s| s.find = Some(rune::TextEdit::new("a"))),
            ("a menu over the site card", |s| {
                s.safety.site_card = true;
                crate::menus::page(s, &mut Tx::default());
            }),
        ];
        let escape = |s: &mut State| crate::views::number_keys(s, &rune::KeyEvent::from(rune::Key::Escape), &mut Tx::default());
        for (name, open) in over {
            let mut s = fresh();
            s.demo_sign_in();
            open(&mut s);
            assert!(!s.peek_takes_escape(), "{name}");
            assert!(escape(&mut s) && s.auth().is_some(), "{name}");
            if s.menu.is_none() && name.starts_with("a menu") {
                assert!(s.safety.site_card && !s.peek_takes_escape(), "one at a time");
                assert!(escape(&mut s) && s.auth().is_some());
            }
            assert!(s.peek_takes_escape(), "{name} is gone");
            assert!(escape(&mut s) && s.auth().is_none(), "{name}");
        }
        let mut s = fresh();
        s.demo_quick_links();
        s.add_quick_link();
        assert!(s.top_overlay().is_some());
        assert!(escape(&mut s) && s.library.editing.is_none() && s.top_overlay().is_none());
    }

    #[test]
    fn the_burner_keeps_its_one_tab_whatever_its_page_opens() {
        let mut s = fresh();
        s.open_burner();
        s.new_tab("https://a.test/");
        let key = s.model.active.unwrap();
        let tabs = s.current().tabs.len();
        let (from, url) = (Url::parse("https://a.test/").ok(), |host: &str| Url::parse(&format!("https://{host}/")).unwrap());
        let on_page = |s: &State, host: &str| (s.current().tabs.len(), s.model.active) == (tabs, Some(key)) && s.tab(key).unwrap().host == host;
        let open = |url, background| engine::Event::OpenTab { url, from: from.clone(), background, split: false };
        for (host, background) in [("b.test", false), ("c.test", true)] {
            crate::web::kit_event(&mut s, key, open(url(host), background));
            assert!(on_page(&s, host) && browser_core::tabs::link_opener(&s.core, key) == Some(from.clone()), "judged as the page's link");
        }
        crate::web::kit_event(&mut s, key, engine::Event::PeekLink(url("d.test"), from.clone()));
        assert!(on_page(&s, "d.test") && s.tools.peek.is_none());
        s.open_beside(key, "https://e.test/", None, false);
        assert!(on_page(&s, "e.test"));
    }

    #[test]
    fn a_page_opens_nothing_once_its_space_is_left() {
        let mut s = fresh();
        s.new_tab("https://a.test/");
        let normal = s.model.active.unwrap();
        let (url, from) = (Url::parse("https://late.test/").unwrap(), Url::parse("https://a.test/").ok());
        let late = |s: &mut State, key| {
            for background in [false, true] {
                crate::web::kit_event(s, key, engine::Event::OpenTab { url: url.clone(), from: from.clone(), background, split: false });
            }
            crate::web::kit_event(s, key, engine::Event::PeekLink(url.clone(), from.clone()));
        };
        s.open_burner();
        s.new_tab("https://b.test/");
        let burner = s.model.active.unwrap();
        let tabs = |s: &State| s.current().tabs.iter().map(|t| (t.key, t.host.clone())).collect::<Vec<_>>();
        let before = tabs(&s);
        late(&mut s, normal);
        assert_eq!((tabs(&s), s.model.active), (before, Some(burner)), "a tab in the background while the burner shows");
        s.switch_space(0);
        assert!(!s.model.burner_shown());
        let before = tabs(&s);
        late(&mut s, burner);
        assert_eq!((tabs(&s), s.model.active, s.tools.peek.is_some()), (before, Some(normal), false), "the burner just left");
    }

    #[test]
    fn a_link_no_page_may_open_gives_a_notice_and_no_tab() {
        let mut s = fresh();
        s.new_tab("https://a.test/");
        let key = s.model.active.unwrap();
        let from = Url::parse("https://a.test/").ok();
        let said = |s: &mut State| {
            let text = s.tab_safety().and_then(|t| t.notice.as_ref()).map(|n| n.text.clone());
            s.dismiss_notice();
            text
        };
        for link in ["file:///etc/passwd", "data:text/html,hi", "chrome://version/"] {
            s.open_beside(key, link, Some(from.clone()), false);
            assert!(said(&mut s).is_some_and(|n| n.contains("does not open")), "{link}");
            s.open_peek(Some(key), link, Some(from.clone()));
            assert!(said(&mut s).is_some() && s.tools.peek.is_none(), "{link}");
        }
        assert_eq!((s.current().tabs.len(), s.model.active), (1, Some(key)));
    }

    #[test]
    fn showing_another_tab_closes_the_peek() {
        let mut s = fresh();
        s.new_tab("https://a.test/");
        let first = s.model.active.unwrap();
        s.new_tab("https://b.test/");
        s.open_peek(s.model.active, "https://c.test/", None);
        s.select_key(first);
        assert!(s.tools.peek.is_none());
        assert_eq!(s.current().tabs.len(), 2);
    }

    #[test]
    fn a_peek_counts_as_a_visit_once_kept() {
        let mut s = fresh();
        s.new_tab("https://a.test/");
        s.open_peek(s.model.active, "https://b.test/", None);
        let peek = s.tools.peek.as_ref().unwrap().key;
        s.record_visit(peek, "https://b.test/", "B");
        assert!(!s.history().iter().any(|h| h.url == "https://b.test/"));
        s.keep_peek(false);
        assert!(s.history().iter().any(|h| h.url == "https://b.test/"));
    }
}
