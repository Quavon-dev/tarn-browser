// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The browser as a shell in another language drives it: JSON commands in, the parts of the state
//! they changed out (`state`), and the effects the shell carries out.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::time::Instant;

use browser_core::backdrop::{Input, Rect, Stage};
use browser_core::cert_error::{CertPage, Step};
use browser_core::gesture::{Follow, Scene};
use browser_core::haptics::Event as Haptic;
use browser_core::layout::Layout;
use browser_core::library::SAVED_FOR;
use browser_core::palette::{self, Entry, Item};
use browser_core::quick_links::{self, Edit, MenuCommand, MenuItem};
use browser_core::settings::Pressure;
use browser_core::sidebar::{DropAt, Snap, Step as SpaceStep, drop_tab, droppable, release};
use browser_core::space_share::{self, Shared};
use browser_core::switcher::Switcher;
use browser_core::tab_menu::{self, Command as TabCommand};
use browser_core::tabs::TabKey;
use browser_core::theme::Tokens;
use browser_core::theme_library as library;
use browser_core::toast::Tone;
use devkit::json_view::Tree;
use engine::nav_policy::PopupRule;
use engine::tarn_ext::PageKind;
use serde_json::{Value, json};
use shield::ShieldLevel;
use store::{HistoryEntry, TabKind};

use crate::assistant;
use crate::calendar;
use crate::cards;
use crate::clock::{Back, Change, Open};
use crate::commands::{self, Row};
use crate::data::Platform;
use crate::easels;
use crate::events::Answer;
use crate::held::Held;
use crate::keys;
use crate::lists::Wake;
use crate::media;
use crate::page_tools;
use crate::panels;
use crate::picked::Picked;
use crate::pointer::{self, Pointer};
use crate::settings_pages::{self, Open as OpenPage};
use crate::setup_scenes::{self, Setup};
use crate::shell::{Effect, FILTER_SWITCHES, ProfileProps, Shell};
use crate::side_lists::Lists;
use crate::state;
use crate::tablet;
use crate::themes::Look;
use crate::tips::{self, Tips};

/// What changes a site's own settings names the site in `about`, so none lands on the one a page moved on to.
const ABOUT_A_SITE: [&str; 8] = ["siteLevel", "siteBlocking", "sitePopups", "siteDark", "siteMute", "sitePermission", "siteClear", "forgetCertificate"];
const PAGES: [PageKind; 5] = [PageKind::Background, PageKind::Popup, PageKind::Options, PageKind::SidePanel, PageKind::Offscreen];

/// What the shell shows over the page, as it reports it.
pub(crate) struct Front {
    pub screen: String,
    /// The page stays in view beneath `screen`.
    pub page: bool,
}

impl Front {
    pub(crate) fn browsing(&self) -> bool {
        self.screen == "page"
    }
}

/// The address field while it is open.
#[derive(Default)]
pub(crate) struct Field {
    /// What is opened from it gets a tab of its own.
    pub new: bool,
    pub text: String,
    /// The completed end of `text`, in UTF-16 units.
    pub select: (usize, usize),
    pub typed: String,
    pub completed: Option<(String, String)>,
    pub history: Vec<HistoryEntry>,
    pub rows: Vec<HistoryEntry>,
    pub sections: Vec<(browser_core::command::Section, Vec<palette::Entry>)>,
    /// What a tablet's command card lists for `typed`.
    pub found: Vec<(browser_core::command::Section, Vec<commands::Row>)>,
    pub rejected: u32,
}

pub struct Session<D: Platform> {
    pub shell: Shell<D>,
    rev: u64,
    pub(crate) sent: BTreeMap<&'static str, Value>,
    pub(crate) props: Option<ProfileProps>,
    pub(crate) views_sent: HashMap<String, (u64, state::Props)>,
    pub(crate) look: Look,
    pub(crate) front: Front,
    pub(crate) field: Option<Field>,
    pub(crate) size: (f32, f32),
    pub(crate) system_light: bool,
    /// Whether the system asks for less transparency.
    pub(crate) opaque: bool,
    /// Whether the system asks for less motion.
    still: bool,
    /// Whether a screen reader is on, for the shell alone: a page is never told.
    pub(crate) reads: bool,
    /// Whether the address field blurs the page behind it even where the user picked clear glass.
    pub(crate) frosts: bool,
    pub(crate) tones: HashMap<TabKey, u32>,
    follow: Follow<TabKey>,
    /// The bar is small, out of the way of the page being read.
    pub(crate) folded: bool,
    /// The page in front is scrolled to its end.
    pub(crate) at_end: bool,
    /// The question on screen and since when; its answer waits out the click guard.
    pub(crate) asked: Option<(String, Instant)>,
    /// What that question is about, by which the next one is told from it, and how many there were.
    pub(crate) about: Option<String>,
    pub(crate) asks: u64,
    /// The notice on screen, its number and since when.
    pub(crate) noticed: Option<(String, u64, Instant)>,
    pub(crate) notices: u64,
    trusting: Option<(TabKey, CertPage)>,
    /// The spaces of a file another app opened, until the user adds or refuses them.
    pub(crate) shared: Vec<Shared>,
    pub(crate) settings: Option<OpenPage>,
    pub(crate) panel: Option<panels::Open>,
    pub(crate) setup: Option<Setup>,
    pub(crate) held: Option<Held>,
    pub(crate) tips: Tips,
    /// The number of matches a screen reader said last.
    pub(crate) results: Option<String>,
    /// The article on screen, so the next one shows the reader anew.
    reading: Option<(TabKey, String)>,
    /// Whether a page's markup is on screen.
    viewing: bool,
    stage: Option<Stage>,
    pub(crate) lists: Lists,
    pub(crate) pointer: Pointer,
    /// The space a swipe pulls in.
    pub(crate) pull: Option<Pull>,
    /// What the tab or bookmark in the hand is over.
    pub(crate) snap: Option<Snap>,
    /// The saved download whose check mark already has an end.
    ringed: Option<Instant>,
    /// The recent tabs Ctrl+Tab steps through until Ctrl is let go.
    pub(crate) switcher: Option<Switcher>,
    wake: Wake,
}

/// How many steps a second `browser_core::sidebar::release` takes a finger's speed in.
const STEPS: f32 = 60.;

/// Space `ix`, pulled in over space `from`: its colours and how much of the way is done.
pub(crate) struct Pull {
    pub from: usize,
    ix: usize,
    pub to: Tokens,
    pub share: f32,
}

/// What a command asks of the shell, and what it answers.
#[derive(Default)]
pub(crate) struct Out {
    pub effects: Vec<Effect>,
    pub asks: Vec<Value>,
    pub result: Value,
    pub change: Change,
}

impl Out {
    pub fn of(change: Change) -> Out {
        Out { change, ..Out::default() }
    }

    pub fn data(effects: Vec<Effect>) -> Out {
        Out { effects, change: Change::Data, ..Out::default() }
    }

    pub fn screen(effects: Vec<Effect>) -> Out {
        Out { effects, change: Change::Screen, ..Out::default() }
    }

    pub fn ask(mut self, ask: Value) -> Out {
        self.asks.push(ask);
        self
    }
}

/// Has the shell let the user pick a file of at most `max` bytes and send `call` with its `path` and `name`.
pub(crate) fn pick_file(max: impl Into<Value>, call: Value) -> Value {
    json!({ "do": "pickFile", "pick": { "kind": "file", "types": ["*/*"], "max": max.into() }, "call": call })
}

pub(crate) fn haptic(event: Haptic) -> Value {
    json!({ "do": "haptic", "kind": format!("{:?}", event.kind()).to_ascii_lowercase() })
}

/// What a screen reader says once, after what it is saying.
pub(crate) fn say(text: &str) -> Value {
    json!({ "do": "say", "text": text })
}

pub(crate) fn show(screen: &str) -> Value {
    json!({ "do": "show", "screen": screen })
}

fn text<'a>(call: &'a Value, name: &str) -> &'a str {
    call[name].as_str().unwrap_or_default()
}

fn on(call: &Value) -> bool {
    call["on"].as_bool().unwrap_or(false)
}

pub(crate) fn tab_name(key: TabKey) -> String {
    format!("{}{}", if key.private { 'p' } else { 'n' }, key.id)
}

pub(crate) fn key_of(name: &str) -> Option<TabKey> {
    let id = name.strip_prefix(['n', 'p'])?.parse().ok()?;
    Some(TabKey { private: name.starts_with('p'), id })
}

fn effect_json(effect: Effect) -> Value {
    match effect {
        Effect::Command(key, name, args) => json!({ "do": "command", "view": tab_name(key), "name": name, "args": args }),
        Effect::Open(url) => json!({ "do": "open", "url": url }),
        Effect::PagePost(install, kind, message) => json!({
            "do": "command",
            "view": state::page_name(&install, kind),
            "name": crate::extensions::POST,
            "args": { "world": crate::extensions::world(&install), "frame": null, "json": message },
        }),
        Effect::PageServers(install, servers) => {
            let views = PAGES.into_iter().filter(|kind| browser_core::tarn_ext::servers::reaches_servers(*kind)).map(|kind| state::page_name(&install, kind));
            json!({ "do": "servers", "views": views.collect::<Vec<_>>(), "name": crate::extensions::SERVERS, "args": servers })
        }
        Effect::RulesDue(profile) => json!({
            "do": "later",
            "ms": browser_core::tarn_ext::runtime::RULES_DELAY.as_millis() as u64,
            "call": { "do": "rulesDue", "profile": profile },
        }),
        Effect::Translate { key, page, start, texts, source, target } => json!({
            "do": "translate", "tab": tab_name(key), "page": page, "start": start, "texts": texts,
            "source": engine::translation::language(&source), "target": engine::translation::language(&target),
        }),
    }
}

impl<D: Platform> Session<D> {
    /// Opens the browser kept in `dir`; `wake` rings, from any thread, when `{"do":"wake"}` has
    /// something to take in.
    pub fn open(dir: &Path, wake: Wake) -> Session<D> {
        let mut shell = Shell::open(dir);
        shell.start_filters(wake.clone());
        shell.start_sync();
        shell.restore_splits();
        let look = shell.take_look().expect("a shell opens with a look");
        let mut session = Session {
            shell,
            rev: 0,
            sent: BTreeMap::new(),
            props: None,
            views_sent: HashMap::new(),
            look,
            front: Front { screen: "page".into(), page: true },
            field: None,
            size: (0., 0.),
            system_light: false,
            opaque: false,
            still: false,
            reads: false,
            frosts: false,
            tones: HashMap::new(),
            follow: Follow::default(),
            folded: false,
            at_end: false,
            asked: None,
            about: None,
            asks: 0,
            noticed: None,
            notices: 0,
            trusting: None,
            shared: Vec::new(),
            settings: None,
            panel: None,
            setup: None,
            held: None,
            tips: Tips::default(),
            results: None,
            reading: None,
            viewing: false,
            stage: None,
            lists: Lists::default(),
            pointer: Pointer::default(),
            pull: None,
            snap: None,
            ringed: None,
            switcher: None,
            wake,
        };
        session.start_extensions();
        session.setup = setup_scenes::first(&session.shell);
        session
    }

    fn start_extensions(&mut self) {
        self.shell.ext.locales = <D::Device as crate::device::Device>::preferred_languages();
        if let Some(profile) = self.shell.extension_profile() {
            self.shell.load_extensions(profile);
        }
    }

    /// The whole state, for a shell that has none of it.
    pub fn all(&mut self) -> Value {
        self.sent.clear();
        self.views_sent.clear();
        self.answer(Out::of(Change::Data), Instant::now())
    }

    /// Runs one command and answers with what it changed.
    pub fn call(&mut self, call: &str) -> Value {
        self.call_at(&serde_json::from_str(call).unwrap_or_default(), Instant::now())
    }

    pub fn call_at(&mut self, call: &Value, now: Instant) -> Value {
        let out = self.run(call, now);
        self.answer(out, now)
    }

    fn answer(&mut self, mut out: Out, now: Instant) -> Value {
        self.shell.end_parted_transfers();
        let tail = self.shell.step(|_| Vec::new());
        out.effects.extend(tail);
        let moved = settings_pages::follow_profile(self, now);
        out.effects.extend(moved.effects);
        out.change = out.change.max(moved.change);
        if std::mem::take(&mut self.shell.ext.show_popup) {
            out.asks.push(show("extension"));
        }
        if std::mem::take(&mut self.shell.arrived) && self.setup.is_none() {
            self.field = None;
            out.asks.push(show("page"));
        }
        out.asks.extend(self.tell_closed());
        self.shell.keep_splits();
        let mut parts = serde_json::Map::new();
        let hung = self.hung_changed(now);
        if matches!(out.change, Change::Chat | Change::Colors) && !hung {
            self.keep(state::parts(self, out.change, now), &mut parts);
        } else if out.change != Change::Nothing || hung {
            out.change = out.change.max(Change::Screen);
            if out.change == Change::Data {
                self.props = self.shell.profile_props();
            }
            out.asks.extend(assistant::follow(self));
            out.effects.extend(panels::follow(self));
            out.asks.extend(self.follow_reader());
            out.asks.extend(self.follow_source());
            out.asks.extend(page_tools::follow(self));
            out.asks.extend(easels::follow(self));
            self.follow_held();
            out.asks.extend(setup_scenes::follow(self));
            state::follow_look(self);
            state::note_question(self, now);
            state::note_notice(self, now);
            calendar::follow(self);
            out.asks.extend(tips::follow(self));
            out.asks.extend(self.follow_ring());
            out.asks.extend(panels::results(self));
            self.follow_page();
            settings_pages::follow_servers(&mut self.shell);
            if self.settings.is_none() {
                self.sent.remove("settingsPage");
            }
            if self.panel.is_none() {
                self.sent.remove("panel");
            }
            if self.setup.is_none() {
                self.sent.remove("setup");
            }
            self.keep(state::parts(self, out.change, now), &mut parts);
            if let Some(views) = state::views(self) {
                parts.insert("views".into(), views);
            }
        }
        if !parts.is_empty() {
            self.rev += 1;
        }
        let effects: Vec<Value> = out.effects.into_iter().map(effect_json).chain(out.asks).collect();
        json!({ "rev": self.rev, "parts": parts, "effects": effects, "result": out.result })
    }

    /// What closed, for a screen reader: a notice that has just appeared says it, one that already said the same is not read again.
    fn tell_closed(&mut self) -> Option<Value> {
        let text = self.shell.closed.take().filter(|_| self.reads)?;
        let appears = self.shell.notice.as_ref() == Some(&text) && self.noticed.as_ref().is_none_or(|(was, ..)| *was != text);
        (!appears).then(|| say(&text))
    }

    /// Adds to `parts` what differs from what the shell has.
    fn keep(&mut self, now: Vec<(&'static str, Value)>, parts: &mut serde_json::Map<String, Value>) {
        for (name, part) in now {
            if self.sent.get(name) != Some(&part) {
                self.sent.insert(name, part.clone());
                parts.insert(name.to_owned(), part);
            }
        }
    }

    /// Shows the reader with each article, and the page again once its article is gone.
    fn follow_reader(&mut self) -> Option<Value> {
        let reading = self.shell.reader.as_ref().map(|r| (r.key, r.url.clone()));
        let before = std::mem::replace(&mut self.reading, reading);
        match &self.reading {
            Some(_) if self.reading != before => Some(show("reader")),
            None if self.panel.take_if(|open| open.id == "reader").is_some() => Some(show("page")),
            _ => None,
        }
    }

    /// Shows the markup a page answered with, and the page again once it is gone.
    fn follow_source(&mut self) -> Option<Value> {
        self.shell.source.take_if(|(key, _)| self.shell.model.active != Some(*key));
        let viewing = self.shell.source.is_some();
        match std::mem::replace(&mut self.viewing, viewing) {
            false if viewing => Some(show("source")),
            _ if !viewing && self.panel.take_if(|open| open.id == "source").is_some() => Some(show("page")),
            _ => None,
        }
    }

    /// Whether anything may move: neither the system nor the user asks for less motion.
    pub(crate) fn moves(&self) -> bool {
        !self.still && !self.look.reduce_motion
    }

    /// The menu of a held link goes with the page it belongs to.
    fn follow_held(&mut self) {
        let s = &self.shell;
        self.held.take_if(|held| if held.view == "peek" { s.peek_view().is_none() } else { s.model.active != key_of(&held.view) || s.peek_view().is_some() });
    }

    /// Brings the bar back with a new page, a load, typing or anything over the page.
    fn follow_page(&mut self) {
        let loading = self.shell.active_page().is_some_and(|p| p.loading);
        let scene = Scene {
            tab: self.shell.model.active,
            loading,
            typing: self.field.is_some(),
            covered: !self.front.browsing() || self.asked.is_some() || self.shell.chat.open,
        };
        if self.follow.seen(scene) {
            (self.folded, self.at_end) = (false, false);
        }
    }

    fn scrolled(&mut self, data: &Value) -> Out {
        let (y, end) = (data["y"].as_f64().unwrap_or_default() as f32, data["end"].as_bool().unwrap_or(false));
        let folds = self.follow.scrolled(y, end, self.folded).filter(|_| self.shell.switch_on(browser_core::prefs::SHRINK_BAR));
        let before = (self.folded, self.at_end);
        (self.folded, self.at_end) = (folds.unwrap_or(self.folded), end);
        Out::of(if before == (self.folded, self.at_end) { Change::Nothing } else { Change::Screen })
    }

    pub(crate) fn unfold(&mut self) -> Out {
        self.follow.folded();
        self.folded = false;
        Out::of(Change::Screen)
    }

    pub(crate) fn fold(&mut self) -> Out {
        self.follow.folded();
        self.folded = true;
        Out::of(Change::Screen)
    }

    pub(crate) fn sent(&self, part: &str) -> bool {
        self.sent.contains_key(part)
    }

    fn hung_changed(&self, now: Instant) -> bool {
        self.sent.get("page").is_some_and(|p| p["hung"].is_null() == self.shell.hung(now))
    }

    pub(crate) fn named(&self, call: &Value) -> Option<TabKey> {
        key_of(text(call, "tab")).filter(|key| self.shell.model.tab(*key).is_some())
    }

    pub(crate) fn done(&mut self, act: impl FnOnce(&mut Shell<D>)) -> Out {
        Out::data(self.shell.step(|s| {
            act(s);
            Vec::new()
        }))
    }

    pub(crate) fn act(&mut self, act: impl FnOnce(&mut Shell<D>) -> Vec<Effect>) -> Out {
        Out::data(self.shell.step(act))
    }

    fn run(&mut self, call: &Value, now: Instant) -> Out {
        if ABOUT_A_SITE.contains(&text(call, "do")) && call["about"].as_str() != self.shell.site_about().as_deref() {
            return Out::default();
        }
        if call["confirmed"] != true
            && let Some(question) = crate::confirm::question(&self.shell, call)
        {
            return Out { result: json!({ "confirm": question }), ..Out::default() };
        }
        match text(call, "do") {
            "tick" => {
                let browsing = self.front.browsing() && self.field.is_none();
                let (effects, change) = self.shell.tick(now, on(call), browsing);
                Out { effects, change: if calendar::due(self) { change.max(Change::Screen) } else { change }, ..Out::default() }
            }
            "wake" => {
                let ring = if self.shell.settle_ring(now) { Change::Screen } else { Change::Nothing };
                Out::of(self.shell.run_jobs().max(ring))
            }
            "device" => {
                let pressure = match text(call, "pressure") {
                    "critical" => Pressure::Critical,
                    "warn" => Pressure::Warning,
                    _ => Pressure::Normal,
                };
                Out::of(self.shell.device_state(now, pressure, call["saving"].as_bool().unwrap_or(false)))
            }
            "extensions" => Out::screen(if self.shell.has_extensions() { self.shell.extensions_tick(now) } else { Vec::new() }),
            "media" => {
                if let Some(control) = media::control(text(call, "act")) {
                    return self.act(|s| s.press_media(control));
                }
                if call["act"] == "say" {
                    let shown = self.shell.meet_chat().map(|(key, _)| key).filter(|key| self.named(call) == Some(*key));
                    return shown.map_or_else(Out::default, |key| self.act(|s| s.send_meet(key, text(call, "text"))));
                }
                let effects = self.shell.poll_media();
                if effects.is_empty() { Out::default() } else { Out::screen(effects) }
            }
            "size" => {
                let side = |name: &str| call[name].as_f64().unwrap_or_default() as f32;
                self.size = (side("width"), side("height"));
                self.shell.set_wide(self.size.0 >= browser_core::layout::MAC_WIDTH);
                self.arrange();
                Out::of(Change::Data)
            }
            "appearance" => {
                self.system_light = call["light"].as_bool().unwrap_or(false);
                self.opaque = call["opaque"].as_bool().unwrap_or(false);
                self.still = call["still"].as_bool().unwrap_or(false);
                self.reads = call["reads"].as_bool().unwrap_or(false);
                self.frosts = call["frosts"].as_bool().unwrap_or(false);
                Out::of(Change::Data)
            }
            "front" => {
                self.front = Front { screen: text(call, "screen").to_owned(), page: call["page"].as_bool().unwrap_or(false) };
                self.setup.iter_mut().for_each(setup_scenes::seen);
                let out = Out::of(Change::Data);
                if self.front.screen == "setup" && !setup_scenes::ready(self) { out.ask(show("page")) } else { out }
            }
            "back" => self.back(),
            "event" => self.event(text(call, "view"), text(call, "name"), &call["data"], now),
            "field" | "type" | "go" | "pick" | "editUrl" | "cancel" => self.field_command(call, now),
            "edge" => pointer::edge(self, call, now),
            "hover" => pointer::hover(self, call, now),
            "rowMenu" | "rowCommand" => self.row_command(call, now),
            "pickCancel" => self.act(Shell::cancel_pick),
            "heldPick" => {
                let Some(pick) = self.held.as_ref().and_then(|held| held.pick(call)) else { return Out::default() };
                self.held = None;
                Out::of(Change::Screen).ask(pick)
            }
            "heldClose" => {
                self.held = None;
                Out::of(Change::Screen)
            }
            "newTab" => self.new_tab(),
            "open" => {
                let (typed, new) = (text(call, "text"), call["new"].as_bool().unwrap_or(false));
                self.open_text(typed, new)
            }
            "unfold" => self.unfold(),
            "beside" => Out { result: tips::pages_beside(self), ..Out::default() },
            "swipe" => tips::swipe(self, call),
            "tip" => tips::gone(self, call),
            "calendar" => calendar::run(self, call),
            "linkMenu" | "linkCommand" | "saveLink" => self.link_command(call),
            "link" if call["stays"] == true => self.act(|s| s.open_bookmark(text(call, "url"))),
            "link" => {
                let (url, new) = (text(call, "url"), self.field.take().is_some_and(|f| f.new));
                self.act(|s| if new { s.open_typed_in_new_tab(url) } else { s.navigate(url) }).ask(show("page"))
            }
            "importSpace" => commands::import_space(),
            "spaceFile" => self.space_file(Path::new(text(call, "path"))),
            "appLink" => self.app_link(text(call, "url"), now),
            "closeSheet" => self.close_sheet().unwrap_or_default(),
            "openSheet" => self.done(Shell::peek_to_tab).ask(show("page")),
            "answer" | "external" | "servers" | "spaces" | "extension" | "cert" | "trust" | "trusted" | "leave" | "https" | "visit" | "proposal" => {
                self.question(call, now)
            }
            "refuse" => cards::refusal(self).map_or_else(Out::default, |call| self.question(&call, now)),
            "notice" => self.notice(call, now),
            "tabMenu" | "tabActs" | "tabCommand" | "activate" | "close" | "rename" | "drop" | "group" | "closeGroup" | "still" | "reopen" | "burner"
            | "private" => self.tab_command(call),
            "space" => {
                let ix = call["ix"].as_u64().unwrap_or(u64::MAX) as usize;
                self.done(|s| {
                    s.choose_space(ix, browser_core::now());
                })
            }
            "spacesBeside" => {
                let beside = |step| self.shell.neighbour_space(step);
                Out { result: json!({ "previous": beside(SpaceStep::Previous), "next": beside(SpaceStep::Next) }), ..Out::default() }
            }
            "spaceSwipe" => {
                let number = |name: &str| call[name].as_f64().unwrap_or_default() as f32;
                let step = release(number("x"), number("vx") / STEPS, number("width"));
                Out { result: json!(step.and_then(|step| self.shell.neighbour_space(step))), ..Out::default() }
            }
            "spacePull" => self.pull_space(call),
            "dragOver" => {
                let drop = &call["drop"];
                let over = self.named(drop).zip(self.drop_at(drop)).filter(|(key, at)| droppable(&self.shell.model, *key, at.kind));
                self.snapped(over.and_then(|(_, at)| Snap::of(&at)))
            }
            "searchEffect" => {
                let side = |name: &str| call[name].as_f64().unwrap_or_default().clamp(0., 4096.) as f32;
                let frame =
                    crate::frame::effect(&self.look.search_effect, (side("width"), side("height")), side("corner"), call["seconds"].as_f64().map(|s| s as f32));
                Out { result: json!(frame), ..Out::default() }
            }
            "lake" => {
                let side = |name: &str| call[name].as_f64().unwrap_or_default() as f32;
                let named = call["theme"].as_str().map(|id| library::cards(&self.shell.core.disk).into_iter().find(|card| card.id.key() == id));
                let Some((tokens, scheme)) = named.map_or(Some((self.look.tokens, self.look.scheme)), |card| card.map(|c| (c.tokens, c.scheme))) else {
                    return Out::default();
                };
                let lake = browser_core::floating::lake(&tokens, scheme == browser_core::theme::Scheme::Light, side("width"), side("height"), side("names"));
                Out { result: json!(lake), ..Out::default() }
            }
            "sidebar" | "tabsOnTop" | "sidebarMenu" | "sidebarCommand" | "split" => tablet::run(self, call, now),
            "key" => keys::pressed(self, call, now),
            "switch" => keys::switch(self, call),
            "shortcuts" => Out { result: keys::list(&self.shell), ..Out::default() },
            "set" | "choose" => self.set(call),
            "away" => settings_pages::save(self, now),
            "settingsPage" | "settingsDraft" | "settingsSearch" => self.settings_command(call, now),
            "panel" | "panelText" | "panelDue" | "panelAct" | "speech" => panels::run(self, call, now),
            "measure" => Out { result: page_tools::measure(&self.shell, call), ..Out::default() },
            "openFile" => self.done(|s| s.open_picked(Path::new(text(call, "path")), text(call, "name"))).ask(show("page")),
            "captureArea" => page_tools::capture_area(self, call),
            "captureElement" => page_tools::capture_element(self, call),
            "clipToEasel" => page_tools::clip_to_easel(self, call),
            "insertSnippet" => self.pick_snippet(),
            "liveLate" => {
                self.shell.live_late(call);
                Out::of(Change::Screen)
            }
            "setting" => settings_pages::run(self, call, now),
            "assistant" => assistant::run(self, call, now),
            "setup" => setup_scenes::run(self, call),
            "shareFailed" => self.done(|s| s.toast_as(Tone::Warning, "Tarn could not share the file.".into())),
            "rulesDue" => {
                let profile = call["profile"].as_i64().unwrap_or_default();
                Out::screen(self.shell.rules_due(profile, now))
            }
            "translated" => self.translated(call),
            _ => self.page_command(call, now),
        }
    }

    /// A web address another app handed over; nothing but http and https is taken.
    fn app_link(&mut self, url: &str, now: Instant) -> Out {
        if !url::Url::parse(url).is_ok_and(|url| matches!(url.scheme(), "http" | "https")) {
            return Out::default();
        }
        self.done(|s| s.open_app_links(vec![url.to_owned()], now))
    }

    /// Reads the copy of a space file another app opened, which goes with this one read, and asks about it.
    fn space_file(&mut self, path: &Path) -> Out {
        let read = Picked::new::<D>(path).and_then(|file| Ok(space_share::read(&file.read(space_share::MAX_FILE as u64)?)?));
        let read = read.and_then(|shared| match space_share::target(&self.shell.model, &self.shell.core.disk) {
            Some(_) => Ok(shared),
            None => Err("Switch to a space of the profile to add it to.".to_owned()),
        });
        match read {
            Ok(shared) => self.shared = shared,
            Err(why) => self.shell.toast_as(Tone::Warning, why),
        }
        Out::of(Change::Data).ask(show("page"))
    }

    /// Follows the window's size and the layout picked.
    pub(crate) fn arrange(&mut self) {
        self.shell.sidebar_layout = tablet::layout(&self.shell, self.size) == Layout::Mac;
        setup_scenes::arrange(self);
    }

    fn settings_command(&mut self, call: &Value, now: Instant) -> Out {
        match text(call, "do") {
            "settingsSearch" => return Out { result: settings_pages::search(self, text(call, "text")), ..Out::default() },
            "settingsPage" => return settings_pages::turn(self, call["id"].as_str(), now),
            _ => {
                let Some(open) = &mut self.settings else { return Out::default() };
                open.drafts.entry(text(call, "key").to_owned()).or_default().insert(text(call, "name").to_owned(), text(call, "text").to_owned());
            }
        }
        Out::of(Change::Screen)
    }

    /// Closes what lies over the page without being a screen of the shell's own.
    fn close_sheet(&mut self) -> Option<Out> {
        if self.shell.peek_view().is_some() {
            return Some(self.done(Shell::close_link_peek));
        }
        if self.shell.ext.auth.is_some() {
            return Some(self.act(|s| s.finish_auth(None, Instant::now())));
        }
        self.shell.popup().is_some().then(|| self.act(Shell::close_popup))
    }

    fn back(&mut self) -> Out {
        let closed = if self.held.take().is_some() {
            Some(Out::of(Change::Screen))
        } else if !self.shared.is_empty() {
            self.shared.clear();
            Some(Out::of(Change::Screen))
        } else if self.asked.is_none() && self.field.is_none() {
            let picks = self.shell.picking.is_some() || self.shell.capturing.is_some();
            if picks { Some(self.act(Shell::cancel_pick)) } else { self.close_sheet().or_else(|| assistant::back(self)) }
        } else {
            None
        };
        if let Some(out) = closed {
            return Out { result: json!("stay"), ..out };
        }
        let setup = self.front.screen == "setup";
        let open = Open {
            page: self.front.page && self.field.is_none(),
            field: self.field.is_some(),
            intro: setup && self.setup.as_ref().is_some_and(|s| s.intro),
            setup,
            screen: !self.front.browsing(),
        };
        let (mut out, result) = match self.shell.back(open) {
            Back::Stay => (Out::default(), "stay"),
            Back::CloseField => {
                self.field = None;
                (Out::of(Change::Screen), "field")
            }
            Back::EndIntro => (setup_scenes::run(self, &json!({ "act": "introDone" })), "intro"),
            Back::CloseSetup => (setup_scenes::close(self), "setup"),
            Back::CloseScreen => (Out::default(), "screen"),
            Back::PageBack => (Out::screen(self.shell.active_command("back", Value::Null)), "page"),
            Back::Leave => (Out::default(), "leave"),
        };
        out.result = json!(result);
        out
    }

    fn page_command(&mut self, call: &Value, now: Instant) -> Out {
        let name = text(call, "do");
        match name {
            "reload" => self.act(|s| s.reload_active("reload")).ask(haptic(Haptic::Refresh)),
            "stop" => self.act(Shell::stop_loading),
            "pageBack" => self.act(|s| s.active_command("back", Value::Null)),
            "forward" => self.act(|s| s.active_command("forward", Value::Null)),
            "dismissError" => self.act(Shell::dismiss_error),
            "wait" => self.act(|s| s.wait_for_page(now)),
            "reloadHung" => self.act(Shell::reload_hung),
            "copyLink" => {
                let link = self.shell.copy_link(call["clean"].as_bool().unwrap_or(false));
                self.copied(link)
            }
            "share" => {
                let url = self.shell.share_url();
                let out = Out::of(Change::Screen);
                match url {
                    Some(url) => out.ask(json!({ "do": "share", "url": url })),
                    None => out,
                }
            }
            "bookmark" => panels::bookmark(self, None),
            "later" => self.done(|s| {
                s.save_for_later(browser_core::now());
            }),
            "reader" => self.act(Shell::open_reader),
            "source" => self.act(Shell::view_source),
            "sourceText" => {
                let markup = self.shell.source.as_ref().map(|(_, markup)| markup);
                let result = match call["from"].as_u64() {
                    Some(from) => json!(markup.and_then(|markup| page_tools::source_part(markup, from as usize))),
                    None => json!(markup),
                };
                Out { result, ..Out::default() }
            }
            "json" => page_tools::json(self, call),
            "zoom" => {
                let step = call["step"].as_f64().unwrap_or_default();
                self.act(|s| if step == 0. { s.zoom(1.) } else { s.zoom_by(step) })
            }
            "siteLevel" => {
                let level = ShieldLevel::parse(text(call, "level"));
                self.done(|s| {
                    s.set_site_level(level);
                })
                .ask(haptic(Haptic::Toggle))
            }
            "siteBlocking" => {
                let blocking = on(call);
                self.done(|s| s.set_site_paused(!blocking)).ask(haptic(Haptic::Toggle))
            }
            "sitePopups" => {
                let rule = browser_core::site::POPUP_RULES.iter().find(|(_, name)| *name == text(call, "rule")).map_or(PopupRule::Default, |(rule, _)| *rule);
                self.done(|s| s.set_site_popups(rule)).ask(haptic(Haptic::Toggle))
            }
            "siteDark" => {
                let dark = on(call);
                self.done(|s| {
                    s.set_site_dark(dark);
                })
            }
            "siteMute" => self.act(|s| s.model.active.map(|key| s.toggle_site_muted(key)).unwrap_or_default()),
            "sitePermission" => self.done(|s| cards::set_permission(s, call)).ask(haptic(Haptic::Toggle)),
            "siteClear" => self.act(Shell::clear_site),
            "copyFingerprint" => self.copy_fingerprint(text(call, "fingerprint")),
            "transfer" => self.transfer(text(call, "id"), text(call, "act")),
            "forgetCertificate" => self.done(Shell::remove_active_cert_exception),
            _ => Out { result: json!({ "unknown": name }), ..Out::default() },
        }
    }

    fn copy_fingerprint(&mut self, fingerprint: &str) -> Out {
        let cert = self.shell.active_page().and_then(|p| p.cert.as_ref());
        let shown = cert.is_some_and(|cert| cert.error.details().iter().any(|d| d.fingerprint == fingerprint));
        if !shown {
            return Out::default();
        }
        self.shell.toast_as(Tone::Success, "Fingerprint copied".into());
        self.copied(Some(fingerprint.to_owned()))
    }

    fn transfer(&mut self, id: &str, act: &str) -> Out {
        let (command, keep) = match act {
            "keep" => ("downloadKeep", true),
            "delete" => ("downloadKeep", false),
            "pause" => ("downloadPause", false),
            "resume" => ("downloadResume", false),
            "cancel" => ("downloadCancel", false),
            _ => return Out::default(),
        };
        self.act(|s| s.transfer_command(id, command, keep))
    }

    /// The menu of a quick link, its rows named by their place, and what they do.
    fn link_command(&mut self, call: &Value) -> Out {
        let profile = self.shell.model.profile();
        let links = self.shell.core.quick_links(profile);
        let editable = self.shell.core.quick_links_editable(profile);
        let ix = call["link"].as_u64().and_then(|ix| usize::try_from(ix).ok()).filter(|ix| *ix < links.len());
        if text(call, "do") == "saveLink" {
            let (title, url) = (text(call, "name").to_owned(), text(call, "url").to_owned());
            return self.edit_links(match ix {
                Some(ix) => Edit::Replace { ix, title, url },
                None => Edit::Add { title, url },
            });
        }
        let Some(ix) = ix else { return Out::default() };
        let items = quick_links::menu(ix, links.len(), editable);
        let adds = editable && links.len() < quick_links::MAX;
        if text(call, "do") == "linkMenu" {
            let mut rows: Vec<Value> = items.iter().enumerate().map(|(at, item)| state::link_row(at, item)).collect();
            rows.extend(adds.then(|| json!({ "id": "add", "label": format!("{}\u{2026}", quick_links::ADD), "enabled": true })));
            return Out { result: json!(rows), ..Out::default() };
        }
        let form = |link: Value, name: &str, url: &str| Out { result: json!({ "edit": { "link": link, "name": name, "url": url } }), ..Out::default() };
        let id = text(call, "id");
        if id == "add" {
            return if adds { form(Value::Null, "", "") } else { Out::default() };
        }
        match id.parse::<usize>().ok().and_then(|at| items.get(at)) {
            Some(MenuItem::Command(MenuCommand::OpenInNewTab, ..)) => {
                let url = links[ix].url.clone();
                self.field = None;
                self.act(|s| s.open_typed_in_new_tab(&url)).ask(show("page"))
            }
            Some(MenuItem::Command(MenuCommand::Edit, ..)) => form(json!(ix), &links[ix].title, &links[ix].url),
            Some(MenuItem::Command(MenuCommand::Hide, ..) | MenuItem::Shown(_)) => self.done(|s| s.set_switch(quick_links::SHOW, false)),
            Some(MenuItem::Command(command, _, true)) => quick_links::menu_edit(*command, ix).map_or_else(Out::default, |edit| self.edit_links(edit)),
            _ => Out::default(),
        }
    }

    fn edit_links(&mut self, edit: Edit) -> Out {
        let saved = self.shell.core.edit_quick_links(self.shell.model.profile(), edit);
        Out { result: json!(saved.err()), ..Out::of(Change::Data) }
    }

    pub(crate) fn copied(&mut self, copied: Option<String>) -> Out {
        let out = Out::of(Change::Screen);
        match copied {
            Some(text) => out.ask(json!({ "do": "copy", "text": text })).ask(haptic(Haptic::Copied)),
            None => out,
        }
    }

    fn open_text(&mut self, typed: &str, new: bool) -> Out {
        if self.shell.rejects(typed) {
            if let Some(field) = &mut self.field {
                field.rejected += 1;
            }
            return Out::of(Change::Screen).ask(haptic(Haptic::Rejected));
        }
        self.field = None;
        self.act(|s| if new { s.open_typed_in_new_tab(typed) } else { s.navigate_typed(typed) }).ask(show("page"))
    }

    /// Whether the screen shows `key`'s page with nothing over it but the bar, so its picture may be taken from there.
    fn uncovered(&self, key: TabKey) -> bool {
        let s = &self.shell;
        let page = s.active_page().is_some_and(|p| p.error.is_none());
        let chrome =
            self.asked.is_some() || self.field.is_some() || self.panel.is_some() || self.settings.is_some() || self.setup.is_some() || self.shell.chat.open;
        page && !chrome && s.model.active == Some(key) && self.front.page && self.front.screen == "page" && s.notice.is_none() && !s.hung(Instant::now())
    }

    pub(crate) fn new_tab(&mut self) -> Out {
        let reuse = self.shell.new_tab_reuses();
        let empty = !reuse && self.shell.switch_on(browser_core::prefs::NEW_TAB_START_PAGE);
        if empty {
            self.shell.step(|s| {
                s.new_tab(None);
                Vec::new()
            });
        }
        if !self.shell.sidebar_layout || !(empty || reuse) {
            self.open_field(!reuse && !empty);
        }
        Out::of(Change::Data).ask(show("page"))
    }

    pub(crate) fn open_field(&mut self, new: bool) {
        let s = &self.shell;
        let private = s.model.private();
        let history = s.suggestion_history();
        let bookmarks = s.profile_id().filter(|_| !private).and_then(|id| s.store().bookmarks(id).ok()).unwrap_or_default();
        let shown = if private { &[][..] } else { &history };
        let data = palette::Data { tabs: &s.model.tabs, active: s.model.active.map(|k| k.id), bookmarks: &bookmarks, history: shown, now: browser_core::now() };
        let sections = palette::sections(&self.commands(), |c| self.offers(c), &data);
        let rows = self.last_pages(&history);
        self.field = Some(Field { new, sections, history, rows, ..Field::default() });
    }

    /// The pages visited last, each address once and without the one in front.
    fn last_pages(&self, history: &[HistoryEntry]) -> Vec<HistoryEntry> {
        let front = self.shell.active_url();
        let mut seen = std::collections::HashSet::from([front.as_str()]);
        history.iter().filter(|h| seen.insert(h.url.as_str())).take(state::FOUND).cloned().collect()
    }

    fn type_text(&mut self, value: &str) {
        let Some(mut field) = self.field.take() else { return };
        field.rejected = 0;
        if let Some(full) = self.shell.expand_snippet(value) {
            (field.typed, field.completed, field.rows) = (full.clone(), None, Vec::new());
            field.select = (full.encode_utf16().count(), full.encode_utf16().count());
            field.text = full;
        } else {
            let (rows, completion) = self.shell.suggest_from(&field.history, &field.typed, value);
            field.typed = value.to_owned();
            field.rows = if value.trim().is_empty() { self.last_pages(&field.history) } else { rows };
            let full = format!("{value}{}", completion.as_ref().map_or("", |c| c.suffix.as_str()));
            field.completed = completion.map(|c| (full.clone(), c.url.to_string()));
            field.select = (value.encode_utf16().count(), full.encode_utf16().count());
            field.text = full;
        }
        if self.shell.sidebar_layout {
            field.found = tablet::found(self, &field.typed);
        }
        self.field = Some(field);
    }

    fn field_command(&mut self, call: &Value, now: Instant) -> Out {
        match text(call, "do") {
            "field" => {
                self.open_field(call["new"].as_bool().unwrap_or(false));
                Out::of(Change::Screen)
            }
            "type" => {
                self.type_text(text(call, "text"));
                Out::of(Change::Screen)
            }
            "editUrl" => {
                let url = self.shell.active_url();
                if let Some(field) = &mut self.field {
                    let end = url.encode_utf16().count();
                    (field.typed, field.text, field.select, field.completed) = (url.clone(), url, (end, end), None);
                }
                Out::of(Change::Screen)
            }
            "go" => {
                let Some(field) = &self.field else { return Out::default() };
                let typed = call["text"].as_str().unwrap_or(&field.text).to_owned();
                let completed = field.completed.as_ref().filter(|(full, _)| *full == typed).map(|(_, url)| url.clone());
                let new = field.new;
                if palette::listing(&typed) && self.shell.sidebar_layout {
                    return self.pick("s0", call, now);
                }
                self.open_text(&completed.unwrap_or(typed), new)
            }
            "pick" => self.pick(text(call, "id"), call, now),
            _ => {
                self.field = None;
                Out::of(Change::Screen)
            }
        }
    }

    /// Opens a row of the field's list by the id its part gave it; `call` has the size of the page, which a clip of it takes.
    pub(crate) fn pick(&mut self, id: &str, call: &Value, now: Instant) -> Out {
        let Some(field) = &self.field else { return Out::default() };
        let at = |prefix: &str| id.strip_prefix(prefix).and_then(|n| n.parse::<usize>().ok());
        if let Some(answer) = at("a").and_then(|ix| palette::answers(&field.text).into_iter().nth(ix)) {
            self.field = None;
            self.shell.toast_as(Tone::Success, "Copied".into());
            return self.copied(Some(answer.copy));
        }
        let new = field.new;
        match self.row(id) {
            Some(Row::Item(Entry { item: Item::Tab(id), .. })) => {
                self.field = None;
                let key = TabKey { private: self.shell.model.private(), id };
                self.done(|s| s.activate(key)).ask(show("page"))
            }
            Some(Row::Item(Entry { item: Item::Bookmark(url) | Item::History(url), .. })) => self.open_text(&url, new),
            Some(Row::Item(Entry { item: Item::Command(command), .. })) => {
                self.field = None;
                let out = self.run_command(command, call, now);
                if self.shell.sidebar_layout {
                    self.name_keys(command);
                }
                out
            }
            Some(Row::Extension(_, row)) => {
                self.field = None;
                self.run_extension(row, now)
            }
            None => Out::default(),
        }
    }

    /// Answers the card on screen; a command for another card, or a guarded one too soon, does nothing.
    fn question(&mut self, call: &Value, now: Instant) -> Out {
        let Some((id, since)) = &self.asked else {
            return if text(call, "do") == "trusted" { self.trusted(on(call)) } else { Out::default() };
        };
        let named = text(call, "do") == "trusted" || text(call, "id") == id;
        let early = !browser_core::prompts::stable(*since, now);
        if !named {
            return Out::default();
        }
        let (accept, remember) = (call["accept"].as_bool().unwrap_or(false), call["remember"].as_bool().unwrap_or(false));
        match text(call, "do") {
            "answer" => {
                let guarded = self.shell.active_prompt().is_some_and(|p| state::guarded(p));
                if guarded && early && (accept || remember) {
                    return Out::default();
                }
                let said = |name: &str| call[name].as_str().map(str::to_owned);
                self.act(|s| s.answer(Answer { accept, remember, text: said("text"), user: said("user"), password: said("password") }))
            }
            "extension" if early && (accept || remember) => Out::default(),
            "extension" => self.act(|s| s.answer_ask(accept, remember, now)),
            "external" | "servers" if early && accept => Out::default(),
            "external" => self.act(|s| s.confirm_external(accept)),
            "proposal" => self.done(|s| s.answer_proposal(accept)),
            "spaces" => {
                let shared = std::mem::take(&mut self.shared);
                let target = space_share::target(&self.shell.model, &self.shell.core.disk).filter(|_| accept);
                let Some((profile, _)) = target else { return Out::of(Change::Screen) };
                self.done(|s| s.import_spaces(profile, &shared, call["update"].as_bool().unwrap_or(false)))
            }
            "servers" => {
                let Some(ask) = self.shell.servers_ask().map(|a| (a.profile, a.request)) else { return Out::default() };
                self.act(|s| s.answer_servers(ask.0, ask.1, accept, now))
            }
            "cert" => {
                let step = match text(call, "step") {
                    "details" => Step::Details,
                    "confirm" => Step::Confirm,
                    _ => Step::Summary,
                };
                self.done(|s| s.set_cert_step(step))
            }
            "trust" | "visit" if early => Out::default(),
            "trust" => {
                let Some((key, page)) = self.shell.begin_cert_trust() else { return Out::default() };
                let reason = page.error.owner_reason();
                self.trusting = Some((key, page));
                Out::of(Change::Screen).ask(json!({ "do": "confirmOwner", "reason": reason }))
            }
            "trusted" => self.trusted(on(call)),
            "leave" => self.act(|s| {
                let key = s.model.active;
                let left = s.leave_cert_page();
                // Android's view may be a new one, which then brings the page before.
                if left.is_empty() && s.model.active == key { s.active_command("pageBefore", Value::Null) } else { left }
            }),
            "https" => self.act(Shell::try_https),
            _ => self.done(Shell::visit_anyway),
        }
    }

    fn trusted(&mut self, confirmed: bool) -> Out {
        let Some((key, page)) = self.trusting.take() else { return Out::default() };
        self.done(|s| s.end_cert_trust(key, &page, confirmed))
    }

    fn notice(&mut self, call: &Value, now: Instant) -> Out {
        let early = self.noticed.as_ref().is_none_or(|(_, _, since)| !browser_core::prompts::stable(*since, now));
        match text(call, "act") {
            "open" if early => Out::default(),
            "undo" => self.done(|s| {
                if s.can_undo() {
                    s.undo_close();
                } else if s.can_undo_sort() {
                    s.undo_sort();
                } else {
                    s.restore_downloads();
                }
            }),
            "open" if self.shell.can_open_anyway() => self.done(|s| {
                s.open_anyway();
            }),
            "open" if self.shell.can_open_sign_in() => self.done(Shell::open_sign_in),
            "open" => self.act(Shell::open_notification),
            "translate" => self.act(Shell::take_translation_action),
            // A timer for a notice another has replaced leaves the new one alone.
            _ if call["text"].as_str().is_some_and(|text| self.shell.notice.as_deref() != Some(text)) => Out::default(),
            _ => self.done(Shell::dismiss_notice),
        }
    }

    fn pull_space(&mut self, call: &Value) -> Out {
        let before = self.pull.take();
        if let Some(ix) = call["ix"].as_u64().map(|ix| ix as usize).filter(|_| self.moves()) {
            let from = self.shell.model.space_ix;
            let same = before.filter(|pull| (pull.from, pull.ix) == (from, ix)).map(|pull| pull.to);
            let to = same.or_else(|| self.shell.blends_into(ix, self.look.scheme));
            self.pull = to.map(|to| Pull { from, ix, to, share: call["share"].as_f64().unwrap_or_default() as f32 });
        }
        Out::of(Change::Colors)
    }

    /// One light tap as what is in the hand snaps into `now`.
    pub(crate) fn snapped(&mut self, now: Option<Snap>) -> Out {
        let taps = Snap::taps(std::mem::replace(&mut self.snap, now), now);
        if taps { Out::default().ask(haptic(Haptic::Press)) } else { Out::default() }
    }

    /// Ends the check mark of a saved download in time.
    fn follow_ring(&mut self) -> Option<Value> {
        let saved = self.shell.saved.map(|(_, at)| at);
        (std::mem::replace(&mut self.ringed, saved) != saved && saved.is_some())
            .then(|| json!({ "do": "later", "ms": SAVED_FOR.as_millis() as u64, "call": { "do": "wake" } }))
    }

    /// Where the call `drop` puts its tab.
    fn drop_at(&self, call: &Value) -> Option<DropAt> {
        let kind = match text(call, "kind") {
            "tile" => TabKind::Tile,
            "pinned" => TabKind::Pinned,
            _ => TabKind::Ephemeral,
        };
        let at = match call["target"].as_str() {
            Some(target) => DropAt::before(&self.shell.model, key_of(target)?)?,
            None => DropAt::zone(kind, call["folder"].as_i64(), call["group"].as_i64()),
        };
        Some(DropAt { below: call["below"] == true, ..at })
    }

    fn tab_command(&mut self, call: &Value) -> Out {
        let key = self.named(call);
        match (text(call, "do"), key) {
            ("activate", Some(key)) => {
                self.field = None;
                self.done(|s| s.activate(key)).ask(show("page"))
            }
            ("close", Some(key)) => self.done(|s| s.close_tab(key)).ask(haptic(Haptic::TabClosed)),
            ("rename", Some(key)) => self.done(|s| s.rename_tab(key, text(call, "text"))),
            ("drop", Some(key)) => {
                self.snap = None;
                let Some(at) = self.drop_at(call) else { return Out::default() };
                self.done(|s| {
                    drop_tab(&mut s.model, &s.core, key, at);
                })
                .ask(haptic(Haptic::Snap))
            }
            ("group", _) => {
                let id = call["id"].as_i64().unwrap_or_default();
                self.done(|s| {
                    if call["folder"] == true && call["collapsed"].as_bool() == Some(s.model.expanded.contains(&id)) {
                        s.model.toggle_folder(id);
                    }
                    s.edit_group(call["folder"] == true, id, call["name"].as_str(), call["collapsed"].as_bool());
                    if let Some(icon) = call["icon"].as_str() {
                        s.set_icon(call["folder"] == true, id, icon);
                    }
                })
            }
            ("still", Some(key)) => {
                let side = |name: &str| call[name].as_f64().unwrap_or_default();
                let mut effects = self.shell.ask_still(key, (side("width"), side("height")));
                let uncovered = self.uncovered(key);
                for effect in &mut effects {
                    if let Effect::Command(_, _, args) = effect {
                        args["uncovered"] = json!(uncovered);
                    }
                }
                Out::screen(effects)
            }
            ("tabMenu", Some(key)) => {
                let items = self.tab_items(key);
                Out { result: state::menu(&items), ..Out::default() }
            }
            ("tabActs", Some(key)) => Out { result: json!(state::tab_acts(&self.shell, key)), ..Out::default() },
            ("tabCommand", Some(key)) => {
                let items = self.tab_items(key);
                let Some(command) = state::menu_command(&items, text(call, "id")) else { return Out::default() };
                self.run_tab_command(key, command)
            }
            ("reopen", _) => self.done(|s| {
                s.reopen_closed();
            }),
            ("burner", _) => self.done(Shell::open_burner).ask(show("page")),
            ("private", _) if on(call) => self.done(Shell::enter_private).ask(show("page")),
            ("private", _) => self.close_private(call["confirmed"] == true),
            ("closeGroup", _) => {
                let id = call["id"].as_i64().unwrap_or_default();
                self.done(|s| s.close_group(id)).ask(haptic(Haptic::TabClosed))
            }
            _ => Out::default(),
        }
    }

    /// Closes the private space, once the user agreed where that stops a download.
    pub(crate) fn close_private(&mut self, confirmed: bool) -> Out {
        if confirmed || !self.shell.transfers.iter().any(|t| t.private) {
            return self.done(Shell::close_private).ask(show("page"));
        }
        let question =
            crate::confirm::ask("Close the private space?".into(), "A download is still running. Closing the private space stops it.", "Stop and Close");
        Out::of(Change::Screen).ask(show("page")).ask(json!({ "do": "ask", "question": question, "call": { "do": "private", "on": false } }))
    }

    fn tab_items(&self, key: TabKey) -> Vec<tab_menu::Item> {
        self.shell.tab_menu(key, self.shell.wide).map(|t| tab_menu::items(&t, |_| true)).unwrap_or_default()
    }

    fn run_tab_command(&mut self, key: TabKey, command: TabCommand) -> Out {
        match command {
            TabCommand::Reload => self.act(|s| s.reload_active("reload")),
            TabCommand::CopyLink | TabCommand::CopyCleanLink => {
                let link = self.shell.copy_link_of(key, command == TabCommand::CopyCleanLink);
                self.copied(link)
            }
            TabCommand::Rename => Out { result: json!("rename"), ..Out::default() },
            TabCommand::Bookmark => panels::bookmark(self, Some(key)),
            TabCommand::Open => self.done(|s| s.activate(key)).ask(show("page")),
            _ => {
                let out = self.act(|s| s.run_tab_command(key, command).1);
                if matches!(command, TabCommand::Duplicate | TabCommand::Split) { out.ask(show("page")) } else { out }
            }
        }
    }

    fn set(&mut self, call: &Value) -> Out {
        let (key, on) = (text(call, "key"), on(call));
        if text(call, "do") == "set" {
            if FILTER_SWITCHES.iter().any(|(k, ..)| *k == key) {
                if self.shell.filter_switch(key) == on {
                    return Out::default();
                }
                if browser_core::site::SET_SWITCHES.iter().any(|(_, set, _)| *set == key) {
                    if let Some(change) = self.shell.toggle_set_switch(key) {
                        self.shell.sets_switched(change);
                    }
                } else if self.shell.set_filter_switch(key, on) {
                    self.shell.filters_switched();
                }
                return Out::of(Change::Data).ask(haptic(Haptic::Toggle));
            }
            if key == shield::update::SETTING {
                self.shell.set_filter_updates(on);
                return Out::of(Change::Data);
            }
            let Some(switch) = state::SWITCHES.iter().find(|(s, _)| s.key == key).map(|(s, _)| *s) else { return Out::default() };
            return self.done(|s| s.set_switch(switch, on)).ask(haptic(Haptic::Toggle));
        }
        let ix = call["ix"].as_u64().unwrap_or(u64::MAX) as usize;
        let disk = &self.shell.core.disk;
        let saved = match key {
            "level" => {
                if let Some(level) = ShieldLevel::parse(text(call, "level")) {
                    self.shell.set_default_level(level);
                }
                Ok(())
            }
            "engine" if ix < browser_core::command::ENGINES.len() => {
                self.shell.set_search_engine(ix);
                Ok(())
            }
            "theme" => library::offers(disk).get(ix).map_or(Ok(()), |offer| library::take(disk, offer)),
            "accent" if browser_core::prefs::set_accent_choice(disk, ix) => Ok(()),
            "accent" => Err("The accent could not be saved.".into()),
            "glass" => library::set_glass_on(disk, on),
            _ => Ok(()),
        };
        if let Err(why) = saved {
            self.shell.toast_as(Tone::Warning, why);
        }
        self.shell.apply_theme();
        Out::of(Change::Data).ask(haptic(Haptic::Toggle))
    }

    fn translated(&mut self, call: &Value) -> Out {
        let Some(key) = key_of(text(call, "tab")) else { return Out::default() };
        let answer = text(call, "answer");
        let result = if answer.is_empty() { Err(engine::translation::TranslateError::Failed) } else { engine::translation::parse(answer) };
        let (page, start) = (text(call, "page").to_owned(), call["start"].as_u64().unwrap_or_default() as usize);
        Out::screen(self.shell.translated(key, &page, start, result))
    }

    /// What a view of the page contract reports.
    fn event(&mut self, view: &str, name: &str, data: &Value, now: Instant) -> Out {
        if name == "heldMenu" {
            self.held = Held::new(view, data).filter(|_| view == "peek" || key_of(view).is_some());
            return if self.held.is_some() { Out::of(Change::Screen).ask(haptic(Haptic::LongPress)) } else { Out::default() };
        }
        if name == "committed" {
            self.held.take_if(|held| held.view == view);
        }
        match view {
            "mini" => return self.held(name, view, |s| s.mini_event(name, data)),
            "peek" => return self.held(name, view, |s| s.peek_event(name, data)),
            "auth" => {
                if let ("prompt", Some(id)) = (name, data["id"].as_u64()) {
                    return Out::default().ask(json!({ "do": "command", "view": view, "name": "answer", "args": { "id": id, "accept": false } }));
                }
                return self.act(|s| s.auth_event(name, data, now));
            }
            _ => {}
        }
        if view.starts_with(state::EXTENSION) {
            return self.extension_event(view, name, data, now);
        }
        if view.starts_with(assistant::VIEW) {
            return self.held(name, view, |s| s.browse_event(view, name, data));
        }
        if view.starts_with(easels::VIEW) {
            return self.held(name, view, |s| s.live_event(view, name, data));
        }
        let Some(key) = key_of(view) else { return Out::default() };
        if name == "insertSnippet" {
            return if self.shell.model.active == Some(key) { self.pick_snippet() } else { Out::default() };
        }
        if matches!(name, "pressed" | "scrolled") {
            self.shell.note_input(now);
            if self.shell.model.active == Some(key) {
                return if name == "scrolled" { self.scrolled(data) } else { Out::default() };
            }
            if name == "scrolled" {
                return Out::default();
            }
        }
        match name {
            "tone" => {
                let rgb =
                    data["rgb"].as_array().map(|rgb| rgb.iter().filter_map(Value::as_f64).fold(0, |all, v| all << 8 | (v.clamp(0., 1.) * 255.).round() as u32));
                match rgb {
                    Some(rgb) => self.tones.insert(key, rgb << 8 | 0xff),
                    None => self.tones.remove(&key),
                };
                Out::of(Change::Screen)
            }
            browser_core::page_history::LIST => page_tools::listed(self, key, data),
            browser_core::extensions::STORE_EVENT => settings_pages::store_link(self, key, text(data, "id"), now),
            browser_core::gesture::PINCH_EVENT => assistant::pinched(self, key, data),
            "pong" => Out { effects: self.shell.event(key, name, data, browser_core::now()), ..Out::default() },
            "jsonText" => {
                let data = data.clone();
                self.shell.off_thread(move || {
                    let tree = data["text"].as_str().filter(|text| !text.is_empty()).and_then(|text| Tree::parse(text).ok());
                    move |s: &mut Shell<D>| {
                        if let Some(tree) = tree.filter(|_| s.json_answer(key, &data)) {
                            s.show_json(key, &data, tree);
                        }
                    }
                });
                Out::default()
            }
            "iconData" => {
                let data = data.clone();
                self.shell.off_thread(move || {
                    let png = engine::favicon::normalize(data["text"].as_str().unwrap_or_default());
                    move |s: &mut Shell<D>| s.icon_event(key, "iconData", &data, png)
                });
                Out::default()
            }
            "snapshotRect" if self.shell.clip_shown(key, data) => Out::screen(Vec::new()),
            "snapshotRect" if self.shell.stills.awaits(key, data["seq"].as_u64()) => {
                let (seq, png) = (data["seq"].as_u64(), data["png"].as_str().map(str::to_owned));
                let bound = browser_core::gesture::still_bound(self.size.0, self.size.1);
                self.shell.off_thread(move || {
                    let small = png.and_then(|png| engine::still::fit(&png, bound));
                    move |s: &mut Shell<D>| {
                        s.stills.answer(key, seq, small.as_deref());
                    }
                });
                Out::default()
            }
            _ => {
                let stored = matches!(name, "picked" | "popup" | "screenshot" | "pdf");
                let effects = self.shell.step(|s| s.event(key, name, data, browser_core::now()));
                let out = if stored { Out::data(effects) } else { Out::screen(effects) };
                if name == "pullReload" { out.ask(haptic(Haptic::Refresh)) } else { out }
            }
        }
    }

    /// Opens Insert Snippet for the page in front, or says why not.
    pub(crate) fn pick_snippet(&mut self) -> Out {
        let out = Out::of(Change::Screen);
        if self.shell.snippet_target().is_some() { out.ask(show("insertSnippet")) } else { out }
    }

    fn held(&mut self, name: &str, view: &str, act: impl FnOnce(&mut Shell<D>) -> Vec<(&'static str, Value)>) -> Out {
        let commands = act(&mut self.shell);
        let moves = matches!(name, "popup" | "blocked" | "certificate_error" | "crashed") || view == "mini" && name == crate::mini_window::EVENT;
        let mut out = Out::of(if moves { Change::Data } else { Change::Screen });
        out.asks = commands.into_iter().map(|(name, args)| json!({ "do": "command", "view": view, "name": name, "args": args })).collect();
        out
    }

    fn extension_event(&mut self, view: &str, name: &str, data: &Value, now: Instant) -> Out {
        let page = self.shell.page_views().into_iter().chain(self.shell.popup()).find(|p| state::page_name(&p.install_id, p.kind) == view);
        let Some((profile, install, kind)) = page.map(|p| (p.profile, p.install_id, p.kind)) else { return Out::default() };
        match name {
            crate::extensions::MESSAGE => self.act(|s| s.page_message(profile, &install, kind, data, now)),
            crate::extensions::PAGE_FAILED => self.act(|s| s.extension_page_failed(profile, &install, kind, now)),
            crate::extensions::POPUP_SIZE if kind == PageKind::Popup => {
                let size = data["text"].as_str().and_then(engine::page_scripts::popup_size);
                Out { result: json!(size), ..Out::default() }
            }
            _ => Out::default(),
        }
    }

    /// The PNG behind an image name the state gave.
    pub fn image(&self, name: &str) -> Option<Vec<u8>> {
        let (kind, what) = name.split('#').next()?.split_once(':')?;
        let uri = match kind {
            "icon" => self.shell.site_icon(&format!("https://{what}/"))?,
            "still" => self.shell.stills.get(key_of(what)?)?.to_string(),
            "clip" => return self.shell.clip_image(what),
            _ => return None,
        };
        engine::favicon::png_of(&uri)
    }

    /// The start page backdrop's shapes at `t` seconds, `frame::pack`ed; `still` for the one frame
    /// of reduced motion. While the first launch's glide plays, its shapes.
    pub fn frame(&mut self, size: (f32, f32), t: f32, input: &Input, still: bool) -> Vec<f32> {
        let light = self.look.scheme == browser_core::theme::Scheme::Light;
        if let Some(prims) = self.setup.as_ref().and_then(|setup| setup_scenes::intro_frame(setup, light, size, t)) {
            return crate::frame::pack(&prims);
        }
        if self.stage.as_ref().is_none_or(|s| *s.scene() != self.look.scene) {
            self.stage = Some(Stage::new(self.look.scene.clone()));
        }
        let Some(stage) = &mut self.stage else { return Vec::new() };
        let prims = if still { stage.still(size, Rect::default()) } else { stage.frame(size, Rect::default(), t, input) };
        crate::frame::pack(&prims)
    }

    /// The gate of an extension's frame, on the engine's behalf (`Shell::gate`).
    pub fn gate(&mut self, tab: &str, store: &str, world: &engine::tarn_ext::World, nav: &engine::tarn_ext::FrameNav<'_>, now: Instant) -> Vec<usize> {
        let asked = self.shell.ext.asks.len();
        let run = self.shell.gate(tab, store, world, nav, now);
        if self.shell.ext.asks.len() != asked {
            (self.wake)();
        }
        run
    }
}
