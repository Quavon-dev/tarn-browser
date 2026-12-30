// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What stands between a page and the user: the questions a page asks, the pages Shield or a
//! certificate stopped, notices about what was blocked, and links for other apps. Decisions come
//! from `browser_core`; `crate::safety` draws this state.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use browser_core::cert_error::{CertError, CertPage, Step};
use browser_core::https_page::{Failure, HttpsPage, Upgrade};
use browser_core::permissions::{Standing, permission_origin, standing};
use browser_core::site::{POPUPS, popup_origin, site_host};
use engine::nav_policy::{self, Decision, Source};
use engine::{Event, Prompt, PromptKind, Protection};
use rune::Tx;
use shield::Category;
use store::Counter;
use url::Url;

use super::*;

/// Shown in place of a page whose load was stopped; nothing of the site is loaded.
#[derive(Clone, PartialEq)]
pub enum Stopped {
    Listed { url: Url, category: Category },
    Https(HttpsPage),
    Cert(Box<CertPage>),
}

impl Stopped {
    /// Whether the load itself failed; Chromium then shows an error page of its own underneath.
    fn failed(&self) -> bool {
        matches!(self, Stopped::Cert(_) | Stopped::Https(HttpsPage { failure: Some(_), .. }))
    }
}

/// The page a card covers without having replaced it: `shown` is what the engine shows, `tab` the
/// address the tab names.
fn under_card(shown: Option<Url>, tab: &str, stopped: Option<&Stopped>, failed: bool, chromium: bool) -> Option<Url> {
    let shown = shown.filter(|u| u.as_str() != "about:blank")?;
    let covered = match stopped {
        Some(stopped) => !(chromium && stopped.failed()),
        None => failed && !chromium && Url::parse(tab).ok().as_ref() != Some(&shown),
    };
    covered.then_some(shown)
}

/// What a notice offers besides closing it.
#[derive(Clone, PartialEq)]
pub enum Offer {
    /// Load the address here as the user's own navigation.
    Open(Url),
    /// Open a link into the local network in a new tab, as the user clicked it.
    Link(Url),
    /// Open a blocked pop-up in a new tab; `origin` is the page a standing rule would be for.
    Popup { url: Url, origin: Option<String> },
    /// A site at Lockdown a Chromium page led to: only the user opens it, in WebKit.
    WebKit(Url),
    /// Translate the page at the address from this language, on this computer.
    Translate(String, String),
    /// Load a translated page again as it was.
    ShowOriginal,
    /// Make the page again with blocking on.
    Filter,
}

#[derive(Clone, PartialEq)]
pub struct Notice {
    pub text: String,
    pub offer: Option<Offer>,
    /// It only tells, so it waits while the page has the screen to itself.
    passive: bool,
    /// It is about a refused pop-up.
    popup: bool,
}

/// The one-line notices that may be glass (`AGENTS.md`, "Slim notices on glass").
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Slim {
    Popup,
    Hangs,
    External,
}

impl Slim {
    pub const ALL: [Slim; 3] = [Slim::Popup, Slim::Hangs, Slim::External];

    /// The key of its bar, which for a refused pop-up is that of every notice.
    pub fn key(self) -> &'static str {
        match self {
            Slim::Popup => "notice",
            Slim::Hangs => "page-hangs",
            Slim::External => "external",
        }
    }
}

/// Where the glass of a slim notice is, as `Safety` keeps it of the site card.
#[derive(Default)]
pub struct Glass {
    pub at: Option<[f32; 4]>,
    pub stands: Cell<Option<[f32; 4]>>,
    pub blur: Option<[f32; 4]>,
    pub view: std::cell::RefCell<Option<rune::NativeView>>,
    since: Option<Instant>,
    left: Option<Instant>,
}

/// A link for another app: the origin that asked, none for the user's own.
#[derive(Clone, PartialEq)]
pub struct External {
    pub origin: Option<String>,
    pub url: Url,
}

/// One tab's share of this state; it goes with the tab, which declines its open questions.
#[derive(Default)]
pub struct TabSafety {
    prompts: VecDeque<(u64, Prompt)>,
    /// The site whose question the user last answered here. A page that loads itself again keeps it.
    asked: Option<String>,
    pub stopped: Option<Stopped>,
    pub notice: Option<Notice>,
    /// The notice is about the page still to come, which keeps it.
    ahead: bool,
    pub external: Option<External>,
    upgrade: Upgrade,
    https_counted: bool,
    local_counted: bool,
    /// The last load the shell asked for showed its page, so the next one is that page's.
    shown: bool,
    /// The address the user opened with Open Anyway, until its page shows.
    pub anyway: Option<nav_policy::OpenedAnyway>,
}

impl TabSafety {
    /// Whether something waits that only a tab's own card can show.
    pub fn asks(&self) -> bool {
        self.questions() || self.notice.as_ref().is_some_and(|n| !matches!(n.offer, Some(Offer::Translate(..))))
    }

    /// Whether something waits that the user must see or answer before the page goes on alone.
    pub fn interrupts(&self) -> bool {
        self.questions() || self.notice.as_ref().is_some_and(|n| !n.passive)
    }

    fn questions(&self) -> bool {
        !self.prompts.is_empty() || self.stopped.is_some() || self.external.is_some()
    }

    /// What its open questions ask for, by `kind_name`.
    pub fn kinds(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.prompts.iter().map(|(_, p)| kind_name(&p.kind))
    }

    /// The page is gone: its questions are declined.
    pub fn page_gone(&mut self) {
        self.prompts.clear();
        self.external = None;
        self.shown = false;
    }

    /// The user started a load of their own.
    pub fn new_load(&mut self) {
        self.page_gone();
        (self.stopped, self.notice, self.anyway) = (None, None, None);
        self.upgrade.clear();
        self.ahead = false;
    }
}

/// What the active tab shows of all this. A guarded control works only once this has stayed the
/// same for `BYPASS_DELAY`, so a page cannot time a click to land on it.
#[derive(Clone, PartialEq, Default)]
struct Front {
    tab: Option<TabKey>,
    prompt: Option<u64>,
    stopped: Option<Stopped>,
    notice: Option<Notice>,
    external: Option<External>,
    hangs: bool,
    failed: bool,
    layout: Layout,
}

/// Whether the sidebar shows and how wide it is, the size of the page and whether the bar above it is folded away,
/// and whether the bookmarks bar stands there: what moves the controls on a page. Also whether the command bar lies over them.
type Layout = (bool, f32, (f32, f32, f32), bool, bool, bool, bool);

/// How long the site card stays opaque, as the system blurs nothing under a card that still moves.
const STANDS: Duration = Duration::from_millis(700);
/// How long the last glass of the site card may still be on screen once it moves, closes or turns opaque: two frames.
const LEAVES: Duration = Duration::from_millis(34);
/// How long after the site card moved the blur follows: the card has slid to its place, and the system has time to start it.
pub const FOLLOWS: Duration = Duration::from_millis(300);

pub struct Safety {
    front: Front,
    since: Instant,
    /// When the window last came forward or its layout moved.
    moved: Option<Instant>,
    settled: bool,
    next_prompt: u64,
    pub text: TextEdit,
    pub user: TextEdit,
    pub password: TextEdit,
    /// The Mac's owner is confirming a certificate: the page it was asked on, and the answer.
    owner: Option<(TabKey, CertPage, Receiver<bool>)>,
    /// The site card under the address's lock is open.
    pub site_card: bool,
    card_since: Option<Instant>,
    /// Where layout put it last.
    pub card_at: Option<[f32; 4]>,
    /// Where it has been glass for long enough to be seen as such; anywhere else it is opaque.
    pub card_stands: Cell<Option<[f32; 4]>>,
    /// What the blur of WebKit's pages lies on. The system can show a change of it a frame before what
    /// this shell draws, so it stays until the card's cover, or the page without the card, is on screen.
    pub card_blur: Option<[f32; 4]>,
    /// The view that does it, only while the card shows: the system draws it on even when it is hidden.
    pub card_view: RefCell<Option<rune::NativeView>>,
    card_left: Option<Instant>,
    pub slim: [Glass; 3],
    pub scripts: super::scripts::Scripts,
    pub styles: super::styles::Styles,
    card_closed: Option<Instant>,
}

const REOPEN: std::time::Duration = std::time::Duration::from_millis(500);

impl Default for Safety {
    fn default() -> Self {
        let empty = || TextEdit::new("");
        Safety {
            front: Front::default(),
            since: Instant::now(),
            moved: None,
            settled: false,
            next_prompt: 0,
            text: empty(),
            user: empty(),
            password: empty(),
            owner: None,
            site_card: false,
            card_since: None,
            card_at: None,
            card_stands: Cell::default(),
            card_blur: None,
            card_view: Default::default(),
            card_left: None,
            slim: Default::default(),
            scripts: Default::default(),
            styles: Default::default(),
            card_closed: None,
        }
    }
}

impl Safety {
    fn clear_fields(&mut self) {
        for field in [&mut self.text, &mut self.user, &mut self.password] {
            *field = TextEdit::new("");
        }
    }
}

fn is_at(stands: Option<[f32; 4]>, rect: Option<[f32; 4]>) -> bool {
    // Layout tells of no smaller move.
    stands.zip(rect).is_some_and(|(a, b)| a.iter().zip(b).all(|(a, b)| (a - b).abs() <= 0.5))
}

/// One step of a surface over the page, last laid out `at` a place and of `glass` or not: puts its `blur`
/// there and lets it stand once both have come to rest. True when a redraw is due.
fn poll_glass(
    glass: bool,
    at: Option<[f32; 4]>,
    since: &mut Option<Instant>,
    stands: &Cell<Option<[f32; 4]>>,
    blur: &mut Option<[f32; 4]>,
    left: &mut Option<Instant>,
    tx: &mut Tx,
) -> bool {
    let mut gone = false;
    if blur.is_some() && !(glass && *blur == at) {
        let stays = LEAVES.saturating_sub(left.get_or_insert_with(Instant::now).elapsed());
        gone = stays.is_zero();
        if gone {
            *blur = None;
        } else {
            tx.wake_after(stays);
        }
    } else {
        *left = None;
    }
    if !glass {
        *since = None;
        stands.set(None);
        return gone;
    }
    if at.is_none() || stands.get() == at {
        return gone;
    }
    let rests = since.get_or_insert_with(Instant::now).elapsed();
    if rests < FOLLOWS {
        tx.wake_after(FOLLOWS - rests);
        return gone;
    }
    if *blur != at {
        // Counted from here, so a stall never uncovers a blur that has only just started.
        *since = Instant::now().checked_sub(FOLLOWS);
        *blur = at;
        tx.wake_after(STANDS - FOLLOWS);
        return true;
    }
    if rests < STANDS {
        tx.wake_after(STANDS - rests);
        return gone;
    }
    stands.set(at);
    tx.animated();
    true
}

/// The name `browser_core::prompts` knows a question by.
pub fn kind_name(kind: &PromptKind) -> &'static str {
    match kind {
        PromptKind::Alert | PromptKind::Confirm | PromptKind::Text { .. } => "confirm",
        PromptKind::Camera => "camera",
        PromptKind::Microphone => "microphone",
        PromptKind::CameraAndMicrophone => "camera+microphone",
        PromptKind::Location => "location",
        PromptKind::Credentials { .. } => "credentials",
        PromptKind::ClientCertificate { .. } => "certificate",
        PromptKind::ExtensionAccess { .. } => "extension",
        PromptKind::MaliciousDownload { .. } => "malicious download",
        PromptKind::ResendForm => "resend form",
    }
}

impl State {
    pub fn tab_safety(&self) -> Option<&TabSafety> {
        self.live.get(&self.model.active?).map(|l| &l.safety)
    }

    fn safety_mut(&mut self, key: TabKey) -> &mut TabSafety {
        &mut self.live_mut(key).safety
    }

    /// Opens the site card under the lock, or closes it.
    pub fn toggle_site_card(&mut self, tx: &mut Tx) {
        let open = !self.safety.site_card && self.current_site().is_some() && self.safety.card_closed.is_none_or(|t| t.elapsed() > REOPEN);
        self.safety.site_card = open;
        self.safety.card_closed = None;
        if open {
            if self.unsaved_script().is_none() {
                self.safety.scripts = Default::default();
            }
            self.safety.styles = Default::default();
            self.menu = None;
            tx.focus_when_shown("site-card", false);
        }
    }

    /// Gives the open site card its glass once it stands; true when it is now.
    pub fn poll_site_card(&mut self, tx: &mut Tx) -> bool {
        let glass = self.safety.site_card && self.current_site().is_some() && self.active_tab().is_some_and(|t| self.site_look(t.connection).glass);
        let card = &mut self.safety;
        poll_glass(glass, card.card_at, &mut card.card_since, &card.card_stands, &mut card.card_blur, &mut card.card_left, tx)
    }

    /// The same for the slim notices.
    pub fn poll_slim(&mut self, tx: &mut Tx) -> bool {
        Slim::ALL.into_iter().fold(false, |moved, slim| {
            let glass = self.slim_look(slim).glass;
            let of = &mut self.safety.slim[slim as usize];
            moved | poll_glass(glass, of.at, &mut of.since, &of.stands, &mut of.blur, &mut of.left, tx)
        })
    }

    pub fn slim(&self, slim: Slim) -> &Glass {
        &self.safety.slim[slim as usize]
    }

    /// Whether the active tab has this notice.
    pub fn slim_shows(&self, slim: Slim) -> bool {
        self.tab_safety().is_some_and(|t| match slim {
            Slim::Popup => t.notice.as_ref().is_some_and(|n| n.popup),
            Slim::Hangs => self.page_hangs(),
            Slim::External => t.external.is_some(),
        })
    }

    /// `site_card_moved` for a slim notice.
    pub fn slim_moved(&mut self, slim: Slim, rect: [f32; 4], tx: &mut Tx) {
        let of = &mut self.safety.slim[slim as usize];
        (of.at, of.since) = (Some(rect), None);
        of.stands.set(None);
        tx.request_poll();
    }

    /// Whether a slim notice, laid out at `rect`, may show its glass. A button that still waits is drawn
    /// at half strength, which reads on the opaque fill only.
    pub fn slim_stands(&self, slim: Slim, rect: Option<[f32; 4]>) -> bool {
        !self.guarded() && is_at(self.slim(slim).stands.get(), rect)
    }

    /// The site card came to lie somewhere else, or changed its size.
    pub fn site_card_moved(&mut self, rect: [f32; 4], tx: &mut Tx) {
        (self.safety.card_at, self.safety.card_since) = (Some(rect), None);
        self.safety.card_stands.set(None);
        tx.request_poll();
    }

    /// Whether the site card, laid out at `rect`, may show its glass.
    pub fn site_card_stands(&self, rect: Option<[f32; 4]>) -> bool {
        is_at(self.safety.card_stands.get(), rect)
    }

    /// A press outside the card; the lock's own release after it must not open it again.
    pub fn close_site_card(&mut self) {
        if std::mem::take(&mut self.safety.site_card) {
            self.safety.card_closed = Some(Instant::now());
        }
    }

    fn front(&self) -> Front {
        let layout =
            (self.sidebar, self.sidebar_width, self.engine.size, self.toolbar_hidden(), self.marks_bar.get(), self.command_over(), self.assistant.open);
        let Some(t) = self.tab_safety() else { return Front { layout, ..Front::default() } };
        Front {
            tab: self.model.active,
            prompt: t.prompts.front().map(|(id, _)| *id),
            stopped: t.stopped.clone(),
            notice: t.notice.clone(),
            external: t.external.clone(),
            hangs: self.page_hangs(),
            failed: self.shows_load_error(),
            layout,
        }
    }

    /// The window came forward, or back from a page's full screen: a click that brought it there
    /// must not answer what it shows.
    pub fn came_forward(&mut self) {
        (self.safety.moved, self.safety.settled) = (Some(Instant::now()), false);
    }

    /// Whether a guarded control that shows since `since` still ignores clicks.
    pub fn waits(&self, since: Instant) -> bool {
        !browser_core::prompts::stable(self.safety.moved.map_or(since, |moved| since.max(moved)), Instant::now())
    }

    #[cfg(test)]
    pub fn tests_settle(&mut self) {
        self.safety.front = self.front();
        self.safety.since = Instant::now() - browser_core::prompts::BYPASS_DELAY;
    }

    /// Whether what the tab shows only just appeared, so a guarded control must not act yet.
    pub fn guarded(&self) -> bool {
        self.safety.front != self.front() || self.waits(self.safety.since)
    }

    pub fn front_prompt(&self) -> Option<&Prompt> {
        self.tab_safety()?.prompts.front().map(|(_, p)| p)
    }

    /// Whether the site in front has asked something before, so its next question offers to end them.
    pub fn asks_again(&self) -> bool {
        self.active_tab().zip(self.tab_safety()).is_some_and(|(tab, t)| t.asked.as_ref() == Some(&tab.host))
    }

    /// Once a frame: restarts the guard when something new shows, gives a new question the
    /// keyboard, and takes the owner's answer about a certificate. True when a redraw is due.
    pub fn poll_safety(&mut self, tx: &mut Tx) -> bool {
        let owner = self.poll_owner();
        let front = self.front();
        if front != self.safety.front {
            let (was, now) = (self.safety.front.prompt, front.prompt);
            if self.safety.front.tab.is_some() && front.tab != self.safety.front.tab {
                self.safety.site_card = false;
            }
            if front.layout != self.safety.front.layout {
                self.safety.moved = Some(Instant::now());
            }
            let shown = front.stopped.is_some() && front.stopped != self.safety.front.stopped;
            let failed = front.failed && (!self.safety.front.failed || front.tab != self.safety.front.tab);
            if front.failed != self.safety.front.failed && front.tab == self.safety.front.tab {
                tx.animated();
            }
            self.safety.front = front;
            (self.safety.since, self.safety.settled) = (Instant::now(), false);
            if now.is_some() && was != now {
                self.prepare_prompt(tx);
            } else if now.is_none() && was.is_some() {
                self.want_page_keys();
            } else if now.is_none() && shown {
                tx.focus_when_shown("stopped-page", false);
            } else if now.is_none() && failed && self.keys_rest(tx) {
                tx.focus_when_shown("retry", false);
            }
            return true;
        }
        let settles = !self.safety.settled && !self.waits(self.safety.since);
        self.safety.settled |= settles;
        settles || owner
    }

    fn prepare_prompt(&mut self, tx: &mut Tx) {
        self.safety.clear_fields();
        let Some(kind) = self.front_prompt().map(|p| p.kind.clone()) else { return };
        // A question shows with the page's origin, never over a page in full screen.
        self.with_page(|p| p.exit_fullscreen());
        self.page_fullscreen = None;
        let field = match kind {
            PromptKind::Text { default } => {
                self.safety.text = TextEdit::new(default.clone());
                self.safety.text.set_selection(0, default.len());
                "prompt-text"
            }
            PromptKind::Credentials { .. } => "prompt-user",
            _ => "prompt",
        };
        tx.focus_when_shown(field, false);
    }

    /// The stricter level of the page asking and the page it sits in.
    fn prompt_level(&self, key: TabKey, prompt: &Prompt) -> ShieldLevel {
        let Some((private, profile)) = self.profile_of(key) else { return ShieldLevel::Lockdown };
        let level = |origin: &str| self.core.level(private, profile, Url::parse(origin).ok().as_ref()).unwrap_or(ShieldLevel::Lockdown);
        level(&prompt.origin).max(prompt.top_origin.as_deref().map_or(ShieldLevel::Standard, level))
    }

    fn prompt_standing(&self, key: TabKey, prompt: &Prompt) -> Standing {
        let (Some(kind), Some((private, profile))) = (prompt.kind.permission_key(), self.profile_of(key)) else { return Standing::Ask { remember: false } };
        let asked = permission_origin(&prompt.origin, prompt.top_origin.as_deref());
        standing(self.core.store(private), profile, self.prompt_level(key, prompt), &asked, kind)
    }

    /// Whether the answer to the question in front may be kept for its site.
    pub fn may_remember(&self) -> bool {
        self.model
            .active
            .zip(self.front_prompt())
            .is_some_and(|(key, p)| matches!(p.kind, PromptKind::ExtensionAccess { .. }) || self.prompt_standing(key, p) == Standing::Ask { remember: true })
    }

    fn queue_prompt(&mut self, key: TabKey, prompt: Prompt) {
        if !self.pages.contains_key(&key) {
            return;
        }
        if prompt.kind.is_permission() {
            match self.prompt_standing(key, &prompt) {
                Standing::Allow => return prompt.accept("", None),
                Standing::Refuse => return prompt.decline(),
                Standing::Ask { .. } => {}
            }
        }
        self.push_prompt(key, prompt);
    }

    fn push_prompt(&mut self, key: TabKey, prompt: Prompt) {
        self.safety.next_prompt += 1;
        let id = self.safety.next_prompt;
        let queue = &mut self.safety_mut(key).prompts;
        if queue.len() < browser_core::prompts::MAX_QUEUED {
            queue.push_back((id, prompt));
        }
    }

    fn take_prompt(&mut self) -> Option<(TabKey, Prompt)> {
        let key = self.model.active?;
        let site = self.active_tab()?.host.clone();
        let safety = self.safety_mut(key);
        let prompt = safety.prompts.pop_front()?.1;
        safety.asked = Some(site);
        Some((key, prompt))
    }

    /// Whether a yes to the question in front waits for the guard.
    pub fn prompt_guarded(&self) -> bool {
        self.guarded()
            && self.front_prompt().is_some_and(|p| {
                p.kind.is_permission() || matches!(p.kind, PromptKind::MaliciousDownload { .. } | PromptKind::ResendForm | PromptKind::ClientCertificate { .. })
            })
    }

    /// Answers the question in front; `remember` keeps the answer for the site where it may be.
    pub fn answer_prompt(&mut self, accept: bool, remember: bool) {
        if accept && self.prompt_guarded() {
            return;
        }
        let remember = remember && self.may_remember();
        let Some((key, prompt)) = self.take_prompt() else { return };
        if remember && matches!(prompt.kind, PromptKind::ExtensionAccess { .. }) {
            return prompt.remember(accept);
        }
        if remember && let (Some(kind), Some((private, profile))) = (prompt.kind.permission_key(), self.profile_of(key)) {
            let asked = permission_origin(&prompt.origin, prompt.top_origin.as_deref());
            self.core.set_permission(private, profile, &asked, kind, Some(accept)).ok();
        }
        if accept {
            let credentials = matches!(prompt.kind, PromptKind::Credentials { .. }).then_some((&*self.safety.user.text, &*self.safety.password.text));
            prompt.accept(&self.safety.text.text, credentials);
        } else {
            prompt.decline();
        }
        self.safety.clear_fields();
    }

    /// Declines this question and every further one until the page navigates.
    pub fn silence_page(&mut self) {
        let Some((key, prompt)) = self.take_prompt() else { return };
        prompt.decline_and_silence_page();
        self.safety_mut(key).prompts.retain(|(_, p)| p.kind == PromptKind::ResendForm);
        self.safety.clear_fields();
    }

    pub fn choose_certificate(&mut self, index: usize) {
        if !self.prompt_guarded()
            && let Some((_, prompt)) = self.take_prompt()
        {
            prompt.choose(index);
        }
    }

    fn stop_page(&mut self, key: TabKey, stopped: Stopped) {
        if let Some(page) = self.pages.get(&key) {
            page.stop();
        }
        let live = self.live_mut(key);
        (live.loading, live.failed) = (false, None);
        live.safety.stopped = Some(stopped);
        crate::web::cover(self, key);
    }

    pub fn notify(&mut self, key: TabKey, text: impl Into<String>, offer: Option<Offer>) {
        let t = self.safety_mut(key);
        (t.notice, t.ahead) = (Some(Notice { text: text.into(), offer, passive: false, popup: false }), false);
    }

    /// A notice that is no warning: it does not end a page's full screen.
    pub fn notify_passively(&mut self, key: TabKey, text: impl Into<String>, offer: Option<Offer>) {
        self.notify(key, text, offer);
        if let Some(n) = &mut self.safety_mut(key).notice {
            n.passive = true;
        }
    }

    /// A notice about the page the tab is loading, which stays once that page shows.
    pub fn notify_ahead(&mut self, key: TabKey, text: impl Into<String>) {
        self.notify(key, text, None);
        self.safety_mut(key).ahead = true;
    }

    /// Whether the address a page names for a new tab is of a kind no page opens; says so, and asks
    /// about one another app opens.
    pub fn refuses_link(&mut self, key: TabKey, url: &str, from: Option<&Url>) -> bool {
        let Ok(url) = Url::parse(url) else { return false };
        if nav_policy::chromium_external(&url, Source::Popup) {
            crate::web::kit_event(
                self,
                key,
                Event::ExternalScheme { url, origin: from.map(Url::origin).filter(|o| o.is_tuple()).map(|o| o.ascii_serialization()) },
            );
        } else if nav_policy::decide_chromium(&url, Source::Popup) != Decision::Allow {
            self.notify(key, nav_policy::scheme_blocked_notice(&url), None);
        } else {
            return false;
        }
        true
    }

    /// Says that a page made without ad and tracker blocking left the site it is paused on: WebKit
    /// fixes a page's rules when it is made.
    pub fn note_unfiltered(&mut self, key: TabKey, url: &Url) {
        let Some((profile, host)) = self.profile_of(key).zip(browser_core::site::site_host(url)) else { return };
        if self.core.store(profile.0).paused_sites(profile.1).is_ok_and(|paused| !paused.iter().any(|h| h == host)) {
            let text = "Ad, tracker and cookie-banner blocking is off in this tab since it left a site where you paused it.";
            self.notify(key, text, Some(Offer::Filter));
        }
    }

    pub fn dismiss_notice(&mut self) {
        if let Some(key) = self.model.active {
            self.safety_mut(key).notice = None;
        }
    }

    /// Takes the notice's offer; `always` also lets the site open pop-ups from now on.
    pub fn take_offer(&mut self, always: bool) {
        if self.guarded() {
            return;
        }
        let Some(key) = self.model.active else { return };
        let Some(offer) = self.safety_mut(key).notice.take().and_then(|n| n.offer) else { return };
        match offer {
            Offer::Open(url) if shield::rules::local_target(&url) || self.failed_link(key, &url).is_some() => self.load_anyway(key, &url),
            Offer::Open(url) => self.navigate(url.as_str()),
            Offer::Link(url) => self.open_anyway_beside(key, &url),
            Offer::WebKit(url) => self.load_past(key, &url),
            Offer::Translate(source, page) => self.start_translation(key, source, page),
            Offer::ShowOriginal => self.with_page(|p| p.reload()),
            Offer::Filter => {
                self.drop_page(key);
                self.sync();
            }
            Offer::Popup { url, origin } => {
                if let Some(origin) = origin.filter(|_| always) {
                    self.set_popups(key, &origin, Some(true));
                }
                let from = self.pages.get(&key).and_then(|p| p.committed_url());
                self.open_beside(key, url.as_str(), Some(from), false);
            }
        }
    }

    /// Sets a site's pop-up rule, `None` for the default.
    pub fn set_popups(&mut self, key: TabKey, origin: &str, allow: Option<bool>) {
        self.set_permission(key.private, origin, POPUPS, allow);
    }

    /// Keeps or forgets a permission of the current profile.
    pub fn set_permission(&mut self, private: bool, origin: &str, kind: &str, allow: Option<bool>) {
        let Some((_, profile)) = self.model.profile().filter(|(p, _)| *p == private) else { return };
        if self.core.set_permission(private, profile, origin, kind, allow).is_err() {
            return;
        }
        match kind {
            POPUPS => crate::web::resync_shield(&self.core),
            "location" => engine::osr::forget_locations(),
            _ => {}
        }
    }

    /// Asks before a link the user typed goes to another app.
    pub fn offer_external(&mut self, url: Url) {
        let key = self.model.active;
        if let Some(key) = key {
            self.safety_mut(key).external = Some(External { origin: None, url });
        } else {
            self.show_toast("Open a page first to follow a link into another app");
        }
    }

    pub fn resolve_external(&mut self, open: bool) {
        if open && self.guarded() {
            return;
        }
        let Some(key) = self.model.active else { return };
        if let Some(external) = self.safety_mut(key).external.take().filter(|_| open)
            && !crate::native::open_external(&external.url)
        {
            self.show_toast("No app opens this link");
        }
    }

    /// Go Back: the stopped load never showed, so the tab returns to the page it had, or closes
    /// when it had none. Chromium already shows its own error page after a failed load, so there
    /// it steps to where it came from.
    pub fn leave_stopped(&mut self) {
        let Some(key) = self.model.active else { return };
        let (under, left) = (self.page_under(key), self.page_left(key));
        let Some(stopped) = self.safety_mut(key).stopped.take() else { return };
        let (back, forward) = self.live.get(&key).map_or((false, false), |l| (l.back, l.forward));
        if stopped.failed() && self.pages.get(&key).is_some_and(|p| p.osr().is_some()) {
            match (back, forward) {
                (true, _) => self.with_page(|p| p.back()),
                (_, true) => self.with_page(|p| p.forward()),
                _ => self.close_tab(key),
            }
            return;
        }
        match under {
            Some(url) => self.lift_card(key, url),
            None => match left {
                Some(url) => self.load_left(key, &url),
                None => self.close_tab(key),
            },
        }
    }

    pub fn page_under(&self, key: TabKey) -> Option<Url> {
        self.under(key, self.pages.get(&key)?.committed_url())
    }

    /// `shown`, while a card covers it.
    pub fn under(&self, key: TabKey, shown: Option<Url>) -> Option<Url> {
        let (page, live) = (self.pages.get(&key)?, self.live.get(&key)?);
        let tab = self.model.stored_tab(&self.core, key)?;
        under_card(shown, &tab.url, live.safety.stopped.as_ref(), live.failed.is_some(), page.osr().is_some())
    }

    /// The page the user came from, while a card covers a new page that has shown nothing yet.
    fn page_left(&self, key: TabKey) -> Option<Url> {
        let new = self.stands_in(key) && self.pages.get(&key).is_some_and(|p| p.committed_url().is_none());
        self.live.get(&key)?.left_page.clone().filter(|_| new)
    }

    /// Only once: should it fail too, Go Back does not lead to it again.
    fn load_left(&mut self, key: TabKey, url: &Url) {
        self.live_mut(key).left_page = None;
        self.load_in(key, url.as_str());
    }

    /// Where Back leads from a card, if not through the Back list.
    pub fn page_behind(&self, key: TabKey) -> Option<Url> {
        self.page_under(key).or_else(|| self.page_left(key))
    }

    /// Back: from a card over the page its load would have left, to that page.
    pub fn go_back(&mut self) {
        let Some(key) = self.model.active else { return };
        match self.page_under(key) {
            Some(url) => self.lift_card(key, url),
            None => match self.page_left(key) {
                Some(url) => self.load_left(key, &url),
                None => self.with_page(|p| p.back()),
            },
        }
    }

    /// A press of the mouse's back button, or of its forward one.
    pub fn step_history(&mut self, back: bool) {
        if back { self.go_back() } else { self.with_page(|p| p.forward()) }
    }

    fn lift_card(&mut self, key: TabKey, url: Url) {
        let live = self.live_mut(key);
        live.failed = None;
        (live.safety.stopped, live.safety.anyway) = (None, None);
        let retrying = std::mem::take(&mut live.loading);
        crate::web::cover(self, key);
        self.set_link(key, None);
        if let Some(page) = self.pages.get_mut(&key) {
            page.hover_link = None;
            if retrying {
                page.stop();
            }
        }
        crate::web::goes_back_to(self, key, url);
        self.sync();
    }

    /// Visit Anyway on a malware warning: lets this exact host through in this profile until Tarn
    /// quits. The adult list has no way past.
    pub fn visit_anyway(&mut self) {
        let Some(key) = self.model.active.filter(|_| !self.guarded()) else { return };
        let Some(Stopped::Listed { url, category: Category::Malware }) = self.safety_mut(key).stopped.clone() else { return };
        let (Some(profile), Some(host)) = (self.profile_of(key), site_host(&url).map(str::to_owned)) else { return };
        if let Some(rt) = self.core.profiles.borrow().get(&profile) {
            rt.rules.exceptions.borrow_mut().insert(host);
        }
        crate::web::resync_shield(&self.core);
        self.load_past(key, &url);
    }

    /// Loads the secure address, whose failure shows the page again; nothing loads the insecure one.
    pub fn try_https(&mut self) {
        let Some(key) = self.model.active else { return };
        let Some(Stopped::Https(page)) = self.safety_mut(key).stopped.clone() else { return };
        self.load_past(key, &page.url);
        self.safety_mut(key).upgrade.retry(&page);
    }

    fn cert_page(&mut self) -> Option<&mut CertPage> {
        let key = self.model.active?;
        match &mut self.safety_mut(key).stopped {
            Some(Stopped::Cert(page)) => Some(page),
            _ => None,
        }
    }

    /// Whether a certificate page may offer a way through: never for a revoked certificate, in a
    /// private space or at Lockdown (S7).
    pub fn cert_may_continue(&self, key: TabKey, error: &CertError) -> bool {
        crate::native::CERT_EXCEPTIONS && error.may_continue(key.private, self.url_level(key, &error.url))
    }

    pub fn url_level(&self, key: TabKey, url: &Url) -> ShieldLevel {
        self.profile_of(key).and_then(|(private, id)| self.core.level(private, id, Some(url))).unwrap_or(ShieldLevel::Lockdown)
    }

    pub fn cert_step(&mut self, step: Step) {
        let Some(key) = self.model.active else { return };
        let Some(error) = self.cert_page().map(|p| p.error.clone()) else { return };
        let may = self.cert_may_continue(key, &error);
        if let Some(page) = self.cert_page() {
            page.go(step, may);
        }
    }

    /// Esc on the certificate question is its Cancel; whether it was asked.
    pub fn leave_cert_question(&mut self) -> bool {
        let asked = self.cert_page().is_some_and(|p| p.step == Step::Confirm);
        if asked {
            self.cert_step(Step::Details);
        }
        asked
    }

    /// Trust Certificate: exactly this certificate is kept for the site in this profile, on the Mac
    /// and Windows once the owner confirmed with Touch ID, Windows Hello or their password (`poll_owner`).
    pub fn trust_certificate(&mut self) {
        if self.guarded() || self.safety.owner.is_some() {
            return;
        }
        let Some(key) = self.model.active else { return };
        let Some(page) = self.cert_page().map(|p| p.clone()) else { return };
        if page.trusted(key.private, self.url_level(key, &page.error.url)).is_none() {
            return;
        }
        if !crate::native::ASKS_OWNER {
            return self.keep_certificate(key, &page);
        }
        let slot = self.pages.get(&key).and_then(|p| p.slot());
        let (tx, rx) = channel();
        let waker = self.engine.waker.clone();
        crate::native::confirm_owner(slot, &page.error.owner_reason(), move |ok| {
            tx.send(ok).ok();
            if let Some(wake) = waker {
                wake();
            }
        });
        self.safety.owner = Some((key, page, rx));
    }

    fn poll_owner(&mut self) -> bool {
        let Some(ok) = self.safety.owner.as_ref().and_then(|(.., rx)| match rx.try_recv() {
            Err(std::sync::mpsc::TryRecvError::Empty) => None,
            answer => Some(answer == Ok(true)),
        }) else {
            return false;
        };
        let Some((key, page, _)) = self.safety.owner.take() else { return false };
        // The tab may show something else by now; only the page that asked is answered.
        if self.live.get(&key).and_then(|l| l.safety.stopped.as_ref()) != Some(&Stopped::Cert(Box::new(page.clone()))) {
            return false;
        }
        if !ok {
            self.notify(key, "Tarn could not confirm it is you, so the certificate was not trusted.", None);
            return true;
        }
        self.keep_certificate(key, &page);
        true
    }

    fn keep_certificate(&mut self, key: TabKey, page: &CertPage) {
        if !self.cert_may_continue(key, &page.error) {
            return;
        }
        let (Some((_, profile)), Some(e)) = (self.profile_of(key), page.trusted(key.private, self.url_level(key, &page.error.url))) else { return };
        if self.core.disk.set_cert_exception(profile, &e.host, e.port, &e.fingerprint).is_err() {
            return self.notify(key, "The certificate could not be saved.", None);
        }
        self.apply_cert_exceptions(profile);
        self.load_past(key, &page.error.url);
    }

    /// Flips a blocking switch; open pages follow on their next load.
    pub fn set_blocking(&mut self, switch: browser_core::prefs::Switch, on: bool) {
        if !self.core.set_switch(switch, on) {
            return self.warn(browser_core::prefs::not_saved(switch.key));
        }
        crate::filters::switched(&self.core);
        if on
            && browser_core::site::SET_SWITCHES.iter().any(|(_, key, _)| *key == switch.key)
            && let Some(worker) = &self.filters
        {
            worker.reload();
        }
    }

    /// The daily filter-list update: off, nothing asks GitHub and the installed lists stay.
    pub fn set_filter_updates(&mut self, on: bool) {
        let switch = browser_core::onboarding::privacy::FILTER_UPDATES;
        if !self.core.set_switch(switch, on) {
            return self.hold_warning(browser_core::prefs::not_saved(switch.key));
        }
        if let Some(worker) = &self.filters {
            worker.set_updates(on);
        }
    }

    /// Hands the profile's kept exceptions to its views; a private profile never has any.
    fn apply_cert_exceptions(&self, profile: Id) {
        if let Some(rt) = self.core.profiles.borrow().get(&(false, profile)) {
            rt.stores().for_each(|data| data.cert_exceptions().set(browser_core::cert_error::exceptions(&self.core.disk, profile)));
        }
        crate::web::seats(&self.core, (false, profile)).iter().for_each(engine::osr::clear_cert_decisions);
    }

    pub fn remove_cert_exception(&mut self, host: &str, port: u16) {
        let Some((false, profile)) = self.model.profile() else { return };
        if self.core.disk.delete_cert_exception(profile, host, port).is_err() {
            return self.hold_warning("The trusted certificate could not be removed");
        }
        self.apply_cert_exceptions(profile);
        self.sync();
    }

    /// The exceptions of a host go with its site data.
    pub fn forget_certificates(&mut self, key: TabKey, host: &str) {
        let Some((false, profile)) = self.profile_of(key) else { return };
        if self.core.disk.delete_cert_exceptions_of(profile, host).is_err() {
            return self.hold_warning(format!("The certificate trusted for {host} could not be removed"));
        }
        self.apply_cert_exceptions(profile);
    }

    /// Whether the page loads under a certificate exception, so it shows as not secure.
    pub fn cert_excepted(&self, (private, profile): (bool, Id), url: &Url) -> bool {
        !private && self.core.profiles.borrow().get(&(false, profile)).is_some_and(|rt| rt.data().cert_exceptions().covers(url))
    }

    /// Counts one event on the profile's Shield card, for the site the tab shows.
    fn count_shield(&self, key: TabKey, counter: Counter, host: Option<&str>) {
        let Some((private, profile)) = self.profile_of(key).filter(|(private, id)| self.core.keeps_records(*private, *id)) else { return };
        let page = self.model.tab(key).and_then(|t| Url::parse(&t.url).ok()).filter(|u| !shield::rules::local_target(u));
        let host = host.or_else(|| page.as_ref().and_then(site_host));
        self.core.store(private).count(profile, counter, 1, host).ok();
    }

    /// Requests Chromium's filter cancelled on the tab's page.
    pub fn count_requests(&self, key: TabKey, n: i64) {
        let Some((private, profile)) = self.profile_of(key).filter(|(private, id)| self.core.keeps_records(*private, *id)) else { return };
        let host = self.model.tab(key).and_then(|t| Url::parse(&t.url).ok());
        self.core.store(private).count(profile, Counter::ChromiumRequests, n, host.as_ref().and_then(site_host)).ok();
    }

    /// The page whose link `url` is, which failed to load: its next try is still that page's link.
    pub fn failed_link(&self, key: TabKey, url: &Url) -> Option<Option<Url>> {
        let known = browser_core::tabs::link_opener(&self.core, key);
        if known.is_some() || !self.live.get(&key).is_some_and(|l| l.safety.shown) {
            return known;
        }
        let was = Url::parse(&self.model.stored_tab(&self.core, key)?.url).ok();
        (was.as_ref() != Some(url)).then_some(was)
    }

    /// Marks the tab's next try as `failed_link` says. What lets it through stays with it.
    pub fn keep_link(&self, key: TabKey, url: &Url) {
        if !self.opened_anyway(key, url) {
            self.set_link(key, self.failed_link(key, url));
        }
    }

    /// Takes the events this module answers; gives the others back.
    pub fn safety_event(&mut self, key: TabKey, event: Event) -> Option<Event> {
        match event {
            Event::Prompt(prompt) => self.queue_prompt(key, prompt),
            Event::Committed { ref url, error_page, .. } => {
                let blank = url.as_str() == "about:blank";
                if !blank {
                    // An error page is not the link's page: the next try is still the link's.
                    if error_page {
                        self.keep_link(key, url)
                    } else {
                        self.set_link(key, None)
                    }
                    if !error_page {
                        self.keep_pinned_page(key, url.as_str());
                    }
                }
                let t = self.safety_mut(key);
                let shown = if blank { t.shown } else { !error_page };
                t.page_gone();
                t.upgrade.clear();
                t.shown = shown;
                if !blank {
                    (t.https_counted, t.local_counted) = (false, false);
                    let ahead = std::mem::take(&mut t.ahead);
                    if !error_page {
                        t.anyway = None;
                        t.stopped = None;
                        if !ahead {
                            t.notice = None;
                        }
                    }
                }
                return Some(event);
            }
            Event::Blocked { url, message, category } => {
                self.live_mut(key).blocked += 1;
                let loading = std::mem::take(&mut self.live_mut(key).loading);
                if category.is_some() {
                    self.count_shield(key, Counter::ListedStopped, None);
                }
                match category {
                    Some(category) if category.warns() => self.stop_page(key, Stopped::Listed { url, category }),
                    Some(_) => self.notify_passively(key, message, Some(Offer::Open(url))),
                    None if message == nav_policy::LOCAL_NETWORK_BLOCKED => self.local_refused(key, url, Offer::Open),
                    // The server's own refusal page is still to come, unless only a part of the page was refused.
                    None if loading && message == engine::view_policy::SIGN_IN_STOPPED => self.notify_ahead(key, message),
                    None => self.notify(key, message, None),
                }
            }
            Event::PopupBlocked(Some(url)) if self.pages.get(&key).is_some_and(|p| p.take_refused_link(&url)) => {
                self.local_refused(key, url, Offer::Link);
            }
            Event::PopupBlocked(url) => {
                if !url.as_ref().is_some_and(shield::rules::local_target) {
                    self.count_shield(key, Counter::PopupsBlocked, None);
                }
                self.offer_popup(key, url);
            }
            Event::PopupOffered(url) => self.offer_popup(key, Some(url)),
            Event::HttpsRefused(url) => match HttpsPage::refused(&url, self.url_level(key, &url)) {
                Some(page) => self.stop_page(key, Stopped::Https(page)),
                None => self.notify(key, nav_policy::HTTPS_ONLY_BLOCKED, None),
            },
            Event::CertificateError { url, problem, chain } => {
                self.stop_page(key, Stopped::Cert(Box::new(CertPage::new(CertError { url, problem, chain }))));
            }
            Event::Failed { url: Some(ref url), code, ref message } if !matches!(code, -999 | 102) => {
                let level = self.url_level(key, url);
                let page = self.safety_mut(key).upgrade.failed(url, level, Failure::from_code(code as i64), message);
                match page {
                    Some(page) => self.stop_page(key, Stopped::Https(page)),
                    None => return Some(event),
                }
            }
            Event::WebEngineRequired(url) => {
                let host = browser_core::text::bounded_origin(url.host_str().unwrap_or_default());
                self.notify(key, format!("{host} is set to Lockdown and opens in WebKit."), Some(Offer::WebKit(url)));
            }
            Event::ExternalScheme { url, origin } => {
                // Only the tab in front may ask, one question at a time.
                if self.model.active == Some(key) && self.safety_mut(key).external.is_none() {
                    self.safety_mut(key).external = Some(External { origin, url });
                }
            }
            Event::Protected(protection, host) => {
                self.live_mut(key).blocked += 1;
                let t = self.safety_mut(key);
                let (counted, counter) = match protection {
                    Protection::HttpsUpgrade => {
                        t.upgrade.record(host.as_deref());
                        (&mut t.https_counted, Counter::HttpsUpgrades)
                    }
                    Protection::LocalNetwork => (&mut t.local_counted, Counter::LocalBlocked),
                };
                if !std::mem::replace(counted, true) {
                    self.count_shield(key, counter, host.as_deref());
                }
            }
            event => return Some(event),
        }
        None
    }

    /// The notice names the address, since the page chose it.
    fn local_refused(&mut self, key: TabKey, url: Url, offer: fn(Url) -> Offer) {
        match nav_policy::open_anyway_notice(&url) {
            Some(notice) => self.notify(key, notice, Some(offer(url))),
            None => self.notify(key, format!("{} Type it in the search bar to open it.", nav_policy::LOCAL_NETWORK_BLOCKED), None),
        }
    }

    fn offer_popup(&mut self, key: TabKey, url: Option<Url>) {
        let origin = self.model.tab(key).and_then(|t| Url::parse(&t.url).ok()).map(|u| popup_origin(&u));
        let text = nav_policy::popup_blocked_notice(url.as_ref());
        let offer = url.filter(|u| nav_policy::decide(u, Source::Typed) == Decision::Allow).map(|url| Offer::Popup { url, origin });
        self.notify_passively(key, text, offer);
        if let Some(n) = &mut self.safety_mut(key).notice {
            n.popup = true;
        }
    }
}

/// Samples for the headless `--snap` scenes.
impl State {
    pub fn demo_prompt(&mut self, kind: PromptKind) {
        self.demo_tabs();
        self.demo_question(kind);
    }

    /// One more question of the tab in front.
    pub fn demo_question(&mut self, kind: PromptKind) {
        let Some(key) = self.model.active else { return };
        let message = if kind == PromptKind::Confirm { "Leave this page? Changes you made may not be saved." } else { "" };
        let prompt = Prompt::answered("https://meet.example".into(), None, true, message.into(), kind, Box::new(|_| {}), Default::default());
        self.push_prompt(key, prompt);
    }

    pub fn demo_event(&mut self, event: Event) {
        self.demo_tabs();
        if let Some(key) = self.model.active {
            self.safety_event(key, event);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(url: &str) -> (State, TabKey) {
        let mut s = crate::state::tests::fresh();
        s.new_tab(url);
        let key = s.model.active.unwrap();
        s.engine_for(key, url);
        (s, key)
    }

    #[test]
    fn back_from_a_card_in_a_new_page_loads_the_page_before_it() {
        let (left, typed) = (Url::parse("https://left.test/a?b").unwrap(), Url::parse("https://typed.test/").unwrap());
        let failed = || Event::Failed { url: Some(typed.clone()), code: -1004, message: "It failed.".into() };
        for (event, back) in
            [(failed(), State::go_back as fn(&mut State)), (listed(Category::Malware), State::go_back), (listed(Category::Malware), State::leave_stopped)]
        {
            let name = format!("{event:?}");
            let (mut s, key) = shown(typed.as_str());
            s.pages.insert(key, crate::web::tests_page());
            s.live_mut(key).left_page = Some(left.clone());
            assert!(!s.active_tab().unwrap().back, "{name}: no card yet");
            crate::web::kit_event(&mut s, key, event);
            assert!(s.stands_in(key));
            s.sync();
            assert!(s.active_tab().unwrap().back, "{name}: also with an empty Back list");
            back(&mut s);
            assert_eq!(s.model.active, Some(key), "{name}: the tab stays");
            assert_eq!(s.core.disk.tab(key.id).unwrap().url, left.as_str(), "{name}");
            assert!(!s.stands_in(key), "{name}");
            crate::web::kit_event(&mut s, key, Event::Blocked { url: left.clone(), message: String::new(), category: Some(Category::Malware) });
            assert!(s.stands_in(key) && s.page_behind(key).is_none(), "{name}: once");
            s.leave_stopped();
            assert_ne!(s.model.active, Some(key), "{name}: then Go Back closes the tab");
        }
    }

    fn listed(category: Category) -> Event {
        Event::Blocked { url: Url::parse("https://bad.test/").unwrap(), message: String::new(), category: Some(category) }
    }

    #[test]
    fn a_warned_site_shows_its_page_and_only_malware_has_a_way_past() {
        let (mut s, key) = shown("https://a.test/");
        s.safety_event(key, listed(Category::Adult));
        s.safety.front = s.front();
        s.safety.since = Instant::now() - browser_core::prompts::BYPASS_DELAY;
        s.visit_anyway();
        assert!(matches!(s.tab_safety().unwrap().stopped, Some(Stopped::Listed { .. })));
        s.safety_event(key, listed(Category::Malware));
        s.visit_anyway();
        assert!(s.tab_safety().unwrap().stopped.is_some(), "a page that just appeared takes no click");
        s.safety.front = s.front();
        s.visit_anyway();
        assert!(s.tab_safety().unwrap().stopped.is_none());
        assert_eq!(s.active_tab().unwrap().host, "bad.test");
    }

    #[test]
    fn a_tab_out_of_sight_shows_that_it_waits_for_an_answer() {
        let (mut s, key) = shown("https://a.test/");
        let prompt = Prompt::answered("https://a.test".into(), None, true, String::new(), PromptKind::Alert, Box::new(|_| {}), Default::default());
        s.push_prompt(key, prompt);
        s.sync();
        assert!(!s.tab(key).unwrap().waiting);
        s.new_tab("https://b.test/");
        assert!(s.tab(key).unwrap().waiting);
    }

    #[test]
    fn a_stopped_sign_in_is_still_told_on_the_servers_refusal_page() {
        use engine::view_policy::SIGN_IN_STOPPED;
        let (mut s, key) = shown("https://a.test/");
        let commit = |s: &mut State| {
            let url = Url::parse("https://a.test/refused").unwrap();
            s.safety_event(key, Event::Committed { url, title: String::new(), can_go_back: false, can_go_forward: false, error_page: false });
            s.tab_safety().is_some_and(|t| t.notice.is_some())
        };
        let stopped = |s: &mut State, loading: bool| {
            s.live_mut(key).loading = loading;
            s.safety_event(key, Event::Blocked { url: Url::parse("https://a.test/").unwrap(), message: SIGN_IN_STOPPED.into(), category: None });
        };
        stopped(&mut s, true);
        assert!(commit(&mut s), "the refusal page keeps it");
        assert!(!commit(&mut s), "the page after it does not");
        stopped(&mut s, false);
        assert!(!commit(&mut s), "only a part of the page was refused");
        s.notify_ahead(key, "ahead");
        s.notify(key, "now", None);
        assert!(!commit(&mut s), "a later notice is about the page shown");
    }

    #[test]
    fn a_page_left_without_blocking_says_so_away_from_the_paused_site() {
        let (mut s, key) = shown("https://a.test/");
        s.pause_site("a.test", true);
        s.note_unfiltered(key, &Url::parse("https://a.test./b").unwrap());
        s.note_unfiltered(key, &Url::parse("about:blank").unwrap());
        assert!(s.tab_safety().is_none_or(|t| t.notice.is_none()));
        s.note_unfiltered(key, &Url::parse("https://b.test/").unwrap());
        assert!(s.tab_safety().unwrap().notice.as_ref().unwrap().offer == Some(Offer::Filter));
        s.pages.insert(key, crate::web::tests_page());
        s.safety.front = s.front();
        s.safety.since = Instant::now() - browser_core::prompts::BYPASS_DELAY;
        s.take_offer(false);
        assert!(s.tab_safety().unwrap().notice.is_none());
    }

    #[test]
    fn a_link_into_the_local_network_is_refused_with_a_way_to_open_it() {
        use nav_policy::LOCAL_NETWORK_BLOCKED;
        let refused = |s: &mut State, key, url: &str| {
            s.set_link(key, Some(None));
            s.safety_event(key, Event::Blocked { url: Url::parse(url).unwrap(), message: LOCAL_NETWORK_BLOCKED.into(), category: None });
            s.tab_safety().unwrap().notice.as_ref().map(|n| (n.text.clone(), n.offer.is_some())).unwrap()
        };
        let (mut s, key) = shown("https://a.test/");
        let (says, offers) = refused(&mut s, key, "http://192.168.1.1/");
        assert!(offers && says.ends_with("was blocked: 192.168.1.1"), "{says}");
        s.tests_settle();
        s.take_offer(false);
        assert_eq!(s.active_tab().unwrap().host, "192.168.1.1");
        let device = Url::parse("http://192.168.1.1/").unwrap();
        assert!(s.opened_anyway(key, &device) && !s.opened_anyway(key, &Url::parse("http://192.168.1.2/").unwrap()));
        s.drop_page(key);
        s.load_past(key, &device);
        assert!(s.opened_anyway(key, &device), "put to sleep, or past a certificate, it is still allowed");
        assert!(browser_core::tabs::link_opener(&s.core, key).is_some(), "a restart asks again");
        crate::web::tests_commit(&mut s, key, device.as_str());
        assert!(browser_core::tabs::link_opener(&s.core, key).is_none() && !s.opened_anyway(key, &device), "shown, it is a page of its own");
        let (says, offers) = refused(&mut s, key, "http://u:p@192.168.1.1/");
        assert!(!offers && says.contains("Type it"), "{says}");
    }

    #[test]
    fn a_link_clicked_for_a_new_tab_into_the_local_network_opens_there_only_after_open_anyway() {
        let (mut s, key) = shown("https://a.test/");
        let device = Url::parse("http://192.168.1.1/").unwrap();
        s.local_refused(key, device.clone(), Offer::Link);
        let says = |s: &mut State| s.tab_safety().unwrap().notice.as_ref().map(|n| n.text.clone()).unwrap();
        assert!(says(&mut s).ends_with("was blocked: 192.168.1.1"));
        s.take_offer(false);
        assert_eq!(s.model.active, Some(key), "guarded");
        s.tests_settle();
        s.take_offer(false);
        let new = s.model.active.unwrap();
        assert!(new != key && s.model.tab(key).unwrap().url == "https://a.test/");
        assert!(s.model.tab(new).unwrap().url == device.as_str() && s.opened_anyway(new, &device));
        assert!(!s.opened_anyway(new, &Url::parse("http://192.168.1.2/").unwrap()), "one host");
        assert!(browser_core::tabs::link_opener(&s.core, new).is_some(), "a restart asks again");
        s.safety_event(new, Event::PopupBlocked(Some(device)));
        assert!(says(&mut s).starts_with("Blocked a pop-up window"), "a real pop-up keeps its own notice");
    }

    #[test]
    fn a_link_stays_a_link_past_a_warning_and_a_typed_address_the_users() {
        let link = |s: &State, key| browser_core::tabs::link_opener(&s.core, key);
        let bad = Url::parse("https://bad.test/").unwrap();
        for typed in [false, true] {
            let (mut s, key) = shown("https://a.test/");
            crate::web::tests_commit(&mut s, key, "https://a.test/");
            if typed {
                s.load_in(key, bad.as_str());
            }
            let from = (!typed).then(|| Url::parse("https://a.test/").ok());
            s.safety_event(key, listed(Category::Malware));
            s.tests_settle();
            s.visit_anyway();
            assert_eq!(s.model.tab(key).unwrap().url, bad.as_str());
            assert_eq!(link(&s, key), from, "past the warning");
            s.load_past(key, &bad);
            assert_eq!(link(&s, key), from, "and past a second one");
        }
    }

    #[test]
    fn a_window_that_comes_forward_or_moves_its_layout_takes_no_click_at_once() {
        let (mut s, key) = shown("https://a.test/");
        s.safety_event(key, listed(Category::Malware));
        let tx = &mut Tx::default();
        s.poll_safety(tx);
        let rest = |s: &mut State| {
            let long_ago = Instant::now() - browser_core::prompts::BYPASS_DELAY;
            (s.safety.since, s.safety.moved) = (long_ago, Some(long_ago));
        };
        rest(&mut s);
        assert!(!s.guarded() && !s.waits(s.safety.since));
        crate::state::windows::focused(&mut s, true, tx);
        assert!(s.guarded() && s.waits(s.safety.since), "the click that brought it forward");
        for change in [|s: &mut State| s.sidebar = !s.sidebar, |s: &mut State| s.resize_sidebar(s.sidebar_width, 9.0), |s: &mut State| s.engine.size.1 -= 40.0]
        {
            rest(&mut s);
            change(&mut s);
            assert!(s.guarded(), "before the next frame too");
            s.poll_safety(tx);
            assert!(s.guarded() && s.waits(s.safety.since));
        }
        s.set_switch(browser_core::prefs::SIDEBAR_TOOLBAR, false);
        s.set_switch(browser_core::prefs::HIDE_TOOLBAR, true);
        s.sidebar = true;
        s.poll_safety(tx);
        for folded in [false, true] {
            rest(&mut s);
            s.bar.toolbar = Default::default();
            if !folded {
                s.over_toolbar(true);
            }
            assert!(s.toolbar_hidden() == folded && s.guarded(), "the bar folds or unfolds and moves the page");
            s.poll_safety(tx);
            assert!(s.guarded() && s.waits(s.safety.since));
        }
        rest(&mut s);
        crate::state::windows::focused(&mut s, false, tx);
        assert!(!s.guarded());
    }

    #[test]
    fn every_question_is_drawn_again_once_it_takes_a_yes() {
        let url = |url: &str| Url::parse(url).unwrap();
        type Ask = Box<dyn Fn(&mut State)>;
        let mut asks: Vec<(String, Ask)> = vec![
            ("hang".into(), Box::new(State::demo_hang)),
            ("site".into(), Box::new(move |s| s.demo_event(listed(Category::Malware)))),
            ("pop-up".into(), Box::new(move |s| s.demo_event(Event::PopupBlocked(Some(url("https://ads.test/")))))),
            ("app".into(), Box::new(move |s| s.demo_event(Event::ExternalScheme { url: url("mailto:a@b.test"), origin: None }))),
            (
                "certificate".into(),
                Box::new(move |s| {
                    let problem = engine::cert::Problem::Untrusted;
                    s.demo_event(Event::CertificateError { url: url("https://nas.test/"), problem, chain: vec![vec![7; 32]] });
                    s.poll_safety(&mut Tx::default());
                    s.cert_page().unwrap().step = Step::Confirm;
                }),
            ),
        ];
        let kinds = [
            PromptKind::Alert,
            PromptKind::Confirm,
            PromptKind::Text { default: String::new() },
            PromptKind::Camera,
            PromptKind::Location,
            PromptKind::Credentials { realm: "Staging".into(), failed: false },
            PromptKind::ClientCertificate { names: vec!["Ada".into()] },
            PromptKind::ExtensionAccess { extension: "Vault".into(), key: "vault".into() },
            PromptKind::MaliciousDownload { file: "setup.exe".into() },
            PromptKind::ResendForm,
        ];
        asks.extend(kinds.into_iter().map(|kind| (format!("{kind:?}"), Box::new(move |s: &mut State| s.demo_prompt(kind.clone())) as Ask)));
        for (name, ask) in asks {
            let (mut s, tx) = (crate::state::tests::fresh(), &mut Tx::default());
            ask(&mut s);
            assert!(s.poll_safety(tx) && s.guarded(), "{name}: it shows and waits");
            assert!(!s.poll_safety(tx) && s.guarded(), "{name}: still");
            s.safety.since = Instant::now() - browser_core::prompts::BYPASS_DELAY;
            s.safety.moved = None;
            assert!(s.poll_safety(tx) && !s.guarded(), "{name}: it takes a yes and is drawn so");
            assert!(!s.poll_safety(tx), "{name}: once");
        }
    }

    #[test]
    fn a_certificate_is_kept_only_from_its_question_and_goes_with_the_sites_data() {
        let (mut s, key) = shown("https://a.test/");
        let url = Url::parse("https://nas.test:8443/").unwrap();
        let refused = |problem| Event::CertificateError { url: url.clone(), problem, chain: vec![vec![7; 32]] };
        let profile = s.profile_of(key).unwrap().1;
        let kept = |s: &State| !s.core.disk.cert_exceptions(profile).unwrap().is_empty();
        let page = |s: &mut State| s.cert_page().unwrap().clone();

        s.safety_event(key, refused(engine::cert::Problem::Revoked));
        s.cert_step(Step::Confirm);
        assert_eq!(page(&mut s).step, Step::Details, "never for a revoked certificate");
        // On the Mac a test has no WebKit to open a profile with, whose level is then unknown: the
        // owner's yes keeps nothing there either, nor in an engine without a way through.
        let opened = s.engine.open_profile(&s.core, false, profile);
        if !opened || !crate::native::CERT_EXCEPTIONS {
            s.safety_event(key, refused(engine::cert::Problem::Untrusted));
            s.cert_step(Step::Confirm);
            assert_eq!(page(&mut s).step, Step::Details, "never at a level that is not known");
            let asked = CertPage { step: Step::Confirm, ..page(&mut s) };
            *s.cert_page().unwrap() = asked.clone();
            for yes in [false, true] {
                let (answer, rx) = channel();
                s.safety.owner = Some((key, asked.clone(), rx));
                assert!(!s.poll_owner(), "nothing before the owner answers");
                answer.send(yes).unwrap();
                assert!(s.poll_owner() && s.safety.owner.is_none());
                assert_eq!(s.safety_mut(key).notice.take().is_some(), !yes, "a no is said");
                assert!(!kept(&s) && s.tab_safety().unwrap().stopped.is_some());
            }
            s.core.disk.set_cert_exception(profile, "nas.test", 8443, &"07".repeat(32)).unwrap();
            s.core.profiles.borrow_mut().clear();
            s.engine.open_profile(&s.core, false, profile);
            s.safety_event(key, refused(engine::cert::Problem::Untrusted));
            assert!(kept(&s) && s.tab_safety().unwrap().stopped.is_some(), "one kept elsewhere opens nothing");
            s.forget_certificates(key, "nas.test");
            assert!(!kept(&s));
            return;
        }

        s.safety_event(key, refused(engine::cert::Problem::Untrusted));
        let early = page(&mut s);
        s.keep_certificate(key, &early);
        assert!(!kept(&s), "only from the question");
        s.cert_step(Step::Confirm);
        let asked = page(&mut s);
        assert_eq!(asked.step, Step::Confirm);
        assert!(s.leave_cert_question() && !s.leave_cert_question() && page(&mut s).step == Step::Details, "Esc cancels");
        s.cert_step(Step::Confirm);
        s.trust_certificate();
        assert!(!kept(&s), "a page that just appeared takes no click");
        s.keep_certificate(key, &asked);
        assert!(kept(&s) && s.cert_excepted((false, profile), &url), "kept, and shown as not secure");
        assert!(!s.cert_excepted((false, profile), &Url::parse("https://nas.test/").unwrap()), "one port");
        assert!(s.tab_safety().unwrap().stopped.is_none(), "the page loads");
        s.forget_certificates(key, "nas.test");
        assert!(!kept(&s));

        s.core.set_site_override(false, profile, "nas.test", Some(ShieldLevel::Lockdown)).unwrap();
        s.safety_event(key, refused(engine::cert::Problem::Untrusted));
        s.cert_step(Step::Confirm);
        assert_eq!(page(&mut s).step, Step::Details, "never at Lockdown");
    }

    #[test]
    fn a_link_that_a_card_stops_names_its_site_until_go_back() {
        let (from, to) = (Url::parse("https://a.test/").unwrap(), Url::parse("http://b.test:8080/").unwrap());
        let https = || Event::HttpsRefused(to.clone());
        let blocked = |category| Event::Blocked { url: to.clone(), message: String::new(), category };
        let (strict, standard) = (ShieldLevel::Strict, ShieldLevel::Standard);
        for (event, level, card) in
            [(https(), strict, true), (blocked(Some(Category::Malware)), standard, true), (blocked(None), standard, false), (https(), standard, false)]
        {
            let (mut s, key) = shown("https://a.test/");
            s.set_shield(level);
            s.safety_mut(key).shown = true;
            let name = format!("{event:?} at {level:?}");
            let unknown_level = s.url_level(key, &to) != level;
            let card = card || unknown_level && matches!(event, Event::HttpsRefused(_));
            let named = if card { &to } else { &from };
            crate::web::kit_event(&mut s, key, event);
            assert_eq!(s.model.tab(key).unwrap().url, named.as_str(), "{name}");
            assert_eq!(s.stands_in(key), card, "{name}");
            if s.stands_in(key) {
                assert_eq!(s.failed_link(key, &to), Some(Some(from.clone())), "{name}: the next try is still the page's link");
                s.safety_mut(key).stopped = None;
                crate::web::goes_back_to(&mut s, key, from.clone());
                assert_eq!(s.model.tab(key).unwrap().url, from.as_str(), "{name}");
            }
        }
    }

    #[test]
    fn a_stopped_upgrade_shows_no_card_and_a_failed_one_does() {
        let (mut s, key) = shown("https://a.test/");
        s.set_shield(ShieldLevel::Strict);
        let upgraded = Event::Protected(Protection::HttpsUpgrade, Some("a.test".into()));
        let failed = |code| Event::Failed { url: Url::parse("https://a.test/").ok(), code, message: "No answer".into() };
        s.safety_event(key, upgraded);
        for code in [-999, 102] {
            assert!(s.safety_event(key, failed(code)).is_some(), "{code} goes on to the tab");
            assert!(s.safety_mut(key).stopped.is_none(), "{code} is no failure");
        }
        assert!(s.safety_event(key, failed(-1004)).is_none());
        assert!(matches!(s.safety_mut(key).stopped, Some(Stopped::Https(HttpsPage { failure: Some(_), .. }))));
    }

    #[test]
    fn back_from_a_card_returns_to_the_page_it_covers() {
        let (a, b) = ("https://a.test/", "https://b.test/");
        let shown = || Url::parse(a).ok();
        let bad = || Url::parse("https://bad.test/").unwrap();
        let cert = Stopped::Cert(Box::new(CertPage::new(CertError { url: bad(), problem: engine::cert::Problem::Untrusted, chain: Vec::new() })));
        let listed = Stopped::Listed { url: bad(), category: Category::Malware };
        assert_eq!(under_card(shown(), b, None, true, false), shown(), "a link that failed");
        assert_eq!(under_card(shown(), b, Some(&cert), false, false), shown());
        assert_eq!(under_card(shown(), b, Some(&listed), false, false), shown());
        assert_eq!(under_card(shown(), b, Some(&listed), false, true), shown(), "stopped before Chromium loaded anything");
        assert_eq!(under_card(shown(), b, Some(&cert), false, true), None, "Chromium went on to its own error page");
        assert_eq!(under_card(shown(), b, None, true, true), None);
        assert_eq!(under_card(shown(), a, None, true, false), None, "the page itself failed to load again");
        assert_eq!(under_card(shown(), b, None, false, false), None, "no card, only a load on its way");
        assert_eq!(under_card(None, b, None, true, false), None);
        assert_eq!(under_card(Url::parse("about:blank").ok(), b, Some(&listed), false, false), None);
    }

    #[test]
    fn a_lifted_card_gives_the_tab_its_page_back() {
        let (mut s, key) = shown("https://a.test/");
        s.set_link(key, Some(None));
        s.live_mut(key).failed = Some("It failed.".into());
        s.lift_card(key, Url::parse("https://b.test/").unwrap());
        assert!(!s.stands_in(key) && browser_core::tabs::link_opener(&s.core, key).is_none());
        assert_eq!(s.active_tab().unwrap().host, "b.test");
    }

    #[test]
    fn going_back_from_a_page_that_never_loaded_closes_its_tab() {
        let (mut s, key) = shown("https://a.test/");
        s.safety_event(key, listed(Category::Malware));
        s.leave_stopped();
        assert!(s.on_start_page());
    }

    #[test]
    fn a_blocked_pop_up_offers_its_address_and_a_rule_for_the_site() {
        let (mut s, key) = shown("https://a.test/");
        s.safety_event(key, Event::PopupBlocked(Url::parse("https://b.test/").ok()));
        s.take_offer(true);
        assert_eq!(s.current().tabs.len(), 1, "guarded");
        s.safety.front = s.front();
        s.safety.since = Instant::now() - browser_core::prompts::BYPASS_DELAY;
        s.take_offer(true);
        assert_eq!(s.active_tab().unwrap().host, "b.test");
        assert!(browser_core::tabs::link_opener(&s.core, s.model.active.unwrap()).is_some(), "it stays the page's address, not a typed one");
        let profile = s.model.profile().unwrap().1;
        assert_eq!(s.core.disk.permission(profile, "https://a.test", POPUPS).unwrap().as_deref(), Some("allow"));
    }

    #[test]
    fn a_question_waits_for_the_guard_and_silencing_the_page_ends_the_rest() {
        let (mut s, key) = shown("https://a.test/");
        let got = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let ask = |s: &mut State, kind| {
            let got = got.clone();
            let reply = Box::new(move |a: Option<(String, Option<(String, String)>)>| got.borrow_mut().push(a.is_some()));
            s.push_prompt(key, Prompt::answered("https://a.test".into(), None, false, String::new(), kind, reply, Default::default()));
        };
        ask(&mut s, PromptKind::ResendForm);
        assert!(!s.asks_again());
        s.answer_prompt(true, false);
        assert!(got.borrow().is_empty(), "a question that just appeared takes no yes");
        s.answer_prompt(false, false);
        assert_eq!(*got.borrow(), [false]);
        assert!(s.asks_again());
        ask(&mut s, PromptKind::Confirm);
        ask(&mut s, PromptKind::Alert);
        s.answer_prompt(true, false);
        s.silence_page();
        assert_eq!(*got.borrow(), [false, true, false]);
        for _ in 0..20 {
            ask(&mut s, PromptKind::Alert);
        }
        assert_eq!(got.borrow().len(), 3 + 20 - browser_core::prompts::MAX_QUEUED, "past the limit they are declined unasked");
        s.close_tab(key);
        assert_eq!(got.borrow().len(), 23, "a closed tab declines what was open");
    }

    #[test]
    fn a_camera_answer_is_not_kept_for_a_profile_whose_level_is_unknown() {
        let (mut s, key) = shown("https://a.test/");
        s.core.profiles.borrow_mut().clear();
        let reply = Box::new(|_: Option<(String, Option<(String, String)>)>| {});
        s.push_prompt(key, Prompt::answered("https://a.test".into(), None, false, String::new(), PromptKind::Camera, reply, Default::default()));
        assert!(!s.may_remember());
    }

    #[test]
    fn only_the_tab_in_front_may_ask_for_another_app() {
        let (mut s, key) = shown("https://a.test/");
        s.new_tab("https://b.test/");
        let mail = || Event::ExternalScheme { url: Url::parse("mailto:a@b.test").unwrap(), origin: Some("https://a.test".into()) };
        s.safety_event(key, mail());
        assert!(s.live[&key].safety.external.is_none());
        let front = s.model.active.unwrap();
        s.safety_event(front, mail());
        s.resolve_external(false);
        assert!(s.live[&front].safety.external.is_none());
    }
}
