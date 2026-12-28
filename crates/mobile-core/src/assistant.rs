// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The assistant's chat for a shell that draws `parts`. `browser_core::assistant` decides what a
//! request carries; here a provider runs on a thread of its own and its answer comes back through
//! `Shell::run_jobs`. Everything is sent by a command of the user's, never by a state change.

mod browse;
mod parts;
mod propose;
#[cfg(test)]
mod tests;
mod voice;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use ai::local::Model;
use ai::{AiError, ClaudeApi, LocalModel, OpenAiApi, Secrets, Transport};
use browser_core::Core;
use browser_core::ai_features::{self, AiFeature};
use browser_core::assistant::links::{self, LinkAction};
use browser_core::assistant::settings::{self, Provider};
use browser_core::assistant::{self as chat, ASK, ChatView, Effect as Step, Event, NOT_CONNECTED, NOT_HERE, Origin, Pill, Role, Session as Talk, commands};
use browser_core::haptics::Event as Haptic;
use browser_core::snippets::NO_ANSWER_INSERT;
use browser_core::tabs::TabKey;
use browser_core::text::bounded_url;
use browser_core::toast::Tone;
use serde_json::{Value, json};
use shield::ShieldLevel;
use store::Id;
use url::Url;

use crate::clock::Change;
use crate::data::Platform;
use crate::device::Device;
use crate::session::{Out, Session, haptic, key_of, show};
use crate::shell::{Effect, Shell};

pub(crate) use browse::VIEW;
pub(crate) use parts::{answer, offered, parts, tab_acts};

pub const OFF: &str = "Turn on the assistant for this profile in Settings › AI.";
const FRAME: Duration = Duration::from_millis(33);

/// What lies between the conversation and the question field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pane {
    Chats,
    Tabs,
    Notes,
    Model,
}

impl Pane {
    fn named(id: &str) -> Option<Pane> {
        [Pane::Chats, Pane::Tabs, Pane::Notes, Pane::Model].into_iter().find(|p| p.id() == id)
    }

    fn id(self) -> &'static str {
        match self {
            Pane::Chats => "chats",
            Pane::Tabs => "tabs",
            Pane::Notes => "notes",
            Pane::Model => "model",
        }
    }
}

struct Rename {
    id: Id,
    title: String,
    error: Option<String>,
}

struct Running {
    ticket: u64,
    id: u64,
    cancel: Arc<AtomicBool>,
}

/// The window's one chat. Its conversation outlives the panel, which `open` says is shown.
pub(crate) struct Chat<D> {
    pub(crate) open: bool,
    talk: Option<Talk>,
    running: Option<Running>,
    view: Option<ChatView>,
    /// `view`'s rows as the panel draws them.
    rows: Vec<Value>,
    /// The answer that streams, as far as it came.
    answer: String,
    question: String,
    /// Rises when the question changes other than by typing.
    placed: u64,
    /// Whether the user is to go on typing where it was placed.
    typing: bool,
    pane: Option<Pane>,
    search: String,
    rename: Option<Rename>,
    run: Option<browse::Run<D>>,
    asking: Option<propose::Asking>,
    pub(crate) proposal: Option<propose::Proposal>,
    tickets: u64,
    listener: voice::Listener,
}

impl<D> Default for Chat<D> {
    fn default() -> Self {
        Chat {
            open: false,
            talk: None,
            running: None,
            view: None,
            rows: Vec::new(),
            answer: String::new(),
            question: String::new(),
            placed: 0,
            typing: false,
            pane: None,
            search: String::new(),
            rename: None,
            run: None,
            asking: None,
            proposal: None,
            tickets: 0,
            listener: voice::Listener::default(),
        }
    }
}

impl<D> Chat<D> {
    fn ticket(&mut self) -> u64 {
        self.tickets += 1;
        self.tickets
    }

    fn place(&mut self, question: String) {
        self.typing = !question.is_empty();
        self.question = question;
        self.placed += 1;
    }

    /// Drops the conversation and stops what runs for it.
    fn end(&mut self) {
        if let Some(running) = self.running.take() {
            running.cancel.store(true, Ordering::Relaxed);
        }
        (self.run, self.talk, self.rename) = (None, None, None);
        self.search.clear();
        self.place(String::new());
        self.render();
    }

    fn render(&mut self) {
        self.view = self.talk.as_ref().map(chat::view);
        let rows = self.view.as_ref().map_or(&[][..], |v| &v.rows);
        self.answer = rows.last().filter(|r| r.streaming).map(|r| r.text.clone()).unwrap_or_default();
        self.rows = rows.iter().enumerate().map(|(ix, row)| parts::row(ix, row)).collect();
    }

    fn busy(&self) -> bool {
        self.view.as_ref().is_some_and(|v| v.can_cancel)
    }

    fn can_send(&self) -> bool {
        self.view.as_ref().is_some_and(|v| v.can_send)
    }
}

enum Msg {
    Model(String),
    Text(String),
    End(Result<(), String>),
}

/// What a provider said in one frame: its model's name, its text and how it ended.
#[derive(Debug, Default, PartialEq)]
struct Heard {
    model: Option<String>,
    text: String,
    end: Option<Result<(), String>>,
}

impl Heard {
    fn stopped() -> Msg {
        Msg::End(Err("the request stopped".into()))
    }

    fn take(&mut self, msg: Msg) {
        match msg {
            Msg::Model(model) => self.model = Some(model),
            Msg::Text(text) => self.text.push_str(&text),
            Msg::End(end) => self.end = Some(end),
        }
    }

    /// Waits for the next word and gives every one that came within the frame after it as one.
    fn next(rx: &mpsc::Receiver<Msg>) -> Heard {
        let mut heard = Heard::default();
        heard.take(rx.recv().unwrap_or_else(|_| Self::stopped()));
        if heard.end.is_none() {
            std::thread::sleep(FRAME);
        }
        while heard.end.is_none() {
            match rx.try_recv() {
                Ok(msg) => heard.take(msg),
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => heard.take(Self::stopped()),
            }
        }
        heard
    }
}

/// Blocks on the network: call off the shell's thread.
fn ask(
    (provider, model): (Provider, Option<String>),
    secrets: &'static dyn Secrets,
    transport: Arc<dyn Transport>,
    on_device: Option<(&dyn LocalModel, &str)>,
    req: &ai::Request,
    cancel: &AtomicBool,
    said: &dyn Fn(Msg),
) -> Result<(), AiError> {
    let unavailable = || AiError::Unavailable(NOT_CONNECTED.into());
    let token = ai::secrets::load_token(secrets, provider.key_account().ok_or_else(unavailable)?)?.ok_or_else(unavailable)?;
    let cloud: Box<dyn ai::Provider> = match provider {
        Provider::ClaudeApi => Box::new(ClaudeApi::new(token, model, transport)),
        Provider::OpenAiApi => Box::new(OpenAiApi::new(token, model, transport)),
        Provider::ClaudeCli | Provider::CodexCli | Provider::Ollama => return Err(unavailable()),
    };
    let model = Model::Cloud(cloud.as_ref(), provider.name());
    ai::local::answer(model, on_device, true, req, cancel, &mut |m| said(Msg::Model(m.to_owned())), &mut |t| said(Msg::Text(t.to_owned())))
}

pub(crate) fn level_in<D: Platform>(core: &Core<D>, private: bool, profile: Id, url: &Url) -> ShieldLevel {
    core.level(private, profile, Some(url)).unwrap_or(ShieldLevel::Lockdown)
}

impl<D: Platform> Shell<D> {
    fn assistant_on(&self, profile: Id) -> bool {
        self.core.disk.profile(profile).is_ok_and(|p| p.ai_enabled)
    }

    /// Whether the conversation still belongs to what the window shows; one that does not ends.
    fn chat_here(&mut self) -> bool {
        let Some(profile) = self.chat.talk.as_ref().map(Talk::profile) else { return false };
        let here = self.assistant_origin().is_some_and(|o| chat::allowed(o) && o.profile == profile) && self.assistant_on(profile);
        if !here {
            self.chat.end();
        }
        here
    }

    /// Binds the chat to the profile shown; false where the assistant is off or not allowed.
    fn chat_start(&mut self) -> bool {
        if self.chat_here() {
            return true;
        }
        self.chat.talk = self.assistant_origin().and_then(|o| Talk::new(o, self.assistant_on(o.profile)));
        self.chat.render();
        self.chat.talk.is_some()
    }

    /// Opens the panel, or says why the assistant is not here.
    fn chat_open(&mut self) -> bool {
        self.chat.open = self.chat_start();
        if !self.chat.open {
            self.notice = Some(self.no_chat().into());
        }
        self.chat.open
    }

    /// Opens the saved chat `id`, or a new one without it.
    pub(crate) fn show_chat(&mut self, id: Option<Id>) {
        match id {
            Some(id) => _ = self.chat_restore(id),
            None => {
                self.chat_finish();
                self.chat.end();
            }
        }
        self.chat.pane = None;
        self.chat_open();
    }

    fn no_chat(&self) -> &'static str {
        if self.assistant_origin().is_some_and(chat::allowed) { OFF } else { NOT_HERE }
    }

    /// Ends the chat of `profile`, whose data or chats are deleted.
    pub(crate) fn forget_chat_of(&mut self, profile: Id) {
        if self.chat.talk.as_ref().is_some_and(|t| t.profile() == profile) {
            self.chat.end();
        }
    }

    /// Where a send comes from now, once what its switches no longer allow is out of the chat.
    fn chat_ready(&mut self) -> Option<Origin> {
        let origin = self.assistant_origin().filter(|_| self.chat_here())?;
        ai_features::before_send(&self.core.disk, self.chat.talk.as_mut()?);
        Some(origin)
    }

    fn chat_do(&mut self, act: impl FnOnce(&mut Talk) -> Vec<Step>) {
        let steps = self.chat.talk.as_mut().map(act).unwrap_or_default();
        self.chat_steps(steps);
    }

    /// `act` with the level of a site in the profile shown, as every send needs it.
    fn chat_do_at(&mut self, act: impl FnOnce(&mut Talk, &dyn Fn(&Url) -> ShieldLevel) -> Vec<Step>) {
        let (core, shown) = (&self.core, self.model.profile());
        let level = |url: &Url| shown.map_or(ShieldLevel::Lockdown, |(private, profile)| level_in(core, private, profile, url));
        let steps = self.chat.talk.as_mut().map(|t| act(t, &level)).unwrap_or_default();
        self.chat_steps(steps);
    }

    fn chat_steps(&mut self, steps: Vec<Step>) {
        for step in steps {
            match step {
                Step::Start { id, request } => {
                    let (ticket, cancel) = (self.chat.ticket(), Arc::new(AtomicBool::new(false)));
                    self.chat.running = Some(Running { ticket, id, cancel: cancel.clone() });
                    let request = ai::Request { system: request.system(), page: None, question: request.user_message() };
                    let command = self.chat.talk.as_ref().is_some_and(Talk::last_was_command);
                    self.ask_provider(request, command, cancel, move |s, heard| s.chat_heard(ticket, heard));
                }
                Step::Append { text } => self.chat.answer.push_str(&text),
                Step::Stop { id } => {
                    if let Some(running) = self.chat.running.take_if(|r| r.id == id) {
                        running.cancel.store(true, Ordering::Relaxed);
                    }
                }
                Step::Render => self.chat.render(),
            }
        }
    }

    /// Runs `request` with the chosen provider, a `command` on the device where it can; `heard` gets what it says on the shell's thread.
    fn ask_provider(
        &mut self,
        request: ai::Request,
        command: bool,
        cancel: Arc<AtomicBool>,
        heard: impl Fn(&mut Self, Heard) -> Change + Clone + Send + 'static,
    ) {
        let provider = settings::provider(&self.core.disk);
        let model = settings::model_id(&self.core.disk, provider);
        let (secrets, transport, link) = (D::Device::secrets(), D::Device::transport(), self.lists.link());
        let on_device = D::Device::on_device().filter(|_| command);
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let said = |msg| drop(tx.send(msg));
            let end = ask((provider, model), secrets, transport, on_device, &request, &cancel, &said);
            said(Msg::End(end.map_err(|e| e.to_string())));
        });
        std::thread::spawn(move || {
            loop {
                let (next, heard) = (Heard::next(&rx), heard.clone());
                let last = next.end.is_some();
                link.post(move |s| heard(s, next));
                if last {
                    return;
                }
            }
        });
    }

    fn chat_heard(&mut self, ticket: u64, heard: Heard) -> Change {
        let Some(id) = self.chat.running.as_ref().filter(|r| r.ticket == ticket).map(|r| r.id) else { return Change::Nothing };
        let quiet = heard.model.is_none() && heard.end.is_none();
        if let Some(model) = heard.model {
            self.chat_do(|t| t.apply(Event::AnsweredBy { id, model }));
        }
        if !heard.text.is_empty() {
            self.chat_do(|t| t.apply(Event::Chunk { id, text: heard.text }));
        }
        if let Some(end) = heard.end {
            self.chat.running = None;
            self.chat_do(|t| t.apply(end.map_or_else(|message| Event::Failed { id, message }, |()| Event::Done { id })));
            self.chat_save();
        }
        if quiet && self.chat.running.is_some() { Change::Chat } else { Change::Screen }
    }

    /// Keeps the chat once no answer streams, without what a site in Lockdown now gave it.
    fn chat_save(&mut self) {
        let core = &self.core;
        let Some(talk) = self.chat.talk.as_mut() else { return };
        let (profile, before) = (talk.profile(), chat::view(talk).notice);
        talk.save_with(&core.disk, |url| level_in(core, false, profile, url));
        if chat::view(talk).notice != before {
            self.chat.render();
        }
    }

    fn chat_send(&mut self, question: &str, template: &str) -> bool {
        let Some(origin) = self.chat_ready() else { return false };
        let before = self.chat.tickets;
        self.chat_do_at(|t, level| t.send(question, template, browser_core::now(), origin, true, level));
        self.chat_save();
        self.chat.tickets != before
    }

    /// Sends the question through `template`, or the command it names, and empties the field.
    fn chat_submit(&mut self, template: Option<String>) {
        let typed = self.chat.question.clone();
        let all = self.chat_commands();
        let slash = commands::slash(&typed, &all).filter(|_| template.is_none());
        let sent = match (slash, template) {
            (Some((ix, rest)), _) => self.chat_send(rest, &all[ix].1),
            (None, template) => self.chat_send(&typed, template.as_deref().unwrap_or(ASK)),
        };
        if sent {
            self.chat.place(String::new());
        }
    }

    fn chat_commands(&self) -> Vec<(String, String)> {
        let custom = self.model.profile().filter(|(private, _)| !private).and_then(|(_, id)| self.core.disk.ai_commands(id).ok());
        commands::all(&custom.unwrap_or_default())
    }

    fn chat_retry(&mut self) {
        let Some(origin) = self.chat_ready() else { return };
        self.chat_do_at(|t, level| t.retry(browser_core::now(), origin, true, level));
        self.chat_save();
    }

    fn chat_edit(&mut self) {
        if self.chat_here()
            && let Some(question) = self.chat.talk.as_mut().and_then(Talk::edit_last)
        {
            self.chat_save();
            self.chat.place(question);
            self.chat.render();
        }
    }

    /// Stops an answer that streams, or Browse for Me while it loads pages.
    fn chat_stop(&mut self) {
        self.chat.run = None;
        self.chat_do(|t| t.apply(Event::Cancel));
    }

    fn chat_finish(&mut self) {
        self.chat_stop();
        self.chat_save();
    }

    /// Continues the saved chat `id` of the profile shown in place of this conversation.
    fn chat_restore(&mut self, id: Id) -> bool {
        if self.chat_here() && self.chat.talk.as_ref().and_then(Talk::chat) == Some(id) {
            return true;
        }
        self.chat_finish();
        let Some(origin) = self.assistant_origin() else { return false };
        let Some(saved) = self.core.disk.chat(origin.profile, id).ok().flatten() else { return false };
        let on = self.assistant_on(origin.profile);
        let Some(talk) = Talk::restore(origin, on, &saved, |url| level_in(&self.core, false, origin.profile, url)) else { return false };
        self.chat.end();
        self.chat.talk = Some(talk);
        self.chat.render();
        self.chat_save();
        true
    }

    fn chat_attach(&mut self, origin: Origin, pill: Pill) -> bool {
        let here = self.chat_here();
        self.chat_do(|t| t.apply(Event::AddPill(origin, pill.clone())));
        here && self.chat.talk.as_ref().is_some_and(|t| t.holds(&pill))
    }

    /// Attaches what a page gave: a selection opens the panel and its command is sent, one choice
    /// and one send; a page read for a command puts it in the empty field, and Send sends it.
    fn chat_take(&mut self, origin: Origin, pill: Pill, command: Option<&str>) {
        let selection = matches!(pill, Pill::Selection { .. });
        if selection && !self.chat_open() || !self.chat_attach(origin, pill) {
            return;
        }
        let Some(name) = command else { return };
        if selection {
            let custom = self.core.disk.ai_commands(origin.profile).unwrap_or_default();
            if let Some(template) = commands::for_selection(&custom, name) {
                self.chat_send("", &template);
            }
        } else if self.chat.question.trim().is_empty() && self.chat_commands().iter().any(|(n, _)| n == name) {
            self.chat.place(format!("/{name} "));
        }
    }

    /// Summarise in a link preview (S39): a chat that holds only the previewed page, from `origin`
    /// at the preview's level, sends Summarize on it and is never saved. A chat with turns gives
    /// way to a new one that keeps the typed question; the error is the notice to show.
    fn chat_summarise(&mut self, origin: Origin, pill: Pill) -> Result<(), &'static str> {
        let Pill::Page { url, .. } = &pill else { return Err(NOT_HERE) };
        let window = self.assistant_origin().is_some_and(|o| chat::allowed(o) && o.profile == origin.profile);
        let offered = window && Url::parse(url).is_ok_and(|u| ai_features::summary_offered(&self.core.disk, origin, &u));
        if !offered || !self.chat_start() {
            return Err(NOT_HERE);
        }
        let (rows, chips) = self.chat.view.as_ref().map_or((0, 0), |v| (v.rows.len(), v.chips.len()));
        if self.chat.busy() {
            return Err(chat::SUMMARY_BUSY);
        }
        if rows == 0 && chips > 0 {
            return Err(chat::SUMMARY_ATTACHED);
        }
        if rows > 0 {
            let typed = self.chat.question.clone();
            self.chat_finish();
            self.chat.end();
            if !self.chat_start() {
                return Err(NOT_HERE);
            }
            self.chat.place(typed);
        }
        let held = self.chat.talk.as_mut().is_some_and(|t| t.summarise(origin, pill));
        self.chat.render();
        if !held {
            return Err(NOT_HERE);
        }
        self.chat_send("", commands::SUMMARY_PROMPT);
        Ok(())
    }

    fn history_offered(&self, profile: Id) -> bool {
        AiFeature::History.on(&self.core.disk, profile)
    }

    /// Attaches the history that matches the question, searched on the device (S38).
    fn chat_history(&mut self) {
        let Some(origin) = self.assistant_origin().filter(|o| self.chat_here() && self.history_offered(o.profile)) else { return };
        let query = self.chat.question.clone();
        let found = ai_features::history_pill(&self.core.disk, origin.profile, &query, |url| level_in(&self.core, false, origin.profile, url));
        self.chat_do(|t| t.add_history(origin, &query, found));
    }

    fn chat_note(&mut self, id: Id) {
        let Some(origin) = self.assistant_origin().filter(|_| self.chat_here()) else { return };
        let note = self.core.disk.notes(origin.profile).ok().and_then(|notes| notes.into_iter().find(|n| n.id == id));
        if let Some(pill) = note.and_then(|n| browser_core::notes::as_pill(&n, origin.profile)) {
            self.chat_attach(origin, pill);
        }
    }

    /// Types the last answer into the page in front, as Insert Snippet does.
    fn chat_insert(&mut self) -> Vec<Effect> {
        let answer = if self.chat_here() { self.chat.talk.as_ref().and_then(|t| t.last_answer()).map(str::to_owned) } else { None };
        let Some(answer) = answer else { return Vec::new() };
        if self.snippet_target().is_some() {
            return self.insert_snippet(&answer);
        }
        self.notice = self.notice.take().map(|_| NO_ANSWER_INSERT.to_owned());
        Vec::new()
    }

    /// Opens a link of an answer the user confirmed, checked anew.
    fn chat_link(&mut self, raw: &str) -> Vec<Effect> {
        match links::classify(raw) {
            LinkAction::ConfirmOpen(url) if self.chat_here() => {
                self.new_tab(Some(url.as_str()));
                self.chat.open = false;
            }
            LinkAction::ConfirmMailto(url) if self.chat_here() => return vec![Effect::Open(url.into())],
            _ => self.toast_as(Tone::Warning, format!("This link cannot be opened: {}", bounded_url(&links::shown("", raw)))),
        }
        Vec::new()
    }

    fn chat_titled(&self, id: Id) -> Option<String> {
        let profile = self.chat.talk.as_ref()?.profile();
        self.core.disk.chat_titles(profile).ok()?.into_iter().find(|c| c.id == id).map(|c| c.title)
    }

    /// Names the chat `id`, or the one whose title is open. A title left without Cancel is saved once its form is gone.
    fn chat_rename(&mut self, id: Option<Id>, title: &str) {
        let open = self.chat.rename.as_ref().map(|r| r.id);
        let Some((id, profile)) = id.or(open).zip(self.chat.talk.as_ref().map(Talk::profile)) else { return };
        let form = self.chat.rename.as_mut().filter(|r| r.id == id);
        match (self.core.disk.rename_chat(profile, id, title), form) {
            (Ok(()), Some(_)) => self.chat.rename = None,
            (Ok(()), None) => {}
            (Err(e), Some(form)) => {
                title.clone_into(&mut form.title);
                form.error = Some(chat::rename_problem(&e));
            }
            (Err(_), None) if title.trim().is_empty() => {}
            (Err(e), None) => self.toast_as(Tone::Warning, chat::rename_problem(&e)),
        }
    }

    fn chat_delete(&mut self, id: Id) {
        let Some(talk) = &self.chat.talk else { return };
        if let Err(e) = self.core.disk.delete_chat(talk.profile(), id) {
            return self.toast_as(Tone::Warning, format!("Could not delete the chat: {e}."));
        }
        if talk.chat() == Some(id) {
            self.chat.end();
        }
    }
}

/// What a command of the panel needs answered before it runs.
pub(crate) fn question<D: Platform>(s: &Shell<D>, call: &Value) -> Option<Value> {
    let ask =
        |title: String, detail: &str, act: &str, danger: bool| json!({ "title": title, "detail": detail, "act": act, "danger": danger, "secure": !danger });
    match call["act"].as_str()? {
        "link" => match links::classify(call["url"].as_str()?) {
            LinkAction::ConfirmOpen(url) => Some(ask(format!("Open a page on {}?", url.host_str().unwrap_or_default()), url.as_str(), "Open", false)),
            LinkAction::ConfirmMailto(url) => Some(ask("Write an email?".into(), url.as_str(), "Open", false)),
            LinkAction::Refuse => None,
        },
        "deleteChat" => {
            let title = s.chat_titled(call["id"].as_i64()?)?;
            Some(ask(format!("Delete {title}?"), "The chat is removed from this profile.", "Delete", true))
        }
        _ => None,
    }
}

/// Runs a command of the panel, `{"do":"assistant","act":…}`.
pub(crate) fn run<D: Platform>(session: &mut Session<D>, call: &Value, now: Instant) -> Out {
    let text = |name: &str| call[name].as_str().unwrap_or_default();
    let ix = call["ix"].as_u64().and_then(|ix| usize::try_from(ix).ok());
    let act = text("act");
    let s = &mut session.shell;
    if let Some(out) = voice::run(s, act, now, session.reads) {
        return out;
    }
    match act {
        "open" => {
            if !s.chat_open() {
                return Out::of(Change::Screen);
            }
            let effects = if call["page"] == true { s.read_page_for_assistant() } else { Vec::new() };
            return Out::screen(effects).ask(show("page"));
        }
        "group" | "tidy" => {
            s.propose(act == "group");
            return Out::of(Change::Screen);
        }
        "summarisePeek" => {
            let read = s.summarise_peek().map(|(name, args)| json!({ "do": "command", "view": "peek", "name": name, "args": args }));
            return Out { asks: read.into_iter().collect(), ..Out::of(Change::Screen) };
        }
        "askNote" => {
            if s.chat_open() {
                s.chat_note(call["id"].as_i64().unwrap_or_default());
            }
            return Out::of(Change::Screen).ask(show("page"));
        }
        "browseLate" => {
            s.browse_late(call);
            return Out::of(Change::Screen);
        }
        // Also as the panel goes, with the title that was typed in it.
        "renameChat" if s.chat_here() => {
            s.chat_rename(call["id"].as_i64(), text("text"));
            return Out::of(Change::Screen);
        }
        _ if !s.chat.open => return Out::default(),
        "close" => {
            s.chat.open = false;
            return Out::of(Change::Screen);
        }
        _ if !s.chat_here() => return Out::of(Change::Screen),
        _ => {}
    }
    match act {
        "text" => text("text").clone_into(&mut s.chat.question),
        "send" => s.chat_submit(None),
        "command" => {
            let all = s.chat_commands();
            if let Some((_, template)) = ix.and_then(|ix| all.get(ix)) {
                s.chat_submit(Some(template.clone()));
            }
        }
        "slash" => {
            let all = s.chat_commands();
            if let Some((name, _)) = ix.and_then(|ix| all.get(ix)) {
                s.chat.place(format!("/{name} "));
            }
        }
        "stop" => s.chat_stop(),
        "retry" => s.chat_retry(),
        "edit" => s.chat_edit(),
        "insert" => return Out::screen(s.chat_insert()),
        "copy" => {
            let row = ix.and_then(|ix| s.chat.view.as_ref()?.rows.get(ix)).filter(|r| parts::copies(r));
            let copied = row.map(|r| r.text.clone());
            return session.copied(copied);
        }
        "link" => return Out::data(s.step(|s| s.chat_link(text("url")))).ask(show("page")),
        "remove" => {
            if let Some(ix) = ix {
                s.chat_do(|t| t.apply(Event::RemovePill(ix)));
            }
        }
        "pane" => {
            let pane = Pane::named(text("id"));
            s.chat.pane = pane.filter(|p| s.chat.pane != Some(*p));
            s.chat.rename = None;
            s.chat.search.clear();
        }
        "attachPage" => return Out::screen(s.read_page_for_assistant()),
        "attachTab" => {
            s.chat.pane = None;
            let read = key_of(text("tab")).map(|key: TabKey| s.read_tab_for_assistant(key));
            return Out::screen(read.unwrap_or_default());
        }
        "attachNote" => {
            s.chat.pane = None;
            s.chat_note(call["id"].as_i64().unwrap_or_default());
        }
        "history" => s.chat_history(),
        "browse" => s.browse_for_me(),
        "chatsText" => text("text").clone_into(&mut s.chat.search),
        "chat" => {
            if s.chat_restore(call["id"].as_i64().unwrap_or_default()) {
                s.chat.pane = None;
            }
        }
        "rename" => {
            let id = call["id"].as_i64();
            s.chat.rename = id.and_then(|id| Some(Rename { id, title: s.chat_titled(id)?, error: None }));
        }
        "deleteChat" => s.chat_delete(call["id"].as_i64().unwrap_or_default()),
        "new" => {
            s.chat.pane = None;
            s.chat_finish();
            s.chat.end();
        }
        _ => return Out::default(),
    }
    Out::of(Change::Screen)
}

/// Keeps the chat to what the window shows and takes in what pages gave it; the timers it needs
/// and whether what lies over the page has to go.
pub(crate) fn follow<D: Platform>(session: &mut Session<D>) -> Vec<Value> {
    let s = &mut session.shell;
    s.chat_here();
    if s.chat.open {
        s.chat_start();
    }
    for (origin, pill, command) in std::mem::take(&mut s.assistant_pages) {
        s.chat_take(origin, pill, command.as_deref());
    }
    if let Some((origin, pill)) = s.peek_summary.take() {
        match s.chat_summarise(origin, pill) {
            Ok(()) => {
                s.close_link_peek();
                s.chat.open = true;
            }
            Err(why) => {
                s.chat.open |= why == chat::SUMMARY_ATTACHED;
                s.notice = Some(why.into());
            }
        }
    }
    s.follow_proposal();
    s.browse_timer().into_iter().collect()
}

/// A pinch at the page's smallest zoom: the panel opens with the page attached and `/Summarize`
/// ready where the assistant may see it.
pub(crate) fn pinched<D: Platform>(session: &mut Session<D>, key: TabKey, data: &Value) -> Out {
    let s = &mut session.shell;
    if !s.pinch_summarises(key, data) || !s.chat_open() {
        return Out::default();
    }
    Out::screen(s.summarise_page()).ask(haptic(Haptic::LongPress))
}

/// Closes what is open in the panel, then the panel.
pub(crate) fn back<D: Platform>(session: &mut Session<D>) -> Option<Out> {
    let chat = &mut session.shell.chat;
    if !chat.open || !session.front.browsing() {
        return None;
    }
    if chat.rename.take().is_none() && chat.pane.take().is_none() {
        chat.open = false;
    }
    Some(Out::of(Change::Screen))
}
