// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The agent session every shell runs: the user's approval, questions held until answered, the
//! one tool call in flight, timeouts and the bar's text. The shell opens and closes the agent's
//! window, runs each `Op` on it and reports what came back.

use std::collections::HashSet;

use engine::agent_scripts::{Act, AgentScript};
use url::Url;

use super::mcp::Outcome;
use super::{Entry, LOCKED, Mode, NO_ANSWER, PROMPT_TIMEOUT_MS, Scope, Session, Tool, Upload, Verdict};

pub const ASK_USER_TIMEOUT_MS: i64 = 10 * 60 * 1000;
pub const MAX_TEXT_CHARS: usize = 40_000;
/// How long the answer to an action waits for the page it led to.
const LOOK_MS: i64 = 5_000;
/// How long a load the agent started gets to leave the page before the tab is read.
const LEAVE_MS: i64 = 300;
/// What a script may answer late, after the time it was given.
const LOOK_GRACE_MS: i64 = 1_000;
/// The most page content an action's answer carries; `snapshot` gives the rest.
const MAX_LOOK_BYTES: usize = 8 * 1024;
pub(crate) const STILL_LOADING: &str = "The page is still loading; use wait_for, then snapshot.";
pub(crate) const ASKING: &str = "Tarn is asking the user something; take a snapshot once they answered.";
pub(crate) const RELOADING: &str = "Reloading; take a snapshot once the page loaded.";
pub(crate) const NO_TABS: &str = "No agent tabs. Open one with tab_open.";
/// What a look's answer starts with when its page began to unload (`AgentScript::Look`).
const UNLOADING: &str = "\u{5}";
const NO_CHANGE: &str = "Nothing changed on the page in that time.";
const TIMED_OUT: &str = "Still not there; the wait timed out.";
const BUSY_ASKING: &str = "Tarn is already asking the user something; try again shortly.";
const SECRET_SHOWN: &str =
    "Tarn takes no screenshot while the page shows a secret, such as a key, a code or a card number. snapshot and read_text show it as [secret N].";
const NO_SECRET: &str = "No such secret; use the number of a [secret N] from this session.";
const NO_SHOT: &str = "No screenshot of this tab yet; take a new screenshot: x and y are pixels of the latest one.";

/// A tab the agent may use, as the shell sees it now.
#[derive(Clone, Debug, PartialEq)]
pub struct Page<K> {
    pub key: K,
    pub url: Option<Url>,
    pub title: String,
}

pub struct Ctx<'a, K> {
    /// Settings › Extensions & AI › Agent control › Let AI agents control Tarn.
    pub enabled: bool,
    /// Settings › Browsing › Links from other apps › Open localhost links from other apps.
    pub localhost: bool,
    pub now: i64,
    pub tabs: &'a [Page<K>],
    pub profile_on: bool,
    pub profile: Option<String>,
    pub tabs_on: bool,
    pub yours: &'a [Page<K>],
    /// Whether an address is at Lockdown where the agent acts; Allow All never lets one through.
    pub lockdown: &'a dyn Fn(&Url) -> bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    Connect,
    Site(String),
    /// A page in the agent's window tried to open this site.
    Held(String),
    Sensitive(String),
    /// The site and the file the agent wants to upload to it.
    Upload(String, Upload),
    /// Paste a secret one site showed into a field on another, or the same one; asked every time.
    Paste {
        from: String,
        to: String,
        field: String,
    },
    User(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Look,
    Act,
    Profile,
    Tabs,
    Allow,
    Deny,
    Pause,
    Stop,
    /// Asks to skip every question for the rest of the session; pressed again on the
    /// confirmation, it does.
    AllowAll,
    /// Leaves the Allow All confirmation for the question before it.
    Back,
    /// Ends Allow All.
    AskAgain,
}

impl Choice {
    /// Whether the button waits for the layout to settle while a question shows: every button
    /// but those that only stop, refuse or take back.
    pub fn waits(self) -> bool {
        !matches!(self, Choice::Stop | Choice::Deny | Choice::Pause | Choice::Back | Choice::AskAgain)
    }
}

/// What the shell does on the agent's window.
#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    /// Open a tab loading this address as a link; answer `Raw::Opened`.
    Open(Url),
    Close,
    /// Load this address in the tab as a link.
    Load(Url),
    Follow(Url),
    Back,
    Forward,
    Reload,
    /// Run this agent script in the tab's isolated world; answer `Raw::Script`.
    Script(String),
    /// Read the text of this page, at most `MAX_TEXT_CHARS`, and nothing once the tab shows
    /// another origin; answer `Raw::Text`.
    Text(Url),
    /// A PNG of the visible page, at most this many pixels wide; answer `Raw::Png` with it base64-encoded.
    Screenshot(u32),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Raw<K> {
    Opened(Option<K>),
    Script(String),
    Text(String),
    Png(Option<String>),
    /// The shell dispatched a `Load`, `Close`, `Back`, `Forward` or `Reload`.
    Done,
    /// The tab is gone or asleep and cannot run the op.
    Unavailable,
}

#[derive(Debug, PartialEq)]
pub enum Effect<K, C> {
    Reply(C, Outcome),
    OpenWindow,
    Switch(Mode),
    /// Close the agent's window, which wipes its profile.
    CloseWindow,
    /// Show the window and draw its bar again; `true` when a new question appeared, whose buttons
    /// wait for the layout to settle.
    Show(bool),
    Run {
        run: u64,
        tab: Option<K>,
        op: Op,
    },
    /// The sites the gate on the window's tabs lets through; `None` lifts the gate.
    Sites(Option<Vec<String>>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Banner {
    pub text: String,
    /// Label, choice, primary.
    pub buttons: Vec<(&'static str, Choice, bool)>,
    /// A question: its buttons other than Stop, Deny and Pause wait for the layout to settle.
    pub asking: bool,
    /// The question's number, which an answer must name; 0 when nothing is asked.
    pub prompt: u64,
}

struct Call<C> {
    tool: Tool,
    token: C,
    /// The user allowed submitting what the agent already typed: submit only, type nothing again.
    submit_only: bool,
    /// The page the user allowed this call to upload a file to, and the file.
    upload: Option<(Url, Upload)>,
    /// The user allowed this call where a password or payment field holds a value, or to submit.
    sensitive_ok: bool,
}

enum Then<K, C> {
    Call(Call<C>),
    Load(K, Url),
}

struct Held<K, C> {
    id: u64,
    ask: Ask,
    then: Then<K, C>,
    since: i64,
    /// The page a sensitive action was asked for; Allow Once holds only while the tab still shows it.
    page: Option<Url>,
}

struct Running<K, C> {
    run: u64,
    tab: Option<K>,
    call: Call<C>,
    confirmed: bool,
    deadline: i64,
    /// The origin the script was checked for; it returns nothing in any other document.
    origin: String,
    /// A screenshot taken, held back until the secret-field check after it passes too.
    png: Option<String>,
    /// The token of the document the check before the screenshot ran in; the check after it must
    /// run in the same document.
    doc: Option<String>,
    /// The tool did its work, and what the page shows now goes into its answer.
    look: Option<Look>,
    /// A wait's check has been sent and not answered yet, so the next tick sends none.
    probing: bool,
}

#[derive(Default)]
struct Look {
    /// The answer's first line; empty for a wait for changes, which has done nothing.
    done: String,
    /// Wait until the page changes (`AgentScript::Look`), not only until it is quiet.
    change: bool,
    /// The document a load the agent started leaves, which is not what it wants to see.
    leaves: Option<String>,
    /// Without such a document, the address a load to another one leaves.
    left: Option<String>,
    /// When the page may be read first.
    from: i64,
}

struct Active<K, C> {
    /// `None` while the approved session waits for its agent to come back with `resume`.
    conn: Option<u64>,
    /// The session token the agent gave, which lets a later connection of it take the session over.
    resume: Option<String>,
    client: String,
    offers: (Option<String>, bool),
    session: Option<Session<K>>,
    held: Option<Held<K, C>>,
    /// The question number of the Allow All confirmation while it shows, over any question held.
    confirm_all: Option<u64>,
    running: Option<Running<K, C>>,
    paused: Option<Call<C>>,
}

pub struct Controller<K, C> {
    active: Option<Active<K, C>>,
    refused: HashSet<u64>,
    /// Session tokens of agents the user denied or stopped, refused until Tarn quits.
    refused_tokens: HashSet<String>,
    next_run: u64,
    next_prompt: u64,
}

impl<K, C> Default for Controller<K, C> {
    fn default() -> Self {
        Controller { active: None, refused: HashSet::new(), refused_tokens: HashSet::new(), next_run: 0, next_prompt: 0 }
    }
}

impl<K: Copy + PartialEq, C> Controller<K, C> {
    pub fn active(&self) -> bool {
        self.active.is_some()
    }

    /// A tool call from connection `conn`. An agent that gives a `resume` token keeps its approved
    /// session when the connection closes, and a later connection with the same token takes it over.
    pub fn call(&mut self, conn: u64, client: Option<&str>, resume: Option<&str>, tool: Tool, token: C, ctx: &Ctx<K>) -> Vec<Effect<K, C>> {
        let call = Call { tool, token, submit_only: false, upload: None, sensitive_ok: false };
        if !ctx.enabled {
            return vec![Effect::Reply(call.token, Outcome::Error(super::OFF.into()))];
        }
        if self.mode_off(ctx) {
            let mut out = self.stop(super::OFF, true, false);
            out.insert(0, Effect::Reply(call.token, Outcome::Error(super::OFF.into())));
            return out;
        }
        if self.refused.contains(&conn) {
            return vec![Effect::Reply(call.token, Outcome::Error(super::DENIED.into()))];
        }
        if resume.is_some_and(|t| self.refused_tokens.contains(t)) {
            let outcome = if call.tool == Tool::EndSession { Outcome::Text(super::ENDED.into()) } else { Outcome::Error(super::REFUSED.into()) };
            return vec![Effect::Reply(call.token, outcome)];
        }
        let back = |a: &Active<K, C>| a.conn.is_none() && resume.is_some() && a.resume.as_deref() == resume;
        match self.active.as_mut() {
            Some(active) if active.conn != Some(conn) && !back(active) => vec![Effect::Reply(call.token, Outcome::Error(super::BUSY.into()))],
            Some(active) if call.tool == Tool::EndSession => {
                active.conn = Some(conn);
                let mut out = vec![Effect::Reply(call.token, Outcome::Text(super::ENDED.into()))];
                out.extend(self.stop(super::ENDED, true, false));
                out
            }
            Some(active) if back(active) && active.running.is_some() => vec![Effect::Reply(call.token, Outcome::Error(super::STILL_RUNNING.into()))],
            Some(active) if active.session.as_ref().is_some_and(|s| s.paused) => {
                active.conn = Some(conn);
                active.paused = Some(call);
                Vec::new()
            }
            Some(active) => {
                active.conn = Some(conn);
                self.run(call, None, true, ctx)
            }
            None if call.tool == Tool::EndSession => vec![Effect::Reply(call.token, Outcome::Text(super::ENDED.into()))],
            None => {
                let client = super::client_name(client.unwrap_or_default());
                let offers = (ctx.profile.clone().filter(|_| ctx.profile_on), ctx.tabs_on);
                let resume = resume.map(str::to_owned);
                self.active =
                    Some(Active { conn: Some(conn), resume, client, offers, session: None, held: None, confirm_all: None, running: None, paused: None });
                let mut out = vec![Effect::OpenWindow, Effect::Sites(Some(Vec::new()))];
                out.extend(self.hold(Ask::Connect, Then::Call(call), None, ctx.now));
                out
            }
        }
    }

    /// A button of the agent bar drawn for question `prompt` (`Banner::prompt`); an answer to a
    /// question no longer asked is ignored.
    pub fn answer(&mut self, choice: Choice, prompt: u64, ctx: &Ctx<K>) -> Vec<Effect<K, C>> {
        if self.active.is_none() {
            return Vec::new();
        }
        if choice == Choice::Stop {
            return self.stop(super::STOPPED, true, true);
        }
        if let Some(out) = self.allow_all(choice, prompt, ctx) {
            return out;
        }
        if matches!(choice, Choice::AllowAll | Choice::Back | Choice::AskAgain) {
            return Vec::new();
        }
        let Some(active) = self.active.as_mut() else { return Vec::new() };
        if choice == Choice::Pause {
            let Some(session) = active.session.as_mut() else { return Vec::new() };
            session.paused = !session.paused;
            let resumed = if session.paused { None } else { active.paused.take() };
            let mut out = vec![Effect::Show(false)];
            if let Some(call) = resumed {
                out.extend(self.run(call, None, true, ctx));
            }
            return out;
        }
        let mode = match choice {
            Choice::Profile => Mode::Profile,
            Choice::Tabs => Mode::Tabs,
            _ => Mode::Throwaway,
        };
        let offered = match mode {
            Mode::Profile => active.offers.0.is_some() && ctx.profile_on,
            Mode::Tabs => active.offers.1 && ctx.tabs_on,
            Mode::Throwaway => true,
        };
        let Some(held) = active.held.take_if(|h| h.id == prompt && (offered || h.ask != Ask::Connect)) else { return Vec::new() };
        let allowed = choice != Choice::Deny;
        let mut out = vec![Effect::Show(false)];
        if let Ask::Site(site) | Ask::Held(site) = &held.ask
            && let Some(session) = active.session.as_mut()
        {
            session.answer_site(site, allowed);
            out.push(Effect::Sites(Some(session.allowed_sites())));
        }
        if held.ask == Ask::Connect && allowed {
            let scope = if choice == Choice::Look { Scope::Look } else { Scope::Act };
            active.session = Some(Session::new(scope, mode, active.client.clone(), ctx.now));
            if mode != Mode::Throwaway {
                out.push(Effect::Switch(mode));
            }
        }
        match (held.ask, held.then) {
            (Ask::Connect, Then::Call(call)) if allowed => out.extend(self.run(call, None, true, ctx)),
            (Ask::Connect, Then::Call(call)) => {
                out.push(Effect::Reply(call.token, Outcome::Error(super::DENIED.into())));
                out.extend(self.stop(super::DENIED, true, true));
            }
            (Ask::Site(_), Then::Call(call)) if allowed => out.extend(self.run(call, None, false, ctx)),
            (Ask::Site(site), Then::Call(call)) => {
                let target = call.tool.target_url().and_then(|u| super::agent_url(u, true)).as_ref().and_then(super::site_of);
                let theirs = active.session.as_ref().is_some_and(|s| s.mode == Mode::Tabs) && target.as_deref() != Some(site.as_str());
                let why = if theirs { super::DENIED.into() } else { format!("The user did not allow the agent on {site}.") };
                out.extend(self.finish(call, None, Outcome::Error(why), ctx.now))
            }
            (Ask::Site(_) | Ask::Held(_), Then::Load(key, url)) if allowed => out.push(Effect::Run { run: 0, tab: Some(key), op: Op::Follow(url) }),
            (Ask::Sensitive(_), Then::Call(call)) if allowed => out.extend(self.run(Call { sensitive_ok: true, ..call }, held.page, false, ctx)),
            (Ask::Upload(_, upload), Then::Call(call)) if allowed => {
                let upload = held.page.clone().map(|page| (page, upload));
                out.extend(self.run(Call { upload, ..call }, held.page, false, ctx))
            }
            (Ask::Paste { .. }, Then::Call(call)) if allowed => out.extend(self.run(call, held.page, false, ctx)),
            (Ask::Sensitive(_) | Ask::Upload(..) | Ask::Paste { .. }, Then::Call(call)) => {
                out.extend(self.finish(call, None, Outcome::Error(super::DENIED.into()), ctx.now))
            }
            (Ask::User(_), Then::Call(call)) => {
                let text = if allowed { "The user pressed Done." } else { "The user cancelled." };
                out.extend(self.finish(call, None, Outcome::Text(text.into()), ctx.now));
            }
            (_, Then::Load(..)) | (Ask::Held(_), Then::Call(_)) => {}
        }
        out
    }

    /// Allow All, its confirmation and Ask Again; `None` leaves `choice` to `answer`.
    fn allow_all(&mut self, choice: Choice, prompt: u64, ctx: &Ctx<K>) -> Option<Vec<Effect<K, C>>> {
        let active = self.active.as_mut()?;
        let session = active.session.as_mut()?;
        let asked = active.held.as_ref().filter(|h| !matches!(h.ask, Ask::Connect | Ask::User(_) | Ask::Paste { .. })).map(|h| h.id);
        match (choice, active.confirm_all) {
            (Choice::AllowAll, Some(id)) if id == prompt => {
                active.confirm_all = None;
                session.allow_all();
                let mut out = vec![Effect::Show(false)];
                // A site question is checked again rather than answered, so an address at Lockdown still asks.
                match active.held.take_if(|h| matches!(h.ask, Ask::Site(_) | Ask::Held(_))).map(|h| h.then) {
                    Some(Then::Call(call)) => out.extend(self.run(call, None, false, ctx)),
                    Some(Then::Load(key, url)) => out.extend(self.held_navigation(key, url, ctx)),
                    None => out.extend(asked.map(|id| self.answer(Choice::Allow, id, ctx)).unwrap_or_default()),
                }
                Some(out)
            }
            (Choice::Back, Some(id)) if id == prompt => {
                active.confirm_all = None;
                Some(vec![Effect::Show(true)])
            }
            (_, Some(_)) => Some(Vec::new()),
            (Choice::AllowAll, None) if !session.all() && (asked == Some(prompt) || (active.held.is_none() && prompt == 0)) => {
                self.next_prompt += 1;
                active.confirm_all = Some(self.next_prompt);
                Some(vec![Effect::Show(true)])
            }
            (Choice::AskAgain, None) if session.all() => {
                session.ask_again();
                Some(vec![Effect::Sites(Some(session.allowed_sites())), Effect::Show(false)])
            }
            (Choice::AllowAll | Choice::Back | Choice::AskAgain, None) => Some(Vec::new()),
            _ => None,
        }
    }

    /// A page-started navigation of an agent tab to a site without a grant, which the gate held.
    pub fn held_navigation(&mut self, key: K, url: Url, ctx: &Ctx<K>) -> Vec<Effect<K, C>> {
        let now = ctx.now;
        let Some(site) = super::agent_url(url.as_str(), false).as_ref().and_then(super::site_of) else { return Vec::new() };
        let Some(session) = self.active.as_mut().and_then(|a| a.session.as_mut()) else { return Vec::new() };
        if session.pass(&url, (ctx.lockdown)(&url)) {
            session.fresh = false;
            return vec![Effect::Sites(Some(session.allowed_sites())), Effect::Run { run: 0, tab: Some(key), op: Op::Follow(url) }];
        }
        if session.site_allowed(&site) == Some(false) {
            return Vec::new();
        }
        self.hold(Ask::Held(site), Then::Load(key, url), None, now)
    }

    /// What the shell's op `run` came back with.
    pub fn raw(&mut self, run: u64, raw: Raw<K>, ctx: &Ctx<K>) -> Vec<Effect<K, C>> {
        let signed_in = self.mode().is_some_and(|m| m != Mode::Throwaway);
        let Some(active) = self.active.as_mut() else { return Vec::new() };
        let Some(running) = active.running.take_if(|r| r.run == run) else { return Vec::new() };
        let tabs = pages(active.session.as_ref(), ctx);
        let page = running.tab.and_then(|k| page_of(tabs, k));
        if running.look.is_some() {
            return self.looked(running, raw, page, ctx);
        }
        let outcome = match (&running.call.tool, raw) {
            (Tool::TabOpen { .. }, Raw::Unavailable) => Outcome::Error("Tarn could not open the tab.".into()),
            (_, Raw::Unavailable) => Outcome::Error(LOCKED.into()),
            (Tool::TabClose { .. }, Raw::Done) => Outcome::Text("Done.".into()),
            (tool, Raw::Done) => {
                let done = if let Tool::Navigate { url, .. } = tool { format!("Loading {url}.") } else { "Done.".to_owned() };
                let leaves = matches!(tool, Tool::Navigate { .. } | Tool::Reload { .. } | Tool::Back { .. } | Tool::Forward { .. }).then(|| active.session.as_ref().and_then(|s| s.document(tool.tab()?))).flatten();
                // A reload keeps the address, so without a known document the old page cannot be told apart.
                if leaves.is_none() && matches!(tool, Tool::Reload { .. }) {
                    Outcome::Text(RELOADING.into())
                } else {
                    let left = leaves.is_none().then(|| page.as_ref().map(Url::to_string)).flatten();
                    return self.look(running, Look { done, leaves, left, from: ctx.now + LEAVE_MS, ..Look::default() }, page.as_ref(), ctx);
                }
            }
            (tool @ (Tool::Screenshot { .. } | Tool::WaitFor { .. }), _) if tool.touches_page() && !allowed_here(active.session.as_ref(), page.as_ref(), ctx.lockdown) => {
                Outcome::Error("The tab moved to a site the agent may not use yet.".into())
            }
            (Tool::TabOpen { url }, Raw::Opened(Some(key))) => {
                let n = active.session.as_mut().map(|s| {
                    s.sync_tabs(&tabs.iter().map(|p| p.key).chain([key]).collect::<Vec<_>>());
                    s.opened(key);
                    s.id_of(key).unwrap_or_default()
                });
                let done = format!("Opened tab {} at {url}.", n.unwrap_or_default());
                let look = Look { done, from: ctx.now + LEAVE_MS, ..Look::default() };
                return self.look(Running { tab: Some(key), ..running }, look, None, ctx);
            }
            (Tool::TabOpen { .. }, _) => Outcome::Error("Tarn could not open the tab.".into()),
            (Tool::WaitFor { text, .. }, Raw::Script(raw)) if raw.is_empty() || !shows(active.session.as_mut(), &raw, text.as_deref(), page.as_ref()) => {
                if ctx.now < running.deadline {
                    active.running = Some(Running { probing: false, ..running });
                    return Vec::new();
                }
                Outcome::Text(TIMED_OUT.into())
            }
            (Tool::WaitFor { changes, .. }, Raw::Script(_)) if ctx.now < running.deadline => {
                if *changes {
                    let look = Look { done: "Ready.".into(), from: ctx.now, ..Look::default() };
                    return self.look(running, look, page.as_ref(), ctx);
                }
                Outcome::Text("Ready.".into())
            }
            (Tool::WaitFor { .. }, Raw::Script(_)) => Outcome::Text(TIMED_OUT.into()),
            (Tool::Snapshot { .. }, Raw::Script(raw)) | (Tool::ReadText { .. }, Raw::Text(raw)) if raw.is_empty() => Outcome::Error(LOCKED.into()),
            (Tool::Snapshot { tab, changes, remember }, Raw::Script(raw)) => {
                let shown = active.session.as_mut().map_or_else(String::new, |s| {
                    let raw = s.hide(&raw, page.as_ref());
                    s.snapshot(*tab, &raw, *changes, *remember)
                });
                Outcome::Text(super::page_answer(&shown))
            }
            (Tool::ReadText { .. }, Raw::Text(raw)) => {
                let text = active.session.as_mut().map_or_else(String::new, |s| s.hide(whole_words(&raw), page.as_ref()));
                Outcome::Text(super::page_answer(&text))
            }
            (Tool::Screenshot { .. }, Raw::Script(raw)) if active.session.as_ref().is_some_and(|s| raw.starts_with("0:") && s.secrets.shows(shown_text(&raw))) => {
                Outcome::Error(SECRET_SHOWN.into())
            }
            (Tool::Screenshot { .. }, Raw::Script(raw)) if raw.starts_with("2:") => {
                Outcome::Error("The page shows too much text for Tarn to check it for secrets, so it takes no screenshot; use snapshot or read_text.".into())
            }
            (Tool::Screenshot { tab, changes, .. }, Raw::Script(raw)) if raw.starts_with("0:") && running.png.is_some() => {
                let token = doc_token(&raw);
                if Some(view_of(token)) == running.doc.as_deref().map(view_of) {
                    let png = running.png.clone().unwrap_or_default();
                    let same = active.session.as_mut().is_some_and(|s| s.same_picture(*tab, &png));
                    if *changes && same {
                        // Points stay bound to the picture the agent has, not to one it was not sent.
                        Outcome::Text("The page looks as in this tab's last screenshot.".into())
                    } else {
                        if let Some(session) = active.session.as_mut() {
                            match (super::png_size(&png), running.doc.clone()) {
                                (Some((width, _)), Some(doc)) if token == doc => drop(session.shots.insert(*tab, (width, doc))),
                                _ => drop(session.shots.remove(tab)),
                            }
                        }
                        Outcome::Image(png)
                    }
                } else {
                    Outcome::Error("The page changed during the screenshot; take it again.".into())
                }
            }
            (Tool::Screenshot { small, .. }, Raw::Script(raw)) if raw.starts_with("0:") => {
                let width = if *small { super::SMALL_SCREENSHOT_WIDTH } else { super::SCREENSHOT_WIDTH };
                let (run, tab) = (running.run, running.tab);
                let doc = Some(doc_token(&raw).to_owned());
                active.running = Some(Running { deadline: ctx.now + PROMPT_TIMEOUT_MS, doc, ..running });
                return vec![Effect::Run { run, tab, op: Op::Screenshot(width) }];
            }
            (Tool::Screenshot { .. }, Raw::Script(raw)) if !raw.starts_with("1:") => Outcome::Error(LOCKED.into()),
            (Tool::Screenshot { .. }, Raw::Script(_)) => {
                Outcome::Error("Tarn takes no screenshot while a password, payment or one-time-code field on the page holds a value or, signed in as the user, while a field the agent did not fill holds one or the page holds a frame of another site.".into())
            }
            (Tool::Screenshot { .. }, Raw::Png(Some(png))) => {
                let (run, tab) = (running.run, running.tab);
                let op = Op::Script(bound(AgentScript::Sensitive { signed_in }.source(), &running.origin));
                active.running = Some(Running { png: Some(png), deadline: ctx.now + PROMPT_TIMEOUT_MS, ..running });
                return vec![Effect::Run { run, tab, op }];
            }
            (Tool::Screenshot { .. }, _) => Outcome::Error("Tarn could not take a screenshot of this tab.".into()),
            (_, Raw::Script(raw)) => match raw.as_str() {
                "confirm" | "confirm:typed" if !running.confirmed => {
                    let site = page.as_ref().and_then(super::site_of).unwrap_or_default();
                    let call = Call { submit_only: raw == "confirm:typed", ..running.call };
                    return self.hold(Ask::Sensitive(site), Then::Call(call), page, ctx.now);
                }
                "stale" => Outcome::Error("That element is gone; take a new snapshot.".into()),
                "refused:password" => Outcome::Error("Tarn never lets an agent type into a password field. Use ask_user so the user signs in.".into()),
                "" => Outcome::Error(LOCKED.into()),
                ok if ok.starts_with("ok") => {
                    let done = ok.strip_prefix("ok:").map_or_else(|| "Done.".to_owned(), |info| format!("Done. Scrolled to {info}."));
                    return self.look(running, Look { done, from: ctx.now, ..Look::default() }, page.as_ref(), ctx);
                }
                error => Outcome::Error(error.strip_prefix("error:").unwrap_or(error).to_owned()),
            },
            _ => Outcome::Error("Unexpected answer from the page.".into()),
        };
        self.finish(running.call, page.as_ref(), outcome, ctx.now)
    }

    /// Keeps `running` to answer it with what its tab shows, read now or, from `look.from`, by `tick`.
    fn look(&mut self, running: Running<K, C>, look: Look, page: Option<&Url>, ctx: &Ctx<K>) -> Vec<Effect<K, C>> {
        let signed_in = self.mode().is_some_and(|m| m != Mode::Throwaway);
        let Some(active) = self.active.as_mut() else { return Vec::new() };
        let deadline = ctx.now + LOOK_MS + LOOK_GRACE_MS;
        let now = look.from <= ctx.now;
        let running = Running { look: Some(look), probing: now, deadline, ..running };
        if now && (!allowed_here(active.session.as_ref(), page, ctx.lockdown) || page.is_some_and(ctx.lockdown)) {
            return self.looked(running, Raw::Done, page.cloned(), ctx);
        }
        let running = active.running.insert(running);
        if now { look_op(running, signed_in, page, ctx.now).into_iter().collect() } else { Vec::new() }
    }

    /// What the page shows now that the work of `running` is done.
    fn looked(&mut self, mut running: Running<K, C>, raw: Raw<K>, page: Option<Url>, ctx: &Ctx<K>) -> Vec<Effect<K, C>> {
        let Some(active) = self.active.as_mut() else { return Vec::new() };
        let (Some(session), Some(look)) = (active.session.as_mut(), running.look.as_mut()) else { return Vec::new() };
        let done = look.done.clone();
        let outcome = match raw {
            _ if !allowed_here(Some(session), page.as_ref(), ctx.lockdown) => format!("{done} The tab moved to a site the agent may not use yet."),
            _ if page.as_ref().is_some_and(ctx.lockdown) => format!("{done} {LOCKED}"),
            Raw::Script(raw) if raw == "same" => NO_CHANGE.to_owned(),
            Raw::Script(raw) => {
                let (unloading, raw) = raw.strip_prefix(UNLOADING).map_or((false, raw.as_str()), |rest| (true, rest));
                let (doc, body) = super::snapshot::split(raw);
                let blank = running.call.tool.target_url().is_some() && body.starts_with("Address: about:blank\n");
                // The page the load leaves answers until it unloads; one that never began to unload by
                // `LEAVE_MS` later had a same-document load, or none.
                let leaving = look.leaves.as_deref() == Some(doc) && (unloading || ctx.now < look.from + LEAVE_MS);
                // A tab no snapshot was taken of yet tells the page it leaves only by its address.
                let left = look.left.as_ref().is_some_and(|left| body.lines().next() == Some(&format!("Address: {left}")));
                let leaving = leaving || left;
                if raw.is_empty() || blank || leaving {
                    if ctx.now < running.deadline {
                        // Another document is loading, which a wait for changes counts as one.
                        look.change = false;
                        active.running = Some(Running { probing: false, ..running });
                        return Vec::new();
                    }
                    format!("{done} {STILL_LOADING}")
                } else {
                    let tab = running.call.tool.tab().or_else(|| session.id_of(running.tab?)).unwrap_or_default();
                    let raw = session.hide(raw, page.as_ref());
                    // Elements an answer cuts off stay new for the next snapshot of changes.
                    let changed = session.snapshot(tab, &raw, true, false);
                    if changed.len() <= MAX_LOOK_BYTES {
                        session.snapshot(tab, &raw, true, true);
                    }
                    let done = if done.is_empty() { "The page changed." } else { &done };
                    format!("{done}\n{}", super::page_answer(&first_lines(changed)))
                }
            }
            _ => format!("{done} Tarn cannot show the tab now."),
        };
        self.finish(running.call, page.as_ref(), Outcome::Text(outcome.trim_start().to_owned()), ctx.now)
    }

    /// The connection `conn` closed. An approved session with a resume token stays until its agent
    /// comes back, it idles out or the user stops it; the call already running finishes, so a tab
    /// it opens still joins the session, and the calls still waiting end.
    pub fn closed(&mut self, conn: u64) -> Vec<Effect<K, C>> {
        self.refused.remove(&conn);
        let Some(active) = self.active.as_mut().filter(|a| a.conn == Some(conn)) else { return Vec::new() };
        if active.resume.is_none() || active.session.is_none() {
            return self.stop(super::STOPPED, true, false);
        }
        active.conn = None;
        let held = active.held.take_if(|h| matches!(h.then, Then::Call(_))).and_then(|h| match h.then {
            Then::Call(call) => Some(call),
            Then::Load(..) => None,
        });
        let mut out: Vec<Effect<K, C>> =
            [held, active.paused.take()].into_iter().flatten().map(|c| Effect::Reply(c.token, Outcome::Error(super::STOPPED.into()))).collect();
        out.push(Effect::Show(false));
        out
    }

    /// Called every `TICK` while `active`: times out questions and calls, ends an idle session
    /// and polls a wait.
    pub fn tick(&mut self, ctx: &Ctx<K>) -> Vec<Effect<K, C>> {
        if self.mode_off(ctx) {
            return self.stop(super::OFF, true, false);
        }
        let Some(active) = self.active.as_mut() else { return Vec::new() };
        let t = ctx.now;
        let offers = (active.offers.0.clone().filter(|_| ctx.profile_on), active.offers.1 && ctx.tabs_on);
        if offers != active.offers {
            active.offers = offers;
            return vec![Effect::Show(false)];
        }
        // A question can stay open for a minute, and what the action did is known already.
        if let Some(running) = active.running.take_if(|r| r.look.is_some() && active.held.is_some()) {
            let done = running.look.map(|l| l.done).unwrap_or_default();
            return self.finish(running.call, None, Outcome::Text(format!("{done} {ASKING}").trim_start().to_owned()), t);
        }
        if let Some(held) = active.held.as_ref() {
            let limit = if matches!(held.ask, Ask::User(_)) { ASK_USER_TIMEOUT_MS } else { PROMPT_TIMEOUT_MS };
            if t - held.since < limit {
                return Vec::new();
            }
            let held = active.held.take().expect("checked above");
            let mut out = vec![Effect::Show(false)];
            if let Then::Call(call) = held.then {
                out.extend(self.finish(call, None, Outcome::Error(NO_ANSWER.into()), t));
            }
            if held.ask == Ask::Connect {
                out.extend(self.stop(NO_ANSWER, true, false));
            }
            return out;
        }
        if let Some(running) = active.running.as_mut() {
            if t >= running.deadline {
                let running = active.running.take().expect("checked above");
                let outcome = match running.call.tool {
                    _ if running.look.is_some() => Outcome::Text(format!("{} {STILL_LOADING}", running.look.map(|l| l.done).unwrap_or_default())),
                    Tool::WaitFor { .. } => Outcome::Text(TIMED_OUT.into()),
                    _ => Outcome::Error("The page did not answer in time.".into()),
                };
                return self.finish(running.call, None, outcome, t);
            }
            let page = running.tab.and_then(|k| page_of(pages(active.session.as_ref(), ctx), k));
            if let Some(from) = running.look.as_ref().filter(|_| !running.probing).map(|l| l.from) {
                if t < from {
                    return Vec::new();
                }
                if !allowed_here(active.session.as_ref(), page.as_ref(), ctx.lockdown) {
                    let running = active.running.take().expect("checked above");
                    return self.looked(running, Raw::Unavailable, page, ctx);
                }
                running.probing = true;
                let signed_in = active.session.as_ref().is_some_and(|s| s.mode != Mode::Throwaway);
                return look_op(running, signed_in, page.as_ref(), t).into_iter().collect();
            }
            if let Tool::WaitFor { text, .. } = &running.call.tool
                && !running.probing
                && (text.is_none() || allowed_here(active.session.as_ref(), page.as_ref(), ctx.lockdown))
            {
                running.probing = true;
                let op = Op::Script(bound(AgentScript::Wait { text: text.as_deref() }.source(), &guard(page.as_ref())));
                return vec![Effect::Run { run: running.run, tab: running.tab, op }];
            }
            return Vec::new();
        }
        if active.session.as_ref().is_some_and(|s| s.idle(t)) {
            return self.stop(super::IDLE_ENDED, true, false);
        }
        Vec::new()
    }

    /// Ends the session: waiting calls are refused, with `close` the window closes, and with
    /// `refuse` (the user denied or stopped it) the connection may not ask again.
    pub fn stop(&mut self, why: &str, close: bool, refuse: bool) -> Vec<Effect<K, C>> {
        let Some(mut active) = self.active.take() else { return Vec::new() };
        if refuse {
            self.refused.extend(active.conn);
            self.refused_tokens.extend(active.resume.take());
        }
        let held = active.held.take().and_then(|h| match h.then {
            Then::Call(call) => Some(call),
            Then::Load(..) => None,
        });
        let mut out: Vec<Effect<K, C>> = [held, active.running.take().map(|r| r.call), active.paused.take()]
            .into_iter()
            .flatten()
            .map(|c| Effect::Reply(c.token, Outcome::Error(why.into())))
            .collect();
        out.push(Effect::Sites(None));
        out.push(if close { Effect::CloseWindow } else { Effect::Show(false) });
        out
    }

    pub fn banner(&self) -> Option<Banner> {
        let active = self.active.as_ref()?;
        let client = &active.client;
        let stop = ("Stop", Choice::Stop, false);
        let mode = active.session.as_ref().map(|s| s.mode);
        let everywhere = active.session.as_ref().is_some_and(Session::all);
        let all = if everywhere { ("Ask Again", Choice::AskAgain, false) } else { ("Allow All", Choice::AllowAll, false) };
        if let Some(prompt) = active.confirm_all {
            // The bar shows one line of `text::MAX_TITLE_CHARS`: what it allows comes first, the name it gives last.
            let name: String = client.chars().take(16).collect();
            let text = format!("No questions until the session ends: any site, form, password or payment field and upload, for “{name}”?");
            return Some(Banner { text, buttons: vec![("Allow All", Choice::AllowAll, false), ("Back", Choice::Back, true), stop], asking: true, prompt });
        }
        let (text, buttons, asking) = match active.held.as_ref().map(|h| &h.ask) {
            Some(Ask::Connect) => {
                let mut text = format!("“{client}” (the name it gives) wants to control this window. It starts with no sites allowed.");
                let mut buttons = vec![("Allow Looking", Choice::Look, false), ("Allow Acting", Choice::Act, true)];
                if let Some(profile) = &active.offers.0 {
                    text.push_str(&format!(" Use My Logins lets it act in its own tabs of “{profile}”, signed in."));
                    buttons.push(("Use My Logins", Choice::Profile, false));
                }
                if active.offers.1 {
                    text.push_str(" Use My Tabs lets it act in your open tabs.");
                    buttons.push(("Use My Tabs", Choice::Tabs, false));
                }
                buttons.push(("Deny", Choice::Deny, false));
                (text, buttons, true)
            }
            Some(Ask::Held(site)) => (
                format!("A page the agent uses tried to open {site}. Allow the agent there?"),
                vec![("Allow", Choice::Allow, false), ("Deny", Choice::Deny, true), all, stop],
                true,
            ),
            Some(Ask::Site(site)) => {
                (format!("The agent wants to use {site}."), vec![("Allow", Choice::Allow, true), ("Deny", Choice::Deny, false), all, stop], true)
            }
            Some(Ask::Sensitive(site)) => (
                match mode {
                    Some(Mode::Profile | Mode::Tabs) => {
                        format!("The agent, signed in as you, wants to submit a form or act where a password or payment field holds a value on {site}.")
                    }
                    _ => format!("The agent wants to click or submit on {site}, where a password or payment field holds a value."),
                },
                vec![("Allow Once", Choice::Allow, false), ("Deny", Choice::Deny, true), all, stop],
                true,
            ),
            Some(Ask::Paste { from, to, field }) => {
                let mut buttons = vec![("Allow Once", Choice::Allow, false), ("Deny", Choice::Deny, true), stop];
                if everywhere {
                    buttons.insert(2, all);
                }
                (format!("Paste a secret from {from} into {to}? The agent cannot read it. The field: {field}"), buttons, true)
            }
            Some(Ask::Upload(site, file)) => (file.question(site), vec![("Allow Once", Choice::Allow, false), ("Deny", Choice::Deny, true), all, stop], true),
            Some(Ask::User(message)) => {
                let mut buttons = vec![("Done", Choice::Allow, true), ("Cancel", Choice::Deny, false), stop];
                if everywhere {
                    buttons.insert(2, all);
                }
                (format!("The agent asks: {message}"), buttons, true)
            }
            None => {
                let (scope, paused, mode) = active.session.as_ref().map_or((Scope::Look, false, Mode::Throwaway), |s| (s.scope, s.paused, s.mode));
                let what = if scope == Scope::Act { "act" } else { "look" };
                let state = match (paused, mode) {
                    (true, _) => "paused",
                    (false, Mode::Throwaway) => "controlling this window",
                    (false, Mode::Profile) => "controlling this window, signed in as you,",
                    (false, Mode::Tabs) => "using your tabs",
                };
                let pause = (if paused { "Resume" } else { "Pause" }, Choice::Pause, false);
                if everywhere {
                    (
                        format!("“{client}” is {state} and may {what} on every site without asking you (Allow All). Treat what it reads as untrusted."),
                        vec![pause, all, ("Stop", Choice::Stop, true)],
                        false,
                    )
                } else {
                    (
                        format!("“{client}” is {state} and may {what} on the sites you allowed. Treat what it reads as untrusted."),
                        vec![pause, all, ("Stop", Choice::Stop, true)],
                        false,
                    )
                }
            }
        };
        let prompt = active.held.as_ref().map_or(0, |h| h.id);
        let text = if everywhere && asking { format!("Allow All is on. {text}") } else { text };
        Some(Banner { text, buttons, asking, prompt })
    }

    pub fn opened(&mut self, key: K) {
        if let Some(session) = self.active.as_mut().and_then(|a| a.session.as_mut()) {
            session.opened(key);
        }
    }

    pub fn room(&self) -> bool {
        self.active.as_ref().and_then(|a| a.session.as_ref()).is_none_or(Session::room)
    }

    pub fn mode(&self) -> Option<Mode> {
        self.active.as_ref().and_then(|a| a.session.as_ref()).map(|s| s.mode)
    }

    fn mode_off(&self, ctx: &Ctx<K>) -> bool {
        match self.mode() {
            Some(Mode::Profile) => !ctx.profile_on,
            Some(Mode::Tabs) => !ctx.tabs_on,
            _ => false,
        }
    }

    /// The session's actions, newest first.
    pub fn log(&self) -> Vec<Entry> {
        self.active.as_ref().and_then(|a| a.session.as_ref()).map(|s| s.log().rev().cloned().collect()).unwrap_or_default()
    }

    fn hold(&mut self, ask: Ask, then: Then<K, C>, page: Option<Url>, now: i64) -> Vec<Effect<K, C>> {
        let Some(active) = self.active.as_mut() else { return Vec::new() };
        if active.held.is_some() {
            return match then {
                Then::Call(call) => vec![Effect::Reply(call.token, Outcome::Error(BUSY_ASKING.into()))],
                Then::Load(..) => Vec::new(),
            };
        }
        self.next_prompt += 1;
        active.held = Some(Held { id: self.next_prompt, ask, then, since: now, page });
        vec![Effect::Show(true)]
    }

    /// Checks and runs `call`; `confirmed_for` is the page a sensitive action was allowed on, and
    /// `charge` counts the call against the rate limit (once, when it first arrives).
    fn run(&mut self, call: Call<C>, confirmed_for: Option<Url>, charge: bool, ctx: &Ctx<K>) -> Vec<Effect<K, C>> {
        let Some(session) = self.active.as_mut().and_then(|a| a.session.as_mut()) else {
            return vec![Effect::Reply(call.token, Outcome::Error(super::DENIED.into()))];
        };
        let tabs = pages(Some(session), ctx);
        session.sync_tabs(&tabs.iter().map(|p| p.key).collect::<Vec<_>>());
        let tab = call.tool.tab().and_then(|t| session.tab(t));
        let page = tab.and_then(|k| page_of(tabs, k));
        let confirmed = confirmed_for.is_some() && confirmed_for == page;
        let verdict = session.check(&call.tool, page.as_ref(), ctx.localhost, ctx.now, charge, ctx.lockdown);
        let mut out: Vec<Effect<K, C>> = std::mem::take(&mut session.fresh).then(|| Effect::Sites(Some(session.allowed_sites()))).into_iter().collect();
        out.extend(match verdict {
            Verdict::Allow => self.execute(call, tab, page, confirmed, ctx),
            Verdict::AskSite(site) => self.hold(Ask::Site(site), Then::Call(call), None, ctx.now),
            Verdict::Deny(why) => self.finish(call, page.as_ref(), Outcome::Error(why), ctx.now),
        });
        out
    }

    fn execute(&mut self, call: Call<C>, tab: Option<K>, page: Option<Url>, confirmed: bool, ctx: &Ctx<K>) -> Vec<Effect<K, C>> {
        let origin = guard(page.as_ref());
        let submits = self.mode().is_some_and(|m| m != Mode::Throwaway);
        let trusted = self.active.as_ref().and_then(|a| a.session.as_ref()).is_some_and(Session::all);
        let script = |s: AgentScript| Op::Script(bound(s.source(), &origin));
        let act = |target: u32, act: Act| script(AgentScript::Act { target, act, confirmed, submits, trusted });
        let op = match &call.tool {
            Tool::EndSession => return self.finish(call, None, Outcome::Text(super::ENDED.into()), ctx.now),
            Tool::AskUser { message } => {
                let message = crate::text::bounded_title(message);
                return self.hold(Ask::User(message), Then::Call(call), None, ctx.now);
            }
            Tool::TabsList => {
                let Some(session) = self.active.as_mut().and_then(|a| a.session.as_mut()) else { return Vec::new() };
                let theirs = session.mode == Mode::Tabs;
                let lines: Vec<String> = session
                    .tabs()
                    .to_vec()
                    .into_iter()
                    .filter_map(|(n, key)| {
                        let page = pages(Some(session), ctx).iter().find(|p| p.key == key)?;
                        let site = page.url.as_ref().and_then(if theirs { super::web_site } else { super::site_of });
                        Some(match (&page.url, site) {
                            (_, None) if theirs => format!("[{n}] a page the agent cannot use"),
                            (Some(url), Some(_)) if theirs && !session.may_use(url, (ctx.lockdown)(url)) => format!("[{n}] a page the agent may not use yet"),
                            (Some(url), Some(site)) if !session.may_use(url, (ctx.lockdown)(url)) => {
                                format!("[{n}] a page on a site the agent may not use yet ({site})")
                            }
                            (url, _) => {
                                // One text, so a secret either shows is hidden in both.
                                let both = format!("{}\n{}", url.as_ref().map_or("about:blank", Url::as_str), page.title);
                                let both = session.hide(&both, page.url.as_ref());
                                let (address, title) = both.split_once('\n').unwrap_or((&both, ""));
                                format!("[{n}] {address} — {}", whole_handles(crate::text::bounded_title(title)))
                            }
                        })
                    })
                    .collect();
                let text = if lines.is_empty() { NO_TABS.to_owned() } else { super::page_answer(&lines.join("\n")) };
                return self.finish(call, None, Outcome::Text(text), ctx.now);
            }
            Tool::TabOpen { url } => match super::agent_url(url, ctx.localhost) {
                Some(url) => Op::Open(url),
                None => return self.finish(call, None, Outcome::Error("Tarn does not let an agent open this address.".into()), ctx.now),
            },
            Tool::Navigate { url, .. } => match super::agent_url(url, ctx.localhost) {
                Some(url) => Op::Load(url),
                None => return self.finish(call, None, Outcome::Error("Tarn does not let an agent open this address.".into()), ctx.now),
            },
            Tool::TabClose { .. } => Op::Close,
            Tool::Back { .. } => Op::Back,
            Tool::Forward { .. } => Op::Forward,
            Tool::Reload { .. } => Op::Reload,
            Tool::Snapshot { .. } => script(AgentScript::Snapshot { signed_in: submits }),
            Tool::ReadText { .. } => match &page {
                Some(page) => Op::Text(page.clone()),
                None => return self.finish(call, None, Outcome::Error(LOCKED.into()), ctx.now),
            },
            Tool::Screenshot { .. } => script(AgentScript::Sensitive { signed_in: submits }),
            Tool::WaitFor { text: None, ms, changes: true, .. } => script(AgentScript::Look { signed_in: submits, change: true, ms: *ms }),
            Tool::WaitFor { text, .. } => script(AgentScript::Wait { text: text.as_deref() }),
            Tool::Click { target, .. } => act(*target, Act::Click),
            Tool::Point { tab, x, y, to } => match self.active.as_ref().and_then(|a| a.session.as_ref()).and_then(|s| s.shots.get(tab)) {
                Some((width, doc)) => act(0, Act::Point { x: *x, y: *y, to: *to, width: *width, doc }),
                None => return self.finish(call, page.as_ref(), Outcome::Error(NO_SHOT.into()), ctx.now),
            },
            Tool::Type { target, .. } if call.submit_only => act(*target, Act::Submit),
            Tool::Type { target, text, submit, .. } => act(*target, Act::Type { text, submit: *submit }),
            Tool::Paste { tab, target, secret } => {
                let kept = self.active.as_ref().and_then(|a| a.session.as_ref()).and_then(|s| s.secrets.value(*secret));
                let to = page.as_ref().and_then(super::site_of);
                match (kept, to) {
                    (None, _) => return self.finish(call, page.as_ref(), Outcome::Error(NO_SECRET.into()), ctx.now),
                    (_, None) => return self.finish(call, None, Outcome::Error(LOCKED.into()), ctx.now),
                    (Some((_, from)), Some(to)) if !confirmed => {
                        let from = if from.is_empty() { "a page without an address".to_owned() } else { from.to_owned() };
                        let field =
                            self.active.as_ref().and_then(|a| a.session.as_ref()?.element(*tab, *target)).unwrap_or_else(|| format!("element {target}"));
                        return self.hold(Ask::Paste { from, to, field }, Then::Call(Call { sensitive_ok: false, ..call }), page, ctx.now);
                    }
                    (Some((value, _)), Some(_)) => {
                        script(AgentScript::Act { target: *target, act: Act::Paste(value), confirmed: confirmed && call.sensitive_ok, submits, trusted })
                    }
                }
            }
            Tool::Select { target, value, .. } => act(*target, Act::Select(value)),
            Tool::PressKey { key, .. } => act(0, Act::Key { key: &key.key, ctrl: key.ctrl, alt: key.alt, shift: key.shift, meta: key.meta }),
            Tool::Hover { target, .. } => act(*target, Act::Hover),
            Tool::FillForm { .. } if call.submit_only => act(0, Act::Submit),
            Tool::FillForm { fields, submit, .. } => act(0, Act::Fill { fields, submit: *submit }),
            Tool::Scroll { target, down, .. } => act(target.unwrap_or(0), Act::Scroll { down: *down }),
            Tool::UploadFile { target, path, .. } => {
                let here = page.as_ref().and_then(super::site_of);
                let checked = match call.upload.as_ref().filter(|(allowed, _)| confirmed && page.as_ref() == Some(allowed)) {
                    Some((_, allowed)) => allowed.read().map(|bytes| (allowed.clone(), Some(bytes))),
                    None if trusted => Upload::check(path).and_then(|u| u.read().map(|bytes| (u, Some(bytes)))),
                    None => Upload::check(path).map(|u| (u, None)),
                };
                match (checked, here) {
                    (Err(why), _) => return self.finish(call, page.as_ref(), Outcome::Error(why), ctx.now),
                    (Ok(_), None) => return self.finish(call, None, Outcome::Error(LOCKED.into()), ctx.now),
                    (Ok((upload, None)), Some(site)) => {
                        let call = Call { sensitive_ok: false, upload: None, ..call };
                        return self.hold(Ask::Upload(site, upload), Then::Call(call), page, ctx.now);
                    }
                    (Ok((upload, Some(bytes))), Some(_)) => {
                        let data = engine::agent_scripts::base64(&bytes);
                        let act = Act::Upload { name: &upload.name, mime: upload.mime(), data: &data };
                        // Only in the document of the exact page the user allowed, not one a same-document navigation brought since.
                        let here = page.as_ref().map_or_else(String::new, |p| format!(" && location.href === {}", engine::handover::js_string(p.as_str())));
                        let source = AgentScript::Act { target: *target, act, confirmed: confirmed && call.sensitive_ok, submits, trusted }.source();
                        Op::Script(bound(source, &format!("{origin}{here}")))
                    }
                }
            }
        };
        let deadline = match &call.tool {
            Tool::WaitFor { ms, .. } => ctx.now + i64::from(*ms),
            _ => ctx.now + PROMPT_TIMEOUT_MS,
        };
        self.next_run += 1;
        let run = self.next_run;
        let confirmed = if matches!(call.tool, Tool::UploadFile { .. } | Tool::Paste { .. }) { confirmed && call.sensitive_ok } else { confirmed };
        let Some(active) = self.active.as_mut() else { return Vec::new() };
        let look = matches!(call.tool, Tool::WaitFor { text: None, changes: true, .. }).then(|| Look { change: true, from: ctx.now, ..Look::default() });
        let deadline = if look.is_some() { deadline + LOOK_GRACE_MS } else { deadline };
        active.running = Some(Running { run, tab, call, confirmed, deadline, origin, png: None, doc: None, look, probing: true });
        vec![Effect::Run { run, tab, op }]
    }

    fn finish(&mut self, call: Call<C>, page: Option<&Url>, outcome: Outcome, now: i64) -> Vec<Effect<K, C>> {
        if let Some(session) = self.active.as_mut().and_then(|a| a.session.as_mut()) {
            let summary = match &outcome {
                Outcome::Text(t) => t.lines().next().unwrap_or_default().to_owned(),
                Outcome::Image(_) => "Screenshot".to_owned(),
                Outcome::Error(e) => format!("Refused: {e}"),
            };
            session.record(now, &call.tool, page.and_then(super::site_of), summary);
        }
        vec![Effect::Reply(call.token, outcome), Effect::Show(false)]
    }
}

/// Whether the session may use the site `page` shows now; a page without a site counts as allowed.
fn allowed_here<K: Copy + PartialEq>(session: Option<&Session<K>>, page: Option<&Url>, lockdown: &dyn Fn(&Url) -> bool) -> bool {
    page.is_none_or(|url| session.is_some_and(|s| s.may_use(url, lockdown(url))))
}

fn look_op<K: Copy, C>(running: &Running<K, C>, signed_in: bool, page: Option<&Url>, now: i64) -> Option<Effect<K, C>> {
    let ms = u32::try_from(running.deadline - LOOK_GRACE_MS - now).unwrap_or(0);
    let script = AgentScript::Look { signed_in, change: running.look.as_ref()?.change, ms };
    Some(Effect::Run { run: running.run, tab: running.tab, op: Op::Script(bound(script.source(), &guard(page))) })
}

/// The lines of `text` that fit an action's answer.
fn first_lines(mut text: String) -> String {
    if text.len() > MAX_LOOK_BYTES {
        let end = text.bytes().take(MAX_LOOK_BYTES).rposition(|b| b == b'\n').unwrap_or(0);
        let left = text[end..].lines().count().saturating_sub(1);
        text.truncate(end);
        text.push_str(&format!("\n[{left} more lines; snapshot lists them all]"));
    }
    text
}

/// The token at the end of a `Sensitive` answer, after its flag and the text the page shows.
fn doc_token(raw: &str) -> &str {
    raw.rsplit_once('\u{3}').map_or(raw.get(2..).unwrap_or_default(), |(_, token)| token)
}

/// Whether a `Wait` answer still shows `want` once secrets are hidden, so no wait can probe one.
fn shows<K: Copy + PartialEq>(session: Option<&mut Session<K>>, raw: &str, want: Option<&str>, page: Option<&Url>) -> bool {
    want.is_none_or(|want| session.is_some_and(|s| s.hide(raw.get(1..).unwrap_or_default(), page).contains(want)))
}

/// Page text without the word its limit cut, which could be the start of a secret.
fn whole_words(text: &str) -> &str {
    if text.encode_utf16().count() < MAX_TEXT_CHARS {
        return text;
    }
    // A cut can split a spaced card number or code below what `secrets` recognises; its pieces go too.
    let end = text.char_indices().rev().nth(63).map_or(0, |(at, _)| at);
    text[..end].trim_end_matches(|c: char| !c.is_whitespace())
}

/// `title` cut for display without a `[secret N]` handle cut into another number.
fn whole_handles(title: String) -> String {
    match title.strip_suffix('…').map(super::snapshot::whole_handles) {
        Some(whole) if whole.len() + '…'.len_utf8() < title.len() => format!("{whole}…"),
        _ => title,
    }
}

/// The page text of a `Sensitive` answer, without the document token after it.
fn shown_text(raw: &str) -> &str {
    raw.rsplit_once('\u{3}').map_or("", |(shown, _)| shown)
}

/// A screenshot token without its count of scrolls and open shadow roots, which a page that keeps
/// scrolling a box or adding components changes all the time: the screenshot still answers, but no
/// point may use it.
fn view_of(token: &str) -> &str {
    token.rsplit_once(',').map_or(token, |(view, _)| view)
}

/// The condition a document must meet to run a script checked for `page`: its origin, or for a
/// page without one ("null", shared by every opaque document) that exact address as well.
fn guard(page: Option<&Url>) -> String {
    let js = engine::handover::js_string;
    match page.map(|p| (p, p.origin().ascii_serialization())) {
        Some((_, origin)) if origin != "null" => format!("location.origin === {}", js(&origin)),
        Some((page, _)) => format!("location.origin === \"null\" && location.href === {}", js(page.as_str())),
        None => "location.origin === \"null\" && location.href === \"about:blank\"".to_owned(),
    }
}

/// `source` that runs only where `guard` holds and answers nothing elsewhere.
fn bound(source: String, guard: &str) -> String {
    format!("if (!({guard})) return '';\n{source}")
}

fn pages<'a, K>(session: Option<&Session<K>>, ctx: &Ctx<'a, K>) -> &'a [Page<K>] {
    match session.map(|s| s.mode) {
        Some(Mode::Tabs) => ctx.yours,
        _ => ctx.tabs,
    }
}

fn page_of<K: PartialEq>(tabs: &[Page<K>], key: K) -> Option<Url> {
    tabs.iter().find(|p| p.key == key).and_then(|p| p.url.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    type Ctl = Controller<u8, &'static str>;

    fn ctx(tabs: &[Page<u8>], now: i64) -> Ctx<'_, u8> {
        Ctx {
            enabled: true,
            localhost: false,
            now,
            tabs,
            profile_on: false,
            profile: None,
            tabs_on: false,
            yours: &[],
            lockdown: &|u| u.host_str() == Some("locked.test"),
        }
    }

    fn page(key: u8, url: &str) -> Page<u8> {
        Page { key, url: Url::parse(url).ok(), title: format!("t{key}") }
    }

    fn replies(effects: &[Effect<u8, &'static str>]) -> Vec<(&'static str, Outcome)> {
        effects.iter().filter_map(|e| if let Effect::Reply(t, o) = e { Some((*t, o.clone())) } else { None }).collect()
    }

    fn runs(effects: &[Effect<u8, &'static str>]) -> Vec<(u64, Option<u8>, Op)> {
        effects.iter().filter_map(|e| if let Effect::Run { run, tab, op } = e { Some((*run, *tab, op.clone())) } else { None }).collect()
    }

    fn ans(c: &mut Ctl, choice: Choice, ctx: &Ctx<'_, u8>) -> Vec<Effect<u8, &'static str>> {
        let prompt = c.banner().map_or(0, |b| b.prompt);
        c.answer(choice, prompt, ctx)
    }

    fn approved(scope: Choice) -> Ctl {
        let mut c = Ctl::default();
        let e = c.call(1, Some("claude-code"), None, Tool::TabsList, "a", &ctx(&[], 0));
        assert!(e.contains(&Effect::OpenWindow) && e.contains(&Effect::Show(true)));
        assert!(replies(&e).is_empty(), "nothing runs before the user allows it");
        assert_eq!(c.banner().unwrap().buttons.len(), 3);
        let e = ans(&mut c, scope, &ctx(&[], 10));
        assert_eq!(replies(&e), vec![("a", Outcome::Text("No agent tabs. Open one with tab_open.".into()))]);
        c
    }

    /// The page's answer to the read that follows an action, and the reply it leads to.
    fn seen(c: &mut Ctl, run: u64, page: &str, ctx: &Ctx<'_, u8>) -> Outcome {
        let e = c.tick(ctx);
        let looks = runs(&e);
        assert!(looks.is_empty() || matches!(&looks[..], [(r, _, Op::Script(src))] if *r == run && src.contains("change = false")), "{e:?}");
        replies(&c.raw(run, Raw::Script(page.into()), ctx))[0].1.clone()
    }

    const PAGE: &str = "Document: d2\nAddress: https://shop.test/\nTitle: Shop\nScrolled: 0 of 0\nElements:\n[1] button \"Buy\"";

    fn yours<'a>(tabs: &'a [Page<u8>], yours: &'a [Page<u8>], now: i64) -> Ctx<'a, u8> {
        Ctx { yours, profile: Some("Work".into()), profile_on: true, tabs_on: true, ..ctx(tabs, now) }
    }

    #[test]
    fn the_profile_and_tabs_modes_are_offered_only_while_their_settings_are_on() {
        let mut c = Ctl::default();
        c.call(1, None, None, Tool::TabsList, "a", &ctx(&[], 0));
        let labels: Vec<_> = c.banner().unwrap().buttons.iter().map(|b| b.0).collect();
        assert_eq!(labels, ["Allow Looking", "Allow Acting", "Deny"]);
        assert!(ans(&mut c, Choice::Tabs, &yours(&[], &[], 1)).is_empty(), "a mode not offered at connect is ignored");
        assert!(ans(&mut c, Choice::Profile, &yours(&[], &[], 1)).is_empty());
        assert_eq!(c.mode(), None);

        let mut c = Ctl::default();
        c.call(1, None, None, Tool::TabsList, "a", &yours(&[], &[], 0));
        let banner = c.banner().unwrap();
        assert!(banner.text.contains("“Work”"), "{}", banner.text);
        assert!(banner.buttons.iter().any(|b| b.1 == Choice::Profile) && banner.buttons.iter().any(|b| b.1 == Choice::Tabs));
        assert!(ans(&mut c, Choice::Tabs, &ctx(&[], 1)).is_empty(), "a setting turned off since is not taken");
        assert_eq!(c.tick(&Ctx { tabs_on: false, ..yours(&[], &[], 1) }), vec![Effect::Show(false)], "the bar drops its button");
        assert!(!c.banner().unwrap().buttons.iter().any(|b| b.1 == Choice::Tabs));
        let e = ans(&mut c, Choice::Profile, &yours(&[], &[], 2));
        assert!(e.contains(&Effect::Switch(Mode::Profile)));
        assert_eq!(c.mode(), Some(Mode::Profile));
    }

    #[test]
    fn turning_a_mode_off_ends_its_session() {
        let mut c = Ctl::default();
        c.call(1, None, None, Tool::TabsList, "a", &yours(&[], &[], 0));
        ans(&mut c, Choice::Tabs, &yours(&[], &[], 1));
        assert!(c.tick(&yours(&[], &[], 2)).is_empty());
        let e = c.tick(&Ctx { tabs_on: false, ..yours(&[], &[], 3) });
        assert!(e.contains(&Effect::Sites(None)) && !c.active());
        let mut c = Ctl::default();
        c.call(1, None, None, Tool::TabsList, "a", &yours(&[], &[], 0));
        ans(&mut c, Choice::Profile, &yours(&[], &[], 1));
        let e = c.call(1, None, None, Tool::TabsList, "b", &Ctx { profile_on: false, ..yours(&[], &[], 2) });
        assert_eq!(replies(&e)[0], ("b", Outcome::Error(super::super::OFF.into())));
        assert!(e.contains(&Effect::CloseWindow) && !c.active());
    }

    #[test]
    fn in_the_users_tabs_every_tool_needs_the_site_and_hidden_tabs_name_none() {
        let mut c = Ctl::default();
        let theirs = [page(3, "https://mail.private.test/inbox"), page(4, "file:///Users/me/notes.txt"), page(5, "https://shop.test/")];
        c.call(1, None, None, Tool::TabsList, "a", &yours(&[], &theirs, 0));
        let e = ans(&mut c, Choice::Tabs, &yours(&[], &theirs, 1));
        assert!(e.contains(&Effect::Switch(Mode::Tabs)));
        let Outcome::Text(text) = &replies(&e)[0].1 else { panic!("{e:?}") };
        assert!(!text.contains("private.test") && !text.contains("notes") && !text.contains("shop.test") && !text.contains("t3"), "{text}");
        assert!(text.contains("[1] a page the agent may not use yet") && text.contains("[2] a page the agent cannot use"), "{text}");

        let e = c.call(1, None, None, Tool::Reload { tab: 2 }, "r", &yours(&[], &theirs, 2000));
        assert!(matches!(&replies(&e)[0].1, Outcome::Error(t) if t.contains("only web pages")), "{e:?}");
        let e = c.call(1, None, None, Tool::TabClose { tab: 1 }, "c", &yours(&[], &theirs, 3000));
        assert!(runs(&e).is_empty() && replies(&e).is_empty(), "closing a tab asks for its site first");
        assert!(c.banner().unwrap().text.contains("private.test"));
        let e = ans(&mut c, Choice::Deny, &yours(&[], &theirs, 3100));
        assert_eq!(replies(&e)[0].1, Outcome::Error(super::super::DENIED.into()), "the refusal does not name the tab's site");
        let e = c.call(1, None, None, Tool::Navigate { tab: 1, url: "https://shop.test/".into() }, "n", &yours(&[], &theirs, 4000));
        assert_eq!(replies(&e)[0].1, Outcome::Error(super::super::DENIED.into()), "a denied tab is not led away either: {e:?}");
        let e = c.call(1, None, None, Tool::Snapshot { tab: 1, changes: false, remember: true }, "s", &yours(&[], &theirs, 4100));
        assert_eq!(replies(&e)[0].1, Outcome::Error(super::super::DENIED.into()));

        let e = c.call(1, None, None, Tool::Snapshot { tab: 3, changes: false, remember: true }, "s", &yours(&[], &theirs, 5000));
        assert!(replies(&e).is_empty() && c.banner().unwrap().text.contains("shop.test"));
        let e = ans(&mut c, Choice::Allow, &yours(&[], &theirs, 5100));
        assert!(matches!(&runs(&e)[..], [(_, Some(5), Op::Script(_))]), "{e:?}");
    }

    #[test]
    fn signed_in_modes_ask_before_any_submission_and_hide_what_the_agent_did_not_fill() {
        let theirs = [page(5, "https://shop.test/")];
        for (choice, submits) in [(Choice::Tabs, true), (Choice::Act, false)] {
            let mut c = Ctl::default();
            c.call(1, None, None, Tool::TabsList, "a", &yours(&theirs, &theirs, 0));
            ans(&mut c, choice, &yours(&theirs, &theirs, 1));
            c.call(1, None, None, Tool::Click { tab: 1, target: 2 }, "k", &yours(&theirs, &theirs, 2000));
            let e = ans(&mut c, Choice::Allow, &yours(&theirs, &theirs, 2100));
            let [(run, Some(5), Op::Script(src))] = &runs(&e)[..] else { panic!("{e:?}") };
            assert!(src.contains(&format!("submits = {submits}")), "{src}");
            if submits {
                c.raw(*run, Raw::Script("confirm".into()), &yours(&theirs, &theirs, 2200));
                assert!(c.banner().unwrap().text.contains("signed in as you"));
                ans(&mut c, Choice::Deny, &yours(&theirs, &theirs, 2300));
            } else {
                c.raw(*run, Raw::Script("ok".into()), &yours(&theirs, &theirs, 2200));
            }
            let e = c.call(1, None, None, Tool::Snapshot { tab: 1, changes: false, remember: true }, "s", &yours(&theirs, &theirs, 2400));
            let [(_, Some(5), Op::Script(src))] = &runs(&e)[..] else { panic!("{e:?}") };
            assert!(src.contains(&format!("signedIn = {submits};")), "{src}");
        }
    }

    #[test]
    fn denying_the_site_of_a_users_tab_before_a_navigation_names_it_to_no_one() {
        let mut c = Ctl::default();
        let theirs = [page(3, "https://mail.private.test/inbox")];
        c.call(1, None, None, Tool::TabsList, "a", &yours(&[], &theirs, 0));
        ans(&mut c, Choice::Tabs, &yours(&[], &theirs, 1));
        let e = c.call(1, None, None, Tool::Navigate { tab: 1, url: "https://shop.test/".into() }, "n", &yours(&[], &theirs, 2000));
        assert!(replies(&e).is_empty() && c.banner().unwrap().text.contains("private.test"));
        let e = ans(&mut c, Choice::Deny, &yours(&[], &theirs, 2100));
        assert_eq!(replies(&e)[0].1, Outcome::Error(super::super::DENIED.into()));
        c.call(1, None, None, Tool::TabOpen { url: "https://shop.test/".into() }, "o", &yours(&[], &theirs, 3000));
        let e = ans(&mut c, Choice::Deny, &yours(&[], &theirs, 3100));
        assert!(matches!(&replies(&e)[0].1, Outcome::Error(t) if t.contains("shop.test")), "the agent's own address may be named: {e:?}");
    }

    #[test]
    fn in_the_users_tabs_only_the_agents_own_tabs_count_against_the_cap() {
        let mut c = Ctl::default();
        let theirs: Vec<_> = (0..20).map(|k| page(k, "https://a.test/")).collect();
        c.call(1, None, None, Tool::TabsList, "a", &yours(&[], &theirs, 0));
        ans(&mut c, Choice::Tabs, &yours(&[], &theirs, 1));
        c.call(1, None, None, Tool::TabOpen { url: "https://a.test/".into() }, "o", &yours(&[], &theirs, 2000));
        let e = ans(&mut c, Choice::Allow, &yours(&[], &theirs, 2100));
        let [(run, None, Op::Open(_))] = &runs(&e)[..] else { panic!("twenty open tabs of the user do not block the agent: {e:?}") };
        let mut more = theirs.clone();
        more.push(page(50, "https://a.test/"));
        c.raw(*run, Raw::Opened(Some(50)), &yours(&[], &more, 2200));
        assert!(matches!(seen(&mut c, *run, PAGE, &yours(&[], &more, 2600)), Outcome::Text(t) if t.starts_with("Opened tab 21")));
    }

    #[test]
    fn tabs_list_hides_pages_on_sites_without_a_grant() {
        let mut c = approved(Choice::Look);
        let tabs = [page(3, "https://mail.private.test/inbox"), page(4, "about:blank")];
        let e = c.call(1, None, None, Tool::TabsList, "l", &ctx(&tabs, 2000));
        let Outcome::Text(text) = &replies(&e)[0].1 else { panic!("{e:?}") };
        assert!(!text.contains("inbox") && !text.contains("t3") && text.contains("private.test") && text.contains("about:blank"), "{text}");
    }

    #[test]
    fn nothing_runs_while_agent_control_is_off() {
        let mut c = Ctl::default();
        let e = c.call(1, None, None, Tool::TabsList, "a", &Ctx { enabled: false, ..ctx(&[], 0) });
        assert_eq!(replies(&e), vec![("a", Outcome::Error(super::super::OFF.into()))]);
        assert!(!c.active());
    }

    #[test]
    fn a_session_with_a_resume_token_outlives_its_connection_for_that_token_only() {
        const T: Option<&str> = Some("0123456789abcdef");
        let mut c = Ctl::default();
        c.call(1, Some("tarn-cli"), T, Tool::TabsList, "a", &ctx(&[], 0));
        ans(&mut c, Choice::Act, &ctx(&[], 10));
        c.call(1, None, T, Tool::TabOpen { url: "https://shop.test/".into() }, "o", &ctx(&[], 20));
        let e = ans(&mut c, Choice::Allow, &ctx(&[], 30));
        let [(run, None, Op::Open(_))] = &runs(&e)[..] else { panic!("{e:?}") };
        let e = c.closed(1);
        assert!(c.active() && !e.contains(&Effect::CloseWindow), "the window and its grants stay: {e:?}");
        let e = c.call(2, None, T, Tool::TabsList, "v", &ctx(&[], 35));
        assert_eq!(replies(&e)[0].1, Outcome::Error(super::super::STILL_RUNNING.into()), "not while its last call runs");
        let mut ended = Ctl::default();
        ended.call(1, None, T, Tool::TabsList, "a", &ctx(&[], 0));
        ans(&mut ended, Choice::Act, &ctx(&[], 10));
        ended.call(1, None, T, Tool::TabOpen { url: "https://shop.test/".into() }, "o", &ctx(&[], 20));
        ans(&mut ended, Choice::Allow, &ctx(&[], 30));
        ended.closed(1);
        let e = ended.call(2, None, T, Tool::EndSession, "e", &ctx(&[], 35));
        assert!(e.contains(&Effect::CloseWindow) && !ended.active(), "ending does not wait for the running call: {e:?}");
        let tabs = [page(3, "https://shop.test/")];
        c.raw(*run, Raw::Opened(Some(3)), &ctx(&tabs, 40));
        seen(&mut c, *run, PAGE, &ctx(&tabs, 350));

        assert_eq!(replies(&c.call(2, None, None, Tool::TabsList, "x", &ctx(&tabs, 60)))[0].1, Outcome::Error(super::super::BUSY.into()));
        let other = Some("fedcba9876543210");
        assert_eq!(replies(&c.call(2, None, other, Tool::TabsList, "y", &ctx(&tabs, 70)))[0].1, Outcome::Error(super::super::BUSY.into()));
        let e = c.call(3, None, T, Tool::Snapshot { tab: 1, changes: false, remember: true }, "z", &ctx(&tabs, 80));
        assert!(matches!(&runs(&e)[..], [(_, Some(3), Op::Script(_))]), "the tab opened while away is the session's, its site still allowed: {e:?}");
        assert_eq!(replies(&c.call(4, None, T, Tool::TabsList, "w", &ctx(&tabs, 90)))[0].1, Outcome::Error(super::super::BUSY.into()), "only while it is away");

        c.closed(3);
        let e = c.tick(&ctx(&tabs, 80 + super::super::IDLE_MS));
        assert_eq!(replies(&e)[0].1, Outcome::Error("The page did not answer in time.".into()), "the call left running times out");
        let e = c.tick(&ctx(&tabs, 81 + super::super::IDLE_MS));
        assert!(e.contains(&Effect::CloseWindow) && !c.active(), "an absent agent's session still idles out");
    }

    #[test]
    fn a_closed_connection_ends_its_waiting_calls_and_switching_off_ends_the_waiting_session() {
        const T: Option<&str> = Some("0123456789abcdef");
        let mut c = Ctl::default();
        c.call(1, None, T, Tool::TabsList, "a", &ctx(&[], 0));
        ans(&mut c, Choice::Act, &ctx(&[], 10));
        c.call(1, None, T, Tool::TabOpen { url: "https://shop.test/".into() }, "o", &ctx(&[], 20));
        assert!(c.banner().unwrap().asking);
        assert_eq!(replies(&c.closed(1)), vec![("o", Outcome::Error(super::super::STOPPED.into()))], "a held site question ends with it");
        assert!(!c.banner().unwrap().asking);

        c.call(2, None, T, Tool::TabsList, "l", &ctx(&[], 30));
        ans(&mut c, Choice::Pause, &ctx(&[], 40));
        assert!(c.call(2, None, T, Tool::TabsList, "p", &ctx(&[], 50)).is_empty(), "held while paused");
        assert_eq!(replies(&c.closed(2)), vec![("p", Outcome::Error(super::super::STOPPED.into()))]);

        let e = c.stop(super::super::OFF, true, false);
        assert!(e.contains(&Effect::CloseWindow) && !c.active(), "the switch going off ends a waiting session");
    }

    #[test]
    fn a_denied_or_stopped_token_is_refused_until_the_agent_starts_over() {
        const T: Option<&str> = Some("0123456789abcdef");
        let mut c = Ctl::default();
        c.call(1, None, T, Tool::TabsList, "a", &ctx(&[], 0));
        ans(&mut c, Choice::Deny, &ctx(&[], 10));
        c.closed(1);
        assert_eq!(replies(&c.call(2, None, T, Tool::TabsList, "b", &ctx(&[], 20))), vec![("b", Outcome::Error(super::super::REFUSED.into()))]);
        assert!(!c.active(), "no new question");
        let e = c.call(3, None, Some("fedcba9876543210"), Tool::TabsList, "c", &ctx(&[], 30));
        assert!(e.contains(&Effect::OpenWindow), "a new token asks again");
        ans(&mut c, Choice::Act, &ctx(&[], 40));
        c.closed(3);
        ans(&mut c, Choice::Stop, &ctx(&[], 50));
        assert_eq!(replies(&c.call(4, None, Some("fedcba9876543210"), Tool::TabsList, "d", &ctx(&[], 60)))[0].1, Outcome::Error(super::super::REFUSED.into()));
        let e = c.call(5, None, Some("fedcba9876543210"), Tool::EndSession, "e", &ctx(&[], 70));
        assert_eq!(replies(&e)[0].1, Outcome::Text(super::super::ENDED.into()), "ending it still works");
    }

    #[test]
    fn a_snapshot_with_changes_lists_only_what_changed_in_the_same_document() {
        let mut c = approved(Choice::Look);
        let tabs = [page(3, "https://shop.test/")];
        c.call(1, None, None, Tool::TabsList, "l", &ctx(&tabs, 2000));
        let items: String = (1..30).map(|n| format!("\n[{n}] link \"Item {n}\"")).collect();
        let raw = |doc: &str, extra: &str| format!("Document: {doc}\nAddress: https://shop.test/\nTitle: Shop\nScrolled: 0 of 0\nElements:{items}{extra}");
        let mut look = |changes: bool, remember: bool, raw: String, at: i64| {
            let e = c.call(1, None, None, Tool::Snapshot { tab: 1, changes, remember }, "s", &ctx(&tabs, at));
            let e = if runs(&e).is_empty() { ans(&mut c, Choice::Allow, &ctx(&tabs, at + 1)) } else { e };
            let [(run, Some(3), Op::Script(_))] = &runs(&e)[..] else { panic!("{e:?}") };
            let Outcome::Text(text) = replies(&c.raw(*run, Raw::Script(raw), &ctx(&tabs, at + 3)))[0].1.clone() else { panic!() };
            text
        };
        let first = look(true, true, raw("d1", ""), 3000);
        assert!(first.contains("[29] link") && !first.contains("Document:"), "{first}");
        let second = look(true, true, raw("d1", "\n[30] button \"Buy\""), 5000);
        assert!(second.contains("+ [30] button \"Buy\"") && !second.contains("[29] link"), "{second}");
        let peeked = look(false, false, raw("d1", "\n[30] button \"Buy\"\n[31] button \"Pay\""), 6000);
        assert!(peeked.contains("[31] button") && peeked.contains("[29] link"), "{peeked}");
        let after = look(true, true, raw("d1", "\n[30] button \"Buy\"\n[31] button \"Pay\""), 6500);
        assert!(after.contains("+ [31] button \"Pay\"") && !after.contains("[30] button"), "a snapshot not remembered leaves the base: {after}");
        let reloaded = look(true, true, raw("d2", ""), 7000);
        assert!(reloaded.contains("[29] link") && !reloaded.contains("Changes"), "a new document is shown whole: {reloaded}");
        let full = look(false, true, raw("d2", ""), 9000);
        assert!(full.contains("[29] link"), "{full}");
    }

    #[test]
    fn without_a_token_or_before_approval_a_closed_connection_ends_the_session() {
        let mut c = approved(Choice::Act);
        assert!(c.closed(1).contains(&Effect::CloseWindow) && !c.active());
        let mut c = Ctl::default();
        c.call(1, None, Some("0123456789abcdef"), Tool::TabsList, "a", &ctx(&[], 0));
        let e = c.closed(1);
        assert!(e.contains(&Effect::CloseWindow) && !c.active(), "an unanswered approval is withdrawn: {e:?}");
    }

    #[test]
    fn ending_the_session_closes_the_window_and_asks_nothing_when_there_is_none() {
        let mut c = Ctl::default();
        let e = c.call(1, None, Some("0123456789abcdef"), Tool::EndSession, "e", &ctx(&[], 0));
        assert_eq!(e, vec![Effect::Reply("e", Outcome::Text(super::super::ENDED.into()))]);
        assert!(!c.active());
        let mut c = approved(Choice::Look);
        let e = c.call(1, None, None, Tool::EndSession, "e", &ctx(&[], 20));
        assert_eq!(replies(&e)[0], ("e", Outcome::Text(super::super::ENDED.into())));
        assert!(e.contains(&Effect::CloseWindow) && !c.active());
    }

    #[test]
    fn a_denied_agent_is_refused_until_it_reconnects_and_others_are_busy() {
        let mut c = Ctl::default();
        c.call(1, None, None, Tool::TabsList, "a", &ctx(&[], 0));
        assert_eq!(replies(&c.call(2, None, None, Tool::TabsList, "b", &ctx(&[], 1))), vec![("b", Outcome::Error(super::super::BUSY.into()))]);
        let e = ans(&mut c, Choice::Deny, &ctx(&[], 2));
        assert!(e.contains(&Effect::CloseWindow) && e.contains(&Effect::Sites(None)));
        assert_eq!(replies(&e)[0].1, Outcome::Error(super::super::DENIED.into()));
        assert_eq!(replies(&c.call(1, None, None, Tool::TabsList, "c", &ctx(&[], 3)))[0].1, Outcome::Error(super::super::DENIED.into()));
        c.closed(1);
        assert!(c.call(1, None, None, Tool::TabsList, "d", &ctx(&[], 4)).contains(&Effect::OpenWindow));
    }

    #[test]
    fn a_new_site_is_asked_before_anything_loads() {
        let mut c = approved(Choice::Act);
        let e = c.call(1, None, None, Tool::TabOpen { url: "https://example.com/".into() }, "a", &ctx(&[], 2000));
        assert!(runs(&e).is_empty() && replies(&e).is_empty());
        assert!(c.banner().unwrap().text.contains("example.com"));
        let e = ans(&mut c, Choice::Allow, &ctx(&[], 2100));
        assert!(e.contains(&Effect::Sites(Some(vec!["example.com".into()]))));
        let [(run, None, Op::Open(url))] = &runs(&e)[..] else { panic!("{e:?}") };
        assert_eq!(url.as_str(), "https://example.com/");
        let tabs = [page(7, "https://example.com/")];
        c.raw(*run, Raw::Opened(Some(7)), &ctx(&tabs, 2200));
        assert!(matches!(seen(&mut c, *run, PAGE, &ctx(&tabs, 2600)), Outcome::Text(t) if t.starts_with("Opened tab 1 at https://example.com/.\n")));
    }

    #[test]
    fn a_denied_site_fails_the_call() {
        let mut c = approved(Choice::Act);
        c.call(1, None, None, Tool::TabOpen { url: "https://evil.test/".into() }, "a", &ctx(&[], 2000));
        let e = ans(&mut c, Choice::Deny, &ctx(&[], 2100));
        assert!(matches!(&replies(&e)[0].1, Outcome::Error(t) if t.contains("evil.test")));
        assert!(c.active(), "denying a site keeps the session");
    }

    #[test]
    fn a_click_on_a_page_with_a_filled_secret_asks_and_then_runs_confirmed() {
        let mut c = approved(Choice::Act);
        let tabs = [page(3, "https://shop.test/pay")];
        c.call(1, None, None, Tool::TabsList, "l", &ctx(&tabs, 2000));
        let site_ask = c.call(1, None, None, Tool::Click { tab: 1, target: 5 }, "a", &ctx(&tabs, 4000));
        assert!(site_ask.contains(&Effect::Show(true)));
        let e = ans(&mut c, Choice::Allow, &ctx(&tabs, 4100));
        let [(run, Some(3), Op::Script(src))] = &runs(&e)[..] else { panic!("{e:?}") };
        assert!(src.contains("confirmed = false"));
        let e = c.raw(*run, Raw::Script("confirm".into()), &ctx(&tabs, 4200));
        assert!(replies(&e).is_empty() && e.contains(&Effect::Show(true)));
        assert!(c.banner().unwrap().text.contains("password or payment"));
        let e = ans(&mut c, Choice::Allow, &ctx(&tabs, 4300));
        let [(run, Some(3), Op::Script(src))] = &runs(&e)[..] else { panic!("{e:?}") };
        assert!(src.contains("confirmed = true"));
        c.raw(*run, Raw::Script("ok".into()), &ctx(&tabs, 4400));
        assert!(matches!(seen(&mut c, *run, PAGE, &ctx(&tabs, 4500)), Outcome::Text(t) if t.starts_with("Done.\n")));
    }

    #[test]
    fn a_point_needs_a_screenshot_and_asks_like_a_click() {
        let mut c = approved(Choice::Act);
        let tabs = [page(3, "https://board.test/")];
        c.call(1, None, None, Tool::TabsList, "l", &ctx(&tabs, 2000));
        c.call(1, None, None, Tool::Screenshot { tab: 1, small: false, changes: false }, "s", &ctx(&tabs, 3000));
        let e = ans(&mut c, Choice::Allow, &ctx(&tabs, 3100));
        let run = runs(&e)[0].0;
        c.raw(run, Raw::Script("0:d".into()), &ctx(&tabs, 3200));
        let png = "iVBORw0KGgoAAAANSUhEUgAABQAAAALQCAYAAAA=";
        c.raw(run, Raw::Png(Some(png.into())), &ctx(&tabs, 3300));
        let e = c.raw(run, Raw::Script("0:d".into()), &ctx(&tabs, 3400));
        assert_eq!(replies(&e)[0].1, Outcome::Image(png.into()));
        let e = c.call(1, None, None, Tool::Point { tab: 1, x: 100, y: 200, to: Some((300, 400)) }, "d", &ctx(&tabs, 4000));
        let [(run, Some(3), Op::Script(src))] = &runs(&e)[..] else { panic!("{e:?}") };
        assert!(src.contains("act = { kind: 'point', x: 100, y: 200, to: [300, 400], width: 1280, doc: \"d\" };"), "{src}");
        let e = c.raw(*run, Raw::Script("confirm".into()), &ctx(&tabs, 4100));
        assert!(replies(&e).is_empty() && c.banner().unwrap().text.contains("password or payment"));
        let e = ans(&mut c, Choice::Allow, &ctx(&tabs, 4200));
        let [(run, Some(3), Op::Script(src))] = &runs(&e)[..] else { panic!("{e:?}") };
        assert!(src.contains("confirmed = true"));
        c.raw(*run, Raw::Script("ok".into()), &ctx(&tabs, 4300));
        let e = c.call(1, None, None, Tool::Screenshot { tab: 1, small: false, changes: false }, "s2", &ctx(&tabs, 5000));
        let run = runs(&e)[0].0;
        c.raw(run, Raw::Script("0:d|800,600,0,0,5".into()), &ctx(&tabs, 5100));
        c.raw(run, Raw::Png(Some(png.into())), &ctx(&tabs, 5200));
        let e = c.raw(run, Raw::Script("0:d|800,600,0,0,6".into()), &ctx(&tabs, 5300));
        assert_eq!(replies(&e)[0].1, Outcome::Image(png.into()), "a box that scrolled during the capture still gives the screenshot");
        let e = c.call(1, None, None, Tool::Point { tab: 1, x: 5, y: 6, to: None }, "late", &ctx(&tabs, 6000));
        assert_eq!(replies(&e)[0].1, Outcome::Error(NO_SHOT.into()), "but no point may use it, nor the screenshot before it");

        let mut c = approved(Choice::Act);
        c.call(1, None, None, Tool::TabsList, "l", &ctx(&tabs, 2000));
        c.call(1, None, None, Tool::Point { tab: 1, x: 5, y: 6, to: None }, "c", &ctx(&tabs, 3000));
        let e = ans(&mut c, Choice::Allow, &ctx(&tabs, 3100));
        assert_eq!(replies(&e)[0].1, Outcome::Error(NO_SHOT.into()));
    }

    #[test]
    fn an_upload_names_the_file_and_site_and_runs_only_once_allowed() {
        let dir = super::super::tests::upload_dir();
        let file = dir.path().join("cv.pdf");
        std::fs::write(&file, b"%PDF").unwrap();
        let path = file.to_str().unwrap().to_owned();
        let upload = |n| Tool::UploadFile { tab: 1, target: 4, path: if n == 0 { path.clone() } else { format!("{path}.missing") } };
        let mut c = approved(Choice::Act);
        let tabs = [page(3, "https://jobs.test/apply")];
        c.call(1, None, None, Tool::TabsList, "l", &ctx(&tabs, 2000));
        c.call(1, None, None, upload(0), "a", &ctx(&tabs, 4000));
        ans(&mut c, Choice::Allow, &ctx(&tabs, 4100));
        let text = c.banner().unwrap().text;
        assert!(text.starts_with("Upload to jobs.test?") && text.contains("“cv.pdf” (4 bytes)"), "{text}");
        let e = ans(&mut c, Choice::Deny, &ctx(&tabs, 4200));
        assert_eq!(replies(&e)[0].1, Outcome::Error(super::super::DENIED.into()));
        assert!(runs(&e).is_empty());

        c.call(1, None, None, upload(0), "b", &ctx(&tabs, 6000));
        let e = ans(&mut c, Choice::Allow, &ctx(&tabs, 6100));
        let [(run, Some(3), Op::Script(src))] = &runs(&e)[..] else { panic!("{e:?}") };
        assert!(src.contains("kind: 'upload', name: \"cv.pdf\", mime: \"application/pdf\", data: \"JVBERg==\"") && src.contains("confirmed = false"));
        assert!(
            src.starts_with("if (!(location.origin === \"https://jobs.test\" && location.href === \"https://jobs.test/apply\")) return '';"),
            "only on the allowed page: {src}"
        );
        let e = c.raw(*run, Raw::Script("confirm".into()), &ctx(&tabs, 6200));
        assert!(c.banner().unwrap().text.contains("password or payment"), "a submit the upload set off still asks: {e:?}");
        let e = ans(&mut c, Choice::Allow, &ctx(&tabs, 6300));
        let [(run, Some(3), Op::Script(src))] = &runs(&e)[..] else { panic!("{e:?}") };
        assert!(src.contains("kind: 'upload'") && src.contains("confirmed = true"));
        c.raw(*run, Raw::Script("ok".into()), &ctx(&tabs, 6400));

        c.call(1, None, None, upload(0), "c", &ctx(&tabs, 9000));
        std::fs::write(&file, b"%PDF-swapped").unwrap();
        let e = ans(&mut c, Choice::Allow, &ctx(&tabs, 9100));
        assert!(runs(&e).is_empty() && matches!(&replies(&e)[0].1, Outcome::Error(t) if t.contains("changed")), "{e:?}");

        c.call(1, None, None, upload(0), "e", &ctx(&tabs, 10_000));
        let e = ans(&mut c, Choice::Allow, &ctx(&tabs, 10_100));
        let run = runs(&e)[0].0;
        c.raw(run, Raw::Script("confirm".into()), &ctx(&tabs, 10_200));
        let moved = [page(3, "https://jobs.test/next")];
        ans(&mut c, Choice::Allow, &ctx(&moved, 10_300));
        assert!(c.banner().unwrap().text.starts_with("Upload to jobs.test?"), "a moved page asks for the upload again");
        let e = ans(&mut c, Choice::Allow, &ctx(&moved, 10_400));
        let [(run, Some(3), Op::Script(src))] = &runs(&e)[..] else { panic!("{e:?}") };
        assert!(src.contains("confirmed = false"), "an Allow Once on the earlier page does not carry over");
        c.raw(*run, Raw::Script("ok".into()), &ctx(&moved, 10_500));

        c.call(1, None, None, upload(0), "h", &ctx(&tabs, 10_600));
        let e = ans(&mut c, Choice::Allow, &ctx(&tabs, 10_650));
        let e = c.raw(runs(&e)[0].0, Raw::Script(String::new()), &ctx(&[page(3, "https://jobs.test/next")], 10_700));
        assert_eq!(replies(&e)[0].1, Outcome::Error(super::super::LOCKED.into()), "a page changed under the script fails the call");

        c.call(1, None, None, Tool::Navigate { tab: 1, url: "https://evil.test/".into() }, "g", &ctx(&tabs, 10_800));
        let e = ans(&mut c, Choice::Allow, &ctx(&tabs, 10_900));
        c.raw(runs(&e)[0].0, Raw::Done, &ctx(&tabs, 10_950));
        c.call(1, None, None, upload(0), "f", &ctx(&tabs, 11_000));
        let e = ans(&mut c, Choice::Allow, &ctx(&tabs, 11_100));
        let run = runs(&e)[0].0;
        let elsewhere = [page(3, "https://evil.test/")];
        c.raw(run, Raw::Script("confirm".into()), &ctx(&elsewhere, 11_200));
        let e = ans(&mut c, Choice::Allow, &ctx(&elsewhere, 11_300));
        assert!(runs(&e).is_empty(), "a file allowed for jobs.test is not put into evil.test: {e:?}");
        assert!(c.banner().unwrap().text.starts_with("Upload to evil.test?"), "{:?}", c.banner());
        ans(&mut c, Choice::Deny, &ctx(&elsewhere, 11_400));

        let e = c.call(1, None, None, upload(1), "d", &ctx(&tabs, 12_000));
        assert!(matches!(&replies(&e)[0].1, Outcome::Error(t) if t.contains("no such file")), "refused before the user is asked");
    }

    #[test]
    fn look_only_refuses_actions_and_snapshots_are_marked_untrusted() {
        let mut c = approved(Choice::Look);
        let tabs = [page(3, "https://a.test/")];
        c.call(1, None, None, Tool::TabsList, "l", &ctx(&tabs, 2000));
        let e = c.call(1, None, None, Tool::Click { tab: 1, target: 1 }, "a", &ctx(&tabs, 4000));
        assert!(matches!(&replies(&e)[0].1, Outcome::Error(t) if t.contains("look only")));
        c.call(1, None, None, Tool::Snapshot { tab: 1, changes: false, remember: true }, "s", &ctx(&tabs, 6000));
        let e = ans(&mut c, Choice::Allow, &ctx(&tabs, 6100));
        let run = runs(&e)[0].0;
        let e = c.raw(run, Raw::Script("Address: x".into()), &ctx(&tabs, 6200));
        assert!(matches!(&replies(&e)[0].1, Outcome::Text(t) if t.starts_with(super::super::UNTRUSTED)));
        assert_eq!(c.log()[0].tool, "snapshot");
    }

    #[test]
    fn a_held_navigation_loads_once_allowed() {
        let mut c = approved(Choice::Act);
        let e = c.held_navigation(3, Url::parse("https://other.test/x").unwrap(), &ctx(&[], 2000));
        assert_eq!(e, vec![Effect::Show(true)]);
        assert!(c.banner().unwrap().text.starts_with("A page the agent uses tried"), "never worded as the agent's own request");
        let e = ans(&mut c, Choice::Allow, &ctx(&[], 2100));
        assert!(runs(&e).iter().any(|(_, tab, op)| *tab == Some(3) && matches!(op, Op::Follow(u) if u.as_str() == "https://other.test/x")));
    }

    fn sites(effects: &[Effect<u8, &'static str>]) -> Option<Vec<String>> {
        effects.iter().find_map(|e| if let Effect::Sites(Some(s)) = e { Some(s.clone()) } else { None })
    }

    #[test]
    fn allow_all_takes_a_second_confirmation_and_back_returns_to_the_question() {
        let mut c = approved(Choice::Act);
        c.call(1, None, None, Tool::TabOpen { url: "https://a.test/".into() }, "a", &ctx(&[], 2000));
        let site_prompt = c.banner().unwrap().prompt;
        assert!(c.banner().unwrap().buttons.iter().any(|b| b.1 == Choice::AllowAll));
        let mut fresh = Ctl::default();
        fresh.call(1, None, None, Tool::TabsList, "c", &ctx(&[], 0));
        let connect = fresh.banner().unwrap().prompt;
        assert!(fresh.answer(Choice::AllowAll, connect, &ctx(&[], 1)).is_empty() && fresh.banner().unwrap().asking, "never an answer to the connection");
        let e = ans(&mut c, Choice::AllowAll, &ctx(&[], 2100));
        assert_eq!(e, vec![Effect::Show(true)], "the first press only asks again");
        let confirm = c.banner().unwrap();
        assert!(confirm.asking && confirm.prompt != site_prompt && confirm.text.contains("password or payment field and upload"));
        assert_eq!(crate::text::bounded_title(&confirm.text), confirm.text, "the bar shows all of it");
        assert!(confirm.text.contains("“claude-code”"));
        assert!(Choice::AllowAll.waits() && !Choice::Back.waits() && !Choice::AskAgain.waits());
        assert!(c.answer(Choice::Allow, site_prompt, &ctx(&[], 2150)).is_empty(), "the question under the confirmation takes no answer");
        ans(&mut c, Choice::Back, &ctx(&[], 2200));
        assert_eq!(c.banner().unwrap().prompt, site_prompt);
        assert!(c.banner().unwrap().text.contains("wants to use a.test"));
        let e = ans(&mut c, Choice::Allow, &ctx(&[], 2300));
        assert!(runs(&e).iter().any(|(_, _, op)| matches!(op, Op::Open(_))));
    }

    #[test]
    fn allow_all_in_the_users_tabs_lists_and_reaches_their_sites() {
        let mut c = Ctl::default();
        let theirs = [page(3, "https://mail.test/inbox"), page(4, "https://shop.test/")];
        c.call(1, None, None, Tool::TabsList, "a", &yours(&[], &theirs, 0));
        ans(&mut c, Choice::Tabs, &yours(&[], &theirs, 1));
        c.call(1, None, None, Tool::Reload { tab: 2 }, "r", &yours(&[], &theirs, 2000));
        ans(&mut c, Choice::AllowAll, &yours(&[], &theirs, 2100));
        assert!(c.banner().unwrap().text.contains("No questions"));
        let e = ans(&mut c, Choice::AllowAll, &yours(&[], &theirs, 2200));
        assert_eq!(sites(&e), Some(vec!["=shop.test".to_owned()]));
        let e = c.call(1, None, None, Tool::TabClose { tab: 1 }, "c", &yours(&[], &theirs, 3000));
        assert!(runs(&e).iter().any(|(_, tab, op)| *tab == Some(3) && *op == Op::Close), "no question for the user's other site: {e:?}");
        let e = c.call(1, None, None, Tool::TabsList, "l", &yours(&[], &theirs, 4000));
        let Outcome::Text(text) = &replies(&e)[0].1 else { panic!("{e:?}") };
        assert!(text.contains("https://mail.test/inbox") && !text.contains("may not use yet"), "{text}");
    }

    #[test]
    fn allow_all_still_hides_denied_tabs_and_tabs_at_lockdown() {
        let mut c = Ctl::default();
        let theirs = [page(3, "https://mail.test/inbox?token=x"), page(4, "https://shop.test/"), page(5, "https://locked.test/acct")];
        c.call(1, None, None, Tool::TabsList, "a", &yours(&[], &theirs, 0));
        ans(&mut c, Choice::Tabs, &yours(&[], &theirs, 1));
        c.call(1, None, None, Tool::Reload { tab: 1 }, "r", &yours(&[], &theirs, 2000));
        ans(&mut c, Choice::Deny, &yours(&[], &theirs, 2100));
        c.call(1, None, None, Tool::Reload { tab: 2 }, "s", &yours(&[], &theirs, 3000));
        ans(&mut c, Choice::AllowAll, &yours(&[], &theirs, 3100));
        ans(&mut c, Choice::AllowAll, &yours(&[], &theirs, 3200));
        let e = c.call(1, None, None, Tool::TabsList, "l", &yours(&[], &theirs, 4000));
        let Outcome::Text(text) = &replies(&e)[0].1 else { panic!("{e:?}") };
        assert!(!text.contains("token") && !text.contains("acct") && text.contains("https://shop.test/"), "{text}");
        assert_eq!(text.matches("may not use yet").count(), 2, "{text}");
        let e = c.call(1, None, None, Tool::Snapshot { tab: 3, changes: false, remember: true }, "k", &yours(&[], &theirs, 5000));
        assert!(runs(&e).is_empty() && c.banner().unwrap().text.contains("locked.test"), "a tab at Lockdown still asks: {e:?}");
    }

    #[test]
    fn allow_all_never_lets_an_address_at_lockdown_through() {
        let mut c = approved(Choice::Act);
        c.call(1, None, None, Tool::TabOpen { url: "https://first.test/".into() }, "a", &ctx(&[], 2000));
        ans(&mut c, Choice::AllowAll, &ctx(&[], 2100));
        let e = ans(&mut c, Choice::AllowAll, &ctx(&[], 2200));
        c.raw(runs(&e)[0].0, Raw::Opened(Some(3)), &ctx(&[page(3, "https://first.test/")], 2300));
        let tabs = [page(3, "https://first.test/")];
        let e = c.call(1, None, None, Tool::Navigate { tab: 1, url: "https://www.locked.test/".into() }, "n", &ctx(&tabs, 3000));
        assert!(runs(&e).iter().any(|(_, _, op)| matches!(op, Op::Load(_))), "an unlocked site passes: {e:?}");
        assert_eq!(sites(&e), Some(vec!["=first.test".to_owned(), "=www.locked.test".to_owned()]), "the gate holds a page's load to the host at Lockdown");
        c.raw(runs(&e)[0].0, Raw::Done, &ctx(&tabs, 3100));
        let e = c.call(1, None, None, Tool::Navigate { tab: 1, url: "https://locked.test/".into() }, "l", &ctx(&tabs, 4000));
        assert!(
            runs(&e).is_empty() && c.banner().unwrap().text.contains("wants to use locked.test"),
            "a site Allow All let through still asks at Lockdown: {e:?}"
        );
        let e = ans(&mut c, Choice::Deny, &ctx(&tabs, 4100));
        assert_eq!(sites(&e), Some(vec!["=first.test".to_owned()]), "a denial closes the gate for the hosts Allow All passed too");
        let mut d = approved(Choice::Act);
        d.call(1, None, None, Tool::TabsList, "x", &ctx(&[], 1000));
        d.answer(Choice::AllowAll, 0, &ctx(&[], 1100));
        d.answer(Choice::AllowAll, d.banner().unwrap().prompt, &ctx(&[], 1200));
        assert_eq!(
            d.held_navigation(3, Url::parse("https://locked.test/x").unwrap(), &ctx(&[], 1300)),
            vec![Effect::Show(true)],
            "a page-started load there asks"
        );
    }

    #[test]
    fn allow_all_on_a_question_about_an_address_at_lockdown_still_asks() {
        let mut c = approved(Choice::Act);
        c.call(1, None, None, Tool::TabOpen { url: "https://locked.test/".into() }, "a", &ctx(&[], 2000));
        ans(&mut c, Choice::AllowAll, &ctx(&[], 2100));
        let e = ans(&mut c, Choice::AllowAll, &ctx(&[], 2200));
        assert!(runs(&e).is_empty() && c.banner().unwrap().text.contains("wants to use locked.test"), "{e:?}");
        assert!(c.banner().unwrap().buttons.iter().any(|b| b.1 == Choice::AskAgain), "the question offers Ask Again under Allow All");
    }

    #[test]
    fn ask_again_works_while_the_agent_asks_the_user() {
        let mut c = approved(Choice::Act);
        c.call(1, None, None, Tool::TabsList, "l", &ctx(&[], 1000));
        c.answer(Choice::AllowAll, 0, &ctx(&[], 1100));
        c.answer(Choice::AllowAll, c.banner().unwrap().prompt, &ctx(&[], 1200));
        c.call(1, None, None, Tool::AskUser { message: "Sign in".into() }, "u", &ctx(&[], 2000));
        let banner = c.banner().unwrap();
        assert!(banner.buttons.iter().any(|b| b.1 == Choice::AskAgain) && banner.text.starts_with("Allow All is on."), "{banner:?}");
        c.answer(Choice::AskAgain, banner.prompt, &ctx(&[], 2100));
        assert!(c.banner().unwrap().text.contains("The agent asks"), "the question stays");
        assert!(!c.banner().unwrap().buttons.iter().any(|b| b.1 == Choice::AskAgain), "Allow All ended");
    }

    #[test]
    fn allow_all_keeps_a_denial_final() {
        let mut c = approved(Choice::Act);
        c.call(1, None, None, Tool::TabOpen { url: "https://evil.test/".into() }, "a", &ctx(&[], 2000));
        ans(&mut c, Choice::Deny, &ctx(&[], 2100));
        c.call(1, None, None, Tool::TabOpen { url: "https://a.test/".into() }, "b", &ctx(&[], 2200));
        ans(&mut c, Choice::AllowAll, &ctx(&[], 2300));
        ans(&mut c, Choice::AllowAll, &ctx(&[], 2400));
        let e = c.call(1, None, None, Tool::TabOpen { url: "https://evil.test/".into() }, "c", &ctx(&[], 3000));
        assert!(matches!(&replies(&e)[..], [(_, Outcome::Error(t))] if t.contains("evil.test")), "{e:?}");
        assert!(c.held_navigation(3, Url::parse("https://evil.test/x").unwrap(), &ctx(&[], 3100)).is_empty());
        ans(&mut c, Choice::AskAgain, &ctx(&[], 3200));
        let e = c.call(1, None, None, Tool::TabOpen { url: "https://evil.test/".into() }, "d", &ctx(&[], 4000));
        assert!(matches!(&replies(&e)[..], [(_, Outcome::Error(_))]), "still denied after Ask Again");
    }

    #[test]
    fn allow_all_lets_every_site_through_without_asking_until_ask_again() {
        let mut c = approved(Choice::Act);
        c.call(1, None, None, Tool::TabOpen { url: "https://a.test/".into() }, "a", &ctx(&[], 2000));
        ans(&mut c, Choice::AllowAll, &ctx(&[], 2100));
        let e = ans(&mut c, Choice::AllowAll, &ctx(&[], 2200));
        assert_eq!(sites(&e), Some(vec!["=a.test".to_owned()]), "the site asked about is checked again, not approved");
        let [(run, None, Op::Open(_))] = &runs(&e)[..] else { panic!("{e:?}") };
        c.raw(*run, Raw::Opened(Some(3)), &ctx(&[page(3, "https://a.test/")], 2300));
        assert!(c.banner().unwrap().text.contains("every site without asking you"));

        let tabs = [page(3, "https://a.test/")];
        let e = c.call(1, None, None, Tool::Navigate { tab: 1, url: "https://b.test/".into() }, "n", &ctx(&tabs, 3000));
        assert_eq!(sites(&e), Some(vec!["=a.test".to_owned(), "=b.test".to_owned()]), "Allow All opens the gate for the host only");
        let gate = e.iter().position(|x| matches!(x, Effect::Sites(_))).unwrap();
        let load = e.iter().position(|x| matches!(x, Effect::Run { op: Op::Load(_), .. })).unwrap();
        assert!(gate < load, "the gate opens before the load");
        c.raw(runs(&e)[0].0, Raw::Done, &ctx(&tabs, 3100));

        let e = c.held_navigation(3, Url::parse("https://c.test/x").unwrap(), &ctx(&[], 3200));
        assert_eq!(sites(&e), Some(vec!["=a.test".to_owned(), "=b.test".to_owned(), "=c.test".to_owned()]));
        assert!(runs(&e).iter().any(|(_, tab, op)| *tab == Some(3) && matches!(op, Op::Follow(_))));

        let tabs = [page(3, "https://shop.test/pay")];
        let e = c.call(1, None, None, Tool::Click { tab: 1, target: 5 }, "k", &ctx(&tabs, 4000));
        let [(run, Some(3), Op::Script(src))] = &runs(&e)[..] else { panic!("{e:?}") };
        assert!(src.contains("trusted = true"), "nothing asks under Allow All");
        c.raw(*run, Raw::Script("ok".into()), &ctx(&tabs, 4100));

        let e = ans(&mut c, Choice::AskAgain, &ctx(&tabs, 5000));
        assert_eq!(sites(&e), Some(Vec::new()), "every site only Allow All let through is asked again");
        let e = c.call(1, None, None, Tool::Click { tab: 1, target: 5 }, "k2", &ctx(&tabs, 6000));
        assert!(runs(&e).is_empty() && c.banner().unwrap().text.contains("wants to use shop.test"));
    }

    #[test]
    fn allow_all_skips_the_upload_question_but_not_the_file_checks() {
        let mut c = approved(Choice::Act);
        let tabs = [page(3, "https://up.test/")];
        c.call(1, None, None, Tool::TabsList, "l", &ctx(&tabs, 2000));
        c.call(1, None, None, Tool::Click { tab: 1, target: 1 }, "k", &ctx(&tabs, 2100));
        ans(&mut c, Choice::AllowAll, &ctx(&tabs, 2200));
        let e = ans(&mut c, Choice::AllowAll, &ctx(&tabs, 2300));
        c.raw(runs(&e)[0].0, Raw::Script("ok".into()), &ctx(&tabs, 2400));
        let e = c.call(1, None, None, Tool::UploadFile { tab: 1, target: 4, path: "relative.txt".into() }, "u", &ctx(&tabs, 3000));
        assert!(matches!(&replies(&e)[0].1, Outcome::Error(t) if t.contains("absolute")));
        let dir = super::super::tests::upload_dir();
        let file = dir.path().join("cv.txt");
        std::fs::write(&file, b"hi").unwrap();
        let e = c.call(1, None, None, Tool::UploadFile { tab: 1, target: 4, path: file.to_str().unwrap().into() }, "u2", &ctx(&tabs, 4000));
        let [(_, Some(3), Op::Script(src))] = &runs(&e)[..] else { panic!("{e:?}") };
        assert!(src.contains("kind: 'upload'") && src.contains("trusted = true"));
        assert!(c.banner().is_some_and(|b| !b.asking), "no upload question");
    }

    #[test]
    fn a_held_navigation_to_another_scheme_is_dropped() {
        let mut c = approved(Choice::Act);
        assert!(c.held_navigation(3, Url::parse("zoommtg://zoom.us/join").unwrap(), &ctx(&[], 2000)).is_empty());
        assert!(c.held_navigation(3, Url::parse("file://host/etc/passwd").unwrap(), &ctx(&[], 2000)).is_empty());
    }

    #[test]
    fn a_wait_ends_once_its_tab_leaves_the_allowed_site() {
        let mut c = approved(Choice::Look);
        let allowed = [page(3, "https://a.test/")];
        c.call(1, None, None, Tool::TabsList, "l", &ctx(&allowed, 2000));
        c.call(1, None, None, Tool::WaitFor { tab: 1, text: Some("secret".into()), ms: 5000, changes: false }, "w", &ctx(&allowed, 4000));
        let e = ans(&mut c, Choice::Allow, &ctx(&allowed, 4100));
        let run = runs(&e)[0].0;
        let moved = [page(3, "https://other.test/")];
        let e = c.raw(run, Raw::Script(String::new()), &ctx(&moved, 4200));
        assert!(matches!(&replies(&e)[0].1, Outcome::Error(t) if t.contains("moved")), "the probe out while the tab moved answers so");

        let mut c = approved(Choice::Look);
        c.call(1, None, None, Tool::TabsList, "l", &ctx(&allowed, 2000));
        c.call(1, None, None, Tool::WaitFor { tab: 1, text: Some("secret".into()), ms: 5000, changes: false }, "w", &ctx(&allowed, 4000));
        let e = ans(&mut c, Choice::Allow, &ctx(&allowed, 4100));
        assert!(c.raw(runs(&e)[0].0, Raw::Script(String::new()), &ctx(&allowed, 4150)).is_empty());
        assert!(c.tick(&ctx(&moved, 4200)).is_empty(), "between probes, no probe of the new site and no answer yet");
        let e = c.tick(&ctx(&moved, 9200));
        assert_eq!(replies(&e), vec![("w", Outcome::Text(TIMED_OUT.into()))], "the wait ends at its deadline");
    }

    #[test]
    fn pause_holds_the_next_call_until_resumed() {
        let mut c = approved(Choice::Act);
        ans(&mut c, Choice::Pause, &ctx(&[], 20));
        assert!(c.call(1, None, None, Tool::TabsList, "a", &ctx(&[], 30)).is_empty());
        let e = ans(&mut c, Choice::Pause, &ctx(&[], 40));
        assert_eq!(replies(&e).len(), 1);
    }

    #[test]
    fn questions_time_out_and_an_unanswered_connect_closes_the_window() {
        let mut c = Ctl::default();
        c.call(1, None, None, Tool::TabsList, "a", &ctx(&[], 0));
        assert!(c.tick(&ctx(&[], PROMPT_TIMEOUT_MS - 1)).is_empty());
        let e = c.tick(&ctx(&[], PROMPT_TIMEOUT_MS));
        assert_eq!(replies(&e)[0].1, Outcome::Error(NO_ANSWER.into()));
        assert!(e.contains(&Effect::CloseWindow) && !c.active());
    }

    #[test]
    fn a_wait_polls_until_ready_or_its_deadline() {
        let mut c = approved(Choice::Look);
        let tabs = [page(3, "https://a.test/")];
        c.call(1, None, None, Tool::TabsList, "l", &ctx(&tabs, 2000));
        let e = c.call(1, None, None, Tool::WaitFor { tab: 1, text: None, ms: 1000, changes: false }, "w", &ctx(&tabs, 4000));
        let run = runs(&e)[0].0;
        assert!(runs(&c.tick(&ctx(&tabs, 4050))).is_empty(), "no second check while the first is unanswered");
        assert!(c.raw(run, Raw::Script(String::new()), &ctx(&tabs, 4100)).is_empty());
        assert_eq!(runs(&c.tick(&ctx(&tabs, 4200)))[0].0, run);
        assert!(runs(&c.tick(&ctx(&tabs, 4300))).is_empty());
        let e = c.raw(run, Raw::Script(String::new()), &ctx(&tabs, 5001));
        assert!(matches!(&replies(&e)[0].1, Outcome::Text(t) if t.contains("timed out")));

        let e = c.call(1, None, None, Tool::WaitFor { tab: 1, text: None, ms: 1000, changes: false }, "x", &ctx(&tabs, 6000));
        let run = runs(&e)[0].0;
        let e = c.raw(run, Raw::Script("1".into()), &ctx(&tabs, 7001));
        assert_eq!(replies(&e)[0].1, Outcome::Text(TIMED_OUT.into()), "a reply after the deadline is late");

        c.call(1, None, None, Tool::WaitFor { tab: 1, text: None, ms: 1000, changes: false }, "y", &ctx(&tabs, 8000));
        let e = c.tick(&ctx(&tabs, 9000));
        assert_eq!(replies(&e)[0], ("y", Outcome::Text(TIMED_OUT.into())), "the wait ends at its deadline");
    }

    #[test]
    fn stop_refuses_whatever_waits_and_ends_the_session() {
        let mut c = approved(Choice::Act);
        c.call(1, None, None, Tool::AskUser { message: "Sign in".into() }, "u", &ctx(&[], 2000));
        assert!(c.banner().unwrap().text.contains("Sign in"));
        let e = ans(&mut c, Choice::Stop, &ctx(&[], 2100));
        assert_eq!(replies(&e), vec![("u", Outcome::Error(super::super::STOPPED.into()))]);
        assert!(e.contains(&Effect::CloseWindow) && !c.active() && c.banner().is_none());
    }

    #[test]
    fn an_idle_session_closes_its_window_and_may_ask_again() {
        let mut c = approved(Choice::Act);
        let e = c.tick(&ctx(&[], super::super::IDLE_MS + 10));
        assert!(e.contains(&Effect::CloseWindow) && !c.active(), "closing the window wipes the profile");
        assert!(c.call(1, None, None, Tool::TabsList, "b", &ctx(&[], super::super::IDLE_MS + 20)).contains(&Effect::OpenWindow));
    }

    #[test]
    fn a_screenshot_is_refused_while_a_secret_field_holds_a_value() {
        let mut c = approved(Choice::Look);
        let tabs = [page(3, "https://a.test/")];
        c.call(1, None, None, Tool::TabsList, "l", &ctx(&tabs, 2000));
        c.call(1, None, None, Tool::Screenshot { tab: 1, small: false, changes: false }, "s", &ctx(&tabs, 4000));
        let e = ans(&mut c, Choice::Allow, &ctx(&tabs, 4100));
        let [(run, Some(3), Op::Script(_))] = &runs(&e)[..] else { panic!("{e:?}") };
        let e = c.raw(*run, Raw::Script("1:d".into()), &ctx(&tabs, 4200));
        assert!(matches!(&replies(&e)[0].1, Outcome::Error(t) if t.contains("no screenshot")));
        c.call(1, None, None, Tool::Screenshot { tab: 1, small: false, changes: false }, "t", &ctx(&tabs, 6000));
        let e = c.raw(*run + 1, Raw::Script("0:d".into()), &ctx(&tabs, 6100));
        assert_eq!(runs(&e), vec![(*run + 1, Some(3), Op::Screenshot(1280))]);
        let e = c.raw(*run + 1, Raw::Png(Some("iVBOR".into())), &ctx(&tabs, 6200));
        let [(_, Some(3), Op::Script(check))] = &runs(&e)[..] else { panic!("the capture is checked again: {e:?}") };
        assert!(check.starts_with("if (!(location.origin === \"https://a.test\"))"), "{check}");
        let e = c.raw(*run + 1, Raw::Script("0:d".into()), &ctx(&tabs, 6300));
        assert_eq!(replies(&e)[0].1, Outcome::Image("iVBOR".into()));
        c.call(1, None, None, Tool::Screenshot { tab: 1, small: false, changes: false }, "u", &ctx(&tabs, 8000));
        let e = c.raw(*run + 2, Raw::Script("0:d".into()), &ctx(&tabs, 8100));
        let e2 = c.raw(*run + 2, Raw::Png(Some("iVBOR".into())), &ctx(&tabs, 8200));
        assert!(runs(&e).len() == 1 && runs(&e2).len() == 1);
        let e = c.raw(*run + 2, Raw::Script("1:d".into()), &ctx(&tabs, 8300));
        assert!(matches!(&replies(&e)[0].1, Outcome::Error(t) if t.contains("no screenshot")), "a field filled during the capture withholds it");
        c.call(1, None, None, Tool::Screenshot { tab: 1, small: false, changes: false }, "w", &ctx(&tabs, 9000));
        c.raw(*run + 3, Raw::Script("0:d".into()), &ctx(&tabs, 9100));
        c.raw(*run + 3, Raw::Png(Some("iVBOR".into())), &ctx(&tabs, 9200));
        let e = c.raw(*run + 3, Raw::Script("0:other".into()), &ctx(&tabs, 9300));
        assert!(matches!(&replies(&e)[0].1, Outcome::Error(t) if t.contains("page changed")), "a new document after the capture withholds it");
        c.call(1, None, None, Tool::Screenshot { tab: 1, small: false, changes: false }, "v", &ctx(&tabs, 10_000));
        let e = c.raw(*run + 4, Raw::Script(String::new()), &ctx(&tabs, 10_100));
        assert_eq!(replies(&e)[0].1, Outcome::Error(LOCKED.into()), "no answer, as under Lockdown, takes no screenshot");
    }

    #[test]
    fn an_answer_to_a_question_no_longer_asked_is_ignored() {
        let mut c = approved(Choice::Act);
        c.call(1, None, None, Tool::TabOpen { url: "https://a.test/".into() }, "a", &ctx(&[], 2000));
        let stale = c.banner().unwrap().prompt;
        c.tick(&ctx(&[], 2000 + PROMPT_TIMEOUT_MS));
        c.call(1, None, None, Tool::TabOpen { url: "https://b.test/".into() }, "b", &ctx(&[], 2000 + PROMPT_TIMEOUT_MS + 10));
        assert!(c.answer(Choice::Allow, stale, &ctx(&[], 2000 + PROMPT_TIMEOUT_MS + 20)).is_empty(), "the old Allow grants nothing");
        assert!(c.banner().unwrap().text.contains("b.test"));
    }

    #[test]
    fn allow_once_holds_only_for_the_page_it_was_asked_on() {
        let mut c = approved(Choice::Act);
        let shop = [page(3, "https://shop.test/pay")];
        c.call(1, None, None, Tool::TabsList, "l", &ctx(&shop, 2000));
        c.call(1, None, None, Tool::Click { tab: 1, target: 5 }, "a", &ctx(&shop, 4000));
        let e = ans(&mut c, Choice::Allow, &ctx(&shop, 4100));
        let run = runs(&e)[0].0;
        c.raw(run, Raw::Script("confirm".into()), &ctx(&shop, 4200));
        let moved = [page(3, "https://shop.test/other")];
        let e = ans(&mut c, Choice::Allow, &ctx(&moved, 4300));
        let [(_, Some(3), Op::Script(src))] = &runs(&e)[..] else { panic!("{e:?}") };
        assert!(src.contains("confirmed = false"), "another page gets a fresh check");
    }

    #[test]
    fn a_submit_allowed_after_typing_submits_without_typing_again() {
        let mut c = approved(Choice::Act);
        let tabs = [page(3, "https://shop.test/pay")];
        c.call(1, None, None, Tool::TabsList, "l", &ctx(&tabs, 2000));
        c.call(1, None, None, Tool::Type { tab: 1, target: 4, text: "4111".into(), submit: true }, "t", &ctx(&tabs, 4000));
        let e = ans(&mut c, Choice::Allow, &ctx(&tabs, 4100));
        let run = runs(&e)[0].0;
        c.raw(run, Raw::Script("confirm:typed".into()), &ctx(&tabs, 4200));
        let e = ans(&mut c, Choice::Allow, &ctx(&tabs, 4300));
        let [(_, Some(3), Op::Script(src))] = &runs(&e)[..] else { panic!("{e:?}") };
        assert!(src.contains("kind: 'submit'") && src.contains("confirmed = true") && !src.contains("4111"), "{src}");
    }

    #[test]
    fn read_text_reads_only_the_page_that_was_checked() {
        let mut c = approved(Choice::Look);
        let tabs = [page(3, "https://a.test/doc")];
        c.call(1, None, None, Tool::TabsList, "l", &ctx(&tabs, 2000));
        c.call(1, None, None, Tool::ReadText { tab: 1 }, "r", &ctx(&tabs, 4000));
        let e = ans(&mut c, Choice::Allow, &ctx(&tabs, 4100));
        let [(_, Some(3), Op::Text(url))] = &runs(&e)[..] else { panic!("{e:?}") };
        assert_eq!(url.as_str(), "https://a.test/doc");
    }

    #[test]
    fn a_script_for_a_page_without_an_origin_runs_only_in_such_a_page() {
        let mut c = approved(Choice::Look);
        let tabs = [page(3, "about:blank")];
        c.call(1, None, None, Tool::TabsList, "l", &ctx(&tabs, 2000));
        let e = c.call(1, None, None, Tool::Snapshot { tab: 1, changes: false, remember: true }, "s", &ctx(&tabs, 4000));
        let [(_, Some(3), Op::Script(src))] = &runs(&e)[..] else { panic!("{e:?}") };
        assert!(src.starts_with("if (!(location.origin === \"null\" && location.href === \"about:blank\"))"), "{src}");
    }

    #[test]
    fn history_steps_report_done_only_once_the_shell_ran_them() {
        let mut c = approved(Choice::Act);
        let tabs = [page(3, "about:blank")];
        c.call(1, None, None, Tool::TabsList, "l", &ctx(&tabs, 2000));
        let e = c.call(1, None, None, Tool::Back { tab: 1 }, "b", &ctx(&tabs, 4000));
        let [(run, Some(3), Op::Back)] = &runs(&e)[..] else { panic!("{e:?}") };
        assert!(replies(&e).is_empty());
        let e = c.raw(*run, Raw::Unavailable, &ctx(&tabs, 4100));
        assert_eq!(replies(&e)[0].1, Outcome::Error(LOCKED.into()));
        let e = c.call(1, None, None, Tool::Reload { tab: 1 }, "r", &ctx(&tabs, 6000));
        let e = c.raw(runs(&e)[0].0, Raw::Done, &ctx(&tabs, 6100));
        assert!(runs(&e).is_empty(), "without a known document the old page cannot be told from the new: {e:?}");
        assert!(matches!(&replies(&e)[0].1, Outcome::Text(t) if t.starts_with("Reloading;")));
    }

    /// A session with `shop.test` in tab 1 and its page's secret kept as `[secret 1]`.
    fn with_secret(scope: Choice, tabs: &[Page<u8>]) -> Ctl {
        let mut c = approved(scope);
        c.call(1, None, None, Tool::TabsList, "l", &ctx(tabs, 1000));
        c.call(1, None, None, Tool::ReadText { tab: 1 }, "r", &ctx(tabs, 1100));
        let e = ans(&mut c, Choice::Allow, &ctx(tabs, 1200));
        let e = c.raw(runs(&e)[0].0, Raw::Text(format!("API key: {KEY} Copy")), &ctx(tabs, 1300));
        let Outcome::Text(text) = &replies(&e)[0].1 else { panic!("{e:?}") };
        assert!(text.contains("API key: [secret 1] Copy") && !text.contains(KEY));
        c
    }

    #[test]
    fn a_submit_an_approved_paste_causes_asks_on_its_own() {
        let tabs = [page(3, "https://shop.test/")];
        let mut c = with_secret(Choice::Act, &tabs);
        c.call(1, None, None, Tool::Paste { tab: 1, target: 5, secret: 1 }, "p", &ctx(&tabs, 3000));
        let e = ans(&mut c, Choice::Allow, &ctx(&tabs, 3100));
        let run = runs(&e)[0].0;
        let e = c.raw(run, Raw::Script("confirm".into()), &ctx(&tabs, 3200));
        assert!(replies(&e).is_empty(), "the paste is not answered as failed");
        assert!(c.banner().unwrap().text.contains("password or payment field"), "the submit gets its own question");
        let e = ans(&mut c, Choice::Allow, &ctx(&tabs, 3300));
        let [(_, _, Op::Script(src))] = &runs(&e)[..] else { panic!("{e:?}") };
        assert!(src.contains("confirmed = true") && src.contains("kind: 'paste'"));
    }

    #[test]
    fn a_tab_entry_hides_a_secret_its_address_shows_in_its_title_too() {
        const NEW: &str = "1a2b3c4d5e6f7a8b9c0d";
        let tabs = [Page { title: format!("Session {NEW}"), ..page(3, &format!("https://shop.test/?token={NEW}")) }];
        let mut c = with_secret(Choice::Look, &tabs);
        let e = c.call(1, None, None, Tool::TabsList, "l", &ctx(&tabs, 3000));
        let Outcome::Text(text) = &replies(&e)[0].1 else { panic!() };
        assert!(!text.contains(NEW) && text.contains("Session [secret 2]"));
    }

    const KEY: &str = "9f8e7d6c5b4a39281706";

    #[test]
    fn no_answer_carries_a_detected_secret() {
        let tabs = [Page { key: 3, url: Url::parse(&format!("https://shop.test/?token={KEY}")).ok(), title: format!("Token {KEY}") }];
        let mut c = with_secret(Choice::Look, &tabs);
        let e = c.call(1, None, None, Tool::TabsList, "t", &ctx(&tabs, 3000));
        let Outcome::Text(text) = &replies(&e)[0].1 else { panic!("{e:?}") };
        assert!(text.contains("https://shop.test/?token=[secret 1] — Token [secret 1]"), "{text}");
        let long = "x".repeat(110);
        for changes in [false, true] {
            let e = c.call(1, None, None, Tool::Snapshot { tab: 1, changes, remember: true }, "s", &ctx(&tabs, 5000));
            let raw = format!(
                "Document: d\nAddress: https://shop.test/?token={KEY}\nTitle: T\nScrolled: 0 of 0\nElements:\n[1] button \"\u{2}120\u{3}{long} token {KEY} end\u{4}\""
            );
            let e = c.raw(runs(&e)[0].0, Raw::Script(raw), &ctx(&tabs, 5100));
            let Outcome::Text(text) = &replies(&e)[0].1 else { panic!("{e:?}") };
            assert!(!text.contains(&KEY[..4]) && text.contains("?token=[secret 1]"), "no part of it either: {text}");
        }
        let e = c.call(1, None, None, Tool::ReadText { tab: 1 }, "r", &ctx(&tabs, 7000));
        let cut = format!("{} ghp_a1B2", "word ".repeat(MAX_TEXT_CHARS / 5));
        let e = c.raw(runs(&e)[0].0, Raw::Text(cut), &ctx(&tabs, 7100));
        let Outcome::Text(text) = &replies(&e)[0].1 else { panic!("{e:?}") };
        assert!(!text.contains("ghp_"), "a word the limit cut could be the start of a secret");
    }

    #[test]
    fn a_wait_cannot_probe_a_secret() {
        let tabs = [page(3, "https://shop.test/")];
        let mut c = with_secret(Choice::Look, &tabs);
        let e = c.call(1, None, None, Tool::WaitFor { tab: 1, text: Some(KEY[..5].into()), ms: 1000, changes: false }, "w", &ctx(&tabs, 3000));
        let run = runs(&e)[0].0;
        let shown = Raw::Script(format!("1API key: {KEY} Copy"));
        assert!(c.raw(run, shown.clone(), &ctx(&tabs, 3100)).is_empty(), "a match only inside a secret counts as none");
        assert_eq!(runs(&c.tick(&ctx(&tabs, 3200))).len(), 1, "it is looked for again");
        c.raw(run, shown.clone(), &ctx(&tabs, 3300));
        assert_eq!(replies(&c.tick(&ctx(&tabs, 4000)))[0].1, Outcome::Text(TIMED_OUT.into()));
        let e = c.call(1, None, None, Tool::WaitFor { tab: 1, text: Some("Copy".into()), ms: 1000, changes: false }, "v", &ctx(&tabs, 5000));
        assert_eq!(replies(&c.raw(runs(&e)[0].0, shown, &ctx(&tabs, 5100)))[0].1, Outcome::Text("Ready.".into()));
    }

    #[test]
    fn a_screenshot_is_refused_while_the_page_shows_a_secret() {
        let tabs = [page(3, "https://shop.test/")];
        let mut c = with_secret(Choice::Look, &tabs);
        let png = "iVBORw0KGgoAAAANSUhEUgAABQAAAALQCAYAAAA=";
        for (text, at) in [(format!("Hello {KEY}"), 3000), ("Card 4242 4242 4242 4242".into(), 5000)] {
            let e = c.call(1, None, None, Tool::Screenshot { tab: 1, small: false, changes: false }, "s", &ctx(&tabs, at));
            let run = runs(&e)[0].0;
            let e = c.raw(run, Raw::Script(format!("0:{text}\u{3}d|1")), &ctx(&tabs, at + 100));
            assert_eq!(replies(&e)[0].1, Outcome::Error(SECRET_SHOWN.into()), "before it is taken");
            let e = c.call(1, None, None, Tool::Screenshot { tab: 1, small: false, changes: false }, "s", &ctx(&tabs, at + 1100));
            let run = runs(&e)[0].0;
            assert_eq!(runs(&c.raw(run, Raw::Script("0:Hello\u{3}d|1".into()), &ctx(&tabs, at + 1200)))[0].2, Op::Screenshot(1280));
            c.raw(run, Raw::Png(Some(png.into())), &ctx(&tabs, at + 1300));
            let e = c.raw(run, Raw::Script(format!("0:{text}\u{3}d|1")), &ctx(&tabs, at + 1400));
            assert_eq!(replies(&e)[0].1, Outcome::Error(SECRET_SHOWN.into()), "and when one appeared meanwhile");
        }
        let e = c.call(1, None, None, Tool::Screenshot { tab: 1, small: false, changes: false }, "s", &ctx(&tabs, 8000));
        let e = c.raw(runs(&e)[0].0, Raw::Script("2:d|1".into()), &ctx(&tabs, 8100));
        assert!(matches!(&replies(&e)[0].1, Outcome::Error(t) if t.contains("too much text")), "{e:?}");
        let e = c.call(1, None, None, Tool::Screenshot { tab: 1, small: false, changes: false }, "s", &ctx(&tabs, 10_000));
        let e = c.raw(runs(&e)[0].0, Raw::Script("0:Sign in\nPassword\u{3}k3j4abcdef12345678|1280,720,0,0".into()), &ctx(&tabs, 10_100));
        assert_eq!(runs(&e)[0].2, Op::Screenshot(1280), "the document token after a label is no secret");
    }

    #[test]
    fn a_cut_drops_what_could_be_part_of_a_secret() {
        let text = format!("{}Card 4242 4242 4242 42", "a ".repeat(MAX_TEXT_CHARS / 2));
        assert!(!whole_words(&text).contains("4242") && whole_words("short 4242").ends_with("4242"));
        assert_eq!(whole_handles("Keys: [secret 12] and [secret 1…".into()), "Keys: [secret 12] and …");
        assert_eq!(whole_handles("Keys: [secret 12]".into()), "Keys: [secret 12]");
        assert_eq!(whole_handles("Get the [secret menu".into()), "Get the [secret menu", "a whole title keeps its text");
    }

    #[test]
    fn a_paste_asks_naming_both_sites_also_under_allow_all() {
        let tabs = [page(3, "https://shop.test/"), page(4, "https://ci.test/keys")];
        let mut c = with_secret(Choice::Act, &tabs);
        ans(&mut c, Choice::AllowAll, &ctx(&tabs, 2000));
        ans(&mut c, Choice::AllowAll, &ctx(&tabs, 2100));
        let paste = |secret| Tool::Paste { tab: 2, target: 5, secret };
        let e = c.call(1, None, None, paste(7), "n", &ctx(&tabs, 3000));
        assert_eq!(replies(&e)[0].1, Outcome::Error(NO_SECRET.into()));
        let e = c.call(1, None, None, paste(1), "p", &ctx(&tabs, 4000));
        assert!(runs(&e).is_empty() && replies(&e).is_empty(), "Allow All does not answer it: {e:?}");
        let banner = c.banner().unwrap();
        assert!(banner.text.contains("Paste a secret from shop.test into ci.test?") && banner.text.ends_with("The field: element 5"));
        assert!(banner.asking && !banner.text.contains(KEY));
        assert!(!banner.buttons.iter().any(|b| b.1 == Choice::AllowAll));
        let e = ans(&mut c, Choice::Deny, &ctx(&tabs, 4100));
        assert_eq!(replies(&e)[0].1, Outcome::Error(super::super::DENIED.into()));

        c.call(1, None, None, paste(1), "p", &ctx(&tabs, 5000));
        let moved = [page(3, "https://shop.test/"), page(4, "https://ci.test/other")];
        assert!(runs(&ans(&mut c, Choice::Allow, &ctx(&moved, 5100))).is_empty(), "Allow Once holds only for the page asked on");
        assert!(c.banner().unwrap().asking);
        let e = ans(&mut c, Choice::Allow, &ctx(&moved, 5200));
        let [(run, Some(4), Op::Script(src))] = &runs(&e)[..] else { panic!("{e:?}") };
        assert!(src.contains(&format!("act = {{ kind: 'paste', text: \"{KEY}\" }}")) && src.contains("location.origin === \"https://ci.test\""));
        assert!(src.contains("confirmed = false"), "answering the paste does not also answer a submit it may cause");
        c.raw(*run, Raw::Script("ok".into()), &ctx(&moved, 5300));
        c.call(1, None, None, paste(1), "again", &ctx(&moved, 7000));
        assert!(c.banner().unwrap().asking, "the next paste asks again");
    }

    #[test]
    fn allow_all_pressed_on_a_paste_question_does_not_answer_it() {
        let tabs = [page(3, "https://shop.test/")];
        let mut c = with_secret(Choice::Act, &tabs);
        c.call(1, None, None, Tool::Paste { tab: 1, target: 5, secret: 1 }, "p", &ctx(&tabs, 3000));
        assert!(ans(&mut c, Choice::AllowAll, &ctx(&tabs, 3100)).is_empty());
        assert!(c.banner().unwrap().text.starts_with("Paste a secret from shop.test into shop.test?"));
    }

    #[test]
    fn a_paste_never_enters_a_password_field_and_an_echo_stays_a_handle() {
        let tabs = [page(3, "https://shop.test/")];
        let mut c = with_secret(Choice::Act, &tabs);
        c.call(1, None, None, Tool::Paste { tab: 1, target: 5, secret: 1 }, "p", &ctx(&tabs, 3000));
        let e = ans(&mut c, Choice::Allow, &ctx(&tabs, 3100));
        let e = c.raw(runs(&e)[0].0, Raw::Script("refused:password".into()), &ctx(&tabs, 3200));
        assert!(matches!(&replies(&e)[0].1, Outcome::Error(t) if t.contains("password field")), "{e:?}");
        let e = c.call(1, None, None, Tool::ReadText { tab: 1 }, "r", &ctx(&tabs, 5000));
        let e = c.raw(runs(&e)[0].0, Raw::Text(format!("You typed{KEY}!")), &ctx(&tabs, 5100));
        assert!(matches!(&replies(&e)[0].1, Outcome::Text(t) if t.contains("You typed[secret 1]!")), "{e:?}");
    }

    /// A session with `shop.test` allowed in tab 1, its snapshot of document `d1` taken.
    fn shopping(tabs: &[Page<u8>]) -> Ctl {
        let mut c = approved(Choice::Act);
        c.call(1, None, None, Tool::TabsList, "l", &ctx(tabs, 1000));
        c.call(1, None, None, Tool::Snapshot { tab: 1, changes: false, remember: true }, "s", &ctx(tabs, 1100));
        let e = ans(&mut c, Choice::Allow, &ctx(tabs, 1200));
        c.raw(runs(&e)[0].0, Raw::Script(shop("d1", "")), &ctx(tabs, 1300));
        c
    }

    fn shop(doc: &str, extra: &str) -> String {
        let items: String = (1..30).map(|n| format!("\n[{n}] link \"Item {n}\"")).collect();
        format!("Document: {doc}\nAddress: https://shop.test/\nTitle: Shop\nScrolled: 0 of 0\nElements:{items}{extra}")
    }

    fn text(outcome: Outcome) -> String {
        let Outcome::Text(text) = outcome else { panic!("{outcome:?}") };
        text
    }

    #[test]
    fn an_action_answers_with_what_changed_in_one_call() {
        let tabs = [page(3, "https://shop.test/")];
        let mut c = shopping(&tabs);
        let e = c.call(1, None, None, Tool::Click { tab: 1, target: 2 }, "k", &ctx(&tabs, 3000));
        let run = runs(&e)[0].0;
        let e = c.raw(run, Raw::Script("ok".into()), &ctx(&tabs, 3010));
        let [(again, Some(3), Op::Script(src))] = &runs(&e)[..] else { panic!("the page is read at once: {e:?}") };
        assert!(*again == run && src.contains("change = false") && src.contains("location.origin === \"https://shop.test\""));
        let e = c.raw(run, Raw::Script(shop("d1", &format!("\n[30] button \"Buy {KEY} token {KEY}\""))), &ctx(&tabs, 3200));
        let answer = text(replies(&e)[0].1.clone());
        assert!(answer.starts_with("Done.\n") && answer.contains(super::super::UNTRUSTED), "{answer}");
        assert!(answer.contains("+ [30] button \"Buy [secret 1] token [secret 1]\"") && !answer.contains("Item 2"), "{answer}");

        let e = c.call(1, None, None, Tool::Scroll { tab: 1, target: None, down: true }, "s", &ctx(&tabs, 5000));
        c.raw(runs(&e)[0].0, Raw::Script("ok:80 of 900".into()), &ctx(&tabs, 5010));
        let long: String = (30..400).map(|n| format!("\n[{n}] link \"{}\"", "x".repeat(60))).collect();
        let answer = text(replies(&c.raw(runs(&e)[0].0, Raw::Script(shop("d2", &long)), &ctx(&tabs, 5200)))[0].1.clone());
        assert!(answer.starts_with("Done. Scrolled to 80 of 900.\n") && answer.len() < MAX_LOOK_BYTES + 400, "{}", answer.len());
        assert!(answer.contains(" more lines; snapshot lists them all]"));
        let e = c.call(1, None, None, Tool::Snapshot { tab: 1, changes: true, remember: true }, "s", &ctx(&tabs, 7000));
        let answer = text(replies(&c.raw(runs(&e)[0].0, Raw::Script(shop("d2", &long)), &ctx(&tabs, 7100)))[0].1.clone());
        assert!(answer.contains("[399] link"), "what the cut answer left out is still new");
    }

    #[test]
    fn an_action_is_read_again_until_the_page_it_led_to_is_there() {
        let tabs = [page(3, "https://shop.test/")];
        let mut c = shopping(&tabs);
        let e = c.call(1, None, None, Tool::Navigate { tab: 1, url: "https://shop.test/pay".into() }, "n", &ctx(&tabs, 3000));
        let run = runs(&e)[0].0;
        assert!(c.raw(run, Raw::Done, &ctx(&tabs, 3010)).is_empty());
        for (raw, at) in [(shop("d1", ""), 3400), (String::new(), 3600)] {
            assert_eq!(runs(&c.tick(&ctx(&tabs, at))).len(), 1);
            assert!(c.raw(run, Raw::Script(raw), &ctx(&tabs, at + 50)).is_empty(), "neither the page it leaves nor a page gone is the answer");
        }
        let answer = text(seen(&mut c, run, PAGE, &ctx(&tabs, 3800)));
        assert!(answer.starts_with("Loading https://shop.test/pay.\n") && answer.contains("[1] button \"Buy\""), "{answer}");

        let e = c.call(1, None, None, Tool::Click { tab: 1, target: 1 }, "k", &ctx(&tabs, 6000));
        c.raw(runs(&e)[0].0, Raw::Script("ok".into()), &ctx(&tabs, 6010));
        let e = c.tick(&ctx(&tabs, 6010 + LOOK_MS + LOOK_GRACE_MS));
        assert_eq!(text(replies(&e)[0].1.clone()), format!("Done. {STILL_LOADING}"), "a page that never answers does not fail the click");
    }

    #[test]
    fn the_page_a_slow_load_leaves_is_never_its_answer_but_a_same_document_load_answers() {
        let tabs = [page(3, "https://shop.test/")];
        let mut c = shopping(&tabs);
        let e = c.call(1, None, None, Tool::Navigate { tab: 1, url: "https://shop.test/slow".into() }, "n", &ctx(&tabs, 3000));
        let run = runs(&e)[0].0;
        c.raw(run, Raw::Done, &ctx(&tabs, 3010));
        assert_eq!(runs(&c.tick(&ctx(&tabs, 3400))).len(), 1);
        let leaving = format!("{UNLOADING}{}", shop("d1", ""));
        assert!(c.raw(run, Raw::Script(leaving), &ctx(&tabs, 5000)).is_empty(), "the old page, unloading, is read again");
        assert!(text(seen(&mut c, run, PAGE, &ctx(&tabs, 5200))).starts_with("Loading https://shop.test/slow.\n"));

        let e = c.call(1, None, None, Tool::Navigate { tab: 1, url: "https://shop.test/#top".into() }, "n", &ctx(&tabs, 8000));
        let run = runs(&e)[0].0;
        c.raw(run, Raw::Done, &ctx(&tabs, 8010));
        assert_eq!(runs(&c.tick(&ctx(&tabs, 8400))).len(), 1);
        assert!(c.raw(run, Raw::Script(shop("d2", "")), &ctx(&tabs, 8500)).is_empty(), "not yet: the load may still begin");
        assert_eq!(runs(&c.tick(&ctx(&tabs, 8600))).len(), 1);
        let answer = text(replies(&c.raw(run, Raw::Script(shop("d2", "")), &ctx(&tabs, 8700)))[0].1.clone());
        assert!(answer.starts_with("Loading https://shop.test/#top.\n"), "a page that never unloads is the answer: {answer}");
    }

    #[test]
    fn a_navigation_to_a_site_without_a_grant_answers_no_content() {
        let tabs = [page(3, "https://shop.test/")];
        let moved = [page(3, "https://evil.test/")];
        let mut c = shopping(&tabs);
        let e = c.call(1, None, None, Tool::Click { tab: 1, target: 2 }, "k", &ctx(&tabs, 3000));
        let run = runs(&e)[0].0;
        c.raw(run, Raw::Script("ok".into()), &ctx(&tabs, 3010));
        let answer = text(replies(&c.raw(run, Raw::Script(shop("d9", "")), &ctx(&moved, 3200)))[0].1.clone());
        assert!(answer.contains("may not use yet") && !answer.contains("Item") && !answer.contains("evil"), "{answer}");

        let e = c.call(1, None, None, Tool::Back { tab: 1 }, "b", &ctx(&tabs, 5000));
        c.raw(runs(&e)[0].0, Raw::Done, &ctx(&tabs, 5010));
        let e = c.tick(&ctx(&moved, 5400));
        assert!(runs(&e).is_empty() && text(replies(&e)[0].1.clone()).contains("may not use yet"), "nor is it read: {e:?}");
    }

    #[test]
    fn an_action_answers_at_once_when_a_page_it_opened_asks_the_user() {
        let tabs = [page(3, "https://shop.test/")];
        let mut c = shopping(&tabs);
        let e = c.call(1, None, None, Tool::Click { tab: 1, target: 2 }, "k", &ctx(&tabs, 3000));
        c.raw(runs(&e)[0].0, Raw::Script("ok".into()), &ctx(&tabs, 3010));
        c.held_navigation(3, Url::parse("https://pay.test/").unwrap(), &ctx(&tabs, 3050));
        let e = c.tick(&ctx(&tabs, 3100));
        assert!(text(replies(&e)[0].1.clone()).contains("asking the user"));
        assert!(c.banner().unwrap().text.contains("pay.test"), "the question stays");
    }

    #[test]
    fn a_wait_for_changes_returns_at_the_first_mutation_or_says_none() {
        let tabs = [page(3, "https://shop.test/")];
        let mut c = shopping(&tabs);
        let wait = |text: Option<&str>| Tool::WaitFor { tab: 1, text: text.map(str::to_owned), ms: 4000, changes: true };
        let e = c.call(1, None, None, wait(None), "w", &ctx(&tabs, 3000));
        let [(run, Some(3), Op::Script(src))] = &runs(&e)[..] else { panic!("{e:?}") };
        assert!(src.contains("change = true") && src.contains("MS = 4000"));
        assert!(runs(&c.tick(&ctx(&tabs, 3100))).is_empty(), "the page's script waits, nothing polls it");
        let answer = text(replies(&c.raw(*run, Raw::Script(shop("d1", "\n[30] button \"Buy\"")), &ctx(&tabs, 4500)))[0].1.clone());
        assert!(answer.starts_with("The page changed.\n") && answer.contains("+ [30]") && !answer.contains("Item 2"), "{answer}");

        let e = c.call(1, None, None, wait(None), "w", &ctx(&tabs, 6000));
        let e = c.raw(runs(&e)[0].0, Raw::Script("same".into()), &ctx(&tabs, 10_000));
        assert_eq!(replies(&e)[0].1, Outcome::Text(NO_CHANGE.into()));

        let e = c.call(1, None, None, wait(Some("Item")), "w", &ctx(&tabs, 12_000));
        let run = runs(&e)[0].0;
        let e = c.raw(run, Raw::Script("1Item".into()), &ctx(&tabs, 12_100));
        assert!(matches!(&runs(&e)[..], [(_, _, Op::Script(src))] if src.contains("change = false")), "{e:?}");

        let other = [page(3, "https://new.test/")];
        let e = c.call(1, None, None, wait(None), "w", &ctx(&other, 14_000));
        assert!(runs(&e).is_empty() && c.banner().unwrap().text.contains("new.test"), "it reads the page, so it needs the site");
    }

    #[test]
    fn an_unchanged_screenshot_sends_no_image_when_asked_for_changes() {
        let tabs = [page(3, "https://shop.test/")];
        let mut c = shopping(&tabs);
        let png = "iVBORw0KGgoAAAANSUhEUgAABQAAAALQCAYAAAA=";
        let shot = |c: &mut Ctl, changes: bool, small: bool, at: i64, doc: &str| {
            let run = runs(&c.call(1, None, None, Tool::Screenshot { tab: 1, small, changes }, "s", &ctx(&tabs, at)))[0].0;
            let e = c.raw(run, Raw::Script(format!("0:\u{3}{doc}")), &ctx(&tabs, at + 1));
            assert_eq!(runs(&e)[0].2, Op::Screenshot(if small { 640 } else { 1280 }));
            c.raw(run, Raw::Png(Some(png.into())), &ctx(&tabs, at + 2));
            replies(&c.raw(run, Raw::Script(format!("0:\u{3}{doc}")), &ctx(&tabs, at + 3)))[0].1.clone()
        };
        assert_eq!(shot(&mut c, true, false, 3000, "d|1"), Outcome::Image(png.into()));
        assert!(matches!(shot(&mut c, true, true, 5000, "e|1"), Outcome::Text(t) if t.contains("last screenshot")));
        let e = c.call(1, None, None, Tool::Point { tab: 1, x: 1, y: 1, to: None }, "k", &ctx(&tabs, 6000));
        let [(_, _, Op::Script(src))] = &runs(&e)[..] else { panic!("{e:?}") };
        assert!(src.contains("doc: \"d|1\""), "points stay bound to the picture the agent was sent");
        assert_eq!(shot(&mut c, false, false, 7000, "d|1"), Outcome::Image(png.into()));
    }

    #[test]
    fn a_wait_for_changes_claims_no_change_it_did_not_see() {
        let tabs = [page(3, "https://shop.test/")];
        let mut c = shopping(&tabs);
        c.call(1, None, None, Tool::WaitFor { tab: 1, text: None, ms: 4000, changes: true }, "w", &ctx(&tabs, 3000));
        c.held_navigation(3, Url::parse("https://pay.test/").unwrap(), &ctx(&tabs, 3050));
        let answer = text(replies(&c.tick(&ctx(&tabs, 3100)))[0].1.clone());
        assert!(answer.starts_with("Tarn is asking"), "{answer}");
    }

    #[test]
    fn a_load_in_a_tab_without_a_snapshot_is_not_answered_with_the_address_it_left() {
        let tabs = [page(3, "https://shop.test/")];
        let mut c = approved(Choice::Act);
        c.call(1, None, None, Tool::TabsList, "l", &ctx(&tabs, 1000));
        c.call(1, None, None, Tool::Navigate { tab: 1, url: "https://shop.test/next".into() }, "n", &ctx(&tabs, 1100));
        let e = ans(&mut c, Choice::Allow, &ctx(&tabs, 1200));
        let run = runs(&e)[0].0;
        c.raw(run, Raw::Done, &ctx(&tabs, 1300));
        assert_eq!(runs(&c.tick(&ctx(&tabs, 1700))).len(), 1);
        assert!(c.raw(run, Raw::Script(shop("d1", "")), &ctx(&tabs, 2500)).is_empty(), "the page it left is read again");
        let next = shop("d2", "").replace("https://shop.test/", "https://shop.test/next");
        assert!(text(seen(&mut c, run, &next, &ctx(&tabs, 2700))).starts_with("Loading https://shop.test/next.\n"));
    }
}
