// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Agent control (S22, S31): listens for agents while the user has it on, runs the core's
//! `agent::control` effects on the agent's own window or on the user's tabs, and draws its bar.
//! Where WebKit shows pages, agents act on its pages only. Elsewhere they have a window of their own,
//! whose Chromium pages are made with the agent's gate and without passkeys (`web::rules`).

use std::cell::RefCell;
use std::collections::HashSet;
use std::io::BufReader;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use browser_core::agent::control::{Banner, Choice, Controller, Ctx, Effect, MAX_TEXT_CHARS, Op, Page, Raw};
use browser_core::agent::mcp::{self, Outcome};
use browser_core::agent::{self as core_agent, Mode, SETTING, SETTING_PROFILE, SETTING_TABS, Tool};
use browser_core::layout::TabPlacement;
use browser_core::tabs::TabKey;
use engine::agent_scripts::Gate;
use engine::agent_socket::{Server, Stream};
use engine::osr::OsrView;
use rune::{El, Tx, Waker, WindowHandle, col, el, row, spacer, text};
use shield::ShieldLevel;
use store::{Id, WebEngine};
use url::Url;

use crate::design::{Palette, radius, size, space, text as type_};
use crate::icons::glyph;
use crate::native::WebView;
use crate::safety::Look;
use crate::settings::{group, setting_row, switch, value_row};
use crate::state::State;
use crate::state::windows::Start;
use crate::tip::Tip;

const TICK: Duration = Duration::from_millis(100);
/// How long an action waits for the page of a tab that was just opened or woken.
const WAKING: Duration = Duration::from_secs(8);
/// Whether an agent may use the user's profile or tabs here: only where a page that is open already
/// can have its passkeys turned off, or has none (`docs/port-backlog.md`).
const SIGNED_IN: bool = crate::native::WEBKIT;
const NO_WINDOW: &str = "Tarn could not open a window for the agent.";

type Reply = Sender<Outcome>;
type Sites = Rc<RefCell<Option<HashSet<String>>>>;

enum Msg {
    Call {
        conn: u64,
        client: Option<String>,
        session: Option<String>,
        tool: Tool,
        reply: Reply,
    },
    Closed(u64),
    Raw(u64, Raw<TabKey>),
    /// A page the agent uses tried to open a site it may not use.
    Held(TabKey, Url),
    /// The user closed the agent's window.
    WindowGone,
}

pub struct Agent {
    send: Sender<Msg>,
    inbox: Receiver<Msg>,
    /// The three switches, as stored.
    pub on: bool,
    pub profile_on: bool,
    pub tabs_on: bool,
    /// The socket, which exists only while agent control is on.
    listening: Option<Server>,
    refused: bool,
    ctl: Controller<TabKey, Reply>,
    /// The agent's own window: its key and its handle.
    window: Option<(String, Option<WindowHandle>)>,
    /// The sites its tabs may go to; `None` lets every page through once the session is over.
    sites: Sites,
    gate: Option<Gate>,
    /// The user's tabs the agent used in this session.
    touched: HashSet<TabKey>,
    offered: Option<Id>,
    /// Actions for a page that is not there yet, and since when.
    waking: Vec<(u64, TabKey, Op, Instant)>,
    /// The question shown and since when: its buttons wait, so nothing can time a click onto one.
    asked: (u64, Instant),
    ticked: Instant,
}

impl Agent {
    pub fn new(disk: &store::Store) -> Agent {
        let (send, inbox) = channel();
        let on = |key| disk.setting(key).ok().flatten().as_deref() == Some("on");
        Agent {
            send,
            inbox,
            on: on(SETTING),
            profile_on: on(SETTING_PROFILE),
            tabs_on: on(SETTING_TABS),
            listening: None,
            refused: false,
            ctl: Controller::default(),
            window: None,
            sites: Rc::default(),
            gate: None,
            touched: HashSet::new(),
            offered: None,
            waking: Vec::new(),
            asked: (0, Instant::now()),
            ticked: Instant::now(),
        }
    }
}

/// `tarn <command>` and `tarn --mcp`: the process answers an agent's shell instead of opening a
/// window, and leaves with the code returned.
pub fn command_line() -> Option<i32> {
    let args: Vec<String> = std::env::args().collect();
    let dir = crate::own::data_dir()?;
    if let Some(code) = core_agent::cli::main(&args, &dir) {
        return Some(code);
    }
    (args.get(1).map(String::as_str) == Some("--mcp")).then(|| match engine::agent_socket::relay(&dir, core_agent::NOT_RUNNING) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("tarn: {e}");
            1
        }
    })
}

fn serve(conn: u64, stream: &Stream, send: &Sender<Msg>, wake: &Waker) {
    let Ok(reader) = stream.try_clone() else { return };
    let tell = |msg| {
        let sent = send.send(msg).is_ok();
        wake();
        sent
    };
    mcp::serve(BufReader::new(reader), stream, |client, session, tool| {
        let (reply, answer) = channel();
        if !tell(Msg::Call { conn, client: client.map(str::to_owned), session: session.map(str::to_owned), tool, reply }) {
            return Outcome::Error(core_agent::STOPPED.into());
        }
        engine::agent_socket::await_answer(&answer, stream).unwrap_or_else(|| {
            tell(Msg::Closed(conn));
            Outcome::Error(core_agent::STOPPED.into())
        })
    })
    .ok();
    tell(Msg::Closed(conn));
}

impl State {
    /// One of the three switches in Settings; the socket and a running session follow at once.
    pub fn set_agent_switch(&mut self, key: &'static str, on: bool) {
        if self.core.disk.set_setting(key, if on { "on" } else { "off" }).is_err() {
            return;
        }
        match key {
            SETTING => (self.agent.on, self.agent.refused) = (on, false),
            SETTING_PROFILE => self.agent.profile_on = on,
            _ => self.agent.tabs_on = on,
        }
    }

    /// Whether the window shown is the agent's own.
    fn agents_window(&self) -> bool {
        self.agent.window.as_ref().is_some_and(|(key, _)| *key == self.at)
    }

    /// Where `key`'s page may go while an agent uses it; `None` for a page no agent uses.
    pub fn agent_gate(&self, key: TabKey) -> Option<Gate> {
        self.agent.gate.clone().filter(|_| self.agents_window() || self.agent.touched.contains(&key))
    }

    /// Holds a WebKit page an agent uses to its sites, before it loads, and keeps passkeys from it;
    /// the user's own pages follow their passkey switch.
    pub fn gate_page(&self, key: TabKey, view: &WebView) {
        // The burner's one tab follows a pop-up's address itself, which a view of its own would load as well.
        crate::native::keep_openers(view, !self.model.burner_shown() || self.model.tab(key).is_none());
        self.send_sites(key, view);
        let gate = self.agent_gate(key);
        view.set_passkeys(gate.is_none() && self.model.agent_profile.is_none() && browser_core::settings::passkeys(&self.core.disk));
        if gate.is_some() {
            view.set_agent_gate(gate);
        } else {
            crate::native::gate_sign_in(view, self.auth_gate(key), self.auth_redirect(key));
        }
        self.give_logins_to(key, Some(view));
    }

    /// Tells a page an agent uses the sites it may go to, where its gate cannot ask.
    fn send_sites(&self, key: TabKey, view: &WebView) {
        if self.agent_gate(key).is_some() {
            crate::native::agent_sites(view, self.agent.sites.borrow().as_ref());
        }
    }

    /// Whether `opener`'s page may open `url` in a new tab: never in the agent's window, and from a
    /// tab the agent uses only a site it may use.
    pub fn agent_admits(&self, opener: TabKey, url: Option<&Url>) -> bool {
        self.model.agent_profile.is_none() && self.agent_gate(opener).is_none_or(|gate| url.is_some_and(|u| gate(u)) && self.agent.ctl.room())
    }

    /// A tab opened from one the agent uses is the agent's too.
    pub fn agent_follow(&mut self, opener: TabKey, opened: TabKey) {
        if self.agent_gate(opener).is_some() {
            self.agent.touched.insert(opened);
            self.agent.ctl.opened(opened);
        }
    }

    pub fn agent_held(&mut self, key: TabKey, url: Url) {
        self.agent.send.send(Msg::Held(key, url)).ok();
    }

    /// The agent's own window ended.
    pub fn agent_window_ended(&mut self) {
        if self.agents_window() {
            self.agent.window = None;
            self.agent.send.send(Msg::WindowGone).ok();
        }
    }

    /// Takes what agents asked and runs what is due; whether to draw again, and when to come back.
    pub fn poll_agent(&mut self, tx: &mut Tx) -> (bool, Option<Duration>) {
        if !self.agent.on && self.agent.listening.is_none() && !self.agent.ctl.active() {
            return (false, None);
        }
        self.agent_listen(tx);
        let msgs: Vec<Msg> = self.agent.inbox.try_iter().collect();
        let mut changed = !msgs.is_empty();
        for msg in msgs {
            match msg {
                Msg::Call { conn, client, session, tool, reply } => {
                    self.agent_run(tx, |ctl, ctx| ctl.call(conn, client.as_deref(), session.as_deref(), tool, reply, ctx));
                }
                Msg::Closed(conn) => {
                    let effects = self.agent.ctl.closed(conn);
                    self.agent_apply(effects, tx);
                }
                Msg::Raw(run, raw) => self.agent_run(tx, |ctl, ctx| ctl.raw(run, raw, ctx)),
                Msg::Held(key, url) => self.agent_run(tx, |ctl, ctx| ctl.held_navigation(key, url, ctx)),
                Msg::WindowGone => {
                    let effects = self.agent.ctl.stop(core_agent::STOPPED, false, true);
                    self.agent_apply(effects, tx);
                }
            }
        }
        if !self.agent.ctl.active() {
            return (changed, None);
        }
        for (run, tab, op, since) in std::mem::take(&mut self.agent.waking) {
            self.agent_op(run, Some(tab), op, since, tx);
        }
        if self.agent.ticked.elapsed() >= TICK {
            self.agent.ticked = Instant::now();
            self.agent_run(tx, |ctl, ctx| ctl.tick(ctx));
            // The bar's buttons light up once they take a click.
            changed |= self.agent.asked.1.elapsed() < Duration::from_secs(2);
        }
        (changed, Some(TICK))
    }

    /// Opens or closes the socket as the switch says; closing it ends the session.
    fn agent_listen(&mut self, tx: &mut Tx) {
        if !self.agent.on {
            let effects = self.agent.ctl.stop(core_agent::OFF, true, false);
            self.agent_apply(effects, tx);
            if let Some(server) = self.agent.listening.take() {
                server.stop();
            }
            return;
        }
        if self.agent.listening.is_some() || self.agent.refused {
            return;
        }
        let (Some(dir), Some(wake)) = (crate::own::data_dir(), self.engine.waker.clone()) else { return };
        let send = self.agent.send.clone();
        match Server::start(&dir, core_agent::FULL, move |conn, stream| serve(conn, &stream, &send, &wake)) {
            Ok(server) => self.agent.listening = Some(server),
            Err(e) => {
                self.agent.refused = true;
                self.show_toast(format!("Agent control cannot listen: {e}"));
            }
        }
    }

    /// The user's own browser windows, the front one first.
    fn users_windows(&self) -> Vec<String> {
        let shown = |s: &State, key: &str| match s.parked.get(key) {
            Some(own) => own.users(),
            None => key == s.at && s.open && s.model.agent_profile.is_none() && !s.model.burner_shown() && s.mini.is_none(),
        };
        let mut keys: Vec<String> = std::iter::once(self.at.clone()).chain(self.parked.keys().cloned()).filter(|k| shown(self, k)).collect();
        keys.sort_by_key(|k| (*k != self.front, k.clone()));
        keys
    }

    /// Runs `f` in each of `windows` and comes back to this one.
    fn in_windows<T>(&mut self, windows: &[String], mut f: impl FnMut(&mut State) -> T) -> Vec<T> {
        let here = self.at.clone();
        let out = windows
            .iter()
            .map(|key| {
                self.show(key);
                f(self)
            })
            .collect();
        self.show(&here);
        out
    }

    fn agent_pages(&self, webkit_only: bool) -> Vec<Page<TabKey>> {
        let title = |t: &store::Tab| browser_core::command::display_title(&t.custom_title, &t.title, &t.url);
        let page = |t: &store::Tab| Page { key: self.model.key(t), url: Url::parse(&t.url).ok(), title: title(t) };
        let pages = self.model.tabs.iter().map(page);
        if !webkit_only {
            return pages.collect();
        }
        pages.filter(|p| !p.key.private && self.engine_for(p.key, p.url.as_ref().map_or("", |u| u.as_str())) == WebEngine::WebKit).collect()
    }

    /// Runs `f` with what the core needs to know now, then what it asks for.
    fn agent_run(&mut self, tx: &mut Tx, f: impl FnOnce(&mut Controller<TabKey, Reply>, &Ctx<TabKey>) -> Vec<Effect<TabKey, Reply>>) {
        let users = self.users_windows();
        let (active, mode) = (self.agent.ctl.active(), self.agent.ctl.mode());
        let (profile_on, tabs_on) = (SIGNED_IN && self.agent.profile_on, SIGNED_IN && self.agent.tabs_on);
        let mut profile = None;
        if !active {
            let front = users.first().filter(|_| profile_on).cloned();
            let shown = front.and_then(|front| self.in_windows(&[front], |s| s.model.profile()).pop().flatten());
            profile = shown.filter(|(private, _)| !private).and_then(|(_, id)| Some((id, self.core.disk.profile(id).ok()?.name)));
            self.agent.offered = profile.as_ref().map(|(id, _)| *id);
        }
        let own: Vec<String> = self.agent.window.iter().map(|(key, _)| key.clone()).collect();
        let tabs: Vec<_> = self.in_windows(&own, |s| s.agent_pages(false)).concat();
        let reads_yours = tabs_on && matches!(mode, None | Some(Mode::Tabs));
        let yours: Vec<_> = if reads_yours { self.in_windows(&users, |s| s.agent_pages(true)).concat() } else { Vec::new() };
        let acts_in = if mode == Some(Mode::Tabs) { [own, users].concat() } else { own };
        let profiles: Option<Vec<(bool, Id)>> = self.in_windows(&acts_in, |s| s.model.profile()).into_iter().collect();
        for (private, id) in profiles.iter().flatten() {
            self.engine.open_profile(&self.core, *private, *id);
        }
        let core = self.core.clone();
        // A site at Lockdown in any profile the agent acts in, or one that cannot be asked about.
        let lockdown = |u: &Url| {
            profiles
                .as_ref()
                .is_none_or(|ps| ps.iter().any(|&(private, id)| core.level(private, id, Some(u)).unwrap_or(ShieldLevel::Lockdown) == ShieldLevel::Lockdown))
        };
        let ctx = Ctx {
            enabled: self.agent.on,
            localhost: self.agent_localhost(),
            now: crate::state::now(),
            tabs: &tabs,
            profile_on,
            profile: profile.map(|(_, name)| name),
            tabs_on,
            yours: &yours,
            lockdown: &lockdown,
        };
        let effects = f(&mut self.agent.ctl, &ctx);
        self.agent_apply(effects, tx);
    }

    fn agent_localhost(&self) -> bool {
        self.core.disk.setting(browser_core::incoming::LOCALHOST_FROM_APPS).ok().flatten().as_deref() == Some("on")
    }

    fn agent_apply(&mut self, mut effects: Vec<Effect<TabKey, Reply>>, tx: &mut Tx) {
        // The agent hears nothing before the rest holds.
        effects.sort_by_key(|e| matches!(e, Effect::Reply(..)));
        for effect in effects {
            match effect {
                Effect::Reply(reply, outcome) => drop(reply.send(outcome)),
                Effect::OpenWindow => self.open_agent_window(None, tx),
                Effect::Switch(mode) => {
                    self.close_agent_window();
                    match (mode, self.agent.offered) {
                        (Mode::Profile, Some(profile)) => self.open_agent_window(Some(profile), tx),
                        (Mode::Tabs, _) => {
                            self.new_agent_gate();
                            if let Some(front) = self.users_windows().first() {
                                tx.focus_window(front.clone());
                            }
                        }
                        _ => self.agent_failed(tx),
                    }
                }
                Effect::CloseWindow => self.close_agent_window(),
                Effect::Show(asking) => {
                    let prompt = self.agent.ctl.banner().map_or(0, |b| b.prompt);
                    if asking || prompt != self.agent.asked.0 {
                        self.agent.asked = (prompt, Instant::now());
                    }
                    let to = match self.agent.ctl.mode() {
                        Some(Mode::Tabs) => self.users_windows().first().cloned(),
                        _ => self.agent.window.as_ref().map(|(key, _)| key.clone()),
                    };
                    if let Some(to) = to.filter(|_| asking) {
                        tx.focus_window(to);
                    }
                }
                Effect::Sites(Some(sites)) => {
                    let sites: HashSet<String> = sites.into_iter().collect();
                    let fewer = self.agent.sites.borrow().as_ref().is_some_and(|old| !old.is_subset(&sites));
                    *self.agent.sites.borrow_mut() = Some(sites);
                    self.each_window(|s| {
                        for (key, view) in s.pages.iter().filter_map(|(key, page)| Some((*key, page.webkit()?))) {
                            s.send_sites(key, &view);
                        }
                    });
                    if fewer {
                        crate::native::agent_sites_known();
                    }
                }
                Effect::Sites(None) => self.release_tabs(),
                Effect::Run { run, tab, op } => self.agent_op(run, tab, op, Instant::now(), tx),
            }
        }
    }

    fn agent_failed(&mut self, tx: &mut Tx) {
        let effects = self.agent.ctl.stop(NO_WINDOW, false, false);
        self.agent_apply(effects, tx);
    }

    fn new_agent_gate(&mut self) {
        // The session's sites may be set already; until then nothing passes.
        let sites: Sites = Rc::new(RefCell::new(Some(self.agent.sites.take().unwrap_or_default())));
        self.agent.sites = sites.clone();
        self.agent.gate = Some(Rc::new(move |url: &Url| sites.borrow().as_ref().is_none_or(|allowed| core_agent::gate_lets(allowed, url))));
    }

    fn open_agent_window(&mut self, profile: Option<Id>, tx: &mut Tx) {
        self.new_agent_gate();
        let front = self.front.clone();
        let handle = self.open_window_at(Start::Agent(profile), tx);
        let key = std::mem::replace(&mut self.front, front);
        self.agent.window = Some((key.clone(), handle));
        if self.in_windows(&[key], |s| s.model.agent_profile.is_none()).contains(&true) {
            self.close_agent_window();
            self.agent_failed(tx);
        }
    }

    /// Closes the agent's window; ending it wipes its throwaway profile (`State::end_window`).
    fn close_agent_window(&mut self) {
        if let Some((_, Some(handle))) = self.agent.window.take() {
            handle.close();
        }
    }

    /// The session is over: the user's tabs go anywhere again and get their passkeys back.
    fn release_tabs(&mut self) {
        *self.agent.sites.borrow_mut() = None;
        self.agent.gate = None;
        self.agent.waking.clear();
        let touched = std::mem::take(&mut self.agent.touched);
        let passkeys = browser_core::settings::passkeys(&self.core.disk);
        self.each_window(|s| {
            for key in &touched {
                if s.pages.get(key).is_some_and(crate::web::Page::is_new_window) {
                    s.close_popup(*key);
                } else if let Some(v) = s.pages.get(key).and_then(|p| p.webkit()) {
                    v.set_agent_gate(None);
                    v.set_passkeys(passkeys);
                }
                s.give_logins(*key);
            }
        });
    }

    /// Runs one action where its tab is. Its answer comes back at once or as `Msg::Raw`; a page
    /// still waking is asked again next time.
    fn agent_op(&mut self, run: u64, tab: Option<TabKey>, op: Op, since: Instant, tx: &mut Tx) {
        let windows = match self.agent.ctl.mode() {
            Some(Mode::Tabs) => self.users_windows(),
            _ => self.agent.window.iter().map(|(key, _)| key.clone()).collect(),
        };
        let holds = self.in_windows(&windows, |s| match tab {
            Some(key) => s.model.tab(key).is_some(),
            // A new tab opens where the user is, never in a private space.
            None => s.agents_window() || s.model.profile().is_some_and(|(private, _)| !private),
        });
        let window = windows.into_iter().zip(holds).find(|(_, holds)| *holds).map(|(key, _)| key);
        let raw = match window {
            Some(window) => self.in_windows(&[window], |s| s.agent_op_here(run, tab, op.clone(), since)).pop().flatten(),
            None => Some(Raw::Unavailable),
        };
        if let Some(raw) = raw {
            self.agent_run(tx, |ctl, ctx| ctl.raw(run, raw, ctx));
        }
    }

    fn agent_op_here(&mut self, run: u64, tab: Option<TabKey>, op: Op, since: Instant) -> Option<Raw<TabKey>> {
        let typed = |s: &State, url: &Url| engine::nav_policy::app_link_typed(url, s.agent_localhost());
        if let Op::Open(url) = &op {
            let Some(key) = self.model.new_tab(&self.core, url.as_str(), crate::native::WEBKIT.then_some(WebEngine::WebKit), TabPlacement::Top) else {
                return Some(Raw::Opened(None));
            };
            self.agent.touched.insert(key);
            self.model.reload_space(&self.core);
            if !typed(self, url) {
                self.set_link(key, Some(None));
            }
            self.select_key(key);
            return Some(Raw::Opened(Some(key)));
        }
        let Some(key) = tab else { return Some(Raw::Unavailable) };
        let url = self.model.tab(key).map(|t| t.url.clone()).unwrap_or_default();
        let engine = self.pages.get(&key).map_or_else(|| self.engine_for(key, &url), |p| p.engine());
        // A Chromium page has what holds an agent only if it was made in the agent's window.
        let chromium = !crate::native::WEBKIT && self.model.agent_profile.is_some();
        if engine != WebEngine::WebKit && !chromium {
            return Some(Raw::Unavailable);
        }
        self.agent.touched.insert(key);
        if op == Op::Close {
            self.close_tab(key);
            return Some(Raw::Done);
        }
        if self.model.active != Some(key) {
            self.select_key(key);
        }
        let page = self.pages.get(&key).map(|p| (p.webkit(), p.osr()));
        let Some((kit, osr)) = page.filter(|(kit, osr)| kit.is_some() || osr.is_some()) else {
            if since.elapsed() >= WAKING {
                return Some(Raw::Unavailable);
            }
            self.agent.waking.push((run, key, op, since));
            return None;
        };
        if let Some(view) = &kit {
            self.gate_page(key, view);
        }
        let send = self.agent.send.clone();
        let wake = self.engine.waker.clone();
        let answer = move |raw: Raw<TabKey>| {
            send.send(Msg::Raw(run, raw)).ok();
            if let Some(wake) = &wake {
                wake();
            }
        };
        if op == Op::Reload {
            self.reload_tab(key);
            return Some(Raw::Done);
        }
        let (Op::Load(ref url) | Op::Follow(ref url)) = op else { return self.agent_acts(op, kit, osr, answer) };
        let own = matches!(op, Op::Load(_)) && typed(self, url);
        self.live_mut(key).safety.new_load();
        self.set_link(key, (!own).then_some(None));
        match (kit, osr) {
            (Some(view), _) if own => view.load(url),
            (Some(view), _) => view.load_link(url, None),
            (_, Some(view)) if own => view.load(url.as_str()),
            (_, Some(view)) => view.load_link(url),
            _ => {}
        }
        Some(Raw::Done)
    }

    /// Everything an agent does to a page but loading an address.
    fn agent_acts(&self, op: Op, kit: Option<Rc<WebView>>, osr: Option<Rc<OsrView>>, answer: impl Fn(Raw<TabKey>) + 'static) -> Option<Raw<TabKey>> {
        macro_rules! act {
            ($v:ident => $call:expr) => {
                match (kit, osr) {
                    (Some($v), _) => $call,
                    (_, Some($v)) => $call,
                    _ => {}
                }
            };
        }
        match op {
            Op::Back => act!(v => v.back()),
            Op::Forward => act!(v => v.forward()),
            Op::Script(source) => {
                act!(v => v.agent(&source, move |raw| answer(Raw::Script(raw))));
                return None;
            }
            Op::Text(page) => {
                act!(v => v.page_text(&page, MAX_TEXT_CHARS, move |_, words| answer(Raw::Text(words))));
                return None;
            }
            Op::Screenshot(width) => {
                // Both engines take the width in points; the agent gets pixels, not a Retina double.
                let width = f64::from(width) / f64::from(self.engine.size.2).max(1.0);
                let done = move |png: Option<Vec<u8>>| answer(Raw::Png(png.map(|p| engine::agent_scripts::base64(&p))));
                match (kit, osr) {
                    (Some(view), _) => view.snapshot_png(Some(width), done),
                    (_, Some(view)) => view.thumbnail(width, done),
                    _ => {}
                }
                return None;
            }
            Op::Load(_) | Op::Follow(_) | Op::Reload | Op::Open(_) | Op::Close => {}
        }
        Some(Raw::Done)
    }

    /// The bar this window shows: every tab an agent controls is under one, with Stop in it.
    pub fn agent_banner(&self) -> Option<Banner> {
        let theirs = self.agent.ctl.mode() == Some(Mode::Tabs) && self.model.agent_profile.is_none() && !self.model.burner_shown();
        self.agent.ctl.banner().filter(|_| self.agents_window() || theirs)
    }

    fn agent_settled(&self) -> bool {
        !self.waits(self.agent.asked.1)
    }

    pub fn answer_agent(&mut self, choice: Choice, prompt: u64, tx: &mut Tx) {
        if self.agent_banner().is_some_and(|b| b.asking && choice.waits()) && !self.agent_settled() {
            return;
        }
        self.agent_run(tx, |ctl, ctx| ctl.answer(choice, prompt, ctx));
        // The next question, such as Allow All's second one, starts its own wait.
        self.agent.asked = (self.agent.ctl.banner().map_or(0, |b| b.prompt), Instant::now());
    }

    /// Stop, from the palette or a shortcut.
    pub fn agent_active(&self) -> bool {
        self.agent.ctl.active()
    }

    pub fn stop_agent(&mut self, tx: &mut Tx) {
        if self.agent.ctl.active() {
            self.answer_agent(Choice::Stop, 0, tx);
        } else {
            self.show_toast("No agent is using Tarn");
        }
    }
}

/// The agent bar, between the toolbar and the page.
pub fn bar(s: &State) -> Option<El> {
    let banner = s.agent_banner()?;
    // Tarn's own colours, on a fill the theme may only tint where they stay readable (S29).
    let p = &s.secure_palette();
    let settled = s.agent_settled();
    let buttons = banner.buttons.iter().map(|&(label, choice, primary)| {
        let waits = banner.asking && choice.waits() && !settled;
        let prompt = banner.prompt;
        crate::safety::action(&format!("agent-{label}"), label, if primary { Look::Main } else { Look::Plain }, waits, p, move |s, tx| {
            s.answer_agent(choice, prompt, tx)
        })
    });
    Some(
        col()
            .key("agent-bar")
            .role(if banner.asking { "alertdialog" } else { "status" })
            .label("Agent control")
            .w_full()
            .fill(p.float)
            .child(
                row()
                    .w_full()
                    .min_h(44.0)
                    .flex_wrap()
                    .px(space::S5)
                    .py(space::S3)
                    .gap(space::S4)
                    .center_y()
                    .child(glyph("sparkles", 15.0, if banner.asking { p.danger } else { p.accent }))
                    .child(text(browser_core::text::clean_title(&banner.text)).font(type_::BODY).color(p.ink).wrap().grow(1.0).shrink().min_w(220.0))
                    .child(row().gap(space::S2).flex_wrap().center_y().children(buttons)),
            )
            .child(el().w_full().h(1.0).fill(p.line)),
    )
}

/// The sidebar's note of an agent: at work in this window, or waiting for an answer in any.
pub fn pill(s: &State) -> Option<El> {
    let banner = s.agent.ctl.banner().filter(|b| b.asking || s.agent_banner().is_some())?;
    let p = &s.secure_palette();
    let (words, role, ink, mark) =
        if banner.asking { ("Agent needs you", "alert", p.danger, p.danger) } else { ("Agent at work", "status", p.ink, p.ink_muted) };
    Some(
        row()
            .key("agent-pill")
            .role(role)
            .label(format!("{words}: {}", browser_core::text::bounded_title(&banner.text)))
            .tip(&banner.text, None)
            .description("")
            .mx(space::S4)
            .mb(space::S2)
            .px(space::S5)
            .py(space::S4)
            .gap(space::S4)
            .radius(radius::row())
            .fill(p.float)
            .center_y()
            .child(glyph("sparkles", size::ICON, mark))
            .child(text(words).font(type_::BODY).color(ink).truncate().grow(1.0).min_w(0.0)),
    )
}

/// Settings › AI's part about agents: the switches, how to connect one and what it did.
pub fn settings(s: &State, p: &Palette) -> Vec<El> {
    use crate::settings::heading;
    let a = &s.agent;
    let flip = |key: &'static str, on: bool| switch(key.into(), on, p, move |s| s.set_agent_switch(key, !on));
    let mut rows = vec![setting_row("Let AI agents control Tarn", core_agent::DETAIL, flip(SETTING, a.on), p)];
    if a.on && SIGNED_IN {
        rows.push(setting_row("Let agents use your profile", core_agent::DETAIL_PROFILE, flip(SETTING_PROFILE, a.profile_on), p));
        rows.push(setting_row("Let agents use your tabs", core_agent::DETAIL_TABS, flip(SETTING_TABS, a.tabs_on), p));
    }
    let mut out = vec![heading("Agent control", p), group(rows, p)];
    if !a.on {
        return out;
    }
    let small = |words: String| text(words).font(type_::LABEL.lh(17.0)).color(p.ink_faint).wrap();
    if SIGNED_IN && (a.profile_on || a.tabs_on) {
        out.push(small("Agents work in WebKit only: they see your tabs that run in WebKit, with the sign-ins you made there.".into()).px(space::S2));
    }
    let exe = std::env::current_exe().map_or_else(|_| "tarn".into(), |p| p.display().to_string());
    let steps = core_agent::setup_steps(&exe).into_iter().enumerate().map(|(ix, (agent, place, command))| {
        let copied = command.clone();
        col()
            .w_full()
            .py(space::S4)
            .gap(space::S3)
            .child(row().center_y().child(text(agent).font(type_::STRONG).color(p.ink)).child(spacer()).child(
                crate::views::button(format!("agent-setup-{ix}"), "copy", "Copy", p).on_press(move |s: &mut State, tx: &mut Tx| {
                    tx.copy(copied.clone());
                    s.show_toast("Copied");
                }),
            ))
            .child(small(place.into()))
            .child(text(command).font(type_::LABEL.lh(17.0).mono()).color(p.ink_muted).wrap().selectable(true))
    });
    out.extend([heading("Connect an agent", p), group(steps.collect(), p)]);
    let log = a.ctl.log();
    if !log.is_empty() {
        let lines = log.into_iter().take(20).map(|e| {
            let site = e.site.map(|s| format!(" · {}", browser_core::text::bounded_origin(&s))).unwrap_or_default();
            value_row(&format!("{}{site}", e.tool), "", text(e.outcome).font(type_::LABEL).color(p.ink_faint).truncate(), p)
        });
        out.extend([heading("This session", p), group(lines.collect(), p)]);
    }
    out
}

impl State {
    /// An agent asking to connect, for the headless `--snap` scene.
    pub fn demo_agent(&mut self) {
        self.demo_tabs();
        self.agent.on = true;
        self.agent.window = Some((self.at.clone(), None));
        let ctx = Ctx {
            enabled: true,
            localhost: false,
            now: crate::state::now(),
            tabs: &[],
            profile_on: false,
            profile: None,
            tabs_on: true,
            yours: &[],
            lockdown: &|_| false,
        };
        let (reply, _) = channel();
        drop(self.agent.ctl.call(1, Some("Claude Code"), None, Tool::TabsList, reply, &ctx));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::tests::fresh;
    #[cfg(any(target_os = "macos", all(target_os = "linux", not(feature = "chromium-pages"))))]
    use crate::state::windows::MAIN;
    use crate::state::windows::enter;

    fn on(tabs: bool) -> State {
        let mut s = fresh();
        s.new_tab("https://mine.test/");
        s.set_agent_switch(SETTING, true);
        s.set_agent_switch(SETTING_TABS, tabs);
        s
    }

    fn call(s: &mut State, tool: Tool) -> Receiver<Outcome> {
        let (reply, answer) = channel();
        s.agent.send.send(Msg::Call { conn: 1, client: Some("Robot".into()), session: None, tool, reply }).unwrap();
        s.poll_agent(&mut Tx::default());
        answer
    }

    /// The window the agent was given.
    fn window(s: &State) -> String {
        s.agent.window.as_ref().unwrap().0.clone()
    }

    /// Answers the question in front as a user who read it.
    fn choose(s: &mut State, choice: Choice) {
        s.agent.asked.1 = Instant::now().checked_sub(Duration::from_secs(5)).unwrap();
        let prompt = s.agent.ctl.banner().unwrap().prompt;
        s.answer_agent(choice, prompt, &mut Tx::default());
    }

    #[test]
    fn the_bar_is_drawn_again_once_its_question_takes_a_yes() {
        let mut s = on(false);
        let _answer = call(&mut s, Tool::TabsList);
        assert!(s.agent.ctl.banner().unwrap().asking && !s.agent_settled());
        let ago = |time| Instant::now().checked_sub(time).unwrap();
        (s.agent.asked.1, s.agent.ticked, s.safety) = (ago(browser_core::prompts::BYPASS_DELAY), ago(TICK), Default::default());
        assert!(s.poll_agent(&mut Tx::default()).0 && s.agent_settled());
    }

    #[test]
    fn agent_control_starts_off_and_refuses_without_opening_anything() {
        let mut s = fresh();
        assert!(!s.agent.on && !s.agent.profile_on && !s.agent.tabs_on);
        s.agent.on = false;
        s.poll_agent(&mut Tx::default());
        assert!(s.agent.listening.is_none() && s.agent.window.is_none() && s.agent_banner().is_none());
    }

    #[test]
    fn an_agent_gets_a_strict_throwaway_window_and_nothing_before_it_is_approved() {
        let mut s = on(false);
        let answer = call(&mut s, Tool::TabsList);
        assert!(answer.try_recv().is_err(), "it waits for the user");
        assert!(s.agent_banner().is_none(), "the user's own window shows no bar for it");
        let key = window(&s);
        enter(&mut s, Some(&key));
        assert!(s.model.private() && s.shield() == ShieldLevel::Strict);
        s.set_shield(ShieldLevel::Standard);
        assert_eq!(s.shield(), ShieldLevel::Strict, "its level is never lowered");
        assert!(s.agent_banner().is_some_and(|b| b.asking));
        choose(&mut s, Choice::Deny);
        assert!(matches!(answer.try_recv(), Ok(Outcome::Error(_))));
        assert!(matches!(call(&mut s, Tool::TabsList).try_recv(), Ok(Outcome::Error(e)) if e == core_agent::DENIED), "a denied agent may not ask again");
    }

    #[test]
    fn a_question_takes_no_answer_the_moment_it_appears_but_stop_always_works() {
        let mut s = on(false);
        call(&mut s, Tool::TabsList);
        let key = window(&s);
        enter(&mut s, Some(&key));
        let prompt = s.agent.ctl.banner().unwrap().prompt;
        s.answer_agent(Choice::Act, prompt, &mut Tx::default());
        assert!(s.agent.ctl.mode().is_none(), "too early");
        choose(&mut s, Choice::Act);
        assert_eq!(s.agent.ctl.mode(), Some(Mode::Throwaway));
        s.stop_agent(&mut Tx::default());
        assert!(!s.agent.ctl.active() && s.agent.gate.is_none());
    }

    #[test]
    fn allow_all_needs_its_second_answer_and_ask_again_takes_it_back() {
        let mut s = on(false);
        call(&mut s, Tool::TabsList);
        let key = window(&s);
        enter(&mut s, Some(&key));
        choose(&mut s, Choice::Act);
        let offers = |s: &State, choice| s.agent.ctl.banner().unwrap().buttons.iter().any(|(_, c, _)| *c == choice);
        choose(&mut s, Choice::AllowAll);
        assert!(offers(&s, Choice::Back) && !offers(&s, Choice::AskAgain), "it asks a second time, naming the agent");
        assert!(s.agent.ctl.banner().unwrap().text.contains("Robot"));
        let prompt = s.agent.ctl.banner().unwrap().prompt;
        s.answer_agent(Choice::AllowAll, prompt, &mut Tx::default());
        assert!(!offers(&s, Choice::AskAgain), "a double click does not answer it");
        choose(&mut s, Choice::AllowAll);
        assert!(offers(&s, Choice::AskAgain));
        choose(&mut s, Choice::AskAgain);
        assert!(offers(&s, Choice::AllowAll));
    }

    #[cfg(any(windows, all(target_os = "linux", feature = "chromium-pages")))]
    #[test]
    fn an_agent_is_never_offered_the_users_profile_or_tabs() {
        let mut s = on(true);
        s.set_agent_switch(SETTING_PROFILE, true);
        s.poll_agent(&mut Tx::default());
        call(&mut s, Tool::TabsList);
        let key = window(&s);
        enter(&mut s, Some(&key));
        assert!(!s.agent.ctl.banner().unwrap().buttons.iter().any(|(_, c, _)| matches!(c, Choice::Tabs | Choice::Profile)));
        choose(&mut s, Choice::Act);
        assert_eq!(s.agent.ctl.mode(), Some(Mode::Throwaway));
    }

    #[cfg(all(target_os = "linux", not(feature = "chromium-pages")))]
    #[test]
    fn the_users_profile_and_tabs_are_offered_behind_a_switch_each_and_never_private_or_at_lockdown() {
        let offered = |profile: bool, tabs: bool, private: bool| {
            let mut s = fresh();
            s.new_tab("https://mine.test/");
            assert!(!s.agent.profile_on && !s.agent.tabs_on, "each starts off");
            s.set_agent_switch(SETTING, true);
            for (key, on) in [(SETTING_PROFILE, profile), (SETTING_TABS, tabs)] {
                if on {
                    s.set_agent_switch(key, true);
                }
            }
            if private {
                s.private_space();
                s.new_tab("https://secret.test/");
            }
            call(&mut s, Tool::TabsList);
            let key = window(&s);
            enter(&mut s, Some(&key));
            let has = |choice| s.agent.ctl.banner().unwrap().buttons.iter().any(|(_, c, _)| *c == choice);
            (has(Choice::Profile), has(Choice::Tabs))
        };
        for (profile, tabs) in [(false, false), (true, false), (false, true), (true, true)] {
            assert_eq!(offered(profile, tabs, false), (profile, tabs));
        }
        assert!(!offered(true, true, true).0, "a private space is no profile to act in");

        let mut s = on(true);
        s.set_shield(ShieldLevel::Lockdown);
        s.private_space();
        s.new_tab("https://secret.test/");
        s.switch_space(0);
        call(&mut s, Tool::TabsList);
        let key = window(&s);
        enter(&mut s, Some(&key));
        choose(&mut s, Choice::Tabs);
        choose(&mut s, Choice::AllowAll);
        choose(&mut s, Choice::AllowAll);
        let Ok(Outcome::Text(list)) = call(&mut s, Tool::TabsList).try_recv() else { panic!("the list needs no question") };
        assert!(!list.contains("secret.test") && !list.contains("mine.test"), "neither a private tab nor one at Lockdown is named: {list}");
        assert!(call(&mut s, Tool::ReadText { tab: 1 }).try_recv().is_err(), "even Allow All lets no page at Lockdown through");
    }

    #[test]
    fn the_sidebar_says_that_an_agent_needs_the_user_in_a_window_without_its_bar() {
        let mut s = on(false);
        assert!(pill(&s).is_none());
        call(&mut s, Tool::TabsList);
        let shown = |s: &State| pill(s).and_then(|e| e.label_ref().map(str::to_owned));
        assert!(!s.agents_window() && s.agent_banner().is_none());
        assert!(shown(&s).is_some_and(|l| l.starts_with("Agent needs you: ")));
        let key = window(&s);
        enter(&mut s, Some(&key));
        choose(&mut s, Choice::Act);
        assert!(shown(&s).is_some_and(|l| l.starts_with("Agent at work: ")));
        enter(&mut s, Some(crate::state::windows::MAIN));
        assert!(pill(&s).is_none(), "at work in another window");
    }

    #[test]
    fn a_tab_an_agent_uses_gets_its_saved_logins_back_with_the_sessions_end() {
        thread_local!(static GIVEN: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) });
        let mut s = on(true);
        s.give_vault = |_, _, vault, _| GIVEN.set(Some(vault.is_some()));
        let key = s.model.active.unwrap();
        s.pages.insert(key, crate::web::tests_page());
        s.set_switch(browser_core::passwords::AUTOFILL, true);
        assert_eq!((GIVEN.take(), s.fills_passwords()), (Some(crate::passwords::AVAILABLE), crate::passwords::AVAILABLE));
        s.agent.gate = Some(Rc::new(|_: &Url| true));
        s.agent.touched.insert(key);
        s.give_logins(key);
        assert_eq!((GIVEN.take(), s.fills_passwords()), (Some(false), false));
        s.release_tabs();
        assert_eq!((GIVEN.take(), s.fills_passwords()), (Some(crate::passwords::AVAILABLE), crate::passwords::AVAILABLE));
    }

    #[test]
    fn a_link_in_a_tab_an_agent_uses_opens_no_peek() {
        let mut s = on(true);
        let key = s.model.active.unwrap();
        let peek = |s: &mut State| crate::web::kit_event(s, key, engine::Event::PeekLink(Url::parse("https://mine.test/b").unwrap(), None));
        s.agent.gate = Some(Rc::new(|_: &Url| true));
        s.agent.touched.insert(key);
        peek(&mut s);
        assert!(s.tools.peek.is_none());
        s.agent.touched.clear();
        peek(&mut s);
        assert!(s.tools.peek.is_some());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_window_that_waits_for_its_tab_ends_with_the_agents_session() {
        let mut s = on(true);
        let key = s.model.active.unwrap();
        s.agent.gate = Some(Rc::new(|_: &Url| true));
        s.agent.touched.insert(key);
        let popup = crate::native::Popup { url: Url::parse("https://mine.test/new").ok(), link: true, page: Box::new(()) };
        crate::web::kit_event(&mut s, key, engine::Event::Popup(popup));
        assert_eq!(s.model.tabs.len(), 2);
        s.release_tabs();
        assert_eq!(s.model.tabs.iter().map(|t| t.id).collect::<Vec<_>>(), [key.id]);
    }

    // Elsewhere agents have no such mode.
    #[cfg(any(target_os = "macos", all(target_os = "linux", not(feature = "chromium-pages"))))]
    #[test]
    fn in_the_users_tabs_private_ones_stay_out_of_reach_and_every_window_shows_the_bar() {
        let mut s = on(true);
        s.new_tab("https://kit.test/");
        let kit = s.model.active.unwrap();
        s.core.disk.set_tab_web_engine(kit.id, Some(WebEngine::WebKit)).unwrap();
        s.model.reload_space(&s.core);
        let hosts = |s: &State| s.agent_pages(true).into_iter().filter_map(|p| p.url?.host_str().map(str::to_owned)).collect::<Vec<_>>();
        assert!(hosts(&s).contains(&"kit.test".to_owned()));
        call(&mut s, Tool::TabsList);
        let key = window(&s);
        enter(&mut s, Some(&key));
        choose(&mut s, Choice::Tabs);
        enter(&mut s, Some(MAIN));
        assert_eq!(s.agent.ctl.mode(), Some(Mode::Tabs));
        assert!(s.agent_banner().is_some_and(|b| b.buttons.iter().any(|(_, c, _)| *c == Choice::Stop)));
        s.private_space();
        s.new_tab("https://secret.test/");
        assert!(hosts(&s).is_empty());
        s.switch_space(0);
        s.agent.touched.insert(kit);
        assert!(s.agent_gate(kit).is_some_and(|gate| !gate(&Url::parse("https://other.test/").unwrap())), "no site is allowed at first");
        s.set_agent_switch(SETTING, false);
        s.poll_agent(&mut Tx::default());
        assert!(!s.agent.ctl.active() && s.agent_gate(kit).is_none() && s.agent_banner().is_none(), "switching it off lets go of every tab");
    }

    #[cfg(any(target_os = "macos", all(target_os = "linux", not(feature = "chromium-pages"))))]
    #[test]
    fn use_my_logins_opens_the_users_profile_as_it_is_and_leaves_it_when_the_window_closes() {
        let mut s = on(false);
        s.set_agent_switch(SETTING_PROFILE, true);
        let profile = s.model.profile().unwrap();
        s.set_shield(ShieldLevel::Lockdown);
        call(&mut s, Tool::TabsList);
        let key = window(&s);
        enter(&mut s, Some(&key));
        choose(&mut s, Choice::Profile);
        let key = window(&s);
        enter(&mut s, Some(&key));
        assert_eq!(s.agent.ctl.mode(), Some(Mode::Profile));
        assert!(s.model.profile() == Some(profile) && !s.model.agent_throwaway() && s.shield() == ShieldLevel::Lockdown);
        crate::state::windows::closed(&mut s, &mut Tx::default());
        s.poll_agent(&mut Tx::default());
        assert!(!s.agent.ctl.active() && s.core.disk.profile(profile.1).is_ok());
        enter(&mut s, Some(MAIN));
        assert_eq!(s.current().tabs.len(), 1, "the user's own tabs are untouched");
    }

    #[test]
    fn closing_the_agents_window_ends_its_session_and_wipes_its_profile() {
        let mut s = on(false);
        call(&mut s, Tool::TabsList);
        let key = window(&s);
        enter(&mut s, Some(&key));
        choose(&mut s, Choice::Act);
        let (_, profile) = s.model.profile().unwrap();
        crate::state::windows::closed(&mut s, &mut Tx::default());
        s.poll_agent(&mut Tx::default());
        assert!(!s.agent.ctl.active() && s.agent.window.is_none());
        assert!(!s.core.profiles.borrow().contains_key(&(true, profile)));
        assert_eq!(s.current().tabs.len(), 1, "the user's own tabs are untouched");
    }
}
