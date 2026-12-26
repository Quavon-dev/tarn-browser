// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

mod appearance;
mod assistant;
mod bars;
mod bookmarks;
mod calendar;
mod capture;
mod cert;
mod controls;
mod devtools;
mod extensions;
mod filters;
mod gesture;
mod hidden;
mod link_peek;
mod mac;
mod media;
mod menu;
mod onboarding;
mod page_history;
mod panels;
mod phone;
mod prompt;
mod quick_links;
mod share;
mod sheets;
mod space_share;
mod split;
mod sync;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use browser_core::settings::Pressure;
use browser_core::tabs::TabKey;
use nsh_core::element::StyleRefinement;
use nsh_core::prelude::*;
use nsh_core::{LayoutAnimation, LayoutCurve, LayoutTransition, TouchEvent, TouchPhase};
use serde_json::{Value, json};
use tarn_nsh_shared::controls::Density;
use tarn_nsh_shared::motion::{Grows, Shares, Smooth};

use crate::data::{Data, Platform};
use crate::shell::{Effect, Shell, ViewProps};
use crate::theme::{Paint, Secure, TOUCH_TARGET, Theme, WIDE_LAYOUT, themed};
pub use controls::{
    accent_pill, address_caption, caption, command_glyph, command_row, detail_row, framed, glass_icon_button, glyph_icon, glyph_row, heading, icon_button,
    icons, label, pill, row, section, segmented, small, surface, switch_row, text_field,
};
use tarn_nsh_shared::controls::START_MARK;

pub type AppShell = Shell<Data>;
/// Where the panes on screen stood before an action, and where it puts them.
type PaneMove = (Shares<TabKey>, Shares<TabKey>);

const DEVICE_POLL: Duration = Duration::from_secs(5);
const SEARCH_ROW: f32 = 48.;
const SEARCH_WIDTH: f32 = 520.;
const SEARCH_SIDE: f32 = browser_core::effects::MAX_SIDE + 8.;
const PANE_HEADER: f32 = 40.;
const PANE_GAP: f32 = 2.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Browse,
    Tabs,
    Menu,
    Shield,
    Settings,
    History,
    Downloads,
    Spaces,
    Find,
    Reader,
    Source,
    FindTabs,
    Qr,
    Share,
    ReadingList,
    Bookmarks(Option<store::Id>),
    Move(TabKey),
    SpaceNew,
    SpaceEdit(usize),
    ProfileEdit(store::Id),
    QuickLink(Option<usize>),
    Licences,
    Licence(usize),
    Extensions,
    ExtensionPopup,
    Snippets,
    Assistant,
    Setup,
    PageHistory,
    Notes,
    SnippetList,
    Easels,
    Shortcuts,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MenuPage {
    Main,
    Capture,
    More,
}

thread_local! {
    static SHELL: RefCell<Option<AppShell>> = const { RefCell::new(None) };
    static VIEWS: RefCell<HashMap<TabKey, ElementRef>> = RefCell::new(HashMap::new());
}

#[derive(Clone, Copy)]
pub struct Ui {
    rev: Signal<u64>,
    /// Moves on every action that may change the profile's stored data, not on the pages' events.
    changes: Signal<u64>,
    /// The page area's frame in the window.
    pub area: Signal<Bounds<Points>>,
    /// The height of the bar under the page area, which the page runs beneath on glass.
    pub bar: Signal<f32>,
    /// A pane header being dragged, and the pane it would swap with.
    pub dragging: Signal<Option<(TabKey, Option<TabKey>)>>,
    /// Over the page outside a split, whether a tab swiped out of the sidebar would join it on the left.
    pub page_drop: Signal<Option<bool>>,
    /// The suggestion row the keyboard's arrows highlight.
    pub picked: Signal<Option<usize>>,
    pub screen: Signal<Screen>,
    pub address: Signal<String>,
    pub editing: Signal<bool>,
    pub suggest: Signal<Vec<store::HistoryEntry>>,
    /// The tabs changes added to the space on screen, which come in moving once.
    pub arrived: tarn_nsh_shared::motion::Arrivals<store::Id>,
    /// Closed tabs' rows sweeping off where they stood in the Mac layout's sidebar and strip.
    leaving: tarn_nsh_shared::motion::Ghosts<mac::Ghost<browser_core::sidebar::Row>>,
    strip_leaving: tarn_nsh_shared::motion::Ghosts<mac::Ghost<(TabKey, bool)>>,
    /// The Mac layout's tab rows as last drawn, which a close leaves as ghosts.
    on_screen: Stored<mac::OnScreen>,
    /// A pointer is over the sidebar's tab list or the strip, where rows close up at once instead.
    over_tabs: Stored<bool>,
    /// The Mac layout's tab row the pointer rests on, and the hover card it shows at that height.
    rest: Stored<browser_core::hover::Rest>,
    hover_card: Signal<Option<(TabKey, f32)>>,
    panes: tarn_nsh_shared::motion::PaneMotion<TabKey>,
    slide: tarn_nsh_shared::motion::Slide,
    /// The command bar's actions page: the row it is for, its name and the row picked before it.
    pub actions: Signal<Option<(browser_core::palette::Item, String, Option<usize>)>>,
    pub field: ElementRef,
    /// The address field was opened by New Tab: what the user opens from it gets a new tab.
    pub new_tab: Signal<bool>,
    /// Submits of an address Tarn does not open since the field was last edited; each shakes it.
    pub rejected: Signal<u32>,
    pub mac: Signal<bool>,
    pub gesture: Signal<bool>,
    pub collapsed: Signal<bool>,
    pub stills: Signal<u64>,
    pub swiping: Signal<Option<gesture::Swiping>>,
    pub calendar: tarn_nsh_shared::calendar::Calendar,
    pub page_slide: gesture::PageSlide,
    /// The back and forward lists a long press asked the active tab for, shown once, and how many
    /// sides are still to answer.
    page_history: Signal<Option<(TabKey, browser_core::page_history::List)>>,
    asked_history: Signal<usize>,
    /// The Gestures layout's tip shown by the bar.
    pub hint: Signal<Option<browser_core::hints::Gesture>>,
    pub listing: Signal<bool>,
    /// The card in the Tabs sheet whose name is being edited.
    pub renaming: Signal<Option<TabKey>>,
    pub page_overlay: Signal<Option<tarn_nsh_shared::page_overlay::Overlay>>,
    pub popovers: mac::popovers::Anchors,
    pub pointer: tarn_nsh_shared::request::Pointer,
    pub confirmations: tarn_nsh_shared::confirm::Confirmations,
    pub switcher: Signal<Option<browser_core::switcher::Switcher>>,
    pub chat: tarn_nsh_shared::assistant::Chat,
    pub browse: Signal<Option<hidden::Run>>,
    pub live_view: Signal<Option<hidden::Run>>,
    pub live: tarn_nsh_shared::easels::LiveClips,
    /// The Settings pane open now; its tab is the one Settings shows.
    pub settings_pane: Signal<tarn_nsh_shared::panes::Pane>,
    pub settings_folds: Signal<Vec<tarn_nsh_shared::panes::Fold>>,
    pub opener: Signal<Screen>,
    pub menu_page: Signal<MenuPage>,
    /// The full sheet of the menu, the site card or Settings, opened from the phone's short one.
    pub full: Signal<bool>,
    /// Whether the phone's menu shows its themes.
    pub theming: Signal<bool>,
    /// The colour of each page's own background, as WebKit reports it.
    pub tones: Signal<HashMap<TabKey, [f32; 3]>>,
    /// Whether the system is dark, which pages follow while the chrome follows the page.
    pub system_dark: Signal<bool>,
    pub touches: tarn_nsh_shared::backdrop::Touches,
    pub settings_query: Signal<String>,
    pub setup: Signal<Option<onboarding::State>>,
    /// Moves when sync's state changes: a round ended, or sync was turned on or off.
    pub synced: Signal<u64>,
    pub root: Owner,
}

impl Ui {
    pub fn read<T>(self, f: impl FnOnce(&AppShell) -> T) -> T {
        self.rev.get();
        SHELL.with(|s| f(s.borrow().as_ref().expect("the shell opens with the app")))
    }

    /// The scheme pages are told: the system's while the chrome follows the page in front.
    pub fn pages_dark(self) -> bool {
        let follows = phone::on(self) && self.read_data(|s| s.themes.appearance) == nsh_core::platform::Appearance::System;
        if follows { self.system_dark.get() } else { self.read_data(|s| s.themes.dark) }
    }

    /// Reads what only the actions change, such as the profile's stored data, and not the pages' events.
    pub fn read_data<T>(self, f: impl FnOnce(&AppShell) -> T) -> T {
        self.changes.get();
        SHELL.with(|s| f(s.borrow().as_ref().expect("the shell opens with the app")))
    }

    pub fn act(self, f: impl FnOnce(&mut AppShell) -> Vec<Effect>) {
        self.run(f, true);
    }

    /// An action that changes what is on screen but none of the profile's stored data.
    pub fn act_on_screen(self, f: impl FnOnce(&mut AppShell) -> Vec<Effect>) {
        self.run(f, false);
    }

    fn event(self, key: TabKey, e: &NativeEvent) {
        if matches!(&*e.name, "pressed" | "scrolled") {
            self.run_quietly(|s| {
                s.note_input(nsh_core::time::now());
                Vec::new()
            });
        }
        if &*e.name == "pressed" && self.read(|s| s.model.active == Some(key)) {
            return;
        }
        if &*e.name == "scrolled" {
            if let Some(y) = e.data["y"].as_f64() {
                gesture::scrolled(self, key, y as f32, e.data["end"].as_bool().unwrap_or(false));
                gesture::scrolling(self, key);
            }
            return;
        }
        if &*e.name == "tone" {
            let rgb = serde_json::from_value::<[f32; 3]>(e.data["rgb"].clone()).ok();
            if self.tones.with_untracked(|t| t.get(&key) != rgb.as_ref()) {
                self.tones.update(|t| {
                    t.remove(&key);
                    t.extend(rgb.map(|rgb| (key, rgb)));
                });
            }
            return;
        }
        pulled(&e.name);
        if &*e.name == browser_core::extensions::STORE_EVENT {
            extensions::store_link(self, key, e.data["id"].as_str().unwrap_or_default());
        }
        if &*e.name == browser_core::gesture::PINCH_EVENT {
            if self.read(|s| s.pinch_summarises(key, &e.data)) {
                assistant::summarise(self);
            }
            return;
        }
        if &*e.name == "insertSnippet" {
            if self.read(|s| s.model.active == Some(key)) {
                sheets::open_insert_snippet(self);
            }
            return;
        }
        if &*e.name == "pong" {
            return self.run_quietly(|s| s.event(key, &e.name, &e.data, browser_core::now()));
        }
        if &*e.name == browser_core::page_history::LIST {
            return page_history::answered(self, key, &e.data);
        }
        if &*e.name == "snapshotRect" {
            if self.read(|s| s.clip.as_ref().is_some_and(|c| c.answers(key, e.data["seq"].as_u64()))) {
                return self.act(|s| {
                    s.clip_shown(key, &e.data);
                    Vec::new()
                });
            }
            if gesture::answered(self, key, &e.data) {
                return;
            }
            return capture::shown(self, key, &e.data);
        }
        if &*e.name == "jsonText" {
            return devtools::json_text(self, key, e.data.clone());
        }
        if &*e.name == "iconData" {
            let (name, data) = (e.name.to_string(), e.data.clone());
            let encoded = data.get("text").and_then(|t| t.as_str()).unwrap_or_default().to_owned();
            spawn(async move {
                let png = blocking(move || engine::favicon::normalize(&encoded)).await.ok().flatten();
                self.run(
                    |s| {
                        s.icon_event(key, &name, &data, png);
                        Vec::new()
                    },
                    false,
                );
            });
            return;
        }
        // A picked element or a screenshot is stored, and a pop-up may open in another profile's space.
        self.run(|s| s.event(key, &e.name, &e.data, browser_core::now()), matches!(&*e.name, "picked" | "popup" | "screenshot" | "pdf"));
        if &*e.name == "finished" {
            gesture::loaded(self, key);
        }
    }

    fn run(self, f: impl FnOnce(&mut AppShell) -> Vec<Effect>, changed: bool) {
        let known = SHELL.with(|s| s.borrow().as_ref().map(tab_ids));
        let (effects, panes) = apply(f);
        let now = SHELL.with(|s| s.borrow().as_ref().map(tab_ids));
        if let (Some(known), Some(now)) = (known, now) {
            self.arrived.note((known.0, &known.1), (now.0, &now.1));
            let gone = (known.0 == now.0).then(|| tarn_nsh_shared::motion::arrived((now.0, &now.1), (known.0, &known.1)));
            mac::note_leaving(self, gone, known.0.is_some_and(|(private, _)| private));
        }
        if let Some((from, to)) = panes {
            self.panes.start(from, to);
        }
        let pages = SHELL.with(|s| s.borrow_mut().as_mut().map(|s| std::mem::take(&mut s.assistant_pages)).unwrap_or_default());
        self.chat.sync(assistant::Host(self));
        if !pages.is_empty() {
            assistant::attach(self, pages);
        }
        if let Some((origin, pill)) = SHELL.with(|s| s.borrow_mut().as_mut().and_then(|s| s.peek_summary.take())) {
            assistant::summarise_peek(self, origin, pill);
        }
        self.rev.update(|r| *r += 1);
        if changed {
            self.changes.update(|r| *r += 1);
        }
        dispatch(self, effects);
        if SHELL.with(|s| s.borrow_mut().as_mut().is_some_and(|s| std::mem::take(&mut s.ext.show_popup))) {
            self.show(Screen::ExtensionPopup);
        }
    }

    /// Redraws only when the hung-page card appears or goes, so a ping or its answer never rebuilds an open form.
    fn run_quietly(self, f: impl FnOnce(&mut AppShell) -> Vec<Effect>) {
        thread_local!(static DRAWN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });
        let (effects, _) = apply(f);
        let hung = SHELL.with(|s| s.borrow().as_ref().is_some_and(AppShell::hung));
        dispatch(self, effects);
        if DRAWN.with(|d| d.replace(hung)) != hung {
            self.act_on_screen(|_| Vec::new());
        }
    }

    pub fn show(self, screen: Screen) {
        // Another screen cancels a pending recent-tab switch, so its delayed commit cannot close it.
        if self.switcher.with_untracked(Option::is_some) {
            self.switcher.set(None);
        }
        if screen == Screen::Tabs {
            gesture::remember(self);
        }
        if self.editing.get_untracked() {
            dismiss_keyboard();
        }
        self.editing.set(false);
        self.new_tab.set(false);
        if screen != self.screen.get_untracked() {
            self.full.set(false);
            self.theming.set(false);
        }
        if screen != Screen::Tabs && self.renaming.with_untracked(Option::is_some) {
            self.renaming.set(None);
        }
        let current = self.screen.get_untracked();
        if matches!(screen, Screen::Extensions | Screen::Qr) && current != screen {
            self.opener.set(current);
        }
        if screen != Screen::Menu && panels::parent(self, screen) != Some(Screen::Menu) {
            self.menu_page.set(MenuPage::Main);
        }
        let in_settings = std::iter::successors(Some(screen), |&s| panels::parent(self, s)).any(|s| s == Screen::Settings);
        if !in_settings {
            panels::leave_settings(self);
        }
        let within = |up: Screen, down: Screen| up == Screen::Tabs && panels::parent(self, down) == Some(Screen::Tabs);
        if !within(current, screen) && !within(screen, current) {
            self.listing.set(false);
        }
        if screen == Screen::Find {
            self.act(|s| {
                s.found = None;
                Vec::new()
            });
        }
        if screen == Screen::Downloads {
            self.act(|s| {
                browser_core::prompts::restart(&mut s.transfers_moved, std::time::Instant::now());
                Vec::new()
            });
        }
        if screen == Screen::Browse && screen != self.screen.get_untracked() && !untracked(tarn_nsh_shared::motion::reduced) {
            let fade = LayoutTransition::new(LayoutCurve::EaseOut, tarn_nsh_shared::motion::FADE.as_secs_f32() * 1000.);
            animate_layout(LayoutAnimation { create: Some(fade), ..LayoutAnimation::default() });
        }
        self.screen.set(screen);
    }

    pub fn toggle(self, screen: Screen) {
        self.show(if self.screen.get_untracked() == screen { Screen::Browse } else { screen });
    }

    pub fn copy_link(self, key: Option<TabKey>, clean: bool) {
        let mut link = None;
        self.act(|s| {
            link = match key {
                Some(key) => s.copy_link_of(key, clean),
                None => s.copy_link(clean),
            };
            Vec::new()
        });
        if let Some(link) = link {
            set_clipboard(link);
            tarn_nsh_shared::haptics::play(browser_core::haptics::Event::Copied);
        }
    }

    /// Runs a command of the tab menu; `rename` starts the layout's own field for Rename.
    pub fn run_tab_command(self, key: TabKey, command: browser_core::tab_menu::Command, rename: impl FnOnce()) {
        use browser_core::tab_menu::Command as C;
        match command {
            C::Reload => self.act(|s| s.active_command("reload", serde_json::Value::Null)),
            C::CopyLink => self.copy_link(Some(key), false),
            C::CopyCleanLink => self.copy_link(Some(key), true),
            C::Rename => rename(),
            C::Bookmark => bookmarks::bookmark_tab(self, Some(key)),
            _ => {
                self.act(|s| {
                    if command == C::Open {
                        s.activate(key);
                    }
                    s.run_tab_command(key, command).1
                });
                if matches!(command, C::Open | C::Duplicate | C::Split) {
                    self.show(Screen::Browse);
                }
            }
        }
    }

    /// Whether `text` is an address Tarn does not open; if so the field shakes, or with Reduce
    /// Motion shows `invalid_note`, and nothing navigates.
    pub fn rejects(self, text: &str) -> bool {
        let rejected = untracked(|| self.read(|s| s.rejects(text)));
        if rejected {
            tarn_nsh_shared::haptics::play(browser_core::haptics::Event::Rejected);
            self.rejected.update(|n| *n += 1);
        }
        rejected
    }

    /// Binds the address field's shake, replayed on every rejected submit.
    pub fn shaking<E: Element>(self, field: E) -> E {
        let shake = motion();
        effect(move || {
            if self.rejected.get() > 0 && !tarn_nsh_shared::motion::reduced() {
                let spec = MotionSpec::new(KeyframeTiming::new(tarn_nsh_shared::motion::ms(tarn_nsh_shared::motion::SHAKE)).easing(Easing::Linear))
                    .values(MotionChannel::TranslateX, (0..=12).map(|i| browser_core::palette::shake(i as f32 / 12.)));
                drop(untracked(|| shake.play(spec)));
            }
        });
        field.bind_motion(&shake)
    }

    /// The note that replaces the shake when motion is reduced.
    pub fn invalid_note(self) -> impl IntoElement {
        dynamic(move || {
            (self.rejected.get() > 0 && tarn_nsh_shared::motion::reduced())
                .then(|| text(browser_core::palette::INVALID_ADDRESS).text_size(px(crate::theme::TEXT)).text_color(Theme::danger()).px_3().py_1())
        })
    }

    /// Opens typed text or an address in the current tab, or in a new tab when New Tab opened the field.
    pub fn open_typed(self, text: &str) {
        let new_tab = self.new_tab.get_untracked();
        self.new_tab.set(false);
        self.act(|s| if new_tab { s.open_typed_in_new_tab(text) } else { s.navigate_typed(text) });
        self.editing.set(false);
    }

    pub fn copy_answer(self, text: String) {
        set_clipboard(text);
        tarn_nsh_shared::haptics::play(browser_core::haptics::Event::Copied);
        self.act(|s| {
            s.toast_as(browser_core::toast::Tone::Success, "Copied".into());
            Vec::new()
        });
    }

    /// Switches to space `ix`. An empty space opens its start field where a keyboard is at hand;
    /// on touch the keyboard stays closed, since it would cover the space the user just chose.
    pub fn choose_space(self, ix: usize) {
        let mut empty = false;
        self.act(|s| {
            empty = s.choose_space(ix, browser_core::now());
            Vec::new()
        });
        if empty && self.mac.get_untracked() {
            self.show(Screen::Browse);
            self.new_tab.set(false);
            self.edit_address();
        }
    }

    pub fn edit_address(self) {
        if self.mac.get_untracked() {
            mac::open_palette(self);
        } else if self.gesture.get_untracked() && !self.editing.get_untracked() {
            self.address.set(String::new());
            self.editing.set(true);
        } else {
            self.field.focus();
        }
    }

    pub fn wide(self) -> bool {
        window().width.0 >= WIDE_LAYOUT
    }

    /// Where `key` sits in the split on screen; a phone shows one pane at a time.
    fn pane(self, key: TabKey) -> Option<browser_core::split::Share> {
        if self.wide() { self.read(|s| s.pane_share(key)) } else { None }
    }

    /// Whether the page in front waits on a question.
    fn asked(self) -> bool {
        self.page_screen() && self.read(|s| s.active_prompt().is_some() || s.external.is_some())
    }

    fn under_card(self) -> bool {
        let screen = self.screen.get();
        self.asked() || screen == Screen::Menu && menu::carded(self) || phone::over_page(self)
    }

    /// Whether the screen in front leaves the page in view.
    fn page_screen(self) -> bool {
        let screen = self.screen.get();
        (matches!(screen, Screen::Browse | Screen::Find | Screen::Share | Screen::PageHistory) || self.mac.get() && mac::owns(screen))
            && (!self.editing.get() || self.mac.get())
    }

    fn browsing(self) -> bool {
        self.page_screen()
            && (!self.mac.get() || !self.switcher.with(|s| s.as_ref().is_some_and(|s| s.shown)))
            && self.read(|s| s.active_prompt().is_none() && s.external.is_none())
    }
}

/// A bar's bottom padding while text is typed into it: clear of an on-screen keyboard, or of the
/// system's home indicator when a hardware keyboard leaves none.
pub(super) fn above_keyboard(s: StyleRefinement) -> StyleRefinement {
    if keyboard_height().0 > 0. { s.pb_keyboard_plus(px(8.)) } else { s.pb_safe_area_plus(px(8.)) }
}

/// A field's text after a `;name` expanded, with the caret after it.
pub(super) fn caret_at_end(text: Signal<String>, field: ElementRef, full: String) {
    let end = full.encode_utf16().count() as u32;
    text.set(full);
    field.set_selection(end, end);
}

fn shell_dir() -> std::path::PathBuf {
    Data::data_dir().or_else(|| browser_core::data_dir(data_dir().as_deref())).unwrap_or_else(|| std::env::temp_dir().join("tarn"))
}

fn open_shell() {
    SHELL.with(|s| {
        if s.borrow().is_none() {
            let dir = shell_dir();
            std::fs::create_dir_all(&dir).ok();
            let shell = AppShell::open(&dir);
            if !Data::private_process() {
                crate::platform::set_app_icon(shell.switch_on(browser_core::prefs::ORIGINAL_LOGO));
                spawn(async {
                    let on = crate::platform::mini_windows().await;
                    SHELL.with(|s| {
                        if let Some(shell) = s.borrow_mut().as_mut() {
                            shell.mini_windows = on;
                        }
                    });
                });
            }
            *s.borrow_mut() = Some(shell);
        }
    });
}

fn tab_ids(s: &AppShell) -> (Option<(bool, store::Id)>, Vec<store::Id>) {
    (s.model.current_space().map(|c| (c.private, c.space.id)), s.model.tabs.iter().map(|t| t.id).collect())
}

/// Runs `f` on the shell, with the panes' move when the eye can follow it from one split to the next.
fn apply(f: impl FnOnce(&mut AppShell) -> Vec<Effect>) -> (Vec<Effect>, Option<PaneMove>) {
    SHELL.with(|s| {
        let mut shell = s.borrow_mut();
        let shell = shell.as_mut().expect("the shell opens with the app");
        let on_screen = |s: &AppShell| browser_core::split::on_screen(s.shown_split(), s.model.active);
        let (before, shares) = (shell.model.active, on_screen(shell));
        let mut effects = f(shell);
        let to = on_screen(shell);
        let panes = (window().width.0 >= WIDE_LAYOUT && !split::resizing() && browser_core::split::follows(&shares, &to)).then_some((shares, to));
        shell.model.seen();
        effects.extend(shell.settle_media(before));
        effects.extend(shell.settle_pip());
        effects.extend(shell.take_effects());
        (effects, panes)
    })
}

fn dispatch(ui: Ui, effects: Vec<Effect>) {
    for effect in effects {
        match effect {
            Effect::Command(key, name, args) => VIEWS.with(|v| {
                if let Some(view) = v.borrow().get(&key) {
                    view.command(name, args);
                }
            }),
            Effect::PagePost(install_id, kind, json) => extensions::post(install_id, kind, json),
            Effect::PageServers(install_id, servers) => extensions::servers(&install_id, servers),
            Effect::RulesDue(profile) => {
                drop(set_timeout(browser_core::tarn_ext::runtime::RULES_DELAY, move || ui.act(|s| s.rules_due(profile, Instant::now()))));
            }
            Effect::Open(url) => {
                spawn(async move {
                    let _ = open_url(url).await;
                });
            }
            Effect::Translate { key, page, start, texts, source, target } => {
                spawn(async move {
                    let result = crate::platform::translate(texts, source, target).await;
                    ui.act_on_screen(|s| s.translated(key, &page, start, result));
                });
            }
        }
    }
}

/// Whether the page fills the screen under the gestures bar's glass, as the system draws it.
fn page_beneath(ui: Ui) -> bool {
    ui.gesture.get() && Theme::liquid().is_some() && tarn_nsh_shared::glass::available()
}

fn page_top(ui: Ui) -> Points {
    if phone::on(ui) { px(-safe_area().top.0) } else { px(0.) }
}

fn web_view(ui: Ui, item: ReadSignal<ViewProps>) -> impl IntoElement {
    let key = item.get_untracked().key;
    let handle = element_ref();
    VIEWS.with(|v| v.borrow_mut().insert(key, handle));
    let beneath = move || page_beneath(ui) && ui.pane(key).is_none() && ui.page_drop.get().is_none() && devtools::fit(ui, key).is_none();
    let page = page_props(native("tarn.webview"), ui, move || item.get())
        .element_ref(&handle)
        .prop("pageScale", move || json!(devtools::fit(ui, key).map_or(1.0, |f| f.scale)))
        .prop("covered", move || json!(if beneath() { ui.bar.get() } else { 0. }))
        .prop("active", move || {
            let shown = ui.pane(key).is_some();
            json!(ui.read(|s| (shown || s.model.active == Some(key)) && s.active_prompt().is_none() && s.external.is_none()))
        })
        .on_native_event(move |e: &NativeEvent| {
            if &*e.name == crate::extensions::FRAME {
                return crate::platform::ext::frame_event(&e.data);
            }
            ui.event(key, e)
        })
        .opacity(move || ui.panes.alpha(key))
        .flex_1();
    let focused = move || ui.read(|s| s.model.active == Some(key)) || ui.dragging.get().is_some_and(|(_, over)| over == Some(key));
    view()
        .bind_translate_x(&ui.page_slide.page())
        .style_with(move |s| match ui.panes.share(key).filter(|_| ui.wide()).or_else(|| ui.pane(key)) {
            Some((x, y, w, h)) => {
                s.absolute().left(relative(x)).top(relative(y)).w(relative(w)).h(relative(h)).p(px(PANE_GAP)).border_1().border_color(if focused() {
                    Theme::accent()
                } else {
                    Theme::surface_edge()
                })
            }
            // The drop zone is drawn below the page's native view, so the page steps into the half the drop leaves it.
            None => match ui.page_drop.get().filter(|_| ui.read(|s| s.model.active == Some(key))) {
                Some(before) => s.absolute().left(relative(if before { 0.5 } else { 0. })).top(px(0.)).w(relative(0.5)).h(relative(1.)),
                None => match devtools::fit(ui, key) {
                    Some(f) => s.absolute().left(px(f.x)).top(px(f.y)).w(px(f.width)).h(px(f.height)),
                    None if beneath() => s.absolute().left(px(0.)).right(px(0.)).top(page_top(ui)).bottom(px(-ui.bar.get())),
                    None => s.flex_1(),
                },
            },
        })
        .style_when(
            move || {
                !((ui.browsing() || ui.under_card()) && (ui.pane(key).is_some() || ui.read(|s| s.model.active == Some(key) && !s.active_url().is_empty())))
                    || ui.read(|s| {
                        s.model.active == Some(key) && s.pages.get(&key).is_some_and(|p| p.cert.is_some() || p.https.is_some() || p.blocked.is_some())
                    })
            },
            |s| s.hidden(),
        )
        .child(dynamic(move || ui.pane(key).is_some().then(|| pane_header(ui, key))))
        .child(page)
}

/// iOS's refresh control plays its own haptic; Android's does not.
fn pulled(name: &str) {
    if cfg!(target_os = "android") && name == "pullReload" {
        tarn_nsh_shared::haptics::play(browser_core::haptics::Event::Refresh);
    }
}

fn page_props(page: NativeView, ui: Ui, item: impl Fn() -> ViewProps + Copy + 'static) -> NativeView {
    page.prop("tab", move || json!(item().tab))
        .prop("profile", move || json!(item().profile))
        .prop("level", move || json!(item().level.as_str()))
        .prop("levels", move || json!(item().levels))
        .prop("lists", move || json!(item().lists))
        .prop("styles", move || json!(item().styles))
        .prop("themeStyles", move || json!(item().theme_styles))
        .prop("siteScripts", move || item().site_scripts)
        .prop("zaps", move || json!(item().zaps))
        .prop("sortDownloads", move || json!(item().sort_downloads))
        .prop("safeBrowsing", move || json!(item().safe_browsing))
        .prop("inspectable", move || json!(item().inspectable))
        .prop("youtube", move || json!(item().youtube))
        .prop("certExceptions", move || engine::cert::Exception::list_to_json(&item().cert_exceptions))
        .prop("siteExceptions", move || json!(item().site_exceptions))
        .prop("blocking", move || item().blocking)
        .prop("dark", move || json!(ui.pages_dark()))
        .prop("accent", move || {
            let accent = Theme::accent();
            json!([accent.r, accent.g, accent.b, accent.a])
        })
        .prop("splitLinks", move || json!(ui.wide()))
        .prop("assistantMenu", move || json!(item().assistant))
        .prop("extensionMenu", move || item().extension_menu)
        .prop("load", move || item().load.map_or(Value::Null, |l| json!({ "url": l.url, "seq": l.seq, "opener": l.opener, "file": l.file, "adopt": l.adopt })))
}

/// The page of a link from another app, which the platform shows in a window of its own with its
/// title, its site, Open in Tarn and close.
fn mini_window(ui: Ui) -> impl IntoElement {
    let props = computed(move || ui.read(|s| s.mini_view()));
    when(
        move || props.with(Option::is_some),
        move || {
            let handle = element_ref();
            let page = signal(props.get_untracked().expect("built once the mini window shows"));
            effect(move || {
                if let Some(next) = props.get() {
                    page.set(next);
                }
            });
            let heading = computed(move || ui.read(|s| s.mini_heading()).unwrap_or_default());
            page_props(native(crate::mini_window::COMPONENT), ui, move || page.get())
                .element_ref(&handle)
                .prop("active", || json!(true))
                .prop("miniTitle", move || json!(heading.get().0))
                .prop("miniSite", move || json!(heading.get().1))
                .on_native_event(move |e: &NativeEvent| {
                    pulled(&e.name);
                    let mut commands = Vec::new();
                    let moves = matches!(&*e.name, crate::mini_window::EVENT | "blocked");
                    ui.run(
                        |s| {
                            commands = s.mini_event(&e.name, &e.data);
                            Vec::new()
                        },
                        moves,
                    );
                    for (name, args) in commands {
                        handle.command(name, args);
                    }
                })
                .absolute()
                .w(px(0.))
                .h(px(0.))
        },
    )
}

fn pane_header(ui: Ui, key: TabKey) -> impl IntoElement {
    let title = move || ui.read(|s| s.tab_title(key));
    split::draggable(ui, key, view())
        .test_id("pane")
        .flex_row()
        .items_center()
        .h(px(PANE_HEADER))
        .bg(move || if ui.read(|s| s.model.active == Some(key)) { Theme::panel_row() } else { Theme::surface() })
        .child(
            nsh_base::button()
                .accessibility_label(title())
                .flex_1()
                .h_full()
                .justify_center()
                .pl_3()
                .on_press(move || {
                    ui.act(|s| {
                        s.activate(key);
                        Vec::new()
                    })
                })
                .child(label(title).number_of_lines(1)),
        )
        .child(icon_button(icons::SHARE, "Remove from Split View", move || {
            ui.act(|s| {
                s.leave_split(key);
                Vec::new()
            })
        }))
        .child(icon_button(icons::CLOSE, "Close Tab", move || {
            tarn_nsh_shared::haptics::play(browser_core::haptics::Event::TabClosed);
            let mac = ui.mac.get_untracked();
            ui.act(|s| {
                if mac {
                    s.close_or_unload(key);
                } else {
                    s.close_tab(key);
                }
                Vec::new()
            })
        }))
}

const NOTICE_TIME: Duration = Duration::from_secs(5);

/// The notice: it pops in, a new one pops in in its place, and the last fades out once dismissed;
/// in a private space, or as the offer to open a local file, it goes at once. Download notices
/// waiting behind it peek out above, smaller and dimmer; a finger or pointer on the stack spreads
/// it and holds the notice's clock.
fn notice(ui: Ui) -> impl IntoElement {
    let message = computed(move || ui.read(|s| s.notice.clone().map(|m| (m, s.can_open_anyway(), s.notice_tone(), s.is_download_notice()))));
    let shown = computed(move || ui.read(|s| (s.notice.clone(), s.undo.clone())));
    let behind = computed(move || ui.read(|s| s.notices_behind()));
    let timer: Rc<RefCell<Option<Spawned<()>>>> = Rc::default();
    let clock = signal(None::<browser_core::toast::Countdown>);
    let touched = signal(false);
    let height = signal(0.);
    let arm = {
        let timer = timer.clone();
        move |wait: Duration, shown: String| {
            *timer.borrow_mut() = Some(set_timeout(wait, move || {
                ui.act(|s| {
                    if s.notice.as_ref() == Some(&shown) {
                        s.dismiss_notice();
                    }
                    std::mem::take(&mut s.ext.queued)
                })
            }));
        }
    };
    effect({
        let (timer, arm) = (timer.clone(), arm.clone());
        move || {
            if let Some(old) = timer.borrow_mut().take() {
                old.cancel();
            }
            clock.set(None);
            if let (Some(shown), _) = shown.get()
                && !untracked(|| ui.read(|s| s.notice_held()))
            {
                let now = Instant::now();
                let mut countdown = browser_core::toast::Countdown::start(NOTICE_TIME, now);
                if untracked(|| touched.get()) {
                    countdown.hold(now);
                } else {
                    arm(NOTICE_TIME, shown);
                }
                clock.set(Some(countdown));
            }
        }
    });
    effect(move || {
        let held = touched.get();
        let Some(mut countdown) = untracked(|| clock.get()) else { return };
        if let Some(old) = timer.borrow_mut().take() {
            old.cancel();
        }
        let now = Instant::now();
        if held {
            countdown.hold(now);
        } else {
            countdown.resume(now);
            if let Some(shown) = untracked(|| ui.read(|s| s.notice.clone())) {
                arm(countdown.left(now), shown);
            }
        }
        clock.set(Some(countdown));
    });
    tarn_nsh_shared::motion::presence(
        move || message.get(),
        // The offer to open a local file is a security surface, which comes and goes at once.
        move |(_, local, ..)| *local || ui.read(|s| s.model.private()),
        move |shown| {
            let live = move || message.with(Option::is_some);
            let cards = dynamic(move || {
                let cards = behind.get().into_iter().enumerate().rev().map(|(ix, (text, _))| {
                    let place = move || browser_core::motion::stacked(ix + 1, height.get(), touched.get());
                    // Only download notices wait behind, so they keep the security colours (threat model S29).
                    tarn_nsh_shared::controls::secure_surface(Theme::radius_control(TOUCH_TARGET + 16.))
                        .absolute()
                        .left(px(0.))
                        .right(px(0.))
                        .bottom(px(0.))
                        .my_1()
                        .pl_4()
                        .pr_2()
                        .py_2()
                        .translate_y(move || px(-place().0))
                        .scale(move || place().1)
                        .opacity(move || place().2)
                        .smooth()
                        .child(label(text).number_of_lines(2).text_color(Secure::text()))
                });
                Some(view().children(cards.collect::<Vec<_>>()))
            });
            view()
                .flex_col()
                .px_3()
                .relative()
                .pointer_events(move || if live() { PointerEvents::Auto } else { PointerEvents::None })
                .on_touch(move |e: &TouchEvent| touched.set(matches!(e.phase, TouchPhase::Start | TouchPhase::Move)))
                .on_mouse_enter(move |_: &MouseEvent| touched.set(true))
                .on_mouse_leave(move |_: &MouseEvent| touched.set(false))
                .child(cards)
                .child(dynamic(move || {
                    let (m, local, tone, download) = shown.get();
                    // Download notices keep the security colours (threat model S29).
                    let secure = local || download;
                    Some({
                        let base = if secure {
                            tarn_nsh_shared::controls::secure_surface(Theme::radius_control(TOUCH_TARGET + 16.))
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .pl_4()
                                .pr_2()
                                .py_2()
                        } else {
                            tarn_nsh_shared::controls::toast(tone).self_center().max_w(relative(1.))
                        };
                        base.bind_motion(&tarn_nsh_shared::motion::popup_in())
                            .on_layout(move |b: &Bounds<Points>| height.set(b.size.height.0))
                            .my_1()
                            .shadow(Theme::elevation(4., 14.))
                            .child(
                                label(m)
                                    .number_of_lines(2)
                                    .flex_shrink(1.)
                                    .flex_grow(if local { 1. } else { 0. })
                                    .test_id("notice")
                                    .text_color(move || if secure { Secure::text() } else { Theme::text() }),
                            )
                            .child(local.then(|| {
                                tarn_nsh_shared::controls::secure_button(
                                    "Open Anyway",
                                    move || {
                                        ui.act(|s| {
                                            s.open_anyway();
                                            Vec::new()
                                        })
                                    },
                                    true,
                                )
                            }))
                            .child(dynamic(move || {
                                ui.read(|s| s.can_open_notification())
                                    .then(|| tarn_nsh_shared::controls::toast_action("Open", move || ui.act(|s| s.open_notification())))
                            }))
                            .child(dynamic(move || {
                                ui.read(|s| s.translation_action())
                                    .map(|name| tarn_nsh_shared::controls::toast_action(name, move || ui.act_on_screen(|s| s.take_translation_action())))
                            }))
                            .child(dynamic(move || {
                                ui.read(|s| s.can_undo_sort().then(|| s.undo_sort_label())).map(|label| {
                                    tarn_nsh_shared::controls::toast_action(label, move || {
                                        tarn_nsh_shared::motion::resort();
                                        ui.act(|s| {
                                            s.undo_sort();
                                            Vec::new()
                                        })
                                    })
                                })
                            }))
                            .child(dynamic(move || {
                                ui.read(|s| s.can_undo()).then(|| {
                                    tarn_nsh_shared::controls::toast_action("Undo", move || {
                                        ui.act(|s| {
                                            s.undo_close();
                                            Vec::new()
                                        })
                                    })
                                })
                            }))
                            .child(dynamic(move || {
                                ui.read(|s| s.can_restore_downloads()).then(|| {
                                    tarn_nsh_shared::controls::toast_action("Undo", move || {
                                        ui.act(|s| {
                                            s.restore_downloads();
                                            Vec::new()
                                        })
                                    })
                                })
                            }))
                            .child({
                                let dismiss = move || {
                                    ui.act(|s| {
                                        s.dismiss_notice();
                                        std::mem::take(&mut s.ext.queued)
                                    })
                                };
                                if local {
                                    icon_button(icons::CLOSE, "Dismiss", dismiss)
                                } else {
                                    tarn_nsh_shared::controls::toast_close(move || clock.get(), dismiss)
                                }
                            })
                    })
                }))
        },
    )
}

fn start_shown(ui: Ui) -> bool {
    ui.read(|s| s.active_url().is_empty()) && ui.read(|s| s.model.active).and_then(|a| ui.pane(a)).is_none() && (ui.browsing() || phone::over_page(ui))
}

fn logo(ui: Ui) -> impl Fn() -> ImageAsset {
    move || if ui.read_data(|s| s.switch_on(browser_core::prefs::ORIGINAL_LOGO)) { icons::MARK_ORIGINAL } else { icons::MARK }
}

/// A start page that came up from the bottom for a new tab sinks back down when it goes.
fn start_rise(ui: Ui, gesture: bool) -> tarn_nsh_shared::motion::Rise {
    tarn_nsh_shared::motion::Rise::new(move || start_shown(ui) && ui.gesture.get() == gesture, true)
}

fn gesture_start(ui: Ui) -> impl IntoElement {
    let rise = start_rise(ui, true);
    when(
        move || rise.visible(),
        move || {
            view()
                .flex_1()
                .rises(rise)
                .pointer_events(move || if start_shown(ui) { PointerEvents::Auto } else { PointerEvents::None })
                .child(dynamic(move || Some(if phone::on(ui) { phone::start(ui).into_element() } else { gesture::start(ui).into_element() })))
        },
    )
}

fn start(ui: Ui) -> impl IntoElement {
    let rise = start_rise(ui, false);
    when(
        move || rise.visible(),
        move || {
            let placed = signal(browser_core::backdrop::Rect::default());
            view()
                .flex_1()
                .relative()
                .items_center()
                .justify_center()
                .gap_3()
                .rises(rise)
                .pointer_events(move || if start_shown(ui) { PointerEvents::Auto } else { PointerEvents::None })
                .child(tarn_nsh_shared::backdrop::backdrop(move || placed.get()))
                .child(
                    view()
                        .w_full()
                        .max_w(px(SEARCH_WIDTH))
                        .items_center()
                        .gap_3()
                        .pointer_events(PointerEvents::BoxNone)
                        .on_layout(move |b: &Bounds<Points>| {
                            let r = tarn_nsh_shared::backdrop::rect(b);
                            placed.set(browser_core::backdrop::Rect::new(r.x + SEARCH_SIDE, r.y, r.w - 2. * SEARCH_SIDE, r.h));
                        })
                        .child(themed(move || {
                            tarn_nsh_shared::icons::start_logo(ui.read_data(|s| s.switch_on(browser_core::prefs::ORIGINAL_LOGO)), START_MARK)
                        }))
                        .child(themed(move || bars::private_badge(ui)))
                        .child(themed(move || search_card(ui)))
                        .child(themed(move || view().w_full().px(px(SEARCH_SIDE)).children(start_pins(ui))))
                        .child(themed(move || quick_links::row(ui, |v| v.w_full().px(px(SEARCH_SIDE)))))
                        .child(themed(move || view().w_full().px(px(SEARCH_SIDE)).child(calendar::start(ui))))
                        .child(themed(move || view().w_full().px(px(SEARCH_SIDE)).child(devtools::server_strip(ui)))),
                )
        },
    )
}

fn start_pins(ui: Ui) -> Option<View> {
    if ui.editing.get() {
        return None;
    }
    let pins = ui.read(|s| {
        browser_core::sidebar::start_pins(&s.model)
            .into_iter()
            .filter_map(|key| {
                let tab = s.model.tab(key)?;
                let host = url::Url::parse(&tab.url).ok().and_then(|u| u.host_str().map(str::to_owned)).unwrap_or_default();
                let open: Box<dyn Fn()> = Box::new(move || {
                    ui.act(|s| {
                        s.activate(key);
                        Vec::new()
                    })
                });
                Some((browser_core::command::display_title(&tab.custom_title, &tab.title, &tab.url), host, None, open))
            })
            .collect()
    });
    tarn_nsh_shared::controls::start_pins(pins)
}

fn search_card(ui: Ui) -> impl IntoElement {
    let field = nsh_base::button()
        .accessibility_label("Search or enter an address")
        .on_press(move || ui.edit_address())
        .flex_row()
        .items_center()
        .gap_2()
        .h(px(SEARCH_ROW))
        .px_4()
        .rounded(px(Theme::radius_card()))
        .bg(move || if Theme::liquid().is_some() { Theme::clear() } else { Theme::surface() })
        .raised()
        .child(tarn_nsh_shared::glass::backdrop(Theme::radius_card(), Theme::surface))
        .child(controls::icon(icons::SEARCH, Theme::muted))
        .child(caption("Search or enter an address"));
    view()
        .relative()
        .w_full()
        .max_w(px(SEARCH_WIDTH))
        .px(px(SEARCH_SIDE))
        .child(view().relative().child(tarn_nsh_shared::search_fx::search_fx(SEARCH_ROW)).child(field))
        .child(when(move || ui.mac.get(), move || mac::popovers::start_pills(ui)))
}

fn back(ui: Ui) -> bool {
    if untracked(|| ui.asked()) {
        return true;
    }
    if ui.editing.get_untracked() {
        bars::cancel(ui);
        return true;
    }
    if onboarding::end_intro(ui) {
        return true;
    }
    if ui.screen.get_untracked() == Screen::Setup {
        onboarding::close(ui);
        return true;
    }
    match ui.screen.get_untracked() {
        Screen::Browse => {
            let can = ui.read(|s| s.active_page().is_some_and(|p| p.back));
            if can {
                ui.act(|s| s.active_command("back", Value::Null));
            }
            can
        }
        Screen::Settings if panels::settings_back(ui) => true,
        Screen::Menu if ui.menu_page.get_untracked() != MenuPage::Main => {
            ui.menu_page.set(MenuPage::Main);
            true
        }
        screen if ui.mac.get_untracked() && mac::owns(screen) => {
            ui.show(mac::back_from(screen));
            true
        }
        screen => {
            panels::leave(ui, panels::parent(ui, screen).unwrap_or(Screen::Browse));
            true
        }
    }
}

#[component]
pub fn App() -> impl IntoElement {
    engine::startup::mark("main");
    // Before the shell opens, so its first theme already knows whether glass can be drawn.
    let glass = cfg!(target_os = "ios") && os_version().0 >= 26;
    tarn_nsh_shared::glass::set_available(glass);
    browser_core::theme_library::set_lake(glass && idiom() == nsh_core::platform::Idiom::Phone);
    tarn_nsh_shared::motion::set_from_origin(true);
    open_shell();
    let ui = Ui {
        rev: signal(0),
        changes: signal(0),
        area: signal(Bounds::default()),
        bar: signal(0.),
        dragging: signal(None),
        page_drop: signal(None),
        picked: signal(None),
        screen: signal(Screen::Browse),
        address: signal(String::new()),
        editing: signal(false),
        suggest: signal(Vec::new()),
        arrived: Default::default(),
        leaving: Default::default(),
        strip_leaving: Default::default(),
        on_screen: stored(Default::default()),
        over_tabs: stored(false),
        rest: stored(Default::default()),
        hover_card: signal(None),
        panes: Default::default(),
        slide: tarn_nsh_shared::motion::Slide::new(false),
        actions: signal(None),
        field: element_ref(),
        new_tab: signal(false),
        rejected: signal(0),
        mac: signal(false),
        gesture: signal(false),
        collapsed: signal(false),
        stills: signal(0),
        swiping: signal(None),
        calendar: tarn_nsh_shared::calendar::Calendar::new(),
        page_slide: Default::default(),
        page_history: signal(None),
        asked_history: signal(0),
        hint: signal(None),
        listing: signal(false),
        renaming: signal(None),
        root: Owner::current(),
        page_overlay: signal(None),
        popovers: mac::popovers::Anchors::default(),
        pointer: tarn_nsh_shared::request::pointer(),
        confirmations: tarn_nsh_shared::confirm::confirmations(),
        switcher: signal(None),
        chat: tarn_nsh_shared::assistant::Chat::new(),
        browse: signal(None),
        live_view: signal(None),
        live: tarn_nsh_shared::easels::LiveClips::new(),
        settings_pane: signal(tarn_nsh_shared::panes::Pane::Profile),
        settings_folds: signal(Vec::new()),
        opener: signal(Screen::Browse),
        menu_page: signal(MenuPage::Main),
        full: signal(false),
        theming: signal(false),
        tones: signal(HashMap::new()),
        system_dark: signal(untracked(dark)),
        touches: tarn_nsh_shared::backdrop::Touches::new(),
        settings_query: signal(String::new()),
        setup: signal(None),
        synced: signal(0),
    };
    let extensions_open = std::cell::Cell::new(false);
    effect(move || {
        let open = ui.screen.get() == Screen::Extensions
            || (ui.mac.get()
                && ui.screen.get() == Screen::Settings
                && tarn_nsh_shared::panes::visible(ui.settings_pane.get(), tarn_nsh_shared::panes::Pane::Extensions));
        if extensions_open.replace(open) && !open {
            untracked(tarn_nsh_shared::extensions::close_store_sheet);
        }
    });
    let tone = computed(move || phone::tone(ui));
    let starts = computed(move || phone::starts(ui));
    let start_tone = computed(move || phone::start_tone(ui));
    let look = move || {
        spawn(async move {
            let Some(on) = crate::platform::system_dark().await else { return };
            if on != ui.system_dark.get_untracked() {
                ui.system_dark.set(on);
            }
        });
    };
    if glass {
        effect(move || {
            dark();
            look();
        });
        set_interval(Duration::from_secs(1), move || {
            if untracked(|| phone::on(ui) && lifecycle() == nsh_core::platform::Lifecycle::Active) {
                look();
            }
        });
    }
    effect(move || {
        let page = start_tone.get().or(tone.get());
        let light = Theme::is_light();
        untracked(|| Theme::set_matched(page.is_none_or(|t| (t == nsh_core::platform::Appearance::Light) == light)));
    });
    let settings_open = std::cell::Cell::new(false);
    effect(move || {
        let open = ui.screen.get() == Screen::Settings && ui.settings_pane.get() == tarn_nsh_shared::panes::Pane::Appearance;
        if settings_open.replace(open) && !open {
            untracked(tarn_nsh_shared::appearance::close_store_sheet);
        }
    });
    effect(move || {
        let chosen = ui.read_data(|s| s.themes.appearance);
        let theme = if Theme::is_light() { nsh_core::platform::Appearance::Light } else { nsh_core::platform::Appearance::Dark };
        let beneath = start_tone.get().or(tone.get());
        let appearance = beneath.map_or(chosen, |seen| if ui.screen.get() == Screen::Tabs { theme } else { seen });
        let shown = if dark() { nsh_core::platform::Appearance::Dark } else { nsh_core::platform::Appearance::Light };
        untracked(|| {
            // NSH restyles Android's status bar only when this appearance changes, so a system switch passes through the shown one.
            if appearance == nsh_core::platform::Appearance::System {
                set_color_scheme(shown);
            }
            set_color_scheme(appearance);
        });
    });
    effect(move || {
        let system = if phone::on(ui) { ui.system_dark.get() } else { dark() };
        let light = tone.get().map_or(!system, |seen| seen == nsh_core::platform::Appearance::Light);
        let start = starts.get();
        untracked(|| {
            ui.act(|s| {
                s.follow_appearance(light, start);
                Vec::new()
            })
        });
    });
    effect(move || {
        let wide = ui.wide();
        untracked(|| {
            ui.act(|s| {
                s.set_wide(wide);
                Vec::new()
            })
        });
    });
    let sync_layout = move || {
        let size = window();
        let setting = ui.read_data(|s| s.layout);
        let layout = browser_core::layout::effective(setting, size.width.0, size.height.0);
        let (mac, gesture) = (layout == browser_core::layout::Layout::Mac, layout == browser_core::layout::Layout::Gesture);
        if (mac, gesture) != (ui.mac.get_untracked(), ui.gesture.get_untracked()) && ui.editing.get_untracked() {
            bars::cancel(ui);
        }
        if mac != ui.mac.get_untracked() {
            tarn_nsh_shared::controls::set_density(if mac { Density::Desktop } else { Density::Touch });
            ui.mac.set(mac);
        }
        if gesture != ui.gesture.get_untracked() {
            ui.gesture.set(gesture);
        }
    };
    // Effects start after the component is built, so setup would otherwise open in the phone flow.
    untracked(sync_layout);
    effect(sync_layout);
    onboarding::watch(ui);
    let live = computed(move || ui.read(tab_ids));
    effect(move || {
        live.get();
        untracked(gesture::keep_space_stills);
    });
    let shown = computed(move || ui.read(|s| s.model.active).filter(|_| ui.browsing()));
    effect(move || {
        if let Some(key) = shown.get() {
            untracked(|| gesture::loaded(ui, key));
        }
    });
    effect(move || {
        let mac = ui.mac.get();
        let loose_first = mac && !ui.read_data(|s| s.tabs_on_top());
        if ui.read_data(|s| (s.model.loose_first, s.sidebar_layout)) != (loose_first, mac) {
            ui.act_on_screen(|s| {
                s.model.loose_first = loose_first;
                s.sidebar_layout = mac;
                Vec::new()
            });
        }
    });
    on_back_press(move || untracked(|| back(ui)));
    let profile = computed(move || ui.read_data(|s| s.profile_props()));
    let pages = computed(move || profile.with(|p| ui.read(|s| s.views_from(p.as_ref()))));
    let reading = move || ui.read(|s| s.reader.as_ref().map(|r| (r.key, r.url.clone())));
    effect(move || match reading() {
        Some(_) => ui.show(Screen::Reader),
        None if ui.screen.get_untracked() == Screen::Reader => ui.show(Screen::Browse),
        None => {}
    });
    let source = move || ui.read(|s| s.source.as_ref().map(|(k, _)| *k));
    effect(move || match source() {
        Some(_) => ui.show(Screen::Source),
        None if ui.screen.get_untracked() == Screen::Source => ui.show(Screen::Browse),
        None => {}
    });
    let follow = move || {
        if ui.editing.get_untracked() || !matches!(ui.screen.get_untracked(), Screen::Browse) {
            return;
        }
        ui.act(|s| {
            if let Ok((weekday, hour)) = s.core.disk.local_time() {
                s.follow_schedule(weekday, hour, browser_core::now());
            }
            Vec::new()
        });
    };
    follow();
    set_interval(Duration::from_secs(60), follow);
    sync::start(ui);
    let (live_before, was_active) = (std::cell::Cell::new(0), std::cell::Cell::new(true));
    set_interval(Duration::from_secs(60), move || {
        let (mut slept, mut live) = (false, 0);
        ui.run_quietly(|s| {
            let now = Instant::now();
            slept = s.sleep_idle_tabs(now, Pressure::Normal);
            live = s.model.lifecycle.live().count();
            s.drop_back_forward_caches(now)
        });
        let active = untracked(lifecycle) == nsh_core::platform::Lifecycle::Active;
        if engine::lifecycle::release_memory(live < live_before.replace(live), was_active.replace(active), active) {
            crate::platform::release_free();
        }
        if slept {
            ui.act_on_screen(|_| Vec::new());
        }
    });
    effect(move || {
        if lifecycle() == nsh_core::platform::Lifecycle::Active {
            untracked(|| {
                ui.run_quietly(|s| {
                    s.note_input(nsh_core::time::now());
                    Vec::new()
                })
            });
            untracked(|| sync::run(ui));
            spawn(async {
                crate::platform::device_state().await;
            });
            let links = crate::platform::take_links();
            if !links.is_empty() {
                untracked(|| {
                    ui.act_on_screen(|s| {
                        s.open_app_links(links, Instant::now());
                        Vec::new()
                    })
                });
            }
            set_interval(engine::lifecycle::PING_EVERY, move || ui.run_quietly(|s| s.ping_page(nsh_core::time::now(), true)));
        } else {
            untracked(|| ui.run_quietly(|s| s.ping_page(nsh_core::time::now(), false)));
        }
    });
    set_interval(DEVICE_POLL, move || {
        if untracked(lifecycle) != nsh_core::platform::Lifecycle::Active {
            return;
        }
        sync::tick(ui);
        spawn(async move {
            let (pressure, saving_power) = crate::platform::device_state().await;
            let mut slept = false;
            ui.run_quietly(|s| {
                s.saving_power = saving_power;
                slept = pressure > Pressure::Normal && s.sleep_idle_tabs(Instant::now(), pressure);
                Vec::new()
            });
            if slept {
                ui.act_on_screen(|_| Vec::new());
            }
        });
    });
    media::poll(ui);
    extensions::start(ui);
    assistant::watch_voice(ui);
    filters::start(ui);
    space_share::opened(ui);
    let confirmations = tarn_nsh_shared::confirm::layer(ui.confirmations);
    engine::startup::mark("first window render");
    tarn_nsh_shared::motion::watching(view())
        .flex_1()
        .pt_safe_area()
        .px_safe_area()
        .relative()
        .text_color(Theme::text)
        .font_family(Theme::font_family)
        .child(themed(|| view().absolute().inset_0().paint(Theme::backdrop())))
        .child(gesture::backdrop(ui))
        .child(phone::ground(ui))
        .child(mac::frame(
            ui,
            move || when(move || !ui.gesture.get(), move || bars::top_bar(ui)),
            view()
                .flex_1()
                .relative()
                .style_with(move |s| {
                    if !ui.mac.get() {
                        return s;
                    }
                    let margin = px(Theme::frame());
                    let s = s.mx(margin).mb(margin).rounded(px(Theme::radius_page())).overflow_hidden();
                    match ui.slide.held() {
                        Some(w) => s.w(px(w)),
                        None => s,
                    }
                })
                .on_layout(move |bounds: &Bounds<Points>| {
                    ui.area.set(*bounds);
                    tarn_nsh_shared::request::remeasure(ui.pointer);
                })
                .child(
                    view()
                        .z_index(1)
                        .style_when(move || ui.browsing() || gesture::overview(ui), |s| s.absolute().top(px(0.)).left(px(0.)).right(px(0.)))
                        .style_when(move || gesture::overview(ui), move |s| s.top(px(panels::header_height(ui))))
                        .child(notice(ui))
                        .child(sheets::picking_banner(ui))
                        .child(bars::page_error(ui))
                        .child(bars::page_hang(ui)),
                )
                .child(each(move || pages.get(), |v: &ViewProps| (v.key, v.born), move |item, _| web_view(ui, item)))
                .child(split::dividers(ui))
                .child(split::drop_zone(ui))
                .child(capture::layer(ui))
                .child(media::bar(ui, false))
                .child(start(ui))
                .child(gesture_start(ui))
                .child(gesture::following(ui))
                .child(devtools::json_page(ui))
                .child(cert::error_page(ui))
                .child(cert::https_page(ui))
                .child(cert::warning_page(ui))
                .child(when(move || !phone::on(ui), move || bars::suggestions(ui)))
                .child(prompt::prompt_panel(ui))
                .child(panels::panel(ui))
                .child(extensions::popup(ui))
                .child(panels::sheets(ui))
                .child(phone::cards(ui))
                .child(menu::card(ui)),
            move || {
                view()
                    .on_layout(move |b: &Bounds<Points>| {
                        if !ui.editing.get_untracked() {
                            ui.bar.set(b.size.height.0);
                        }
                    })
                    .style_when(move || panels::typing_in_sheet(ui), |s| s.hidden())
                    .child(when(move || ui.gesture.get(), move || gesture::bottom(ui)).otherwise(move || bars::bottom_bar(ui)))
            },
        ))
        .child(phone::layer(ui))
        .child(onboarding::tour_layer(ui))
        .child(share::share_sheet(ui))
        .child(page_history::sheet(ui))
        .child(extensions::sign_in(ui))
        .child(extensions::servers_prompt(ui))
        .child(extensions::backgrounds(ui))
        .child(hidden::views(ui))
        .child(mini_window(ui))
        .child(link_peek::sheet(ui))
        .child(confirmations)
}
