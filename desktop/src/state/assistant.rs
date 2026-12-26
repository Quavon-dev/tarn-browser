//! The assistant's chat for the profile shown: what it holds, sends and does is decided by
//! `browser_core::assistant`; this runs its effects and reads what the user attaches.
//! `crate::assistant` draws it.

use std::cell::RefCell;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ai::markdown::Block;
use browser_core::ai_features::{self, AiFeature};
use browser_core::assistant::links::{self, LinkAction};
use browser_core::assistant::{self as chat, ChatView, Effect, Event, Origin, Pill, Session, commands};
use browser_core::browse::{self, Browse};
use browser_core::calendar::{self, Access};
use browser_core::voice::{Act, Heard, Voice};
use engine::HiddenStep;
use rune::{NativeView, Tx};
use url::Url;

use super::*;
use crate::assistant::provider::{Answer, provider, setup_notice};
use crate::hidden::Hidden;
use crate::web::Msg;

/// How long the closing column stays drawn while it slides away.
const CLOSING: Duration = Duration::from_millis(260);
/// Streamed text reaches the chat about once a frame.
const FRAME: Duration = Duration::from_millis(16);
/// What a page answered for the assistant.
pub enum Read {
    Pill {
        origin: Origin,
        pill: Pill,
        command: Option<&'static str>,
    },
    Selection {
        origin: Origin,
        url: String,
        text: String,
        command: Option<String>,
    },
    /// The page of a link preview, for Summarise (S39).
    Summary {
        origin: Origin,
        pill: Pill,
    },
    Inserted(bool),
    /// From Browse for Me's hidden page, with the number of the page it is about.
    Browse(u64, engine::Event),
    Browsed(u64, Url, String, String),
}

#[derive(Default)]
struct Stream {
    model: Option<String>,
    text: String,
    end: Option<Result<(), String>>,
}

/// Stops the thread that holds the other half once dropped.
struct Cancel(Arc<AtomicBool>);

impl Drop for Cancel {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

struct Run {
    id: u64,
    stream: Arc<Mutex<Stream>>,
    _cancel: Cancel,
}

/// One hidden page at a time, in a data store of its own that ends with the run (S40). `view`
/// comes before `data`, so the page goes before its store.
struct Browsing {
    browse: Browse,
    profile: Id,
    page: u64,
    deadline: Instant,
    committed: bool,
    reading: bool,
    view: Option<Hidden>,
    data: Rc<crate::native::DataStore>,
    /// The page to load once Chromium has the run's store open.
    waits: Option<Url>,
}

pub enum Proposal {
    Groups(HashSet<Id>, Vec<(String, Vec<Id>)>),
    Titles(Vec<(Id, String)>),
}

struct Asking {
    space: (bool, Id),
    answer: Receiver<Result<Proposal, String>>,
    _cancel: Cancel,
}

type Parsed = (String, Rc<Vec<Block>>);

pub struct Assistant {
    pub open: bool,
    closed_at: Option<Instant>,
    pub session: Option<Session>,
    pub input: TextEdit,
    run: Option<Run>,
    /// What to set up in Settings before a question can be sent.
    pub connect: Option<&'static str>,
    asking: Option<Asking>,
    /// Today's events of the profile that asked for them, until the user picks one (S36).
    events: Option<(Id, Receiver<Vec<calendar::Event>>)>,
    parsed: RefCell<HashMap<usize, Parsed>>,
    /// The saved chats show in place of the chat.
    pub chats: bool,
    pub search: TextEdit,
    pub renaming: Option<(Id, TextEdit)>,
    /// The command the `/` menu has selected, and whether Esc closed that menu.
    pub slash_ix: usize,
    pub slash_closed: bool,
    pub voice: Voice,
    heard: Option<Receiver<Heard>>,
    browsing: Option<Browsing>,
    /// Holds Browse for Me's page in the window, out of sight.
    pub slot: NativeView,
    /// What takes the keyboard on the next frame.
    focus: Option<&'static str>,
}

impl Default for Assistant {
    fn default() -> Self {
        Assistant {
            open: false,
            closed_at: None,
            session: None,
            input: TextEdit::new(""),
            run: None,
            connect: None,
            asking: None,
            events: None,
            parsed: RefCell::default(),
            chats: false,
            search: TextEdit::new(""),
            renaming: None,
            slash_ix: 0,
            slash_closed: false,
            voice: Voice::default(),
            heard: None,
            browsing: None,
            slot: NativeView::new(),
            focus: None,
        }
    }
}

impl Assistant {
    /// Whether the column is drawn: open, or sliding away.
    pub fn drawn(&self) -> bool {
        self.open || self.closed_at.is_some_and(|t| t.elapsed() < CLOSING)
    }

    /// An answer's parsed text, parsed again only when it changed.
    pub fn blocks(&self, row: usize, text: &str) -> Rc<Vec<Block>> {
        let mut parsed = self.parsed.borrow_mut();
        if let Some((seen, blocks)) = parsed.get(&row)
            && seen == text
        {
            return blocks.clone();
        }
        let blocks = Rc::new(ai::markdown::parse(text));
        parsed.insert(row, (text.to_owned(), blocks.clone()));
        blocks
    }

    pub fn view(&self) -> Option<ChatView> {
        self.session.as_ref().map(chat::view)
    }

    fn write(&mut self, text: String) {
        let end = text.len();
        self.input = TextEdit::new(text);
        self.input.set_selection(end, end);
        self.focus = Some("assistant-input");
    }

    fn end_run(&mut self) {
        (self.run, self.browsing, self.connect) = (None, None, None);
    }
}

impl State {
    fn ai_on(&self, profile: Id) -> bool {
        let open = self.core.profiles.borrow().get(&(false, profile)).map(|rt| rt.profile.ai_enabled);
        open.unwrap_or_else(|| self.core.disk.profile(profile).is_ok_and(|p| p.ai_enabled))
    }

    /// The profile shown, or `page` in it, as the assistant sees it.
    fn origin_of(&self, page: Option<&str>) -> Option<Origin> {
        let origin = self.model.assistant_origin(&self.core, page);
        // Only the main thread opens a profile's website store, and tests run off it.
        #[cfg(test)]
        let origin = origin.or_else(|| tests::stored_origin(self, page));
        origin
    }

    /// The profile shown as the assistant sees it, and whether its AI switch is on.
    pub fn chat_origin(&self) -> Option<(Origin, bool)> {
        let origin = self.origin_of(None)?;
        Some((origin, self.ai_on(origin.profile)))
    }

    /// Where a send made now comes from: the shown page's own Shield level.
    pub fn page_origin(&self) -> Option<(Origin, bool)> {
        let origin = self.origin_of(self.model.active_tab().map(|t| t.url.as_str()))?;
        Some((origin, self.ai_on(origin.profile)))
    }

    pub fn assistant_allowed(&self) -> bool {
        self.page_origin().is_some_and(|(o, on)| on && chat::allowed(o))
    }

    /// The Shield level each address has in `profile`; Lockdown when it is not open.
    /// Turns a profile's assistant on or off; off ends its chat.
    pub fn set_profile_ai(&mut self, profile: Id, on: bool) {
        if self.core.disk.set_profile_ai(profile, on).is_err() {
            return;
        }
        if let Some(rt) = self.core.profiles.borrow_mut().get_mut(&(false, profile)) {
            rt.profile.ai_enabled = on;
        }
        self.sync_session();
        self.sync_page_menus();
    }

    /// Keeps the chat to the profile shown: another profile, a private space, a burner tab or AI
    /// turned off ends it.
    fn sync_session(&mut self) {
        let origin = self.chat_origin();
        let keep = matches!((&self.assistant.session, origin), (Some(s), Some((o, on))) if on && chat::allowed(o) && s.profile() == o.profile);
        if keep {
            return;
        }
        if self.assistant.session.is_some() {
            self.save_chat();
            self.assistant.end_run();
            self.assistant.renaming = None;
        }
        self.assistant.session = origin.and_then(|(o, on)| Session::new(o, on));
    }

    /// Ends the chat of a profile that is deleted, or whose saved chats are, without saving it.
    pub fn forget_chat(&mut self, profile: Id) {
        if self.assistant.session.as_ref().is_some_and(|s| s.profile() == profile) {
            self.assistant.end_run();
            self.assistant.session = None;
        }
    }

    pub fn show_assistant(&mut self, open: bool) {
        if open {
            if let Some((private, profile)) = self.model.profile() {
                self.engine.open_profile(&self.core, private, profile);
            }
            self.sync_session();
            self.assistant.focus = Some("assistant-input");
            self.keys_go_beside();
        } else if self.assistant.open {
            self.assistant.closed_at = Some(Instant::now());
            self.voice_release();
            self.give_keys_back();
        }
        self.assistant.open = open;
    }

    pub fn toggle_assistant(&mut self) {
        self.show_assistant(!self.assistant.open);
    }

    /// Runs what is due, once a frame: whether to draw again, and how long until there is more.
    pub fn poll_assistant(&mut self, tx: &mut Tx) -> (bool, Option<Duration>) {
        let a = &self.assistant;
        if !a.open && a.session.is_none() && a.closed_at.is_none() && a.asking.is_none() {
            return (false, None);
        }
        self.sync_session();
        let mut changed = self.pump();
        if let Some(field) = self.assistant.focus.take() {
            tx.focus_when_shown(field, false);
            changed = true;
        }
        if self.assistant.closed_at.is_some_and(|t| t.elapsed() >= CLOSING) {
            self.assistant.closed_at = None;
            changed = true;
        }
        changed |= self.poll_voice() | self.poll_proposal(tx) | self.poll_events(tx);
        if self.assistant.browsing.as_ref().is_some_and(|b| Instant::now() >= b.deadline) {
            self.browse_skipped();
            changed = true;
        }
        self.browse_open();
        let a = &self.assistant;
        let busy = a.run.is_some() || a.closed_at.is_some();
        let waits = a.voice.active() || a.asking.is_some() || a.events.is_some() || a.browsing.is_some();
        (changed, busy.then_some(FRAME).or(waits.then_some(Duration::from_millis(100))))
    }

    // Reading what the user attaches.

    fn read_page(&self, key: TabKey, url: &Url, done: impl Fn(String, String) + 'static) {
        let Some(page) = self.pages.get(&key) else { return };
        if let Some(v) = page.osr() {
            v.page_text(url, chat::MAX_PILL_BYTES, done);
        } else if let Some(v) = page.webkit() {
            v.page_text(url, chat::MAX_PILL_BYTES, done);
        }
    }

    /// Opens the chat and attaches the shown page. A page the assistant may not see is never
    /// read; the chat says why it was not added.
    pub fn ask_page(&mut self, command: Option<&'static str>) {
        self.show_assistant(true);
        if let Some(key) = self.model.active {
            self.attach(key, command, |url, title, text| Pill::Page { url, title, text });
        }
    }

    /// Attaches another tab of the space from its awake page; a sleeping one is never woken.
    pub fn attach_tab(&mut self, key: TabKey) {
        if !self.model.assistant_offered(&self.core, self.model.tab(key).map(|t| t.url.as_str())) {
            return self.warn("This tab cannot be shared with the assistant");
        }
        self.attach(key, None, |url, title, text| Pill::Tab { url, title, text });
    }

    fn attach(&mut self, key: TabKey, command: Option<&'static str>, pill: fn(String, String, String) -> Pill) {
        let Some(t) = self.model.tab(key) else { return };
        let (Ok(url), title) = (Url::parse(&t.url), t.title.clone()) else { return };
        if !matches!(url.scheme(), "http" | "https") {
            return self.show_toast("Only web pages can be added");
        }
        let Some(origin) = self.origin_of(Some(url.as_str())) else { return };
        let page = url.to_string();
        if !chat::allowed(origin) {
            return self.add_pill(origin, pill(page, title, String::new()));
        }
        let send = self.engine.sink(key, Msg::Assistant);
        self.read_page(key, &url, move |read, text| {
            if chat::read_here(&read, Some(&page)) {
                send(Read::Pill { origin, pill: pill(page.clone(), title.clone(), text), command });
            }
        });
    }

    fn add_pill(&mut self, origin: Origin, pill: Pill) {
        if let Some(session) = self.assistant.session.as_mut() {
            let effects = session.apply(Event::AddPill(origin, pill));
            self.run_effects(effects, None);
        }
    }

    pub fn remove_pill(&mut self, ix: usize) {
        if let Some(session) = self.assistant.session.as_mut() {
            let effects = session.apply(Event::RemovePill(ix));
            self.run_effects(effects, None);
        }
    }

    /// Opens the chat with a note attached, for the notes' Ask.
    pub fn ask_note(&mut self, note: &store::Note) {
        self.show_assistant(true);
        if let Some((origin, true)) = self.page_origin()
            && let Some(pill) = browser_core::notes::as_pill(note, origin.profile)
        {
            self.add_pill(origin, pill);
        }
    }

    /// Whether the chat offers `feature`: the assistant is allowed here and its switch is on.
    pub fn chat_offers(&self, feature: AiFeature) -> bool {
        self.assistant_allowed() && self.assistant.session.as_ref().is_some_and(|s| feature.on(&self.core.disk, s.profile()))
    }

    /// Attaches the profile's history that matches the question, searched on this computer (S38).
    pub fn attach_history(&mut self) {
        let Some((origin, true)) = self.page_origin().filter(|_| self.chat_offers(AiFeature::History)) else { return };
        let query = self.assistant.input.text.to_string();
        let found = ai_features::history_pill(&self.core.disk, origin.profile, &query, self.level_in(origin.profile));
        if let Some(session) = self.assistant.session.as_mut() {
            let effects = session.add_history(origin, &query, found);
            self.run_effects(effects, None);
        }
    }

    /// Reads today's events for the user to pick one, after the system's own prompt.
    pub fn choose_event(&mut self) {
        let Some(profile) = self.assistant.session.as_ref().map(Session::profile).filter(|_| self.chat_offers(AiFeature::Calendar)) else { return };
        let (send, events) = channel();
        let wake = self.engine.waker.clone();
        let answer = move |granted: bool| {
            std::thread::spawn(move || {
                match granted {
                    true => drop(send.send(crate::native::calendar::events(now() / 1000))),
                    false => drop(send),
                }
                if let Some(wake) = wake {
                    wake();
                }
            });
        };
        match crate::native::calendar::access() {
            Access::Granted => answer(true),
            Access::Unasked => crate::native::calendar::request(answer),
            Access::Denied => return self.show_toast(calendar::DENIED),
            Access::Unavailable => return self.show_toast(calendar::UNAVAILABLE),
        }
        self.assistant.events = Some((profile, events));
    }

    fn poll_events(&mut self, tx: &mut Tx) -> bool {
        let Some((profile, events)) = &self.assistant.events else { return false };
        let (profile, found) = (*profile, events.try_recv());
        if matches!(found, Err(std::sync::mpsc::TryRecvError::Empty)) {
            return false;
        }
        self.assistant.events = None;
        match found {
            Ok(events) if self.takes_events(profile) => crate::assistant::event_menu(self, profile, &events, tx),
            Ok(_) => {}
            Err(_) => self.show_toast(calendar::DENIED),
        }
        true
    }

    fn takes_events(&self, profile: Id) -> bool {
        self.chat_offers(AiFeature::Calendar) && self.assistant.session.as_ref().is_some_and(|s| s.profile() == profile)
    }

    /// Attaches an event the user picked, while the chat is still the one of `profile`.
    pub fn attach_event(&mut self, profile: Id, event: &calendar::Event) {
        if let Some((origin, true)) = self.page_origin().filter(|_| self.takes_events(profile)) {
            self.add_pill(origin, calendar::as_pill(event, crate::native::calendar::utc_offset));
        }
    }

    /// The link preview in sight and its page, where Summarise is offered for it (S39).
    pub fn peek_summary(&self) -> Option<(TabKey, Origin, Url)> {
        let peek = self.shown_peek().filter(|p| self.auth().is_none() && !p.key.private && self.assistant_allowed())?;
        let tab = self.model.stored_tab(&self.core, peek.key)?;
        let url = Url::parse(&tab.url).ok()?;
        let origin = self.origin_of(Some(url.as_str()))?;
        let own = self.model.spaces.iter().any(|s| !s.private && s.space.id == tab.space_id && s.space.profile_id == origin.profile);
        (own && ai_features::summary_offered(&self.core.disk, origin, &url)).then_some((peek.key, origin, url))
    }

    /// Summarise in a link preview: reads the page it shows, only on this click.
    pub fn summarise_peek(&mut self) {
        let Some((key, origin, url)) = self.peek_summary() else { return };
        let title = self.model.stored_tab(&self.core, key).map(|t| t.title).unwrap_or_default();
        let (send, page) = (self.engine.sink(key, Msg::Assistant), url.to_string());
        self.read_page(key, &url, move |read, text| {
            if chat::read_here(&read, Some(&page)) {
                send(Read::Summary { origin, pill: Pill::Page { url: page.clone(), title: title.clone(), text } });
            }
        });
    }

    /// Asks for a summary in a chat holding only the previewed page. A chat already asked in stays
    /// saved and the question typed stays; one with only attachments is left alone.
    fn summarise(&mut self, origin: Origin, pill: Pill) {
        let view = self.assistant.view();
        if view.as_ref().is_some_and(|v| v.can_cancel) {
            return self.show_toast(chat::SUMMARY_BUSY);
        }
        self.show_assistant(true);
        if view.as_ref().is_some_and(|v| v.rows.is_empty() && !v.chips.is_empty()) {
            return self.show_toast(chat::SUMMARY_ATTACHED);
        }
        if view.is_none_or(|v| !v.rows.is_empty()) {
            let typed = self.assistant.input.text.to_string();
            self.new_chat();
            self.assistant.write(typed);
        }
        if !self.assistant.session.as_mut().is_some_and(|s| s.summarise(origin, pill)) {
            return self.warn(chat::NOT_HERE);
        }
        let on = self.ai_on(origin.profile);
        self.send_from(Some((origin, on)), String::new(), commands::SUMMARY_PROMPT, false);
    }

    /// What `url`'s selection menu offers the assistant for: its commands' names, or nothing
    /// where the assistant may not see the page.
    pub fn selection_commands(&self, key: TabKey) -> Option<Vec<String>> {
        self.model.assistant_menu(&self.core, &self.model.tab(key)?.url)
    }

    /// Gives WebKit's own page menus their search and assistant entries; Chromium's are the shell's.
    pub fn sync_page_menus(&self) {
        for (key, page) in &self.pages {
            if let Some(v) = page.webkit() {
                self.name_page_menu(*key, &v);
            }
        }
    }

    /// Set again with each page, as the next one's site may be at Lockdown.
    pub fn name_page_menu(&self, key: TabKey, v: &crate::native::WebView) {
        v.set_search_menu(self.search_label(key));
        v.set_assistant_menu(self.selection_commands(key));
    }

    /// Reads the selection of `key`'s page for a question, or for `command` to run on it.
    pub fn ask_selection(&mut self, key: TabKey, command: Option<String>) {
        let Some(url) = self.model.tab(key).map(|t| t.url.clone()) else { return };
        let origin = self.model.assistant_origin(&self.core, Some(&url)).filter(|_| self.selection_commands(key).is_some());
        let (Some(origin), Some(page)) = (origin, self.pages.get(&key)) else { return self.warn("This page cannot be shared with the assistant") };
        let send = self.engine.sink(key, Msg::Assistant);
        let done = move |read: String, text: String| {
            if chat::read_here(&read, Some(&url)) {
                send(Read::Selection { origin, url: read, text, command: command.clone() });
            }
        };
        if let Some(v) = page.osr() {
            v.selected_text(done);
        } else if let Some(v) = page.webkit() {
            v.selected_text(done);
        }
    }

    /// Takes a page's answer, while its tab still shows the page it was read from.
    pub fn assistant_read(&mut self, key: TabKey, read: Read) {
        let shown = self.model.tab(key).map(|t| t.url.clone());
        match read {
            Read::Summary { origin, pill } => {
                let Pill::Page { url, .. } = &pill else { return };
                let offered = self.peek_summary().filter(|(k, now, _)| *k == key && *now == origin).map(|(.., u)| u.to_string());
                if chat::read_here(url, offered.as_deref()) {
                    self.summarise(origin, pill);
                }
            }
            Read::Pill { origin, pill, command } => {
                let (Pill::Page { url, .. } | Pill::Tab { url, .. }) = &pill else { return };
                if !chat::read_here(url, shown.as_deref()) {
                    return;
                }
                self.add_pill(origin, pill.clone());
                let held = self.assistant.session.as_ref().is_some_and(|s| s.holds(&pill));
                if let Some(name) = command.filter(|_| held && self.assistant.input.text.trim().is_empty()) {
                    self.assistant.write(format!("/{name} "));
                }
            }
            Read::Selection { origin, url, text, command } => {
                if !chat::read_here(&url, shown.as_deref()) {
                    return;
                }
                let Some(pill) = chat::selection(&url, &text) else { return self.show_toast("No text that can be shared is selected") };
                self.show_assistant(true);
                self.add_pill(origin, pill.clone());
                if !self.assistant.session.as_ref().is_some_and(|s| s.holds(&pill)) {
                    return;
                }
                let custom = self.core.disk.ai_commands(origin.profile).unwrap_or_default();
                // One click, one send: a command's template goes with the selection.
                if let Some(template) = command.and_then(|name| commands::for_selection(&custom, &name)) {
                    self.send(String::new(), &template, false);
                }
            }
            Read::Inserted(done) => {
                if !done {
                    self.hold_warning("Click into a text field on the page first");
                }
            }
            Read::Browse(page, event) => self.browse_event(page, event),
            Read::Browsed(page, url, title, answer) => self.browse_read(page, &url, &title, &answer),
        }
    }

    // Sending.

    /// The built-in and the profile's own commands, as the `/` menu lists them.
    pub fn chat_commands(&self) -> Vec<(String, String)> {
        let custom = self.assistant.session.as_ref().and_then(|s| self.core.disk.ai_commands(s.profile()).ok()).unwrap_or_default();
        commands::all(&custom)
    }

    /// The commands listed for what is typed now.
    pub fn slash_menu(&self) -> Vec<(String, String)> {
        let typed = &self.assistant.input.text;
        if self.assistant.slash_closed || !typed.trim_start().starts_with('/') || !self.assistant.view().is_some_and(|v| v.can_send) {
            return Vec::new();
        }
        let all = self.chat_commands();
        commands::slash_menu(typed, &all).into_iter().filter_map(|ix| all.get(ix).cloned()).collect()
    }

    /// Writes a command's name into the field, for a question after it.
    pub fn write_command(&mut self, name: &str) {
        self.assistant.write(format!("/{name} "));
        self.assistant.slash_ix = 0;
    }

    /// Return: the selected command of an open `/` menu goes into the field, anything else is sent.
    pub fn submit_question(&mut self) {
        let typed = self.assistant.input.text.to_string();
        let all = self.chat_commands();
        match commands::slash(&typed, &all) {
            Some((ix, rest)) => self.send(rest.to_owned(), &all[ix].1, true),
            None => match self.slash_menu().get(self.assistant.slash_ix) {
                Some((name, _)) => self.write_command(&name.clone()),
                None if typed.trim().is_empty() => {}
                None => self.send(typed, chat::ASK, true),
            },
        }
    }

    fn send(&mut self, question: String, template: &str, from_input: bool) {
        self.send_from(self.page_origin(), question, template, from_input);
    }

    fn send_from(&mut self, from: Option<(Origin, bool)>, question: String, template: &str, from_input: bool) {
        self.sync_session();
        if !self.assistant.view().is_some_and(|v| v.can_send) {
            return;
        }
        let Some((origin, on)) = from else { return };
        let answer = provider(&self.core.disk, true);
        self.assistant.connect = None;
        let Some(session) = self.assistant.session.as_mut() else { return };
        let core = self.core.clone();
        let profile = session.profile();
        ai_features::before_send(&core.disk, session);
        let level_of = move |u: &Url| core.level(false, profile, Some(u)).unwrap_or(ShieldLevel::Lockdown);
        let effects = session.send(&question, template, now(), origin, on, level_of);
        if from_input && effects.iter().any(|e| matches!(e, Effect::Start { .. })) {
            self.assistant.input = TextEdit::new("");
            self.assistant.input.focused = true;
        }
        self.run_effects(effects, Some((answer, chat::on_device_task(template))));
        self.save_chat();
    }

    /// Asks the last question again in place of its answer.
    pub fn retry_answer(&mut self) {
        self.sync_session();
        let Some((origin, on)) = self.page_origin() else { return };
        let answer = provider(&self.core.disk, true);
        self.assistant.connect = None;
        let level_of = self.level_in(origin.profile);
        let Some(session) = self.assistant.session.as_mut() else { return };
        ai_features::before_send(&self.core.disk, session);
        let effects = session.retry(now(), origin, on, level_of);
        let on_device = session.last_was_command();
        self.run_effects(effects, Some((answer, on_device)));
        self.save_chat();
    }

    /// Takes the last question back into the field to change and send again.
    pub fn edit_question(&mut self) {
        if let Some(question) = self.assistant.session.as_mut().and_then(Session::edit_last) {
            self.save_chat();
            self.assistant.write(question);
        }
    }

    pub fn cancel_answer(&mut self) {
        let Some(session) = self.assistant.session.as_mut().filter(|s| chat::view(s).can_cancel) else { return };
        self.assistant.browsing = None;
        let effects = session.apply(Event::Cancel);
        self.run_effects(effects, None);
        self.save_chat();
    }

    fn run_effects(&mut self, effects: Vec<Effect>, mut answer: Option<(Answer, bool)>) {
        for effect in effects {
            match effect {
                Effect::Start { id, request } => {
                    let Some((answer, on_device)) = answer.take() else { continue };
                    let (cancel, stream) = (Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(Stream::default())));
                    let request = ai::Request { system: request.system(), page: None, question: request.user_message() };
                    let (stop, out) = (cancel.clone(), stream.clone());
                    std::thread::spawn(move || {
                        let put = |f: &dyn Fn(&mut Stream)| {
                            if let Ok(mut s) = out.lock() {
                                f(&mut s);
                            }
                        };
                        let mut named = |model: &str| put(&|s| s.model = Some(model.to_owned()));
                        let mut push = |text: &str| put(&|s| s.text.push_str(text));
                        let result = answer(&request, on_device, &stop, &mut named, &mut push).map_err(|e| e.to_string());
                        put(&|s| s.end = Some(result.clone()));
                    });
                    self.assistant.run = Some(Run { id, stream, _cancel: Cancel(cancel) });
                }
                Effect::Stop { id } => drop(self.assistant.run.take_if(|r| r.id == id)),
                Effect::Append { .. } | Effect::Render => {}
            }
        }
    }

    /// Hands what arrived since the last frame to the chat.
    fn pump(&mut self) -> bool {
        let Some(run) = &self.assistant.run else { return false };
        let id = run.id;
        let (model, text, end) = match run.stream.lock() {
            Ok(mut s) => (s.model.take(), std::mem::take(&mut s.text), s.end.take()),
            Err(_) => (None, String::new(), Some(Err("the answer stopped".to_owned()))),
        };
        if model.is_none() && text.is_empty() && end.is_none() {
            return false;
        }
        let Some(session) = self.assistant.session.as_mut() else { return false };
        let mut effects = Vec::new();
        effects.extend(model.into_iter().flat_map(|model| session.apply(Event::AnsweredBy { id, model })));
        if !text.is_empty() {
            effects.extend(session.apply(Event::Chunk { id, text }));
        }
        let ended = end.is_some();
        match end {
            Some(Ok(())) => effects.extend(session.apply(Event::Done { id })),
            Some(Err(message)) => {
                self.assistant.connect = setup_notice(&message);
                effects.extend(session.apply(Event::Failed { id, message }));
            }
            None => {}
        }
        if ended {
            self.assistant.run = None;
        }
        self.run_effects(effects, None);
        if self.assistant.run.is_none() {
            self.save_chat();
        }
        true
    }

    // Saved chats.

    fn save_chat(&mut self) {
        let core = self.core.clone();
        if let Some(session) = self.assistant.session.as_mut() {
            let profile = session.profile();
            session.save_with(&core.disk, |url| core.level(false, profile, Some(url)).unwrap_or(ShieldLevel::Lockdown));
        }
    }

    pub fn new_chat(&mut self) {
        self.cancel_answer();
        self.save_chat();
        self.assistant.end_run();
        self.assistant.chats = false;
        self.assistant.session = self.chat_origin().and_then(|(o, on)| Session::new(o, on));
        self.assistant.write(String::new());
    }

    /// Continues a saved chat at the shown page's level, so a page at Lockdown opens none.
    pub fn open_chat(&mut self, id: Id) {
        let Some((origin, on)) = self.page_origin() else { return };
        self.assistant.chats = false;
        if self.assistant.session.as_ref().and_then(Session::chat) == Some(id) {
            return;
        }
        self.cancel_answer();
        let saved = self.core.disk.chat(origin.profile, id).ok().flatten();
        let Some(session) = saved.and_then(|c| Session::restore(origin, on, &c, self.level_in(origin.profile))) else {
            return self.warn("This chat could not be opened");
        };
        self.assistant.end_run();
        self.assistant.session = Some(session);
        self.save_chat();
        self.assistant.focus = Some("assistant-input");
    }

    pub fn delete_chat(&mut self, id: Id) {
        let Some((profile, open)) = self.assistant.session.as_ref().map(|s| (s.profile(), s.chat())) else { return };
        if self.core.disk.delete_chat(profile, id).is_ok() && open == Some(id) {
            self.forget_chat(profile);
            self.sync_session();
        }
    }

    pub fn rename_chat(&mut self) {
        let (Some((id, title)), Some(session)) = (self.assistant.renaming.take(), &self.assistant.session) else { return };
        if let Err(e) = self.core.disk.rename_chat(session.profile(), id, &title.text) {
            self.warn(chat::rename_problem(&e));
        }
    }

    /// Deletes every chat saved for `profile`, the shown one included.
    pub fn delete_chats(&mut self, profile: Id) {
        match self.core.disk.delete_chats(profile) {
            Ok(()) => self.each_window(|s| s.forget_chat(profile)),
            Err(e) => self.show_toast(format!("The chats could not be deleted: {e}")),
        }
    }

    // What an answer may do, each on the user's own click.

    /// Types the last answer into the page's focused field.
    pub fn insert_answer(&mut self) {
        let text = self.assistant.session.as_ref().and_then(|s| s.last_answer().map(str::to_owned));
        let (Some(text), Some(key), true) = (text, self.model.active, self.assistant_allowed()) else { return };
        let send = self.engine.sink(key, Msg::Assistant);
        self.type_in_page(key, text, move |typed: String| send(Read::Inserted(typed == "1")));
    }

    /// A link in an answer opens only after a question that shows its whole address (S2).
    pub fn answer_link(&mut self, raw: &str, tx: &mut Tx) {
        match links::classify(raw) {
            LinkAction::ConfirmOpen(url) => crate::assistant::ask_link(self, url, tx),
            LinkAction::ConfirmMailto(url) => self.offer_external(url),
            LinkAction::Refuse => self.warn("Tarn does not open this link"),
        }
    }

    /// Opens a confirmed link as a page's, in the chat's own profile only.
    pub fn open_answer_link(&mut self, url: &Url) {
        use engine::nav_policy::{Decision, Source, decide};
        let here = self.assistant.session.as_ref().zip(self.chat_origin()).is_some_and(|(s, (o, _))| s.profile() == o.profile && chat::allowed(o));
        if !here || decide(url, Source::Link) != Decision::Allow {
            return self.warn("Tarn does not open this link");
        }
        if let Some(new) = self.model.new_tab(&self.core, url.as_str(), self.window.web_engine, TabPlacement::Top) {
            self.model.reload_space(&self.core);
            self.set_link(new, Some(None));
            self.select_key(new);
        }
    }

    // Grouping tabs and shortening titles.

    /// Asks for a proposal about the space's tabs with the tools-off provider, checked against the
    /// tabs that were sent; nothing changes before the user agrees to it.
    fn ask_for(&mut self, space: (bool, Id), request: browser_core::cleanup::ai::Request, parse: fn(&str, &HashSet<Id>) -> Result<Proposal, String>) {
        let answer = provider(&self.core.disk, false);
        let (done, result) = channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        std::thread::spawn(move || {
            let req = ai::Request { system: request.system.to_owned(), page: None, question: request.prompt };
            let mut output = String::new();
            let mut push = |text: &str| {
                output.push_str(text);
                if output.len() > ai::grouping::MAX_OUTPUT_BYTES {
                    stop.store(true, Ordering::Relaxed);
                }
            };
            let end = answer(&req, false, &stop, &mut |_| {}, &mut push).map_err(|e| e.to_string());
            done.send(end.and_then(|()| parse(&output, &request.sent))).ok();
        });
        self.assistant.asking = Some(Asking { space, answer: result, _cancel: Cancel(cancel) });
        self.show_toast("Asking the assistant…");
    }

    fn tab_level(&self, t: &store::Tab) -> (String, ShieldLevel) {
        (t.url.clone(), self.model.level_for(&self.core, self.model.key(t), &t.url))
    }

    pub fn group_with_assistant(&mut self) {
        if !self.model.assistant_offered(&self.core, None) {
            return self.show_toast("Turn the assistant on for this profile in Settings › AI first");
        }
        let Some((space, request)) = browser_core::sidebar::assistant_grouping(&self.model, &self.core, |t| self.tab_level(t)) else {
            return self.show_toast("The assistant needs two or more loose web tabs to group");
        };
        self.ask_for(space, request, |output, sent| {
            let visible = |name: String| name.chars().filter(|c| !store::is_invisible(*c)).collect();
            let groups = ai::grouping::parse(output, sent)?.into_iter().map(|g| (visible(g.name), g.tab_ids)).collect();
            Ok(Proposal::Groups(sent.clone(), groups))
        });
    }

    pub fn tidy_titles(&mut self) {
        if !browser_core::sidebar::tidy_offered(&self.model, &self.core) {
            return self.show_toast("Tidy Tab Titles needs its switch in Settings › AI and a pinned tab you have not named");
        }
        let Some((space, request)) = browser_core::sidebar::assistant_titles(&self.model, &self.core, |t| self.tab_level(t)) else {
            return self.show_toast("No pinned web tab to rename");
        };
        self.ask_for(space, request, |output, sent| ai::titles::parse(output, sent).map(Proposal::Titles));
    }

    fn poll_proposal(&mut self, tx: &mut Tx) -> bool {
        let Some(result) = self.assistant.asking.as_ref().and_then(|a| a.answer.try_recv().ok()) else { return false };
        let Some(space) = self.assistant.asking.take().map(|a| a.space) else { return false };
        match result {
            Err(e) => self.warn(format!("The assistant could not help with the tabs ({e})")),
            Ok(proposal) if browser_core::sidebar::grouping_here(&self.model, &self.core, space) => crate::assistant::ask_proposal(self, space, proposal, tx),
            Ok(_) => {}
        }
        true
    }

    /// Applies what the user agreed to, as one step Undo takes back.
    pub fn apply_proposal(&mut self, space: (bool, Id), proposal: &Proposal) {
        if !browser_core::sidebar::grouping_here(&self.model, &self.core, space) {
            return;
        }
        let done = match proposal {
            Proposal::Groups(sent, groups) => browser_core::sidebar::group_as_proposed(&mut self.model, &self.core, space, sent, groups),
            Proposal::Titles(renames) => browser_core::sidebar::retitle_as_proposed(&mut self.model, &self.core, space, renames),
        };
        self.model.reload_space(&self.core);
        self.sync();
        match done.undo {
            Some(_) => self.offer(done.text, "Undo", |s: &mut State, _| s.undo_step()),
            None => self.tell(done.tone, done.text),
        }
    }

    // Voice (S41): on this device, while the button is held.

    fn voice_origin(&self) -> Option<Origin> {
        self.page_origin().filter(|(_, on)| *on).map(|(o, _)| o)
    }

    pub fn voice_press(&mut self) {
        let draft = self.assistant.input.text.to_string();
        if self.assistant.voice.press(self.voice_origin(), &draft, Instant::now()) != Act::Start {
            if !self.assistant.voice.active() {
                self.warn(chat::NOT_HERE);
            }
            return;
        }
        let (tell, heard) = channel();
        // A report of an earlier press goes to a receiver that is gone.
        self.assistant.heard = Some(heard);
        engine::listen::listen(move |h| drop(tell.send(h)));
    }

    pub fn voice_release(&mut self) {
        if self.assistant.voice.release() == Act::Stop {
            engine::listen::stop();
        }
    }

    fn poll_voice(&mut self) -> bool {
        if !self.assistant.voice.active() {
            return false;
        }
        if self.assistant.voice.check(self.voice_origin(), Instant::now()) == Act::Stop {
            engine::listen::stop();
        }
        let heard: Vec<Heard> = self.assistant.heard.as_ref().map(|r| r.try_iter().collect()).unwrap_or_default();
        for h in heard {
            let notice = browser_core::voice::notice(&h);
            if let Some(text) = self.assistant.voice.heard(h) {
                self.assistant.write(text);
                self.assistant.focus = None;
            }
            if let Some(notice) = notice {
                self.warn(notice);
            }
        }
        true
    }

    // Browse for Me (S40).

    pub fn browse_for_me(&mut self) {
        self.sync_session();
        if !self.assistant.view().is_some_and(|v| v.can_send) || !self.chat_offers(AiFeature::Browse) {
            return;
        }
        let (Some((origin, _)), Some((profile, _))) = (self.page_origin(), self.chat_origin()) else { return };
        let question = self.assistant.input.text.to_string();
        let engine = &browser_core::command::ENGINES[self.search_engine()];
        let (browse, search) = match Browse::start(&self.core.disk, origin, profile.level, engine, &question) {
            Ok(started) => started,
            Err(why) => return self.chat_status(Err(why)),
        };
        // Its pages refuse every download, so the store never reports one.
        let Some(data) = crate::native::DataStore::ephemeral(Rc::new(|_| {})).map(Rc::new) else { return };
        crate::filters::apply_to(&self.core, &data);
        let status = browse.status();
        self.assistant.browsing = Some(Browsing {
            browse,
            profile: origin.profile,
            page: 0,
            deadline: Instant::now(),
            committed: false,
            reading: false,
            view: None,
            data,
            waits: None,
        });
        self.assistant.input = TextEdit::new("");
        self.chat_status(Ok(Some(status)));
        self.browse_load(&search, true);
    }

    /// Shows how far the run is, ends it with `Ok(None)`, or says why it did not start.
    fn chat_status(&mut self, status: Result<Option<String>, &str>) {
        let Some(session) = self.assistant.session.as_mut() else { return };
        let effects = match status {
            Ok(status) => session.browsing(status),
            Err(why) => session.notify(why),
        };
        self.run_effects(effects, None);
    }

    /// Loads `url` as a page's link in a new hidden page, in place of the one before; every
    /// address and redirect hop must pass `Browse::may_load`.
    fn browse_load(&mut self, url: &Url, next_page: bool) {
        let Some(mut run) = self.assistant.browsing.take() else { return };
        run.view = None;
        run.page += 1;
        (run.committed, run.reading) = (false, false);
        if next_page {
            run.deadline = Instant::now() + Duration::from_millis(browse::PAGE_TIMEOUT_MS);
        }
        run.waits = Some(url.clone());
        self.assistant.browsing = Some(run);
        self.browse_open();
    }

    /// Makes the hidden page, or comes back later while Chromium opens its store.
    fn browse_open(&mut self) {
        let Some(run) = self.assistant.browsing.as_ref().filter(|r| r.waits.is_some()) else { return };
        if self.hidden_waits(run.profile, &run.data) {
            return;
        }
        let ai = self.core.profiles.borrow().get(&(false, run.profile)).is_some_and(|rt| rt.profile.ai_enabled);
        let view = run.waits.as_ref().filter(|_| ai).and_then(|url| {
            let (page, send) = (run.page, self.engine.sink(TabKey { private: false, id: 0 }, Msg::Assistant));
            let level_of = self.level_in(run.profile);
            let gate = Rc::new(move |u: &Url| Browse::may_load(u, &level_of));
            self.hidden_page(run.profile, &run.data, &self.assistant.slot, url, gate, move |e| send(Read::Browse(page, e)))
        });
        let made = view.is_some();
        if let Some(run) = self.assistant.browsing.as_mut() {
            (run.view, run.waits) = (view, None);
        }
        if !made {
            self.browse_skipped();
        }
    }

    fn browse_event(&mut self, page: u64, event: engine::Event) {
        let Some(profile) = self.assistant.browsing.as_ref().filter(|r| r.page == page).map(|r| r.profile) else { return };
        let level_of = self.level_in(profile);
        let send = self.engine.sink(TabKey { private: false, id: 0 }, Msg::Assistant);
        let Some(run) = self.assistant.browsing.as_mut() else { return };
        run.committed |= matches!(event, engine::Event::Committed { .. });
        match event.hidden_step(run.committed) {
            HiddenStep::Read(url, title) if !run.reading => match (run.browse.script(&url, &level_of), &run.view) {
                (Some(script), Some(view)) => {
                    run.reading = true;
                    view.agent(&script, move |answer| send(Read::Browsed(page, url.clone(), title.clone(), answer)));
                }
                _ => self.browse_skipped(),
            },
            HiddenStep::Rebuild(url) if Browse::may_load(&url, &level_of) => self.browse_load(&url, false),
            HiddenStep::Rebuild(_) | HiddenStep::Skip => self.browse_skipped(),
            HiddenStep::Read(..) | HiddenStep::Keep => {}
        }
    }

    fn browse_read(&mut self, page: u64, shown: &Url, title: &str, answer: &str) {
        let Some(profile) = self.assistant.browsing.as_ref().filter(|r| r.page == page && r.reading).map(|r| r.profile) else { return };
        let level_of = self.level_in(profile);
        let Some(run) = self.assistant.browsing.as_mut() else { return };
        let next = run.browse.answered(shown, title, answer, level_of);
        self.browse_next(next);
    }

    fn browse_skipped(&mut self) {
        let Some(run) = self.assistant.browsing.as_mut() else { return };
        let next = run.browse.skipped();
        self.browse_next(next);
    }

    fn browse_next(&mut self, next: Option<Url>) {
        let Some(url) = next else { return self.browse_done() };
        let status = self.assistant.browsing.as_ref().map(|r| r.browse.status());
        self.chat_status(Ok(status));
        self.browse_load(&url, true);
    }

    /// Drops the page and its store, then sends the question with the pages read.
    fn browse_done(&mut self) {
        let Some(Browsing { browse, view, data, .. }) = self.assistant.browsing.take() else { return };
        drop(view);
        drop(data);
        let question = browse.question().to_owned();
        let pages = browse.finish(&self.core.disk);
        let origin = self.page_origin();
        let answer = provider(&self.core.disk, true);
        self.assistant.connect = None;
        let (Some((origin, on)), Ok(pages)) = (origin, pages) else {
            self.chat_status(Ok(None));
            return self.chat_status(Err(browse::NOT_ALLOWED));
        };
        let level_of = self.level_in(origin.profile);
        let Some(session) = self.assistant.session.as_mut() else { return };
        ai_features::before_send(&self.core.disk, session);
        let effects = session.browse_send(pages, &question, now(), origin, on, level_of);
        self.run_effects(effects, Some((answer, false)));
        self.save_chat();
    }
}

impl State {
    /// A chat with an answer beside sample tabs, for the headless `--snap` scenes; nothing is sent.
    pub fn demo_assistant(&mut self) {
        self.demo_tabs();
        let Some((_, profile)) = self.model.profile() else { return };
        self.show_assistant(true);
        self.set_profile_ai(profile, true);
        let answer = "## What a tarn is\nA **tarn** is a small mountain lake in a hollow a glacier carved out.\n\n- Cold, clear water\n- Often without a stream flowing in\n\nMore at [Wikipedia](https://en.wikipedia.org/wiki/Tarn_(lake)). In code: `lake.depth()`\n\n```\nlet deep = 40;\n```";
        let turn = |you, text: &str| store::ChatTurn { you, text: text.into(), interrupted: false, by: (!you).then(|| "Claude".into()), command: false };
        let turns = [turn(true, "What is a tarn?"), turn(false, answer)];
        if let Ok(id) = self.core.disk.save_chat(profile, None, Some("What is a tarn?"), &turns, &[]) {
            self.open_chat(id);
        }
        let page = Pill::Page { url: "https://en.wikipedia.org/wiki/Tarn_(lake)".into(), title: "Tarn (lake)".into(), text: "A tarn is a lake. ".repeat(200) };
        if let Some((origin, _)) = self.page_origin() {
            self.add_pill(origin, page);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::tests::fresh;

    /// What `Model::assistant_origin` says of a profile that is open, from what is stored of it.
    pub fn stored_origin(s: &State, page: Option<&str>) -> Option<Origin> {
        let (private, profile) = s.model.profile()?;
        let store = s.core.store(private);
        let host = page.and_then(|u| Url::parse(u).ok()?.host_str().map(str::to_owned));
        let level = host.and_then(|h| store.site_override(profile, &h).ok().flatten()).or_else(|| Some(store.profile(profile).ok()?.shield_level))?;
        let kind = match (s.model.burner_shown(), private) {
            (true, _) => chat::ProfileKind::Burner,
            (_, true) => chat::ProfileKind::Private,
            _ => chat::ProfileKind::Normal,
        };
        Some(Origin { profile, kind, level })
    }

    /// A page in a profile whose assistant is on, with the chat open.
    fn chatting() -> (State, Id) {
        let mut s = fresh();
        s.new_tab("https://a.test/");
        let (_, profile) = s.model.profile().unwrap();
        s.show_assistant(true);
        assert!(s.assistant.session.is_none() && !s.assistant_allowed(), "off until the user turns it on");
        s.set_profile_ai(profile, true);
        assert!(s.assistant.session.is_some() && s.assistant_allowed());
        (s, profile)
    }

    fn page(url: &str) -> Pill {
        Pill::Page { url: url.into(), title: "A".into(), text: "words".into() }
    }

    #[test]
    fn a_private_space_a_burner_and_ai_off_end_the_chat() {
        for leave in [State::private_space as fn(&mut State), State::open_burner] {
            let (mut s, _) = chatting();
            leave(&mut s);
            s.new_tab("https://b.test/");
            s.show_assistant(true);
            assert!(s.assistant.session.is_none() && !s.assistant_allowed());
            assert!(s.selection_commands(s.model.active.unwrap()).is_none(), "its page menu offers nothing");
        }
        let (mut s, profile) = chatting();
        s.set_profile_ai(profile, false);
        assert!(s.assistant.session.is_none());
    }

    #[test]
    fn a_note_goes_into_the_chat_only_where_the_assistant_is_allowed() {
        use crate::library::Shelf;
        let (mut s, profile) = chatting();
        let note = s.core.disk.save_note(profile, None, "Reef", "Day 1").unwrap();
        s.show_shelf(Shelf::Notes);
        crate::library::entries::menu(&mut s, note.id, "note".into(), &mut Tx::default());
        crate::menus::pick(&mut s, "ask", &mut Tx::default());
        assert!(s.library.shelf.is_none());
        assert_eq!(s.assistant.view().unwrap().chips.len(), 1);
        s.site_shield(Some(ShieldLevel::Lockdown));
        s.remove_pill(0);
        s.ask_note(&note);
        assert!(s.assistant.view().unwrap().chips.is_empty());
    }

    #[test]
    fn a_pinch_summarises_only_a_page_that_was_not_zoomed_in() {
        use crate::tools::Answer::{Pinched, Unzoomed};
        let (mut s, profile) = chatting();
        s.show_assistant(false);
        let key = s.model.active.unwrap();
        s.tool_answer(key, Pinched(None));
        s.tool_answer(key, Pinched(Some(0.4)));
        assert!(!s.assistant.open, "zoomed in, or not known yet");
        s.tool_answer(key, Unzoomed);
        s.tool_answer(key, Pinched(Some(0.9)));
        s.tool_answer(key, Pinched(Some(0.4)));
        assert!(!s.assistant.open, "one pinch, and it was too small");
        s.tool_answer(key, Unzoomed);
        s.tool_answer(key, Pinched(Some(0.4)));
        assert!(s.assistant.open);
        s.set_profile_ai(profile, false);
        s.show_assistant(false);
        s.tool_answer(key, Unzoomed);
        s.tool_answer(key, Pinched(Some(0.4)));
        assert!(!s.assistant.open, "off");
    }

    #[test]
    fn a_lockdown_page_is_neither_attached_nor_asked_about() {
        let (mut s, _) = chatting();
        s.site_shield(Some(ShieldLevel::Lockdown));
        assert!(!s.assistant_allowed());
        s.ask_page(None);
        assert!(s.assistant.view().unwrap().chips.is_empty());
        s.assistant.input = TextEdit::new("What is this?");
        s.submit_question();
        assert!(s.assistant.run.is_none(), "nothing is sent from it");
    }

    #[test]
    fn a_page_read_for_the_chat_is_dropped_once_its_tab_shows_another() {
        let (mut s, _) = chatting();
        let key = s.model.active.unwrap();
        let (origin, _) = s.page_origin().unwrap();
        s.assistant_read(key, Read::Pill { origin, pill: page("https://b.test/"), command: None });
        assert!(s.assistant.view().unwrap().chips.is_empty());
        s.assistant_read(key, Read::Pill { origin, pill: page("https://a.test/"), command: Some(commands::SUMMARIZE) });
        assert_eq!(s.assistant.view().unwrap().chips.len(), 1);
        assert_eq!(&*s.assistant.input.text, "/Summarize ", "the command waits for Send");
    }

    #[test]
    fn return_completes_a_half_typed_command_before_it_sends() {
        let (mut s, _) = chatting();
        s.assistant.input = TextEdit::new("/summ");
        assert_eq!(s.slash_menu()[0].0, "Summarize");
        s.submit_question();
        assert_eq!(&*s.assistant.input.text, "/Summarize ");
        s.assistant.slash_closed = true;
        assert!(s.slash_menu().is_empty());
    }

    #[test]
    fn a_link_in_an_answer_opens_only_in_the_chats_own_profile() {
        let (mut s, _) = chatting();
        let url = Url::parse("https://link.test/").unwrap();
        s.open_answer_link(&url);
        let key = s.model.active.unwrap();
        assert_eq!(s.active_tab().unwrap().host, "link.test");
        assert_eq!(browser_core::tabs::link_opener(&s.core, key), Some(None), "it loads as a page's link, not as the user's own");
        s.private_space();
        s.open_answer_link(&url);
        assert!(s.current().tabs.is_empty());
    }

    #[test]
    fn deleting_the_chats_ends_the_one_shown_without_saving_it_again() {
        let (mut s, profile) = chatting();
        s.demo_assistant();
        assert_eq!(s.core.disk.chat_titles(profile).unwrap().len(), 1);
        s.delete_chats(profile);
        s.poll_assistant(&mut Tx::default());
        assert!(s.core.disk.chat_titles(profile).unwrap().is_empty());
        assert!(s.assistant.session.as_ref().unwrap().chat().is_none());
    }

    #[test]
    fn a_link_preview_is_summarised_only_with_its_switch_on_and_while_it_shows_the_page() {
        let (mut s, profile) = chatting();
        s.open_peek(s.model.active, "https://news.test/a", None);
        let peek = s.tools.peek.as_ref().unwrap().key;
        assert!(s.peek_summary().is_none(), "off by default");
        AiFeature::Summary.set(&s.core.disk, profile, true);
        let (key, origin, url) = s.peek_summary().unwrap();
        assert_eq!((key, url.as_str()), (peek, "https://news.test/a"));
        s.assistant_read(peek, Read::Summary { origin, pill: page("https://other.test/") });
        assert!(s.assistant.view().unwrap().rows.is_empty(), "a page the preview left");
        AiFeature::Summary.set(&s.core.disk, profile, false);
        s.assistant_read(peek, Read::Summary { origin, pill: page("https://news.test/a") });
        assert!(s.assistant.view().unwrap().rows.is_empty() && s.assistant.run.is_none(), "switched off meanwhile");
        AiFeature::Summary.set(&s.core.disk, profile, true);
        for local in ["http://192.168.1.1/", "http://localhost:3000/"] {
            s.close_peek();
            s.open_peek(None, local, None);
            assert!(s.tools.peek.is_some() && s.peek_summary().is_none(), "{local}");
        }
        s.close_peek();
        s.private_space();
        s.open_peek(None, "https://news.test/a", None);
        assert!(s.peek_summary().is_none(), "never in a private space");
    }

    #[test]
    fn an_event_is_attached_only_with_its_switch_on_and_for_its_own_profile() {
        let (mut s, profile) = chatting();
        let event = calendar::Event { title: "Review".into(), start: 1, end: 2, ..calendar::Event::default() };
        s.attach_event(profile, &event);
        assert!(s.assistant.view().unwrap().chips.is_empty(), "off by default");
        AiFeature::Calendar.set(&s.core.disk, profile, true);
        s.attach_event(profile + 1, &event);
        assert!(s.assistant.view().unwrap().chips.is_empty(), "another profile's");
        s.attach_event(profile, &event);
        assert_eq!(s.assistant.view().unwrap().chips, ["Event 1: Review"]);
        s.site_shield(Some(ShieldLevel::Lockdown));
        s.remove_pill(0);
        s.attach_event(profile, &event);
        assert!(s.assistant.view().unwrap().chips.is_empty(), "never on a Lockdown page");
    }

    #[test]
    fn optional_features_stay_off_until_switched_on() {
        let (s, profile) = chatting();
        for feature in AiFeature::ALL {
            assert!(!s.chat_offers(feature), "{feature:?}");
        }
        AiFeature::History.set(&s.core.disk, profile, true);
        assert!(s.chat_offers(AiFeature::History));
    }
}
