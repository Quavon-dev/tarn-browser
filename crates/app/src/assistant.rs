// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ai::local::Model;
use ai::markdown::{Block, Span};
use browser_core::ai_features::AiFeature;
use browser_core::assistant::links::{self, LinkAction};
use browser_core::assistant::settings::{self as ai_settings, Provider as Choice};
use browser_core::assistant::{self as core, ChatView, Effect, Event, Origin, Pill, ProfileKind, Role, Session, commands};
use browser_core::tabs::TabKey;
use gpui::ScrollHandle;
use gpui::{
    AnyElement, AppContext, ClipboardItem, Context, Entity, Focusable, FontStyle, FontWeight, HighlightStyle, InteractiveElement, InteractiveText, IntoElement,
    ParentElement, PromptLevel, Rgba, StatefulInteractiveElement, StrikethroughStyle, Styled, StyledText, Subscription, Task, UnderlineStyle, Window, actions,
    div, prelude::FluentBuilder, px,
};
use shield::ShieldLevel;
use ui::controls::Depth;
use ui::controls::{button, caption, field, icon_button, icon_frame, note, row_action, segment, segmented, shown_on_hover, tab_stop, text_lines, tooltip};
use ui::icon::{Icon, icon};
use ui::motion::hover_fill;
use ui::motion::{FADE, SLIDE, progress};
use ui::text::OneLine;
use ui::text_input::{TextInput, TextInputEvent};
use ui::theme::{TEXT, TEXT_SMALL, TEXT_TITLE, Theme};
use url::Url;

use crate::browser::{Browser, Msg};
use crate::settings::SettingsPane;

mod browse;

actions!(tarn, [ToggleAssistant, Ask, AskPage, AskByVoice]);

pub(crate) const WIDTH: f32 = 340.;
/// Streamed text reaches the chat at most this often, about once a frame.
const FRAME: Duration = Duration::from_millis(16);

/// One answer from the provider chosen in Settings › Extensions & AI, or the on-device model for a command
/// (`ai::local::answer`), naming the model that answers first; blocks, so it runs off the UI thread.
pub(crate) type Answer = Box<dyn FnOnce(&ai::Request, bool, &AtomicBool, &mut dyn FnMut(&str), &mut dyn FnMut(&str)) -> Result<(), ai::AiError> + Send>;

#[derive(Default)]
struct Stream {
    model: Option<String>,
    text: String,
    end: Option<Result<(), String>>,
}

/// A running answer; dropping it, also with the window, stops the answer's thread.
struct Run {
    id: u64,
    _cancel: Cancel,
    stream: Arc<Mutex<Stream>>,
    _pump: Task<()>,
}

struct Cancel(Arc<AtomicBool>);

impl Drop for Cancel {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

type Parsed = (String, Rc<Vec<Block>>);

pub(crate) struct Assistant {
    open: bool,
    toggled: Option<Instant>,
    from: f32,
    session: Option<Session>,
    input: Entity<TextInput>,
    run: Option<Run>,
    /// A send found no connected provider; the column offers Settings › Extensions & AI.
    /// What to set up in Settings › Extensions & AI before a question can be sent.
    connect: Option<&'static str>,
    /// The tab picker is open.
    picking: bool,
    /// Clean Up's grouping request, stopped once this window closes.
    grouping: Option<Cancel>,
    /// Each answer row's text and its parsed blocks, parsed again only when the text changed.
    parsed: RefCell<HashMap<usize, Parsed>>,
    /// The saved chats list is shown in place of the chat.
    chats: bool,
    chat_search: Entity<TextInput>,
    rename: Entity<TextInput>,
    renaming: Option<store::Id>,
    /// The provider and model picker above the question field is open.
    models: bool,
    /// The question starts with `/`, so the column lists commands.
    slash: bool,
    /// The command the `/` menu has selected, by its place in the menu.
    slash_ix: usize,
    /// The chat's rows, kept at the newest while an answer streams.
    scroll: ScrollHandle,
    menu_scroll: ScrollHandle,
    rows_seen: Cell<usize>,
    /// The saved chat's title as last read, for the header.
    title: RefCell<Option<(store::Id, String)>>,
    /// The provider, Claude model and all-access mode, read again only when a setting changed.
    choice: Cell<Option<(u64, Choice, usize, bool)>>,
    /// The voice question's press, its round (reports from an earlier round are dropped) and
    /// the hold-to-talk button's focus.
    voice: browser_core::voice::Voice,
    voice_round: u64,
    mic: gpui::FocusHandle,
    /// Browse for Me's run, while it loads pages (S40).
    browse: Option<browse::Run>,
    _inputs: [Subscription; 3],
}

impl Assistant {
    fn blocks(&self, row: usize, text: &str) -> Rc<Vec<Block>> {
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

    pub(crate) fn new(window: &mut Window, cx: &mut Context<Browser>) -> Self {
        let input = cx.new(|cx| TextInput::new("Ask anything, or type / for commands", cx));
        let submit = cx.subscribe_in(&input, window, |b: &mut Browser, input, event, window, cx| match event {
            TextInputEvent::Submit => {
                let typed = input.read(cx).text().to_owned();
                if commands::slash(&typed, &b.chat_commands()).is_some() || !b.pick_command(false, cx) {
                    b.send_question(cx);
                }
            }
            TextInputEvent::Cancel if !b.slash_menu(cx).is_empty() => {
                b.assistant.slash = false;
                cx.notify();
            }
            TextInputEvent::Cancel => b.toggle_assistant(false, window, cx),
            TextInputEvent::Up | TextInputEvent::Down => {
                let shown = b.slash_menu(cx).len();
                if shown > 0 {
                    let at = b.assistant.slash_ix.min(shown - 1);
                    b.assistant.slash_ix = if matches!(event, TextInputEvent::Up) { at.saturating_sub(1) } else { (at + 1).min(shown - 1) };
                    cx.notify();
                }
            }
            TextInputEvent::Changed => {
                let slash = input.read(cx).text().trim_start().starts_with('/');
                b.assistant.slash_ix = 0;
                if slash || b.assistant.slash {
                    b.assistant.slash = slash;
                    cx.notify();
                }
            }
            _ => {}
        });
        let chat_search = cx.new(|cx| TextInput::new("Search chats", cx));
        let rename = cx.new(|cx| TextInput::new("Title", cx));
        let search = cx.subscribe(&chat_search, |_: &mut Browser, _, event, cx| {
            if matches!(event, TextInputEvent::Changed) {
                cx.notify();
            }
        });
        let renamed = cx.subscribe(&rename, |b: &mut Browser, _, event, cx| match event {
            TextInputEvent::Submit => b.rename_chat(cx),
            TextInputEvent::Cancel => {
                b.assistant.renaming = None;
                cx.notify();
            }
            _ => {}
        });
        Assistant {
            open: false,
            toggled: None,
            from: 0.,
            session: None,
            input,
            run: None,
            connect: None,
            picking: false,
            grouping: None,
            parsed: RefCell::default(),
            chats: false,
            chat_search,
            rename,
            renaming: None,
            models: false,
            slash: false,
            slash_ix: 0,
            scroll: ScrollHandle::new(),
            menu_scroll: ScrollHandle::new(),
            rows_seen: Cell::new(0),
            title: RefCell::default(),
            choice: Cell::default(),
            voice: browser_core::voice::Voice::default(),
            voice_round: 0,
            mic: cx.focus_handle(),
            browse: None,
            _inputs: [submit, search, renamed],
        }
    }
}

pub(crate) fn listen(root: gpui::Div, cx: &mut Context<Browser>) -> gpui::Div {
    root.on_action(cx.listener(|b, _: &ToggleAssistant, w, cx| b.toggle_assistant(!b.assistant.open, w, cx)))
        .on_action(cx.listener(|b, _: &Ask, w, cx| b.toggle_assistant(true, w, cx)))
        .on_action(cx.listener(|b, _: &AskPage, w, cx| b.ask_page(w, cx)))
        .on_action(cx.listener(|b, _: &AskByVoice, w, cx| {
            b.toggle_assistant(true, w, cx);
            b.assistant.mic.focus(w);
        }))
}

impl Browser {
    /// The profile's AI switch, for a normal profile only; off ends its chat in every window.
    pub(crate) fn set_profile_ai(&mut self, id: store::Id, on: bool, cx: &mut Context<Self>) {
        if self.store(false).set_profile_ai(id, on).is_err() {
            return;
        }
        if let Some(rt) = self.core.profiles.borrow_mut().get_mut(&(false, id)) {
            rt.profile.ai_enabled = on;
        }
        self.sync_session();
        self.sync_assistant_menus();
        crate::shared::others(cx, |b, _, cx| {
            b.sync_session();
            b.sync_assistant_menus();
            cx.notify();
        });
        cx.notify();
    }

    /// The current space's profile as the assistant sees it, at the profile's Shield level, and
    /// whether its AI switch is on.
    pub(crate) fn assistant_origin(&self) -> Option<(Origin, bool)> {
        let space = self.model.current_space()?;
        let rt = self.current_loaded()?;
        let kind = if self.model.burner_shown() {
            ProfileKind::Burner
        } else if space.private {
            ProfileKind::Private
        } else {
            ProfileKind::Normal
        };
        Some((Origin { profile: rt.profile.id, kind, level: rt.profile.shield_level }, rt.profile.ai_enabled))
    }

    /// Where a send made now comes from: the active page's effective Shield level, its per-site
    /// setting included.
    fn page_origin(&self) -> Option<(Origin, bool)> {
        let (mut origin, on) = self.assistant_origin()?;
        if let Some((key, url)) = self.model.active.and_then(|k| self.tab_url(k).map(|u| (k, u))) {
            origin.level = self.level_for_tab(key, &url);
        }
        Some((origin, on))
    }

    fn voice_origin(&self) -> Option<Origin> {
        self.page_origin().filter(|(_, on)| *on).map(|(o, _)| o)
    }

    /// The hold-to-talk press (S41): listens on this device until the release or 30 s.
    fn voice_press(&mut self, cx: &mut Context<Self>) {
        use browser_core::voice::Act;
        let draft = self.assistant.input.read(cx).text().to_owned();
        if self.assistant.voice.press(self.voice_origin(), &draft, Instant::now()) != Act::Start {
            if !self.assistant.voice.active() {
                self.show_toast_as(browser_core::toast::Tone::Warning, core::NOT_HERE, None, cx);
            }
            return;
        }
        self.assistant.voice_round += 1;
        let round = self.assistant.voice_round;
        let (tx, mut rx) = futures::channel::mpsc::unbounded();
        engine::listen::listen(move |heard| drop(tx.unbounded_send(heard)));
        cx.spawn(async move |this, cx| {
            use futures::StreamExt;
            while let Some(heard) = rx.next().await {
                if this.update(cx, |b, cx| b.voice_heard(round, heard, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(250)).await;
                if !this.update(cx, |b, cx| b.voice_tick(round, cx)).unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    /// The window closes: the recogniser stops now and nothing it heard is kept.
    pub(crate) fn abandon_voice(&mut self) {
        if self.assistant.voice.abandon() == browser_core::voice::Act::Stop {
            engine::listen::stop();
        }
    }

    fn voice_release(&mut self, cx: &mut Context<Self>) {
        if self.assistant.voice.release() == browser_core::voice::Act::Stop {
            engine::listen::stop();
            cx.notify();
        }
    }

    /// Stops a press at 30 s or once its page or space may no longer use the assistant; whether
    /// the indicator still shows.
    fn voice_tick(&mut self, round: u64, cx: &mut Context<Self>) -> bool {
        if round != self.assistant.voice_round {
            return false;
        }
        if self.assistant.voice.check(self.voice_origin(), Instant::now()) == browser_core::voice::Act::Stop {
            engine::listen::stop();
        }
        cx.notify();
        self.assistant.voice.active()
    }

    fn voice_heard(&mut self, round: u64, heard: browser_core::voice::Heard, cx: &mut Context<Self>) {
        if round != self.assistant.voice_round {
            return;
        }
        let notice = browser_core::voice::notice(&heard);
        if let Some(text) = self.assistant.voice.heard(heard) {
            self.assistant.input.update(cx, |i, cx| {
                i.set_text(text, cx);
                i.append_selected("", cx);
            });
        }
        if let Some(notice) = notice {
            self.show_toast_as(browser_core::toast::Tone::Warning, notice, None, cx);
        }
        cx.notify();
    }

    pub(crate) fn assistant_allowed(&self) -> bool {
        self.page_origin().is_some_and(|(o, on)| on && core::allowed(o))
    }

    /// Ends the chat of `profile` once the profile or its data is deleted.
    pub(crate) fn forget_assistant(&mut self, profile: store::Id) {
        if self.assistant.session.as_ref().is_some_and(|s| s.profile() == profile) {
            self.end_run();
            self.assistant.session = None;
        }
    }

    fn end_run(&mut self) {
        self.assistant.run = None;
        self.assistant.browse = None;
        self.assistant.connect = None;
    }

    /// A chat for the current profile; switching to another profile, a private space or a burner
    /// ends the one before.
    fn sync_session(&mut self) {
        let origin = self.assistant_origin();
        let keep = match (&self.assistant.session, origin) {
            (Some(s), Some((o, on))) => on && core::allowed(o) && s.profile() == o.profile,
            _ => false,
        };
        if keep {
            return;
        }
        self.save_chat();
        self.end_run();
        self.assistant.session = origin.and_then(|(o, on)| Session::new(o, on));
    }

    pub(crate) fn toggle_assistant(&mut self, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.assistant.open != open {
            self.assistant.from = self.assistant_shown();
            self.assistant.toggled = Some(Instant::now());
            self.layout_moving(if self.pref(crate::prefs::Pref::ReduceMotion) { Duration::ZERO } else { SLIDE });
        }
        self.assistant.open = open;
        if open {
            self.sync_session();
            if let Some(host) = &self.host {
                host.focus();
            }
            window.focus(&self.assistant.input.focus_handle(cx));
        } else {
            self.refocus = true;
            self.voice_release(cx);
        }
        cx.notify();
    }

    /// The saved chat the open assistant shows.
    pub(crate) fn shown_chat(&self) -> Option<store::Id> {
        self.assistant.open.then(|| self.assistant.session.as_ref().and_then(Session::chat)).flatten()
    }

    /// How far the column is shown, from 0 to 1, as it slides.
    pub(crate) fn assistant_shown(&self) -> f32 {
        let a = &self.assistant;
        let duration = if self.pref(crate::prefs::Pref::ReduceMotion) { FADE } else { SLIDE };
        let t = a.toggled.map_or(1., |at| progress(at, duration));
        browser_core::layout::slide_at(a.from, if a.open { 1. } else { 0. }, t)
    }

    /// Opens the chat with the active page as a pill. A page the assistant may not see is never
    /// read; the session says why it was not added.
    pub(crate) fn ask_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.attach_page(None, window, cx);
    }

    /// A trackpad pinch on a page: `None` as it starts, then the fingers' last spread over their first.
    pub(crate) fn page_pinched(&mut self, scale: Option<f64>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(scale) = scale else {
            self.pinch_from = None;
            let Some(key) = self.model.active else { return };
            if let Some(view) = self.views.get(&key).filter(|_| self.assistant_offered_on(key)) {
                let events = self.events.clone();
                view.page_scale(move |s| {
                    if browser_core::gesture::unzoomed(s) {
                        events.unbounded_send(Msg::PinchUnzoomed(key)).ok();
                    }
                });
            }
            return;
        };
        let from = self.pinch_from.take().filter(|key| self.model.active == Some(*key) && self.assistant_offered_on(*key));
        if from.is_some() && browser_core::gesture::summarises(scale) {
            self.attach_page(Some(commands::SUMMARIZE), window, cx);
        }
    }

    pub(crate) fn pinch_unzoomed(&mut self, key: TabKey) {
        if self.model.active == Some(key) {
            self.pinch_from = Some(key);
        }
    }

    fn assistant_offered_on(&self, key: TabKey) -> bool {
        self.tab_url(key)
            .is_some_and(|url| Url::parse(&url).is_ok_and(|u| matches!(u.scheme(), "http" | "https")) && self.model.assistant_offered(&self.core, Some(&url)))
    }

    /// `ask_page`, with `command` put in an empty question field once the chat holds the page.
    fn attach_page(&mut self, command: Option<&'static str>, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_assistant(true, window, cx);
        let Some(key) = self.model.active else { return };
        let (Some(profile), Some(url)) = (self.profile_of(key), self.tab_url(key).and_then(|u| Url::parse(&u).ok())) else { return };
        if !matches!(url.scheme(), "http" | "https") {
            return;
        }
        let kind = match self.assistant_origin() {
            Some((o, _)) => o.kind,
            None => return,
        };
        let origin = Origin { profile, kind, level: self.level_for_tab(key, url.as_str()) };
        let title = self.model.tab(key).map(|t| t.title.clone()).unwrap_or_default();
        let view = self.views.get(&key).cloned();
        match view {
            Some(view) if core::allowed(origin) => {
                let events = self.events.clone();
                let page = url.to_string();
                view.page_text(&url, core::MAX_PILL_BYTES, move |read, text| {
                    if core::read_here(&read, Some(&page)) {
                        events.unbounded_send(Msg::AssistantPill(key, origin, Pill::Page { url: page.clone(), title: title.clone(), text }, command)).ok();
                    }
                });
            }
            _ => self.add_pill(origin, Pill::Page { url: url.to_string(), title, text: String::new() }, cx),
        }
    }

    /// Adds a pill `key`'s page answered, while the tab still shows the page it was read from.
    pub(crate) fn add_read_pill(&mut self, key: TabKey, origin: Origin, pill: Pill, command: Option<&'static str>, cx: &mut Context<Self>) {
        let (Pill::Page { url, .. } | Pill::Tab { url, .. }) = &pill else { return };
        if !core::read_here(url, self.tab_url(key).as_deref()) {
            return;
        }
        self.add_pill(origin, pill.clone(), cx);
        let held = self.assistant.session.as_ref().is_some_and(|s| s.holds(&pill));
        if let Some(name) = command.filter(|_| held && self.assistant.input.read(cx).text().trim().is_empty()) {
            self.assistant.input.update(cx, |i, cx| {
                i.set_text(format!("/{name} "), cx);
                i.append_selected("", cx);
            });
        }
    }

    /// Whether the chat offers History: the assistant is allowed here and its switch is on (S38).
    fn history_offered(&self) -> bool {
        self.assistant_allowed() && self.assistant.session.as_ref().is_some_and(|s| AiFeature::History.on(&self.core.disk, s.profile()))
    }

    /// Adds the profile's history that matches the question field, searched on this computer.
    fn add_history(&mut self, cx: &mut Context<Self>) {
        let Some((origin, true)) = self.page_origin().filter(|_| self.history_offered()) else { return };
        let query = self.assistant.input.read(cx).text().to_owned();
        let shell = &self.core;
        let level_of = |url: &Url| shell.level(false, origin.profile, Some(url)).unwrap_or(ShieldLevel::Lockdown);
        let found = browser_core::ai_features::history_pill(&shell.disk, origin.profile, &query, level_of);
        if let Some(session) = self.assistant.session.as_mut() {
            let effects = session.add_history(origin, &query, found);
            self.run_effects(effects, None, cx);
        }
    }

    pub(crate) fn add_pill(&mut self, origin: Origin, pill: Pill, cx: &mut Context<Self>) {
        if let Some(session) = self.assistant.session.as_mut() {
            let effects = session.apply(Event::AddPill(origin, pill));
            self.run_effects(effects, None, cx);
        }
    }

    /// What `key`'s selection menu offers the assistant for its page now (`Model::assistant_menu`).
    pub(crate) fn sync_assistant_menu(&self, key: TabKey) {
        if let Some(view) = self.views.get(&key) {
            view.set_assistant_menu(self.tab_url(key).and_then(|url| self.model.assistant_menu(&self.core, &url)));
        }
    }

    pub(crate) fn sync_assistant_menus(&self) {
        self.views.keys().for_each(|key| self.sync_assistant_menu(*key));
    }

    /// Ask Assistant about Selection, or one of its commands, from `key`'s page menu: the selection
    /// is read in the page's isolated world only where the assistant may see the page now.
    pub(crate) fn ask_selection(&mut self, key: TabKey, command: Option<String>, cx: &mut Context<Self>) {
        let (Some(view), Some(url)) = (self.views.get(&key).cloned(), self.tab_url(key)) else { return };
        let origin = self.model.assistant_origin(&self.core, Some(&url)).filter(|o| self.profile_of(key) == Some(o.profile));
        let Some(origin) = origin.filter(|_| self.model.assistant_offered(&self.core, Some(&url))) else {
            return self.show_toast_as(browser_core::toast::Tone::Warning, "This page cannot be shared with the assistant.", None, cx);
        };
        let events = self.events.clone();
        view.selected_text(move |read, raw| {
            if core::read_here(&read, Some(&url)) {
                events.unbounded_send(Msg::AssistantSelection(key, origin, read, raw, command.clone())).ok();
            }
        });
    }

    /// Opens the chat with the selection as a pill and, for a command, sends it with that
    /// command's template: one click, one send.
    pub(crate) fn selection_for_assistant(
        &mut self,
        origin: Origin,
        url: &str,
        raw: &str,
        command: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(pill) = core::selection(url, raw) else {
            return self.show_toast_as(browser_core::toast::Tone::Info, "No text that can be shared is selected.", None, cx);
        };
        self.toggle_assistant(true, window, cx);
        self.add_pill(origin, pill.clone(), cx);
        if !self.assistant.session.as_ref().is_some_and(|s| s.holds(&pill)) {
            return;
        }
        let custom = self.core.disk.ai_commands(origin.profile).unwrap_or_default();
        if let Some(template) = command.and_then(|name| commands::for_selection(&custom, &name)) {
            self.send(String::new(), &template, false, cx);
        }
    }

    /// Summarise from a link peek (S39): a chat holding only the peeked page, sent at the level the
    /// peek judged it by. A chat already asked in stays saved and the question typed stays; one with
    /// only attachments is left alone.
    pub(crate) fn summarise_in_chat(&mut self, origin: Origin, pill: Pill, window: &mut Window, cx: &mut Context<Self>) {
        if self.assistant.session.as_ref().is_some_and(|s| core::view(s).can_cancel) {
            return self.show_toast_as(browser_core::toast::Tone::Info, core::SUMMARY_BUSY, None, cx);
        }
        if self.assistant.session.as_ref().is_some_and(|s| core::view(s).rows.is_empty() && !core::view(s).chips.is_empty()) {
            self.toggle_assistant(true, window, cx);
            return self.show_toast_as(browser_core::toast::Tone::Info, core::SUMMARY_ATTACHED, None, cx);
        }
        self.toggle_assistant(true, window, cx);
        if self.assistant.session.as_ref().is_none_or(|s| !core::view(s).rows.is_empty()) {
            let typed = self.assistant.input.read(cx).text().to_owned();
            self.new_chat(window, cx);
            self.assistant.input.update(cx, |i, cx| i.set_text(typed, cx));
        }
        if !self.assistant.session.as_mut().is_some_and(|s| s.summarise(origin, pill)) {
            return self.show_toast_as(browser_core::toast::Tone::Warning, core::NOT_HERE, None, cx);
        }
        let on = self.assistant_origin().is_some_and(|(_, on)| on);
        self.send_as(Some((origin, on)), String::new(), commands::SUMMARY_PROMPT, false, cx);
    }

    /// Opens the chat with `note` as a pill, for the Notes page's Ask.
    pub(crate) fn ask_note(&mut self, note: &store::Note, window: &mut Window, cx: &mut Context<Self>) {
        window.activate_window();
        self.toggle_assistant(true, window, cx);
        if let Some((origin, true)) = self.assistant_origin()
            && let Some(pill) = browser_core::notes::as_pill(note, origin.profile)
        {
            self.add_pill(origin, pill, cx);
        }
    }

    /// Adds another tab of the chat's space as a pill from its loaded page; a sleeping tab is
    /// never woken for it.
    fn add_tab(&mut self, key: TabKey, cx: &mut Context<Self>) {
        self.assistant.picking = false;
        let (Some(view), Some(url)) = (self.views.get(&key).cloned(), self.tab_url(key).and_then(|u| Url::parse(&u).ok())) else {
            return self.show_toast_as(browser_core::toast::Tone::Info, "That tab is asleep. Open it to add it.", None, cx);
        };
        let Some(origin) = self.model.assistant_origin(&self.core, Some(url.as_str())).filter(|_| self.model.assistant_offered(&self.core, Some(url.as_str())))
        else {
            return self.show_toast_as(browser_core::toast::Tone::Warning, "This tab cannot be shared with the assistant.", None, cx);
        };
        let title = self.model.tab(key).map(|t| t.title.clone()).unwrap_or_default();
        let events = self.events.clone();
        let page = url.to_string();
        view.page_text(&url, core::MAX_PILL_BYTES, move |read, text| {
            if core::read_here(&read, Some(&page)) {
                events.unbounded_send(Msg::AssistantPill(key, origin, Pill::Tab { url: page.clone(), title: title.clone(), text }, None)).ok();
            }
        });
        cx.notify();
    }

    /// Sends the question field; `/name rest` runs that command with `rest` as its question.
    fn send_question(&mut self, cx: &mut Context<Self>) {
        let question = self.assistant.input.read(cx).text().to_owned();
        if question.trim().is_empty() {
            return;
        }
        let all = self.chat_commands();
        match commands::slash(&question, &all) {
            Some((ix, rest)) => self.send(rest.to_owned(), &all[ix].1, true, cx),
            None => self.send(question, core::ASK, true, cx),
        }
    }

    /// Built-in and the profile's own commands, as the `/` menu lists them.
    fn chat_commands(&self) -> Vec<(String, String)> {
        let custom = self.assistant.session.as_ref().and_then(|s| self.core.disk.ai_commands(s.profile()).ok()).unwrap_or_default();
        commands::all(&custom)
    }

    /// The commands the `/` menu lists for the question field now, by their index in `chat_commands`.
    fn slash_menu(&self, cx: &Context<Self>) -> Vec<usize> {
        if !self.assistant.slash || self.assistant.session.as_ref().is_none_or(|s| !core::view(s).can_send) {
            return Vec::new();
        }
        commands::slash_menu(self.assistant.input.read(cx).text(), &self.chat_commands())
    }

    /// Runs the command the `/` menu has selected, or with `run` false writes its name into the
    /// field to add a question; false while the menu is closed.
    fn pick_command(&mut self, run: bool, cx: &mut Context<Self>) -> bool {
        let shown = self.slash_menu(cx);
        let Some(&ix) = shown.get(self.assistant.slash_ix.min(shown.len().saturating_sub(1))) else { return false };
        if run {
            self.run_command(ix, cx);
        } else if let Some((name, _)) = self.chat_commands().get(ix) {
            let typed = format!("/{name} ");
            self.assistant.input.update(cx, |i, cx| {
                i.set_text(typed, cx);
                i.append_selected("", cx);
            });
        }
        cx.notify();
        true
    }

    fn run_command(&mut self, ix: usize, cx: &mut Context<Self>) {
        if let Some((_, template)) = self.chat_commands().get(ix) {
            self.send(String::new(), &template.clone(), true, cx);
        }
    }

    /// `from_input`: the question came from the field, which empties once it is sent.
    fn send(&mut self, question: String, template: &str, from_input: bool, cx: &mut Context<Self>) {
        self.send_as(None, question, template, from_input, cx);
    }

    /// `send` from `origin` in place of the active page's.
    fn send_as(&mut self, origin: Option<(Origin, bool)>, question: String, template: &str, from_input: bool, cx: &mut Context<Self>) {
        self.sync_session();
        if self.assistant.session.as_ref().is_none_or(|s| !core::view(s).can_send) {
            return;
        }
        let Some((origin, on)) = origin.or_else(|| self.page_origin()) else { return };
        let answer = provider(&self.core.disk, true);
        self.assistant.connect = None;
        let Some(session) = self.assistant.session.as_mut() else { return };
        let (shell, profile) = (&self.core, session.profile());
        browser_core::ai_features::before_send(&shell.disk, session);
        let level_of = |url: &Url| shell.level(false, profile, Some(url)).unwrap_or(ShieldLevel::Lockdown);
        let effects = session.send(&question, template, browser_core::now(), origin, on, level_of);
        if from_input && effects.iter().any(|e| matches!(e, Effect::Start { .. })) {
            self.assistant.input.update(cx, |i, cx| i.set_text("", cx));
        }
        self.run_effects(effects, Some((answer, core::on_device_task(template))), cx);
        self.save_chat();
    }

    /// Asks the last question again in place of its answer.
    fn retry_answer(&mut self, cx: &mut Context<Self>) {
        self.sync_session();
        let Some((origin, on)) = self.page_origin() else { return };
        let answer = provider(&self.core.disk, true);
        self.assistant.connect = None;
        let Some(session) = self.assistant.session.as_mut() else { return };
        let (shell, profile) = (&self.core, session.profile());
        browser_core::ai_features::before_send(&shell.disk, session);
        let level_of = |url: &Url| shell.level(false, profile, Some(url)).unwrap_or(ShieldLevel::Lockdown);
        let effects = session.retry(browser_core::now(), origin, on, level_of);
        let on_device = session.last_was_command();
        self.run_effects(effects, Some((answer, on_device)), cx);
        self.save_chat();
    }

    /// Takes the last question back into the field to change and send again.
    fn edit_question(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(question) = self.assistant.session.as_mut().and_then(Session::edit_last) else { return };
        self.save_chat();
        self.assistant.input.update(cx, |i, cx| {
            i.set_text(question, cx);
            i.append_selected("", cx);
        });
        window.focus(&self.assistant.input.focus_handle(cx));
        cx.notify();
    }

    fn cancel_answer(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self.assistant.session.as_mut().filter(|s| core::view(s).can_cancel) else { return };
        self.assistant.browse = None;
        let effects = session.apply(Event::Cancel);
        self.run_effects(effects, None, cx);
        self.save_chat();
    }

    /// Keeps the chat in the profile once no answer streams; the store refuses a private profile.
    fn save_chat(&mut self) {
        let shell = &self.core;
        if let Some(session) = self.assistant.session.as_mut() {
            let profile = session.profile();
            session.save_with(&shell.disk, |url| shell.level(false, profile, Some(url)).unwrap_or(ShieldLevel::Lockdown));
        }
    }

    pub(crate) fn new_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cancel_answer(cx);
        self.end_run();
        self.assistant.chats = false;
        self.assistant.session = self.assistant_origin().and_then(|(o, on)| Session::new(o, on));
        self.assistant.input.update(cx, |i, cx| i.set_text("", cx));
        window.focus(&self.assistant.input.focus_handle(cx));
        cx.notify();
    }

    /// Continues a saved chat of the current profile at the page's level, so a page at Lockdown
    /// shows no chat (threat model).
    pub(crate) fn open_chat(&mut self, id: store::Id, window: &mut Window, cx: &mut Context<Self>) {
        let Some((origin, on)) = self.page_origin() else { return };
        if self.assistant.session.as_ref().and_then(Session::chat) == Some(id) {
            self.assistant.chats = false;
            return cx.notify();
        }
        self.cancel_answer(cx);
        let saved = self.core.disk.chat(origin.profile, id).ok().flatten();
        let shell = &self.core;
        let level_of = |url: &Url| shell.level(false, origin.profile, Some(url)).unwrap_or(ShieldLevel::Lockdown);
        let Some(session) = saved.and_then(|c| Session::restore(origin, on, &c, level_of)) else {
            return self.show_toast_as(browser_core::toast::Tone::Warning, "This chat could not be opened.", None, cx);
        };
        self.end_run();
        self.assistant.session = Some(session);
        self.save_chat();
        self.assistant.chats = false;
        window.focus(&self.assistant.input.focus_handle(cx));
        cx.notify();
    }

    fn delete_chat(&mut self, id: store::Id, window: &mut Window, cx: &mut Context<Self>) {
        let Some(profile) = self.assistant.session.as_ref().map(Session::profile) else { return };
        if self.core.disk.delete_chat(profile, id).is_ok() && self.assistant.session.as_ref().and_then(Session::chat) == Some(id) {
            let chats = self.assistant.chats;
            self.new_chat(window, cx);
            self.assistant.chats = chats;
        }
        cx.notify();
    }

    fn start_rename(&mut self, id: store::Id, title: String, window: &mut Window, cx: &mut Context<Self>) {
        self.assistant.renaming = Some(id);
        self.assistant.rename.update(cx, |i, cx| {
            i.set_text(title, cx);
            i.select_all_from_start(cx);
        });
        window.focus(&self.assistant.rename.focus_handle(cx));
        cx.notify();
    }

    fn rename_chat(&mut self, cx: &mut Context<Self>) {
        let (Some(id), Some(profile)) = (self.assistant.renaming.take(), self.assistant.session.as_ref().map(Session::profile)) else { return };
        let title = self.assistant.rename.read(cx).text().to_owned();
        self.assistant.title.take();
        if let Err(e) = self.core.disk.rename_chat(profile, id, &title) {
            self.show_toast_as(browser_core::toast::Tone::Warning, core::rename_problem(&e), None, cx);
        }
        cx.notify();
    }

    /// Ends `profile`'s chat once its saved chats are deleted, so it is not saved again.
    pub(crate) fn forget_chats(&mut self, profile: store::Id, cx: &mut Context<Self>) {
        if self.assistant.session.as_ref().is_some_and(|s| s.profile() == profile) {
            self.end_run();
            self.assistant.session = None;
            self.sync_session();
        }
        cx.notify();
    }

    /// Types the last answer into the page's focused field, as Insert Snippet does.
    fn insert_last_answer(&mut self, cx: &mut Context<Self>) {
        if !self.chat_profile_shown() || !self.assistant_allowed() {
            return;
        }
        if let Some(text) = self.assistant.session.as_ref().and_then(|s| s.last_answer().map(str::to_owned)) {
            self.insert_answer(&text, cx);
        }
    }

    fn choose_model(&mut self, provider: Choice, model: Option<usize>, cx: &mut Context<Self>) {
        ai_settings::set_provider(&self.core.disk, provider);
        if let Some(ix) = model {
            ai_settings::set_model(&self.core.disk, provider, ix);
        }
        self.assistant.connect = None;
        crate::shared::others(cx, |_, _, cx| cx.notify());
        cx.notify();
    }

    /// The chosen provider, its model and whether a CLI runs with all access.
    fn chosen_model(&self) -> (Choice, usize, bool) {
        let changes = self.core.disk.settings_changes();
        if let Some((seen, provider, model, all)) = self.assistant.choice.get()
            && seen == changes
        {
            return (provider, model, all);
        }
        let disk = &self.core.disk;
        let provider = ai_settings::provider(disk);
        let (model, all) = (ai_settings::model(disk, provider), ai_settings::all_access(disk, provider));
        self.assistant.choice.set(Some((changes, provider, model, all)));
        (provider, model, all)
    }

    fn remove_pill(&mut self, ix: usize, cx: &mut Context<Self>) {
        if let Some(session) = self.assistant.session.as_mut() {
            let effects = session.apply(Event::RemovePill(ix));
            self.run_effects(effects, None, cx);
        }
    }

    fn run_effects(&mut self, effects: Vec<Effect>, mut answer: Option<(Answer, bool)>, cx: &mut Context<Self>) {
        for effect in effects {
            match effect {
                Effect::Start { id, request } => {
                    let Some((answer, on_device)) = answer.take() else { continue };
                    let cancel = Arc::new(AtomicBool::new(false));
                    let stream = Arc::new(Mutex::new(Stream::default()));
                    let request = ai::Request { system: request.system(), page: None, question: request.user_message() };
                    let (thread_cancel, thread_stream) = (cancel.clone(), stream.clone());
                    std::thread::spawn(move || {
                        let named_stream = thread_stream.clone();
                        let mut named = |model: &str| {
                            if let Ok(mut s) = named_stream.lock() {
                                s.model = Some(model.to_owned());
                            }
                        };
                        let mut push = |text: &str| {
                            if let Ok(mut s) = thread_stream.lock() {
                                s.text.push_str(text);
                            }
                        };
                        let result = answer(&request, on_device, &thread_cancel, &mut named, &mut push).map_err(|e| e.to_string());
                        if let Ok(mut s) = thread_stream.lock() {
                            s.end = Some(result);
                        }
                    });
                    let pump = cx.spawn(async move |this, cx| {
                        loop {
                            cx.background_executor().timer(FRAME).await;
                            if !matches!(this.update(cx, |b, cx| b.pump(id, cx)), Ok(true)) {
                                break;
                            }
                        }
                    });
                    self.assistant.run = Some(Run { id, _cancel: Cancel(cancel), stream, _pump: pump });
                }
                Effect::Stop { id } => {
                    self.assistant.run.take_if(|r| r.id == id);
                }
                Effect::Append { .. } | Effect::Render => cx.notify(),
            }
        }
    }

    /// Hands what arrived since the last frame to the session; false once the answer has ended.
    fn pump(&mut self, id: u64, cx: &mut Context<Self>) -> bool {
        let Some(run) = self.assistant.run.as_ref().filter(|r| r.id == id) else { return false };
        let (model, text, end) = match run.stream.lock() {
            Ok(mut s) => (s.model.take(), std::mem::take(&mut s.text), s.end.take()),
            Err(_) => (None, String::new(), Some(Err("the answer stopped".to_owned()))),
        };
        let Some(session) = self.assistant.session.as_mut() else { return false };
        let mut effects = Vec::new();
        if let Some(model) = model {
            effects.extend(session.apply(Event::AnsweredBy { id, model }));
        }
        if !text.is_empty() {
            effects.extend(session.apply(Event::Chunk { id, text }));
        }
        let going = end.is_none();
        match end {
            Some(Ok(())) => effects.extend(session.apply(Event::Done { id })),
            Some(Err(message)) => {
                self.assistant.connect = setup_notice(&message);
                effects.extend(session.apply(Event::Failed { id, message }));
            }
            None => {}
        }
        if !going {
            self.assistant.run = None;
        }
        self.run_effects(effects, None, cx);
        if !going || self.assistant.run.is_none() {
            self.save_chat();
        }
        going
    }

    fn chat_profile_shown(&self) -> bool {
        self.assistant.session.as_ref().zip(self.assistant_origin()).is_some_and(|(s, (o, _))| s.profile() == o.profile && core::allowed(o))
    }

    /// A link in an answer opens only as `assistant::links` allows, after a confirmation naming its
    /// host and whole address, as a new tab in the chat's own profile; a mail address asks like
    /// any link to another app.
    fn open_answer_link(&mut self, raw: &str, window: &mut Window, cx: &mut Context<Self>) {
        match links::classify(raw) {
            LinkAction::ConfirmOpen(url) if self.chat_profile_shown() => {
                let detail = format!("{}\n\n{url}", url.host_str().unwrap_or_default());
                let answer = window.prompt(PromptLevel::Info, "Open this link from the answer?", Some(&detail), &["Open", "Cancel"], cx);
                cx.spawn_in(window, async move |this, cx| {
                    if answer.await == Ok(0) {
                        this.update_in(cx, |b, window, cx| b.open_confirmed_link(&url, window, cx)).ok();
                    }
                })
                .detach();
            }
            LinkAction::ConfirmMailto(url) => {
                self.pending_external = Some(crate::browser::PendingExternal { tab: None, origin: None, url });
                if self.reader.take().is_some() {
                    self.close_command(window, cx);
                }
                self.layout_changed();
                cx.notify();
            }
            _ => self.show_toast_as(browser_core::toast::Tone::Warning, "Tarn does not open this link.", None, cx),
        }
    }

    /// Clean Up with the assistant: sends the id, host and title of the space's loose web tabs
    /// (`cleanup::ai::request`), checks the proposal against what was sent and sorts only after
    /// the person agrees to the groups it names.
    pub(crate) fn group_tabs_with_assistant(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((origin, true)) = self.assistant_origin() else { return };
        let Some((private, space_id)) = self.model.current_space().map(|s| (s.private, s.space.id)) else { return };
        let Ok(tabs) = self.store(private).tabs(space_id) else {
            return self.show_toast_as(browser_core::toast::Tone::Warning, "Could not read the tabs", None, cx);
        };
        let page = |t: &store::Tab| {
            let key = crate::browser::TabKey { private, id: t.id };
            let url = self.tab_url(key).unwrap_or_else(|| t.url.clone());
            let level = self.level_for_tab(key, &url);
            (url, level)
        };
        let Some(request) = browser_core::cleanup::ai::request(origin, &tabs, page) else {
            return self.show_toast_as(browser_core::toast::Tone::Info, "The assistant needs two or more loose web tabs to group", None, cx);
        };
        self.show_toast_as(browser_core::toast::Tone::Info, "Asking the assistant to group the tabs…", None, cx);
        let rx = self.ask_for_proposal(request, ai::grouping::parse);
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(result) = rx.await {
                this.update_in(cx, |b, window, cx| b.confirm_grouping(private, space_id, result, window, cx)).ok();
            }
        })
        .detach();
    }

    /// Sends `request` with the tools-off provider and checks the answer with `parse` against the
    /// tabs it was sent; one such request runs at a time.
    fn ask_for_proposal<T: Send + 'static>(
        &mut self,
        request: browser_core::cleanup::ai::Request,
        parse: fn(&str, &HashSet<store::Id>) -> Result<T, String>,
    ) -> futures::channel::oneshot::Receiver<Result<(HashSet<store::Id>, T), String>> {
        let answer = provider(&self.core.disk, false);
        let (tx, rx) = futures::channel::oneshot::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        self.assistant.grouping = Some(Cancel(cancel.clone()));
        std::thread::spawn(move || {
            let req = ai::Request { system: request.system.to_owned(), page: None, question: request.prompt };
            let mut output = String::new();
            let result = answer(&req, false, &cancel, &mut |_| {}, &mut |text| {
                output.push_str(text);
                if output.len() > ai::grouping::MAX_OUTPUT_BYTES {
                    cancel.store(true, Ordering::Relaxed);
                }
            })
            .map_err(|e| e.to_string())
            .and_then(|()| parse(&output, &request.sent));
            tx.send(result.map(|proposal| (request.sent, proposal))).ok();
        });
        rx
    }

    /// Tidy Tab Titles: sends the host and title of the space's unnamed pinned web tabs
    /// (`cleanup::ai::titles_request`) and renames them only after the person agrees (S38).
    pub(crate) fn tidy_titles_with_assistant(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let page = |t: &store::Tab| {
            let key = crate::browser::TabKey { private: self.model.current_space().is_some_and(|s| s.private), id: t.id };
            let url = self.tab_url(key).unwrap_or_else(|| t.url.clone());
            let level = self.level_for_tab(key, &url);
            (url, level)
        };
        let Some((space, request)) = browser_core::sidebar::assistant_titles(&self.model, &self.core, page) else {
            return self.show_toast_as(browser_core::toast::Tone::Info, "No pinned web tab to rename", None, cx);
        };
        self.show_toast_as(browser_core::toast::Tone::Info, "Asking the assistant for shorter titles…", None, cx);
        let rx = self.ask_for_proposal(request, ai::titles::parse);
        cx.spawn_in(window, async move |this, cx| {
            let Ok(result) = rx.await else { return };
            this.update_in(cx, |b, window, cx| b.confirm_titles(space, result.map(|(_, renames)| renames), window, cx)).ok();
        })
        .detach();
    }

    fn confirm_titles(&mut self, space: (bool, store::Id), result: Result<Vec<(store::Id, String)>, String>, window: &mut Window, cx: &mut Context<Self>) {
        let renames = match result {
            Ok(renames) => renames,
            Err(e) => return self.show_toast_as(browser_core::toast::Tone::Warning, format!("The assistant could not rename the tabs ({e})"), None, cx),
        };
        if !browser_core::sidebar::grouping_here(&self.model, &self.core, space) {
            return;
        }
        let detail = browser_core::sidebar::retitle_preview(&self.model.tabs, &renames)
            .into_iter()
            .map(|(old, new)| format!("{old} → {new}"))
            .collect::<Vec<_>>()
            .join("\n");
        let answer = window.prompt(PromptLevel::Info, "Rename the pinned tabs?", Some(&detail), &["Rename", "Cancel"], cx);
        cx.spawn_in(window, async move |this, cx| {
            if answer.await != Ok(0) {
                return;
            }
            this.update(cx, |b, cx| {
                if !browser_core::sidebar::grouping_here(&b.model, &b.core, space) {
                    return;
                }
                let done = browser_core::sidebar::retitle_as_proposed(&mut b.model, &b.core, space, &renames);
                b.reload_space();
                Self::sync_other_windows(cx);
                b.show_toast_as(done.tone, done.text, done.undo.map(|undo| crate::toast::Action::UndoSort(Box::new(undo))), cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn confirm_grouping(
        &mut self,
        private: bool,
        space_id: store::Id,
        result: Result<(HashSet<store::Id>, Vec<ai::grouping::Group>), String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (sent, groups) = match result {
            Ok(proposal) => proposal,
            Err(e) => return self.show_toast_as(browser_core::toast::Tone::Warning, format!("The assistant could not group the tabs ({e})"), None, cx),
        };
        if !browser_core::sidebar::grouping_here(&self.model, &self.core, (private, space_id)) {
            return;
        }
        let proposal: Vec<(String, Vec<store::Id>)> =
            groups.into_iter().map(|g| (g.name.chars().filter(|c| !store::is_invisible(*c)).collect(), g.tab_ids)).collect();
        let detail =
            proposal.iter().map(|(name, ids)| format!("{name}: {} {}", ids.len(), if ids.len() == 1 { "tab" } else { "tabs" })).collect::<Vec<_>>().join("\n");
        let answer = window.prompt(PromptLevel::Info, "Sort the tabs into these groups?", Some(&detail), &["Sort", "Cancel"], cx);
        cx.spawn_in(window, async move |this, cx| {
            if answer.await != Ok(0) {
                return;
            }
            this.update(cx, |b, cx| {
                if !browser_core::sidebar::grouping_here(&b.model, &b.core, (private, space_id)) {
                    return;
                }
                let store = b.store(private);
                if let (Ok(tabs), Ok(groups)) = (store.tabs(space_id), store.groups(space_id)) {
                    let sort = browser_core::cleanup::ai::sort_from(&tabs, &groups, &sent, &proposal);
                    b.apply_sort(private, space_id, &sort, 0, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn open_confirmed_link(&mut self, url: &Url, window: &mut Window, cx: &mut Context<Self>) {
        if self.chat_profile_shown() && engine::nav_policy::decide(url, engine::nav_policy::Source::Link) == engine::nav_policy::Decision::Allow {
            self.new_tab(url, window, cx);
        } else {
            self.show_toast_as(browser_core::toast::Tone::Warning, "Tarn does not open this link.", None, cx);
        }
    }
}

fn setup_notice(message: &str) -> Option<&'static str> {
    match message {
        m if m == core::NOT_CONNECTED => Some("Connect your API key, or choose Ollama on this computer, in Settings › Extensions & AI to send."),
        m if m == ai_settings::NO_CLI => Some("Enter the full path of your CLI in Settings › Extensions & AI to send."),
        m if m == ai::cli::NO_HELPER => Some("This build of Tarn cannot run a CLI. Choose an API or Ollama in Settings › Extensions & AI to send."),
        _ => None,
    }
}

/// The provider chosen in Settings › Extensions & AI. An API's key is read from the platform's secret
/// store only, on the answer's thread at the moment of a send; without one the answer fails with
/// `NOT_CONNECTED` before anything is sent. Ollama answers only through
/// `ai::local::answer`, so a local choice never reaches the cloud; with an API or the user's
/// Claude Code or Codex CLI (run by `tarn-cli-bridge` with tools off, S17, or on in all-access
/// mode), a command stays on this Mac where its on-device model can answer.
/// `asked`: a question the user sent, the only work an all-access CLI may do.
pub(crate) fn provider(store: &store::Store, asked: bool) -> Answer {
    let transport: Arc<dyn ai::Transport> = Arc::new(ai::UreqTransport);
    match ai_settings::provider(store) {
        api @ (Choice::ClaudeApi | Choice::OpenAiApi) => {
            let (model, account) = (ai_settings::model_id(store, api), api.key_account().unwrap_or_default());
            Box::new(move |req, on_device, cancel, named, on_text| {
                let token = ai::secrets::load_token(&ai::secrets::Keyring, account)?.ok_or_else(|| ai::AiError::Unavailable(core::NOT_CONNECTED.into()))?;
                let cloud: Box<dyn ai::Provider> = match api {
                    Choice::OpenAiApi => Box::new(ai::OpenAiApi::new(token, model, transport)),
                    Choice::ClaudeApi => Box::new(ai::ClaudeApi::new(token, model, transport)),
                    Choice::ClaudeCli | Choice::CodexCli | Choice::Ollama => return Err(ai::AiError::Unavailable(core::NOT_CONNECTED.into())),
                };
                ai::local::answer(Model::Cloud(cloud.as_ref(), api.name()), on_device_model(), on_device, req, cancel, named, on_text)
            })
        }
        cli @ (Choice::ClaudeCli | Choice::CodexCli) => {
            let (path, model, all_access) = ai_settings::cli_run(store, cli, asked);
            let kind = if cli == Choice::CodexCli { ai::CliKind::Codex } else { ai::CliKind::Claude };
            Box::new(move |req, on_device, cancel, named, on_text| {
                let runner: Box<dyn ai::Provider> = match path {
                    Some(path) => Box::new(ai::Cli::new(kind, path.into(), model, all_access)),
                    None => Box::new(ai::provider::Unavailable(ai_settings::NO_CLI.into())),
                };
                ai::local::answer(Model::Cloud(runner.as_ref(), cli.name()), on_device_model(), on_device, req, cancel, named, on_text)
            })
        }
        Choice::Ollama => {
            let name = ai_settings::ollama_model(store);
            let label = format!("{} ({name})", Choice::Ollama.name());
            let model = ai::Ollama::new(name, transport);
            Box::new(move |req, on_device, cancel, named, on_text| {
                ai::local::answer(Model::Local(&model, &label), None, on_device, req, cancel, named, on_text)
            })
        }
    }
}

#[cfg(all(target_os = "macos", feature = "foundation-models"))]
fn on_device_model() -> Option<(&'static dyn ai::LocalModel, &'static str)> {
    Some((&engine::foundation_models::FoundationModel, browser_core::assistant::settings::ON_DEVICE))
}

#[cfg(not(all(target_os = "macos", feature = "foundation-models")))]
fn on_device_model() -> Option<(&'static dyn ai::LocalModel, &'static str)> {
    None
}

pub(crate) fn render(b: &mut Browser, window: &mut Window, cx: &mut Context<Browser>) -> Option<AnyElement> {
    let shown = b.assistant_shown();
    if shown <= 0. {
        b.assistant.toggled = None;
        return None;
    }
    if shown < 1. {
        window.request_animation_frame();
    }
    let reduce = ui::motion::reduced();
    b.sync_session();
    let body = match b.assistant.session.as_ref() {
        Some(session) if b.assistant.chats => chat_list(session.profile(), session.chat(), b, window, cx),
        Some(session) => chat(&core::view(session), b, window, cx),
        None => unavailable(b, cx),
    };
    let saved = b.assistant.session.as_ref().is_some();
    let title = match b.assistant.session.as_ref() {
        None => "Assistant".to_owned(),
        Some(_) if b.assistant.chats => "Chats".to_owned(),
        Some(session) => chat_title(b, session),
    };
    let margin = crate::sidebar::inset();
    let header = div()
        .h(px(crate::sidebar::HEADER_HEIGHT))
        .flex_none()
        .pl_4()
        .pr_1p5()
        .flex()
        .items_center()
        .gap_0p5()
        .child(div().flex_1().min_w_0().pr_1().text_size(px(TEXT)).font_weight(FontWeight::SEMIBOLD).one_line(title))
        .when(saved, |d| {
            d.child(
                tab_stop(icon_button("assistant-chats", Icon::History, true))
                    .when(b.assistant.chats, |d| d.bg(Theme::selected()))
                    .tooltip(tooltip(if b.assistant.chats { "Back to the Chat" } else { "Saved Chats" }, None))
                    .on_click(cx.listener(|b, _, _, cx| {
                        b.assistant.chats = !b.assistant.chats;
                        b.assistant.renaming = None;
                        cx.notify();
                    })),
            )
            .child(
                tab_stop(icon_button("assistant-new", Icon::SquarePen, true))
                    .tooltip(tooltip("New Chat", None))
                    .on_click(cx.listener(|b, _, w, cx| b.new_chat(w, cx))),
            )
        })
        .child(
            tab_stop(icon_button("assistant-close", Icon::Close, true))
                .tooltip(tooltip("Close Assistant", Some("⇧Esc".into())))
                .on_click(cx.listener(|b, _, w, cx| b.toggle_assistant(false, w, cx))),
        );
    // A card beside the page, drawn like the sidebar so both follow the theme, its tint and Glass.
    let column = div()
        .id("assistant")
        .size_full()
        .flex()
        .flex_col()
        .overflow_hidden()
        .rounded(px(Theme::radius_tile()))
        .bg(crate::sidebar::background(b, false))
        .relative()
        .raised(Theme::radius_tile())
        .shadow(ui::theme::Elevation::Floating.shadow())
        // The window's Tab stops at text fields, which would trap the keyboard in the question field.
        .on_key_down(cx.listener(|b, e: &gpui::KeyDownEvent, w, cx| {
            let m = e.keystroke.modifiers;
            if e.keystroke.key == "tab" && !(m.control || m.platform || m.alt || m.function) {
                let completed = !m.shift && b.assistant.input.focus_handle(cx).is_focused(w) && b.pick_command(false, cx);
                match (completed, m.shift) {
                    (true, _) => {}
                    (false, true) => w.focus_prev(),
                    (false, false) => w.focus_next(),
                }
                cx.stop_propagation();
            }
        }))
        .child(header)
        .child(body);
    let full = WIDTH + margin;
    // Clipped only while it slides, so the card keeps its shadow once open.
    let outer =
        div().flex_none().h_full().when(shown < 1., |d| d.overflow_hidden()).py(px(margin)).pr(px(margin)).child(div().w(px(WIDTH)).h_full().child(column));
    Some(if reduce { outer.w(px(full)).opacity(shown).into_any_element() } else { outer.w(px(full * shown)).into_any_element() })
}

/// The provider and model in use, opening the picker above the question field.
fn model_chip(b: &Browser, cx: &mut Context<Browser>) -> ui::motion::Hover<gpui::Stateful<gpui::Div>> {
    let (provider, model, all_access) = b.chosen_model();
    let name = match provider {
        Choice::ClaudeApi | Choice::OpenAiApi => ai_settings::models(provider)[model].1.to_owned(),
        Choice::ClaudeCli => format!("Claude Code: {}", ai_settings::models(provider)[model].1),
        Choice::CodexCli => "Codex".to_owned(),
        Choice::Ollama => "Ollama".to_owned(),
    };
    let name = if all_access { format!("{name} · {}", ai_settings::ALL_ACCESS) } else { name };
    let open = b.assistant.models;
    tab_stop(ui::motion::hover_text(
        "assistant-model",
        div()
            .id("assistant-model")
            .flex_none()
            .h(px(26.))
            .pl_2()
            .pr_1p5()
            .flex()
            .items_center()
            .gap_1()
            .rounded(px(Theme::radius_control(26.)))
            .when(open, |d| d.bg(Theme::selected()))
            .text_size(px(TEXT_SMALL))
            .cursor_pointer()
            .relative()
            .child(hover_fill(Theme::radius_control(26.)))
            .child(name)
            .child(icon(if open { Icon::ChevronDown } else { Icon::ChevronUp }, 10., Theme::faint())),
        Theme::muted(),
        Theme::text(),
    ))
    .tooltip(tooltip("Choose the provider and model", None))
    .on_click(cx.listener(|b, _, _, cx| {
        b.assistant.models = !b.assistant.models;
        b.assistant.picking = false;
        cx.notify();
    }))
}

/// The saved chat's title, read again only when the chat changes or is renamed; "New Chat" until
/// it is saved.
fn chat_title(b: &Browser, session: &Session) -> String {
    let Some(id) = session.chat() else { return "New Chat".to_owned() };
    let mut cached = b.assistant.title.borrow_mut();
    if let Some((seen, title)) = cached.as_ref()
        && *seen == id
    {
        return title.clone();
    }
    let title = b.core.disk.chat_titles(session.profile()).ok().and_then(|all| all.into_iter().find(|c| c.id == id)).map(|c| c.title);
    let title = title.unwrap_or_else(|| "New Chat".to_owned());
    *cached = Some((id, title.clone()));
    title
}

/// A centred glyph, a line and what follows it, for a column with nothing to list yet.
fn centered(glyph: Icon, line: &'static str) -> gpui::Div {
    div()
        .flex_1()
        .min_h_0()
        .px_6()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_3()
        .child(ui::controls::glowing_tile(glyph, 40., Theme::accent_text()))
        .child(div().text_center().font_weight(FontWeight::SEMIBOLD).child(line))
}

fn unavailable(b: &Browser, cx: &mut Context<Browser>) -> AnyElement {
    let (text, settings) = match b.page_origin() {
        Some((o, _)) if !core::allowed(o) => (core::NOT_HERE, false),
        Some(_) => ("The assistant is off for this profile. Turn it on in Settings › Extensions & AI; nothing is sent until you press Send.", true),
        None => ("No profile is open.", false),
    };
    centered(Icon::Sparkles, "Assistant")
        .child(div().max_w(px(260.)).text_center().text_size(px(TEXT_SMALL)).text_color(Theme::muted()).child(text))
        .when(settings, |d| d.child(open_settings_button("assistant-settings", cx)))
        .into_any_element()
}

fn open_settings_button(id: &'static str, cx: &mut Context<Browser>) -> gpui::Stateful<gpui::Div> {
    tab_stop(button(id, "Open Settings › Extensions & AI", false)).on_click(cx.listener(|b, _, w, cx| b.open_settings_pane(SettingsPane::Ai, w, cx)))
}

/// Where questions go, written to the same settings as Settings › Extensions & AI.
fn model_picker(provider: Choice, model: usize, cx: &mut Context<Browser>) -> AnyElement {
    let providers = segmented("assistant-provider").children(
        Choice::offered().filter(|c| !c.is_cli() || ai::Cli::available() || *c == provider).enumerate().map(|(ix, choice)| {
            tab_stop(segment(("assistant-provider", ix), choice.name(), choice == provider))
                .on_click(cx.listener(move |b, _, _, cx| b.choose_model(choice, None, cx)))
        }),
    );
    let models = (!ai_settings::models(provider).is_empty()).then(|| {
        segmented("assistant-model").children(ai_settings::models(provider).iter().enumerate().map(|(ix, (_, name))| {
            tab_stop(segment(("assistant-claude-model", ix), *name, ix == model))
                .on_click(cx.listener(move |b, _, _, cx| b.choose_model(provider, Some(ix), cx)))
        }))
    });
    div()
        .flex_none()
        .p_3()
        .flex()
        .flex_col()
        .gap_2()
        .text_size(px(TEXT_SMALL))
        .rounded(px(Theme::radius_tile()))
        .bg(Theme::raised())
        .border_1()
        .border_color(Theme::hairline())
        .child(caption("Provider"))
        .child(providers)
        .when_some(models, |d, models| d.child(caption("Model")).child(models))
        .into_any_element()
}

fn chat_list(profile: store::Id, open: Option<store::Id>, b: &Browser, window: &mut Window, cx: &mut Context<Browser>) -> AnyElement {
    let all = b.core.disk.chat_titles(profile).unwrap_or_default();
    let shown = core::find_chats(&all, b.assistant.chat_search.read(cx).text());
    let search_focused = b.assistant.chat_search.focus_handle(cx).is_focused(window);
    let rename_focused = b.assistant.rename.focus_handle(cx).is_focused(window);
    if all.is_empty() {
        return centered(Icon::History, "No saved chats yet")
            .child(div().max_w(px(240.)).text_center().text_size(px(TEXT_SMALL)).text_color(Theme::muted()).child("A chat is kept once it has an answer."))
            .into_any_element();
    }
    let now = browser_core::now();
    let rows = shown.iter().enumerate().map(|(ix, chat)| {
        let id = chat.id;
        if b.assistant.renaming == Some(id) {
            return div().py_0p5().child(field(rename_focused).child(b.assistant.rename.clone())).into_any_element();
        }
        let title = chat.title.clone();
        let reveal = |control| shown_on_hover(control, "assistant-chat-row");
        div()
            .id(("assistant-chat-row", id as u64))
            .group("assistant-chat-row")
            .flex()
            .items_center()
            .gap_0p5()
            .pr_1()
            .rounded(px(Theme::radius_row()))
            .when(open == Some(id), |d| d.bg(Theme::selected()))
            .when(open != Some(id), |d| d.relative().child(hover_fill(Theme::radius_row())))
            .child(
                tab_stop(
                    div()
                        .id(("assistant-chat", ix))
                        .flex_1()
                        .min_w_0()
                        .px_2p5()
                        .py_1p5()
                        .cursor_pointer()
                        .child(text_lines(chat.title.clone(), browser_core::library::ago(&b.core.disk, chat.updated, now))),
                )
                .on_click(cx.listener(move |b, _, w, cx| b.open_chat(id, w, cx))),
            )
            .child(
                reveal(row_action(("assistant-chat-rename", ix), Icon::Pencil, "Rename"))
                    .on_click(cx.listener(move |b, _, w, cx| b.start_rename(id, title.clone(), w, cx))),
            )
            .child(reveal(row_action(("assistant-chat-delete", ix), Icon::Trash, "Delete")).on_click(cx.listener(move |b, _, w, cx| b.delete_chat(id, w, cx))))
            .into_any_element()
    });
    div()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .child(div().flex_none().px_3().pt_3().pb_2().child(field(search_focused).py_0p5().child(b.assistant.chat_search.clone())))
        .child(
            div()
                .id("assistant-chat-list")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .px_2()
                .pb_3()
                .flex()
                .flex_col()
                .gap_0p5()
                .when(shown.is_empty(), |d| d.child(note("No chats match.").px_2()))
                .children(rows),
        )
        .into_any_element()
}

fn chat(view: &ChatView, b: &Browser, window: &mut Window, cx: &mut Context<Browser>) -> AnyElement {
    let me = cx.entity().downgrade();
    let last = view.rows.len().checked_sub(1);
    let scroll = &b.assistant.scroll;
    let streaming = view.rows.last().is_some_and(|r| r.streaming);
    let at_end = scroll.max_offset().height + scroll.offset().y <= px(48.);
    if b.assistant.rows_seen.replace(view.rows.len()) != view.rows.len() || (streaming && at_end) {
        scroll.scroll_to_bottom();
    }
    let rows = view
        .rows
        .iter()
        .enumerate()
        .map(|(ix, row)| {
            let is_last = Some(ix) == last;
            let actions = (!row.streaming && !view.can_cancel).then(|| turn_actions(ix, row, is_last, cx)).flatten();
            let turn = div().group("assistant-turn").flex().flex_col();
            match row.role {
                Role::You => turn.items_end().gap_1().child(question(row.text.clone())).children(actions).into_any_element(),
                Role::Assistant => {
                    let blocks = b.assistant.blocks(ix, &row.text);
                    let mut answer = turn.gap_2().children(markdown(&blocks, ix, &me));
                    if row.streaming {
                        answer = answer.child(ui::controls::spinner(ui::icon::ICON_SMALL, Theme::muted()));
                    } else {
                        answer = answer.children(link_list(&blocks, ix, cx));
                    }
                    let by = row.by.clone().map(|by| {
                        div()
                            .min_w_0()
                            .h(px(20.))
                            .px_2()
                            .flex()
                            .items_center()
                            .rounded_full()
                            .bg(Theme::hover())
                            .text_size(px(TEXT_SMALL))
                            .text_color(Theme::muted())
                            .one_line(by)
                    });
                    answer
                        .when(by.is_some() || actions.is_some(), |d| {
                            d.child(div().flex().items_center().gap_1().children(actions).child(div().flex_1()).children(by.map(|by| by.flex_initial())))
                        })
                        .into_any_element()
                }
            }
        })
        .collect::<Vec<_>>();
    let typed = b.assistant.input.read(cx).text().to_owned();
    let enter = if cfg!(windows) { "Enter" } else { "Return" };
    let commands = if b.assistant.slash { b.chat_commands() } else { Vec::new() };
    let menu = commands::slash_menu(&typed, &commands);
    let selected = b.assistant.slash_ix.min(menu.len().saturating_sub(1));
    b.assistant.menu_scroll.scroll_to_item(selected);
    let menu = (!menu.is_empty()).then(|| {
        popover_card()
            .absolute()
            .bottom_full()
            .left_3()
            .right_3()
            .mb_1()
            .p_1()
            .flex()
            .flex_col()
            .child(
                div().id("assistant-commands").track_scroll(&b.assistant.menu_scroll).max_h(px(280.)).overflow_y_scroll().flex().flex_col().gap_0p5().children(
                    menu.into_iter().enumerate().map(|(at, ix)| {
                        let (name, template) = &commands[ix];
                        tab_stop(
                            div()
                                .id(("assistant-command", ix))
                                .px_2()
                                .py_1p5()
                                .flex()
                                .flex_col()
                                .rounded(px(Theme::radius_small()))
                                .cursor_pointer()
                                .when(at == selected, |d| d.bg(Theme::selected()))
                                .when(at != selected, |d| d.relative().child(hover_fill(Theme::radius_small())))
                                .child(div().font_weight(FontWeight::MEDIUM).one_line(format!("/{name}")))
                                .child(div().text_size(px(TEXT_SMALL)).text_color(Theme::muted()).one_line(template.clone())),
                        )
                        .on_click({
                            let typed = format!("/{name} ");
                            let picked = name.clone();
                            cx.listener(move |b, _, _, cx| {
                                if !b.chat_commands().iter().any(|(n, _)| *n == picked) {
                                    b.assistant.slash = false;
                                    return cx.notify();
                                }
                                b.assistant.input.update(cx, |i, cx| {
                                    i.set_text(typed.clone(), cx);
                                    i.append_selected("", cx);
                                });
                                cx.notify();
                            })
                        })
                    }),
                ),
            )
            .child(
                div()
                    .px_2()
                    .pt_1p5()
                    .pb_1()
                    .mt_1()
                    .border_t_1()
                    .border_color(Theme::separator())
                    .text_size(px(ui::theme::TEXT_TINY))
                    .text_color(Theme::muted())
                    .child(format!("{enter} runs · Tab completes · Esc closes")),
            )
    });
    let picker = b.assistant.picking.then(|| tab_picker(b, cx));
    let chips = view
        .chips
        .iter()
        .enumerate()
        .map(|(ix, chip)| {
            div()
                .flex()
                .items_center()
                .gap_1()
                .pl_2()
                .h(px(26.))
                .max_w(px(WIDTH - 32.))
                .rounded(px(Theme::radius_row()))
                .bg(Theme::control())
                .relative()
                .raised(Theme::radius_row())
                .text_size(px(TEXT_SMALL))
                .child(icon(Icon::File, ui::icon::ICON_SMALL, Theme::muted()))
                .child(div().min_w_0().one_line(chip.clone()))
                .child(
                    icon_frame(("assistant-remove", ix), true)
                        .w(px(22.))
                        .h(px(22.))
                        .child(icon(Icon::Close, ui::icon::ICON_SMALL, Theme::muted()))
                        .tooltip(tooltip(format!("Remove {chip}"), None))
                        .on_click(cx.listener(move |b, _, _, cx| b.remove_pill(ix, cx))),
                )
        })
        .collect::<Vec<_>>();
    let will_send = if view.will_send.is_empty() {
        "Send carries your question only.".to_owned()
    } else {
        let parts: Vec<String> = view.will_send.iter().map(|(label, n)| format!("{label} ({})", browser_core::library::file_size(*n as u64))).collect();
        format!("Send carries your question and {}: {} in all.", parts.join(", "), browser_core::library::file_size(view.will_send_bytes as u64))
    };
    let focused = b.assistant.input.focus_handle(cx).is_focused(window);
    let ready = view.can_cancel || (view.can_send && b.assistant.connect.is_none() && !typed.trim().is_empty());
    let round = |id: &'static str, glyph: Icon, size: f32| {
        let fill = if ready { Theme::accent() } else { Theme::control() };
        let button = div()
            .id(id)
            .size(px(28.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(Theme::radius_control(28.)))
            .bg(fill)
            .when(ready, |d| d.cursor_pointer().shadow(ui::controls::glow(fill)))
            .child(icon(glyph, size, if ready { Theme::accent_label() } else { Theme::faint() }));
        let (hover, pressed) = (Theme::accent_hover(), Theme::accent_pressed());
        tab_stop(ui::motion::on_pointer(
            id,
            button,
            move |d, hovered, held| {
                if ready { d.bg(ui::motion::mix(ui::motion::mix(fill, hover, hovered), pressed, held)) } else { d }
            },
        ))
    };
    let send = if view.can_cancel {
        round("assistant-cancel", Icon::Square, 11.).tooltip(tooltip("Stop", None)).on_click(cx.listener(|b, _, _, cx| b.cancel_answer(cx)))
    } else {
        round("assistant-send", Icon::ArrowUp, 15.).tooltip(tooltip("Send", Some(enter.into()))).on_click(cx.listener(|b, _, _, cx| b.send_question(cx)))
    };
    let composer = field(focused)
        .pl_3()
        .pr_1p5()
        .pt_2p5()
        .pb_1p5()
        .flex()
        .flex_col()
        .gap_2()
        .rounded(px(Theme::radius_tile()))
        .child(div().pr_1p5().child(b.assistant.input.clone()))
        .child(
            div()
                .flex()
                .items_center()
                .gap_0p5()
                .ml(px(-6.))
                .child(
                    tab_stop(icon_button("assistant-add-page", Icon::File, true))
                        .tooltip(tooltip("Add This Page", None))
                        .on_click(cx.listener(|b, _, w, cx| b.ask_page(w, cx))),
                )
                .child(
                    tab_stop(icon_button("assistant-add-tab", Icon::AppWindow, true))
                        .when(b.assistant.picking, |d| d.bg(Theme::selected()))
                        .tooltip(tooltip("Add Tab…", None))
                        .on_click(cx.listener(|b, _, _, cx| {
                            b.assistant.picking = !b.assistant.picking;
                            b.assistant.models = false;
                            cx.notify();
                        })),
                )
                .when(b.history_offered(), |d| {
                    d.child(
                        tab_stop(icon_button("assistant-add-history", Icon::History, true))
                            .tooltip(tooltip(browser_core::ai_features::ADD_HISTORY, None))
                            .on_click(cx.listener(|b, _, _, cx| b.add_history(cx))),
                    )
                })
                .when(engine::listen::AVAILABLE, |d| d.child(voice_button(b, cx)))
                .when(view.can_send && b.browse_offered(), |d| {
                    d.child(
                        tab_stop(icon_button("assistant-browse", Icon::Globe, true))
                            .tooltip(tooltip(browser_core::browse::BUTTON, None))
                            .on_click(cx.listener(|b, _, _, cx| b.browse_for_me(cx))),
                    )
                })
                .child(div().flex_1())
                .child(model_chip(b, cx))
                .child(send),
        );
    let listening = b.assistant.voice.active().then(|| {
        div()
            .id("assistant-listening")
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .text_size(px(TEXT_SMALL))
            .text_color(Theme::muted())
            .child(div().size(px(8.)).flex_none().rounded_full().bg(Theme::danger()))
            .child(div().flex_1().child(browser_core::voice::LISTENING))
            .child(format!("{} s", b.assistant.voice.left(Instant::now())))
    });
    let picker_card = b.assistant.models.then(|| {
        let (provider, model, _) = b.chosen_model();
        model_picker(provider, model, cx)
    });
    div()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .map(|d| {
            if view.rows.is_empty() {
                d.child(empty_chat(cx))
            } else {
                d.child(
                    div()
                        .id("assistant-rows")
                        .track_scroll(scroll)
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .px_4()
                        .pt_4()
                        .pb_6()
                        .flex()
                        .flex_col()
                        .gap_5()
                        .children(rows),
                )
            }
        })
        .child(
            div()
                .relative()
                .flex_none()
                .px_3()
                .pt_2()
                .pb_3()
                .flex()
                .flex_col()
                .gap_2()
                .children(view.notice.clone().map(|n| note(n).pt_0().text_color(Theme::warning())))
                .when_some(b.assistant.connect, |d, notice| d.child(note(notice).pt_0()).child(open_settings_button("assistant-connect", cx)))
                .children(picker)
                .children(picker_card)
                .when(!chips.is_empty(), |d| d.child(div().flex().flex_wrap().gap_1().children(chips)))
                .children(listening)
                .child(composer)
                .child(div().px_2().text_center().text_size(px(ui::theme::TEXT_TINY)).text_color(Theme::faint()).child(will_send))
                .children(menu),
        )
        .into_any_element()
}

/// Hold to talk with the pointer, or with Space or Return while focused; the release stops.
fn voice_button(b: &Browser, cx: &mut Context<Browser>) -> impl IntoElement {
    let on = b.assistant.voice.listening();
    let holds = |e: &gpui::Keystroke| matches!(e.key.as_str(), "space" | "enter") && !e.modifiers.modified();
    tab_stop(icon_button("assistant-voice", Icon::Mic, true))
        .track_focus(&b.assistant.mic)
        .when(on, |d| d.bg(Theme::danger()))
        .tooltip(tooltip(browser_core::voice::HOLD, None))
        .on_mouse_down(gpui::MouseButton::Left, cx.listener(|b, _, _, cx| b.voice_press(cx)))
        .on_mouse_up(gpui::MouseButton::Left, cx.listener(|b, _, _, cx| b.voice_release(cx)))
        .on_mouse_up_out(gpui::MouseButton::Left, cx.listener(|b, _, _, cx| b.voice_release(cx)))
        .on_key_down(cx.listener(move |b, e: &gpui::KeyDownEvent, _, cx| {
            if holds(&e.keystroke) {
                cx.stop_propagation();
                if !e.is_held {
                    b.voice_press(cx);
                }
            }
        }))
        .on_key_up(cx.listener(move |b, e: &gpui::KeyUpEvent, _, cx| {
            if holds(&e.keystroke) {
                b.voice_release(cx);
            }
        }))
}

fn question(text: String) -> gpui::Div {
    let accent = Theme::accent();
    let tint = gpui::linear_gradient(180., gpui::linear_color_stop(Rgba { a: 0.22, ..accent }, 0.), gpui::linear_color_stop(Rgba { a: 0.14, ..accent }, 1.));
    div().max_w(px(WIDTH * 0.82)).px_3p5().py_2().rounded(px(Theme::radius_tile())).bg(tint).border_1().border_color(Rgba { a: 0.3, ..accent }).child(text)
}

/// The card the `/` menu floats on, above the question field.
fn popover_card() -> gpui::Div {
    ui::controls::raised_surface(Theme::radius_row(), ui::theme::Elevation::Popover.offset_blur()).occlude()
}

/// What an empty chat shows: how sending works, and commands to start from. A suggestion only
/// fills the question field; nothing is sent until Send.
fn empty_chat(cx: &mut Context<Browser>) -> AnyElement {
    centered(Icon::Sparkles, "Ask about this page, or anything")
        .child(
            div()
                .max_w(px(260.))
                .text_center()
                .text_size(px(TEXT_SMALL))
                .text_color(Theme::muted())
                .child("Nothing leaves this computer until you press Send. Type / for commands, or start with one:"),
        )
        .child(div().pt_1().flex().flex_wrap().justify_center().gap_1p5().children(commands::BUILT_IN.iter().enumerate().map(|(ix, (name, _))| {
            tab_stop(
                div()
                    .id(("assistant-suggest", ix))
                    .h(px(26.))
                    .px_3()
                    .flex()
                    .items_center()
                    .rounded(px(Theme::radius_control(26.)))
                    .bg(Theme::control())
                    .raised(Theme::radius_control(26.))
                    .text_size(px(TEXT_SMALL))
                    .cursor_pointer()
                    .relative()
                    .child(hover_fill(Theme::radius_control(26.)))
                    .child(*name),
            )
            .on_click(cx.listener(move |b, _, w, cx| {
                b.assistant.input.update(cx, |i, cx| {
                    i.set_text(format!("/{name} "), cx);
                    i.append_selected("", cx);
                });
                w.focus(&b.assistant.input.focus_handle(cx));
                cx.notify();
            }))
        })))
        .into_any_element()
}

/// Copy on every answer; on the last turn also Retry and Edit Question, and Insert into Page for
/// an answer. Earlier turns show theirs while the pointer is over the turn.
fn turn_actions(ix: usize, row: &core::Row, last: bool, cx: &mut Context<Browser>) -> Option<gpui::Div> {
    let answer = row.role == Role::Assistant && !row.text.is_empty() && row.text != core::FORGOTTEN;
    if !answer && !last {
        return None;
    }
    let text = row.text.clone();
    let action = |id: &'static str, glyph: Icon, tip: &'static str| {
        let button = row_action((id, ix), glyph, tip);
        if last { button } else { shown_on_hover(button, "assistant-turn") }
    };
    Some(
        div()
            .flex()
            .gap_0p5()
            .when(answer, |d| {
                d.child(action("assistant-copy", Icon::Copy, "Copy").on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(text.clone()))))
            })
            .when(last, |d| {
                d.child(action("assistant-retry", Icon::Reload, "Retry").on_click(cx.listener(|b, _, _, cx| b.retry_answer(cx))))
                    .child(action("assistant-edit", Icon::Pencil, "Edit Question").on_click(cx.listener(|b, _, w, cx| b.edit_question(w, cx))))
            })
            .when(last && answer, |d| {
                d.child(action("assistant-insert", Icon::FileDown, "Insert into Page").on_click(cx.listener(|b, _, _, cx| b.insert_last_answer(cx))))
            }),
    )
}

/// The current space's other tabs the assistant may read; a sleeping one is shown but cannot be
/// chosen, since adding it would load its page.
fn tab_picker(b: &Browser, cx: &Context<Browser>) -> AnyElement {
    let choices = b.model.assistant_tabs(&b.core, |key, t| b.tab_url(key).unwrap_or_else(|| t.url.clone()));
    let list = div().id("assistant-tabs").max_h(px(180.)).overflow_y_scroll().flex().flex_col().gap_1();
    if choices.is_empty() {
        return list.child(note("No other tab here can be added.").pt_0()).into_any_element();
    }
    list.children(choices.into_iter().enumerate().map(|(ix, choice)| {
        let row = div()
            .id(("assistant-tab", ix))
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .h(px(26.))
            .rounded(px(Theme::radius_small()))
            .text_size(px(TEXT_SMALL))
            .relative()
            .when(choice.awake, |d| d.child(ui::motion::hover_fill_with(Theme::radius_small(), Theme::control(), Theme::pressed())))
            .child(div().flex_1().min_w_0().one_line(choice.title.clone()));
        if !choice.awake {
            return row
                .text_color(Theme::muted())
                .child(div().flex_none().child("Asleep"))
                .tooltip(tooltip("Open this tab to add it", None))
                .into_any_element();
        }
        let key = choice.key;
        tab_stop(row.cursor_pointer()).tooltip(tooltip(choice.url, None)).on_click(cx.listener(move |b, _, _, cx| b.add_tab(key, cx))).into_any_element()
    }))
    .into_any_element()
}

/// The links of an answer again as a list of tab stops, so the keyboard reaches each one: Tab and
/// Shift-Tab move between them, Enter opens one through the same confirmation as a click.
fn link_list(blocks: &[Block], row: usize, cx: &Context<Browser>) -> Option<AnyElement> {
    let links: Vec<(String, String)> = blocks
        .iter()
        .flat_map(|block| match block {
            Block::Heading { spans, .. } | Block::Paragraph(spans) | Block::ListItem { spans, .. } | Block::Quote(spans) => spans.as_slice(),
            Block::Code { .. } | Block::Rule => &[],
        })
        .filter_map(|span| span.link.as_ref().map(|url| (links::shown(&span.text, url), url.clone())))
        .collect();
    (!links.is_empty()).then(|| {
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(note("Links").pt_0())
            .children(links.into_iter().enumerate().map(|(ix, (shown, url))| {
                tab_stop(
                    div().id(("assistant-link", row * 1_000 + ix)).text_size(px(TEXT_SMALL)).text_color(Theme::accent_text()).cursor_pointer().child(shown),
                )
                .on_click(cx.listener(move |b, _, w, cx| b.open_answer_link(&url, w, cx)))
            }))
            .into_any_element()
    })
}

/// An answer drawn natively: no remote images (they arrive as alt text), every link with its whole
/// address shown, opened only by a click through `open_answer_link`.
fn markdown(blocks: &[Block], row: usize, me: &gpui::WeakEntity<Browser>) -> Vec<AnyElement> {
    blocks
        .iter()
        .enumerate()
        .map(|(ix, block)| {
            let id = ("assistant-text", row * 10_000 + ix);
            match block {
                Block::Heading { level, spans } => div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .when(*level <= 2, |d| d.text_size(px(TEXT_TITLE)))
                    .child(spans_text(id, spans, me))
                    .into_any_element(),
                Block::Paragraph(spans) => div().child(spans_text(id, spans, me)).into_any_element(),
                Block::ListItem { depth, number, spans } => div()
                    .pl(px(12. * depth.saturating_sub(1) as f32))
                    .flex()
                    .gap_2()
                    .child(div().flex_none().text_color(Theme::muted()).child(number.map_or("•".to_owned(), |n| format!("{n}."))))
                    .child(div().flex_1().min_w_0().child(spans_text(id, spans, me)))
                    .into_any_element(),
                Block::Quote(spans) => {
                    div().pl_2().border_l_2().border_color(Theme::separator()).text_color(Theme::muted()).child(spans_text(id, spans, me)).into_any_element()
                }
                Block::Code { code, .. } => {
                    ui::controls::code_block(("assistant-code-copy", row * 10_000 + ix), code.trim_end().to_owned(), "Copy Code").into_any_element()
                }
                Block::Rule => div().h(px(1.)).bg(Theme::separator()).into_any_element(),
            }
        })
        .collect()
}

fn spans_text(id: (&'static str, usize), spans: &[Span], me: &gpui::WeakEntity<Browser>) -> InteractiveText {
    let mut text = String::new();
    let mut highlights: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
    let mut targets: Vec<(Range<usize>, String)> = Vec::new();
    for span in spans {
        let start = text.len();
        let mut style = HighlightStyle::default();
        match &span.link {
            Some(url) => {
                text.push_str(&links::shown(&span.text, url));
                style.color = Some(Theme::accent_text().into());
                style.underline = Some(UnderlineStyle { thickness: px(1.), ..Default::default() });
                targets.push((start..text.len(), url.clone()));
            }
            None => text.push_str(&span.text),
        }
        if span.style.bold {
            style.font_weight = Some(FontWeight::BOLD);
        }
        if span.style.italic {
            style.font_style = Some(FontStyle::Italic);
        }
        if span.style.strike {
            style.strikethrough = Some(StrikethroughStyle { thickness: px(1.), ..Default::default() });
        }
        if span.style.code {
            style.background_color = Some(Theme::control().into());
        }
        if style != HighlightStyle::default() && start < text.len() {
            highlights.push((start..text.len(), style));
        }
    }
    let (ranges, urls): (Vec<_>, Vec<_>) = targets.into_iter().unzip();
    let me = me.clone();
    InteractiveText::new(id, StyledText::new(text).with_highlights(highlights)).on_click(ranges, move |ix, window, cx| {
        if let Some(url) = urls.get(ix) {
            me.update(cx, |b, cx| b.open_answer_link(url, window, cx)).ok();
        }
    })
}
