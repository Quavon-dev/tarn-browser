// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The assistant on Linux, iOS and Android: Settings › Extensions & AI, the chat panel that draws
//! `browser_core::assistant::view` and Clean Up's grouping. The core decides what a request
//! carries; this module only runs a provider off the main thread and draws the answers.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use ai::local::Model;
use ai::markdown::{Block, Span};
use ai::{AiError, ApiToken, ClaudeApi, Cli, CliKind, Ollama, OpenAiApi, Secrets, Transport};
use browser_core::ai_features::AiFeature;
use browser_core::assistant::links::{self, LinkAction};
use browser_core::assistant::settings::{self, Provider};
use browser_core::assistant::view as chat_view;
use browser_core::assistant::{ASK, ChatView, Effect, Event, Origin, Pill, ProfileKind, Role, Session, allowed, commands, on_device_task};
use browser_core::browse::{self, Browse};
use browser_core::cleanup;
use browser_core::command::Engine;
use browser_core::tabs::{TabChoice, TabKey};
use browser_core::voice::{self, Act, Heard, MAX_LISTEN, Voice};

const MODEL_CHIP_MAX: f32 = 140.;
/// How long a voice notice shows above the question field, as long as a toast.
const NOTICE_TIME: Duration = Duration::from_secs(4);
/// An `onPress` this soon after a finger lifted from the microphone button ends that touch.
const TOUCH_PRESS: Duration = Duration::from_secs(1);
use nsh_core::prelude::*;
use shield::ShieldLevel;
use store::{Id, Store};
use url::Url;

use crate::controls::{
    accent_pill, add_button, code_block, confirm, described, editor, editor_actions, empty, field, glowing_tile, group, hint, label, list_row, open_row, pill,
    pressable, row_action, section_with, segmented, signal_field, switch_row, target_size,
};
use crate::icons;
use crate::panes::{Fold, Folds};
use crate::theme::{Paint, TEXT, TEXT_SMALL, TEXT_TITLE, Theme, faded, glow};

pub const ABOUT: &str = "Answers questions in a chat beside the page. Never in a private space, a burner tab or on a Lockdown page.";
pub use browser_core::assistant::{NOT_CONNECTED, NOT_HERE, SENT};
pub const OLLAMA: &str = "Ollama answers on this computer: requests go to 127.0.0.1 and never leave the device. Models that run in Ollama's cloud are refused.";
pub const OFF: &str = "Turn on the assistant for this profile in Settings › Extensions & AI.";
const FRAME: Duration = Duration::from_millis(33);

/// What a client brings: its secret store, its transport and whether Ollama on loopback works.
pub struct Platform {
    pub secrets: &'static dyn Secrets,
    pub transport: fn() -> Arc<dyn Transport>,
    /// Where the key is kept, as Settings names it.
    pub keyring: &'static str,
    /// Why Ollama cannot answer on this client; none where it can.
    pub ollama_gap: Option<&'static str>,
    /// The system's on-device model and its name, which answers commands in place of a cloud
    /// provider where it can; none where the client has none.
    pub on_device: Option<(&'static dyn ai::LocalModel, &'static str)>,
    /// Whether the client has a link preview with Summarise, whose switch Settings then shows.
    pub link_preview: bool,
}

pub trait Host: Copy + 'static {
    fn platform(self) -> &'static Platform;
    fn with_store<R>(self, f: impl FnOnce(&Store) -> R) -> R;
    /// The active page's `Origin` (its effective Shield level, per-site setting included), or the
    /// current space's with no page; none while its profile is not open.
    fn origin(self) -> Option<Origin>;
    /// The effective Shield level of `url` in the current profile.
    fn level_of(self, url: &Url) -> ShieldLevel;
    /// The effective Shield level of `url` in the saved `profile`, whatever the window shows now.
    fn level_in(self, profile: Id, url: &Url) -> ShieldLevel;
    /// Asks the active page for its text; the shell hands it to `Chat::attach` as a `Pill::Page`.
    fn read_page(self);
    /// The tab picker's tabs (`tabs::Model::assistant_tabs`).
    fn tabs(self) -> Vec<TabChoice>;
    /// Asks a loaded tab for its page text, never waking a sleeping one; the shell hands it to
    /// `Chat::attach` as a `Pill::Tab`.
    fn read_tab(self, key: TabKey);
    /// Opens `url` in a new tab of the current profile.
    fn open(self, url: Url);
    /// The current profile's AI switch changed, so its pages' selection menus follow.
    fn changed(self);
    /// Whether the chat offers Insert into Page, which types the last answer as Insert Snippet does.
    fn inserts(self) -> bool {
        false
    }
    /// Types `text` into the active page's focused field; a Lockdown page refuses it with a notice.
    fn insert(self, _text: String) {}
    /// Whether the device recognises speech on the device itself, for the voice question (S41).
    fn listens(self) -> bool {
        false
    }
    /// Starts the device's recogniser; the shell hands its reports to `Chat::voice_heard`.
    fn listen(self) {}
    /// Stops the recogniser; the last text and the final report follow.
    fn stop_listening(self) {}
    /// The current profile's chosen search engine and its own Shield level, which Browse for Me's
    /// hidden view gets.
    fn search(self) -> (&'static Engine, ShieldLevel);
    /// Drives Browse for Me's hidden view (S40).
    fn browse(self, step: BrowseStep);
}

/// What the shell does with Browse for Me's hidden view of run `run`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BrowseStep {
    /// Load `url` in the run's view, made on its first load with a temporary data store at the
    /// level `Host::search` gives and with nothing kept in history; every address and redirect hop
    /// passes `Browse::may_load` as well as the checks of a tab. Once a page has loaded, run
    /// `Chat::browse_script` there and hand its answer to `Chat::browse_answered`; after
    /// `browse::PAGE_TIMEOUT_MS` without that, or when the load fails, call `Chat::browse_skipped`.
    Load { run: u64, url: Url },
    /// Close the run's view and drop its data store.
    Close { run: u64 },
}

fn ai_on<H: Host>(host: H, profile: Id) -> bool {
    host.with_store(|s| s.profile(profile).is_ok_and(|p| p.ai_enabled))
}

pub fn set_ai<H: Host>(host: H, chat: Chat, profile: Id, on: bool) {
    host.with_store(|s| s.set_profile_ai(profile, on).ok());
    if !on {
        forget_chats();
        chat.close();
    }
    host.changed();
}

pub fn offered_profile<H: Host>(host: H) -> Option<(Id, bool)> {
    let profile = host.origin().filter(|_| offered(host))?.profile;
    Some((profile, ai_on(host, profile)))
}

/// Whether Settings lists the AI pane: a saved profile that is not at Lockdown.
pub fn offered<H: Host>(host: H) -> bool {
    host.origin()
        .is_some_and(|o| o.kind == ProfileKind::Normal && host.with_store(|s| s.profile(o.profile).is_ok_and(|p| p.shield_level != ShieldLevel::Lockdown)))
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Backend {
    Api(Provider, Option<String>),
    /// The CLI, its path, the Claude model and whether it runs with all access.
    Cli(Provider, Option<String>, Option<String>, bool),
    Ollama(String),
}

/// `asked`: a question the user sent, the only work an all-access CLI may do.
fn backend<H: Host>(host: H, asked: bool) -> Result<Backend, String> {
    match host.with_store(settings::provider) {
        api @ (Provider::ClaudeApi | Provider::OpenAiApi) => Ok(Backend::Api(api, host.with_store(|s| settings::model_id(s, api)))),
        cli @ (Provider::ClaudeCli | Provider::CodexCli) => {
            let (path, model, all_access) = host.with_store(|s| settings::cli_run(s, cli, asked));
            Ok(Backend::Cli(cli, path, model, all_access))
        }
        Provider::Ollama => match host.platform().ollama_gap {
            Some(why) => Err(why.to_owned()),
            None => Ok(Backend::Ollama(host.with_store(settings::ollama_model))),
        },
    }
}

/// Blocks on the network: call off the main thread.
fn answer(
    backend: &Backend,
    platform: &Platform,
    transport: Arc<dyn Transport>,
    on_device: bool,
    req: &ai::Request,
    cancel: &AtomicBool,
    out: &mut dyn FnMut(Msg),
) -> Result<(), AiError> {
    let out = std::cell::RefCell::new(out);
    let named = &mut |m: &str| (out.borrow_mut())(Msg::Model(m.to_owned()));
    let on_text = &mut |t: &str| (out.borrow_mut())(Msg::Text(t.to_owned()));
    match backend {
        Backend::Api(api, model) => {
            let account = api.key_account().ok_or_else(|| AiError::Unavailable(NOT_CONNECTED.into()))?;
            let token = ai::secrets::load_token(platform.secrets, account)?.ok_or_else(|| AiError::Unavailable(NOT_CONNECTED.into()))?;
            let cloud: Box<dyn ai::Provider> = match api {
                Provider::OpenAiApi => Box::new(OpenAiApi::new(token, model.clone(), transport)),
                Provider::ClaudeApi => Box::new(ClaudeApi::new(token, model.clone(), transport)),
                Provider::ClaudeCli | Provider::CodexCli | Provider::Ollama => return Err(AiError::Unavailable(NOT_CONNECTED.into())),
            };
            ai::local::answer(Model::Cloud(cloud.as_ref(), api.name()), platform.on_device, on_device, req, cancel, named, on_text)
        }
        Backend::Cli(cli, path, model, all_access) => {
            let kind = if *cli == Provider::CodexCli { CliKind::Codex } else { CliKind::Claude };
            let runner: Box<dyn ai::Provider> = match path {
                Some(path) => Box::new(Cli::new(kind, path.into(), model.clone(), *all_access)),
                None => Box::new(ai::provider::Unavailable(settings::NO_CLI.into())),
            };
            ai::local::answer(Model::Cloud(runner.as_ref(), cli.name()), platform.on_device, on_device, req, cancel, named, on_text)
        }
        Backend::Ollama(model) => {
            let name = format!("{} ({model})", Provider::Ollama.name());
            ai::local::answer(Model::Local(&Ollama::new(model.clone(), transport), &name), None, on_device, req, cancel, named, on_text)
        }
    }
}

enum Msg {
    Model(String),
    Text(String),
    End(Result<(), String>),
}

fn drain(rx: &mpsc::Receiver<Msg>) -> (Option<String>, String, Option<Result<(), String>>) {
    let (mut model, mut text) = (None, String::new());
    loop {
        match rx.try_recv() {
            Ok(Msg::Model(m)) => model = Some(m),
            Ok(Msg::Text(t)) => text.push_str(&t),
            Ok(Msg::End(end)) => return (model, text, Some(end)),
            Err(mpsc::TryRecvError::Empty) => return (model, text, None),
            Err(mpsc::TryRecvError::Disconnected) => return (model, text, Some(Err("the request stopped".into()))),
        }
    }
}

fn run<H: Host>(
    host: H,
    asked: bool,
    req: ai::Request,
    on_device: bool,
    cancel: Arc<AtomicBool>,
    on_frame: impl Fn(Option<String>, String) + 'static,
    done: impl FnOnce(Result<(), String>) + 'static,
) {
    let backend = match backend(host, asked) {
        Ok(b) => b,
        Err(why) => return done(Err(why)),
    };
    let (platform, transport) = (host.platform(), (host.platform().transport)());
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let sent = tx.clone();
        let ended = answer(&backend, platform, transport, on_device, &req, &cancel, &mut |m| drop(sent.send(m)));
        drop(tx.send(Msg::End(ended.map_err(|e| e.to_string()))));
    });
    Owner::detached().run(|| {
        drop(spawn(async move {
            loop {
                timer(FRAME).await;
                let (model, text, end) = drain(&rx);
                if model.is_some() || !text.is_empty() {
                    on_frame(model, text);
                }
                if let Some(end) = end {
                    return done(end);
                }
            }
        }))
    });
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

thread_local! {
    static FORGOTTEN: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    static RUNS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    /// Each `forget_chats_of` since the start, by the generation it made.
    static FORGOTTEN_OF: std::cell::RefCell<Vec<(u64, Id)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Drops every window's chat the next time it is used: call when a profile is deleted or reset or
/// its AI switch is turned off.
pub fn forget_chats() {
    FORGOTTEN.set(FORGOTTEN.get() + 1);
    FORGOTTEN_OF.with_borrow_mut(Vec::clear);
}

/// Drops every window's chat of `profile` the next time it is used, once its saved chats are deleted.
fn forget_chats_of(profile: Id) {
    FORGOTTEN.set(FORGOTTEN.get() + 1);
    FORGOTTEN_OF.with_borrow_mut(|f| f.push((FORGOTTEN.get(), profile)));
}

/// Whether a chat of `profile` made at generation `at` was forgotten since.
fn forgotten(at: u64, profile: Id) -> bool {
    let now = FORGOTTEN.get();
    at != now && FORGOTTEN_OF.with_borrow(|f| f.first().is_none_or(|(first, _)| *first > at + 1) || f.iter().any(|(made, p)| *made > at && *p == profile))
}

/// One window's chat: its `Session`, the request it runs and what the panel draws.
#[derive(Clone, Copy)]
pub struct Chat {
    session: Stored<Option<(u64, Session)>>,
    /// The request running now: its run, unique for the process, its id in the session, and its cancel flag.
    running: Stored<Option<(u64, u64, Arc<AtomicBool>)>>,
    view: Signal<Option<ChatView>>,
    tail: Signal<String>,
    question: Signal<String>,
    voice: Stored<Voice>,
    /// When a finger last went down on or lifted from the microphone button.
    voice_touched: Stored<Option<Instant>>,
    voice_notice_at: Stored<Option<Instant>>,
    /// What the voice indicator shows: seconds left while listening, or the last press's notice.
    voice_shown: Signal<Option<Result<u64, &'static str>>>,
    /// Browse for Me's run now, with its number.
    browse: Stored<Option<(u64, Browse)>>,
}

impl Default for Chat {
    fn default() -> Self {
        Self::new()
    }
}

impl Chat {
    pub fn new() -> Self {
        Self {
            session: stored(None),
            running: stored(None),
            view: signal(None),
            tail: signal(String::new()),
            question: signal(String::new()),
            voice: stored(Voice::default()),
            voice_touched: stored(None),
            voice_notice_at: stored(None),
            voice_shown: signal(None),
            browse: stored(None),
        }
    }

    /// Binds the chat to the current profile, keeping its conversation when the profile is the
    /// same; false where the assistant is off or not allowed.
    pub fn open<H: Host>(self, host: H) -> bool {
        if self.here(host) {
            return true;
        }
        let Some(session) = host.origin().and_then(|o| Session::new(o, ai_on(host, o.profile))) else {
            return false;
        };
        self.view.set(Some(chat_view(&session)));
        self.session.replace(Some((FORGOTTEN.get(), session)));
        true
    }

    /// Drops the conversation and stops its request. A Browse for Me run ends too; its view
    /// closes on its next call here.
    pub fn close(self) {
        if let Some((_, _, cancel)) = self.running.replace(None) {
            cancel.store(true, Ordering::Relaxed);
        }
        self.browse.replace(None);
        self.session.replace(None);
        self.view.set(None);
        self.tail.set(String::new());
        self.question.set(String::new());
    }

    /// Ends the conversation once the current page is another profile's, in a space or at a level
    /// the assistant may not see: call whenever the window changes. Its AI switch turned off ends
    /// it through `forget_chats`, so a page event reads no store.
    pub fn sync<H: Host>(self, host: H) {
        self.check();
        let stays = |profile: Id| host.origin().is_some_and(|o| allowed(o) && o.profile == profile);
        if self.session.with(|s| s.as_ref().is_some_and(|(_, s)| !stays(s.profile()))) {
            self.close();
        }
    }

    /// Whether the conversation still belongs where the window is now, after `sync`.
    fn here<H: Host>(self, host: H) -> bool {
        self.sync(host);
        self.session.with(|s| s.is_some())
    }

    fn check(self) {
        match self.session.with(|s| s.as_ref().map(|(at, s)| forgotten(*at, s.profile()))) {
            Some(true) => self.close(),
            Some(false) => self.session.with(|s| s.iter_mut().for_each(|(at, _)| *at = FORGOTTEN.get())),
            None => {}
        }
    }

    fn history_check<H: Host>(self, host: H) {
        self.session.with(|s| {
            if let Some((_, s)) = s.as_mut() {
                host.with_store(|store| browser_core::ai_features::before_send(store, s));
            }
        });
    }

    /// Whether the chat offers History now: the assistant is allowed and its switch is on (S38).
    pub fn history_offered<H: Host>(self, host: H) -> bool {
        self.context(host).is_some_and(|(o, on)| on && allowed(o) && host.with_store(|s| AiFeature::History.on(s, o.profile)))
    }

    /// Attaches the history that matches the question field, searched on the device.
    pub fn attach_history<H: Host>(self, host: H) {
        let Some((origin, _)) = self.context(host).filter(|_| self.history_offered(host)) else { return };
        let query = self.question.get_untracked();
        let found = host.with_store(|s| browser_core::ai_features::history_pill(s, origin.profile, &query, |u| host.level_in(origin.profile, u)));
        self.check();
        let effects = self.session.with(|s| s.as_mut().map(|(_, s)| s.add_history(origin, &query, found))).unwrap_or_default();
        self.effects(host, effects);
    }

    /// Whether the chat offers Browse for Me now: the assistant is allowed and its switch is on (S40).
    pub fn browse_offered<H: Host>(self, host: H) -> bool {
        self.context(host).is_some_and(|(o, on)| on && allowed(o) && host.with_store(|s| AiFeature::Browse.on(s, o.profile)))
    }

    /// Starts Browse for Me for the question field: the shell loads the search in a hidden view.
    pub fn browse_for_me<H: Host>(self, host: H) {
        let Some((origin, _)) = self.context(host) else { return };
        if self.session.with(|s| s.as_ref().is_some_and(|(_, s)| !chat_view(s).can_send)) {
            return;
        }
        let (engine, level) = host.search();
        let question = self.question.get_untracked();
        match host.with_store(|store| Browse::start(store, origin, level, engine, &question)) {
            Ok((run, url)) => {
                let ticket = RUNS.get() + 1;
                RUNS.set(ticket);
                let status = run.status();
                self.browse.replace(Some((ticket, run)));
                self.question.set(String::new());
                let effects = self.session.with(|s| s.as_mut().map(|(_, s)| s.browsing(Some(status)))).unwrap_or_default();
                self.effects(host, effects);
                host.browse(BrowseStep::Load { run: ticket, url });
            }
            Err(why) => {
                let effects = self.session.with(|s| s.as_mut().map(|(_, s)| s.notify(why))).unwrap_or_default();
                self.effects(host, effects);
            }
        }
    }

    /// The script to run in run `run`'s view, which shows `shown`; `None` when the run ended or the
    /// view shows a page it may not keep, and then the view closes.
    pub fn browse_script<H: Host>(self, host: H, run: u64, shown: &Url) -> Option<String> {
        let script = self.browse.with(|b| b.as_ref().filter(|(r, _)| *r == run).map(|(_, b)| b.script(shown, |u| host.level_in(b.origin().profile, u))));
        match script {
            Some(Some(script)) => Some(script),
            Some(None) => {
                self.browse_skipped(host, run);
                None
            }
            None => {
                host.browse(BrowseStep::Close { run });
                None
            }
        }
    }

    /// Takes what `browse_script` answered in run `run`'s view showing `shown`, titled `title`.
    pub fn browse_answered<H: Host>(self, host: H, run: u64, shown: &Url, title: &str, answer: &str) {
        let next = self.browse.with(|b| {
            b.as_mut().filter(|(r, _)| *r == run).map(|(_, b)| {
                let profile = b.origin().profile;
                b.answered(shown, title, answer, |u| host.level_in(profile, u))
            })
        });
        self.browse_next(host, run, next);
    }

    /// Skips the page run `run`'s view loads: it failed or took too long.
    pub fn browse_skipped<H: Host>(self, host: H, run: u64) {
        let next = self.browse.with(|b| b.as_mut().filter(|(r, _)| *r == run).map(|(_, b)| b.skipped()));
        self.browse_next(host, run, next);
    }

    fn browse_next<H: Host>(self, host: H, run: u64, next: Option<Option<Url>>) {
        match next {
            Some(Some(url)) => {
                let status = self.browse.with(|b| b.as_ref().map(|(_, b)| b.status())).unwrap_or_default();
                let effects = self.session.with(|s| s.as_mut().map(|(_, s)| s.browsing(Some(status)))).unwrap_or_default();
                self.effects(host, effects);
                host.browse(BrowseStep::Load { run, url });
            }
            Some(None) => {
                host.browse(BrowseStep::Close { run });
                let Some((_, done)) = self.browse.replace(None) else { return };
                let Some((origin, on)) = self.context(host) else {
                    let effects = self.session.with(|s| s.as_mut().map(|(_, s)| s.browsing(None))).unwrap_or_default();
                    return self.effects(host, effects);
                };
                self.history_check(host);
                let question = done.question().to_owned();
                let effects = match host.with_store(|store| done.finish(store)) {
                    Ok(pages) => self.session.with(|s| s.as_mut().map(|(_, s)| s.browse_send(pages, &question, now(), origin, on, |u| host.level_of(u)))),
                    Err(why) => self.session.with(|s| s.as_mut().map(|(_, s)| [s.browsing(None), s.notify(why)].concat())),
                }
                .unwrap_or_default();
                self.effects(host, effects);
                self.save(host);
            }
            None => host.browse(BrowseStep::Close { run }),
        }
    }

    /// Attaches `pill` from `origin`, the page or note it came from now.
    pub fn attach<H: Host>(self, host: H, origin: Origin, pill: Pill) {
        self.apply(host, Event::AddPill(origin, pill));
    }

    fn apply<H: Host>(self, host: H, event: Event) {
        self.check();
        let effects = self.session.with(|s| s.as_mut().map(|(_, s)| s.apply(event))).unwrap_or_default();
        self.effects(host, effects);
    }

    /// The hold-to-talk press (S41): listens on this device until the release or 30 s, where the
    /// assistant may run and the profile's AI is on.
    pub fn voice_press<H: Host>(self, host: H) {
        self.voice_touched.replace(Some(Instant::now()));
        self.voice_act(host, Voice::press);
    }

    /// The press ended; the `onPress` that follows it belongs to the same touch.
    pub fn voice_lift<H: Host>(self, host: H) {
        self.voice_touched.replace(Some(Instant::now()));
        self.voice_release(host);
    }

    /// An activation without a touch, from VoiceOver, TalkBack or a key: starts listening, and
    /// the next one stops it. The `onPress` that ends a touch comes right after its release.
    pub fn voice_activate<H: Host>(self, host: H) {
        let touch = self.voice_touched.replace(None).is_some_and(|at| at.elapsed() < TOUCH_PRESS);
        if !touch {
            self.voice_act(host, Voice::toggle);
        }
    }

    fn voice_act<H: Host>(self, host: H, act: fn(&mut Voice, Option<Origin>, &str, Instant) -> Act) {
        let origin = host.origin().filter(|o| ai_on(host, o.profile));
        let draft = self.question.get_untracked();
        match self.voice.with(|v| act(v, origin, &draft, Instant::now())) {
            Act::Start => {
                self.voice_shown.set(Some(Ok(MAX_LISTEN.as_secs())));
                host.listen();
            }
            Act::Stop => host.stop_listening(),
            Act::None if !self.voice_active() => self.voice_notice(NOT_HERE),
            Act::None => {}
        }
    }

    fn voice_notice(self, notice: &'static str) {
        self.voice_shown.set(Some(Err(notice)));
        self.voice_notice_at.replace(Some(Instant::now()));
    }

    pub fn voice_release<H: Host>(self, host: H) {
        if self.voice.with(|v| v.release()) == Act::Stop {
            host.stop_listening();
        }
    }

    pub fn voice_active(self) -> bool {
        self.voice.with(|v| v.active())
    }

    /// Whether `voice_tick` has work: a press under way, or the indicator or a notice showing.
    pub fn voice_shown(self) -> bool {
        self.voice_active() || self.voice_shown.get_untracked().is_some()
    }

    /// Stops a press at 30 s or once its page or space may no longer use the assistant.
    pub fn voice_tick<H: Host>(self, host: H) {
        let origin = host.origin().filter(|o| ai_on(host, o.profile));
        let now = Instant::now();
        if self.voice.with(|v| v.check(origin, now)) == Act::Stop {
            host.stop_listening();
        }
        let left = self.voice.with(|v| v.active().then(|| v.left(now)));
        if left.is_some() || matches!(self.voice_shown.get_untracked(), Some(Ok(_))) {
            self.voice_shown.set(left.map(Ok));
        } else if self.voice_notice_at.with(|at| at.is_some_and(|at| now.saturating_duration_since(at) >= NOTICE_TIME)) {
            self.voice_notice_at.replace(None);
            self.voice_shown.set(None);
        }
    }

    /// A report from the recogniser: its text goes into the question field as typed text would.
    pub fn voice_heard(self, heard: Heard) {
        let notice = voice::notice(&heard);
        if let Some(text) = self.voice.with(|v| v.heard(heard)) {
            self.question.set(text);
        }
        if let Some(notice) = notice {
            self.voice_notice(notice);
        } else if !self.voice_active() {
            self.voice_shown.set(None);
        }
    }

    /// Sends the question field through `template`.
    pub fn send<H: Host>(self, host: H, template: &str) {
        self.send_with(host, &self.question.get_untracked(), template, true);
    }

    /// Sends the question field; `/name rest` runs that command with `rest` as its question.
    pub fn submit<H: Host>(self, host: H) {
        let typed = self.question.get_untracked();
        let all = all_commands(host);
        match commands::slash(&typed, &all) {
            Some((ix, rest)) => self.send_with(host, rest, &all[ix].1, true),
            None => self.send(host, ASK),
        }
    }

    /// Attaches the page's selection from the selection menu and, for a command, sends it with
    /// that command's template and no question: one choice, one send.
    pub fn ask_selection<H: Host>(self, host: H, origin: Origin, pill: Pill, command: Option<&str>) {
        self.attach(host, origin, pill.clone());
        if command.is_none() || !self.session.with(|s| s.as_ref().is_some_and(|(_, s)| s.holds(&pill))) {
            return;
        }
        let custom = host.with_store(|s| s.ai_commands(origin.profile).unwrap_or_default());
        if let Some(template) = command.and_then(|name| commands::for_selection(&custom, name)) {
            self.send_with(host, "", &template, false);
        }
    }

    /// Attaches a page and puts the command `name` in an empty question field; Send sends it.
    pub fn offer_page<H: Host>(self, host: H, origin: Origin, pill: Pill, name: &str) {
        self.attach(host, origin, pill.clone());
        if self.session.with(|s| s.as_ref().is_some_and(|(_, s)| s.holds(&pill)))
            && all_commands(host).iter().any(|(n, _)| n == name)
            && self.question.with_untracked(|q| q.trim().is_empty())
        {
            self.question.set(format!("/{name} "));
        }
    }

    /// Summarise in a link preview (S39): a chat that holds only the previewed page, from `origin`
    /// at the preview's level, sends Summarize on it and is never saved. A chat with turns gives
    /// way to a new one that keeps the typed question; the error is the notice to show.
    pub fn summarise<H: Host>(self, host: H, origin: Origin, pill: Pill) -> Result<(), &'static str> {
        let Pill::Page { url, .. } = &pill else { return Err(browser_core::assistant::NOT_HERE) };
        let window = host.origin().is_some_and(|o| allowed(o) && o.profile == origin.profile);
        let offered = window && Url::parse(url).is_ok_and(|u| host.with_store(|s| browser_core::ai_features::summary_offered(s, origin, &u)));
        if !offered || !self.open(host) {
            return Err(browser_core::assistant::NOT_HERE);
        }
        let shown = self.view.get_untracked();
        if shown.as_ref().is_some_and(|v| v.can_cancel) {
            return Err(browser_core::assistant::SUMMARY_BUSY);
        }
        if shown.as_ref().is_some_and(|v| v.rows.is_empty() && !v.chips.is_empty()) {
            return Err(browser_core::assistant::SUMMARY_ATTACHED);
        }
        if shown.is_some_and(|v| !v.rows.is_empty()) {
            let typed = self.question.get_untracked();
            self.finish(host);
            self.close();
            if !self.open(host) {
                return Err(browser_core::assistant::NOT_HERE);
            }
            self.question.set(typed);
        }
        if !self.session.with(|s| s.as_mut().is_some_and(|(_, s)| s.summarise(origin, pill))) {
            self.render();
            return Err(browser_core::assistant::NOT_HERE);
        }
        let on = ai_on(host, origin.profile);
        self.history_check(host);
        let effects =
            self.session.with(|s| s.as_mut().map(|(_, s)| s.send("", commands::SUMMARY_PROMPT, now(), origin, on, |u| host.level_of(u)))).unwrap_or_default();
        self.effects_for(host, effects, true);
        self.save(host);
        Ok(())
    }

    /// Where a send comes from now and whether the profile's AI switch is on; none without a chat.
    fn context<H: Host>(self, host: H) -> Option<(Origin, bool)> {
        self.check();
        let profile = self.session.with(|s| s.as_ref().map(|(_, s)| s.profile()))?;
        let origin = host.origin().unwrap_or(Origin { profile, kind: ProfileKind::Private, level: ShieldLevel::Lockdown });
        Some((origin, ai_on(host, profile)))
    }

    /// `from_input`: the question came from the field, which empties once it is sent.
    fn send_with<H: Host>(self, host: H, question: &str, template: &str, from_input: bool) {
        let Some((origin, on)) = self.context(host) else { return };
        self.history_check(host);
        let effects = self.session.with(|s| s.as_mut().map(|(_, s)| s.send(question, template, now(), origin, on, |u| host.level_of(u)))).unwrap_or_default();
        if from_input && effects.iter().any(|e| matches!(e, Effect::Start { .. })) {
            self.question.set(String::new());
        }
        self.effects_for(host, effects, on_device_task(template));
        self.save(host);
    }

    /// Asks the last question again in place of its answer.
    pub fn retry<H: Host>(self, host: H) {
        let Some((origin, on)) = self.context(host) else { return };
        self.history_check(host);
        let (effects, on_device) =
            self.session.with(|s| s.as_mut().map(|(_, s)| (s.retry(now(), origin, on, |u| host.level_of(u)), s.last_was_command()))).unwrap_or_default();
        self.effects_for(host, effects, on_device);
        self.save(host);
    }

    /// Types the last answer into the page the window shows, while the chat belongs there and the
    /// profile's AI switch is on, as on macOS.
    pub fn insert_last<H: Host>(self, host: H) {
        let Some((origin, on)) = self.context(host) else { return };
        let text = self.session.with(|s| s.as_ref().and_then(|(_, s)| s.last_answer().map(str::to_owned)));
        if let Some(text) = text.filter(|_| on && allowed(origin) && self.here(host)) {
            host.insert(text);
        }
    }

    /// Takes the last question and its answer out of the chat and puts the question in the field.
    pub fn edit_last<H: Host>(self, host: H) {
        self.check();
        if let Some(question) = self.session.with(|s| s.as_mut().and_then(|(_, s)| s.edit_last())) {
            self.save(host);
            self.question.set(question);
            self.render();
        }
    }

    /// Keeps the chat once no answer streams, without what a site in Lockdown now gave it, and
    /// shows a notice the save gave.
    fn save<H: Host>(self, host: H) {
        self.check();
        let shown = self.session.with(|s| {
            s.as_mut().is_some_and(|(_, s)| {
                let before = chat_view(s).notice;
                let profile = s.profile();
                host.with_store(|store| s.save_with(store, |u| host.level_in(profile, u)));
                chat_view(s).notice != before
            })
        });
        if shown {
            self.render();
        }
    }

    fn runs(self, run: u64) -> bool {
        self.running.with(|r| r.as_ref().is_some_and(|(r, _, _)| *r == run))
    }

    /// The saved chat this conversation continues.
    pub fn saved(self) -> Option<Id> {
        self.session.with(|s| s.as_ref().and_then(|(_, s)| s.chat()))
    }

    /// Continues the current profile's saved chat `id` in place of this conversation.
    pub fn restore<H: Host>(self, host: H, id: Id) -> bool {
        let Some(origin) = host.origin() else { return false };
        if self.saved() == Some(id) && allowed(origin) && ai_on(host, origin.profile) {
            return true;
        }
        self.finish(host);
        let Some(saved) = host.with_store(|s| s.chat(origin.profile, id).ok().flatten()) else { return false };
        let Some(session) = Session::restore(origin, ai_on(host, origin.profile), &saved, |u| host.level_of(u)) else { return false };
        self.close();
        self.view.set(Some(chat_view(&session)));
        self.session.replace(Some((FORGOTTEN.get(), session)));
        self.save(host);
        true
    }

    /// Attaches `note` from the page or space shown now.
    pub fn attach_note<H: Host>(self, host: H, note: &store::Note) {
        if let Some(origin) = host.origin()
            && let Some(pill) = browser_core::notes::as_pill(note, origin.profile)
        {
            self.attach(host, origin, pill);
        }
    }

    /// Stops an answer that is streaming and keeps the chat as it stands.
    pub fn finish<H: Host>(self, host: H) {
        self.stop(host);
        self.save(host);
    }

    /// Stops an answer that is streaming, or Browse for Me while it loads pages.
    pub fn stop<H: Host>(self, host: H) {
        if let Some((run, _)) = self.browse.replace(None) {
            host.browse(BrowseStep::Close { run });
        }
        self.apply(host, Event::Cancel);
    }

    fn render(self) {
        self.view.set(self.session.with(|s| s.as_ref().map(|(_, s)| chat_view(s))));
        self.tail.set(String::new());
    }

    fn effects<H: Host>(self, host: H, effects: Vec<Effect>) {
        self.effects_for(host, effects, false);
    }

    fn effects_for<H: Host>(self, host: H, effects: Vec<Effect>, on_device: bool) {
        for effect in effects {
            match effect {
                Effect::Start { id, request } => {
                    let cancel = Arc::new(AtomicBool::new(false));
                    let ticket = RUNS.get() + 1;
                    RUNS.set(ticket);
                    self.running.replace(Some((ticket, id, cancel.clone())));
                    let req = ai::Request { system: request.system(), page: None, question: request.user_message() };
                    run(
                        host,
                        true,
                        req,
                        on_device,
                        cancel,
                        move |model, text| {
                            if !self.runs(ticket) {
                                return;
                            }
                            if let Some(model) = model {
                                self.apply(host, Event::AnsweredBy { id, model });
                            }
                            if !text.is_empty() {
                                self.apply(host, Event::Chunk { id, text });
                            }
                        },
                        move |end| {
                            if !self.runs(ticket) {
                                return;
                            }
                            self.running.replace(None);
                            self.apply(host, end.map_or_else(|message| Event::Failed { id, message }, |()| Event::Done { id }));
                            self.save(host);
                        },
                    );
                }
                Effect::Append { text } => self.tail.update(|t| t.push_str(&text)),
                Effect::Stop { id } => {
                    if let Some((_, _, cancel)) = self.running.with(|r| r.take_if(|(_, r, _)| *r == id)) {
                        cancel.store(true, Ordering::Relaxed);
                    }
                }
                Effect::Render => self.render(),
            }
        }
    }
}

/// The provider choice, which `changed` follows; Ollama only where the client can reach it.
fn providers<H: Host>(host: H, changed: impl Fn() + Copy + 'static) -> View {
    let chosen = host.with_store(settings::provider);
    let gap = host.platform().ollama_gap;
    segmented(
        "ai-provider",
        Provider::offered()
            .filter(|p| *p != Provider::Ollama || gap.is_none())
            .filter(|p| !p.is_cli() || Cli::available() || *p == chosen)
            .map(|p| {
                let pick = move || {
                    host.with_store(|s| settings::set_provider(s, p));
                    changed();
                };
                (p.name().to_owned(), Box::new(move || p == chosen) as Box<dyn Fn() -> bool>, Box::new(pick) as Box<dyn Fn()>)
            })
            .collect(),
    )
}

/// The model choice of `provider`, which `changed` follows.
fn models<H: Host>(host: H, provider: Provider, changed: impl Fn() + Copy + 'static) -> View {
    let chosen = host.with_store(|s| settings::model(s, provider));
    segmented(
        "ai-model",
        settings::models(provider)
            .iter()
            .enumerate()
            .map(|(ix, (_, name))| {
                let pick = move || {
                    host.with_store(|s| settings::set_model(s, provider, ix));
                    changed();
                };
                ((*name).to_owned(), Box::new(move || ix == chosen) as Box<dyn Fn() -> bool>, Box::new(pick) as Box<dyn Fn()>)
            })
            .collect(),
    )
}

/// What answers now: the API's model, the CLI or Ollama's model, and all access when on.
fn answers_with<H: Host>(host: H) -> String {
    let provider = host.with_store(settings::provider);
    let name = match provider {
        Provider::ClaudeApi | Provider::OpenAiApi => settings::models(provider)[host.with_store(|s| settings::model(s, provider))].1.to_owned(),
        Provider::ClaudeCli => format!("Claude Code: {}", settings::models(provider)[host.with_store(|s| settings::model(s, provider))].1),
        Provider::CodexCli => "Codex".to_owned(),
        Provider::Ollama => format!("Ollama: {}", host.with_store(settings::ollama_model)),
    };
    if host.with_store(|s| settings::all_access(s, provider)) { format!("{name} · {}", settings::ALL_ACCESS) } else { name }
}

/// Off at once; on only after both questions (`AGENTS.md` hard rule 7).
fn toggle_all_access<H: Host>(host: H, cli: Provider, changed: impl Fn() + 'static) {
    if host.with_store(|s| settings::all_access(s, cli)) {
        host.with_store(|s| settings::set_all_access(s, None));
        return changed();
    }
    let at = use_context::<crate::confirm::Confirmations>();
    let ask = move |title: String, detail: String, yes: &'static str, then: Box<dyn FnOnce()>| {
        let options = nsh_base::alert_dialog().title(title).description(detail).cancel("cancel", "Cancel").action("yes", yes);
        crate::confirm::ask_in(at, options, true, move |id| {
            if id.as_deref() == Some("yes") {
                then()
            }
        });
    };
    let (title, detail) = settings::all_access_first(cli);
    ask(
        title,
        detail,
        "Continue",
        Box::new(move || {
            let (title, detail) = settings::ALL_ACCESS_SECOND;
            ask(
                title.to_owned(),
                detail.to_owned(),
                "Turn On All Access",
                Box::new(move || {
                    host.with_store(|s| settings::set_all_access(s, Some(cli)));
                    changed();
                }),
            );
        }),
    );
}

pub const PLACEHOLDERS: &str =
    "In a template, {page} stands for the page or note attached, {selection} for the text selected on the page and {question} for what you type.";

/// A custom command being added (`was` none) or edited.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CommandDraft {
    pub was: Option<Id>,
    pub name: String,
    pub template: String,
}

impl CommandDraft {
    /// Saves the draft for `profile` among its `custom` commands; the message to show when it cannot.
    pub fn save(&self, store: &Store, profile: Id, custom: &[store::AiCommand]) -> Result<(), String> {
        commands::check(&self.name, &self.template, custom, self.was)?;
        let name = self.name.trim();
        let saved = match self.was {
            None => store.create_ai_command(profile, name, &self.template).map(drop),
            Some(id) => store.update_ai_command(profile, id, name, &self.template),
        };
        saved.map_err(|_| "The command could not be saved.".to_owned())
    }
}

/// Settings › Extensions & AI › Commands: the built-in commands, and the profile's own to add, edit and delete.
fn commands_section<H: Host>(host: H, profile: Id) -> AnyElement {
    let rev = signal(0u64);
    let draft: Signal<Option<CommandDraft>> = signal(None);
    let error: Signal<Option<String>> = signal(None);
    let editing = computed(move || draft.with(Option::is_some));
    let heading = computed(move || draft.with(|d| d.as_ref().map(|d| if d.was.is_none() { "New Command" } else { "Edit Command" })));
    let edit = move |next: Option<CommandDraft>| {
        error.set(None);
        draft.set(next);
    };
    let add = move || add_button("Add Command", move || edit(Some(CommandDraft::default())));
    dynamic(move || {
        rev.get();
        let custom = host.with_store(|s| s.ai_commands(profile).unwrap_or_default());
        let built_in = group().children(commands::BUILT_IN.iter().enumerate().map(|(ix, (name, template))| list_row(ix, *name, *template).into_element()));
        let own: Vec<AnyElement> = custom
            .iter()
            .enumerate()
            .map(|(ix, c)| {
                let (id, name) = (c.id, c.name.clone());
                let open = CommandDraft { was: Some(id), name: c.name.clone(), template: c.template.clone() };
                let gone = name.clone();
                list_row(ix, name.clone(), c.template.clone())
                    .child(row_action(icons::PENCIL, format!("Edit {name}"), move || edit(Some(open.clone()))))
                    .child(row_action(icons::TRASH, format!("Delete {name}"), move || {
                        confirm(format!("Delete {gone}?"), "The command is removed from this profile.", "Delete", move || {
                            host.with_store(|s| s.delete_ai_command(profile, id).ok());
                            host.changed();
                            rev.update(|r| *r += 1);
                        })
                    }))
                    .into_element()
            })
            .collect();
        let has_own = !own.is_empty();
        let (listed, total) = (commands::names(&custom).len(), commands::all(&custom).len());
        let editor = dynamic(move || {
            let title = heading.get()?;
            let save = move || {
                let Some(d) = draft.get_untracked() else { return };
                let custom = host.with_store(|s| s.ai_commands(profile).unwrap_or_default());
                match host.with_store(|s| d.save(s, profile, &custom)) {
                    Ok(()) => {
                        edit(None);
                        host.changed();
                        rev.update(|r| *r += 1);
                    }
                    Err(message) => error.set(Some(message)),
                }
            };
            let set = move |f: &dyn Fn(&mut CommandDraft)| draft.update(|d| d.iter_mut().for_each(f));
            Some(
                editor(title)
                    .child(field(
                        "Name",
                        move || draft.with(|d| d.as_ref().map(|d| d.name.clone()).unwrap_or_default()),
                        move |v| set(&|d| d.name = v.to_owned()),
                    ))
                    .child(
                        field(
                            "Template",
                            move || draft.with(|d| d.as_ref().map(|d| d.template.clone()).unwrap_or_default()),
                            move |v| set(&|d| d.template = v.to_owned()),
                        )
                        .multiline(true)
                        .min_h(px(88.)),
                    )
                    .child(hint(PLACEHOLDERS))
                    .child(dynamic(move || error.get().map(|e| hint(e).text_color(Theme::accent_text))))
                    .child(editor_actions(save, move || edit(None))),
            )
        });
        let shown = if total > listed {
            format!("A selection's menu lists the first {listed}; the chat's / list runs every one.")
        } else {
            "In a selection's menu, and in the chat when you type /.".to_owned()
        };
        Some(
            view()
                .gap_2()
                .child(hint(shown))
                .child(built_in)
                .child(section_with("Your commands", ""))
                .child(if has_own { group().children(own) } else { group().child(empty(icons::COMMAND, "No commands of your own yet.", None)) })
                .child(dynamic(move || (!editing.get()).then(|| view().flex_row().child(add()))))
                .child(editor),
        )
    })
    .into_element()
}

/// Settings › Extensions & AI › Chats: how many chats the profile keeps, and Delete All Chats.
fn chats_section<H: Host>(host: H, profile: Id, rev: Signal<u64>) -> AnyElement {
    let failed: Signal<Option<String>> = signal(None);
    dynamic(move || {
        rev.get();
        let count = chat_count(host, profile);
        let delete = move || {
            confirm("Delete all chats?", "Every saved chat of this profile is removed. This cannot be undone.", "Delete All Chats", move || {
                match host.with_store(|s| s.delete_chats(profile)) {
                    Ok(()) => {
                        forget_chats_of(profile);
                        failed.set(None);
                    }
                    Err(e) => failed.set(Some(format!("Could not delete the chats: {e}."))),
                }
                rev.update(|r| *r += 1);
            })
        };
        let saved = match count {
            0 => "None yet".to_owned(),
            1 => "1 chat".to_owned(),
            n => format!("{n} chats"),
        };
        Some(
            view()
                .gap_2()
                .child(hint("A chat is saved in this profile once it has an answer."))
                .child(group().child(list_row(0, "Saved chats", saved).when(count > 0, |v| v.child(pill("Delete All Chats", delete)))))
                .child(dynamic(move || failed.get().map(|e| hint(e).text_color(Theme::accent_text)))),
        )
    })
    .into_element()
}

fn chat_count<H: Host>(host: H, profile: Id) -> usize {
    host.with_store(|s| s.chat_titles(profile).map(|t| t.len()).unwrap_or_default())
}

fn saved_chats(count: usize) -> String {
    match count {
        0 => "No saved chats".to_owned(),
        1 => "1 saved chat".to_owned(),
        n => format!("{n} saved chats"),
    }
}

fn size(bytes: usize) -> String {
    if bytes < 1024 { format!("{bytes} bytes") } else { format!("{} KB", bytes.div_ceil(1024)) }
}

/// Settings › Extensions & AI for the current profile: the switch, the provider, Connect and Disconnect, and
/// what is sent where, then the Commands and Chats folds under More.
/// `more` adds the client's own folds to the group under More.
pub fn settings_pane<H: Host>(host: H, chat: Chat, folds: Signal<Vec<Fold>>, more: impl Fn(Folds) -> Folds + Copy + 'static) -> AnyElement {
    let rev = signal(0u64);
    let chats = signal(0u64);
    let token = signal(String::new());
    let model = signal(host.with_store(settings::ollama_model));
    let cli = signal(String::new());
    let connected: Signal<Vec<(&'static str, Result<bool, String>)>> = signal(Vec::new());
    let error: Signal<Option<String>> = signal(None);
    let secrets = host.platform().secrets;
    let check = move |account: &'static str| {
        Owner::detached().run(|| {
            drop(spawn(async move {
                let found = blocking(move || ai::secrets::load_token(secrets, account).map(|t| t.is_some()).map_err(|e| e.to_string())).await;
                let found = found.unwrap_or_else(|e| Err(e.to_string()));
                connected.update(|c| {
                    c.retain(|(checked, _)| *checked != account);
                    c.push((account, found));
                });
            }))
        })
    };
    Provider::ALL.iter().filter_map(|p| p.key_account()).for_each(check);
    let keep = move |account: &'static str, work: Box<dyn FnOnce() -> Result<(), AiError> + Send>| {
        error.set(None);
        Owner::detached().run(|| {
            drop(spawn(async move {
                match blocking(work).await {
                    Ok(Ok(())) => check(account),
                    Ok(Err(e)) => error.set(Some(e.to_string())),
                    Err(e) => error.set(Some(e.to_string())),
                }
            }))
        })
    };
    dynamic(move || {
        rev.get();
        let Some(profile) = host.origin().filter(|o| o.kind == ProfileKind::Normal).map(|o| o.profile) else {
            let more = more(Folds::default());
            let more = (!more.is_empty()).then(|| view().child(section_with("More", "")).child(more.view()));
            return Some(view().gap_2().child(hint(ABOUT)).child(group().child(empty(icons::LOCK, NOT_HERE, None))).children(more));
        };
        let on = ai_on(host, profile);
        let chosen = host.with_store(settings::provider);
        let platform = host.platform();
        let toggle = move || {
            set_ai(host, chat, profile, !on);
            rev.update(|r| *r += 1);
        };
        let bump = move || rev.update(|r| *r += 1);
        let api = move |kind: Provider| {
            let account = kind.key_account().unwrap_or_default();
            let status = dynamic(move || {
                let (glyph, color, line) = match connected.get().into_iter().find(|(checked, _)| *checked == account).map(|(_, found)| found) {
                    None => (icons::KEY_ROUND, Theme::muted(), "Checking…".to_owned()),
                    Some(Ok(true)) => (icons::CIRCLE_CHECK, Theme::success(), format!("Connected · key kept in {}", platform.keyring)),
                    Some(Ok(false)) => (icons::KEY_ROUND, Theme::muted(), format!("Not connected · a key you enter is kept in {} only", platform.keyring)),
                    Some(Err(e)) => (icons::TRIANGLE_ALERT, Theme::warning(), format!("{} is not available: {e}", platform.keyring)),
                };
                Some(
                    view()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(view().flex_none().text_color(color).child(icons::icon(glyph, 14.)))
                        .child(label(line).text_size(px(TEXT_SMALL)).flex_1().min_w(px(0.))),
                )
            });
            let connect = move || {
                let value = token.get_untracked().trim().to_owned();
                token.set(String::new());
                if !value.is_empty() {
                    keep(account, Box::new(move || ai::secrets::store_token(secrets, account, &ApiToken::new(value))));
                }
            };
            let disconnect = move || keep(account, Box::new(move || ai::secrets::delete_token(secrets, account)));
            view()
                .gap_2()
                .child(
                    group()
                        .p_3()
                        .gap_2()
                        .child(status)
                        .child(signal_field("API key", token).masked(true).auto_correct(false).on_submit(move |_: &str| connect()))
                        .child(view().flex_row().flex_wrap().justify_end().gap_2().child(pill("Disconnect", disconnect)).child(accent_pill("Connect", connect)))
                        .child(hint(kind.api_about().unwrap_or_default())),
                )
                .child(section_with("Model", ""))
                .child(models(host, kind, bump))
        };
        let ollama = move || {
            let save = move || {
                if !host.with_store(|s| settings::set_ollama_model(s, &model.get_untracked())) {
                    error.set(Some("Model names use letters, digits and . _ - : / only.".to_owned()));
                }
            };
            group()
                .p_3()
                .gap_2()
                .child(signal_field("Model", model).auto_correct(false).on_submit(move |_: &str| save()))
                .child(view().flex_row().justify_end().child(pill("Save Model", save)))
                .child(hint(OLLAMA))
        };
        let local_cli = move |kind: Provider| {
            let save = move || {
                if host.with_store(|s| settings::set_cli_path(s, kind, &cli.get_untracked())) {
                    cli.set(String::new());
                    error.set(None);
                    bump();
                } else {
                    error.set(Some(settings::BAD_CLI_PATH.to_owned()));
                }
            };
            let all_access = host.with_store(|s| settings::all_access(s, kind));
            let saved = host.with_store(|s| settings::cli_path(s, kind));
            let using = match saved.clone() {
                Some(path) if all_access => format!("Using {path}."),
                Some(path) => format!("Using {path}. {}", settings::cli_about(kind, false)),
                None => settings::cli_about(kind, false).to_owned(),
            };
            view()
                .gap_2()
                .when(!Cli::available(), |v| v.child(hint(ai::cli::NO_HELPER).text_color(Theme::accent_text)))
                .when(all_access, |v| v.child(hint(settings::cli_about(kind, true)).text_color(Theme::accent_text)))
                .child(
                    group()
                        .p_3()
                        .gap_2()
                        .child(signal_field("Full path of the program", cli).auto_correct(false).on_submit(move |_: &str| save()))
                        .child(view().flex_row().justify_end().child(pill("Save Path", save)))
                        .child(hint(using)),
                )
                .when(saved.is_some(), |v| {
                    v.child(group().child(described(
                        switch_row(settings::ALL_ACCESS_TITLE, move || all_access, move || toggle_all_access(host, kind, bump)),
                        settings::ALL_ACCESS_DETAIL,
                    )))
                })
                .when(kind == Provider::ClaudeCli, |v| v.child(section_with("Model", "")).child(models(host, kind, bump)))
        };
        Some(
            view()
                .gap_2()
                .child(group().child(described(switch_row("Use the assistant in this profile", move || on, toggle), ABOUT)))
                .when(on, |v| {
                    v.child(section_with("Provider", "Who answers your questions."))
                        .child(providers(host, move || {
                            cli.set(String::new());
                            token.set(String::new());
                            bump();
                        }))
                        .when_some(platform.ollama_gap, |v, why| v.child(hint(format!("{}: unavailable. {why}", Provider::Ollama.name()))))
                        .child(match chosen {
                            Provider::Ollama if platform.ollama_gap.is_none() => ollama().into_element(),
                            cli @ (Provider::ClaudeCli | Provider::CodexCli) => local_cli(cli).into_element(),
                            kind if kind.is_api() => api(kind).into_element(),
                            _ => api(Provider::ClaudeApi).into_element(),
                        })
                        .child(dynamic(move || error.get().map(|e| hint(e).text_color(Theme::accent_text))))
                        .child(section_with("What is sent", ""))
                        .child(group().p_3().child(hint(SENT)))
                        .child(section_with("Features", "Each sends more than your question; off until you turn it on."))
                        .child(group().children(
                            AiFeature::ALL.into_iter().filter(|f| !f.needs_calendar() && (host.platform().link_preview || !f.needs_link_preview())).map(
                                |feature| {
                                    let on = host.with_store(|s| s.ai_feature(profile, feature.key()));
                                    let flip = move || {
                                        host.with_store(|s| feature.set(s, profile, !on));
                                        host.changed();
                                        bump();
                                    };
                                    described(switch_row(feature.label(), move || on, flip), feature.detail())
                                },
                            ),
                        ))
                })
                .child(section_with("More", ""))
                .child({
                    let rows = Folds::default();
                    let rows = if on { rows.fold(folds, Fold::Commands, icons::COMMAND, None, move || commands_section(host, profile)) } else { rows };
                    more(rows.fold(
                        folds,
                        Fold::Chats,
                        icons::HISTORY,
                        move || {
                            chats.get();
                            Some(SharedString::from(saved_chats(chat_count(host, profile))))
                        },
                        move || chats_section(host, profile, chats),
                    ))
                    .view()
                }),
        )
    })
    .into_element()
}

fn refuse(raw: &str) {
    crate::confirm::ask(
        nsh_base::alert_dialog().title("This link cannot be opened").description(links::shown("", raw)).cancel("ok", "OK").close_on_escape(true),
        true,
        drop,
    );
}

/// Opens `raw` after the confirmation `links::classify` asks for, showing the whole address, in a
/// new tab of the chat's own profile; refused once the window shows another profile or a space the
/// assistant may not see.
fn follow<H: Host>(host: H, chat: Chat, raw: &str) {
    let (title, url) = match links::classify(raw) {
        LinkAction::ConfirmOpen(url) if chat.here(host) => (format!("Open a page on {}?", url.host_str().unwrap_or_default()), url),
        LinkAction::ConfirmMailto(url) => ("Write an email?".to_owned(), url),
        _ => return refuse(raw),
    };
    let options = nsh_base::alert_dialog().title(title).description(url.as_str().to_owned()).cancel("cancel", "Cancel").action("open", "Open");
    crate::confirm::ask(options, true, move |answer| {
        if answer.as_deref() == Some("open") {
            if !chat.here(host) {
                refuse(url.as_str());
            } else if url.scheme() == "mailto" {
                drop(open_url(url.as_str()));
            } else {
                host.open(url);
            }
        }
    });
}

fn spans<H: Host>(host: H, chat: Chat, spans: Vec<Span>) -> Text {
    text("").text_size(px(TEXT)).text_color(Theme::text()).selectable(true).children(spans.into_iter().map(move |s| {
        let shown = match &s.link {
            Some(url) => links::shown(&s.text, url),
            None => s.text.clone(),
        };
        let mut span = text(shown);
        if s.style.bold {
            span = span.font_weight(FontWeight::SEMIBOLD);
        }
        if s.style.italic {
            span = span.italic();
        }
        if s.style.strike {
            span = span.line_through();
        }
        if s.style.code {
            span = span.font_family("monospace");
        }
        match s.link {
            Some(url) => span.underline().text_color(Theme::accent_text()).on_press(move |_: &PressEvent| follow(host, chat, &url)).into_element(),
            None => span.into_element(),
        }
    }))
}

fn block<H: Host>(host: H, chat: Chat, block: Block) -> AnyElement {
    match block {
        Block::Heading { level, spans: s } => {
            spans(host, chat, s).text_size(px(if level <= 2 { TEXT_TITLE } else { TEXT })).font_weight(FontWeight::SEMIBOLD).into_element()
        }
        Block::Paragraph(s) => spans(host, chat, s).into_element(),
        Block::ListItem { depth, number, spans: s } => view()
            .flex_row()
            .gap_1()
            .pl(px(f32::from(depth.saturating_sub(1)) * 14.))
            .child(label(number.map_or_else(|| "•".to_owned(), |n| format!("{n}."))).text_color(Theme::muted))
            .child(spans(host, chat, s).flex_1().min_w(px(0.)))
            .into_element(),
        Block::Quote(s) => view().pl_2().border_l_1().border_color(Theme::hairline()).child(spans(host, chat, s).text_color(Theme::muted())).into_element(),
        Block::Code { code, .. } => code_block(code, "Copy Code").into_element(),
        Block::Rule => view().h(px(1.)).bg(Theme::separator()).into_element(),
    }
}

fn answer_view<H: Host>(host: H, chat: Chat, blocks: Vec<Block>) -> View {
    view().gap_2().children(blocks.into_iter().map(move |b| block(host, chat, b)))
}

/// An answer's links again as buttons, so the keyboard reaches each one (Tab, then Enter) and
/// opens it through the same confirmation as a press on the link.
fn link_list<H: Host>(host: H, chat: Chat, blocks: &[Block]) -> Option<View> {
    let links: Vec<(String, String)> = blocks
        .iter()
        .cloned()
        .flat_map(|block| match block {
            Block::Heading { spans, .. } | Block::Paragraph(spans) | Block::ListItem { spans, .. } | Block::Quote(spans) => spans,
            Block::Code { .. } | Block::Rule => Vec::new(),
        })
        .filter_map(|s| s.link.map(|url| (links::shown(&s.text, &url), url)))
        .collect();
    (!links.is_empty()).then(|| {
        view().gap_1().child(hint("Links")).children(links.into_iter().map(move |(shown, url)| pill(shown, move || follow(host, chat, &url)).into_element()))
    })
}

/// The tab picker: the space's other tabs the assistant may read; a sleeping one is listed but
/// cannot be chosen, since adding it would load its page.
fn tab_picker<H: Host>(host: H, open: Signal<bool>) -> View {
    let tabs = host.tabs();
    if tabs.is_empty() {
        return group().child(empty(icons::APP_WINDOW, "No other tab here can be added.", None));
    }
    group().children(tabs.into_iter().enumerate().map(move |(ix, t)| {
        if !t.awake {
            return list_row(ix, t.title, "Asleep; open it to add it").opacity(0.6).into_element();
        }
        let key = t.key;
        open_row(ix, t.title.clone(), "", format!("Add {}", t.title), move || {
            open.set(false);
            host.read_tab(key);
        })
        .into_element()
    }))
}

/// The chat panel: the conversation, attached pills as chips, what a send will carry with its
/// sizes, the question field and Send or Stop.
pub fn panel<H: Host>(host: H, chat: Chat, close: impl Fn() + Copy + 'static) -> AnyElement {
    view().flex_col().p_3().h_full().min_h(px(0.)).bg(Theme::panel()).child(chat_body(host, chat, Some(close))).into_element()
}

pub fn float() -> Vec<nsh_core::element::BoxShadow> {
    Theme::raise().into_iter().chain(Theme::elevation(8., 28.)).collect()
}

/// The panel on a card that paints its own background, as the desktop draws it beside the page.
pub fn card<H: Host>(host: H, chat: Chat, close: impl Fn() + Copy + 'static) -> AnyElement {
    view().flex_col().p_3().h_full().min_h(px(0.)).child(chat_body(host, chat, Some(close))).into_element()
}

fn all_commands<H: Host>(host: H) -> Vec<(String, String)> {
    let custom = host.origin().map(|o| host.with_store(|s| s.ai_commands(o.profile).unwrap_or_default())).unwrap_or_default();
    commands::all(&custom)
}

/// The profile's saved chats: a search, and each to open, rename or delete.
fn chat_list<H: Host>(host: H, chat: Chat, open: Signal<bool>) -> AnyElement {
    let rev = signal(0u64);
    let query = signal(String::new());
    let renaming: Signal<Option<(Id, String)>> = signal(None);
    let renamed = computed(move || renaming.with(|r| r.as_ref().map(|(id, _)| *id)));
    let error: Signal<Option<String>> = signal(None);
    dynamic(move || {
        rev.get();
        let profile = host.origin()?.profile;
        let titles = host.with_store(|s| s.chat_titles(profile).unwrap_or_default());
        if titles.is_empty() {
            return Some(group().child(empty(icons::HISTORY, "No saved chats yet. A chat is saved once it has an answer.", None)));
        }
        let rows = dynamic(move || {
            let shown = browser_core::assistant::find_chats(&titles, &query.get());
            if shown.is_empty() {
                return Some(group().child(empty(icons::SEARCH, "No chats match.", None)));
            }
            let now = browser_core::now();
            Some(group().children(shown.into_iter().enumerate().map(|(ix, c)| {
                let (id, title) = (c.id, c.title.clone());
                let (named, gone) = (title.clone(), title.clone());
                let when = host.with_store(|s| browser_core::library::ago(s, c.updated, now));
                open_row(ix, title.clone(), when, format!("Open {title}"), move || {
                    if chat.restore(host, id) {
                        open.set(false);
                    }
                })
                .child(row_action(icons::PENCIL, format!("Rename {}", c.title), move || {
                    error.set(None);
                    renaming.set(Some((id, named.clone())));
                }))
                .child(row_action(icons::TRASH, format!("Delete {}", c.title), move || {
                    confirm(format!("Delete {gone}?"), "The chat is removed from this profile.", "Delete", move || {
                        host.with_store(|s| s.delete_chat(profile, id).ok());
                        if chat.saved() == Some(id) {
                            chat.close();
                        }
                        rev.update(|r| *r += 1);
                    })
                }))
                .into_element()
            })))
        });
        let editor = dynamic(move || {
            let id = renamed.get()?;
            let save = move || {
                let title = renaming.with_untracked(|r| r.as_ref().map(|(_, t)| t.clone())).unwrap_or_default();
                match host.with_store(|s| s.rename_chat(profile, id, &title)) {
                    Ok(()) => {
                        renaming.set(None);
                        rev.update(|r| *r += 1);
                        chat.render();
                    }
                    Err(e) => error.set(Some(browser_core::assistant::rename_problem(&e))),
                }
            };
            Some(
                editor("Rename Chat")
                    .child(
                        field(
                            "Title",
                            move || renaming.with(|r| r.as_ref().map(|(_, t)| t.clone()).unwrap_or_default()),
                            move |v| renaming.update(|r| r.iter_mut().for_each(|(_, t)| *t = v.to_owned())),
                        )
                        .on_submit(move |_: &str| save()),
                    )
                    .child(dynamic(move || error.get().map(|e| hint(e).text_color(Theme::accent_text))))
                    .child(editor_actions(save, move || renaming.set(None))),
            )
        });
        Some(view().gap_2().child(signal_field("Search chats", query)).child(rows).child(editor))
    })
    .into_element()
}

/// The provider and its model, as Settings › Extensions & AI offers them.
fn model_picker<H: Host>(host: H, rev: Signal<u64>) -> View {
    rev.get();
    let bump = move || rev.update(|r| *r += 1);
    let provider = host.with_store(settings::provider);
    view().gap_1().child(providers(host, bump)).when(!settings::models(provider).is_empty(), |v| v.child(models(host, provider, bump)))
}

fn bubble_actions<H: Host>(host: H, chat: Chat, copy: Option<String>, last: bool) -> View {
    let insert = last && copy.is_some() && host.inserts();
    view()
        .flex_row()
        .gap_1()
        .children(copy.map(|text| row_action(icons::COPY, "Copy Answer", move || set_clipboard(text.clone())).into_element()))
        .when(last, |v| {
            v.child(row_action(icons::RELOAD, "Retry", move || chat.retry(host)))
                .child(row_action(icons::PENCIL, "Edit Question", move || chat.edit_last(host)))
        })
        .when(insert, |v| v.child(row_action(icons::FILE_DOWN, "Insert into Page", move || chat.insert_last(host))))
}

/// The chat's heading: its saved title, else its first question's first line, else "New Chat".
fn heading(saved: Option<&str>, first_question: Option<&str>) -> String {
    saved
        .or_else(|| first_question.and_then(|q| q.lines().map(str::trim).find(|l| !l.is_empty())))
        .filter(|t| !t.trim().is_empty())
        .map_or_else(|| "New Chat".to_owned(), str::to_owned)
}

/// What a send carries besides the question, on one line.
fn will_send_line(items: &[(String, usize)], total: usize) -> String {
    let each = items.iter().map(|(name, bytes)| format!("{name} · {}", size(*bytes))).collect::<Vec<_>>().join(", ");
    format!("Will send with your question ({}): {each}", size(total))
}

fn chip<H: Host>(host: H, chat: Chat, ix: usize, name: String) -> AnyElement {
    view()
        .flex_row()
        .items_center()
        .gap_1()
        .pl_3()
        .max_w(relative(1.))
        .rounded(px(Theme::radius_control(target_size())))
        .bg(Theme::control())
        .raised()
        .child(label(name.clone()).text_size(px(TEXT_SMALL)).number_of_lines(1_u32).flex_shrink(1.).min_w(px(0.)))
        .child(row_action(icons::CLOSE, format!("Remove {name}"), move || chat.apply(host, Event::RemovePill(ix))))
        .into_element()
}

/// The panel without its header, for a sheet that has its own.
pub fn body<H: Host>(host: H, chat: Chat) -> AnyElement {
    chat_body(host, chat, None::<fn()>)
}

fn chat_body<H: Host, C: Fn() + Copy + 'static>(host: H, chat: Chat, close: Option<C>) -> AnyElement {
    let notes_open = signal(false);
    let tabs_open = signal(false);
    let chats_open = signal(false);
    let model_open = signal(false);
    let model_rev = signal(0u64);
    let close_button = move || close.map(|close| row_action(icons::CLOSE, "Close Assistant", close));
    dynamic(move || {
        untracked(|| chat.open(host));
        let Some(chat_view) = chat.view.get() else {
            let here = host.origin().is_some_and(allowed);
            let top = view().flex_row().items_center().gap_2().child(label("Assistant").font_weight(FontWeight::SEMIBOLD).flex_1()).children(close_button());
            return Some(view().gap_2().child(top).child(empty(icons::SPARKLES, if here { OFF } else { NOT_HERE }, None)));
        };
        let (can_send, can_cancel) = (chat_view.can_send, chat_view.can_cancel);
        let last = chat_view.rows.len().saturating_sub(1);
        let asked = chat_view.rows.iter().any(|r| r.role == Role::You);
        let saved = chat.saved().and_then(|id| {
            let profile = host.origin()?.profile;
            host.with_store(|s| s.chat_titles(profile).ok()?.into_iter().find(|c| c.id == id).map(|c| c.title))
        });
        let title = heading(saved.as_deref(), chat_view.rows.iter().find(|r| r.role == Role::You).map(|r| r.text.as_str()));
        let model_chip = dynamic(move || {
            model_rev.get();
            let name = answers_with(host);
            Some(
                pressable(format!("Model: {name}"), move || model_open.update(|o| *o = !*o))
                    .flex_row()
                    .items_center()
                    .gap_1()
                    .flex_none()
                    .max_w(px(MODEL_CHIP_MAX))
                    .h(px(26.))
                    .px_2()
                    .rounded(px(Theme::radius_control(26.)))
                    .text_color(Theme::muted)
                    .child(text(name).text_size(px(TEXT_SMALL)).text_color(Theme::muted).number_of_lines(1_u32).flex_shrink(1.).min_w(px(0.)))
                    .child(icons::icon(if model_open.get() { icons::CHEVRON_DOWN } else { icons::CHEVRON_UP }, 10.)),
            )
        });
        let top = view()
            .flex_row()
            .items_center()
            .gap_1()
            .child(view().flex_1().min_w(px(0.)).child(label(title).font_weight(FontWeight::SEMIBOLD).number_of_lines(1_u32).px_1()))
            .child(row_action(icons::HISTORY, "Saved Chats", move || chats_open.update(|o| *o = !*o)).selected(move || chats_open.get()))
            .child(row_action(icons::SQUARE_PEN, "New Chat", move || {
                chats_open.set(false);
                chat.finish(host);
                chat.close();
            }))
            .children(close_button());
        let rows: Vec<AnyElement> = chat_view
            .rows
            .iter()
            .enumerate()
            .map(|(ix, row)| {
                if row.role == Role::You {
                    return view()
                        .self_end()
                        .max_w(relative(0.86))
                        .px_3()
                        .py_2()
                        .rounded(px(Theme::radius_group()))
                        .rounded_br(px(Theme::radius_small()))
                        .bg_linear(deg(180.))
                        .gradient_from(faded(Theme::accent(), 0.22))
                        .gradient_to(faded(Theme::accent(), 0.14))
                        .border_1()
                        .border_color(faded(Theme::accent(), 0.3))
                        .child(label(row.text.clone()).selectable(true))
                        .into_element();
                }
                let answer = view().gap_1().min_w(px(0.));
                let answer = if ix == last && row.streaming {
                    let base = row.text.clone();
                    answer
                        .child(dynamic(move || Some(answer_view(host, chat, ai::markdown::parse(&format!("{base}{}", chat.tail.get()))))))
                        .child(hint("Answering…"))
                } else {
                    {
                        let blocks = ai::markdown::parse(&row.text);
                        let links = link_list(host, chat, &blocks);
                        answer.child(answer_view(host, chat, blocks)).children(links)
                    }
                };
                let copy = (!row.streaming && !row.text.is_empty() && row.text != browser_core::assistant::FORGOTTEN).then(|| row.text.clone());
                let latest = ix == last && asked && !can_cancel;
                answer
                    .children(row.by.clone().map(|by| view().self_start().px_2().py(px(2.)).rounded_full().bg(Theme::hover).child(hint(by))))
                    .when(row.interrupted, |b| b.opacity(0.6).child(hint("Interrupted; not sent again.")))
                    .when(copy.is_some() || latest, |b| b.child(bubble_actions(host, chat, copy, latest).ml(px(-8.))))
                    .into_element()
            })
            .collect();
        let conversation = if rows.is_empty() {
            view()
                .items_center()
                .gap_3()
                .px_2()
                .py_6()
                .child(glowing_tile(icons::SPARKLES, 40., Theme::accent_text()))
                .child(label("Ask about the page or anything. Type / for a command.").text_color(Theme::muted).text_center())
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .justify_center()
                        .gap_2()
                        .children(commands::BUILT_IN.iter().map(|(name, template)| pill(*name, move || chat.send(host, template)).into_element())),
                )
        } else {
            view().gap_4().children(rows)
        };
        let chips: Vec<AnyElement> = chat_view.chips.iter().enumerate().map(|(ix, name)| chip(host, chat, ix, name.clone())).collect();
        let has_chips = !chips.is_empty();
        // Under the question field and quiet, as the desktop shows it.
        let will_send = (!chat_view.will_send.is_empty())
            .then(|| view().px_2().child(hint(will_send_line(&chat_view.will_send, chat_view.will_send_bytes)).text_color(Theme::faint)));
        let submit = move |_: &str| chat.submit(host);
        let history = untracked(|| chat.history_offered(host));
        let slash = dynamic(move || {
            let typed = chat.question.get();
            if !typed.trim_start().starts_with('/') || !can_send {
                return None;
            }
            let all = all_commands(host);
            let found = commands::slash_menu(&typed, &all);
            if found.is_empty() {
                return commands::slash(&typed, &all).is_none().then(|| group().child(empty(icons::COMMAND, "No command matches.", None)));
            }
            Some(group().children(found.into_iter().enumerate().map(|(row, ix)| {
                let (name, template) = all[ix].clone();
                open_row(row, format!("/{name}"), template, format!("Use {name}"), move || chat.question.set(format!("/{name} "))).into_element()
            })))
        });
        let ready = move || can_cancel || can_send && !chat.question.with(|q| q.trim().is_empty());
        let fill = move || if ready() { Theme::accent() } else { Theme::control() };
        let (glyph, name) = if can_cancel { (icons::SQUARE, "Stop") } else { (icons::ARROW_UP, "Send") };
        let browse = untracked(|| chat.browse_offered(host)) && can_send;
        let send = pressable(name, move || {
            if can_cancel {
                chat.stop(host)
            } else if ready() {
                chat.submit(host)
            }
        })
        // Assistive tools hear that there is nothing to send yet.
        .disabled(move || !ready())
        // A finger's 44-point target around the 28-point circle.
        .w(px(44.))
        .h(px(44.))
        .flex_none()
        .items_center()
        .justify_center()
        .child(
            view()
                .w(px(28.))
                .h(px(28.))
                .rounded(px(Theme::radius_control(28.)))
                .items_center()
                .justify_center()
                .bg(fill)
                .style_with(move |s| if ready() { s.shadow(vec![glow(Theme::accent())]) } else { s })
                .text_color(move || if ready() { Theme::accent_label() } else { Theme::faint() })
                .child(icons::icon(glyph, if can_cancel { 11. } else { 15. })),
        );
        let composer = view()
            .gap_1()
            .p_1()
            .rounded(px(Theme::radius_tile()))
            .sunken()
            .when(has_chips, |v| v.child(view().flex_row().flex_wrap().gap_1().p_1().children(chips)))
            .child(
                signal_field("Ask anything, or type / for commands", chat.question)
                    .multiline(true)
                    .min_h(px(56.))
                    .on_submit(submit)
                    .bg(Theme::clear())
                    .border_color(Theme::clear()),
            )
            .child(
                view()
                    .flex_row()
                    .items_end()
                    .gap_1()
                    .child(
                        view()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .gap_1()
                            .flex_1()
                            .min_w(px(0.))
                            .child(row_action(icons::FILE_TEXT, "Attach Page", move || host.read_page()))
                            .child(row_action(icons::APP_WINDOW, "Attach Tab", move || tabs_open.update(|o| *o = !*o)).selected(move || tabs_open.get()))
                            .child(row_action(icons::PENCIL, "Attach Note", move || notes_open.update(|o| *o = !*o)).selected(move || notes_open.get()))
                            .children(history.then(|| row_action(icons::HISTORY, browser_core::ai_features::ADD_HISTORY, move || chat.attach_history(host))))
                            .children(host.listens().then(|| voice_button(host, chat)))
                            .children(browse.then(|| row_action(icons::GLOBE, browse::BUTTON, move || chat.browse_for_me(host)))),
                    )
                    .child(view().flex_row().items_center().gap_1().h(px(44.)).child(model_chip).child(send)),
            );
        Some(
            view()
                .gap_2()
                .flex_1()
                .min_h(px(0.))
                .child(top)
                .child(dynamic(move || chats_open.get().then(|| chat_list(host, chat, chats_open))))
                .child(scroll().flex_1().keyboard_taps(KeyboardTaps::Handled).child(conversation.py_2()))
                .children(chat_view.notice.clone().map(|n| hint(n).text_color(Theme::accent_text)))
                .child(dynamic(move || tabs_open.get().then(|| tab_picker(host, tabs_open))))
                .child(dynamic(move || notes_open.get().then(|| notes(host, chat, notes_open))))
                .child(slash)
                .child(dynamic(move || model_open.get().then(|| model_picker(host, model_rev))))
                .child(dynamic(move || chat.voice_shown.get().map(voice_line)))
                .child(composer)
                .children(will_send),
        )
    })
    .into_element()
}

/// Hold to talk: the press starts listening, its end stops it. An activation without a touch
/// (VoiceOver, a key) starts listening and the next one stops it.
fn voice_button<H: Host>(host: H, chat: Chat) -> impl IntoElement {
    let on = move || matches!(chat.voice_shown.get(), Some(Ok(_)));
    row_action(icons::MIC, voice::HOLD, move || chat.voice_activate(host))
        .on_press_down(move || chat.voice_press(host))
        .on_press_up(move || chat.voice_lift(host))
        .style_with(move |s| if on() { s.bg(Theme::danger()).text_color(Theme::accent_label()) } else { s })
}

/// The recording indicator with the seconds left, or why the last press did not listen.
fn voice_line(shown: Result<u64, &'static str>) -> View {
    match shown {
        Ok(left) => view()
            .flex_row()
            .items_center()
            .gap_2()
            .px_2()
            .child(view().w(px(8.)).h(px(8.)).flex_none().rounded(px(4.)).bg(Theme::danger()))
            .child(hint(voice::LISTENING).flex_1())
            .child(hint(format!("{left} s"))),
        Err(notice) => view().px_2().child(hint(notice).text_color(Theme::accent_text)),
    }
}

fn notes<H: Host>(host: H, chat: Chat, open: Signal<bool>) -> View {
    let Some(origin) = host.origin() else { return view() };
    let saved = host.with_store(|s| s.notes(origin.profile).unwrap_or_default());
    if saved.is_empty() {
        return group().child(empty(icons::PENCIL, browser_core::notes::EMPTY, None));
    }
    group().children(saved.into_iter().enumerate().map(move |(ix, n)| {
        let name = browser_core::notes::title(&n);
        open_row(ix, name.clone(), "", format!("Add {name}"), move || {
            open.set(false);
            chat.attach_note(host, &n);
        })
        .into_element()
    }))
}

/// Clean Up with the assistant: sends `request`, checks the proposal against the tabs it named,
/// asks before anything moves and hands the checked groups to `apply`; `failed` gets the reason.
/// `here` (`sidebar::grouping_here`) tells whether the space it was asked in is still shown with
/// the assistant allowed, before the confirmation and again after it.
pub fn group_tabs<H: Host>(
    host: H,
    request: cleanup::ai::Request,
    here: impl Fn() -> bool + Copy + 'static,
    apply: impl FnOnce(HashSet<Id>, Vec<(String, Vec<Id>)>) + 'static,
    failed: impl FnOnce(String) + 'static,
) {
    let at = use_context::<crate::confirm::Confirmations>();
    propose(host, request, proposal, move |sent, groups| confirm_groups(at, sent, groups, here, apply), failed);
}

/// Tidy Tab Titles: sends `request`, checks the titles against the tabs it named, lists each
/// rename (`preview`, `sidebar::retitle_preview`) and hands them to `apply` once the user agrees;
/// `here` as for `group_tabs`.
pub fn tidy_titles<H: Host>(
    host: H,
    request: cleanup::ai::Request,
    here: impl Fn() -> bool + Copy + 'static,
    preview: impl FnOnce(&[(Id, String)]) -> Vec<(String, String)> + 'static,
    apply: impl FnOnce(Vec<(Id, String)>) + 'static,
    failed: impl FnOnce(String) + 'static,
) {
    let at = use_context::<crate::confirm::Confirmations>();
    let parse = |output: &str, sent: &HashSet<Id>| ai::titles::parse(output, sent).map_err(|e| format!("The assistant's answer was not usable titles: {e}"));
    propose(
        host,
        request,
        parse,
        move |_, renames| {
            if !here() {
                return;
            }
            let list = preview(&renames).into_iter().map(|(old, new)| format!("{old} → {new}")).collect::<Vec<_>>().join("\n");
            let options = nsh_base::alert_dialog()
                .title("Rename the pinned tabs?")
                .description(format!("{list}\nYou can undo this."))
                .cancel("cancel", "Cancel")
                .action("rename", "Rename")
                .close_on_escape(true);
            crate::confirm::ask_in(at, options, false, move |answer| {
                if answer.as_deref() == Some("rename") && here() {
                    apply(renames);
                }
            });
        },
        failed,
    );
}

/// Sends `request` with the tools-off provider and checks the answer with `parse` against the
/// tabs it was sent.
fn propose<H: Host, T: 'static>(
    host: H,
    request: cleanup::ai::Request,
    parse: impl FnOnce(&str, &HashSet<Id>) -> Result<T, String> + 'static,
    done: impl FnOnce(HashSet<Id>, T) + 'static,
    failed: impl FnOnce(String) + 'static,
) {
    let req = ai::Request { system: request.system.to_owned(), page: None, question: request.prompt.clone() };
    let output = std::rc::Rc::new(std::cell::RefCell::new(String::new()));
    let kept = output.clone();
    let cancel = Arc::new(AtomicBool::new(false));
    let stop = cancel.clone();
    let sent = request.sent;
    run(
        host,
        false,
        req,
        false,
        cancel,
        move |_, text| {
            let mut out = kept.borrow_mut();
            out.push_str(&text);
            if out.len() > ai::grouping::MAX_OUTPUT_BYTES {
                stop.store(true, Ordering::Relaxed);
            }
        },
        move |end| match end.and_then(|()| parse(&output.borrow(), &sent)) {
            Ok(proposal) => done(sent, proposal),
            Err(why) => failed(why),
        },
    );
}

fn proposal(output: &str, sent: &HashSet<Id>) -> Result<Vec<(String, Vec<Id>)>, String> {
    let groups = ai::grouping::parse(output, sent).map_err(|e| format!("The assistant's answer was not a usable grouping: {e}"))?;
    Ok(groups.into_iter().map(|g| (g.name, g.tab_ids)).collect())
}

fn confirm_groups(
    at: Option<crate::confirm::Confirmations>,
    sent: HashSet<Id>,
    groups: Vec<(String, Vec<Id>)>,
    here: impl Fn() -> bool + Copy + 'static,
    apply: impl FnOnce(HashSet<Id>, Vec<(String, Vec<Id>)>) + 'static,
) {
    if !here() {
        return;
    }
    let groups: Vec<(String, Vec<Id>)> = groups.into_iter().map(|(name, ids)| (name.chars().filter(|c| !store::is_invisible(*c)).collect(), ids)).collect();
    let names = groups.iter().map(|(name, ids)| format!("{name} ({})", ids.len())).collect::<Vec<_>>().join(", ");
    let options = nsh_base::alert_dialog()
        .title("Group tabs as the assistant suggests?")
        .description(format!("{names}. You can undo this."))
        .cancel("cancel", "Cancel")
        .action("group", "Group Tabs")
        .close_on_escape(true);
    crate::confirm::ask_in(at, options, false, move |answer| {
        if answer.as_deref() == Some("group") && here() {
            apply(sent, groups);
        }
    });
}

#[cfg(test)]
mod tests {
    use std::io::Read;
    use std::sync::Mutex;

    use ai::transport::Response;

    use super::*;

    #[derive(Default)]
    struct FakeSecrets(Mutex<Vec<(String, String)>>);

    impl FakeSecrets {
        fn claude() -> &'static Self {
            let account = Provider::ClaudeApi.key_account().unwrap();
            Box::leak(Box::new(Self(Mutex::new(vec![(account.into(), "test-key".into())]))))
        }
    }

    impl Secrets for FakeSecrets {
        fn get(&self, _: &str, account: &str) -> Result<Option<String>, AiError> {
            Ok(self.0.lock().unwrap().iter().find(|(a, _)| a == account).map(|(_, s)| s.clone()))
        }
        fn set(&self, service: &str, account: &str, secret: &str) -> Result<(), AiError> {
            self.delete(service, account)?;
            self.0.lock().unwrap().push((account.to_owned(), secret.to_owned()));
            Ok(())
        }
        fn delete(&self, _: &str, account: &str) -> Result<(), AiError> {
            self.0.lock().unwrap().retain(|(a, _)| a != account);
            Ok(())
        }
    }

    #[derive(Debug, Default)]
    struct FakeTransport(Mutex<Vec<(String, String)>>);

    impl Transport for FakeTransport {
        fn post<'a>(&self, url: &str, headers: &[(&str, &str)], body: &[u8], _: u64, _: &'a AtomicBool) -> Result<Response<'a>, AiError> {
            let key = headers
                .iter()
                .find_map(|(n, v)| match *n {
                    "x-api-key" => Some(*v),
                    "authorization" => v.strip_prefix("Bearer "),
                    _ => None,
                })
                .unwrap_or_default();
            self.0.lock().unwrap().push((url.to_owned(), format!("{key} {}", String::from_utf8_lossy(body))));
            let reply: &'static [u8] = if url.ends_with("/v1/messages") {
                b"data: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"Hi\"}}\n\ndata: {\"type\":\"message_stop\"}\n\n"
            } else if url.ends_with("/v1/responses") {
                b"data: {\"type\":\"response.output_text.delta\",\"delta\":\"Hi\"}\n\ndata: {\"type\":\"response.completed\"}\n\n"
            } else if url.ends_with("/api/show") {
                b"{}"
            } else {
                b"{\"message\":{\"content\":\"local\"},\"done\":true}\n"
            };
            Ok(Response { status: 200, body: Box::new(std::io::BufReader::new(reply.chain(&b""[..]))) })
        }
    }

    fn platform(secrets: &'static FakeSecrets, on_device: Option<(&'static dyn ai::LocalModel, &'static str)>) -> Platform {
        Platform { secrets, transport: || unreachable!(), keyring: "test", ollama_gap: None, on_device, link_preview: false }
    }

    fn ask(backend: &Backend, secrets: &'static FakeSecrets) -> (Result<String, AiError>, Vec<(String, String)>) {
        let (result, _, asked) = ask_on(backend, &platform(secrets, None), false);
        (result, asked)
    }

    fn ask_on(backend: &Backend, platform: &Platform, on_device: bool) -> (Result<String, AiError>, String, Vec<(String, String)>) {
        let transport = Arc::new(FakeTransport::default());
        let req = ai::Request { system: "s".into(), page: None, question: "q".into() };
        let (mut out, mut name) = (String::new(), String::new());
        let result = answer(backend, platform, transport.clone(), on_device, &req, &AtomicBool::new(false), &mut |m| match m {
            Msg::Model(n) => name = n,
            Msg::Text(t) => out.push_str(&t),
            Msg::End(_) => {}
        });
        let asked = transport.0.lock().unwrap().clone();
        (result.map(|()| out), name, asked)
    }

    struct Device;

    impl ai::LocalModel for Device {
        fn availability(&self) -> ai::Availability {
            ai::Availability::Available
        }
        fn respond(&self, _: &ai::Request, _: &AtomicBool, on_text: &mut dyn FnMut(&str), _: ai::local::Checked) -> Result<(), AiError> {
            on_text("device");
            Ok(())
        }
    }

    #[test]
    fn commands_answer_on_the_device_and_name_it_while_questions_go_where_chosen() {
        let secrets = FakeSecrets::claude();
        let with_device = platform(secrets, Some((&Device, "On-device")));
        let (out, name, asked) = ask_on(&Backend::Api(Provider::ClaudeApi, Some(settings::CLAUDE_MODELS[0].0.into())), &with_device, true);
        assert_eq!((out.unwrap().as_str(), name.as_str()), ("device", "On-device"));
        assert!(asked.is_empty(), "a command the device answers sends nothing");
        let (out, name, asked) = ask_on(&Backend::Api(Provider::ClaudeApi, Some(settings::CLAUDE_MODELS[0].0.into())), &with_device, false);
        assert_eq!((out.unwrap().as_str(), name.as_str(), asked.len()), ("Hi", "Claude API", 1));
        let (_, name, asked) = ask_on(&Backend::Ollama("llama3.2".into()), &with_device, true);
        assert_eq!(name, "Ollama on this computer (llama3.2)", "a local choice keeps its own model");
        assert!(asked.iter().all(|(url, _)| url.starts_with("http://127.0.0.1:11434/")));
    }

    #[test]
    fn the_cli_needs_a_chosen_path_and_sends_nothing_without_one() {
        let secrets: &'static FakeSecrets = Box::leak(Box::default());
        let (result, asked) = ask(&Backend::Cli(Provider::CodexCli, None, None, false), secrets);
        assert!(matches!(result, Err(AiError::Unavailable(ref m)) if m == settings::NO_CLI));
        assert!(asked.is_empty());
    }

    #[test]
    fn claude_needs_a_stored_key_and_sends_it_only_to_anthropic() {
        let secrets: &'static FakeSecrets = Box::leak(Box::default());
        let claude = Backend::Api(Provider::ClaudeApi, Some("claude-haiku-5-5".into()));
        let (result, asked) = ask(&claude, secrets);
        assert!(matches!(result, Err(AiError::Unavailable(ref m)) if m == NOT_CONNECTED));
        assert!(asked.is_empty(), "nothing is sent without a key");
        ai::secrets::store_token(secrets, Provider::ClaudeApi.key_account().unwrap(), &ApiToken::new("test-key".into())).unwrap();
        let (result, asked) = ask(&claude, secrets);
        assert_eq!(result.unwrap(), "Hi");
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].0, "https://api.anthropic.com/v1/messages");
        assert!(asked[0].1.starts_with("test-key ") && asked[0].1.contains("\"q\""));
        assert!(asked[0].1.contains("\"claude-haiku-5-5\""), "the chosen model answers");
    }

    #[test]
    fn openai_needs_its_own_key_and_sends_it_only_to_openai_storing_nothing() {
        let secrets = FakeSecrets::claude();
        let openai = Backend::Api(Provider::OpenAiApi, Some("gpt-6-luna".into()));
        let (result, asked) = ask(&openai, secrets);
        assert!(matches!(result, Err(AiError::Unavailable(ref m)) if m == NOT_CONNECTED));
        assert!(asked.is_empty(), "the Claude key never goes to OpenAI");
        ai::secrets::store_token(secrets, Provider::OpenAiApi.key_account().unwrap(), &ApiToken::new("openai-key".into())).unwrap();
        let (result, asked) = ask(&openai, secrets);
        assert_eq!(result.unwrap(), "Hi");
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].0, "https://api.openai.com/v1/responses");
        assert!(asked[0].1.starts_with("openai-key ") && asked[0].1.contains("\"store\":false") && asked[0].1.contains("\"gpt-6-luna\""));
        assert!(!asked[0].1.contains("\"tools\""));
    }

    #[test]
    fn ollama_answers_on_loopback_without_the_key() {
        let secrets = FakeSecrets::claude();
        let (result, asked) = ask(&Backend::Ollama("llama3.2".into()), secrets);
        assert_eq!(result.unwrap(), "local");
        assert!(asked.iter().all(|(url, body)| url.starts_with("http://127.0.0.1:11434/") && !body.contains("test-key")));
        assert!(asked.iter().any(|(url, _)| url.ends_with("/api/chat")));
    }

    #[test]
    fn a_frame_takes_every_chunk_so_far_as_one() {
        let (tx, rx) = mpsc::channel();
        assert_eq!(drain(&rx), (None, String::new(), None));
        tx.send(Msg::Model("M".into())).unwrap();
        for t in ["a", "b", "c"] {
            tx.send(Msg::Text(t.into())).unwrap();
        }
        assert_eq!(drain(&rx), (Some("M".into()), "abc".into(), None));
        tx.send(Msg::Text("d".into())).unwrap();
        tx.send(Msg::End(Ok(()))).unwrap();
        assert_eq!(drain(&rx), (None, "d".into(), Some(Ok(()))));
        drop(tx);
        assert!(matches!(drain(&rx), (None, t, Some(Err(_))) if t.is_empty()), "a thread that died ends the request");
    }

    #[test]
    fn a_grouping_answer_is_checked_against_the_tabs_sent() {
        let sent: HashSet<Id> = [1, 2, 3].into();
        assert_eq!(proposal("{\"groups\":[{\"name\":\"News\",\"tab_ids\":[1,3]}]}", &sent).unwrap(), [("News".to_owned(), vec![1, 3])]);
        assert!(proposal("{\"groups\":[{\"name\":\"News\",\"tab_ids\":[1,9]}]}", &sent).is_err());
        assert!(proposal("not json", &sent).is_err());
    }

    thread_local! {
        static STORE: Store = Store::open_in_memory().unwrap();
        static SHOWN: std::cell::Cell<Option<Origin>> = const { std::cell::Cell::new(None) };
        static LISTENS: std::cell::Cell<(u32, u32)> = const { std::cell::Cell::new((0, 0)) };
        static STEPS: std::cell::RefCell<Vec<BrowseStep>> = const { std::cell::RefCell::new(Vec::new()) };
        static INSERTED: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
    }

    #[derive(Clone, Copy)]
    struct Window;

    static NO_KEYS: FakeSecrets = FakeSecrets(Mutex::new(Vec::new()));
    static NO_NETWORK: Platform = Platform {
        secrets: &NO_KEYS,
        transport: || unreachable!(),
        keyring: "test",
        ollama_gap: Some("no network in tests"),
        on_device: None,
        link_preview: false,
    };

    impl Host for Window {
        fn platform(self) -> &'static Platform {
            &NO_NETWORK
        }
        fn with_store<R>(self, f: impl FnOnce(&Store) -> R) -> R {
            STORE.with(f)
        }
        fn origin(self) -> Option<Origin> {
            SHOWN.get()
        }
        fn level_of(self, _: &Url) -> ShieldLevel {
            ShieldLevel::Standard
        }
        fn level_in(self, _: Id, _: &Url) -> ShieldLevel {
            ShieldLevel::Standard
        }
        fn read_page(self) {}
        fn tabs(self) -> Vec<TabChoice> {
            Vec::new()
        }
        fn read_tab(self, _: TabKey) {}
        fn open(self, _: Url) {}
        fn changed(self) {}
        fn listen(self) {
            LISTENS.set((LISTENS.get().0 + 1, LISTENS.get().1));
        }
        fn stop_listening(self) {
            LISTENS.set((LISTENS.get().0, LISTENS.get().1 + 1));
        }
        fn search(self) -> (&'static Engine, ShieldLevel) {
            (&browser_core::command::ENGINES[0], ShieldLevel::Standard)
        }
        fn browse(self, step: BrowseStep) {
            STEPS.with_borrow_mut(|s| s.push(step));
        }
        fn insert(self, text: String) {
            INSERTED.with_borrow_mut(|i| i.push(text));
        }
    }

    #[test]
    fn a_tap_does_not_undo_itself_and_an_assistive_activation_toggles() {
        let work = STORE.with(|s| s.create_profile("voice", "voice", false).and_then(|p| s.set_profile_ai(p.id, true).map(|()| p.id)).unwrap());
        let runtime = nsh_core::element::Runtime::default();
        let _entered = runtime.enter();
        let shown = Origin { profile: work, kind: ProfileKind::Normal, level: ShieldLevel::Standard };
        SHOWN.set(Some(shown));
        LISTENS.set((0, 0));
        let chat = Chat::new();

        chat.voice_press(Window);
        chat.voice_heard(Heard::Denied);
        chat.voice_lift(Window);
        chat.voice_activate(Window);
        assert_eq!(LISTENS.get(), (1, 0), "the onPress that ends a touch starts nothing, even once the press has ended");

        chat.voice_activate(Window);
        assert_eq!(LISTENS.get(), (2, 0));
        assert_eq!(chat.voice_shown.get_untracked(), Some(Ok(MAX_LISTEN.as_secs())), "the same indicator shows");
        chat.voice_heard(Heard::Text("hello".into()));
        chat.voice_activate(Window);
        assert_eq!(LISTENS.get(), (2, 1), "the next activation stops it");
        chat.voice_heard(Heard::Ended);
        assert_eq!(chat.question.get_untracked(), "hello");

        SHOWN.set(Some(Origin { kind: ProfileKind::Private, ..shown }));
        chat.voice_activate(Window);
        assert_eq!(LISTENS.get(), (2, 1), "never in a private space");
        assert_eq!(chat.voice_shown.get_untracked(), Some(Err(NOT_HERE)));
        chat.voice_notice_at.replace(Instant::now().checked_sub(NOTICE_TIME));
        chat.voice_tick(Window);
        assert_eq!(chat.voice_shown.get_untracked(), None, "a notice goes after a while");
        SHOWN.set(None);
    }

    #[test]
    fn browse_for_me_drives_one_hidden_view_and_closes_it_when_the_run_ends() {
        let runtime = nsh_core::element::Runtime::default();
        let _entered = runtime.enter();
        let profile = STORE.with(|s| s.create_profile("b", "b", false).and_then(|p| s.set_profile_ai(p.id, true).map(|()| p.id)).unwrap());
        SHOWN.set(Some(Origin { profile, kind: ProfileKind::Normal, level: ShieldLevel::Standard }));
        let steps = || -> Vec<BrowseStep> { STEPS.with_borrow_mut(std::mem::take) };
        let chat = Chat::new();
        assert!(chat.open(Window));
        assert!(!chat.browse_offered(Window), "off by default");
        assert!(STORE.with(|s| AiFeature::Browse.set(s, profile, true)));
        assert!(chat.browse_offered(Window));
        chat.question.set("tides".into());
        chat.browse_for_me(Window);
        let [BrowseStep::Load { run, url }] = <[BrowseStep; 1]>::try_from(steps()).unwrap() else { panic!("one load") };
        assert_eq!(url.as_str(), "https://duckduckgo.com/?q=tides");
        assert!(chat.question.get_untracked().is_empty());
        assert!(chat.view.get_untracked().is_some_and(|v| v.can_cancel && !v.can_send));
        assert!(chat.browse_script(Window, run + 1, &url).is_none());
        assert_eq!(steps(), [BrowseStep::Close { run: run + 1 }], "a stale view closes");
        assert!(chat.browse_script(Window, run, &url).is_some());
        chat.browse_answered(Window, run, &url, "DuckDuckGo", "");
        assert_eq!(steps(), [BrowseStep::Close { run }]);
        assert_eq!(chat.view.get_untracked().and_then(|v| v.notice).as_deref(), Some(browse::NO_RESULTS));
        chat.question.set("again".into());
        chat.browse_for_me(Window);
        let [BrowseStep::Load { run, .. }] = <[BrowseStep; 1]>::try_from(steps()).unwrap() else { panic!("one load") };
        chat.stop(Window);
        assert_eq!(steps(), [BrowseStep::Close { run }]);
        assert!(chat.view.get_untracked().is_some_and(|v| v.can_send));
    }

    #[test]
    fn the_chat_ends_once_the_window_shows_another_profile_or_a_space_it_may_not_see() {
        let profile = |name| STORE.with(|s| s.create_profile(name, name, false).and_then(|p| s.set_profile_ai(p.id, true).map(|()| p.id)).unwrap());
        let runtime = nsh_core::element::Runtime::default();
        let _entered = runtime.enter();
        let (work, home) = (profile("work"), profile("home"));
        let show = |profile, kind, level| SHOWN.set(Some(Origin { profile, kind, level }));
        let chat = Chat::new();
        let note = |chat: Chat| chat.attach(Window, SHOWN.get().unwrap(), Pill::Note(1, "n".into()));
        let attached = |chat: Chat| chat.view.get_untracked().is_some_and(|v| !v.chips.is_empty());

        show(work, ProfileKind::Normal, ShieldLevel::Standard);
        assert!(chat.open(Window));
        note(chat);
        chat.sync(Window);
        assert!(attached(chat), "the same profile keeps its conversation");

        show(work, ProfileKind::Private, ShieldLevel::Standard);
        chat.sync(Window);
        assert!(chat.view.get_untracked().is_none() && !chat.open(Window), "a private space ends the chat and opens none");

        show(work, ProfileKind::Normal, ShieldLevel::Standard);
        assert!(chat.open(Window) && !attached(chat), "back in the profile the chat starts empty");
        note(chat);
        show(home, ProfileKind::Normal, ShieldLevel::Standard);
        assert!(!chat.here(Window), "another profile's space ends the chat, so its links are refused");
        assert!(chat.open(Window) && !attached(chat), "the other profile gets a chat of its own");

        show(home, ProfileKind::Normal, ShieldLevel::Lockdown);
        assert!(!chat.here(Window), "a Lockdown page ends the chat");
        show(home, ProfileKind::Normal, ShieldLevel::Standard);
        assert!(chat.open(Window));
        STORE.with(|s| s.set_profile_ai(home, false).unwrap());
        forget_chats();
        assert!(!chat.here(Window), "AI turned off ends the chat");
        SHOWN.set(None);
        assert!(!chat.open(Window));
    }

    #[test]
    fn a_selection_command_sends_only_when_its_selection_was_attached() {
        let work = STORE.with(|s| s.create_profile("sel", "sel", false).and_then(|p| s.set_profile_ai(p.id, true).map(|()| p.id)).unwrap());
        let runtime = nsh_core::element::Runtime::default();
        let _entered = runtime.enter();
        let shown = Origin { profile: work, kind: ProfileKind::Normal, level: ShieldLevel::Standard };
        SHOWN.set(Some(shown));
        let chat = Chat::new();
        assert!(chat.open(Window));
        chat.attach(Window, shown, Pill::Note(1, "n".into()));
        let locked = Origin { level: ShieldLevel::Lockdown, ..shown };
        chat.ask_selection(Window, locked, Pill::Selection { url: "https://bank.test/".into(), text: "secret".into() }, Some("Explain"));
        let view = chat.view.get_untracked().unwrap();
        assert!(view.notice.is_some() && view.rows.is_empty() && !view.can_cancel, "a refused selection sends nothing, not even the note");
        SHOWN.set(None);
    }

    #[test]
    fn a_page_command_sends_nothing_for_a_page_the_assistant_may_not_see() {
        let work = STORE.with(|s| s.create_profile("pinch", "pinch", false).and_then(|p| s.set_profile_ai(p.id, true).map(|()| p.id)).unwrap());
        let runtime = nsh_core::element::Runtime::default();
        let _entered = runtime.enter();
        let shown = Origin { profile: work, kind: ProfileKind::Normal, level: ShieldLevel::Standard };
        SHOWN.set(Some(shown));
        let chat = Chat::new();
        assert!(chat.open(Window));
        let page = |text: &str| Pill::Page { url: "https://news.test/a".into(), title: "A".into(), text: text.into() };
        chat.attach(Window, shown, Pill::Note(1, "n".into()));
        chat.offer_page(Window, Origin { level: ShieldLevel::Lockdown, ..shown }, page("locked"), commands::SUMMARIZE);
        let view = chat.view.get_untracked().unwrap();
        assert!(view.notice.is_some() && view.rows.is_empty() && !view.can_cancel, "a Lockdown page sends nothing, not even the note");
        chat.offer_page(Window, Origin { kind: ProfileKind::Private, ..shown }, page("private"), commands::SUMMARIZE);
        assert!(chat.view.get_untracked().unwrap().rows.is_empty(), "nor does a private space's");
        assert!(chat.question.get_untracked().is_empty(), "and neither offers the command");
        SHOWN.set(None);
    }

    #[test]
    fn a_page_command_attaches_the_page_and_waits_for_send() {
        let work = STORE.with(|s| s.create_profile("pinch2", "pinch2", false).and_then(|p| s.set_profile_ai(p.id, true).map(|()| p.id)).unwrap());
        let runtime = nsh_core::element::Runtime::default();
        let _entered = runtime.enter();
        let shown = Origin { profile: work, kind: ProfileKind::Normal, level: ShieldLevel::Standard };
        let page = || Pill::Page { url: "https://news.test/a".into(), title: "A".into(), text: "body".into() };
        let chat = Chat::new();
        SHOWN.set(Some(shown));
        assert!(chat.open(Window));
        chat.offer_page(Window, shown, page(), "No such command");
        assert!(chat.question.get_untracked().is_empty(), "an unknown command only attaches");
        chat.offer_page(Window, shown, page(), commands::SUMMARIZE);
        let view = chat.view.get_untracked().unwrap();
        assert_eq!(view.chips.len(), 1, "the same page is attached once");
        assert!(view.rows.is_empty() && !view.can_cancel, "nothing is sent before Send");
        assert_eq!(chat.question.get_untracked(), "/Summarize ");
        chat.question.set("my draft".into());
        chat.offer_page(Window, shown, page(), commands::SUMMARIZE);
        assert_eq!(chat.question.get_untracked(), "my draft", "a draft is kept");
        SHOWN.set(None);
    }

    #[test]
    fn summarise_starts_nothing_where_it_is_not_offered_or_the_chat_holds_unsent_pills() {
        let work = STORE.with(|s| s.create_profile("peek", "peek", false).and_then(|p| s.set_profile_ai(p.id, true).map(|()| p.id)).unwrap());
        let runtime = nsh_core::element::Runtime::default();
        let _entered = runtime.enter();
        let shown = Origin { profile: work, kind: ProfileKind::Normal, level: ShieldLevel::Standard };
        let page = |url: &str| Pill::Page { url: url.into(), title: "A".into(), text: "body".into() };
        let chat = Chat::new();
        SHOWN.set(Some(shown));
        let not_here = Err(browser_core::assistant::NOT_HERE);
        assert_eq!(chat.summarise(Window, shown, page("https://news.test/a")), not_here, "off until its switch is on");
        assert!(STORE.with(|s| AiFeature::Summary.set(s, work, true)));
        assert_eq!(chat.summarise(Window, shown, page("http://192.168.1.2/")), not_here, "never a home-network page");
        assert_eq!(chat.summarise(Window, Origin { level: ShieldLevel::Lockdown, ..shown }, page("https://news.test/a")), not_here, "nor a Lockdown one");
        SHOWN.set(Some(Origin { kind: ProfileKind::Private, ..shown }));
        assert_eq!(chat.summarise(Window, shown, page("https://news.test/a")), not_here, "nor where the window's chat may not start");
        SHOWN.set(Some(shown));
        assert!(chat.view.get_untracked().is_none_or(|v| v.chips.is_empty() && v.rows.is_empty()), "a refusal attaches nothing");
        assert!(chat.open(Window));
        chat.attach(Window, shown, page("https://news.test/b"));
        assert_eq!(chat.summarise(Window, shown, page("https://news.test/a")), Err(browser_core::assistant::SUMMARY_ATTACHED));
        assert_eq!(chat.view.get_untracked().unwrap().chips.len(), 1, "what the user attached stays as it was");
        SHOWN.set(None);
    }

    #[test]
    fn summarise_sends_the_page_alone_in_a_new_chat_that_keeps_the_typed_question_and_is_never_saved() {
        let work = STORE.with(|s| {
            let p = s.create_profile("peek2", "peek2", false).unwrap().id;
            s.set_profile_ai(p, true).unwrap();
            assert!(AiFeature::Summary.set(s, p, true) && settings::set_provider(s, Provider::Ollama));
            p
        });
        let runtime = nsh_core::element::Runtime::default();
        let _entered = runtime.enter();
        let shown = Origin { profile: work, kind: ProfileKind::Normal, level: ShieldLevel::Standard };
        let page = |url: &str| Pill::Page { url: url.into(), title: "A".into(), text: "body".into() };
        let chat = Chat::new();
        SHOWN.set(Some(shown));
        assert!(chat.open(Window));
        chat.question.set("first".into());
        chat.send(Window, ASK);
        let asked = chat.saved();
        assert!(asked.is_some() && chat.view.get_untracked().is_some_and(|v| !v.rows.is_empty()), "a chat with a turn");
        chat.question.set("my draft".into());
        assert_eq!(chat.summarise(Window, shown, page("https://news.test/a")), Ok(()));
        let view = chat.view.get_untracked().unwrap();
        assert_eq!(view.chips, ["Page 1: A"], "the chat holds only the page");
        assert!(view.rows.len() == 1 && view.rows[0].text.starts_with("Summarize Page 1"), "and sent Summarize on it: {view:?}");
        assert_eq!(chat.saved(), None, "which is never saved");
        assert_eq!(chat.question.get_untracked(), "my draft", "the typed question stays");
        assert!(STORE.with(|s| s.chat(work, asked.unwrap()).unwrap().is_some()), "the chat in use stays saved");
        SHOWN.set(None);
    }

    #[test]
    fn command_drafts_save_checked_and_unique() {
        let store = Store::open_in_memory().unwrap();
        let profile = store.create_profile("cmd", "cmd", false).unwrap().id;
        let draft = |was, name: &str, template: &str| CommandDraft { was, name: name.into(), template: template.into() };
        let custom = || store.ai_commands(profile).unwrap();
        assert!(draft(None, " ", "x").save(&store, profile, &[]).is_err());
        assert!(draft(None, "Tone", "  ").save(&store, profile, &[]).is_err());
        assert!(draft(None, "Tone", &"a".repeat(store::MAX_AI_TEMPLATE + 1)).save(&store, profile, &[]).is_err());
        assert!(draft(None, "summarize", "x").save(&store, profile, &[]).is_err(), "a built-in name is taken");
        assert_eq!(draft(None, " Tone ", "Rewrite {selection} kindly. {question}").save(&store, profile, &[]), Ok(()));
        assert_eq!(custom()[0].name, "Tone");
        assert!(draft(None, "TONE", "y").save(&store, profile, &custom()).is_err(), "a custom name is taken");
        let id = custom()[0].id;
        assert_eq!(draft(Some(id), "Tone", "Kinder: {selection}").save(&store, profile, &custom()), Ok(()), "an edit keeps its own name");
        assert_eq!(custom().iter().map(|c| (c.name.as_str(), c.template.as_str())).collect::<Vec<_>>(), [("Tone", "Kinder: {selection}")]);
    }

    #[test]
    fn a_chat_is_saved_when_its_answer_ends_and_restored_by_id() {
        let work = STORE.with(|s| s.create_profile("saved", "saved", false).and_then(|p| s.set_profile_ai(p.id, true).map(|()| p.id)).unwrap());
        let runtime = nsh_core::element::Runtime::default();
        let _entered = runtime.enter();
        let shown = Origin { profile: work, kind: ProfileKind::Normal, level: ShieldLevel::Standard };
        SHOWN.set(Some(shown));
        let chat = Chat::new();
        assert!(chat.open(Window));
        let effects = chat.session.with(|s| s.as_mut().unwrap().1.send("Hi?", ASK, 0, shown, true, |_| ShieldLevel::Standard));
        let Some(Effect::Start { id, .. }) = effects.into_iter().find(|e| matches!(e, Effect::Start { .. })) else { panic!("no request") };
        chat.apply(Window, Event::Chunk { id, text: "Hello".into() });
        chat.apply(Window, Event::Done { id });
        chat.save(Window);
        let saved = chat.saved().expect("saved once the answer ended");
        assert_eq!(STORE.with(|s| s.chat_titles(work).unwrap()).iter().map(|c| c.title.as_str()).collect::<Vec<_>>(), ["Hi?"]);
        assert!(chat.restore(Window, saved));
        assert_eq!(chat.view.get_untracked().unwrap().rows.len(), 2, "the saved turns come back");
        assert!(!chat.restore(Window, saved + 1000), "no such chat");
        SHOWN.set(Some(Origin { kind: ProfileKind::Private, ..shown }));
        assert!(!chat.restore(Window, saved), "never in a private space");
        SHOWN.set(Some(shown));
        chat.edit_last(Window);
        assert_eq!(chat.question.get_untracked(), "Hi?");
        assert!(chat.view.get_untracked().unwrap().rows.is_empty());
        assert!(!chat.restore(Window, saved), "a chat whose only question was taken back is deleted");
        SHOWN.set(None);
    }

    #[test]
    fn insert_into_page_types_the_last_answer_only_where_the_chat_belongs() {
        let (work, home) = STORE.with(|s| {
            let on = |name| s.create_profile(name, name, false).and_then(|p| s.set_profile_ai(p.id, true).map(|()| p.id)).unwrap();
            (on("ins"), on("ins-home"))
        });
        let runtime = nsh_core::element::Runtime::default();
        let _entered = runtime.enter();
        let shown = Origin { profile: work, kind: ProfileKind::Normal, level: ShieldLevel::Standard };
        SHOWN.set(Some(shown));
        let chat = Chat::new();
        assert!(chat.open(Window));
        let effects = chat.session.with(|s| s.as_mut().unwrap().1.send("Hi?", ASK, 0, shown, true, |_| ShieldLevel::Standard));
        let Some(Effect::Start { id, .. }) = effects.into_iter().find(|e| matches!(e, Effect::Start { .. })) else { panic!("no request") };
        chat.apply(Window, Event::Chunk { id, text: "Hello".into() });
        chat.insert_last(Window);
        assert!(INSERTED.with_borrow(Vec::is_empty), "nothing while the answer streams");
        chat.apply(Window, Event::Done { id });
        chat.insert_last(Window);
        assert_eq!(INSERTED.take(), ["Hello"]);

        STORE.with(|s| s.set_profile_ai(work, false).unwrap());
        chat.insert_last(Window);
        assert!(INSERTED.with_borrow(Vec::is_empty), "never while the profile's AI switch is off");
        STORE.with(|s| s.set_profile_ai(work, true).unwrap());
        chat.insert_last(Window);
        assert_eq!(INSERTED.take(), ["Hello"]);

        SHOWN.set(Some(Origin { level: ShieldLevel::Lockdown, ..shown }));
        chat.insert_last(Window);
        assert!(INSERTED.with_borrow(Vec::is_empty), "never into a Lockdown page");

        SHOWN.set(Some(shown));
        let chat = Chat::new();
        assert!(chat.open(Window));
        let effects = chat.session.with(|s| s.as_mut().unwrap().1.send("Hi?", ASK, 0, shown, true, |_| ShieldLevel::Standard));
        let Some(Effect::Start { id, .. }) = effects.into_iter().find(|e| matches!(e, Effect::Start { .. })) else { panic!("no request") };
        chat.apply(Window, Event::Chunk { id, text: "Hello".into() });
        chat.apply(Window, Event::Done { id });
        SHOWN.set(Some(Origin { profile: home, ..shown }));
        chat.insert_last(Window);
        assert!(INSERTED.with_borrow(Vec::is_empty), "never into another profile's page");
        SHOWN.set(None);
    }

    #[test]
    fn deleting_a_profiles_chats_forgets_only_its_chats() {
        let at = FORGOTTEN.get();
        forget_chats_of(7);
        assert!(forgotten(at, 7));
        assert!(!forgotten(at, 8), "another profile's chat stays");
        let later = FORGOTTEN.get();
        assert!(!forgotten(later, 7), "nothing since");
        forget_chats();
        forget_chats_of(9);
        assert!(forgotten(later, 8), "a forget of every chat came between");
    }

    #[test]
    fn the_heading_is_the_saved_title_then_the_first_question_then_new_chat() {
        assert_eq!(heading(Some("Trip"), Some("Where to?")), "Trip");
        assert_eq!(heading(None, Some("\n  Where to?\nmore")), "Where to?");
        assert_eq!(heading(Some(" "), None), "New Chat");
        assert_eq!(heading(None, Some("   ")), "New Chat");
    }

    #[test]
    fn what_a_send_carries_reads_on_one_line() {
        assert_eq!(
            will_send_line(&[("Page 1: News".into(), 2048), ("Note".into(), 12)], 2060),
            "Will send with your question (3 KB): Page 1: News · 2 KB, Note · 12 bytes"
        );
    }

    #[test]
    fn sizes_read_as_bytes_or_kilobytes() {
        assert_eq!(size(512), "512 bytes");
        assert_eq!(size(1025), "2 KB");
    }
}
