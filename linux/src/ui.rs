// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

mod actions;
mod agent;
mod appearance;
mod assistant;
mod blocking;
mod capture;
mod chrome;
mod deck;
mod devtools;
mod extensions;
mod groups;
mod import;
mod library;
mod link_peek;
mod onboarding;
mod page_history;
mod page_menu;
mod panels;
mod peek;
mod profiles;
mod quick_links;
mod settings;
mod split;
mod switcher;
mod sync;
mod tools;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use tarn_nsh_shared::motion::Smooth;

use browser_core::layout::TabPlacement;
use browser_core::settings::Pressure;
use browser_core::tabs::TabKey;
use futures_util::StreamExt;
use nsh_base::input;
use nsh_core::JsonValue;
use nsh_core::desktop::{WindowAttributes, WindowPlacement};
use nsh_core::element::IntoProp;
use nsh_core::element::desktop::{Window, WindowRef, current_window, open_window, quit, window};
use nsh_core::prelude::*;
use nsh_core::{LayoutCurve, LayoutTransition};
use nsh_core::{Points, Size};
use serde_json::json;
use tarn_nsh_shared::motion::{self, POP, SLIDE, animate_next, space_switch};

use crate::browser::{Browser, Notice, START_URL};
use crate::controls::{self, body, icon_button, label, pill, row, small};
use crate::icons;
use crate::shortcuts::Action;
use crate::snapshot::{self, RowKind, Snapshot};
use crate::theme::{Paint, SYSTEM_FONT, Secure, TEXT_TITLE, TOOLBAR_HEIGHT, Theme, themed};
use browser_core::command::{ENGINES, Input, Section, classify_input, search_engine};
use browser_core::{Core, suggest};
use store::SavedWindow;
use tarn_nsh_shared::controls::{secure_button, secure_surface};
use tarn_nsh_shared::glass::Liquid;
use tarn_nsh_shared::toolbar::tool_button;

use crate::data::Data;

const SIDEBAR_WIDTH: f32 = 256.;
const CARD_WIDTH: f32 = 680.;
const ADDRESS_WIDTH: f32 = 560.;
const COMPACT_FIELD: f32 = 28.;
const COMPACT_TITLE: f32 = 360.;
const CLOSE_WIDTH: f32 = 28.;
const CLOSE_GAP: f32 = 10.;
const TILE_SPACING: f32 = tarn_nsh_shared::sidebar::TILE_SPACING;
const FIELD: f32 = 30.;
const CHIP_INSET: f32 = 3.;
const CHIP: f32 = FIELD - 2. - 2. * CHIP_INSET;
const CHIP_GLYPH: f32 = 14.;
/// The sidebar list's width inside its border and padding.
const LIST_WIDTH: f32 = SIDEBAR_WIDTH - 2. - 16.;
use crate::webview;
use browser_core::type_scale::sentence_case;

const PLACEMENT: &str = "linux.window_placement";
thread_local! {
    static WAS_ACTIVE: Cell<bool> = const { Cell::new(true) };
}

const SCHEDULE_TICK: std::time::Duration = std::time::Duration::from_secs(60);
const SAMPLE_TICK: std::time::Duration = std::time::Duration::from_secs(5);
const RETIRE_DELAY: std::time::Duration = std::time::Duration::from_secs(3);
const SUGGESTIONS: usize = 6;
const PALETTE_WIDTH: f32 = 640.;
const PALETTE_ROW: f32 = 40.;
/// Rows the empty command bar shows before its sections scroll.
const SECTION_ROWS_SHOWN: f32 = 10.;
const PROMPT_RADIUS: f32 = 12.;
const FIND_RADIUS: f32 = 12.;
const FIND_WIDTH: f32 = 380.;
const PALETTE_DIM: u32 = 0x0000_0059;
const WINDOW_SIZE: (f32, f32) = (1280., 800.);

thread_local! {
    static CORE: RefCell<Option<Rc<Core<Data>>>> = const { RefCell::new(None) };
    static BROWSERS: RefCell<HashMap<u64, Browser>> = RefCell::default();
    static WINDOWS: RefCell<Vec<Ui>> = const { RefCell::new(Vec::new()) };
    static NEXT_WINDOW: Cell<u64> = const { Cell::new(0) };
    /// Saved windows still to open at launch; the launch archive waits for all of them.
    static LAUNCHING: Cell<usize> = const { Cell::new(0) };
    /// Each window's web views by tab, with the wake number the view was made for.
    static REFS: RefCell<HashMap<(u64, TabKey), (u64, ElementRef)>> = RefCell::default();
    static WINDOW_REFS: RefCell<HashMap<u64, WindowRef>> = RefCell::default();
    /// Each window's sidebar rows by row id, with the number of the row that registered it.
    static ROW_REFS: RefCell<HashMap<(u64, String), (u64, ElementRef)>> = RefCell::default();
    static NEXT_ROW: Cell<u64> = const { Cell::new(0) };
    static FOCUSED: Cell<u64> = const { Cell::new(0) };
    static INCOMING: RefCell<Vec<std::time::Instant>> = const { RefCell::new(Vec::new()) };
    static PENDING_LINKS: RefCell<Vec<(Vec<String>, usize)>> = const { RefCell::new(Vec::new()) };
    static LAUNCH_ARGS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static PENDING_MODE: Cell<Option<fn(&mut Browser)>> = const { Cell::new(None) };
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Panel {
    None,
    Snippets,
    Shield,
    Settings,
    Library,
    History,
    Downloads,
    Tab,
    PageCapture,
    PageMore,
    Space,
    NewSpace,
    Memory,
    ReadingList,
    Archived,
    Qr,
    Share,
    Address,
    Shortcuts,
    Import,
    Setup,
    Folder(store::Id),
    Bookmarks(Option<store::Id>),
    Group(store::Id),
    Sidebar,
    Organize,
    Card(Option<store::Id>),
    SpaceMenu(crate::browser::profiles::SpaceKey),
    Chats,
    SidebarBookmarks,
    /// The footer's profile menu; `None` for a private space's profile.
    Profile(Option<store::Id>),
    Toolbar,
    ShieldLevel,
    PageHistory,
    QuickLink(Option<usize>),
    QuickLinkMenu(usize),
    Notes,
    SnippetList,
    Easels,
}

#[derive(Clone, Copy)]
pub struct Ui {
    window: u64,
    chat: tarn_nsh_shared::assistant::Chat,
    calendar: tarn_nsh_shared::calendar::Calendar,
    live: tarn_nsh_shared::easels::LiveClips,
    assistant: Signal<bool>,
    snap: Signal<Snapshot>,
    /// The tabs and tiles changes added to the space on screen, which come in moving once.
    arrived: motion::Arrivals<store::Id>,
    /// Closed tabs' rows sweeping off where they stood, in the sidebar's loose list and in the strip.
    leaving: motion::Ghosts<snapshot::Row>,
    strip_leaving: motion::Ghosts<snapshot::Row>,
    /// The pointer is over the tab list or the strip, where rows close up at once so the next close
    /// button is where the last one was; `rested` is the row now under it, which shows its button.
    over_tabs: Stored<bool>,
    rested: Signal<Option<TabKey>>,
    slide: motion::Slide,
    swipe_offset: AnimatedValue,
    panes: motion::PaneMotion<TabKey>,
    icons: Signal<crate::browser::icons::SiteIcons>,
    panel: Signal<Panel>,
    rev: Signal<u64>,
    sidebar: Signal<bool>,
    floated: Stored<bool>,
    address: Signal<String>,
    typed: Signal<String>,
    completed: Signal<Option<(String, String)>>,
    editing: Signal<bool>,
    new_tab_card: Signal<bool>,
    command: Signal<String>,
    suggest: Signal<Vec<(String, String)>>,
    tabs: Signal<Vec<crate::browser::links::TabRow>>,
    /// The empty command bar's rows (`tools::sections`).
    sections: Signal<Vec<tools::SectionRow>>,
    /// The actions page of a command bar row, shown instead of the list.
    actions: Signal<Option<actions::Page>>,
    /// The command bar field's selection (UTF-16 units), so Right at its end opens a row's actions.
    selection: Signal<(u32, u32)>,
    /// Enter met an address Tarn does not open: how often (each shakes the field), and under
    /// Reduce Motion whether the note says so instead.
    shakes: Signal<u64>,
    invalid: Signal<bool>,
    pasteable: Signal<bool>,
    finding: Signal<bool>,
    find: Signal<String>,
    address_ref: ElementRef,
    command_ref: ElementRef,
    find_ref: ElementRef,
    answers: Answers,
    peek_answers: Answers,
    find_tabs: Signal<bool>,
    css: Signal<Option<String>>,
    site_more: Signal<bool>,
    /// The host `css` was read for; the field follows the page to another host.
    css_host: Signal<String>,
    css_error: Signal<Option<String>>,
    script: Signal<Option<String>>,
    script_error: Signal<Option<String>>,
    qr: Signal<Option<(Vec<Vec<bool>>, String)>>,
    /// The back or forward list a long press on Back or Forward asked a tab for, shown once.
    page_history: Signal<Option<(TabKey, bool, browser_core::page_history::List)>>,
    keys_rev: Signal<u64>,
    shortcut_edit: Signal<Option<crate::shortcuts::Action>>,
    shortcut_text: Signal<String>,
    shortcut_error: Signal<Option<String>>,
    card_back: Signal<bool>,
    card_shown: Signal<bool>,
    ticked: Signal<Option<&'static str>>,
    reader_size: Signal<usize>,
    reader_width: Signal<usize>,
    reader_speed: Signal<usize>,
    speaking: Signal<bool>,
    /// Where Read Aloud stopped while it is paused.
    speech_paused: Signal<Option<(TabKey, usize)>>,
    toast_timer: Signal<u64>,
    toast_clock: Signal<Option<browser_core::toast::Countdown>>,
    pointer: tarn_nsh_shared::request::Pointer,
    confirmations: tarn_nsh_shared::confirm::Confirmations,
    toast_hovered: Signal<bool>,
    reloaded: Signal<u64>,
    settings_pane: Signal<tarn_nsh_shared::panes::Pane>,
    settings_folds: Signal<Vec<tarn_nsh_shared::panes::Fold>>,
    /// The settings search result shown now, which Up and Down move from.
    settings_hit: Signal<Option<tarn_nsh_shared::panes::Hit>>,
    /// The fold settings search opened, closed again when search moves on.
    settings_search_fold: Signal<Option<tarn_nsh_shared::panes::Fold>>,
    /// A search result was opened, so the rebuilt settings search field takes the focus back.
    settings_refocus: Signal<bool>,
    ext_popup: Signal<Option<(store::Id, String, u64, engine::tarn_ext::PageKind)>>,
    /// The extension side panel docked beside the sidebar: profile, install and page.
    ext_side: Signal<Option<(store::Id, String, u64)>>,
    remember: Signal<bool>,
    /// The suggestion row the arrow keys chose; 0 is what was typed.
    picked: Signal<usize>,
    /// The address history of the profile it was read for.
    history: Signal<(Option<Profile>, Rc<Vec<store::HistoryEntry>>)>,
    /// The tab the Tab panel is about; `None` is the active one.
    tab_menu: Signal<Option<TabKey>>,
    confirm: Signal<Option<String>>,
    /// The name field of the space or folder panel; empty until it shows the current name.
    rename: Signal<String>,
    /// What `rename` names, so a panel that changes target starts from the new name.
    rename_for: Signal<String>,
    mark_query: Signal<String>,
    mark_edit: Signal<Option<library::MarkEdit>>,
    library_query: Signal<String>,
    library_focus: Signal<Option<library::Focused>>,
    /// The Library's Memory count, which `sample` keeps current while the rest of the panel stays.
    memory_used: Signal<Option<String>>,
    /// The emoji field of the folder panel and the folder it belongs to.
    emoji: Signal<String>,
    emoji_for: Signal<String>,
    /// The address field of the folder panel's Make Live Folder.
    live_source: Signal<String>,
    space_draft: Signal<Option<browser_core::space_card::SpaceDraft>>,
    open: Signal<bool>,
    /// The page area's size, which places the panes of a split.
    area: Signal<(f32, f32)>,
    /// The tab whose row or pane header is being dragged, and what dropping it now does where.
    dragging: Signal<Option<TabKey>>,
    /// The sidebar row that holds the keyboard focus.
    row_focus: Signal<Option<String>>,
    split_drop: Signal<Option<(TabKey, &'static str)>>,
    /// Over the page outside a split, whether a dragged tab would join it on the left.
    page_drop: Signal<Option<bool>>,
    tear_hint: Signal<Option<&'static str>>,
    /// Pictures of the recent-tab switcher's pages, by tab, while it is open.
    switcher_shots: Signal<HashMap<TabKey, String>>,
    /// The sidebar bookmark being dragged, and the row and place it would drop on.
    mark_drag: Signal<Option<store::Id>>,
    mark_drop: Signal<Option<(store::Id, browser_core::bookmarks::Place)>>,
    size: Signal<(f32, f32)>,
    resizing: Signal<Option<browser_core::split::Divider>>,
    floating: Signal<peek::Floating>,
    hover_card: Signal<peek::HoverCard>,
    page_overlay: Signal<Option<tarn_nsh_shared::page_overlay::Overlay>>,
    form: Signal<profiles::Form>,
    card_name: Signal<String>,
    card_space: Signal<String>,
    import: Signal<import::State>,
    setup: Signal<Option<onboarding::Setup>>,
    /// The sidebar's Chats section is unfolded.
    chats_open: Signal<bool>,
    root: Owner,
}

pub fn act(ui: Ui, f: impl FnOnce(&mut Browser)) {
    let mut f = Some(f);
    act_dyn(ui, &mut |b| f.take().into_iter().for_each(|f| f(b)), true);
}

/// `act` for timers and page events: the open panel is rebuilt only when what it shows may have changed.
fn act_quietly(ui: Ui, f: impl FnOnce(&mut Browser)) {
    let mut f = Some(f);
    act_dyn(ui, &mut |b| f.take().into_iter().for_each(|f| f(b)), false);
}

fn act_dyn(ui: Ui, f: &mut dyn FnMut(&mut Browser), rebuild: bool) {
    let _span = engine::startup::span("update");
    let shown = ui.panel.get_untracked() == Panel::None && !ui.editing.get_untracked();
    let overlay = ui.panel.get_untracked() != Panel::None || ui.ext_popup.with_untracked(Option::is_some) || ui.find_tabs.get_untracked();
    let (address, find) = (ui.editing.get_untracked(), ui.finding.get_untracked());
    let find_text = find.then(|| ui.find.get_untracked()).filter(|t| !t.is_empty());
    let done = BROWSERS.with_borrow_mut(|windows| {
        let elsewhere = live_elsewhere(windows, ui.window);
        let opened = windows.iter().filter(|(window, _)| **window != ui.window).flat_map(|(_, b)| b.opened_files()).collect();
        let b = windows.get_mut(&ui.window)?;
        b.elsewhere = elsewhere;
        b.opened_elsewhere = opened;
        let backing = b.themes.window;
        let (before, on_screen) = (b.model.active, browser_core::split::on_screen(b.shown_split(), b.model.active));
        let tabs = |b: &Browser| (b.model.current_space().map(|s| (s.private, s.space.id)), b.model.tabs.iter().map(|t| t.id).collect::<Vec<_>>());
        let known = tabs(b);
        f(b);
        if let Some(text) = find_text.as_deref().filter(|_| b.model.active != before) {
            b.outbox.extend(before.map(|prev| (prev, "clearFind", serde_json::Value::Null)));
            b.clear_find();
            b.find_typed(text);
            b.find_after_load = b.model.active.filter(|k| b.pages.get(k).is_none_or(|p| p.loading));
        }
        match find_text.as_deref() {
            None => b.find_after_load = None,
            Some(text) => {
                if b.find_after_load.is_some_and(|k| b.model.active == Some(k) && b.pages.get(&k).is_some_and(|p| !p.loading)) {
                    b.find_after_load = None;
                    b.clear_find();
                    b.find_typed(text);
                }
            }
        }
        let to_screen = browser_core::split::on_screen(b.shown_split(), b.model.active);
        let panes_move = browser_core::split::follows(&on_screen, &to_screen).then_some((on_screen, to_screen));
        b.model.seen();
        b.model.loose_first = b.tab_placement == TabPlacement::Side;
        b.settle_media(before);
        b.keep_page_fullscreen(overlay, address, find);
        let moved = b.model.active.filter(|k| b.elsewhere.contains(k));
        let forgotten = std::mem::take(&mut b.forgotten);
        let groups = std::mem::take(&mut b.forgotten_groups);
        let regrouped = b.regrouped_space.take();
        let start_field = std::mem::take(&mut b.start_field);
        let shown = shown
            && !b.switcher.as_ref().is_some_and(|s| s.shown)
            && b.reader.as_ref().is_none_or(|r| b.model.active != Some(r.key))
            && b.active_json().is_none()
            && b.active_source().is_none();
        b.heavy_shown = b.heavy_tabs();
        let snap = snapshot::snapshot_with(b, shown, &b.heavy_shown);
        let now = tabs(b);
        ui.arrived.note((known.0, &known.1), (now.0, &now.1));
        let gone = (known.0 == now.0).then(|| motion::arrived((now.0, &now.1), (known.0, &known.1)));
        if ui.snap.with_untracked(|s| s.notice != snap.notice || s.prompt != snap.prompt || s.error != snap.error) {
            b.settle_downloads();
        }
        let done = (
            ui.icons.with_untracked(|i| b.site_icons(i)),
            std::mem::take(&mut b.outbox),
            std::mem::take(&mut b.released),
            std::mem::take(&mut b.retired),
            std::mem::take(&mut b.cancelled_downloads),
            std::mem::take(&mut b.kept_downloads),
            snap,
            moved,
            forgotten,
            b.window_request.take(),
        );
        let pages = (std::mem::take(&mut b.assistant_pages), b.peek_summary.take());
        let rebacked = b.themes.window != backing;
        for (_, other) in windows.iter_mut().filter(|(w, _)| **w != ui.window) {
            groups.iter().for_each(|(private, id)| other.model.closed_tabs.forget_group(*private, *id));
        }
        Some((done, regrouped, pages, panes_move, gone, rebacked, start_field))
    });
    let Some(((icons, commands, released, retired, cancelled, kept, snap, moved, forgotten, mode), regrouped, pages, panes_move, gone, rebacked, start_field)) =
        done
    else {
        return;
    };
    if rebacked {
        match_backing(ui);
    }
    if let Some(mode) = mode
        && let Some(here) = WINDOW_REFS.with_borrow(|refs| refs.get(&ui.window).cloned())
    {
        here.set_mode(mode);
    }
    let rebuild = rebuild
        || ui.snap.with_untracked(|s| *s != snap)
        || match ui.panel.get_untracked() {
            Panel::Memory | Panel::Downloads => true,
            Panel::Settings => ui.settings_pane.get_untracked() == tarn_nsh_shared::panes::Pane::Profile,
            _ => false,
        };
    if let Some((from, to)) = panes_move
        && ui.resizing.with_untracked(Option::is_none)
    {
        ui.panes.start(from, to);
    }
    note_leaving(ui, gone);
    ui.snap.set(snap);
    ui.chat.sync(assistant::Host(ui));
    let (pages, summary) = pages;
    if !pages.is_empty() {
        assistant::attach(ui, pages);
    }
    if let Some((origin, pill)) = summary {
        assistant::summarise(ui, origin, pill);
    }
    if let Some(icons) = icons {
        ui.icons.set(icons);
    }
    if !(released.is_empty() && cancelled.is_empty() && kept.is_empty()) {
        drop(run_on_main_thread(move || {
            released.iter().for_each(webview::session::release);
            cancelled.iter().for_each(|id| webview::session::cancel(id));
            kept.iter().for_each(|(id, keep)| webview::session::keep(id, *keep));
        }));
    }
    if !retired.is_empty() {
        Owner::detached().run(|| drop(set_timeout(RETIRE_DELAY, || crate::data::empty_retired(&crate::data::root(), &core().disk))));
    }
    tools::expire_toast(ui);
    send_commands(ui, commands);
    if rebuild {
        ui.rev.update(|r| *r += 1);
    }
    if start_field {
        new_tab(ui);
    }
    for other in WINDOWS.with_borrow(Vec::clone).into_iter().filter(|o| o.window != ui.window) {
        if let Some(key) = moved
            && read(other, |b| b.model.lifecycle.live().any(|k| k == key)) == Some(true)
        {
            act_dyn(other, &mut |b| b.give_up(key), true);
        }
        let shows = |b: &Browser| regrouped.is_some() && b.model.current_space().map(|s| (s.private, s.space.id)) == regrouped;
        if read(other, |b| shows(b) || forgotten.iter().any(|k| b.model.tab(*k).is_some() || b.pages.contains_key(k))) == Some(true) {
            act_dyn(other, &mut Browser::sync_shared, true);
        }
    }
}

fn send_commands(ui: Ui, commands: Vec<(TabKey, &'static str, serde_json::Value)>) {
    for (key, name, args) in commands {
        if let Some(r) = REFS.with_borrow(|refs| refs.get(&(ui.window, key)).map(|(_, r)| *r)) {
            r.command(name, args);
        }
    }
}

fn ping(ui: Ui) {
    let active = untracked(lifecycle) == nsh_core::platform::Lifecycle::Active;
    let sent = BROWSERS.with_borrow_mut(|windows| {
        let b = windows.get_mut(&ui.window)?;
        b.ping_page(std::time::Instant::now(), active, crate::webview::input_idle());
        Some((std::mem::take(&mut b.outbox), b.hung()))
    });
    let Some((commands, hung)) = sent else { return };
    send_commands(ui, commands);
    if ui.snap.with_untracked(|s| s.hung) != hung {
        act_quietly(ui, |_| {});
    }
}

fn pong(ui: Ui, key: TabKey, data: &serde_json::Value) {
    let hung = BROWSERS.with_borrow_mut(|windows| {
        let b = windows.get_mut(&ui.window)?;
        b.on_event(key, "pong", data);
        Some(b.hung())
    });
    if hung.is_some_and(|hung| ui.snap.with_untracked(|s| s.hung) != hung) {
        act_quietly(ui, |_| {});
    }
}

fn sample(ui: Ui) {
    let sampled = BROWSERS.with_borrow_mut(|windows| {
        let b = windows.get_mut(&ui.window)?;
        b.sample_processes();
        let slept = b.expire_keeps(std::time::Instant::now());
        let heavy = b.heavy_tabs();
        let changed = slept || heavy != b.heavy_shown;
        b.heavy_shown = heavy;
        let used = browser_core::library::Counts { memory: b.memory_used(), ..Default::default() }.label(browser_core::library::Shelf::Memory);
        Some((changed, used))
    });
    let Some((changed, used)) = sampled else { return };
    ui.memory_used.set(used);
    if changed || ui.panel.get_untracked() == Panel::Memory {
        act_quietly(ui, |_| {});
    }
}

/// Drops every window's assistant chat (a profile was deleted or reset).
fn forget_chats() {
    tarn_nsh_shared::assistant::forget_chats();
    WINDOWS.with_borrow(Vec::clone).into_iter().for_each(|w| w.chat.close());
}

fn sync_others(ui: Ui) {
    for other in WINDOWS.with_borrow(Vec::clone).into_iter().filter(|o| o.window != ui.window) {
        act(other, Browser::sync_shared);
    }
}

fn live_elsewhere(windows: &HashMap<u64, Browser>, here: u64) -> HashSet<TabKey> {
    windows.iter().filter(|(window, _)| **window != here).flat_map(|(_, b)| b.model.lifecycle.live()).collect()
}

pub fn read<R>(ui: Ui, f: impl FnOnce(&Browser) -> R) -> Option<R> {
    BROWSERS.with_borrow(|windows| windows.get(&ui.window).map(f))
}

pub fn show(ui: Ui, panel: Panel) {
    let next = if ui.panel.get_untracked() == panel { Panel::None } else { panel };
    if next != Panel::None {
        deck::close(ui);
    }
    ui.css.set(None);
    ui.css_error.set(None);
    ui.script.set(None);
    ui.script_error.set(None);
    ui.shortcut_edit.set(None);
    ui.confirm.set(None);
    ui.rename.set(String::new());
    ui.rename_for.set(String::new());
    ui.mark_query.set(String::new());
    ui.mark_edit.set(None);
    ui.library_query.set(String::new());
    ui.library_focus.set(None);
    ui.settings_hit.set(None);
    ui.settings_search_fold.set(None);
    ui.emoji_for.set(String::new());
    ui.live_source.set(String::new());
    ui.space_draft.set(None);
    ui.panel.set(next);
    act(ui, move |b| {
        if next == Panel::Downloads {
            b.settle_downloads();
        }
    });
    if next == Panel::Downloads {
        panels::refresh_screenshots(ui);
    }
}

fn tab_menu(ui: Ui, key: TabKey) {
    ui.tab_menu.set(Some(key));
    if ui.panel.get_untracked() == Panel::Tab {
        act(ui, |_| {});
    } else {
        show(ui, Panel::Tab);
    }
}

pub(super) fn confirmed(ui: Ui, id: String, name: &'static str, run: impl Fn() + Clone + 'static) -> AnyElement {
    dynamic(move || {
        let (id, run) = (id.clone(), run.clone());
        if ui.confirm.with(|c| c.as_deref() == Some(id.as_str())) {
            let confirm = controls::accent_pill(format!("Confirm {name}"), move || {
                ui.confirm.set(None);
                run();
            });
            view().flex_row().items_center().gap_2().child(confirm).child(pill("Cancel", move || ui.confirm.set(None))).into_element()
        } else {
            pill(name, move || ui.confirm.set(Some(id.clone()))).into_element()
        }
    })
}

/// `name`, then once pressed the history ranges to clear, each of which clears at once, and Cancel.
pub(super) fn clear_history_choice(ui: Ui, name: &'static str) -> AnyElement {
    use browser_core::library::HistoryRange;
    dynamic(move || {
        if ui.confirm.with(|c| c.as_deref() == Some("history")) {
            let ranges = HistoryRange::ALL.map(|range| {
                controls::accent_pill(format!("Clear {}", range.label()), move || {
                    ui.confirm.set(None);
                    clear_history(ui, range);
                })
            });
            view().flex_row().flex_wrap().items_center().gap_2().children(ranges).child(pill("Cancel", move || ui.confirm.set(None))).into_element()
        } else {
            pill(name, move || ui.confirm.set(Some("history".to_owned()))).into_element()
        }
    })
}

/// Sets the profile's Shield level; Lockdown, which deletes the profile's website data, waits for
/// `lockdown_confirm`.
pub(super) fn pick_level(ui: Ui, level: shield::ShieldLevel) {
    if read(ui, |b| b.shield_wipes_data(level)) == Some(true) {
        ui.confirm.set(Some("lockdown".to_owned()));
        return act(ui, |_| {});
    }
    act(ui, move |b| b.set_default_level(level));
}

/// The question `pick_level` asks before Lockdown.
pub(super) fn lockdown_confirm(ui: Ui) -> AnyElement {
    dynamic(move || {
        ui.confirm.with(|c| c.as_deref() == Some("lockdown")).then(|| {
            let apply = move || {
                ui.confirm.set(None);
                act(ui, |b| b.set_default_level(shield::ShieldLevel::Lockdown));
            };
            view().flex_col().gap_2().child(small(browser_core::profiles::LOCKDOWN_WIPE)).child(
                view().flex_row().gap_2().child(controls::accent_pill("Use Lockdown", apply)).child(pill("Cancel", move || {
                    ui.confirm.set(None);
                    onboarding::sync_shield(ui);
                })),
            )
        })
    })
}

/// Removes one address from the history and from the cached rows.
pub(super) fn remove_history(ui: Ui, url: String) {
    act(ui, |b| b.remove_history_url(&url));
    ui.history.set(Default::default());
}

fn act_moving(ui: Ui, f: impl FnOnce(&mut Browser)) {
    animate_next(POP);
    act(ui, f);
}

fn new_tab(ui: Ui) {
    open_new_tab(ui, read(ui, Browser::new_tab_reuses).unwrap_or(false));
}

/// Opens the new-tab card or a new tab, or with `reuse` the current blank tab's address field.
fn open_new_tab(ui: Ui, reuse: bool) {
    ui.panel.set(Panel::None);
    if !read(ui, |b| b.pref(browser_core::prefs::NEW_TAB_START_PAGE)).unwrap_or(true) {
        if ui.find_tabs.get_untracked() {
            tools::close_find_tabs(ui);
        }
        open_palette(ui);
        ui.address.set(String::new());
        ui.typed.set(String::new());
        ui.completed.set(None);
        ui.picked.set(0);
        ui.suggest.set(Vec::new());
        fill_sections(ui);
        ui.new_tab_card.set(!reuse);
        return;
    }
    if !reuse {
        animate_next(POP);
        act(ui, |b| {
            b.new_tab(START_URL);
        });
    }
    ui.command.set(String::new());
    ui.command_ref.focus();
}

fn open_file(ui: Ui) {
    let dialog = nsh_core::file_dialog::FileDialog::new().button_label("Open");
    ui.root.run(|| {
        drop(spawn(async move {
            let path = match dialog.open_file().await {
                Ok(path) => path,
                Err(_) => return act(ui, |b| b.show_toast("The file dialog could not open", None)),
            };
            let Some(url) = path.as_deref().and_then(browser_core::open_file::url_for) else { return };
            animate_next(POP);
            ui.panel.set(Panel::None);
            act(ui, |b| {
                b.open_file(&url);
            });
        }))
    });
}

fn web_views(ui: Ui) -> View {
    view()
        .relative()
        .on_layout(move |b: &Bounds<Points>| ui.area.set((b.size.width.0, b.size.height.0)))
        .on_mouse_move(move |e: &MouseEvent| split::pointer_moved(ui, e))
        .on_mouse_up(move |_: &MouseEvent| split::released(ui))
        .on_mouse_leave(move |e: &MouseEvent| split::left_page(ui, e))
        .child(split::layer(ui))
        .child(each(
            move || ui.snap.with(|s| s.views.clone()),
            |v| (v.key, v.born),
            move |item, _| {
                let (key, born) = item.with_untracked(|v| (v.key, v.born));
                let web = element_ref();
                REFS.with_borrow_mut(|refs| refs.insert((ui.window, key), (born, web)));
                cleanup(move || {
                    REFS.with_borrow_mut(|refs| {
                        if refs.get(&(ui.window, key)).is_some_and(|(b, _)| *b == born) {
                            refs.remove(&(ui.window, key));
                        }
                    });
                });
                let rect = move || item.with(|v| split::view_rect(ui, key, v.active, v.pane));
                native(webview::NAME)
                    .prop("tab", JsonValue::from(crate::snapshot::view_tab(key)))
                    .prop("extensions", JsonValue::from(item.with_untracked(|v| v.extensions)))
                    .prop("profile", move || JsonValue::from(item.with(|v| v.profile.clone())))
                    .prop("level", move || JsonValue::from(item.with(|v| v.level.clone())))
                    .prop("levels", move || item.with(|v| v.levels.clone()))
                    .prop("lists", move || JsonValue::from(item.with(|v| v.lists.clone())))
                    .prop("youtube", move || JsonValue::from(item.with(|v| v.youtube)))
                    .prop("filtered", move || JsonValue::from(item.with(|v| v.filtered)))
                    .prop("blocking", move || item.with(|v| v.blocking.clone()))
                    .prop("styles", move || item.with(|v| v.styles.clone()))
                    .prop("themeStyles", move || item.with(|v| v.theme_styles.clone()))
                    .prop("siteScripts", move || item.with(|v| v.site_scripts.clone()))
                    .prop("zaps", move || item.with(|v| v.zaps.clone()))
                    .prop("burstsOf", move || JsonValue::from(item.with(|v| v.opener.clone())))
                    .prop("sortDownloads", move || JsonValue::from(item.with(|v| v.sort_downloads)))
                    .prop("muted", move || JsonValue::from(item.with(|v| v.muted)))
                    .prop("gestures", move || JsonValue::from(item.with(|v| v.gestures)))
                    .prop("assistantMenu", move || item.with(|v| v.assistant.clone()))
                    .prop("extensionMenu", move || item.with(|v| v.extension_menu.clone()))
                    .prop("agentSites", move || item.with(|v| v.agent_sites.clone()))
                    .prop("inspectable", move || JsonValue::from(item.with(|v| v.inspectable)))
                    .prop("load", move || {
                        item.with(|v| v.load.as_ref().map_or(JsonValue::Null, |(u, s)| json!({ "url": u, "seq": s, "link": v.link, "file": v.file })))
                    })
                    // Hidden under the deck, as on macOS, so the page lets go of the keyboard.
                    .prop("active", move || JsonValue::from(item.with(|v| v.active) && ui.snap.with(|s| s.deck.is_none())))
                    .on_native_event(move |event: &NativeEvent| {
                        if &*event.name == browser_core::extensions::STORE_EVENT {
                            extensions::store_link(ui, key, event.data["id"].as_str().unwrap_or_default());
                        }
                        if &*event.name == "iconData" {
                            return icon_data(ui, key, event.data.clone());
                        }
                        if &*event.name == "snapshotRect" {
                            return capture::shown(ui, key, &event.data);
                        }
                        if &*event.name == "snapshot" {
                            if !agent::shot(ui, &event.data) {
                                peek::shot(ui, key, &event.data["png"]);
                                switcher::shot(ui, key, &event.data["png"]);
                            }
                            return;
                        }
                        if &*event.name == "agentAnswer" {
                            return agent::answered(ui, &event.data);
                        }
                        if &*event.name == "agentHeld" {
                            return agent::held_navigation(ui, key, &event.data);
                        }
                        if &*event.name == "pong" {
                            return pong(ui, key, &event.data);
                        }
                        if &*event.name == browser_core::page_history::LIST {
                            return page_history::answered(ui, key, &event.data);
                        }
                        if &*event.name == "jsonText" {
                            return devtools::json_text(ui, key, event.data.clone());
                        }
                        if &*event.name == browser_core::gesture::PINCH_EVENT {
                            if read(ui, |b| b.pinch_summarises(key, &event.data)) == Some(true) {
                                assistant::summarise_page(ui);
                            }
                            return;
                        }
                        if &*event.name == "insertSnippet" {
                            if read(ui, |b| b.model.active == Some(key)) == Some(true) {
                                tools::run(ui, tools::Command::InsertSnippet);
                            }
                            return;
                        }
                        if &*event.name != "pressed" || read(ui, |b| b.in_split(key) && b.model.active != Some(key)) == Some(true) {
                            act_quietly(ui, |b| b.on_event(key, &event.name, &event.data));
                        }
                    })
                    .element_ref(&web)
                    .absolute()
                    .opacity(move || ui.panes.alpha(key))
                    .left(move || px(rect().0))
                    .top(move || px(rect().1))
                    .w(move || px(rect().2))
                    .h(move || px(rect().3))
            },
        ))
        .child(link_bubble(ui))
        .child(link_peek::layer(ui))
        .child(link_peek::mini_window(ui))
        .child(capture::layer(ui))
}

/// Where `key`'s page is drawn, while it is.
fn page_rect_of(ui: Ui, key: TabKey) -> Option<browser_core::split::Rect> {
    let rect = ui.snap.with(|s| s.views.iter().find(|v| v.key == key).map(|v| split::view_rect(ui, key, v.active, v.pane)))?;
    (rect.2 > 0. && rect.3 > 0.).then_some(rect)
}

/// The address of the link under the pointer at the foot of its page, fading in and out; in a
/// private space it comes and goes at once.
fn link_bubble(ui: Ui) -> AnyElement {
    motion::presence(
        move || ui.snap.with(|s| s.link.clone()).filter(|(key, _)| page_rect_of(ui, *key).is_some()),
        |(key, _)| key.private,
        move |link| {
            let rect = move || page_rect_of(ui, link.with(|l| l.0)).unwrap_or_default();
            let part = move |first: bool| {
                move || {
                    link.with(|(_, link)| {
                        let (origin, rest) = browser_core::link_status::split(link);
                        SharedString::from(if first { origin } else { rest }.to_owned())
                    })
                }
            };
            view()
                .absolute()
                .left(move || px(rect().0 + 4.))
                .top(move || px(rect().1 + rect().3 - 28.))
                .h(px(24.))
                .max_w(move || px((rect().2 - 8.).max(0.)))
                .px(px(8.))
                .flex_row()
                .items_center()
                .rounded(move || px(Theme::radius_row()))
                .bg(Theme::surface)
                .border_1()
                .border_color(Theme::surface_edge)
                .pointer_events(nsh_core::PointerEvents::None)
                .child(view().flex_row().justify_end().overflow_hidden().min_w(px(0.)).flex_shrink(1.).child(small(part(true)).flex_shrink(0.)))
                .child(small(part(false)).flex_shrink(1000.).truncate())
        },
    )
}

pub fn site_tile(ui: Ui, host: &str, size: f32) -> View {
    let host = host.to_owned();
    view()
        .w(px(size))
        .h(px(size))
        .flex_none()
        .child(dynamic(move || tarn_nsh_shared::controls::site_tile(ui.icons.with(|i| i.find(&host)).map(|icon| icon.to_string()), &host, size).into_element()))
}

pub(crate) fn host_of(url: &str) -> String {
    url::Url::parse(url).ok().and_then(|u| u.host_str().map(str::to_owned)).unwrap_or_default()
}

fn tiles(ui: Ui) -> View {
    let side = browser_core::tabs::tile_grid(LIST_WIDTH, TILE_SPACING).1;
    let look = computed(move || ui.snap.with(|s| (s.tiles.len(), s.tile_shape, s.dim)));
    let width = move || {
        let (count, shape, _) = look.get();
        px(browser_core::tabs::tile_row_sized(LIST_WIDTH, TILE_SPACING, count, shape.min_width()).1)
    };
    let border = 2.;
    let height = move || look.get().1.height(side) - border;
    let radius = move || px(if look.get().1 == browser_core::prefs::TileShape::Compact { Theme::radius_row() } else { Theme::radius_tile() });
    view().flex_row().flex_wrap().gap(px(TILE_SPACING)).mb_1().child(each(
        move || ui.snap.with(|s| s.tiles.clone()),
        |r| r.id(),
        move |item, _| {
            let RowKind::Tab(key) = item.with_untracked(|r| r.kind.clone()) else { return view().into_element() };
            let active = move || item.with(|r| r.active);
            let tile = row(move || Some(SharedString::from(item.with(|r| r.label.clone()))), move || act(ui, |b| b.activate(key)))
                .h(move || px(height()))
                .px_0()
                .justify_center()
                .rounded(radius)
                .style_with(move |s| if Theme::liquid().is_some() { s.bg(Theme::clear()) } else { tarn_nsh_shared::sidebar::tile_depth(s, active()) })
                .child(view().absolute().inset_0().rounded(radius).glass(move || Some(if active() { Theme::lifted() } else { Theme::surface() }), active))
                .child(dynamic(move || {
                    let host = item.with(|r| r.host.clone());
                    let glyph = look.get().1.glyph();
                    site_tile(ui, &host, glyph).opacity(move || if item.with(|r| r.asleep) && look.get().2 { 0.4_f32 } else { 1. }).into_element()
                }));
            let tile = keyboard_row(ui, item.with_untracked(snapshot::Row::id), tile);
            let rise = if ui.arrived.take(key.id) { motion::spring_in(MotionChannel::TranslateY, motion::TILE_RISE) } else { motion() };
            view()
                .bind_motion(&rise)
                .w(width)
                .rounded(radius)
                .on_mouse_enter(move |e: &MouseEvent| peek::hover_row(ui, key, true, e.page_position.y.0))
                .on_mouse_leave(move |_: &MouseEvent| peek::hover_row(ui, key, false, 0.))
                .on_context_menu(move |_: &ContextMenuEvent| tab_menu(ui, key))
                .child(tile)
                .into_element()
        },
    ))
}

fn in_pinned_section(r: &snapshot::Row) -> bool {
    r.pinned || r.depth > 0 || matches!(r.kind, RowKind::Folder(_))
}

/// The sidebar's rows that take the keyboard focus, top to bottom.
fn keyboard_order(s: &Snapshot) -> Vec<String> {
    fn push(r: &snapshot::Row, out: &mut Vec<String>) {
        if !matches!(r.kind, RowKind::Split(_)) {
            out.push(r.id());
        }
        r.panes.iter().for_each(|p| push(p, out));
    }
    let mut out: Vec<String> = s.tiles.iter().map(snapshot::Row::id).collect();
    if let Some(chats) = &s.chats {
        out.push("chats".to_owned());
        out.extend(chats.iter().map(|c| format!("chat-{}", c.id)));
    }
    if let Some(marks) = &s.bookmarks {
        out.push("bookmarks".to_owned());
        out.extend(marks.iter().enumerate().map(|(ix, row)| chrome::bookmark_key(ix, row)));
    }
    s.rows.iter().filter(|r| in_pinned_section(r)).for_each(|r| push(r, &mut out));
    out.push("tidy".to_owned());
    s.rows.iter().filter(|r| !in_pinned_section(r)).for_each(|r| push(r, &mut out));
    out
}

/// Lets Up and Down move the keyboard focus from this sidebar row to its neighbour; Return
/// presses it and Shift+F10 opens its menu (NSH does both for a focused row).
fn keyboard_row(ui: Ui, id: String, row: nsh_base::ButtonElement) -> nsh_base::ButtonElement {
    let (r, token) = (element_ref(), NEXT_ROW.replace(NEXT_ROW.get() + 1));
    ROW_REFS.with_borrow_mut(|refs| refs.insert((ui.window, id.clone()), (token, r)));
    let (gone, focused, blurred) = (id.clone(), id.clone(), id);
    cleanup(move || {
        ROW_REFS.with_borrow_mut(|refs| {
            if refs.get(&(ui.window, gone.clone())).is_some_and(|(t, _)| *t == token) {
                refs.remove(&(ui.window, gone.clone()));
            }
        })
    });
    r.on_focus_in(move || {
        ui.row_focus.try_set(Some(focused.clone()));
    });
    // Cleared after the focus settles: clearing it between leaving one row and entering the next
    // would let the windowed list drop the row the focus is moving to.
    r.on_focus_out(move || {
        let blurred = blurred.clone();
        ui.root.run(|| {
            drop(set_timeout(std::time::Duration::ZERO, move || {
                if ui.row_focus.try_get().flatten().as_ref() == Some(&blurred) {
                    ui.row_focus.try_set(None);
                }
            }))
        });
    });
    row.element_ref(&r)
}

fn move_row_focus(ui: Ui, down: bool) {
    let Some(current) = ui.row_focus.get_untracked() else { return };
    let order = ui.snap.with_untracked(keyboard_order);
    let Some(ix) = order.iter().position(|id| *id == current) else { return };
    // Rows not drawn, such as folded chats, are passed over.
    let drawn = |id: &String| ROW_REFS.with_borrow(|refs| refs.get(&(ui.window, id.clone())).cloned());
    let next = if down { order[ix + 1..].iter().find_map(drawn) } else { order[..ix].iter().rev().find_map(drawn) };
    if let Some((_, r)) = next {
        r.focus();
    }
}

fn loose_rows(s: &Snapshot) -> Vec<snapshot::Row> {
    s.rows.iter().filter(|r| !in_pinned_section(r)).cloned().collect()
}

type Left = Vec<(usize, snapshot::Row)>;

/// The rows of `s` that closed tabs leave, in the sidebar's loose list and in the strip; none in a
/// private space, so nothing of a private tab stays on screen once it is gone.
fn left_rows(s: &Snapshot, gone: &[store::Id]) -> (Left, Left) {
    if s.private {
        return Default::default();
    }
    let id = |r: &snapshot::Row| match r.kind {
        RowKind::Tab(key) => Some(key.id),
        _ => None,
    };
    (motion::leaving(&loose_rows(s), gone, id), motion::leaving(&s.strip, gone, id))
}

/// Keeps the rows of tabs that just closed on screen while they sweep off, whatever closed them; the
/// model let them go already. Under the pointer the rows close up at once instead, and a space
/// switch drops them.
fn note_leaving(ui: Ui, gone: Option<Vec<store::Id>>) {
    let Some(gone) = gone else {
        ui.leaving.clear();
        ui.strip_leaving.clear();
        return;
    };
    if gone.is_empty() || ui.over_tabs.get() || motion::reduced() {
        return;
    }
    let (rows, strip) = ui.snap.with_untracked(|s| left_rows(s, &gone));
    ui.leaving.keep(rows);
    ui.strip_leaving.keep(strip);
}

/// A closed tab's row sweeping off where it stood.
fn leaving_row(ui: Ui, row: &snapshot::Row, channel: MotionChannel, distance: f32) -> AnyElement {
    view()
        .flex_row()
        .items_center()
        .gap(px(CLOSE_GAP))
        .h(move || px(Theme::tab_row()))
        .pl(px(10.))
        .pointer_events(nsh_core::PointerEvents::None)
        .bind_motion(&motion::sweep_out(channel, distance))
        .child(site_tile(ui, &row.host, 16.))
        .child(body(row.label.clone()).text_color(Theme::muted()).flex_1().truncate())
        .into_element()
}

/// The row of an `each` item that may be leaving, as the signal the row builders take.
fn shown_row(item: ReadSignal<(bool, snapshot::Row)>) -> ReadSignal<snapshot::Row> {
    let row = signal(item.with_untracked(|(_, r)| r.clone()));
    effect(move || row.set(item.with(|(_, r)| r.clone())));
    row.read_only()
}

/// A sidebar row that may be leaving, or a spacer standing in for rows not built.
#[derive(Clone, PartialEq)]
enum Slot {
    Row(bool, snapshot::Row),
    Gap(usize, f32),
}

const ROW_GAP: f32 = 2.;

/// Whether `f` holds for row `r` or a row inside it: a split's panes, a group's tabs.
fn holds(r: &snapshot::Row, f: &dyn Fn(&snapshot::Row) -> bool) -> bool {
    f(r) || r.panes.iter().any(|p| holds(p, f))
}

/// The loose `rows` built near the part of the list `seen` shows (its top below theirs and its
/// height), the others as spacers of their height, except those `browser_core::sidebar::kept` keeps.
fn slots(rows: &[(bool, snapshot::Row)], cards: &HashMap<store::Id, f32>, dragged: Option<TabKey>, focus: Option<String>, seen: (f32, f32)) -> Vec<Slot> {
    let heights: Vec<f32> = rows
        .iter()
        .map(|(_, r)| match r.kind {
            RowKind::Group(id) => cards.get(&id).copied().unwrap_or(Theme::tab_row()),
            _ => Theme::tab_row(),
        })
        .collect();
    let focused = focus.and_then(|focus| rows.iter().position(|(_, r)| holds(r, &|r| r.id() == focus)));
    let held = |r: &snapshot::Row| matches!(r.kind, RowKind::Group(_)) || holds(r, &|r| r.active || matches!(r.kind, RowKind::Tab(k) if dragged == Some(k)));
    let keep = |ix: usize| browser_core::sidebar::kept(ix, rows.len(), focused, rows[ix].0 || held(&rows[ix].1));
    let mut gaps = 0;
    browser_core::sidebar::spans(&heights, ROW_GAP, browser_core::sidebar::near(seen.0, seen.1), keep)
        .into_iter()
        .map(|span| match span {
            browser_core::sidebar::Span::Row(ix) => Slot::Row(rows[ix].0, rows[ix].1.clone()),
            browser_core::sidebar::Span::Gap(height) => {
                gaps += 1;
                Slot::Gap(gaps, height)
            }
        })
        .collect()
}

/// The section's rows, with its loose tabs' highlights gliding between them. Loose rows away from
/// the part of the list `seen` shows (its scroll offset and height) stand as spacers of their
/// height, except those `browser_core::sidebar::kept` keeps; group cards stay built, so their
/// measured heights place the rows below them.
fn sidebar_rows(ui: Ui, pinned: bool, seen: Signal<(f32, f32)>) -> View {
    let track = motion::Track::new(false);
    let (top, cards) = (signal(0f32), signal(HashMap::<store::Id, f32>::new()));
    let rows = each(
        move || {
            let rows: Vec<snapshot::Row> = ui.snap.with(|s| s.rows.iter().filter(|r| in_pinned_section(r) == pinned).cloned().collect());
            if pinned {
                return rows.into_iter().map(|r| Slot::Row(false, r)).collect::<Vec<_>>();
            }
            let rows = ui.leaving.around(&rows);
            let (scrolled, height) = seen.get();
            cards.with(|cards| slots(&rows, cards, ui.dragging.get(), ui.row_focus.get(), (scrolled - top.get(), height)))
        },
        |slot| match slot {
            Slot::Row(gone, r) => (Some(*gone), r.id()),
            Slot::Gap(n, _) => (None, n.to_string()),
        },
        move |item, _| match item.get_untracked() {
            Slot::Gap(..) => view().flex_none().h(move || px(item.with(|s| if let Slot::Gap(_, h) = s { *h } else { 0. }))).into_element(),
            Slot::Row(true, row) => leaving_row(ui, &row, MotionChannel::TranslateX, -motion::SWEEP * 1.5),
            Slot::Row(false, row) => {
                let shown = signal(row.clone());
                effect(move || {
                    if let Slot::Row(_, r) = item.get() {
                        shown.set(r);
                    }
                });
                let element = list_row(ui, pinned, shown.read_only(), Some(track));
                match row.kind {
                    RowKind::Group(id) if !pinned => {
                        cleanup(move || {
                            if let Some(mut c) = cards.try_get() {
                                c.remove(&id);
                                cards.try_set(c);
                            }
                        });
                        view()
                            .on_layout(move |b: &Bounds<Points>| {
                                if cards.with_untracked(|c| c.get(&id) != Some(&b.size.height.0)) {
                                    cards.update(|c| {
                                        c.insert(id, b.size.height.0);
                                    });
                                }
                            })
                            .child(element)
                            .into_element()
                    }
                    _ => element,
                }
            }
        },
    );
    track.around(Theme::selected, Theme::hover, Theme::radius_row(), vec![rows]).flex_col().gap(px(ROW_GAP)).on_layout(move |b: &Bounds<Points>| {
        if top.get_untracked() != b.origin.y.0 {
            top.set(b.origin.y.0);
        }
    })
}

/// The loose tab row after `key`'s, which a close under the pointer brings to where `key`'s was.
fn next_loose_tab(s: &Snapshot, key: TabKey) -> Option<TabKey> {
    let tabs: Vec<TabKey> = loose_rows(s)
        .iter()
        .filter_map(|r| match r.kind {
            RowKind::Tab(k) => Some(k),
            _ => None,
        })
        .collect();
    tabs.iter().position(|k| *k == key).and_then(|ix| tabs.get(ix + 1).copied())
}

fn list_row(ui: Ui, pinned: bool, item: ReadSignal<snapshot::Row>, track: Option<motion::Track>) -> AnyElement {
    let kind = item.with_untracked(|r| r.kind.clone());
    let top = item.with_untracked(|r| r.depth) == 0;
    match kind {
        RowKind::Tab(key) => tab_row(ui, pinned, key, item, track),
        RowKind::Group(id) => groups::group_card(ui, id, item),
        RowKind::Split(_) => view()
            .flex_row()
            .gap(px(4.))
            .child(each(
                move || item.with(|r| r.panes.clone()),
                |r| r.id(),
                move |pane, _| {
                    let RowKind::Tab(key) = pane.with_untracked(|r| r.kind.clone()) else { return view().into_element() };
                    view().flex_1().min_w(px(0.)).child(tab_row(ui, pinned, key, pane, None)).into_element()
                },
            ))
            .into_element(),
        RowKind::Folder(id) if top => dynamic(move || if ui.snap.with(|s| s.cards) { groups::folder_card(ui, id, item) } else { folder_row(ui, id, item) }),
        RowKind::Folder(id) => folder_row(ui, id, item),
    }
}

fn folder_row(ui: Ui, id: store::Id, item: ReadSignal<snapshot::Row>) -> AnyElement {
    let depth = indent(ui, item);
    let name = move || item.with(|r| r.label.clone());
    view()
        .on_context_menu(move |_: &ContextMenuEvent| show(ui, Panel::Folder(id)))
        .child(
            keyboard_row(ui, item.with_untracked(snapshot::Row::id), row(move || Some(SharedString::from(name())), move || act(ui, |b| b.toggle_folder(id))))
                .h(move || px(Theme::tab_row()))
                .pl(move || px(8. + depth() * 16.))
                .child(view().text_color(Theme::muted()).child(tarn_nsh_shared::motion::chevron(move || item.with(|r| r.open), 12.)))
                .child(view().text_color(Theme::space_label()).child(dynamic(move || folder_icon(&item.with(|r| r.icon.clone())))))
                .child(label(name).font_weight(FontWeight::SEMIBOLD).flex_1().truncate()),
        )
        .into_element()
}

fn folder_icon(stored: &str) -> AnyElement {
    match browser_core::icon::parse(stored) {
        Some(browser_core::icon::Icon::Emoji(emoji)) => body(emoji.to_owned()).into_element(),
        Some(browser_core::icon::Icon::Symbol(name)) => icons::icon(icons::named(name).unwrap_or(icons::FOLDER), 15.).into_element(),
        None => icons::icon(icons::FOLDER, 15.).into_element(),
    }
}

fn indent(ui: Ui, item: ReadSignal<snapshot::Row>) -> impl Fn() -> f32 + Copy {
    move || item.with(|r| r.depth).saturating_sub(ui.snap.with(|s| s.cards) as usize) as f32
}

fn close_or_return(ui: Ui, key: TabKey, item: ReadSignal<snapshot::Row>, rest: bool) -> nsh_base::ButtonElement {
    match item.with(|r| r.drift.clone()) {
        Some(host) => {
            icon_button(icons::MINUS, &format!("Return to {}", browser_core::text::bounded_title(&host)), move || act(ui, |b| b.return_to_pinned(key)))
        }
        None => icon_button(icons::CLOSE, "Close tab", move || {
            let next = rest.then(|| ui.snap.with_untracked(|s| next_loose_tab(s, key))).flatten();
            act(ui, |b| b.close_tab(key));
            if rest {
                ui.rested.set(next);
            }
        }),
    }
}

fn track_id(key: TabKey) -> u64 {
    (key.id as u64) << 1 | u64::from(key.private)
}

fn tab_row(ui: Ui, pinned: bool, key: TabKey, item: ReadSignal<snapshot::Row>, track: Option<motion::Track>) -> AnyElement {
    let depth = indent(ui, item);
    let name = move || item.with(|r| r.label.clone());
    let active = move || item.with(|r| r.active);
    let hovered = signal(false);
    let under = move || hovered.get() || ui.rested.get() == Some(key);
    let slot = element_ref();
    let sweep = if ui.arrived.take(key.id) { motion::spring_in(MotionChannel::TranslateX, -motion::SWEEP) } else { motion() };
    let close = {
        let shown = move || (under() || active()) as u8 as f32;
        view()
            .element_ref(&slot)
            .flex_shrink_0()
            .overflow_hidden()
            .w(move || px(CLOSE_WIDTH * shown()))
            .ml(move || px(-CLOSE_GAP * (1. - shown())))
            .opacity(shown)
            .transition_opacity()
            .child(dynamic(move || close_or_return(ui, key, item, !pinned)))
    };
    let hover = move |on: bool| {
        if !tarn_nsh_shared::motion::reduced() {
            slot.animate_layout(LayoutTransition::new(LayoutCurve::EaseOut, tarn_nsh_shared::motion::FADE.as_secs_f32() * 1000.));
        }
        if ui.rested.with_untracked(Option::is_some) {
            ui.rested.set(None);
        }
        hovered.set(on);
    };
    let dropping = move || ui.split_drop.with(|d| d.filter(|(k, _)| *k == key).map(|(_, does)| does));
    let edge = move || match item.with(|r| r.split) {
        Some(true) => Some(Theme::accent()),
        Some(false) => Some(Theme::faint()),
        None => None,
    };
    let closing = move || under() || active();
    let tab = keyboard_row(ui, item.with_untracked(snapshot::Row::id), row(move || Some(SharedString::from(name())), move || act(ui, |b| b.activate(key))))
        .on_press_down(move || ui.dragging.set(Some(key)))
        .when(track.is_some(), |row| row.hover(|s| s.bg(rgba(0))))
        .h(move || px(Theme::tab_row()))
        .relative()
        .pl(move || px(10. + depth() * 16.))
        .pr_1()
        .gap(px(CLOSE_GAP))
        .bg(move || if dropping().is_some() { Theme::accent_soft() } else { rgba(0) })
        .border_1()
        .border_color(Theme::clear())
        .child(motion::highlight(move || track.is_none() && active() && dropping().is_none(), Theme::selected, Theme::radius_row()))
        .child(dynamic(move || edge().map(|color| view().absolute().left(px(0.)).top(px(7.)).bottom(px(7.)).w(px(3.)).rounded_full().bg(color))))
        .child(when(move || dropping().is_some(), || view().absolute().inset_0().rounded(px(Theme::radius_row())).border_1().border_color(Theme::accent())))
        .child({
            let mark = computed(move || {
                item.with(|r| {
                    let loading = r.loading && !motion::reduced();
                    (loading, (!loading).then(|| r.host.clone()))
                })
            });
            let built = Cell::new(false);
            dynamic(move || {
                let glyph = match mark.get() {
                    (true, _) => view().text_color(Theme::space_label()).child(motion::spinner(14., icons::icon(icons::RELOAD, 14.))),
                    (false, host) => view().child(
                        site_tile(ui, &host.unwrap_or_default(), 16.)
                            .opacity(move || if item.with(|r| r.asleep) && ui.snap.with(|s| s.dim) { 0.4_f32 } else { 1. }),
                    ),
                };
                if built.replace(true) { motion::popping(glyph) } else { glyph }
            })
        })
        .child(
            body(name)
                .text_color(move || match item.with(|r| (r.active, r.asleep)) {
                    (true, _) => Theme::text(),
                    (false, true) => Theme::asleep(),
                    (false, false) => Theme::muted(),
                })
                .style_when(active, |s| s.font_weight(FontWeight::MEDIUM))
                .flex_1()
                .truncate(),
        )
        .child(dynamic(move || {
            item.with(|r| r.unread).then(|| {
                let name = "Changed since you last looked";
                view().w(px(6.)).h(px(6.)).rounded_full().bg(Theme::muted()).accessible(true).label(name).tooltip(controls::tip(name, Placement::Top))
            })
        }))
        .child(dynamic(move || {
            let (burner, heavy) = item.with(|r| (r.burner, r.heavy));
            let mark = if burner {
                Some((icons::FLAME, Theme::warning(), "Burner tab: nothing is kept after it closes"))
            } else if heavy {
                Some((icons::GAUGE, Theme::muted(), "Awake in the background and using memory. Sleep Tab frees it."))
            } else {
                None
            };
            mark.map(|(icon, tint, name)| {
                view().text_color(tint).accessible(true).label(name).tooltip(controls::tip(name, Placement::Top)).child(icons::icon(icon, 13.))
            })
        }))
        .child(dynamic(move || {
            let (playing, muted) = item.with(|r| (r.playing, r.muted));
            let (dim, cards) = ui.snap.with(|s| (s.dim, s.cards));
            let asleep = dim && item.with(|r| r.asleep);
            let state = if closing() || dropping().is_some() {
                None
            } else if muted {
                Some((icons::VOLUME_X, Theme::faint(), "Muted"))
            } else if playing {
                Some((icons::VOLUME_2, Theme::space_label(), "Playing audio"))
            } else if asleep {
                Some((icons::MOON, Theme::faint(), "Asleep"))
            } else if pinned && !cards {
                Some((icons::PIN, Theme::faint(), "Pinned"))
            } else {
                None
            };
            state.map(|(glyph, tint, name)| {
                tarn_nsh_shared::motion::popping(view().w(px(16.)).items_center().text_color(tint).accessible(true).label(name).child(icons::icon(glyph, 13.)))
            })
        }))
        .child(dynamic(move || dropping().map(|does| small(does).text_color(Theme::accent_text()))))
        .child(close);
    let below = signal(false);
    // Where the dragged tab lands when dropped here: below this row over its lower half.
    let landing = move || ui.dragging.get().filter(|d| *d != key && hovered.get() && dropping().is_none()).map(|_| below.get());
    let frame = view().relative();
    let frame = match track {
        Some(track) => track.row(track_id(key), active, frame),
        None => frame,
    };
    frame
        .on_mouse_up(move |_: &MouseEvent| split::drop_on_row(ui, key, below.get_untracked()))
        .on_mouse_enter(move |e: &MouseEvent| {
            hover(true);
            peek::hover_row(ui, key, true, e.page_position.y.0);
        })
        .on_mouse_leave(move |_: &MouseEvent| {
            hover(false);
            peek::hover_row(ui, key, false, 0.);
            split::drop_leave(ui, key);
        })
        .on_mouse_move(move |e: &MouseEvent| {
            let share = e.position.y.0 / Theme::tab_row();
            if below.get_untracked() != browser_core::tabs::drops_below(share) {
                below.set(browser_core::tabs::drops_below(share));
            }
            split::drop_over(ui, key, browser_core::split::drops_into(share));
        })
        .on_context_menu(move |_: &ContextMenuEvent| tab_menu(ui, key))
        .bind_motion(&sweep)
        .child(tab)
        .child(dynamic(move || {
            let line = view().absolute().left(px(6.)).right(px(6.)).h(px(2.)).rounded_full().bg(Theme::accent());
            landing().map(|after| if after { line.bottom(px(-2.)) } else { line.top(px(-2.)) })
        }))
        .into_element()
}

fn downloads_button(ui: Ui) -> AnyElement {
    let eased = tarn_nsh_shared::motion::progressing(move || ui.snap.with(|s| s.downloading.unwrap_or(0.)));
    dynamic(move || {
        let saving = ui.snap.with(|s| s.downloading.is_some());
        let button = icon_button(icons::CIRCLE_ARROW_DOWN, "Downloads", move || show(ui, Panel::Downloads));
        if !saving {
            return button.into_element();
        }
        view()
            .flex_row()
            .items_center()
            .text_color(Theme::accent_text())
            .child(button.text_color(Theme::accent_text()))
            .child(small(move || format!("{:.0}%", eased() * 100.)).text_color(Theme::accent_text()))
            .into_element()
    })
}

fn new_tab_row(ui: Ui) -> View {
    let new = controls::pressable("New Tab", move || new_tab(ui))
        .flex_row()
        .flex_1()
        .items_center()
        .gap(px(CLOSE_GAP))
        .h(move || px(Theme::tab_row()))
        .pl(px(10.))
        .rounded(px(Theme::radius_row()))
        .text_color(Theme::muted())
        .child(view().w(px(16.)).items_center().child(icons::icon(icons::PLUS, 14.)))
        .child(body("New tab").text_color(Theme::muted()));
    view().flex_row().items_center().mb_1().child(new)
}

fn sidebar(ui: Ui, card: bool) -> View {
    // The floating card shows while the toolbar holds these, so it leaves them out.
    let nav = computed(move || !card && ui.snap.with(|s| !s.tabs_top));
    let header = dynamic(move || if nav.get() { chrome::header(ui).into_element() } else { view().h(px(4.)).into_element() });
    let empty = move || ui.snap.with(|s| s.empty);
    let seen = signal((0f32, 0f32));
    let list = view()
        .flex_col()
        .gap(px(2.))
        .px_1()
        .pb_2()
        .child(chrome::calendar(ui))
        .child(chrome::chats(ui))
        .child(chrome::bookmarks(ui))
        .child(sidebar_rows(ui, true, seen))
        .child(when(move || !empty(), move || chrome::tidy(ui)))
        .child(new_tab_row(ui))
        .child(sidebar_rows(ui, false, seen));
    view()
        .flex_col()
        .w(px(SIDEBAR_WIDTH))
        .p_1()
        .rounded(px(Theme::radius_tile()))
        .paint(if card { Theme::sidebar_solid() } else { Theme::sidebar() })
        .border_1()
        .border_color(Theme::sidebar_edge())
        .shadow(Theme::elevation(10., 30.))
        .on_context_menu(move |_: &ContextMenuEvent| show(ui, Panel::Sidebar))
        .child(header)
        .child(
            view().flex_col().flex_1().min_h(px(0.)).overflow_hidden().child(
                over_tabs(ui, view())
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.))
                    .on_wheel(move |e: &WheelEvent| {
                        if let WheelDelta::Points(p) = e.delta {
                            sidebar_swipe(ui, p.x.0, p.y.0);
                        }
                    })
                    .bind_translate_x(&ui.swipe_offset)
                    // The tiles stay put above the list, which scrolls beneath them.
                    .child(view().flex_none().px_1().child(when(move || ui.snap.with(|s| !s.tiles.is_empty()), move || tiles(ui).pb(px(2.)))))
                    .child(
                        scroll()
                            .flex_1()
                            .min_h(px(0.))
                            .on_layout(move |b: &Bounds<Points>| {
                                if seen.get_untracked().1 != b.size.height.0 {
                                    seen.update(|s| s.1 = b.size.height.0);
                                }
                            })
                            .on_scroll(move |e: &ScrollEvent| {
                                let (built, height) = seen.get_untracked();
                                if browser_core::sidebar::moved_far(built, e.offset.y.0, height) {
                                    seen.update(|s| s.0 = e.offset.y.0);
                                }
                            })
                            .child(list),
                    ),
            ),
        )
        .child(mini_player(ui))
        .child(chrome::pills(ui))
        .child(chrome::footer(ui))
}

/// Notes while the pointer is over the tab list or strip `area`.
fn over_tabs(ui: Ui, area: View) -> View {
    let leave = move || {
        ui.over_tabs.try_with(|o| *o = false);
        if ui.rested.try_get().flatten().is_some() {
            ui.rested.set(None);
        }
    };
    cleanup(leave);
    area.on_mouse_enter(move |_: &MouseEvent| ui.over_tabs.with(|o| *o = true)).on_mouse_leave(move |_: &MouseEvent| leave())
}

fn mini_player(ui: Ui) -> View {
    let media = move || ui.snap.with(|s| s.media.as_ref().map(|(key, title, playing)| (title.clone(), *playing, key.private)));
    let open = move || {
        if let Some(key) = ui.snap.with_untracked(|s| s.media.as_ref().map(|m| m.0)) {
            act(ui, |b| b.activate(key));
        }
    };
    let polls = computed(move || ui.snap.with(|s| s.media_polls));
    tarn_nsh_shared::mini_player::every(browser_core::media::POLL, move || polls.get(), move || act_quietly(ui, Browser::poll_media));
    let chat = move || ui.snap.with(|s| s.meet.clone());
    view()
        .px_2()
        .pb_1()
        .child(tarn_nsh_shared::mini_player::mini_player(media, || true, open, move |control| act(ui, |b| b.press_media(control))))
        .child(tarn_nsh_shared::mini_player::meet_chat(chat, move |key, line| act(ui, |b| b.send_meet(key, &line))))
}

/// Whether a space is private, and its profile.
type Profile = (bool, store::Id);

fn load_history(ui: Ui) {
    let (profile, rows) = read(ui, |b| {
        let profile = b.model.profile();
        (profile, profile.map(|(p, id)| b.core.store(p).history(id, 500).unwrap_or_default()).unwrap_or_default())
    })
    .unwrap_or_default();
    ui.history.set((profile, Rc::new(rows)));
}

pub(super) fn in_other_windows(ui: Ui, f: impl FnOnce(&mut Browser) + Clone) {
    for other in WINDOWS.with_borrow(Vec::clone).into_iter().filter(|o| o.window != ui.window) {
        act_quietly(other, f.clone());
    }
}

/// Clears the profile's history, and the cache that would still suggest it.
fn clear_history(ui: Ui, range: browser_core::library::HistoryRange) {
    act(ui, |b| b.clear_history(range));
    if range == browser_core::library::HistoryRange::All
        && let Some(Some(profile)) = read(ui, |b| b.model.profile())
    {
        in_other_windows(ui, move |b| {
            b.favicons.forget(&profile);
            b.reset_zooms(profile.0, profile.1, None);
        });
    }
    ui.history.set(Default::default());
}

/// The cached history, read again when the space's profile changed since it was loaded.
fn history(ui: Ui) -> Rc<Vec<store::HistoryEntry>> {
    if read(ui, |b| b.model.profile()).flatten() != ui.history.with_untracked(|h| h.0) {
        load_history(ui);
    }
    ui.history.with_untracked(|h| h.1.clone())
}

fn show_suggestions(ui: Ui, rows: Vec<(String, String)>, query: &str, current: Signal<String>) {
    ui.picked.set(usize::from(tools::listing(query)));
    if read(ui, |b| !b.suggestions()).unwrap_or(false) {
        return clear_suggestions(ui);
    }
    let tabs = if tools::listing(query) { Vec::new() } else { read(ui, |b| b.tab_suggestions(query)).unwrap_or_default() };
    let open_tabs = read(ui, |b| b.model.tabs.iter().map(|t| t.url.clone()).collect::<Vec<_>>()).unwrap_or_default();
    let open: HashSet<String> = open_tabs.into_iter().chain(tabs.iter().map(|t| t.url.clone())).collect();
    let without_tabs = move |rows: Vec<(String, String)>| rows.into_iter().filter(|(_, url)| !open.contains(url)).collect::<Vec<_>>();
    ui.tabs.set(tabs);
    let rows = without_tabs(rows);
    let found = read(ui, |b| b.cached_text_matches(query)).flatten();
    let shown = without_tabs(crate::input::with_text(rows.clone(), found.as_deref().unwrap_or_default(), SUGGESTIONS));
    ui.suggest.set(shown.clone());
    if found.is_some() {
        return;
    }
    let query = query.to_owned();
    ui.root.run(|| {
        drop(set_timeout(suggest::TEXT_SEARCH_DELAY, move || {
            if current.get_untracked() != query || !ui.suggest.with_untracked(|s| *s == shown) {
                return;
            }
            let found = BROWSERS.with_borrow_mut(|windows| windows.get_mut(&ui.window).map(|b| b.search_text_matches(&query, SUGGESTIONS))).unwrap_or_default();
            ui.suggest.set(without_tabs(crate::input::with_text(rows, &found, SUGGESTIONS)));
        }))
    });
}

/// Moves the picked row for `key`: up and down wrap at the ends, page up and page down jump to them.
/// A `>` list has only the command rows, from row 1.
fn step_pick(ui: Ui, query: Signal<String>, key: &str) {
    let query = query.get_untracked();
    if browser_core::palette::sectioned(&query) && !ui.find_tabs.get_untracked() {
        let rows = ui.sections.with_untracked(Vec::len);
        ui.picked.update(|p| {
            *p = 1 + match key {
                "pageup" => 0,
                "pagedown" => rows.saturating_sub(1),
                _ => browser_core::suggest::step_selection(p.checked_sub(1).unwrap_or(rows), rows, key == "down"),
            }
        });
        return;
    }
    let commands = tools::commands(ui, &query).len();
    let listed = ui.tabs.with_untracked(Vec::len) + ui.suggest.with_untracked(Vec::len);
    let (first, rows) = if tools::listing(&query) { (1, commands) } else { (0, 1 + commands + listed) };
    ui.picked.update(|p| {
        *p = first
            + match key {
                "pageup" => 0,
                "pagedown" => rows.saturating_sub(1),
                _ => browser_core::suggest::step_selection(p.saturating_sub(first), rows, key == "down"),
            }
    });
}

/// Enter in the address field or the start card: the picked row of `query`, or what was typed.
fn submit(ui: Ui, query: Signal<String>, text: String) {
    let picked = ui.picked.get_untracked();
    if ui.actions.with_untracked(Option::is_some) {
        return actions::run(ui, picked);
    }
    // The command list shows commands only: Enter runs the picked one, or nothing.
    if tools::listing(&query.get_untracked()) {
        if let Some((_, command)) = tools::commands(ui, &query.get_untracked()).get(picked.saturating_sub(1)) {
            tools::pick(ui, command.clone());
        }
        return;
    }
    if browser_core::palette::sectioned(&query.get_untracked())
        && !ui.find_tabs.get_untracked()
        && let Some((_, entry, _)) = ui.sections.with_untracked(|s| s.get(picked.wrapping_sub(1)).cloned())
    {
        return run_entry(ui, &entry.item);
    }
    if picked == 0 || ui.find_tabs.get_untracked() {
        return go(ui, text);
    }
    let commands = tools::commands(ui, &query.get_untracked());
    if let Some((_, command)) = commands.get(picked - 1) {
        return tools::pick(ui, command.clone());
    }
    let row = picked - 1 - commands.len();
    if let Some(key) = ui.tabs.with_untracked(|t| t.get(row).map(|t| t.key)) {
        return switch_to_tab(ui, key);
    }
    let url = ui.suggest.with_untracked(|s| s.get(row - ui.tabs.with_untracked(Vec::len)).map(|(_, url)| url.clone()));
    go(ui, url.unwrap_or(text));
}

fn clear_suggestions(ui: Ui) {
    ui.suggest.set(Vec::new());
    ui.tabs.set(Vec::new());
    ui.sections.set(Vec::new());
    ui.actions.set(None);
    ui.invalid.set(false);
}

/// Shakes the field at an address Tarn does not open; under Reduce Motion a note says so instead.
fn reject(ui: Ui) {
    if tarn_nsh_shared::motion::reduced() {
        ui.invalid.set(true);
    } else {
        ui.shakes.update(|n| *n += 1);
    }
}

/// `field`, shaken sideways at each new `reject`.
fn shaking<E: Element>(ui: Ui, field: E) -> E {
    let shake = motion();
    let seen = ui.shakes.get_untracked();
    effect(move || {
        if ui.shakes.get() != seen {
            drop(untracked(|| shake.play(tarn_nsh_shared::motion::shake())));
        }
    });
    field.bind_motion(&shake)
}

fn invalid_note(ui: Ui) -> AnyElement {
    when(move || ui.invalid.get(), || view().px_4().pb_2().child(small(browser_core::palette::INVALID_ADDRESS).text_color(Theme::danger()))).into_element()
}

/// Closes the command bar or empties the start card's field.
fn end_palette(ui: Ui) {
    close_palette(ui);
    ui.command.set(String::new());
}

fn fill_sections(ui: Ui) {
    ui.sections.set(tools::sections(ui, &history(ui)));
}

fn run_entry(ui: Ui, item: &browser_core::palette::Item) {
    use browser_core::palette::Item;
    match item {
        Item::Command(c) => {
            if let Some((command, _)) = tools::section_command(ui, *c) {
                tools::pick(ui, command);
            }
        }
        Item::Tab(id) => switch_to_tab(ui, TabKey { private: read(ui, |b| b.model.private()).unwrap_or(false), id: *id }),
        Item::Bookmark(url) | Item::History(url) => go(ui, url.clone()),
    }
}

/// A field's text after a `;name` expanded, with the caret after it.
fn set_caret_at_end(text: Signal<String>, field: ElementRef, full: String) {
    let end = full.chars().count() as u32;
    text.set(full);
    field.set_selection(end, end);
}

fn switch_to_tab(ui: Ui, key: TabKey) {
    ui.picked.set(0);
    clear_suggestions(ui);
    ui.command.set(String::new());
    act(ui, |b| b.switch_to_tab(key));
    ui.editing.set(false);
    ui.address_ref.blur();
}

fn go(ui: Ui, text: String) {
    ui.picked.set(0);
    if ui.find_tabs.get_untracked() {
        if let Some(row) = ui.snap.with_untracked(|s| s.find_rows.first().cloned()) {
            tools::open_find_row(ui, &row);
        }
        return;
    }
    let text = ui.completed.get_untracked().filter(|(full, _)| *full == text).map_or(text, |(_, url)| url);
    if read(ui, |b| b.rejects(&text)).unwrap_or(false) {
        return reject(ui);
    }
    let new_tab = ui.new_tab_card.get_untracked();
    ui.new_tab_card.set(false);
    clear_suggestions(ui);
    act(ui, |b| b.navigate_in(&text, new_tab));
    ui.editing.set(false);
    ui.address_ref.blur();
}

fn address_menu(ui: Ui) {
    ui.pasteable.set(false);
    drop(spawn(async move {
        let has = nsh_core::prelude::clipboard_has_text().await;
        ui.pasteable.set(has);
    }));
    show(ui, Panel::Address);
}

pub(super) fn paste_and_go(ui: Ui) {
    drop(spawn(async move {
        let text = nsh_core::prelude::clipboard_text().await;
        let line: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
        if line.trim().is_empty() {
            return;
        }
        show(ui, Panel::None);
        ui.completed.set(None);
        go(ui, line);
    }));
}

fn shield_chip(ui: Ui) -> nsh_base::ButtonElement {
    let standard = move || ui.snap.with(|s| s.level == "standard");
    let color = move || if standard() { Secure::muted() } else { Secure::shield_raised() };
    let shown = tarn_nsh_shared::motion::rolling(move || ui.snap.with(|s| s.host.clone()), move || ui.snap.with(|s| s.site_total.max(0) as u64));
    let count = move || browser_core::shield_card::thousands(shown());
    let name = move || {
        let (level, total) = ui.snap.with(|s| (panels::capitalised(&s.level), s.site_total));
        Some(SharedString::from(format!("Site settings: Shield {level}, {total} stopped on this site")))
    };
    row(name, move || show(ui, Panel::Shield))
        .h(px(CHIP))
        .px(px(6.))
        .gap_1()
        .flex_none()
        .rounded(px(Theme::radius_row() - 1. - CHIP_INSET))
        .bg(Secure::control())
        .smooth()
        .hover(|s| s.bg(Secure::hover()))
        .text_color(color)
        .child(dynamic(move || {
            tarn_nsh_shared::motion::popping(view().child(icons::icon(if standard() { icons::SHIELD } else { icons::SHIELD_CHECK }, CHIP_GLYPH)))
        }))
        .child(when(
            move || !standard(),
            move || small(move || ui.snap.with(|s| panels::capitalised(&s.level))).text_color(color).font_family(SYSTEM_FONT).font_weight(FontWeight::MEDIUM),
        ))
        .child(when(move || ui.snap.with(|s| s.site_total > 0), move || small(count).text_color(color).font_family(SYSTEM_FONT)))
}

fn open_palette(ui: Ui) {
    deck::close(ui);
    ui.new_tab_card.set(false);
    if ui.editing.get_untracked() {
        return ui.address_ref.focus();
    }
    let url = ui.snap.with_untracked(|s| if s.url == START_URL { String::new() } else { s.url.clone() });
    ui.address.set(url);
    ui.typed.set(String::new());
    ui.completed.set(None);
    ui.picked.set(0);
    clear_suggestions(ui);
    load_history(ui);
    if browser_core::palette::sectioned(&ui.address.get_untracked()) {
        fill_sections(ui);
    }
    ui.editing.set(true);
}

fn close_palette(ui: Ui) {
    if ui.find_tabs.get_untracked() {
        return tools::close_find_tabs(ui);
    }
    ui.editing.set(false);
    ui.new_tab_card.set(false);
    clear_suggestions(ui);
    ui.address_ref.blur();
}

/// Share inside the address field, shown while the pointer is over the field or the button has focus.
/// Hidden, it takes no width, so a narrow field keeps its room for the host.
fn share_chip(ui: Ui, hovered: Signal<bool>) -> AnyElement {
    themed(move || {
        (!ui.snap.with(|s| s.host.is_empty())).then(|| {
            let width = tarn_nsh_shared::controls::target_size();
            icon_button(icons::SHARE, "Share", move || show(ui, Panel::Share))
                .h(px(CHIP))
                .w(move || px(if hovered.get() { width } else { 0. }))
                .overflow_hidden()
                .rounded(px(Theme::radius_row() - 1. - CHIP_INSET))
                .opacity(move || if hovered.get() { 1_f32 } else { 0. })
                .focus(move |s| s.w(px(width)).opacity(1_f32))
        })
    })
    .into_element()
}

fn star_chip(ui: Ui, hovered: Signal<bool>) -> AnyElement {
    themed(move || {
        (!ui.snap.with(|s| s.host.is_empty())).then(|| {
            let width = tarn_nsh_shared::controls::target_size();
            let marked = move || ui.snap.with(|s| s.bookmarked);
            let shown = move || hovered.get() || marked() || ui.ticked.get() == Some("bookmark");
            let press = move || {
                if marked() {
                    act(ui, Browser::unbookmark_tab);
                } else {
                    let mut done = None;
                    act(ui, |b| done = b.bookmark_tab(None));
                    if done.is_some() {
                        tools::tick(ui, "bookmark", || {});
                    }
                }
            };
            let glyph = dynamic(move || Some(tools::ticked_glyph(ui, "bookmark", if marked() { icons::STAR_FILL } else { icons::STAR }, CHIP_GLYPH)));
            controls::pressable(move || Some(SharedString::from(if marked() { "Remove Bookmark" } else { "Bookmark This Tab" })), press)
                .items_center()
                .justify_center()
                .h(px(CHIP))
                .w(move || px(if shown() { width } else { 0. }))
                .overflow_hidden()
                .rounded(px(Theme::radius_row() - 1. - CHIP_INSET))
                .opacity(move || if shown() { 1_f32 } else { 0. })
                .text_color(move || if marked() { Theme::accent_text() } else { Theme::muted() })
                .focus(move |s| s.w(px(width)).opacity(1_f32))
                .child(glyph)
        })
    })
    .into_element()
}

fn address(ui: Ui) -> View {
    let hovered = signal(false);
    let host = move || ui.snap.with(|s| if s.url == START_URL || s.url.is_empty() { String::new() } else { crate::input::display_host(&s.url) });
    let shown = controls::pressable("Address", move || open_palette(ui)).flex_1().min_w(px(0.)).h_full().items_center().justify_center().px_2().child(dynamic(
        move || {
            let host = host();
            if host.is_empty() {
                return body("Search or enter address").text_color(Secure::faint()).truncate();
            }
            body(host).text_color(if ui.snap.with(|s| s.secure) { Secure::text() } else { Secure::warning() }).truncate()
        },
    ));
    let has_host = computed(move || !ui.snap.with(|s| s.host.is_empty()));
    let capsule = view()
        .flex_row()
        .flex_1()
        .max_w(px(ADDRESS_WIDTH))
        .items_center()
        .px(px(CHIP_INSET))
        .h(px(FIELD))
        .rounded(move || px(Theme::radius_row()))
        .bg(Secure::chip)
        .shadow(tarn_nsh_shared::theme::secure_sink())
        .border_1()
        .border_color(move || if ui.editing.get() { Theme::accent_text() } else { Theme::clear() })
        .font_family(SYSTEM_FONT)
        .text_color(Secure::faint)
        .map(|v| tarn_nsh_shared::glass::secure(v, Theme::radius_row, Secure::chip))
        .on_layout(move |_: &Bounds<Points>| tarn_nsh_shared::request::remeasure(ui.pointer))
        .on_mouse_enter(move |_: &MouseEvent| hovered.set(true))
        .on_mouse_leave(move |_: &MouseEvent| hovered.set(false))
        .child(themed(move || {
            if !has_host.get() {
                view().w(px(28.)).items_center().child(icons::icon(icons::SEARCH, CHIP_GLYPH)).into_element()
            } else {
                shield_chip(ui).into_element()
            }
        }))
        .child(view().flex_row().flex_1().min_w(px(0.)).h_full().on_context_menu(move |_: &ContextMenuEvent| address_menu(ui)).child(shown))
        .child(request_mark(ui))
        .child(reader_chip(ui))
        .child(star_chip(ui, hovered))
        .child(share_chip(ui, hovered));
    view().flex_row().flex_1().justify_center().child(capsule)
}

/// The glyph of the permission the page asks for, which the prompt's card points at.
pub(super) fn request_mark(ui: Ui) -> AnyElement {
    let kind = computed(move || ui.snap.with(|s| s.prompt.as_ref().filter(|p| p.is_permission()).map(|p| p.kind.clone())));
    dynamic(move || kind.get().map(|kind| tarn_nsh_shared::request::request_mark(ui.pointer, &kind)))
}

fn reader_chip(ui: Ui) -> AnyElement {
    themed(move || {
        when(
            move || ui.snap.with(|s| s.article),
            move || {
                dynamic(move || {
                    Some(
                        icon_button(icons::BOOK_OPEN, reader_label(ui), move || act(ui, |b| b.toggle_reader()))
                            .h(px(CHIP))
                            .rounded(px(Theme::radius_row() - 1. - CHIP_INSET))
                            .text_color(move || if ui.snap.with(|s| s.reader.is_some()) { Theme::accent_text() } else { Theme::muted() }),
                    )
                })
            },
        )
    })
}

pub(super) fn shortcut_of(ui: Ui, action: Action) -> Option<String> {
    let stored = read(ui, |b| crate::shortcuts::stored(&b.core.disk))?;
    crate::shortcuts::keymap(&stored).into_iter().find(|(_, a)| *a == action).map(|(k, _)| crate::shortcuts::display(&k))
}

fn toolbar(ui: Ui) -> View {
    // The shown sidebar's top row holds these in every design.
    let here = move || !ui.sidebar.get() || ui.snap.with(|s| s.tabs_top);
    let navigation = move || {
        let buttons = move || {
            view()
                .flex_row()
                .items_center()
                .gap(px(2.))
                .child(tool_button(icons::SIDEBAR, "Toggle sidebar", Placement::Right, move || toggle_sidebar(ui)))
                .child(chrome::history(ui, Placement::Right))
        };
        view().flex_row().items_center().gap(px(2.)).child(when(here, buttons)).child(private_mark(ui))
    };
    let split_shown = computed(move || ui.snap.with(|s| s.split.is_some()));
    let actions = move || {
        let name = if split_shown.get() { "Close Split View" } else { "Open Split View" };
        let tip = shortcut_of(ui, Action::ToggleSplitView).map_or_else(|| name.to_owned(), |keys| format!("{name} ({keys})"));
        let no_tab = move || !ui.snap.with(|s| s.tab);
        let split = tool_button(icons::SPLIT_ADD, &tip, Placement::Left, move || act(ui, Browser::toggle_split))
            .disabled(no_tab)
            .disabled_style(|s| s.text_color(Theme::faint()));
        view()
            .flex_row()
            .items_center()
            .gap(px(2.))
            .child(devtools::responsive_button(ui))
            .child(devtools::measure_button(ui))
            .child(extensions::buttons(ui))
            .child(split)
    };
    let compact = computed(move || ui.snap.with(|s| s.compact));
    let address = move || if compact.get() { compact_address(ui) } else { address(ui) };
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .h(px(TOOLBAR_HEIGHT))
        .on_layout(move |_: &Bounds<Points>| tarn_nsh_shared::request::remeasure(ui.pointer))
        .on_context_menu(move |_: &ContextMenuEvent| show(ui, Panel::Toolbar))
        .child(themed(navigation))
        .child(dynamic(address))
        .child(themed(actions))
}

fn compact_address(ui: Ui) -> View {
    let host = move || ui.snap.with(|s| if s.url == START_URL || s.url.is_empty() { String::new() } else { crate::input::display_host(&s.url) });
    let title = move || ui.snap.with(|s| if s.host.is_empty() { String::new() } else { browser_core::text::bounded_title(&s.title) });
    let hovered = signal(false);
    let has_host = computed(move || !ui.snap.with(|s| s.host.is_empty()));
    let field = controls::pressable("Address", move || open_palette(ui))
        .flex_row()
        .flex_1()
        .min_w(px(0.))
        .h(px(COMPACT_FIELD))
        .px_2()
        .gap_2()
        .items_center()
        .rounded(px(Theme::radius_row()))
        .font_family(SYSTEM_FONT)
        .child(themed(move || has_host.get().then(|| shield_chip(ui))))
        .child(dynamic(move || {
            let host = host();
            if host.is_empty() {
                return body("Search or enter address").text_color(Secure::faint()).truncate();
            }
            body(host).text_color(if ui.snap.with(|s| s.secure) { Secure::text() } else { Secure::warning() }).flex_shrink_0().truncate()
        }))
        .child(dynamic(move || {
            let title = title();
            (!title.is_empty()).then(|| {
                view()
                    .flex_row()
                    .flex_1()
                    .min_w(px(0.))
                    .items_center()
                    .gap_2()
                    .child(small("—").text_color(Theme::faint()))
                    .child(small(title).text_color(Theme::muted()).max_w(px(COMPACT_TITLE)).truncate())
            })
        }))
        .child(request_mark(ui));
    let field = view()
        .flex_row()
        .flex_1()
        .min_w(px(0.))
        .rounded(px(Theme::radius_row()))
        .map(|v| tarn_nsh_shared::glass::secure(v, Theme::radius_row, Secure::chip))
        .child(field);
    view()
        .flex_row()
        .flex_1()
        .min_w(px(0.))
        .items_center()
        .gap_1()
        .on_layout(move |_: &Bounds<Points>| tarn_nsh_shared::request::remeasure(ui.pointer))
        .on_mouse_enter(move |_: &MouseEvent| hovered.set(true))
        .on_mouse_leave(move |_: &MouseEvent| hovered.set(false))
        .child(field)
        .child(themed(move || {
            when(
                move || ui.snap.with(|s| s.article),
                move || {
                    dynamic(move || {
                        Some(
                            icon_button(icons::BOOK_OPEN, reader_label(ui), move || act(ui, |b| b.toggle_reader()))
                                .text_color(move || if ui.snap.with(|s| s.reader.is_some()) { Theme::accent_text() } else { Theme::muted() }),
                        )
                    })
                },
            )
        }))
        .child(share_chip(ui, hovered))
}

/// Turns the sidebar calendar on or off in the window's profile, for every window, or says why not.
pub(super) fn set_calendar(ui: Ui, on: bool) {
    let source = &crate::calendar::SOURCE_EDS;
    let Some((private, profile)) = read(ui, |b| b.model.profile().map(|(private, id)| (private || b.model.burner_shown(), id))).flatten() else { return };
    match ui.calendar.set(source, &core().disk, profile, private, on) {
        Ok(ask) => {
            if ask {
                ui.calendar.ask(source);
            }
            for other in WINDOWS.with_borrow(Vec::clone) {
                other.calendar.forget();
                act(other, |_| ());
            }
        }
        Err(why) => act(ui, |b| b.show_toast(why, None)),
    }
}

/// Sets an app-wide switch and redraws every window with it.
pub(super) fn set_pref(switch: browser_core::prefs::Switch, on: bool) {
    let mut saved = false;
    act_everywhere(|b| saved = b.set_pref(switch, on));
    if !saved {
        return;
    }
    if matches!(switch, browser_core::prefs::PULL_REQUEST_GROUP | browser_core::prefs::FAVORITES_EVERYWHERE) {
        for ui in WINDOWS.with_borrow(Vec::clone) {
            act(ui, |b| drop(b.model.reload_space(&b.core)));
        }
    }
    if switch == browser_core::prefs::ORIGINAL_LOGO {
        window_icon(on);
    }
}

/// Names the original mark's icon, installed beside the app's own by `linux/packaging`.
fn window_icon(original: bool) {
    use nsh_platform_linux::gtk4::{self as gtk, prelude::*};
    let name = if original { "de.quavon.tarn-original" } else { crate::APP_ID };
    drop(run_on_main_thread(move || {
        gtk::Window::set_default_icon_name(name);
        gtk::Window::list_toplevels().into_iter().filter_map(|w| w.downcast::<gtk::Window>().ok()).for_each(|w| w.set_icon_name(Some(name)));
    }));
}

/// Runs `f` once, on the front window's browser, for a change every window shows, and redraws them all.
pub(super) fn act_everywhere(f: impl FnOnce(&mut Browser)) {
    let mut f = Some(f);
    let mut windows = WINDOWS.with_borrow(Vec::clone);
    windows.sort_by_key(|ui| FOCUSED.with(Cell::get) != ui.window);
    for ui in windows {
        act(ui, |b| f.take().into_iter().for_each(|f| f(b)));
    }
}

/// Puts every window's tabs in the sidebar, on top or behind the gestures bar, as Settings picks.
pub(super) fn set_tab_placement(placement: TabPlacement) {
    for ui in WINDOWS.with_borrow(Vec::clone) {
        if read(ui, |b| b.tab_placement) != Some(placement) {
            place_tabs(ui, placement);
        }
    }
}

/// Tabs on top or the gestures bar hide this window's sidebar; back at the side it shows unless it
/// hides automatically.
fn place_tabs(ui: Ui, placement: TabPlacement) {
    act(ui, |b| b.place_tabs(placement));
    placed(ui);
}

fn toggle_placement(ui: Ui, placement: TabPlacement) {
    act(ui, |b| b.toggle_placement(placement));
    placed(ui);
}

fn placed(ui: Ui) {
    ui.floated.replace(false);
    let (side, auto_hide) = read(ui, |b| (b.tab_placement == TabPlacement::Side, b.auto_hide_sidebar())).unwrap_or_default();
    ui.slide.set(side && !auto_hide);
    ui.sidebar.set(side && !auto_hide);
    act(ui, |b| b.sidebar_moved(slide_time()));
    peek::close(ui);
    peek::hide(ui);
}

fn tab_strip(ui: Ui) -> View {
    let track = motion::Track::new(true);
    let tabs = each(
        move || ui.snap.with(|s| ui.strip_leaving.around(&s.strip)),
        |(gone, r)| (*gone, r.id()),
        move |item, _| match item.get_untracked() {
            (true, row) => {
                view().flex_1().min_w(px(0.)).max_w(px(200.)).child(leaving_row(ui, &row, MotionChannel::TranslateY, motion::TILE_RISE)).into_element()
            }
            (false, _) => strip_tab(ui, shown_row(item), track),
        },
    );
    let new = icon_button(icons::PLUS, "New tab", move || new_tab(ui)).into_element();
    let tabs = track.around(Theme::selected, Theme::hover, Theme::radius_row(), vec![tabs, new]).flex_row().items_center().gap(px(4.));
    over_tabs(ui, view()).flex_row().items_center().pb(px(8.)).min_w(px(0.)).accessible(true).label("Tabs").child(tabs.flex_1().min_w(px(0.)))
}

fn strip_tab(ui: Ui, item: ReadSignal<snapshot::Row>, track: motion::Track) -> AnyElement {
    let RowKind::Tab(key) = item.with_untracked(|r| r.kind.clone()) else { return view().into_element() };
    let pinned = item.with_untracked(|r| r.pinned);
    let name = move || item.with(|r| r.label.clone());
    let active = move || item.with(|r| r.active);
    let rise = if ui.arrived.take(key.id) { motion::spring_in(MotionChannel::TranslateY, motion::TILE_RISE) } else { motion() };
    let chip = row(move || Some(SharedString::from(name())), move || act(ui, |b| b.activate(key)))
        .h(move || px(Theme::tab_row()))
        .gap_2()
        .hover(|s| s.bg(rgba(0)))
        .border_1()
        .border_color(Theme::clear())
        .child(dynamic(move || {
            let (host, asleep) = item.with(|r| (r.host.clone(), r.asleep));
            site_tile(ui, &host, 16.).opacity(if asleep { 0.4_f32 } else { 1. })
        }));
    let chip = if pinned {
        chip.w(px(Theme::tab_row() + 6.)).px_0().justify_center()
    } else {
        chip.flex_1()
            .min_w(px(0.))
            .max_w(px(200.))
            .pl_2()
            .pr_1()
            .child(
                body(name)
                    .text_color(move || if item.with(|r| r.asleep && !r.active) { Theme::asleep() } else { Theme::text() })
                    .style_when(active, |s| s.font_weight(FontWeight::MEDIUM))
                    .flex_1()
                    .truncate(),
            )
            .child(icon_button(icons::CLOSE, "Close tab", move || act(ui, |b| b.close_tab(key))))
    };
    track
        .row(track_id(key), active, view())
        .bind_motion(&rise)
        .on_context_menu(move |_: &ContextMenuEvent| tab_menu(ui, key))
        .style_when(move || !pinned, |s| s.flex_1().min_w(px(0.)).max_w(px(200.)))
        .child(chip)
        .into_element()
}

fn toggle_sidebar(ui: Ui) {
    if read(ui, |b| b.tab_placement != TabPlacement::Side) == Some(true) {
        return place_tabs(ui, TabPlacement::Side);
    }
    ui.floated.replace(false);
    ui.sidebar.update(|o| *o = !*o);
    act(ui, |b| b.sidebar_moved(slide_time()));
    peek::close(ui);
    peek::hide(ui);
}

/// Slides the sidebar to `shown` from wherever it stands; the page area keeps one width meanwhile.
fn slide_sidebar(ui: Ui, shown: bool) {
    ui.slide.to(shown, ui.area.get_untracked().0, SIDEBAR_WIDTH + Theme::frame());
}

/// The sidebar at the window's side, sliding in and out as `ui.slide` says.
fn sliding_sidebar(ui: Ui) -> View {
    let gone = move || 1. - ui.slide.shown();
    view()
        .flex_row()
        .justify_end()
        .flex_none()
        .overflow_hidden()
        .w(move || px(SIDEBAR_WIDTH * (1. - gone())))
        .mr(move || px(-Theme::frame() * gone()))
        .child(view().flex_row().flex_none().w(px(SIDEBAR_WIDTH)).child(themed(move || sidebar(ui, false))))
}

/// How long a sidebar toggle moves the page area: nothing moves gradually with Reduce Motion.
fn slide_time() -> std::time::Duration {
    if tarn_nsh_shared::motion::reduced() { std::time::Duration::ZERO } else { SLIDE }
}

pub(super) fn set_auto_hide_sidebar(ui: Ui) {
    act(ui, |b| b.toggle_off_setting(crate::browser::AUTO_HIDE_SIDEBAR));
    let hidden = read(ui, |b| b.auto_hide_sidebar()).unwrap_or_default();
    for other in WINDOWS.with_borrow(Vec::clone) {
        other.floated.replace(false);
        if other.sidebar.get_untracked() == hidden {
            other.sidebar.set(!hidden);
            act(other, |b| b.sidebar_moved(slide_time()));
        }
        peek::close(other);
        peek::hide(other);
    }
}

/// Whether the window shows no page to reload: no tab, or the start page.
pub(super) fn no_page(s: &Snapshot) -> bool {
    s.blank || s.url.is_empty()
}

fn reload(ui: Ui) {
    if ui.snap.with_untracked(no_page) {
        return;
    }
    act(ui, |b| b.reload());
    ui.reloaded.update(|n| *n += 1);
    let serial = ui.reloaded.get_untracked();
    ui.root.run(|| {
        drop(set_timeout(tarn_nsh_shared::motion::RELOAD_SPIN, move || {
            if ui.reloaded.get_untracked() == serial {
                ui.reloaded.set(0);
            }
        }))
    });
}

fn reload_button(ui: Ui) -> AnyElement {
    let reload = move || reload(ui);
    let state = computed(move || (ui.snap.with(|s| s.loading), ui.reloaded.get() > 0));
    dynamic(move || {
        let (loading, reloaded) = state.get();
        if !loading && !reloaded {
            return tool_button(icons::RELOAD, "Reload", Placement::Right, reload)
                .disabled(move || ui.snap.with(no_page))
                .disabled_style(|s| s.text_color(Theme::faint()))
                .into_element();
        }
        let press = move || if ui.snap.with_untracked(|s| s.loading) { act(ui, |b| b.stop()) } else { reload() };
        let name = if loading { "Stop Loading" } else { "Reload" };
        if tarn_nsh_shared::motion::reduced() {
            return tool_button(icons::CLOSE, name, Placement::Right, press).into_element();
        }
        tarn_nsh_shared::controls::glass_icon_button(tarn_nsh_shared::motion::spinner(16., icons::icon(icons::RELOAD, 16.)), name, press)
            .text_color(Theme::text())
            .into_element()
    })
}

fn private_mark(ui: Ui) -> AnyElement {
    dynamic(move || {
        let (private, burner) = ui.snap.with(|s| (s.private, s.burner));
        (private && !ui.sidebar.get()).then(|| {
            let (glyph, name) =
                if burner { (icons::FLAME, "Burner tab: nothing is kept after it closes") } else { (icons::HAND, "Private space: kept in memory only") };
            view()
                .w(px(26.))
                .h(px(26.))
                .items_center()
                .justify_center()
                .text_color(Secure::warning())
                .accessible(true)
                .label(name)
                .tooltip(controls::tip(name, Placement::Right))
                .child(icons::icon(glyph, 14.))
        })
    })
    .into_element()
}

pub(super) fn suggestion_row(name: String, press: impl Fn() + 'static) -> nsh_base::ButtonElement {
    // Keep focus on the address field while pressing a row so the Linux backend does not run blur_in before on_press.
    controls::pressable(name, press).focusable(false).flex_row().items_center().gap_3().mx(px(6.)).h(px(PALETTE_ROW)).px(px(6.)).rounded(px(Theme::radius_row()))
}

pub(super) fn row_glyph(ui: Ui, glyph: &str, row: impl Fn() -> usize + 'static) -> View {
    tarn_nsh_shared::toolbar::row_glyph(glyph, move || ui.picked.get() == row())
}

pub(super) fn row_keys(ui: Ui, keys: &str, row: impl Fn() -> usize + 'static) -> Text {
    tarn_nsh_shared::toolbar::row_keys(keys, move || ui.picked.get() == row())
}

pub(super) fn row_section(name: &str) -> View {
    view().px(px(12.)).pt_2().pb_1().child(tarn_nsh_shared::controls::small_label(name))
}

pub(super) fn detail(content: impl IntoReactive<SharedString>) -> Text {
    small(content).max_w(px(260.)).truncate()
}

fn input_row(ui: Ui, query: Signal<String>, opening: motion::Opening) -> AnyElement {
    dynamic(move || {
        let text = query.get();
        if tools::listing(&text) {
            return None;
        }
        let (engine, shortcuts, private) = read(ui, |b| (b.search_engine(), b.search_shortcuts(), b.model.private())).unwrap_or_default();
        let (name, note, glyph, rejected) = match classify_input(&text, &ENGINES[engine], shortcuts, private) {
            Some(Input::Navigate(u)) => (u.to_string(), "Open".to_owned(), icons::GLOBE, false),
            Some(Input::External(u)) => (u.to_string(), format!("Open in another app ({})", u.scheme()), icons::EXTERNAL_LINK, false),
            Some(Input::Rejected) => (text.clone(), "This kind of address cannot be opened".to_owned(), icons::TRIANGLE_ALERT, true),
            _ => (text.clone(), format!("Search {}", search_engine(&text, &ENGINES[engine], shortcuts).name), icons::SEARCH, false),
        };
        Some(
            suggestion_row(name.clone(), move || go(ui, query.get_untracked()))
                .bind_motion(&opening.row(0))
                .bg(move || picked_fill(ui, 0))
                .text_color(Theme::muted())
                .child(row_glyph(ui, glyph, || 0))
                .child(body(name).text_color(if rejected { Theme::danger() } else { Theme::text() }).flex_1().truncate())
                .child(detail(note)),
        )
    })
}

pub(super) fn picked_fill(ui: Ui, row: usize) -> Rgba {
    if ui.picked.get() == row { Theme::selected() } else { rgba(0) }
}

fn pick_keys(ui: Ui, query: Signal<String>, address: bool) {
    let right = KeyOptions { when: nsh_core::keymap::When::Always, pass_through: true, ..KeyOptions::default() };
    on_key_with("right", right, move |_| {
        let (start, end) = ui.selection.get_untracked();
        let at_end = start == end && end as usize == query.with_untracked(|q| q.encode_utf16().count());
        if ui.editing.get_untracked() == address && at_end {
            actions::open(ui, query);
        }
    });
    for key in ["up", "down", "pageup", "pagedown"] {
        let options = KeyOptions { when: nsh_core::keymap::When::Always, repeat: true, ..KeyOptions::default() };
        // The start card's rows and the address field's can both be on screen; only the edited field's move.
        on_key_with(key, options, move |_| {
            if ui.editing.get_untracked() == address {
                step_pick(ui, query, key);
            }
        });
    }
}

/// A list row whose button for its actions page, as Right opens, shows while it is picked.
fn with_actions(ui: Ui, query: Signal<String>, row: impl Fn() -> usize + Copy + 'static, name: &str, content: impl IntoElement) -> View {
    let name = format!("Actions for {name}");
    let more = when(
        move || ui.picked.get() == row(),
        move || {
            icon_button(icons::ELLIPSIS, &name, move || {
                ui.picked.set(row());
                actions::open(ui, query);
            })
            .mr(px(6.))
        },
    );
    view().flex_row().items_center().child(view().flex_1().min_w(px(0.)).child(content)).child(more)
}

/// The empty field's sections; row `n` of them is picked row `n + 1`.
fn section_rows(ui: Ui, query: Signal<String>, address: bool, opening: motion::Opening) -> View {
    pick_keys(ui, query, address);
    let rows = dynamic(move || {
        let items: Vec<AnyElement> = ui
            .sections
            .get()
            .into_iter()
            .enumerate()
            .map(|(ix, (section, entry, url))| {
                let row = ix + 1;
                let at = element_ref();
                effect(move || {
                    if ui.picked.get() == row {
                        at.reveal(nsh_core::RevealOptions::default().vertical(nsh_core::ScrollAlignment::Nearest));
                    }
                });
                let (tile, keys) = match entry.item {
                    browser_core::palette::Item::Command(c) => (
                        row_glyph(ui, icons::glyph(browser_core::command::glyph(&entry.label)), move || row),
                        tools::section_command(ui, c).and_then(|(_, keys)| keys),
                    ),
                    _ => (view().w(px(28.)).items_center().child(site_tile(ui, &host_of(&url), 20.)), None),
                };
                let item = entry.item.clone();
                view()
                    .flex_col()
                    .bind_motion(&opening.row(ix))
                    .children(section.map(|s| row_section(&sentence_case(s.title()))))
                    .child(with_actions(
                        ui,
                        query,
                        move || row,
                        &entry.label,
                        suggestion_row(entry.label.clone(), move || run_entry(ui, &item))
                            .element_ref(&at)
                            .bg(move || picked_fill(ui, row))
                            .child(tile)
                            .child(label(entry.label.clone()).flex_1().truncate())
                            .children((!entry.detail.is_empty()).then(|| detail(entry.detail)))
                            .children(keys.map(|k| row_keys(ui, &k, move || row))),
                    ))
                    .into_element()
            })
            .collect();
        view().flex_col().gap(px(2.)).children(items)
    });
    view().flex_col().py(px(6.)).child(scroll().max_h(px(SECTION_ROWS_SHOWN * (PALETTE_ROW + 2.))).child(rows))
}

fn suggestion_rows(ui: Ui, query: Signal<String>, address: bool, opening: motion::Opening) -> View {
    let first = computed(move || 1 + tools::commands(ui, &query.get()).len());
    pick_keys(ui, query, address);
    let listed = move || if query.with(|q| tools::listing(q)) { Vec::new() } else { ui.suggest.get() };
    let tabs = move || if query.with(|q| tools::listing(q)) { Vec::new() } else { ui.tabs.get() };
    let after_tabs = computed(move || first.get() + ui.tabs.with(Vec::len));
    view()
        .flex_col()
        .gap(px(2.))
        .py(px(6.))
        .child(input_row(ui, query, opening))
        .child(tools::command_rows(ui, query, opening))
        .child(when(move || !tabs().is_empty(), || row_section(&sentence_case(Section::Tabs.title()))))
        .child(each(
            tabs,
            |row| format!("{}-{}", row.key.private, row.key.id),
            move |item, ix| {
                let row = item.get_untracked();
                let (key, detail_text) = (row.key, row.detail());
                let row_ix = move || first.get_untracked() + ix.get_untracked();
                let rise = opening.row(row_ix());
                let content = suggestion_row(row.title.clone(), move || switch_to_tab(ui, key))
                    .bg(move || picked_fill(ui, first.get() + ix.get()))
                    .child(view().w(px(28.)).items_center().child(site_tile(ui, &host_of(&row.url), 20.)))
                    .child(label(row.title.clone()).flex_1().truncate())
                    .child(detail(detail_text));
                with_actions(ui, query, row_ix, &row.title, content).bind_motion(&rise)
            },
        ))
        .child(when(move || !listed().is_empty(), || row_section(&sentence_case(Section::History.title()))))
        .child(each(
            listed,
            |(_, url)| url.clone(),
            move |item, ix| {
                let (title, url) = item.get_untracked();
                let host = host_of(&url);
                let target = url.clone();
                let name = if title.is_empty() { url.clone() } else { title };
                let row_ix = move || after_tabs.get_untracked() + ix.get_untracked();
                let rise = opening.row(row_ix());
                let content = suggestion_row(url.clone(), move || go(ui, target.clone()))
                    .bg(move || picked_fill(ui, after_tabs.get() + ix.get()))
                    .child(view().w(px(28.)).items_center().child(site_tile(ui, &host, 20.)))
                    .child(label(name.clone()).flex_1().truncate())
                    .child(detail(url.trim_start_matches("https://").trim_end_matches('/').to_owned()));
                with_actions(ui, query, row_ix, &name, content).bind_motion(&rise)
            },
        ))
}

fn palette(ui: Ui) -> AnyElement {
    tarn_nsh_shared::motion::presence_with(
        move || ui.editing.get().then_some(()),
        |_| false,
        move |_, fade| {
            let opening = motion::Opening::default();
            opening.open();
            let field = input()
                .value(move || ui.address.get())
                .on_focus(move |_: &()| {
                    let length = ui.address.with_untracked(|a| a.chars().count() as u32);
                    ui.address_ref.set_selection(0, length);
                })
                .on_blur(move |_: &()| {
                    if !ui.find_tabs.get_untracked() {
                        ui.editing.set(false);
                    }
                    clear_suggestions(ui);
                })
                .on_change(move |value: &str| {
                    if ui.find_tabs.get_untracked() {
                        ui.address.set(value.to_owned());
                        let query = value.to_owned();
                        act(ui, |b| b.find_in_tabs(&query));
                    } else if let Some(full) = read(ui, |b| b.expand_snippet(value)).flatten() {
                        clear_suggestions(ui);
                        ui.typed.set(full.clone());
                        ui.completed.set(None);
                        set_caret_at_end(ui.address, ui.address_ref, full);
                    } else if value != ui.address.get_untracked() {
                        let _span = engine::startup::span(engine::startup::PALETTE_QUERY);
                        ui.actions.set(None);
                        ui.invalid.set(false);
                        ui.sections.set(if browser_core::palette::sectioned(value) { tools::sections(ui, &history(ui)) } else { Vec::new() });
                        let (history, typed) = (history(ui), ui.typed.get_untracked());
                        let edit = read(ui, |b| b.address_edit(&typed, value, &history, SUGGESTIONS));
                        let Some((rows, completion)) = edit else { return };
                        ui.typed.set(value.to_owned());
                        show_suggestions(ui, rows, value, ui.typed);
                        let full = format!("{value}{}", completion.as_ref().map_or("", |c| c.suffix.as_str()));
                        ui.completed.set(completion.map(|c| (full.clone(), c.url.to_string())));
                        ui.address.set(full.clone());
                        if full.len() > value.len() {
                            ui.address_ref.set_selection(value.chars().count() as u32, full.chars().count() as u32);
                        }
                    }
                })
                .on_selection_change(move |s: &Selection| ui.selection.set((s.start, s.end)))
                .on_submit(move |value: &str| submit(ui, ui.address, value.to_owned()))
                .placeholder(move || if ui.find_tabs.get() { "Find in this space's tabs" } else { "Search or enter address" })
                .placeholder_color(Theme::faint)
                .label("Address")
                .auto_focus(true)
                .element_ref(&ui.address_ref)
                .flex_1()
                .text_size(px(TEXT_TITLE))
                .text_color(Theme::text());
            let commands = || {
                view()
                    .flex_row()
                    .items_center()
                    .gap_1()
                    .h(px(22.))
                    .px_2()
                    .rounded(px(Theme::radius_control(22.)))
                    .bg(Theme::accent_soft())
                    .text_color(Theme::space_label())
                    .child(icons::icon(icons::COMMAND, 11.))
                    .child(small("Commands").text_color(Theme::space_label()))
            };
            let head = shaking(ui, view())
                .flex_row()
                .items_center()
                .gap_3()
                .px_4()
                .h(px(52.))
                .border_b_1()
                .border_color(Theme::hairline())
                .text_color(Theme::muted())
                .child(icons::icon(icons::SEARCH, 16.))
                .child(field)
                .child(when(move || ui.address.with(|a| tools::listing(a)), commands));
            let rows = dynamic(move || {
                if ui.find_tabs.get() {
                    return tools::find_rows(ui).into_element();
                }
                if ui.actions.with(Option::is_some) {
                    return actions::rows(ui, true);
                }
                let typed = ui.address.with(|a| !a.trim().is_empty() && ui.snap.with(|s| *a != s.url));
                if typed {
                    suggestion_rows(ui, ui.address, true, opening).into_element()
                } else if ui.address.with(|a| browser_core::palette::sectioned(a)) {
                    section_rows(ui, ui.address, true, opening).into_element()
                } else {
                    view().into_element()
                }
            });
            let card = view()
                .flex_col()
                .w(px(PALETTE_WIDTH))
                .rounded(px(Theme::radius_card()))
                .lifted((18., 48.))
                .overflow_hidden()
                .child(head)
                .child(invalid_note(ui))
                .child(rows)
                .child(tarn_nsh_shared::toolbar::palette_footer(move || ui.actions.with(Option::is_some)));
            let dim = nsh_base::button()
                .accessibility_label(move || (!ui.new_tab_card.get()).then(|| SharedString::from("Close")))
                .on_press(move || {
                    if !ui.new_tab_card.get_untracked() {
                        close_palette(ui);
                    }
                })
                .absolute()
                .inset_0()
                .bg(rgba(PALETTE_DIM));
            let leaving = move || !ui.editing.get();
            view()
                .flex_col()
                .flex_1()
                .relative()
                .items_center()
                .pointer_events(move || if leaving() { PointerEvents::None } else { PointerEvents::Auto })
                .child(dim.bind_motion(&fade))
                .child(view().flex_grow(1.))
                .child(tarn_nsh_shared::motion::popping_up_while(card, leaving))
                .child(view().flex_grow(6.))
        },
    )
}

fn chip<M>(name: impl IntoProp<Option<SharedString>, M>, on: impl Fn() + 'static) -> nsh_base::ButtonElement {
    controls::pressable(name, on).h(px(28.)).px(px(10.)).rounded(px(Theme::radius_control(28.))).text_color(Theme::muted())
}

fn chip_content(name: &'static str) -> View {
    view().flex_row().items_center().gap(px(6.)).tooltip(controls::tip(name, Placement::Top))
}

fn start_card(ui: Ui) -> AnyElement {
    when(
        move || ui.snap.with(|s| s.blank && s.deck.is_none()) && ui.panel.get() == Panel::None && !ui.editing.get(),
        move || {
            let opening = motion::Opening::default();
            opening.open();
            if ui.snap.with_untracked(|s| s.devtools) {
                devtools::refresh_servers(ui);
            }
            if browser_core::palette::sectioned(&ui.command.get_untracked()) {
                fill_sections(ui);
            }
            let field = input()
                .value(move || ui.command.get())
                .on_key_press(|_: &str| tarn_nsh_shared::motion::touched())
                .on_change(move |v: &str| {
                    let _span = engine::startup::span(engine::startup::PALETTE_QUERY);
                    // A new query reads the history again, so visits since the last one show.
                    if ui.command.with_untracked(String::is_empty) {
                        load_history(ui);
                    }
                    if let Some(full) = read(ui, |b| b.expand_snippet(v)).flatten() {
                        return set_caret_at_end(ui.command, ui.command_ref, full);
                    }
                    ui.command.set(v.to_owned());
                    ui.actions.set(None);
                    ui.invalid.set(false);
                    ui.sections.set(if browser_core::palette::sectioned(v) { tools::sections(ui, &history(ui)) } else { Vec::new() });
                    show_suggestions(ui, crate::input::suggestions(&history(ui), &[], v, SUGGESTIONS), v, ui.command);
                })
                .on_selection_change(move |s: &Selection| ui.selection.set((s.start, s.end)))
                .on_submit(move |v: &str| {
                    submit(ui, ui.command, v.to_owned());
                    ui.command.set(String::new());
                })
                .placeholder("Search or enter address")
                .placeholder_color(Theme::faint)
                .label("Search or enter address")
                .auto_focus(true)
                .element_ref(&ui.command_ref)
                .flex_1()
                .text_size(px(TEXT_TITLE))
                .text_color(Theme::text());
            let typing = move || !ui.command.with(|c| c.trim().is_empty()) && ui.actions.with(Option::is_none);
            let footer = move || {
                let dot =
                    view().w(px(8.)).h(px(8.)).rounded_full().bg(move || ui.snap.with(|s| Theme::profile_color(&s.profile_color).unwrap_or(Theme::faint())));
                view()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .px_3()
                    .pb_3()
                    .child(
                        chip(
                            move || Some(SharedString::from(ui.snap.with(|s| format!("Space: {}", s.space_name)))),
                            move || {
                                if let Some(key) = read(ui, |b| b.model.current_space().map(|s| (s.private, s.space.id))).flatten() {
                                    show(ui, Panel::SpaceMenu(key));
                                }
                            },
                        )
                        .sunken()
                        .child(
                            chip_content("Space Options")
                                .child(dot)
                                .child(icons::icon(icons::FOLDER, 12.))
                                .child(small(move || ui.snap.with(|s| s.space_name.clone())))
                                .child(chrome::separate_mark(ui)),
                        ),
                    )
                    .child(
                        chip(
                            move || Some(SharedString::from(ui.snap.with(|s| format!("Shield level: {}", panels::capitalised(&s.level))))),
                            move || show(ui, Panel::ShieldLevel),
                        )
                        .bg(Secure::chip())
                        .shadow(tarn_nsh_shared::theme::secure_sink())
                        .smooth()
                        .hover(|s| s.bg(Secure::hover()))
                        .active(|s| tarn_nsh_shared::motion::pressed(s.bg(Secure::pressed())))
                        .text_color(Secure::muted())
                        .font_family(SYSTEM_FONT)
                        .child(
                            chip_content("Shield Level")
                                .child(icons::icon(icons::SHIELD, 12.))
                                .child(small(move || ui.snap.with(|s| panels::capitalised(&s.level))).text_color(Secure::muted())),
                        ),
                    )
            };
            let input_row = shaking(ui, view())
                .flex_row()
                .items_center()
                .gap_3()
                .px_4()
                .h(px(54.))
                .text_color(Theme::muted())
                .child(icons::icon(icons::SEARCH, 17.))
                .child(field);
            let card = view().flex_col().w(px(CARD_WIDTH)).rounded(px(Theme::radius_card())).bg(Theme::surface()).raised();
            let card = tarn_nsh_shared::glass::behind(card, Theme::radius_card(), Theme::surface, || false)
                .child(input_row)
                .child(invalid_note(ui))
                .child(when(typing, move || suggestion_rows(ui, ui.command, false, opening).mb_1().border_t_1().border_color(Theme::hairline())))
                .child(when(
                    move || !typing() && ui.actions.with(Option::is_none) && ui.sections.with(|s| !s.is_empty()),
                    move || section_rows(ui, ui.command, false, opening).mb_1().border_t_1().border_color(Theme::hairline()),
                ))
                .child(when(
                    move || ui.actions.with(Option::is_some),
                    move || view().mb_1().border_t_1().border_color(Theme::hairline()).child(actions::rows(ui, false)),
                ))
                .child(when(move || !typing(), footer))
                .child(when(typing, move || tarn_nsh_shared::toolbar::palette_footer(move || ui.actions.with(Option::is_some))));
            let placed = signal(browser_core::backdrop::Rect::default());
            let column = view()
                .flex_col()
                .flex_1()
                .items_center()
                .px_4()
                .pointer_events(PointerEvents::BoxNone)
                .child(view().flex_grow(0.22_f32))
                .child(
                    view()
                        .flex_col()
                        .items_center()
                        .pointer_events(PointerEvents::BoxNone)
                        .on_layout(move |b: &Bounds<Points>| placed.set(tarn_nsh_shared::backdrop::rect(b)))
                        .child(themed(move || Some(icons::start_logo(ui.snap.with(|s| s.original_logo), tarn_nsh_shared::controls::START_MARK))))
                        .child(view().relative().mt(px(22.)).child(tarn_nsh_shared::search_fx::search_fx(54.)).child(card))
                        .child(view().w(px(CARD_WIDTH)).child(devtools::server_strip(ui)))
                        .child(view().w(px(CARD_WIDTH)).mt(px(22.)).child(dynamic(move || if typing() { None } else { start_pins(ui) })))
                        .child(quick_links::row(ui)),
                )
                .child(view().flex_grow(0.78_f32));
            view().flex_col().flex_1().relative().child(tarn_nsh_shared::backdrop::backdrop(move || placed.get())).child(column)
        },
    )
    .into_element()
}

fn start_pins(ui: Ui) -> Option<View> {
    let pins = ui.snap.with(|s| {
        s.start_pins
            .iter()
            .filter_map(|r| match r.kind {
                RowKind::Tab(key) => {
                    let open: Box<dyn Fn()> = Box::new(move || act(ui, |b| b.activate(key)));
                    Some((r.label.clone(), r.host.clone(), ui.icons.with(|i| i.find(&r.host)).map(|icon| icon.to_string()), open))
                }
                _ => None,
            })
            .collect()
    });
    tarn_nsh_shared::controls::start_pins(pins)
}

pub fn bar() -> View {
    view().flex_row().items_center().gap_2().min_h(px(42.)).pl(px(16.)).pr_2().py_1().mb_2().rounded(px(Theme::radius_control(42.))).surface()
}

pub(super) fn text_field_multiline(value: Signal<Option<String>>, name: &str, placeholder: &str) -> nsh_base::Input {
    input()
        .value(move || value.get().unwrap_or_default())
        .on_change(move |v: &str| value.set(Some(v.to_owned())))
        .multiline(true)
        .placeholder(placeholder.to_owned())
        .placeholder_color(Theme::faint)
        .label(name.to_owned())
        .h(px(96.))
        .px(px(10.))
        .py(px(6.))
        .rounded(px(Theme::radius_row()))
        .sunken()
        .border_1()
        .border_color(Theme::clear())
        .focus(|s| s.border_color(Theme::accent_text()))
        .text_color(Theme::text())
}

pub(super) fn text_field(value: Signal<String>, name: &str, width: f32) -> nsh_base::Input {
    bound_field(move || value.get(), move |v| value.set(v), name, width)
}

pub(super) fn bound_field(value: impl Fn() -> String + 'static, change: impl Fn(String) + 'static, name: &str, width: f32) -> nsh_base::Input {
    input()
        .value(value)
        .on_change(move |v: &str| change(v.to_owned()))
        .placeholder(name.to_owned())
        .placeholder_color(Theme::faint)
        .label(name.to_owned())
        .w(px(width))
        .h(px(26.))
        .px(px(10.))
        .rounded(px(Theme::radius_row()))
        .sunken()
        .border_1()
        .border_color(Theme::clear())
        .focus(|s| s.border_color(Theme::accent_text()))
        .text_color(Theme::text())
}

fn notice_bar(ui: Ui) -> AnyElement {
    dynamic(move || {
        let notice = ui.snap.with(|s| s.notice.clone())?;
        let dismiss = move || act(ui, |b| b.notice = None);
        let (message, buttons): (String, Vec<AnyElement>) = match notice {
            Notice::Message(m) => (m, vec![pill("Dismiss", dismiss).into_element()]),
            Notice::Open { message, .. } => (
                message,
                vec![
                    secure_button("Open Anyway", move || act(ui, Browser::open_anyway), true).into_element(),
                    secure_button("Dismiss", dismiss, false).into_element(),
                ],
            ),
            Notice::NewTab { message, .. } => (
                message,
                vec![
                    controls::accent_pill("Open in New Tab", move || act(ui, Browser::open_blocked_popup)).into_element(),
                    pill("Dismiss", dismiss).into_element(),
                ],
            ),
            Notice::External { url, origin } => {
                let message =
                    if origin.is_empty() { format!("Open “{url}” in another app?") } else { format!("{origin} wants to open “{url}” in another app") };
                let open = secure_button(
                    "Open",
                    move || {
                        drop(open_url(url.clone()));
                        dismiss();
                    },
                    true,
                );
                (message, vec![open.into_element(), secure_button("Cancel", dismiss, false).into_element()])
            }
        };
        if buttons.len() == 1 {
            return Some(bar().child(label(message).flex_1().truncate()).children(buttons));
        }
        let surface = secure_surface(Theme::radius_control(42.)).flex_row().items_center().gap_2().min_h(px(42.)).pl(px(16.)).pr_2().py_1().mb_2();
        Some(surface.shadow(Theme::elevation(4., 12.)).child(body(message).text_color(Secure::text()).flex_1().truncate()).children(buttons))
    })
}

/// What is typed into a prompt card's fields; the tab's prompt bar and the link peek each have their own.
#[derive(Clone, Copy)]
pub(super) struct Answers {
    text: Signal<String>,
    user: Signal<String>,
    password: Signal<String>,
}

impl Answers {
    fn new() -> Self {
        Answers { text: signal(String::new()), user: signal(String::new()), password: signal(String::new()) }
    }

    pub(super) fn take(self) -> (String, String, String) {
        let answers = (self.text.get_untracked(), self.user.get_untracked(), self.password.get_untracked());
        self.text.set(String::new());
        self.user.set(String::new());
        self.password.set(String::new());
        answers
    }
}

fn answer_prompt(ui: Ui, id: u64, accept: bool) {
    let (t, u, p) = ui.answers.take();
    act(ui, |b| b.answer(id, accept, false, &t, &u, &p));
}

fn always_allow(ui: Ui, id: u64) {
    ui.answers.take();
    act(ui, |b| b.answer(id, true, true, "", "", ""));
}

fn silence_prompt(ui: Ui, id: u64) {
    ui.answers.take();
    act(ui, |b| b.silence(id));
}

/// Enter, not held, accepts an alert or a confirm only while neither a field nor the page has the
/// keyboard, so typing cannot answer it; a permission prompt stays pointer-only.
fn prompt_enter(ui: Ui, prompt: Memo<Option<browser_core::prompts::Prompt>>, card: ElementRef) -> AnyElement {
    let inside = tarn_nsh_shared::confirm::focus_within(card);
    dynamic(move || {
        let id = prompt.with(|p| p.as_ref().filter(|p| browser_core::prompts::return_answers(&p.kind)).map(|p| p.id))?;
        (!ui.editing.get() && !ui.finding.get() && ui.panel.get() == Panel::None && !ui.confirmations.showing())
            .then(|| tarn_nsh_shared::confirm::return_in_card(inside, move || answer_prompt(ui, id, true)))
    })
    .into_element()
}

/// A page's question: its origin, what it asks and its fields, with Block, the answers and, for a
/// permission the site may keep, Always Allow.
pub(super) fn prompt_card(
    answers: Answers,
    prompt: &browser_core::prompts::Prompt,
    reply: impl Fn(bool) + Copy + 'static,
    silence: impl Fn() + 'static,
    always: Option<impl Fn() + 'static>,
) -> View {
    let ask = prompt.ask();
    let glyph = icons::glyph(browser_core::glyphs::glyph(&prompt.kind));
    let message = prompt.message.clone().filter(|m| !m.is_empty()).or_else(|| browser_core::prompts::meaning(&prompt.kind).map(str::to_owned));
    if prompt.kind == "text" && answers.text.get_untracked().is_empty() {
        answers.text.set(prompt.default.clone().unwrap_or_default());
    }
    let fields: Vec<AnyElement> = match prompt.kind.as_str() {
        "text" => vec![text_field(answers.text, "Answer", 320.).into_element()],
        "credentials" => {
            vec![text_field(answers.user, "User name", 320.).into_element(), text_field(answers.password, "Password", 320.).masked(true).into_element()]
        }
        _ => Vec::new(),
    };
    let (accept, decline) = match prompt.kind.as_str() {
        "alert" => ("OK", None),
        "credentials" => ("Sign In", Some("Cancel")),
        "camera" | "microphone" | "location" => ("Allow Once", Some("Deny")),
        "resend form" => ("Send Again", Some("Cancel")),
        _ => ("OK", Some("Cancel")),
    };
    let resend = prompt.kind == "resend form";
    let remember = always.is_some();
    let buttons = view()
        .flex_row()
        .items_center()
        .gap_2()
        .children((!resend).then(|| tarn_nsh_shared::controls::secure_ghost("Block requests from this page", silence)))
        .children(decline.map(|name| tarn_nsh_shared::controls::secure_ghost(name, move || reply(false))))
        .child(
            secure_button(accept, move || reply(true), !remember && !resend)
                .child(browser_core::prompts::return_answers(&prompt.kind).then(tarn_nsh_shared::controls::return_hint).flatten()),
        )
        .children(always.map(|always| secure_button("Always Allow", always, true)));
    let insecure = prompt.insecure.then(|| body("This connection is not secure: the password would be sent unencrypted.").text_color(Secure::warning()));
    let tile = tarn_nsh_shared::controls::tinted_tile(glyph, 32., if glyph == icons::TRIANGLE_ALERT { Secure::warning() } else { Secure::accent() });
    let words = view()
        .flex_col()
        .flex_1()
        .min_w(px(0.))
        .gap(px(2.))
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_baseline()
                .gap_1()
                .child(body(prompt.origin.clone()).font_weight(FontWeight::BOLD).text_color(Secure::text()))
                .child(body(ask).text_color(Secure::muted())),
        )
        .children(insecure)
        .children(message.map(|m| small(m).text_color(Secure::muted())))
        .children(fields);
    secure_surface(PROMPT_RADIUS)
        .flex_row()
        .items_center()
        .gap_3()
        .px_3()
        .py(px(10.))
        .shadow(Theme::elevation(6., 18.))
        .role(AccessibilityRole::Alert)
        .child(tile)
        .child(words)
        .child(buttons)
}

fn prompt_bar(ui: Ui) -> AnyElement {
    let shown = computed(move || ui.snap.with(|s| s.prompt.clone()));
    let card_ref = element_ref();
    #[cfg(test)]
    key_tests::CARD.set(Some(card_ref));
    let enter = prompt_enter(ui, shown, card_ref);
    let card = dynamic(move || {
        drop(ui.answers.take());
        let prompt = shown.get()?;
        let id = prompt.id;
        if prompt.kind == crate::browser::extensions::PROMPT_KIND {
            return Some(extensions::site_prompt(ui, &prompt));
        }
        let remember = prompt.is_permission() && read(ui, |b| b.remembers(&prompt)).unwrap_or(false);
        let always = remember.then_some(move || always_allow(ui, id));
        let card = prompt_card(ui.answers, &prompt, move |accept| answer_prompt(ui, id, accept), move || silence_prompt(ui, id), always);
        let card = if prompt.is_permission() { tarn_nsh_shared::request::pointing_card(ui.pointer, card) } else { card };
        Some(tarn_nsh_shared::motion::popping_up(view().element_ref(&card_ref).mb_2().child(card)))
    });
    view().child(enter).child(card).into_element()
}

fn reader_label(ui: Ui) -> &'static str {
    if ui.snap.with(|s| s.reader.is_some()) { "Hide Reader" } else { "Show Reader" }
}

fn close_find(ui: Ui) {
    ui.finding.set(false);
    ui.find.set(String::new());
    act(ui, Browser::clear_find);
}

fn find_again(ui: Ui, backwards: bool) {
    if ui.finding.get_untracked() {
        let text = ui.find.get_untracked();
        act(ui, |b| b.find(&text, backwards));
    }
}

fn find_bar(ui: Ui) -> AnyElement {
    let matches = move || browser_core::find::count_label(ui.snap.with(|s| s.found).map(|n| n as usize).filter(|_| !ui.find.with(String::is_empty)), None);
    when(
        move || ui.finding.get(),
        move || {
            let field = input()
                .value(move || ui.find.get())
                .on_change(move |v: &str| {
                    ui.find.set(v.to_owned());
                    let text = v.to_owned();
                    if text.is_empty() {
                        return act(ui, Browser::clear_find);
                    }
                    peek::later(ui, browser_core::find::TYPING_DELAY, move || {
                        if ui.finding.get_untracked() && ui.find.with_untracked(|t| *t == text) {
                            act(ui, |b| b.find_typed(&text));
                        }
                    });
                })
                .on_submit(move |_: &str| find_again(ui, false))
                .placeholder("Find in page")
                .placeholder_color(Theme::faint)
                .label("Find in page")
                .auto_focus(true)
                .element_ref(&ui.find_ref)
                .flex_1()
                .text_color(Theme::text());
            let previous = format!("Previous match ({})", crate::shortcuts::display(crate::shortcuts::FIND_PREVIOUS));
            let next = format!("Next match ({})", crate::shortcuts::display(crate::shortcuts::FIND_NEXT));
            let pill = view().flex_row().items_center().gap_2().w(px(FIND_WIDTH)).h(px(36.)).pl_3().pr_1().rounded(px(FIND_RADIUS)).lifted((6., 18.));
            let pill = tarn_nsh_shared::glass::behind(pill, FIND_RADIUS, Theme::surface, || false)
                .text_color(Theme::muted())
                .child(icons::icon(icons::SEARCH, 14.))
                .child(tarn_nsh_shared::motion::shake_on(move || ui.snap.with(|s| s.found == Some(0)), field))
                .child(small(matches).text_color(move || if ui.snap.with(|s| s.found == Some(0)) { Theme::danger() } else { Theme::faint() }))
                .child(view().w(px(1.)).h(px(18.)).bg(Theme::hairline()))
                .child(controls::icon_button_at(icons::CHEVRON_UP, &previous, Placement::Left, move || find_again(ui, true)))
                .child(controls::icon_button_at(icons::CHEVRON_DOWN, &next, Placement::Left, move || find_again(ui, false)))
                .child(controls::icon_button_at(icons::CLOSE, "Close find bar (Esc)", Placement::Left, move || close_find(ui)));
            view().flex_row().justify_end().mb_2().child(tarn_nsh_shared::motion::popping_up(pill))
        },
    )
    .into_element()
}

fn error_bar(ui: Ui) -> AnyElement {
    dynamic(move || {
        let error = ui.snap.with(|s| s.error.clone())?;
        Some(
            bar()
                .child(body(format!("This page could not be loaded: {error}")).text_color(Theme::danger()).flex_1().truncate())
                .child(controls::accent_pill("Retry", move || act(ui, |b| b.reload())))
                .child(pill("Dismiss", move || act(ui, |b| b.dismiss_error()))),
        )
    })
}

fn hang_bar(ui: Ui) -> AnyElement {
    dynamic(move || {
        ui.snap.with(|s| s.hung && s.error.is_none()).then(|| {
            bar()
                .child(body(engine::lifecycle::HANG_NOTE).text_color(Theme::warning()).flex_1().truncate())
                .child(pill("Wait", move || act(ui, |b| b.wait_for_page())))
                .child(controls::accent_pill("Reload", move || act(ui, |b| b.reload_hung())))
        })
    })
}

fn content(ui: Ui) -> View {
    let covered = move || {
        ui.snap.with(|s| {
            s.blank
                || s.reader.is_some()
                || s.blocked.is_some()
                || s.cert.is_some()
                || s.https.is_some()
                || s.json.is_some()
                || s.switcher.is_some()
                || s.deck.is_some()
        }) || ui.panel.get() != Panel::None
            || ui.editing.get()
    };
    let bare = move || covered() || ui.snap.with(|s| s.split.is_some() || s.fullscreen);
    view()
        .flex_col()
        .flex_1()
        .rounded(px(Theme::radius_page()))
        .overflow_hidden()
        .bg(move || if bare() { rgba(0) } else { Theme::page() })
        .border_1()
        .border_color(move || if bare() { rgba(0) } else { Theme::surface_edge() })
        .child(themed(move || palette(ui)))
        .child(when(move || !ui.editing.get(), move || panels::panel_view(ui)))
        .child(themed(move || tools::reader_view(ui)))
        .child(themed(move || devtools::json_view(ui)))
        .child(themed(move || devtools::source_view(ui)))
        .child(themed(move || start_card(ui)))
        .child(themed(move || blocking::page(ui)))
        .child(themed(move || blocking::cert_page(ui)))
        .child(themed(move || blocking::https_page(ui)))
        .child(switcher::layer(ui))
        .child(deck::layer(ui))
        .child(
            web_views(ui)
                .flex_grow(move || if covered() { 0.0_f32 } else { 1.0 })
                .h(px(0.0))
                .w(move || ui.slide.held().map_or(Length::Auto, |w| Length::Definite(px(w).into()))),
        )
}

/// Actions on the active tab's page, which do nothing while no tab is open.
const NEED_A_TAB: [Action; 16] = [
    Action::TogglePin,
    Action::Find,
    Action::ZoomIn,
    Action::ZoomOut,
    Action::ZoomReset,
    Action::CopyLink,
    Action::CopyCleanLink,
    Action::CopyMarkdownLink,
    Action::TakeScreenshot,
    Action::ToggleReader,
    Action::Print,
    Action::BookmarkTab,
    Action::ToggleSplitView,
    Action::FocusNextPane,
    Action::FocusPreviousPane,
    Action::SwapPanes,
];

fn run_action(ui: Ui, action: Action) {
    tarn_nsh_shared::motion::touched();
    if NEED_A_TAB.contains(&action) && !ui.snap.with_untracked(|s| s.tab) {
        return;
    }
    match action {
        Action::NewTab => new_tab(ui),
        Action::OpenLocation => {
            if ui.panel.get_untracked() != Panel::None {
                show(ui, Panel::None);
            }
            open_palette(ui);
        }
        Action::OpenFile => open_file(ui),
        Action::CloseTab => act_moving(ui, |b| b.model.active.into_iter().for_each(|k| b.close_tab(k))),
        Action::ReopenClosedTab => {
            animate_next(POP);
            act(ui, |b| b.reopen());
        }
        Action::NextTab => act(ui, |b| b.cycle(true)),
        Action::PreviousTab => act(ui, |b| b.cycle(false)),
        Action::RecentTab | Action::RecentTabBack => switcher::press(ui, action == Action::RecentTab),
        Action::TogglePin => act(ui, |b| b.model.active.into_iter().for_each(|k| b.pin_toggle(k))),
        Action::BurnerTab => tools::run(ui, tools::Command::BurnerTab),
        Action::NewGroup => groups::new_group(ui, None),
        Action::Reload => reload(ui),
        Action::Back if ui.panel.get_untracked() == Panel::Setup => onboarding::back(ui),
        Action::Back => act(ui, |b| b.back()),
        Action::Forward => act(ui, |b| b.forward()),
        Action::Find => {
            if ui.snap.with_untracked(|s| s.reader.is_some()) {
                tools::close_reader(ui);
            }
            ui.finding.set(true);
            ui.find_ref.focus();
        }
        Action::FindInTabs => tools::open_find_tabs(ui),
        Action::ZoomIn => act(ui, |b| b.zoom(1)),
        Action::ZoomOut => act(ui, |b| b.zoom(-1)),
        Action::ZoomReset => act(ui, |b| b.zoom(0)),
        Action::CopyLink => tools::copy_link(ui, false),
        Action::CopyCleanLink => tools::copy_link(ui, true),
        Action::TakeScreenshot => act(ui, Browser::take_screenshot),
        Action::ToggleReader => act(ui, |b| b.toggle_reader()),
        Action::ToggleInspector if !ui.snap.with_untracked(no_page) => act(ui, Browser::toggle_inspector),
        Action::ToggleInspector => {}
        Action::Print => act(ui, Browser::print),
        Action::BookmarkTab => library::bookmark_tab(ui, None),
        Action::ManageBookmarks => show(ui, Panel::Bookmarks(None)),
        Action::ShowHistory => show(ui, Panel::History),
        Action::ToggleDownloads => show(ui, Panel::Downloads),
        Action::ToggleSidebar => toggle_sidebar(ui),
        Action::ToggleTabsOnTop => toggle_placement(ui, TabPlacement::Top),
        Action::NewSpace => show(ui, Panel::NewSpace),
        Action::PrivateSpace => act(ui, |b| b.private_space()),
        Action::Settings => show(ui, Panel::Settings),
        Action::NewWindow => new_window(ui),
        Action::ToggleSplitView => act(ui, Browser::toggle_split),
        Action::FocusNextPane => act(ui, |b| b.focus_pane(true)),
        Action::FocusPreviousPane => act(ui, |b| b.focus_pane(false)),
        Action::SwapPanes => act(ui, Browser::swap_panes),
        Action::RotateSplitLayout => act(ui, |b| b.model.active.into_iter().for_each(|k| b.rotate_split(k))),
        Action::RemoveFromSplitView => act(ui, |b| b.model.active.into_iter().for_each(|k| b.leave_split(k))),
        Action::CloseAllTabs => act_moving(ui, Browser::close_all_tabs),
        Action::LastTab => act(ui, |b| b.slot(9)),
        Action::CopyMarkdownLink => tools::copy_page(ui, true),
        Action::ToggleShortcuts => show(ui, Panel::Shortcuts),
        Action::ToggleLibrary => show(ui, Panel::Library),
        Action::Minimize => {
            if let Some(here) = WINDOW_REFS.with_borrow(|refs| refs.get(&ui.window).cloned()) {
                here.minimize();
            }
        }
        Action::CloseWindow => {
            if let Some(here) = WINDOW_REFS.with_borrow(|refs| refs.get(&ui.window).cloned()) {
                close_window(ui, &here);
            }
        }
        Action::ReloadFromOrigin if !ui.snap.with_untracked(no_page) => act(ui, Browser::reload_from_origin),
        Action::ReloadFromOrigin => {}
        Action::CommandBar
        | Action::StopLoading
        | Action::FindNext
        | Action::FindPrevious
        | Action::PictureInPicture
        | Action::ToggleFullScreen
        | Action::HideTarn
        | Action::HideOthers
        | Action::SelectTab(_)
        | Action::SwitchSpace(_) => {}
    }
}

fn bound_keys(ui: Ui) -> AnyElement {
    dynamic(move || {
        ui.keys_rev.get();
        let stored = untracked(|| read(ui, |b| crate::shortcuts::stored(&b.core.disk))).unwrap_or_default();
        for (keys, action) in crate::shortcuts::keymap(&stored) {
            // Tab counts as a text key, so the switcher would not open from a focused page or field.
            if matches!(action, Action::RecentTab | Action::RecentTabBack) {
                on_key_with(&keys, KeyOptions { when: nsh_core::keymap::When::Always, ..KeyOptions::default() }, move |_| run_action(ui, action));
            } else {
                on_key(&keys, move |_| run_action(ui, action));
            }
        }
        bind_fixed(ui);
        Some(view())
    })
}

/// The suggested keys of the extensions of the window's profile, bound after Tarn's own.
fn extension_keys(ui: Ui) -> AnyElement {
    let bound = computed(move || {
        ui.rev.get();
        ui.keys_rev.get();
        untracked(|| read(ui, Browser::extension_keys)).unwrap_or_default()
    });
    dynamic(move || {
        for (keys, row) in bound.get() {
            on_key(&keys, move |_| extensions::run_row(ui, row.clone()));
        }
        Some(view())
    })
}

fn escape(ui: Ui) {
    if capture::cancel(ui) || actions::close(ui) {
        return;
    }
    if ui.find_tabs.get_untracked() {
        tools::close_find_tabs(ui);
    } else if ui.editing.get_untracked() {
        close_palette(ui);
    } else if ui.snap.with_untracked(|s| s.link_peek.is_some()) {
        link_peek::close(ui);
    } else if ui.panel.get_untracked() == Panel::Shortcuts && ui.shortcut_edit.get_untracked().is_some() {
        ui.shortcut_edit.set(None);
        act(ui, |_| {});
    } else if let Some(id) = ui.snap.with_untracked(|s| s.prompt.as_ref().map(|p| p.id)) {
        answer_prompt(ui, id, false);
    } else if ui.finding.get_untracked() {
        close_find(ui);
    } else if ui.ext_popup.get_untracked().is_some() {
        extensions::show_popup(ui, None);
    } else if ui.panel.get_untracked() == Panel::Setup {
        onboarding::close(ui);
    } else if ui.panel.get_untracked() != Panel::None {
        show(ui, Panel::None);
    } else if ui.snap.with_untracked(|s| s.reader.is_some()) {
        tools::close_reader(ui);
    } else {
        act(ui, |b| {
            if b.toast().is_some() {
                b.dismiss_toast();
            } else if b.active_page().is_some_and(|p| p.loading) {
                b.stop();
            }
        });
        if let Some(key) = ui.snap.with_untracked(|s| s.views.iter().find(|v| v.active).map(|v| v.key))
            && let Some(r) = REFS.with_borrow(|refs| refs.get(&(ui.window, key)).map(|(_, r)| *r))
        {
            r.command("pickCancel", JsonValue::Null);
        }
    }
}

/// F6 and Shift+F6: moves the keyboard between the page, the address field and the sidebar.
/// The active tab's page; in split view the pane that has the focus.
fn active_page(ui: Ui) -> Option<ElementRef> {
    let focused = read(ui, |b| b.model.active).flatten();
    let page = ui.snap.with_untracked(|s| {
        let shown = || s.views.iter().filter(|v| v.active);
        shown().find(|v| Some(v.key) == focused).or_else(|| shown().next()).map(|v| v.key)
    });
    page.and_then(|key| REFS.with_borrow(|refs| refs.get(&(ui.window, key)).map(|(_, r)| *r)))
}

/// Gives the keyboard to the active tab's page.
fn focus_page(ui: Ui) {
    active_page(ui).into_iter().for_each(|r| r.command("focus", JsonValue::Null));
}

fn cycle_focus(ui: Ui, back: bool) {
    use browser_core::focus::{Region, next_region};
    let editing = ui.editing.get_untracked();
    let from = if editing {
        Region::Address
    } else if ui.row_focus.with_untracked(Option::is_some) {
        Region::Sidebar
    } else {
        Region::Page
    };
    let page = active_page(ui);
    let sidebar = ui.sidebar.get_untracked() && !ui.snap.with_untracked(|s| s.fullscreen);
    let to = next_region(from, back, page.is_some(), sidebar);
    if to != Region::Address && editing {
        close_palette(ui);
    }
    match to {
        Region::Address => open_palette(ui),
        Region::Page => focus_page(ui),
        Region::Sidebar => {
            let target = ui.snap.with_untracked(|s| {
                let order = keyboard_order(s);
                active_row(s.tiles.iter().chain(&s.rows)).filter(|id| order.contains(id)).or_else(|| order.into_iter().next())
            });
            if let Some((_, r)) = target.and_then(|id| ROW_REFS.with_borrow(|refs| refs.get(&(ui.window, id)).cloned())) {
                r.focus();
            }
        }
    }
}

fn active_row<'a>(mut rows: impl Iterator<Item = &'a snapshot::Row>) -> Option<String> {
    rows.find_map(|r| if r.active && !matches!(r.kind, RowKind::Split(_)) { Some(r.id()) } else { active_row(r.panes.iter()) })
}

fn bind_fixed(ui: Ui) {
    on_key("f5", move |_| reload(ui));
    on_key("f6", move |_| cycle_focus(ui, false));
    on_key("shift+f6", move |_| cycle_focus(ui, true));
    for (keys, down) in [("down", true), ("up", false)] {
        on_key_with(keys, KeyOptions { when: nsh_core::keymap::When::NotEditing, pass_through: true, ..KeyOptions::default() }, move |_| {
            move_row_focus(ui, down)
        });
    }
    on_key_with("mod+z", KeyOptions { when: nsh_core::keymap::When::NotEditing, ..KeyOptions::default() }, move |_| {
        if read(ui, |b| b.model.next_undo_is_sort(&b.core)).unwrap_or(false) {
            tarn_nsh_shared::motion::resort();
        }
        act(ui, Browser::undo);
    });
    on_key(crate::shortcuts::ZOOM_IN_SHIFTED, move |_| run_action(ui, Action::ZoomIn));
    on_key_with("escape", KeyOptions { when: nsh_core::keymap::When::Always, pass_through: true, ..KeyOptions::default() }, move |_| escape(ui));
    for (keys, backwards) in [(crate::shortcuts::FIND_NEXT, false), (crate::shortcuts::FIND_PREVIOUS, true)] {
        on_key(keys, move |_| find_again(ui, backwards));
    }
    for n in 1..=8usize {
        on_key(&format!("mod+{n}"), move |_| act(ui, |b| b.slot(n)));
    }
    for n in 1..=9usize {
        on_key(&format!("alt+{n}"), move |_| {
            space_switch();
            act(ui, |b| b.space_number(n));
        });
    }
}

fn core() -> Rc<Core<Data>> {
    CORE.with_borrow_mut(|core| {
        core.get_or_insert_with(|| {
            let opened = Browser::open_core(&crate::data::root());
            engine::startup::mark("store open");
            crate::data::wipe_retired(&crate::data::root(), &opened.disk);
            crate::filter_updates::start(opened.clone());
            window_icon(browser_core::prefs::ORIGINAL_LOGO.on(&opened.disk));
            opened
        })
        .clone()
    })
}

pub fn refresh_panels() {
    for ui in WINDOWS.with_borrow(Vec::clone) {
        act(ui, |_| {});
    }
}

pub fn themes_changed() {
    let mut windows = WINDOWS.with_borrow(Vec::clone);
    // The window in front applies its space's theme last, so its tokens are the ones shown.
    windows.sort_by_key(|ui| FOCUSED.with(Cell::get) == ui.window);
    for ui in windows {
        act(ui, |b| {
            // A removed theme's spaces are back on Default, and a later theme may take its id.
            b.model.reload_spaces(&b.core);
            b.apply_theme();
        });
        match_backing(ui);
    }
    if let Some(ui) = WINDOWS.with_borrow(|w| w.first().copied()) {
        apply_color_scheme(ui, Theme::is_light());
    }
}

fn match_backing(ui: Ui) {
    let clear = read(ui, |b| b.themes.window != browser_core::theme::Backing::Opaque).unwrap_or_default();
    if let Some(here) = WINDOW_REFS.with_borrow(|refs| refs.get(&ui.window).cloned()) {
        let mut attributes = WindowAttributes::default();
        attributes.transparent = Some(clear);
        here.set(attributes);
    }
}

/// Gives every page the app theme's colour scheme, or the system's while the theme follows it.
fn apply_color_scheme(ui: Ui, light: bool) {
    let follows = read(ui, |b| browser_core::theme::Selection::load(&b.core.disk).match_system).unwrap_or(true);
    crate::webview::set_dark(follows, !light);
}

fn open_settings(ui: Ui, pane: tarn_nsh_shared::panes::Pane) {
    ui.settings_pane.set(pane);
    if ui.panel.get_untracked() == Panel::Settings {
        act(ui, |_| {});
    } else {
        show(ui, Panel::Settings);
    }
}

fn keep_placement(ui: Ui, here: WindowRef) {
    let saved = here.is_main().then(|| read(ui, |b| b.core.disk.setting(PLACEMENT).ok().flatten()).flatten()).flatten();
    if let Some(placement) = saved.and_then(|json| serde_json::from_str::<WindowPlacement>(&json).ok()) {
        here.set_placement(placement);
    }
    effect(move || {
        let Some(state) = here.state() else { return };
        let json = here.is_main().then(|| serde_json::to_string(&state.placement).ok()).flatten();
        let size = state.placement.bounds.size;
        untracked(|| {
            BROWSERS.with_borrow_mut(|windows| {
                let Some(b) = windows.get_mut(&ui.window) else { return };
                if let Some(json) = json
                    && b.core.disk.setting(PLACEMENT).ok().flatten().as_deref() != Some(json.as_str())
                {
                    b.core.disk.set_setting(PLACEMENT, &json).ok();
                }
                b.set_window_size(f64::from(size.width.0), f64::from(size.height.0));
                b.window_changed(state.mode);
            })
        });
    });
}

fn sidebar_swipe(ui: Ui, dx: f32, dy: f32) {
    swipe_paused(ui);
    let Some(shown) = BROWSERS.with_borrow_mut(|w| w.get_mut(&ui.window)?.swiped(dx, dy, std::time::Instant::now(), SIDEBAR_WIDTH)) else { return };
    if !motion::reduced() {
        ui.swipe_offset.set(shown);
    }
    peek::later(ui, crate::browser::swipe::SWIPE_GAP, move || swipe_paused(ui));
}

fn swipe_paused(ui: Ui) {
    let landed = BROWSERS.with_borrow_mut(|w| w.get_mut(&ui.window)?.swipe_paused(std::time::Instant::now(), SIDEBAR_WIDTH, motion::reduced()));
    let Some(landed) = landed else { return };
    let from = match landed {
        Ok((to, start)) => {
            space_switch();
            act(ui, |b| b.switch_space_by_user(to));
            start
        }
        Err(shown) => shown,
    };
    ui.swipe_offset.set(from);
    if from != 0. {
        drop(ui.swipe_offset.spring(0., Spring::new(motion::ms(motion::SLIDE_TO)).damping_ratio(motion::SPRING_DAMPING)));
    }
}

fn new_window(ui: Ui) {
    let (width, height) = read(ui, |b| (b.window().width, b.window().height)).unwrap_or_default();
    open_browser_window(Browser::window_row(&core(), SavedWindow { width, height, ..SavedWindow::default() }), None);
}

pub(crate) fn tear_off(ui: Ui, key: TabKey) {
    let mut torn = None;
    act(ui, |b| {
        torn = b.tear_off(key);
        if torn.is_some() {
            let tab = crate::snapshot::view_tab(key);
            webview::hand_off(&tab, &tab);
        }
    });
    if let Some((row, torn)) = torn {
        open_browser_window(row, Some(torn));
    }
}

fn open_browser_window(row: SavedWindow, torn: Option<browser_core::tabs::Torn>) {
    open_window(browser_window_for(row, torn));
}

fn browser_window_for(row: SavedWindow, torn: Option<browser_core::tabs::Torn>) -> Window {
    let (width, height) = if row.width > 0. && row.height > 0. { (row.width as f32, row.height as f32) } else { WINDOW_SIZE };
    let mut attributes = WindowAttributes::default();
    attributes.close_on_press = Some(false);
    window()
        .title("Tarn")
        .default_size(Size { width: Points(width), height: Points(height) })
        .attributes(attributes)
        .content(move || browser_window(new_ui(row.clone(), torn)))
}

fn close_window(ui: Ui, here: &WindowRef) {
    agent::window_closed(ui);
    if WINDOWS.with_borrow(|windows| windows.len()) <= 1 {
        act(ui, |b| {
            b.burn_agent();
            b.model.release_confined(&b.core);
        });
        return quit();
    }
    retire_window(ui, here);
}

/// The agent's session closed its window; the last one makes way for a new window, not a quit.
fn close_agent_window(ui: Ui, here: &WindowRef) {
    if WINDOWS.with_borrow(|windows| windows.len()) <= 1 {
        open_browser_window(Browser::window_row(&core(), SavedWindow::default()), None);
    }
    retire_window(ui, here);
}

fn retire_window(ui: Ui, here: &WindowRef) {
    extensions::show_popup(ui, None);
    extensions::close_side(ui);
    act(ui, Browser::close_window);
    BROWSERS.with_borrow_mut(|windows| windows.remove(&ui.window));
    WINDOWS.with_borrow_mut(|windows| windows.retain(|w| w.window != ui.window));
    crate::memory::forget_critical(ui.window);
    WINDOW_REFS.with_borrow_mut(|refs| refs.remove(&ui.window));
    ui.open.set(false);
    here.close();
}

fn icon_data(ui: Ui, key: TabKey, data: JsonValue) {
    let text = data["text"].as_str().unwrap_or_default().to_owned();
    drop(spawn(async move {
        let png = blocking(move || engine::favicon::normalize(&text)).await.ok().flatten();
        act_quietly(ui, |b| b.on_icon_event(key, &data, png));
    }));
}

fn route_downloads() {
    let mut downloads = webview::session::route();
    drop(spawn(async move {
        while let Some((tab, data)) = downloads.next().await {
            crate::extensions::download_event(&data);
            let (key, mini) = (snapshot::tab_key(&tab), snapshot::mini_owner(&tab));
            let Some(private) = key.map(|k| k.private).or(mini.map(|(private, _)| private)) else { continue };
            let owner = move |b: &Browser| match key {
                Some(key) => b.model.profile_of(&b.core, key),
                None => mini.filter(|m| b.model.spaces.iter().any(|s| (s.private, s.space.profile_id) == *m)).map(|(_, profile)| profile),
            };
            let mut recorded = false;
            for ui in WINDOWS.with_borrow(Vec::clone) {
                act(ui, |b| recorded |= b.on_download_of(private, owner, &data, !recorded));
            }
        }
    }));
}

fn next_window() -> u64 {
    NEXT_WINDOW.with(|n| {
        n.set(n.get() + 1);
        n.get()
    })
}

fn themes(core: &Core<Data>) -> crate::browser::themes::Themes {
    BROWSERS
        .with_borrow(|windows| windows.values().next().map(|b| b.themes.clone()))
        .unwrap_or_else(|| crate::browser::themes::Themes::open(&core.disk, &crate::data::root().join("filters")))
}

/// Opens an AI agent's window (S31); false when its profile or space could not be made.
fn open_agent_window(opening: u64, profile: Option<store::Id>) -> bool {
    let core = core();
    let Some(browser) = Browser::new_agent(core.clone(), SavedWindow::default(), themes(&core), profile) else { return false };
    let browser = Cell::new(Some(browser));
    let mut attributes = WindowAttributes::default();
    attributes.close_on_press = Some(false);
    open_window(window().title("Tarn").default_size(Size { width: Points(WINDOW_SIZE.0), height: Points(WINDOW_SIZE.1) }).attributes(attributes).content(
        move || match browser.take() {
            Some(browser) => {
                let ui = ui_for(next_window(), browser);
                let shown = browser_window(ui);
                agent::opened(ui, opening);
                shown
            }
            None => view().into_element(),
        },
    ));
    true
}

fn new_ui(row: SavedWindow, torn: Option<browser_core::tabs::Torn>) -> Ui {
    let window = next_window();
    let elsewhere = BROWSERS.with_borrow(|windows| live_elsewhere(windows, window));
    let core = core();
    let themes = themes(&core);
    ui_for(window, Browser::new(core, row, torn, elsewhere, themes))
}

fn ui_for(window: u64, mut browser: Browser) -> Ui {
    crate::webview::filters::prepare_builtin();
    browser.downloads = BROWSERS.with_borrow(|windows| windows.values().next().map(|b| b.downloads.clone())).unwrap_or_default();
    let auto_hide = browser.auto_hide_sidebar() || browser.tab_placement != TabPlacement::Side;
    BROWSERS.with_borrow_mut(|windows| windows.insert(window, browser));
    let ui = Ui {
        window,
        chat: tarn_nsh_shared::assistant::Chat::new(),
        calendar: tarn_nsh_shared::calendar::Calendar::new(),
        live: tarn_nsh_shared::easels::LiveClips::new(),
        assistant: signal(false),
        open: signal(true),
        snap: signal(Snapshot::default()),
        arrived: Default::default(),
        leaving: Default::default(),
        strip_leaving: Default::default(),
        over_tabs: stored(false),
        rested: signal(None),
        slide: motion::Slide::new(!auto_hide),
        swipe_offset: animated_value(0.),
        panes: Default::default(),
        icons: signal(Default::default()),
        panel: signal(Panel::None),
        rev: signal(0),
        sidebar: signal(!auto_hide),
        floated: stored(false),
        address: signal(String::new()),
        typed: signal(String::new()),
        completed: signal(None),
        editing: signal(false),
        new_tab_card: signal(false),
        command: signal(String::new()),
        suggest: signal(Vec::new()),
        tabs: signal(Vec::new()),
        sections: signal(Vec::new()),
        actions: signal(None),
        selection: signal((0, 0)),
        shakes: signal(0),
        invalid: signal(false),
        pasteable: signal(false),
        finding: signal(false),
        find: signal(String::new()),
        address_ref: element_ref(),
        command_ref: element_ref(),
        find_ref: element_ref(),
        answers: Answers::new(),
        peek_answers: Answers::new(),
        find_tabs: signal(false),
        css: signal(None),
        site_more: signal(false),
        css_host: signal(String::new()),
        css_error: signal(None),
        script: signal(None),
        script_error: signal(None),
        qr: signal(None),
        page_history: signal(None),
        keys_rev: signal(0),
        shortcut_edit: signal(None),
        shortcut_text: signal(String::new()),
        shortcut_error: signal(None),
        card_back: signal(false),
        card_shown: signal(false),
        ticked: signal(None),
        reader_size: signal(2),
        reader_width: signal(0),
        reader_speed: signal(0),
        speaking: signal(false),
        speech_paused: signal(None),
        toast_timer: signal(0),
        toast_clock: signal(None),
        pointer: tarn_nsh_shared::request::pointer(PROMPT_RADIUS),
        confirmations: tarn_nsh_shared::confirm::confirmations(),
        toast_hovered: signal(false),
        reloaded: signal(0),
        settings_pane: signal(tarn_nsh_shared::panes::Pane::Profile),
        settings_folds: signal(Vec::new()),
        settings_hit: signal(None),
        settings_search_fold: signal(None),
        settings_refocus: signal(false),
        ext_popup: signal(None),
        ext_side: signal(None),
        remember: signal(false),
        picked: signal(0),
        history: signal(Default::default()),
        tab_menu: signal(None),
        confirm: signal(None),
        rename: signal(String::new()),
        rename_for: signal(String::new()),
        mark_query: signal(String::new()),
        mark_edit: signal(None),
        library_query: signal(String::new()),
        library_focus: signal(None),
        memory_used: signal(None),
        emoji: signal(String::new()),
        emoji_for: signal(String::new()),
        live_source: signal(String::new()),
        space_draft: signal(None),
        area: signal((0., 0.)),
        dragging: signal(None),
        row_focus: signal(None),
        split_drop: signal(None),
        page_drop: signal(None),
        tear_hint: signal(None),
        switcher_shots: signal(HashMap::new()),
        mark_drag: signal(None),
        mark_drop: signal(None),
        size: signal((0., 0.)),
        resizing: signal(None),
        floating: signal(Default::default()),
        hover_card: signal(Default::default()),
        page_overlay: signal(None),
        form: signal(profiles::Form::default()),
        card_name: signal(String::new()),
        card_space: signal(String::new()),
        import: signal(import::State::default()),
        setup: signal(None),
        chats_open: signal(true),
        root: Owner::current(),
    };
    let editing = std::cell::Cell::new(false);
    effect(move || {
        let now = ui.editing.get();
        if editing.replace(now) != now {
            untracked(|| act(ui, |_| {}));
        }
    });
    let finding = std::cell::Cell::new(false);
    effect(move || {
        let now = ui.finding.get();
        if finding.replace(now) != now {
            untracked(|| act_quietly(ui, |_| {}));
        }
    });
    let extensions_open = std::cell::Cell::new(false);
    effect(move || {
        let open = ui.panel.get() == Panel::Settings && tarn_nsh_shared::panes::visible(ui.settings_pane.get(), tarn_nsh_shared::panes::Pane::Extensions);
        if extensions_open.replace(open) && !open {
            untracked(tarn_nsh_shared::extensions::close_store_sheet);
        }
    });
    let appearance_open = std::cell::Cell::new(false);
    effect(move || {
        let open = ui.panel.get() == Panel::Settings && ui.settings_pane.get() == tarn_nsh_shared::panes::Pane::Appearance;
        if appearance_open.replace(open) && !open {
            untracked(tarn_nsh_shared::appearance::close_store_sheet);
        }
    });
    let fitted = std::cell::Cell::new(None);
    effect(move || {
        let area = ui.area.get();
        let wanted = ui.snap.with(|s| (s.responsive, s.views.iter().find(|v| v.active && v.pane.is_none()).map(|v| v.key), s.url.clone()));
        if fitted.replace(Some((area, wanted.clone()))) != Some((area, wanted)) {
            untracked(|| act_quietly(ui, |b| b.fit_responsive(area.0, area.1)));
        }
    });
    let shown_space = std::cell::Cell::new(None);
    effect(move || {
        let space = ui.snap.with(|s| s.space);
        if shown_space.replace(Some(space)).is_some_and(|before| before != space) {
            untracked(|| {
                ui.command.set(String::new());
                clear_suggestions(ui);
                if ui.editing.get() {
                    ui.editing.set(false);
                    ui.address_ref.blur();
                }
            });
        }
    });
    WINDOWS.with_borrow_mut(|windows| windows.push(ui));
    if LAUNCHING.replace(LAUNCHING.get().saturating_sub(1)) == 1 {
        for ui in WINDOWS.with_borrow(Vec::clone) {
            act_quietly(ui, |b| {
                b.archive_unused_tabs();
            });
        }
    }
    ui
}

fn browser_window(ui: Ui) -> AnyElement {
    let here = current_window();
    keep_placement(ui, here.clone());
    WINDOW_REFS.with_borrow_mut(|refs| refs.insert(ui.window, here.clone()));
    engine::startup::mark("first window render");
    match_backing(ui);
    here.on_focus_change(move |focused| {
        if focused {
            FOCUSED.with(|f| f.set(ui.window));
            act(ui, |b| {
                b.sync_shared();
                b.settle_downloads();
                b.follow_space_theme();
            });
        }
    });
    let closing = here.clone();
    here.on_close_press(move |_| close_window(ui, &closing));
    act(ui, |_| {});
    if read(ui, Browser::devtools_on) == Some(true) {
        devtools::refresh_servers(ui);
    }
    let live_before = Cell::new(0);
    sync::start(ui);
    drop(set_interval(SCHEDULE_TICK, move || {
        let windows = WINDOWS.with_borrow(|windows| windows.len());
        let active = untracked(lifecycle) == nsh_core::platform::Lifecycle::Active;
        act_quietly(ui, |b| {
            b.schedule_tick();
            b.idle_tick(windows, Pressure::Normal);
        });
        let live = read(ui, |b| b.model.lifecycle.live().count()).unwrap_or(0);
        if engine::lifecycle::release_memory(live < live_before.replace(live), WAS_ACTIVE.replace(active), active) {
            engine::trim::release_free();
        }
    }));
    crate::memory::on_critical(ui.window, move || {
        let windows = WINDOWS.with_borrow(|windows| windows.len());
        act_quietly(ui, |b| b.idle_tick(windows, Pressure::Critical));
    });
    drop(set_interval(engine::lifecycle::PING_EVERY, move || ping(ui)));
    drop(set_interval(SAMPLE_TICK, move || {
        let reading = ui.snap.with_untracked(|s| s.reader.as_ref().map(|r| r.key));
        if ui.speaking.get_untracked() && ui.speech_paused.get_untracked().is_none_or(|(key, _)| Some(key) != reading) && !crate::speech::speaking() {
            ui.speaking.set(false);
            ui.speech_paused.set(None);
        }
        sample(ui);
    }));
    drop(set_interval(browser_core::closed::ARCHIVE_INTERVAL, move || {
        act_quietly(ui, |b| {
            b.archive_unused_tabs();
        })
    }));
    act(ui, |b| b.schedule_tick());
    for (urls, dropped) in PENDING_LINKS.take() {
        deliver_links(ui, &urls, dropped);
    }
    if let Some(mode) = PENDING_MODE.take() {
        act(ui, mode);
    }
    let launch = LAUNCH_ARGS.take();
    if let Some(mode) = window_mode(&launch) {
        act(ui, mode);
    } else if !launch.is_empty() {
        open_app_links(launch);
    }
    if browser_core::onboarding::needed(&core().disk)
        && read(ui, |b| b.model.agent_profile.is_none()) == Some(true)
        && WINDOWS.with_borrow(|w| w.iter().all(|o| o.window == ui.window || o.setup.with_untracked(Option::is_none)))
    {
        onboarding::open(ui);
        if ui.panel.get_untracked() == Panel::Setup && browser_core::onboarding::take_intro(&core().disk) {
            onboarding::play_intro(ui);
        }
    }
    onboarding::follow(ui);
    effect(move || {
        let light = !dark();
        untracked(|| {
            let changed = read(ui, |b| b.themes.light != light) == Some(true);
            act(ui, |b| b.follow_appearance(light));
            match_backing(ui);
            // Each window follows the change; the one in front applies its space's theme last.
            let front = FOCUSED.with(Cell::get);
            if changed
                && front != ui.window
                && let Some(front) = WINDOWS.with_borrow(|w| w.iter().find(|o| o.window == front).copied())
            {
                act(front, Browser::apply_theme);
            }
        });
    });
    effect(move || {
        let light = Theme::is_light();
        untracked(|| apply_color_scheme(ui, light));
    });
    let full = computed(move || ui.snap.with(|s| s.fullscreen));
    effect(move || {
        let shown = ui.sidebar.get();
        untracked(|| slide_sidebar(ui, shown));
    });
    let beside = computed(move || browser_core::layout::sidebar_beside(ui.size.get().0));
    effect(move || {
        let beside = beside.get();
        untracked(|| {
            if !beside && ui.sidebar.get() {
                ui.floated.replace(true);
                ui.sidebar.set(false);
                act(ui, |b| b.sidebar_moved(slide_time()));
            } else if beside && ui.floated.replace(false) {
                ui.sidebar.set(true);
                act(ui, |b| b.sidebar_moved(slide_time()));
            }
        });
    });
    let sidebar_out = computed(move || ui.slide.shown() > 0.);
    let folded = computed(move || ui.sidebar.get() && ui.snap.with(|s| s.chrome));
    let folded = move || folded.get();
    let confirmations = tarn_nsh_shared::confirm::layer(ui.confirmations);
    tarn_nsh_shared::motion::watching(view())
        .flex_row()
        .size_full()
        .relative()
        .p(move || px(if full.get() { 0. } else { Theme::frame() }))
        .gap(move || px(if full.get() { 0. } else { Theme::frame() }))
        .text_color(Theme::text)
        .font_family(Theme::font_family)
        .child(themed(|| view().absolute().inset_0().paint(Theme::backdrop())))
        .on_layout(move |b: &Bounds<Points>| {
            if ui.size.get_untracked() != (b.size.width.0, b.size.height.0) {
                ui.size.set((b.size.width.0, b.size.height.0));
            }
            peek::window_height(ui, b.size.height.0);
            tarn_nsh_shared::request::remeasure(ui.pointer);
        })
        .child(when(move || sidebar_out.get() && !full.get(), move || sliding_sidebar(ui)))
        .child(when(move || !full.get(), move || themed(move || extensions::side_pane(ui))))
        .child(
            view()
                .flex_col()
                .flex_1()
                .child(when(move || !full.get() && !folded(), move || toolbar(ui)))
                .child(when(move || !full.get() && folded(), move || chrome::folded_toolbar(ui)))
                .child(when(move || !full.get() && ui.snap.with(|s| s.tabs_top), move || themed(move || tab_strip(ui))))
                .child(themed(move || extensions::popup_panel(ui)))
                .child(agent::bar(ui))
                .child(notice_bar(ui))
                .child(when(move || !full.get(), move || error_bar(ui)))
                .child(when(move || !full.get(), move || hang_bar(ui)))
                .child(prompt_bar(ui))
                .child(themed(move || find_bar(ui)))
                .child(content(ui))
                .child(when(move || !full.get(), move || deck::bar(ui)))
                .child(when(move || !full.get(), move || themed(move || tools::toast_bar(ui)))),
        )
        .child(when(move || ui.assistant.get() && !full.get(), move || themed(move || assistant::panel(ui))))
        .child(peek::edge(ui))
        .child(peek::floating(ui))
        .child(peek::card(ui))
        .child(onboarding::tour_layer(ui))
        .child(bound_keys(ui))
        .child(extension_keys(ui))
        .child(split::edge_layer(ui))
        .child(confirmations)
        .on_mouse_up(move |_: &MouseEvent| split::release(ui))
        .on_mouse_leave(move |e: &MouseEvent| {
            if e.pressed_button.is_some() {
                split::dragged_out(ui);
            }
        })
        .on_mouse_move(move |e: &MouseEvent| {
            if e.pressed_button.is_none() {
                split::release(ui);
            } else {
                split::edge_hint(ui, e);
            }
        })
        .into_element()
}

#[component]
pub fn App() -> impl IntoElement {
    route_downloads();
    extensions::route(core());
    agent::init();
    #[cfg(test)]
    key_tests::start();
    let saved = Browser::saved_windows(&core());
    let rows = if saved.is_empty() { vec![SavedWindow::default()] } else { saved };
    LAUNCHING.set(rows.len());
    rows.into_iter().enumerate().for_each(|(i, row)| {
        let first = browser_window_for(row, None);
        open_window(if i == 0 { first.id("main") } else { first });
    });
    drop(spawn(async move {
        if peek::held(webkit6::gdk::ModifierType::SHIFT_MASK).await {
            match WINDOWS.with_borrow(|w| w.first().copied()) {
                Some(ui) => act(ui, Browser::enter_safe_mode),
                None => PENDING_MODE.set(Some(Browser::enter_safe_mode)),
            }
        }
    }));
    LAUNCH_ARGS.set(std::env::args().skip(1).collect());
    drop(spawn(async move {
        loop {
            let launch = next_second_instance().await;
            open_app_links(launch.args);
        }
    }));
    view()
}

fn window_mode(args: &[String]) -> Option<fn(&mut Browser)> {
    match args {
        [arg] if arg == browser_core::incoming::PRIVATE_WINDOW_ARG => Some(Browser::private_space),
        [arg] if arg == browser_core::incoming::BURNER_WINDOW_ARG => Some(Browser::open_burner),
        _ => None,
    }
}

fn open_app_links(args: Vec<String>) {
    let windows = WINDOWS.with_borrow(Vec::clone);
    let now = std::time::Instant::now();
    if let Some(mode) = window_mode(&args) {
        if INCOMING.with_borrow_mut(|seen| browser_core::incoming::admit(seen, now, 1)) == 1 {
            PENDING_MODE.set(Some(mode));
            open_browser_window(Browser::window_row(&core(), SavedWindow::default()), None);
        }
        return;
    }
    let (urls, dropped) = if args.is_empty() {
        if INCOMING.with_borrow_mut(|seen| browser_core::incoming::admit(seen, now, 1)) == 0 {
            return;
        }
        (Vec::new(), 0)
    } else {
        let (urls, dropped) = INCOMING.with_borrow_mut(|seen| browser_core::incoming::admit_links(seen, now, args));
        if urls.is_empty() {
            return;
        }
        (urls, dropped)
    };
    let usable: Vec<u64> = windows
        .iter()
        .filter(|ui| ui.open.get_untracked() && read(**ui, |b| !b.model.burner_shown() && b.model.confined.is_none()) == Some(true))
        .map(|ui| ui.window)
        .collect();
    let target = link_window(&usable, FOCUSED.with(Cell::get)).and_then(|id| windows.iter().find(|w| w.window == id).copied());
    match target {
        Some(ui) => deliver_links(ui, &urls, dropped),
        None if urls.is_empty() => windows.first().into_iter().for_each(|ui| deliver_links(*ui, &[], 0)),
        None => {
            PENDING_LINKS.with_borrow_mut(|pending| pending.push((urls, dropped)));
            open_browser_window(Browser::window_row(&core(), SavedWindow::default()), None);
        }
    }
}

fn link_window(usable: &[u64], focused: u64) -> Option<u64> {
    usable.contains(&focused).then_some(focused).or_else(|| usable.first().copied())
}

fn deliver_links(ui: Ui, urls: &[String], dropped: usize) {
    let (spaces, urls) = browser_core::space_share::split_opened(urls.to_vec());
    profiles::open_space_files(ui, &spaces);
    let mut mini = false;
    if !urls.is_empty() {
        if ui.editing.get_untracked() {
            close_palette(ui);
        }
        act(ui, |b| mini = b.open_app_links(&urls));
    }
    if dropped > 0 {
        act(ui, |b| b.show_toast(browser_core::incoming::dropped_notice(dropped), None));
    }
    if let Some(here) = WINDOW_REFS.with_borrow(|refs| refs.get(&ui.window).cloned()).filter(|_| !mini) {
        here.show();
        here.focus();
    }
}

#[cfg(test)]
mod key_tests;

#[cfg(test)]
mod tests {
    /// Every address field's glass keeps the field's own edge and Secure tint (threat model S29).
    #[test]
    fn address_fields_take_the_secure_glass() {
        let sources = [(include_str!("ui.rs"), ["fn address(", "fn compact_address("].as_slice()), (include_str!("ui/chrome.rs"), ["fn address("].as_slice())];
        for (source, names) in sources {
            for name in names {
                let start = source.find(name).unwrap_or_else(|| panic!("{name} not found"));
                let body = &source[start..start + source[start..].find("\n}\n").unwrap()];
                assert!(body.contains("glass::secure(") && !body.contains("glass::behind("), "{name} takes the secure glass");
            }
        }
    }

    #[test]
    fn the_peeks_answers_leave_the_tabs_prompt_alone() {
        let runtime = nsh_core::element::Runtime::default();
        let _entered = runtime.enter();
        let (tab, peek) = (super::Answers::new(), super::Answers::new());
        tab.user.set("me".to_owned());
        peek.text.set("peeked".to_owned());
        assert_eq!(peek.take().0, "peeked");
        assert_eq!(tab.take().1, "me", "answering the peek keeps what the tab's prompt has typed");
    }

    #[test]
    fn only_the_desktop_entrys_window_actions_open_a_private_or_burner_window() {
        let args = |a: &[&str]| a.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert!(super::window_mode(&args(&["--private-window"])).is_some());
        assert!(super::window_mode(&args(&["--burner-window"])).is_some());
        assert!(super::window_mode(&args(&["--private-window", "https://a.test/"])).is_none(), "links still open as links");
        assert!(super::window_mode(&args(&["https://a.test/"])).is_none());
    }

    #[test]
    fn links_go_to_the_focused_usable_window_else_the_first() {
        assert_eq!(super::link_window(&[1, 2, 3], 2), Some(2));
        assert_eq!(super::link_window(&[1, 3], 2), Some(1), "the focused window shows a burner tab or is closed");
        assert_eq!(super::link_window(&[], 2), None);
    }

    #[test]
    fn arrow_keys_walk_the_pinned_section_before_the_other_tabs() {
        let dir = tempfile::tempdir().unwrap();
        let mut b = crate::browser::Browser::open(dir.path());
        let first = b.model.active.unwrap();
        b.new_folder(None);
        let folder = b.model.folders[0].id;
        let pinned = b.new_tab("https://pinned.test/").unwrap();
        b.pin_toggle(pinned);
        let snap = crate::snapshot::snapshot(&b, true);
        let id = |kind: super::RowKind| snap.rows.iter().find(|r| r.kind == kind).unwrap().id();
        let order = super::keyboard_order(&snap);
        assert_eq!(order, [id(super::RowKind::Tab(pinned)), id(super::RowKind::Folder(folder)), "tidy".to_owned(), id(super::RowKind::Tab(first))]);
        b.set_pref(browser_core::prefs::SIDEBAR_TOOLBAR, false);
        assert_eq!(super::keyboard_order(&crate::snapshot::snapshot(&b, true)), order, "the Classic toolbar keeps the same sidebar, Tidy included");
    }

    #[test]
    fn a_long_tab_list_builds_the_rows_in_view_and_the_active_and_focused_ones() {
        let dir = tempfile::tempdir().unwrap();
        let mut b = crate::browser::Browser::open(dir.path());
        let tabs: Vec<_> = (0..200).map(|n| b.new_tab(&format!("https://row{n}.test/")).unwrap()).collect();
        b.activate(tabs[10]);
        let snap = crate::snapshot::snapshot(&b, true);
        let rows: Vec<_> = super::loose_rows(&snap).into_iter().map(|r| (false, r)).collect();
        let at = |key| rows.iter().position(|(_, r)| r.kind == super::RowKind::Tab(key)).unwrap();
        let built = |slots: &[super::Slot]| {
            slots
                .iter()
                .filter_map(|s| if let super::Slot::Row(_, r) = s { Some(r.kind.clone()) } else { None })
                .map(|k| rows.iter().position(|(_, r)| r.kind == k).unwrap())
                .collect::<Vec<_>>()
        };
        let row = super::Theme::tab_row() + super::ROW_GAP;
        let focus = rows[at(tabs[150])].1.id();
        let slots = super::slots(&rows, &std::collections::HashMap::new(), None, Some(focus), (row * 100., row * 10.));
        let shown = built(&slots);
        assert!((90..120).all(|ix| shown.contains(&ix)), "the rows in view, a view above and two below are built: {shown:?}");
        assert!(shown.contains(&at(tabs[10])), "the active row stays built off screen");
        assert!((at(tabs[150]) - 2..=at(tabs[150]) + 2).all(|ix| shown.contains(&ix)), "the focused row and its neighbours stay built");
        assert!(shown.contains(&0) && shown.contains(&(rows.len() - 1)), "the list's ends stay built");
        assert!(!shown.contains(&40) && !shown.contains(&170), "rows far from the view are spacers");
        assert!(slots.iter().any(|s| matches!(s, super::Slot::Gap(..))));
        let tall: f32 = slots.iter().map(|s| if let super::Slot::Gap(_, h) = s { *h + super::ROW_GAP } else { row }).sum();
        assert!((tall - row * rows.len() as f32).abs() < row, "the spacers keep the list's height");
    }

    #[test]
    fn a_closed_loose_tab_leaves_its_row_where_it_stood() {
        let dir = tempfile::tempdir().unwrap();
        let mut b = crate::browser::Browser::open(dir.path());
        b.new_tab("https://second.test/").unwrap();
        let pinned = b.new_tab("https://pinned.test/").unwrap();
        b.pin_toggle(pinned);
        let snap = crate::snapshot::snapshot(&b, true);
        let loose: Vec<_> = super::loose_rows(&snap).iter().map(|r| r.kind.clone()).collect();
        let [super::RowKind::Tab(top), super::RowKind::Tab(below)] = loose[..] else { panic!("{loose:?}") };
        assert_eq!(super::next_loose_tab(&snap, top), Some(below), "a close under the pointer brings the next row there");
        assert_eq!(super::next_loose_tab(&snap, below), None);
        let (rows, strip) = super::left_rows(&snap, &[top.id, pinned.id]);
        let ids: Vec<_> = rows.iter().map(|(ix, r)| (*ix, r.kind.clone())).collect();
        assert_eq!(ids, [(0, super::RowKind::Tab(top))], "a pinned tab unloads in place, so only the loose row leaves");
        assert!(strip.is_empty(), "the strip is empty at the side");
        let private = crate::snapshot::Snapshot { private: true, ..snap.clone() };
        assert_eq!(super::left_rows(&private, &[top.id]), (Vec::new(), Vec::new()), "a closed private tab leaves no row behind");
        let shown = tarn_nsh_shared::motion::with_leaving(&super::loose_rows(&snap)[1..], &rows);
        let shown: Vec<_> = shown.iter().map(|(gone, r)| (*gone, r.kind.clone())).collect();
        assert_eq!(shown, [(true, super::RowKind::Tab(top)), (false, super::RowKind::Tab(below))]);
    }
}
