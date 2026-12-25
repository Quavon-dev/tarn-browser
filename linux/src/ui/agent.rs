// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Agent control (S31) in the Linux shell: listens for agents, runs the core's `agent::control`
//! effects on the agent's window, or on the user's tabs in `Mode::Tabs`, and draws its bar.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::io::BufReader;
use std::sync::mpsc as std_mpsc;
use std::time::{Duration, Instant};

use browser_core::agent::control::{Choice, Controller, Ctx, Effect, MAX_TEXT_CHARS, Op, Page, Raw};
use browser_core::agent::mcp::{self, Outcome};
use browser_core::agent::{self, Mode, Tool};
use browser_core::incoming::LOCALHOST_FROM_APPS;
use browser_core::prefs::Switch;
use browser_core::tabs::TabKey;
use futures_channel::mpsc::{UnboundedSender, unbounded};
use futures_util::StreamExt;
use nsh_core::JsonValue;
use nsh_core::prelude::*;
use serde_json::json;
use store::Id;
use tarn_nsh_shared::controls::{described, list_row, section_with, secure_button, secure_surface};
use url::Url;

use super::tools::note;
use super::{FOCUSED, REFS, Ui, WINDOW_REFS, WINDOWS, act, act_quietly, read};
use crate::browser::Browser;
use crate::controls::{body, group, switch};
use crate::theme::{Secure, Theme};

pub const SWITCH: Switch = Switch { key: agent::SETTING, default: false };
pub const PROFILE: Switch = Switch { key: agent::SETTING_PROFILE, default: false };
pub const TABS: Switch = Switch { key: agent::SETTING_TABS, default: false };
const TICK: Duration = Duration::from_millis(100);

type Reply = std_mpsc::Sender<Outcome>;

enum Msg {
    Call { conn: u64, client: Option<String>, session: Option<String>, tool: Tool, reply: Reply },
    Closed(u64),
}

enum Wait {
    Script,
    Text,
    Shot,
}

#[derive(Default)]
struct Agent {
    tx: Option<UnboundedSender<Msg>>,
    /// Set to stop the listener, whose socket exists only while agent control is on.
    listening: Option<engine::agent_socket::Server>,
    ticking: bool,
    enabled: bool,
    /// Settings › Browsing › Links from other apps › Open localhost links from other apps, read again for each tool call.
    localhost: bool,
    ctl: Controller<TabKey, Reply>,
    window: Option<Ui>,
    /// Counts the agent windows asked for; one that mounts for an older count closes at once.
    opening: u64,
    /// What the session last said the gate lets through, for a window that opens after it.
    sites: Option<Option<Vec<String>>>,
    scripts: HashMap<u64, Wait>,
    /// The profile Use My Logins would open in, as the last question offered it.
    offered: Option<Id>,
    /// Let agents use your profile, and your tabs.
    modes: (bool, bool),
    /// Ops that arrived while the agent's window was opening, run once it has.
    waiting: Vec<(u64, Option<TabKey>, Op)>,
    /// The user's tabs the agent used in `Mode::Tabs`, gated in every window of the user's.
    used: std::collections::HashSet<TabKey>,
}

thread_local! {
    static AGENT: RefCell<Agent> = RefCell::default();
}

fn with<R>(f: impl FnOnce(&mut Agent) -> R) -> R {
    AGENT.with_borrow_mut(f)
}

pub(super) fn init() {
    let (tx, mut rx) = unbounded();
    with(|a| a.tx = Some(tx));
    Owner::detached().run(|| {
        drop(spawn(async move {
            while let Some(msg) = rx.next().await {
                on_msg(msg);
            }
        }))
    });
    let disk = &super::core().disk;
    let on = SWITCH.on(disk);
    let modes = (PROFILE.on(disk), TABS.on(disk));
    with(|a| {
        a.enabled = on;
        a.modes = modes;
    });
    if on {
        listen();
    }
}

/// Settings › Extensions & AI turned agent control on or off. Off ends a session and closes the socket.
fn set_enabled(on: bool) {
    with(|a| a.enabled = on);
    if on {
        return listen();
    }
    let effects = with(|a| a.ctl.stop(agent::OFF, true, false));
    apply(effects);
    if let Some(server) = with(|a| a.listening.take()) {
        server.stop();
    }
}

fn listen() {
    if with(|a| a.listening.is_some()) {
        return;
    }
    let Some(tx) = with(|a| a.tx.clone()) else { return };
    match engine::agent_socket::Server::start(&crate::data::root(), agent::FULL, move |conn, stream| serve(conn, stream, tx.clone())) {
        Ok(server) => {
            with(|a| a.listening = Some(server));
        }
        Err(e) => eprintln!("tarn: agent control cannot listen: {e}"),
    }
}

fn serve(conn: u64, stream: engine::agent_socket::Stream, tx: UnboundedSender<Msg>) {
    let Ok(reader) = stream.try_clone() else { return };
    let _ = mcp::serve(BufReader::new(reader), &stream, |client, session, tool| {
        let (reply, answer) = std_mpsc::channel();
        if tx.unbounded_send(Msg::Call { conn, client: client.map(str::to_owned), session: session.map(str::to_owned), tool, reply }).is_err() {
            return Outcome::Error(agent::STOPPED.into());
        }
        engine::agent_socket::await_answer(&answer, &stream).unwrap_or_else(|| {
            let _ = tx.unbounded_send(Msg::Closed(conn));
            Outcome::Error(agent::STOPPED.into())
        })
    });
    let _ = tx.unbounded_send(Msg::Closed(conn));
}

fn on_msg(msg: Msg) {
    match msg {
        Msg::Call { conn, client, session, tool, reply } => {
            let localhost =
                WINDOWS.with_borrow(|windows| windows.first().copied()).and_then(|ui| read(ui, |b| b.setting_on(LOCALHOST_FROM_APPS))).unwrap_or(false);
            with(|a| a.localhost = localhost);
            with_ctx(|ctl, ctx| ctl.call(conn, client.as_deref(), session.as_deref(), tool, reply, ctx));
        }
        Msg::Closed(conn) => {
            let effects = with(|a| a.ctl.closed(conn));
            apply(effects);
        }
    }
}

fn in_tabs() -> bool {
    with(|a| a.ctl.mode() == Some(Mode::Tabs))
}

fn users(b: &Browser) -> bool {
    b.model.agent_profile.is_none() && !b.model.burner_shown()
}

fn open_here(b: &Browser) -> bool {
    b.model.profile().is_some_and(|(private, _)| !private)
}

fn others() -> Vec<Ui> {
    let agent = with(|a| a.window.map(|w| w.window));
    WINDOWS.with_borrow(|windows| windows.iter().copied().filter(|ui| Some(ui.window) != agent).collect())
}

/// The user's windows outside a burner, the front one first.
fn user_windows() -> Vec<Ui> {
    let front = FOCUSED.with(Cell::get);
    let mut windows: Vec<Ui> = others().into_iter().filter(|ui| read(*ui, users) == Some(true)).collect();
    windows.sort_by_key(|ui| ui.window != front);
    windows
}

fn front_profile() -> Option<(Id, String)> {
    let front = user_windows().into_iter().next()?;
    read(front, |b| {
        let (_, id) = b.model.profile().filter(|_| open_here(b))?;
        Some((id, b.core.store(false).profile(id).ok()?.name))
    })
    .flatten()
}

fn user_tabs() -> Vec<Page<TabKey>> {
    let mut seen = std::collections::HashSet::new();
    user_windows().into_iter().filter_map(|ui| read(ui, pages)).flatten().filter(|p| !p.key.private && seen.insert(p.key)).collect()
}

fn pages(b: &Browser) -> Vec<Page<TabKey>> {
    b.model
        .tabs
        .iter()
        .map(|t| {
            let key = b.model.key(t);
            let page = b.pages.get(&key);
            let url = page.map(|p| p.url.as_str()).filter(|u| !u.is_empty()).unwrap_or(&t.url);
            let title = page.map(|p| p.title.clone()).filter(|t| !t.is_empty()).unwrap_or_else(|| t.title.clone());
            Page { key, url: Url::parse(url).ok(), title }
        })
        .collect()
}

/// Runs `f` with what the core needs to know now: the switches and the agent window's tabs.
fn with_ctx(f: impl FnOnce(&mut Controller<TabKey, Reply>, &Ctx<TabKey>) -> Vec<Effect<TabKey, Reply>>) {
    let (enabled, localhost, (profile_on, tabs_on)) = with(|a| (a.enabled, a.localhost, a.modes));
    let (active, mode) = with(|a| (a.ctl.active(), a.ctl.mode()));
    let profile = (profile_on && !active).then(front_profile).flatten();
    if !active {
        with(|a| a.offered = profile.as_ref().map(|p| p.0));
    }
    let yours = if tabs_on && matches!(mode, None | Some(Mode::Tabs)) { user_tabs() } else { Vec::new() };
    let tabs = with(|a| a.window).and_then(|ui| read(ui, pages)).unwrap_or_default();
    let mut windows: Vec<Ui> = with(|a| a.window).into_iter().collect();
    if mode == Some(Mode::Tabs) {
        windows.extend(user_windows());
    }
    let profiles: Option<Vec<(bool, Id)>> = windows.into_iter().map(|ui| read(ui, |b| b.model.profile()).flatten()).collect();
    let core = super::core();
    let lockdown =
        |u: &Url| profiles.as_ref().is_none_or(|ps| ps.iter().any(|&(private, id)| core.level(private, id, Some(u)) == Some(shield::ShieldLevel::Lockdown)));
    let ctx = Ctx {
        enabled,
        localhost,
        now: browser_core::now(),
        tabs: &tabs,
        profile_on,
        profile: profile.map(|p| p.1),
        tabs_on,
        yours: &yours,
        lockdown: &lockdown,
    };
    let effects = with(|a| f(&mut a.ctl, &ctx));
    apply(effects);
}

fn apply(effects: Vec<Effect<TabKey, Reply>>) {
    for effect in effects {
        match effect {
            Effect::Reply(reply, outcome) => drop(reply.send(outcome)),
            Effect::OpenWindow => open_window(None),
            Effect::Switch(mode) => {
                close_window();
                match (mode, with(|a| a.offered)) {
                    (Mode::Profile, Some(profile)) => open_window(Some(profile)),
                    (Mode::Tabs, _) => {
                        if let Some(front) = user_windows().first().and_then(|ui| WINDOW_REFS.with_borrow(|refs| refs.get(&ui.window).cloned())) {
                            front.show();
                            front.focus();
                        }
                    }
                    _ => {
                        let effects = with(|a| a.ctl.stop("Tarn could not open a window for the agent.", false, false));
                        apply(effects);
                    }
                }
            }
            Effect::CloseWindow => close_window(),
            Effect::Show(asking) => {
                let windows = if in_tabs() { user_windows() } else { with(|a| a.window).into_iter().collect() };
                for (ix, ui) in windows.into_iter().enumerate().filter(|_| asking) {
                    ask(ui, ix == 0);
                }
            }
            Effect::Sites(sites) => {
                if let Some(ui) = with(|a| {
                    if sites.is_none() {
                        a.used.clear();
                    }
                    a.sites = Some(sites.clone());
                    a.window
                }) {
                    act_quietly(ui, |b| b.agent_sites = sites);
                }
            }
            Effect::Run { run, tab, op } => run_op(run, tab, op),
        }
    }
    sync_banner();
    sync_gate();
    if with(|a| a.ctl.active()) {
        tick_while_active();
    } else {
        with(|a| {
            a.window = None;
            forget_runs(a);
            a.waiting.clear();
        });
    }
}

fn open_window(profile: Option<Id>) {
    let opening = with(|a| {
        a.opening += 1;
        a.opening
    });
    if !super::open_agent_window(opening, profile) {
        let effects = with(|a| a.ctl.stop("Tarn could not open a window for the agent.", false, false));
        apply(effects);
    }
}

fn close_window() {
    with(|a| a.opening += 1);
    if let Some(ui) = with(|a| a.window.take().inspect(|_| forget_runs(a)))
        && let Some(here) = WINDOW_REFS.with_borrow(|refs| refs.get(&ui.window).cloned())
    {
        super::close_agent_window(ui, &here);
    }
}

/// A new question: its buttons wait for the layout to settle, and the `front` window comes to the front.
fn ask(ui: Ui, front: bool) {
    act_quietly(ui, |b| browser_core::prompts::restart(&mut b.guard_since, Instant::now()));
    if let Some(here) = WINDOW_REFS.with_borrow(|refs| refs.get(&ui.window).cloned()).filter(|_| front) {
        here.show();
        here.focus();
    }
}

/// The bar shows in the agent's window, and in every window of the user's while it uses their tabs.
fn sync_banner() {
    let (window, banner, tabs) = with(|a| (a.window, a.ctl.banner(), a.ctl.mode() == Some(Mode::Tabs)));
    for ui in WINDOWS.with_borrow(Vec::clone) {
        let here = window.is_some_and(|w| w.window == ui.window) || (tabs && read(ui, users) == Some(true));
        let banner = banner.clone().filter(|_| here);
        if read(ui, |b| b.agent_banner != banner) == Some(true) {
            act_quietly(ui, |b| b.agent_banner = banner);
        }
    }
}

/// The agent's window has opened (`open_agent_window`).
pub(super) fn opened(ui: Ui, opening: u64) {
    if !with(|a| a.ctl.active() && a.opening == opening) {
        if let Some(here) = WINDOW_REFS.with_borrow(|refs| refs.get(&ui.window).cloned()) {
            super::close_agent_window(ui, &here);
        }
        return;
    }
    let sites = with(|a| {
        a.window = Some(ui);
        a.sites.clone()
    });
    if let Some(sites) = sites {
        act_quietly(ui, |b| b.agent_sites = sites);
    }
    ask(ui, true);
    sync_banner();
    for (run, tab, op) in with(|a| std::mem::take(&mut a.waiting)) {
        run_op(run, tab, op);
    }
}

/// A window is closing; the agent's ends its session.
pub(super) fn window_closed(ui: Ui) {
    if with(|a| a.window.take_if(|w| w.window == ui.window).inspect(|_| forget_runs(a)).is_some()) {
        let effects = with(|a| a.ctl.stop(agent::STOPPED, false, true));
        apply(effects);
    }
}

/// Drops the answers still awaited from the agent's window, so none takes another view's event.
fn forget_runs(a: &mut Agent) {
    a.scripts.clear();
}

fn agent_window(ui: Ui) -> bool {
    with(|a| a.window.is_some_and(|w| w.window == ui.window))
}

/// Whether the agent's session acts in `ui`: its own window, or a window of the user's in `Mode::Tabs`.
fn controls(ui: Ui) -> bool {
    agent_window(ui) || (in_tabs() && read(ui, users) == Some(true))
}

/// The window `tab` is in, the one showing it first, or the one a new tab opens in; in
/// `Mode::Tabs` a window of the user's, never a private space's tab.
fn window_of(tab: Option<TabKey>) -> Option<Ui> {
    if !in_tabs() {
        return with(|a| a.window);
    }
    let windows = user_windows();
    match tab {
        Some(key) if key.private => None,
        Some(key) => {
            let has = |ui: &Ui| read(*ui, |b| b.model.tab(key).is_some()) == Some(true);
            let shows = |ui: &Ui| REFS.with_borrow(|refs| refs.contains_key(&(ui.window, key)));
            windows.iter().copied().find(|ui| has(ui) && shows(ui)).or_else(|| windows.iter().copied().find(has))
        }
        None => windows.into_iter().find(|ui| read(*ui, open_here) == Some(true)),
    }
}

fn touch(ui: Ui, key: TabKey) {
    if !agent_window(ui) && with(|a| a.used.insert(key)) {
        sync_gate();
    }
}

/// Puts the gate on the tabs the agent used in every window but its own, those opened since
/// included, so it holds wherever a tab's view lives; outside `Mode::Tabs` it takes it off. A
/// closed tab leaves it, since a new tab may get its id.
fn sync_gate() {
    let core = super::core();
    with(|a| a.used.retain(|k| core.store(k.private).tab(k.id).is_ok()));
    let (sites, used) = with(|a| match a.ctl.mode() {
        Some(Mode::Tabs) => (a.sites.clone().unwrap_or(Some(Vec::new())), a.used.clone()),
        _ => (None, Default::default()),
    });
    for ui in others() {
        if read(ui, |b| b.agent_sites != sites || b.agent_tabs != used) == Some(true) {
            act_quietly(ui, |b| {
                b.agent_sites = sites.clone();
                b.agent_tabs = used.clone();
            });
        }
    }
}

fn run_op(run: u64, tab: Option<TabKey>, op: Op) {
    let Some(ui) = window_of(tab) else {
        if in_tabs() {
            with_ctx(|ctl, ctx| ctl.raw(run, Raw::Unavailable, ctx));
        } else {
            with(|a| a.waiting.push((run, tab, op)));
        }
        return;
    };
    let localhost = with(|a| a.localhost);
    let typed = |url: &Url| engine::nav_policy::app_link_typed(url, localhost);
    let follow = matches!(op, Op::Follow(_));
    if let Some(key) = tab.filter(|_| op != Op::Close) {
        touch(ui, key);
    }
    let immediate = match (op, tab) {
        (Op::Open(url), _) => {
            let mut key = None;
            act(ui, |b| key = b.open_link_tab(url.as_str(), typed(&url)));
            if let Some(key) = key {
                touch(ui, key);
            }
            Some(Raw::Opened(key))
        }
        (_, None) => Some(Raw::Unavailable),
        (Op::Load(url) | Op::Follow(url), Some(key)) => {
            let typed = !follow && typed(&url);
            let mut loaded = false;
            act(ui, |b| loaded = b.load_link_in(key, url.as_str(), typed));
            Some(if loaded { Raw::Done } else { Raw::Unavailable })
        }
        (Op::Close, Some(key)) => {
            let mut open = false;
            act(ui, |b| {
                open = b.model.tab(key).is_some();
                b.close_tab(key);
            });
            Some(if open { Raw::Done } else { Raw::Unavailable })
        }
        (op, Some(key)) => page_op(ui, run, key, op),
    };
    if let Some(raw) = immediate {
        with_ctx(|ctl, ctx| ctl.raw(run, raw, ctx));
    }
}

/// Runs `op` on the live view of `key`; a script's, text's or snapshot's answer comes back as a page event.
fn page_op(ui: Ui, run: u64, key: TabKey, op: Op) -> Option<Raw<TabKey>> {
    with(|a| match &op {
        Op::Script(..) => drop(a.scripts.insert(run, Wait::Script)),
        Op::Text(_) => drop(a.scripts.insert(run, Wait::Text)),
        Op::Screenshot(_) => drop(a.scripts.insert(run, Wait::Shot)),
        _ => {}
    });
    let steps = matches!(op, Op::Back | Op::Forward | Op::Reload);
    let mut shown = false;
    act(ui, |b| {
        shown = b.agent_show(key);
        if !shown {
            return;
        }
        match op {
            Op::Back => b.back(),
            Op::Forward => b.forward(),
            Op::Reload => b.reload(),
            Op::Script(body) => b.outbox.push((key, "agent", json!({ "seq": run, "body": body }))),
            Op::Text(page) => {
                let body = engine::page_scripts::page_text_script(&page, MAX_TEXT_CHARS);
                b.outbox.push((key, "agent", json!({ "seq": run, "body": body })));
            }
            Op::Screenshot(width) => b.outbox.push((key, "snapshot", json!({ "seq": run, "width": width }))),
            Op::Open(_) | Op::Load(_) | Op::Follow(_) | Op::Close => {}
        }
    });
    if shown && REFS.with_borrow(|refs| refs.contains_key(&(ui.window, key))) {
        return steps.then_some(Raw::Done);
    }
    with(|a| a.scripts.remove(&run));
    Some(Raw::Unavailable)
}

/// The answer of an agent script (`agentAnswer`).
pub(super) fn answered(ui: Ui, data: &JsonValue) {
    if !controls(ui) {
        return;
    }
    let Some(run) = data["seq"].as_u64() else { return };
    let Some(wait) = with(|a| a.scripts.get(&run).filter(|w| !matches!(w, Wait::Shot)).is_some().then(|| a.scripts.remove(&run)).flatten()) else { return };
    let text = data["text"].as_str().unwrap_or_default().to_owned();
    let raw = match wait {
        Wait::Text => Raw::Text(text),
        Wait::Script | Wait::Shot => Raw::Script(text),
    };
    with_ctx(|ctl, ctx| ctl.raw(run, raw, ctx));
}

/// A tab's snapshot (`snapshot`); true when the agent asked for it, which its seq says.
pub(super) fn shot(ui: Ui, data: &JsonValue) -> bool {
    let Some(run) = data["seq"].as_u64().filter(|_| controls(ui)) else { return false };
    if with(|a| !matches!(a.scripts.get(&run), Some(Wait::Shot))) {
        return false;
    }
    with(|a| a.scripts.remove(&run));
    let png = data["png"].as_str().and_then(|p| p.strip_prefix("data:image/png;base64,")).map(str::to_owned);
    with_ctx(|ctl, ctx| ctl.raw(run, Raw::Png(png), ctx));
    true
}

/// A page-started navigation in the agent's window to a site without a grant (`agentHeld`).
pub(super) fn held_navigation(ui: Ui, key: TabKey, data: &JsonValue) {
    if !controls(ui) || read(ui, |b| b.agent_controls(key)) != Some(true) {
        return;
    }
    let Some(url) = data["url"].as_str().and_then(|u| Url::parse(u).ok()) else { return };
    with_ctx(|ctl, ctx| ctl.held_navigation(key, url, ctx));
}

fn tick_while_active() {
    if !with(|a| std::mem::replace(&mut a.ticking, true)) {
        later_tick();
    }
}

fn later_tick() {
    Owner::detached().run(|| drop(set_timeout(TICK, tick)));
}

fn tick() {
    if !with(|a| a.ctl.active()) {
        return with(|a| a.ticking = false);
    }
    with_ctx(|ctl, ctx| ctl.tick(ctx));
    later_tick();
}

fn press(ui: Ui, choice: Choice, prompt: u64, waits: bool) {
    if !controls(ui) {
        return;
    }
    if waits && read(ui, |b| browser_core::prompts::stable(b.guard_since, Instant::now())) != Some(true) {
        return;
    }
    with_ctx(|ctl, ctx| ctl.answer(choice, prompt, ctx));
}

/// The agent bar at the top of the agent's window: its question, or who controls the window.
pub(super) fn bar(ui: Ui) -> AnyElement {
    dynamic(move || {
        let banner = ui.snap.with(|s| s.agent.clone())?;
        let (asking, prompt) = (banner.asking, banner.prompt);
        let buttons: Vec<AnyElement> = banner
            .buttons
            .into_iter()
            .map(|(label, choice, primary)| {
                let waits = asking && choice.waits();
                secure_button(label, move || press(ui, choice, prompt, waits), primary).into_element()
            })
            .collect();
        let surface = secure_surface(Theme::radius_panel()).flex_row().items_center().gap_2().min_h(px(42.)).pl(px(14.)).pr_2().py_1().mb_2();
        let text = browser_core::text::bounded_title(&banner.text);
        Some(
            surface
                .shadow(Theme::elevation(4., 12.))
                .child(body(text).text_color(Secure::text()).flex_1().number_of_lines(3).text_overflow(nsh_core::EllipsizeMode::Tail))
                .children(buttons),
        )
    })
    .into_element()
}

/// Settings › Extensions & AI › Agent control, for every profile: the switch, how to connect an agent and what it did.
fn set_control(ui: Ui, on: bool) {
    let mut saved = false;
    act(ui, |b| saved = b.set_pref(SWITCH, on));
    if saved {
        set_enabled(on);
    }
}

/// Let agents use your profile or your tabs; turning one off ends a session in that mode.
fn flip(ui: Ui, switch: Switch) {
    let mut saved = false;
    act(ui, |b| saved = b.set_pref(switch, !switch.on(&b.core.disk)));
    if !saved {
        return;
    }
    let disk = &super::core().disk;
    let modes = (PROFILE.on(disk), TABS.on(disk));
    with(|a| a.modes = modes);
    if with(|a| a.ctl.active()) {
        with_ctx(|ctl, ctx| ctl.tick(ctx));
    }
}

pub(super) fn full_access(ui: Ui) -> View {
    let host = super::assistant::Host(ui);
    let assistant = tarn_nsh_shared::assistant::offered_profile(host);
    let full = SWITCH.on(&super::core().disk) && assistant.is_none_or(|(_, on)| on);
    let toggle = move || {
        if let Some((profile, _)) = assistant {
            tarn_nsh_shared::assistant::set_ai(host, ui.chat, profile, !full);
        }
        set_control(ui, !full);
    };
    group().child(described(switch(full, agent::FULL_ACCESS, toggle), agent::DETAIL_FULL_ACCESS))
}

pub(super) fn settings(ui: Ui) -> View {
    let on = SWITCH.on(&super::core().disk);
    let toggle = move || set_control(ui, !SWITCH.on(&super::core().disk));
    let mut out = view().pt_2().child(group().child(described(switch(on, "Let AI agents control Tarn", toggle), agent::DETAIL)));
    if on {
        let disk = &super::core().disk;
        out = out.child(
            group()
                .child(described(switch(PROFILE.on(disk), "Let agents use your profile", move || flip(ui, PROFILE)), agent::DETAIL_PROFILE))
                .child(described(switch(TABS.on(disk), "Let agents use your tabs", move || flip(ui, TABS)), agent::DETAIL_TABS)),
        );
        let steps = setup().into_iter().map(|(agent, place, code)| {
            view()
                .flex_col()
                .gap_1()
                .py_2()
                .child(body(agent))
                .child(note(place))
                .child(tarn_nsh_shared::controls::code_block(code, &format!("Copy {agent} Setup")))
        });
        out = out.child(section_with("Connect an agent", "")).child(group().children(steps));
        let entries = with(|a| a.ctl.log());
        if !entries.is_empty() {
            let rows = entries.into_iter().take(20).enumerate().map(|(ix, e)| {
                let site = e.site.map(|s| format!(" · {}", browser_core::text::bounded_origin(&s))).unwrap_or_default();
                list_row(ix, format!("{}{site}", e.tool), e.outcome)
            });
            out = out.child(section_with("This session", "")).child(group().children(rows));
        }
    }
    out
}

/// How to connect an agent; in the Flatpak, through `flatpak run`, since the binary's path is the sandbox's.
fn setup() -> [(&'static str, &'static str, String); 3] {
    let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_else(|_| "tarn".into());
    let mut steps = agent::setup_steps(&exe);
    if std::path::Path::new("/.flatpak-info").exists() {
        let app = crate::APP_ID;
        steps[0].2 = format!("claude mcp add tarn -- flatpak run --command=tarn {app} --mcp");
        steps[1].2 = format!("[mcp_servers.tarn]\ncommand = 'flatpak'\nargs = [\"run\", \"--command=tarn\", \"{app}\", \"--mcp\"]");
        steps[2].2 = format!("flatpak run --command=tarn {app} help");
    }
    steps
}
