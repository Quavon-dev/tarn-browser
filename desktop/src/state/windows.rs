// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Several browser windows over one `State`. What belongs to one window (its space, tabs on
//! screen, pages, open menus and fields) sits in `State`'s own fields while that window has its
//! turn and in `parked` otherwise; `enter`, Rune's turn scope, swaps it in. Everything not listed
//! in `per_window!` is shared by all windows.

use std::time::{Duration, Instant};

use browser_core::tabs::Torn;
use browser_core::windows::{Frame, onto_screen};
use rune::{SharedWindowSpec, Tx, WindowOptions, WindowPlacement};
use store::SavedWindow;

use super::*;
use crate::design;

pub mod mini;

/// The first window's key; it stays with the app, hidden once closed.
pub const MAIN: &str = "main";
pub const SETTINGS: &str = "settings";
pub const SIZE: (f32, f32) = (1280.0, 800.0);
pub const MIN_SIZE: (f32, f32) = (720.0, 480.0);
/// How far a new window sits from the one it was opened from.
const STEP: f64 = 30.0;
/// A window's place is saved once it has rested this long.
const REST: Duration = Duration::from_millis(500);

macro_rules! per_window {
    (|$core:ident, $row:ident| $($field:ident: $ty:ty = $init:expr;)*) => {
        /// One window's own part of `State`, while another window has its turn.
        pub struct Own {
            $(pub(super) $field: $ty,)*
            queue: crate::web::Queue,
        }

        impl Own {
            pub(super) fn fresh($core: &Core, $row: SavedWindow) -> Own {
                Own { $($field: $init,)* queue: Default::default() }
            }
        }

        impl State {
            fn swap(&mut self, own: &mut Own) {
                $(std::mem::swap(&mut self.$field, &mut own.$field);)*
                self.engine.swap_queue(&mut own.queue);
                self.library.share(&mut own.library);
            }
        }
    };
}

// A field of `State` that means something different in each window goes here; the rest is shared.
per_window! { |core, row|
    open: bool = true;
    frame: Option<(Frame, Instant)> = None;
    placed: bool = false;
    seen: (u64, u64) = (0, 0);
    space_switched_at: Option<i64> = None;
    scheduled: Option<Instant> = None;
    model: Model = {
        let mut model = Model::new(browser_core::settings::live_tabs(&core.disk));
        model.reload_spaces(core);
        model
    };
    spaces: Vec<Space> = Vec::new();
    live: HashMap<TabKey, Live> = HashMap::new();
    pages: HashMap<TabKey, crate::web::Page> = HashMap::new();
    logins_shown: Vec<TabKey> = Vec::new();
    sidebar: bool = true;
    sidebar_width: f32 = 240.0;
    saved: Option<Saved> = None;
    command: Option<TextEdit> = None;
    command_pose: crate::grow::Pose = Default::default();
    picked: usize = 0;
    row_actions: Option<crate::row_actions::RowActions> = None;
    menu: Option<crate::menus::OpenMenu> = None;
    menu_closed: Option<(String, Instant)> = None;
    resizing: bool = false;
    start: TextEdit = TextEdit::new("");
    address: Option<TextEdit> = None;
    suggestions_at: Option<[f32; 4]> = None;
    start_open: bool = true;
    find: Option<TextEdit> = None;
    find_count: Option<(usize, Option<usize>)> = None;
    window: SavedWindow = row;
    draft: Option<browser_core::space_card::SpaceDraft> = None;
    editor: Option<spaces::Editor> = None;
    prompt: Option<(Command, Option<TabKey>)> = None;
    pending_command: Option<Command> = None;
    pending_copy: Option<String> = None;
    typed_address: String = String::new();
    address_target: Option<url::Url> = None;
    page_keys: keyboard::PageKeys = Default::default();
    toast: Option<crate::toast::Toast> = None;
    setup: Option<crate::settings::welcome::Setup> = None;
    rest: browsing::Rest = Default::default();
    hung: hang::Hung = Default::default();
    library: crate::library::Library = Default::default();
    tools: crate::tools::Tools = Default::default();
    history_menu: Option<crate::menus::HistoryRequest> = None;
    page_menu: Option<(TabKey, engine::osr::Menu)> = None;
    page_fullscreen: Option<TabKey> = None;
    page_filling: browser_core::fullscreen::PageFullScreen = Default::default();
    full_screen: bool = false;
    page_pointer: (f32, f32) = (0.0, 0.0);
    page_dark: bool = false;
    scheme: rune::ColorScheme = Default::default();
    drawn_dark: std::cell::Cell<bool> = std::cell::Cell::new(false);
    drawn_private: std::cell::Cell<bool> = Default::default();
    drawn_at: std::cell::Cell<Option<Instant>> = std::cell::Cell::new(None);
    docks: std::cell::Cell<([bool; 2], Option<Instant>)> = Default::default();
    buttons: std::cell::Cell<f32> = Default::default();
    marks_bar: std::cell::Cell<bool> = Default::default();
    drawn_size: std::cell::Cell<Option<[f32; 2]>> = Default::default();
    page_leaves: std::cell::Cell<Option<(TabKey, Option<Instant>)>> = Default::default();
    sheet_kind: std::cell::Cell<crate::themes::Sheet> = Default::default();
    backdrop: crate::backdrop::Backdrop = Default::default();
    safety: safety::Safety = Default::default();
    ext_here: extensions::Here = Default::default();
    blurs: std::cell::RefCell<HashMap<String, rune::NativeView>> = Default::default();
    assistant: assistant::Assistant = Default::default();
    drag: Option<crate::drag::TabDrag> = None;
    zones: Vec<(crate::drag::Zone, [f32; 4])> = Vec::new();
    splits: browser_core::split::Splits<TabKey> = Default::default();
    bar: sidebar::Bar = sidebar::Bar::load(&core.disk);
    burner_from: Option<(bool, Id)> = None;
    switcher: Option<crate::switcher::Open> = None;
    find_tabs: Option<crate::find_tabs::Search> = None;
    find_after: Option<(TabKey, String)> = None;
    mini: Option<mini::Mini> = None;
    revealed: Option<Shown> = None;
}

/// A tab's live page on its way to another window, with what the shell knows of it.
struct Moving {
    page: Option<crate::web::Page>,
    live: Live,
    typed: bool,
    unread: crate::web::Unread,
}

/// What a new window shows first.
#[derive(Clone, Debug)]
pub enum Start {
    /// The start page of the space it was opened from.
    New,
    /// As `New`; its new tabs are Chromium tabs.
    Chromium,
    Private,
    Burner,
    /// An agent's own window (`crate::agent`): a throwaway profile, or tabs in the profile given.
    Agent(Option<Id>),
    /// A window of the last run.
    Saved(SavedWindow),
    /// A tab taken out of another window, let go at a point of the screen.
    Torn(Torn, SavedWindow),
}

/// Rune's turn scope: before anything of the window `key` runs, its own state is in place.
/// Settings, and turns of no window, work on the browser window used last.
pub fn enter(s: &mut State, key: Option<&str>) {
    if !rune::quitting() {
        s.end_closed();
    }
    let key = key.unwrap_or(MAIN);
    s.in_settings = key == SETTINGS;
    if s.at == key {
        return;
    }
    let to = if s.parked.contains_key(key) { key.to_owned() } else { s.front.clone() };
    s.show(&to);
}

/// Nothing to put back: the next turn's `enter` swaps in what it needs.
pub fn leave(_: &mut State, _: Option<&str>) {}

pub fn focused(s: &mut State, on: bool, tx: &mut Tx) {
    if on {
        if let Some(polls @ 0) = &mut s.themes.keys_due {
            *polls = 3;
            tx.wake_after(crate::themes::LAUNCH_KEYS);
        }
        s.focused = tx.window_key().unwrap_or(MAIN).to_owned();
        if s.focused != SETTINGS && s.mini.is_none() {
            s.front.clone_from(&s.focused);
        }
        s.came_forward();
    }
}

/// The window moved or was resized; one that opened off every screen comes back onto the first.
pub fn placed(s: &mut State, at: WindowPlacement, tx: &mut Tx) -> bool {
    s.full_screen = at.full_screen;
    if at.full_screen || at.minimized || at.maximized {
        return false;
    }
    let ((x, y), (w, h)) = (at.logical_position(), at.logical_content_size());
    let frame = [x, y, f64::from(w), f64::from(h)];
    if !std::mem::replace(&mut s.placed, true) {
        let screens: Vec<Frame> = rune::displays().iter().map(screen).collect();
        let fits = onto_screen(frame, &screens);
        if fits != frame {
            tx.instant();
            tx.set_window_frame(fits.map(|v| v as f32));
        }
    }
    s.frame = Some((frame, Instant::now()));
    false
}

fn screen(d: &rune::Display) -> Frame {
    let ((x, y), (w, h)) = d.work_area();
    let scale = if d.scale > 0.0 { d.scale } else { 1.0 };
    [f64::from(x) / scale, f64::from(y) / scale, f64::from(w) / scale, f64::from(h) / scale]
}

/// A window closed. As the app quits its row stays, so the next launch opens it again. Without a
/// Dock to bring a window back, Tarn quits with the last one.
pub fn closed(s: &mut State, tx: &mut Tx) {
    if may_run_on() {
        s.open = false;
        s.closing.push(s.at.clone());
        let last = !s.any_open();
        s.leave(true, last);
        if last {
            tx.quit();
        }
    } else if !rune::quitting() {
        s.end_window();
        if cfg!(not(target_os = "macos")) && !s.any_open() {
            tx.quit();
        }
    }
}

/// Windows runs the quit hooks when it asks whether the session may end, which it can still call
/// off. Only once it ends do the windows close.
fn may_run_on() -> bool {
    cfg!(windows) && rune::session_ending()
}

pub fn quitting(s: &mut State, tx: &mut Tx) {
    let ends = !may_run_on();
    s.leave(ends, ends);
    look_again(tx);
}

/// Nothing says that the session goes on, so the open windows look.
pub fn look_again(tx: &mut Tx) {
    if may_run_on() {
        tx.wake_after_key(crate::Wake::Session.key(), Duration::from_secs(1));
    }
}

impl State {
    fn end_closed(&mut self) {
        for key in std::mem::take(&mut self.closing) {
            if self.at == key || self.parked.contains_key(&key) {
                self.show(&key);
                self.end_window();
            }
        }
    }

    /// As Tarn quits, in each open window: saves where it stands, stops downloads, lets a downloaded
    /// update start before Chromium, which can take seconds, shuts down.
    fn leave(&mut self, closes: bool, ends: bool) {
        crate::web::poll_blocked(self);
        self.save_frame_after(Duration::ZERO);
        if closes && self.auth().is_some() {
            self.close_peek();
        }
        self.keep_page_states();
        if !ends {
            return;
        }
        self.tools.reader = None;
        self.fail_rest();
        self.core.profiles.borrow().values().for_each(|rt| rt.stores().for_each(crate::native::DataStore::quit_downloads));
        self.core.retired_stores.borrow().iter().for_each(crate::native::DataStore::quit_downloads);
        self.finish_updates();
        self.engine.shutdown();
        crate::native::quit();
    }
}

/// The Dock icon was clicked: with no window open, the first one comes back (Rune shows it).
pub fn reopened(s: &mut State, _: bool, _: &mut Tx) -> bool {
    if !s.any_open() {
        s.show(MAIN);
        s.begin_window(Start::New, None);
    }
    false
}

impl Own {
    /// Light or dark and the sidebar as in the window `s` shows, and as last saved, so opening or closing a window
    /// writes no setting.
    fn looks_like(&mut self, s: &State) {
        (self.sidebar, self.sidebar_width, self.saved) = (s.sidebar, s.sidebar_width, s.saved.clone());
        self.drawn_dark = s.drawn_dark.clone();
    }

    pub(super) fn takes_links(&self) -> bool {
        self.open && !self.model.burner_shown() && self.model.confined.is_none()
    }
}

impl Own {
    /// Whether this is an open window of the user's, neither an agent's nor a burner.
    pub fn users(&self) -> bool {
        self.open && self.model.agent_profile.is_none() && !self.model.burner_shown() && self.mini.is_none()
    }
}

impl State {
    pub(super) fn takes_links(&self) -> bool {
        self.open && !self.model.burner_shown() && self.model.confined.is_none()
    }

    /// Puts the window `to`'s own state in place of the one there now.
    pub fn show(&mut self, to: &str) {
        if self.at == to {
            return;
        }
        if let Some(mut own) = self.parked.remove(to) {
            self.swap(&mut own);
            let left = std::mem::replace(&mut self.at, to.to_owned());
            self.parked.insert(left, own);
        }
    }

    /// Runs `f` in every browser window, this one last.
    pub fn each_window(&mut self, mut f: impl FnMut(&mut State)) {
        let here = self.at.clone();
        for key in self.parked.keys().cloned().collect::<Vec<_>>() {
            self.show(&key);
            f(self);
        }
        self.show(&here);
        f(self);
    }

    pub fn any_open(&self) -> bool {
        self.open || self.parked.values().any(|w| w.open)
    }

    /// Lets go of the tab and hands over what is known of it, with its live page where it has one; its
    /// open questions are declined.
    fn give_page(&mut self, key: TabKey) -> Moving {
        let page = self.pages.remove(&key);
        if self.page_fullscreen == Some(key)
            && let Some(page) = &page
        {
            page.exit_fullscreen();
        }
        let (mut live, typed) = (self.live.remove(&key).unwrap_or_default(), self.rest.typed.contains(&key));
        live.safety.page_gone();
        let unread = self.engine.take_unread(key);
        self.forget_tab(key);
        Moving { page, live, typed, unread }
    }

    fn take_page(&mut self, key: TabKey, Moving { page, live, typed, unread }: Moving) {
        if let Some(page) = page.filter(|page| !self.left_store(key, page)) {
            self.engine.receive(&page, unread);
            page.set_dark(self.page_dark);
            self.pages.insert(key, page);
            self.give_logins(key);
        }
        self.live.insert(key, live);
        if typed {
            self.rest.typed.insert(key);
        }
        self.sync();
    }

    /// Takes the tab's live page over from the window that has it, which then shows another tab.
    /// An agent's window neither gives nor gets one.
    pub fn adopt_page(&mut self, key: TabKey) -> bool {
        if self.model.agent_profile.is_some() {
            return false;
        }
        let from = self.parked.iter().find(|(_, w)| w.model.agent_profile.is_none() && w.pages.contains_key(&key)).map(|(k, _)| k.clone());
        let Some(from) = from else { return false };
        let here = self.at.clone();
        self.show(&from);
        let moving = self.give_page(key);
        self.show(&here);
        self.take_page(key, moving);
        self.show(&from);
        if self.model.active == Some(key) {
            self.model.active = None;
            match self.pick_tab() {
                Some(next) => self.select_key(next),
                None => self.focus_start(),
            }
        }
        self.sync();
        self.show(&here);
        true
    }

    pub fn lives_elsewhere(&self, key: &TabKey) -> bool {
        self.parked.values().any(|w| w.pages.contains_key(key))
    }

    /// The tab a window falls back to: not one another window shows already.
    pub(super) fn pick_tab(&mut self) -> Option<TabKey> {
        let parked = &self.parked;
        self.model.pick(|k| parked.values().any(|w| w.pages.contains_key(&k)))
    }

    /// The tab a window of the last run starts with: the other windows' own count as shown before their pages load.
    pub(super) fn pick_restored(&mut self) -> Option<TabKey> {
        let (parked, restore, own) = (&self.parked, &self.restore, self.window.active_tab_id);
        self.model.pick(|k| {
            parked.values().any(|w| w.model.active == Some(k) || w.pages.contains_key(&k))
                || (!k.private && own != Some(k.id) && restore.iter().any(|w| w.active_tab_id == Some(k.id)))
        })
    }

    /// Whether another window's pages sent something it has not read yet.
    pub fn others_waiting(&self) -> bool {
        self.parked.values().any(|w| w.queue.waiting())
    }

    /// Reads spaces and tabs again when another window changed them; true when it did.
    /// A closed window, as the hidden first one, follows nothing.
    pub fn follow_others(&mut self) -> bool {
        if !self.open {
            return false;
        }
        let mark = (self.core.disk.changes(), self.core.store(true).changes());
        if std::mem::replace(&mut self.seen, mark) == mark || self.parked.is_empty() {
            return false;
        }
        let core = self.core.clone();
        self.model.reload_spaces(&core);
        for key in self.pages.keys().copied().filter(|k| core.store(k.private).tab(k.id).is_err()).collect::<Vec<_>>() {
            self.forget_tab(key);
        }
        if self.model.current_space().is_none() {
            // Its space was deleted in another window.
            self.switch_space(self.model.way_back(None));
            return true;
        }
        self.reread_space();
        true
    }

    /// Reads the space's tabs again; when the one shown is gone, another one shows.
    pub fn reread_space(&mut self) {
        let core = self.core.clone();
        self.model.reload_space(&core);
        if self.model.active.is_some_and(|k| self.model.tab(k).is_none()) {
            self.model.active = None;
            if let Some(key) = self.pick_tab() {
                self.select_key(key);
            }
        }
        self.sync();
    }

    /// Saves where the window stands once it rests.
    pub(super) fn save_frame(&mut self) {
        self.save_frame_after(REST);
    }

    fn save_frame_after(&mut self, rest: Duration) {
        let Some(([x, y, width, height], _)) = self.frame.take_if(|(_, at)| at.elapsed() >= rest) else { return };
        let next = SavedWindow { x, y, width, height, ..self.window.clone() };
        if next != self.window {
            if next.id != 0 {
                self.core.disk.update_window(&next).ok();
            }
            self.window = next;
        }
    }

    /// Opens a window, or the hidden first one again.
    pub fn open_window(&mut self, start: Start, tx: &mut Tx) {
        self.open_window_at(start, tx);
    }

    /// As `open_window`; the new window's handle, none for the first one.
    pub fn open_window_at(&mut self, start: Start, tx: &mut Tx) -> Option<rune::WindowHandle> {
        let (here, private, profile) = (self.at.clone(), self.model.private(), self.model.profile());
        let from = self.model.current_space().filter(|_| !private && self.model.confined.is_none()).map(|s| s.space.id);
        let row = match &start {
            Start::Saved(row) | Start::Torn(_, row) => row.clone(),
            _ => SavedWindow { web_engine: matches!(start, Start::Chromium).then_some(WebEngine::Chromium), ..self.window_beside(from) },
        };
        let main_hidden = if here == MAIN { !self.open } else { self.parked.get(MAIN).is_some_and(|w| !w.open) };
        if main_hidden && !self.closing.iter().any(|k| k == MAIN) && !matches!(start, Start::Torn(..) | Start::Agent(_)) {
            self.show(MAIN);
            self.window = SavedWindow { id: 0, ..row };
            self.begin_window(start, profile);
            self.front = MAIN.to_owned();
            self.show(&here);
            crate::show_main();
            return None;
        }
        self.windows_opened += 1;
        let key = format!("window-{}", self.windows_opened);
        let mut own = Own::fresh(&self.core, row.clone());
        own.looks_like(self);
        self.parked.insert(key.clone(), own);
        self.show(&key);
        self.begin_window(start, profile);
        self.show(&here);
        self.front.clone_from(&key);
        let spec = SharedWindowSpec::new(key, "Tarn", (row.width as f32, row.height as f32), crate::views::view)
            .min_size(MIN_SIZE)
            .poll(crate::poll)
            .on_key(crate::views::number_keys)
            .on_ime(crate::views::page_ime)
            .on_focus(focused)
            .on_close(closed)
            .on_placement(placed)
            .titlebar(design::titlebar())
            .options(WindowOptions::default().transparent(crate::views::GLASS))
            .logical_position((row.x, row.y));
        Some(tx.open_shared_window(spec))
    }

    /// The window's size in points, once it is known.
    pub fn size(&self) -> Option<[f32; 2]> {
        let (w, h) = self.frame.map_or((self.window.width, self.window.height), |([_, _, w, h], _)| (w, h));
        (w > 0.0 && h > 0.0).then_some([w as f32, h as f32]).or(self.drawn_size.get())
    }

    #[cfg(test)]
    pub fn window_for_tests(&mut self, [width, height]: [f64; 2]) {
        (self.window.width, self.window.height) = (width, height);
    }

    /// Where the first window stood when it was last saved: its corner and its size.
    pub fn last_place(&self) -> Option<((f64, f64), (f32, f32))> {
        let w = &self.window;
        let sane = w.width >= f64::from(MIN_SIZE.0) && w.height >= f64::from(MIN_SIZE.1);
        sane.then_some(((w.x, w.y), (w.width as f32, w.height as f32)))
    }

    /// The place of a new window: as large as this one and a little below and right of it.
    fn window_beside(&self, space_id: Option<Id>) -> SavedWindow {
        let [x, y, width, height] = self.frame.map_or([self.window.x, self.window.y, self.window.width, self.window.height], |(f, _)| f);
        let (width, height) = if width > 0.0 { (width, height) } else { (f64::from(SIZE.0), f64::from(SIZE.1)) };
        SavedWindow { x: x + STEP, y: y + STEP, width, height, space_id, ..Default::default() }
    }

    /// Shows what a window that just opened from one with the profile `from` starts with.
    fn begin_window(&mut self, start: Start, from: Option<(bool, Id)>) {
        self.open = true;
        let core = self.core.clone();
        self.model.reload_spaces(&core);
        let ix = match &start {
            Start::Saved(row) => Some(self.model.launch_space(&core, row)),
            Start::Torn(torn, _) => self.model.launch_torn(&core, *torn),
            Start::Private => self.model.private_space_from(&core, from),
            Start::Burner => self.model.open_burner(&core),
            Start::Agent(None) => self.model.open_agent(&core),
            Start::Agent(Some(profile)) => self.model.open_agent_in(&core, *profile),
            Start::New | Start::Chromium => self.window.space_id.and_then(|id| self.model.spaces.iter().position(|s| !s.private && s.space.id == id)),
        };
        let ix = ix.or_else(|| self.model.spaces.iter().position(|s| !s.private)).unwrap_or(0);
        self.raise_private(ix, from);
        self.model.switch_space(&core, ix);
        let tab = match &start {
            Start::Torn(torn, _) => Some(torn.key),
            Start::Saved(_) => self.pick_restored(),
            _ => None,
        };
        if let Some(key) = tab {
            self.select_key(key);
        }
        self.sync();
        if self.on_start_page() {
            self.focus_start();
        }
        self.save_place();
    }

    /// Ends this window: its pages go, a temporary or burner space with it, and with the last
    /// window everything private.
    fn end_window(&mut self) {
        let key = self.at.clone();
        let minis = self.parked.iter().filter(|(_, w)| w.mini.as_ref().is_some_and(|m| m.over == key));
        for mini in minis.map(|(k, _)| k.clone()).collect::<Vec<_>>() {
            self.show(&mini);
            self.end_window();
            self.show(&key);
        }
        if self.auth().is_some() {
            self.close_peek();
        }
        self.close_extension_popup();
        self.close_panel();
        self.keep_page_states();
        let core = self.core.clone();
        if self.model.burner.is_some() {
            let burned = self.model.burner_profile();
            self.forget_transfers(|p| Some(p) == burned);
            self.model.burn(&core);
        }
        self.agent_window_ended();
        self.pages.retain(|_, _| self.model.agent_profile.is_none());
        if let Some(profile) = self.model.agent_profile.filter(|_| self.model.agent_throwaway()) {
            self.forget_transfers(|p| p == (true, profile));
        }
        self.model.burn_agent(&core);
        self.model.release_confined(&core);
        self.live.clear();
        self.pages.clear();
        core.disk.delete_window(self.window.id).ok();
        self.engine.keep_downloads();
        let mut fresh = Own::fresh(&core, SavedWindow::default());
        fresh.open = false;
        fresh.looks_like(self);
        self.swap(&mut fresh);
        self.keys_applied.retain(|(w, _)| *w != key || key == MAIN);
        let next = self.parked.iter().find(|(_, w)| w.open && w.mini.is_none()).map(|(k, _)| k.clone());
        if self.front == key {
            self.front = next.clone().unwrap_or_else(|| MAIN.to_owned());
        }
        if self.focused == key {
            self.focused.clone_from(&self.front);
        }
        if key != MAIN {
            self.show(&next.clone().unwrap_or_else(|| MAIN.to_owned()));
            self.parked.remove(&key);
        }
        if next.is_none() {
            self.forget_private();
        }
        self.sync();
    }

    /// Drops everything of the private spaces: no window is left to show it.
    fn forget_private(&mut self) {
        self.forget_transfers(|(private, _)| private);
        let core = self.core.clone();
        core.profiles.borrow_mut().retain(|(private, _), _| !*private);
        core.burners.borrow_mut().clear();
        for profile in core.store(true).profiles().unwrap_or_default() {
            core.store(true).delete_profile(profile.id).ok();
        }
        self.forget_icons(|(private, _)| private);
        self.history.take();
        self.tools.face.take();
        self.forget_private_offers();
        self.model.reload_spaces(&core);
    }

    /// The windows of the last run besides the first, which the app itself opens.
    pub fn restore_windows(&mut self, tx: &mut Tx) {
        while !self.restore.is_empty() {
            let row = self.restore.remove(0);
            self.open_window(Start::Saved(row), tx);
        }
        if let Some(mode) = self.launch_window.take() {
            self.open_asked(mode, tx);
        }
    }

    /// Whether `key` can go to a window of its own, and what that window will be.
    pub fn tear_off_label(&self, key: TabKey) -> Option<&'static str> {
        self.model.tear_off_label(key, browser_core::prefs::TEAR_OFF_TEMPORARY.on(&self.core.disk))
    }

    /// Opens a tab in a window of its own; `at` is where it was let go, in this window's points.
    pub fn tear_off(&mut self, key: TabKey, at: Option<[f32; 2]>, tx: &mut Tx) {
        let Some(url) = self.model.tab(key).map(|t| t.url.clone()) else { return };
        let next = self.after_closing(&[key]);
        let core = self.core.clone();
        let temporary = browser_core::prefs::TEAR_OFF_TEMPORARY.on(&core.disk);
        let Some(torn) = self.model.tear_off(&core, key, &url, temporary) else {
            return self.show_toast("This tab stays in its window");
        };
        let beside = self.window_beside(None);
        let (space_id, active_tab_id) = torn.place(&core);
        let mut row = SavedWindow { space_id, active_tab_id, ..beside };
        if let Some([x, y]) = at {
            // The new window's tab lies under the pointer that let go of it.
            (row.x, row.y) = (row.x - STEP + f64::from(x) - 120.0, row.y - STEP + f64::from(y) - 20.0);
        }
        let moving = self.give_page(key);
        self.after_removal(&[key], next);
        self.open_window(Start::Torn(torn, row), tx);
        let (here, there) = (self.at.clone(), self.front.clone());
        self.show(&there);
        self.take_page(key, moving);
        self.show(&here);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::tests::fresh;
    use browser_core::tabs::link_opener;
    use browser_core::theme_library as core_library;

    fn open(s: &mut State, start: Start) -> String {
        s.open_window(start, &mut Tx::default());
        s.front.clone()
    }

    fn tab(s: &mut State, host: &str) -> TabKey {
        s.new_tab(&format!("https://{host}/"));
        s.model.active.unwrap()
    }

    #[test]
    fn a_new_window_starts_as_dark_as_the_one_it_came_from_and_draws_a_lake_of_its_own() {
        let mut s = fresh();
        s.save_look(|disk| core_library::set_backdrop_choice(disk, core_library::BackdropChoice::Lake));
        s.window_for_tests([400.0, 250.0]);
        s.drawn_dark.set(true);
        assert!(s.shows_lake() && s.poll_lake(1.0), "the sketch");
        let until = Instant::now() + Duration::from_secs(20);
        while s.lake_is_due() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
            s.poll_lake(1.0);
        }
        let second = open(&mut s, Start::New);
        enter(&mut s, Some(&second));
        assert!(s.drawn_dark.get());
        s.window_for_tests([400.0, 250.0]);
        s.drawn_dark.set(false);
        assert!(s.shows_lake() && s.poll_lake(1.0), "its own");
        enter(&mut s, Some(MAIN));
        assert!(!s.lake_is_due() && !s.poll_lake(1.0), "the first keeps what it drew");
    }

    #[cfg(windows)]
    #[test]
    fn a_window_closed_while_the_session_may_end_ends_once_it_goes_on_and_the_hidden_first_one_stays() {
        fn kept(s: &State) -> (usize, usize) {
            let private = s.core.store(true);
            let spaces = private.profiles().unwrap().iter().map(|p| private.spaces(p.id).unwrap().len()).sum();
            (s.core.disk.windows().unwrap().len(), spaces)
        }
        for (burner, closes) in [(false, "window-1"), (true, "window-1"), (false, MAIN)] {
            let s = fresh();
            let (_, before) = kept(&s);
            let asked = |s: &mut State, tx: &mut Tx| {
                let (rows, private) = kept(s);
                quitting(s, tx);
                let closing = s.focused.clone();
                enter(s, Some(&closing));
                closed(s, tx);
                open(s, Start::New);
                enter(s, Some(MAIN));
                assert_eq!(kept(s), (rows + 1, private), "nothing ends yet");
            };
            let spec = rune::AppSpec::new("Tarn", SIZE, || unreachable!(), crate::views::view);
            let app = rune::App::new(spec).init(move || s).turn_scope_with_key(enter, leave).on_close(|_, _| {}).on_quit(asked);
            let mut rt = app.headless_runtime(SIZE, rune::Env::new(true, 1.0));
            rt.frame(0.0);
            rt.update(|s, _| {
                s.save_place();
                open(s, if burner { Start::Burner } else { Start::New });
                s.focused = closes.to_owned();
            });
            rt.request_quit(rune::QuitReason::SessionEnd);
            let s = &mut rt.state;
            for _ in 0..2 {
                enter(s, Some("window-2"));
                assert!(s.open && s.at == "window-2");
                assert_eq!(kept(s), (2, before), "{closes} is gone for good");
                assert_eq!(s.parked.contains_key("window-1"), closes == MAIN);
                assert_eq!(s.parked[MAIN].open, closes != MAIN, "the first one stays, hidden");
            }
        }
    }

    #[test]
    fn the_closed_first_window_shows_no_page_until_it_opens_again() {
        fn poll(s: &mut State, what: &str) {
            enter(s, Some(MAIN));
            for _ in 0..3 {
                s.follow_others();
                crate::web::poll(s);
            }
            assert!(!s.open && s.pages.is_empty() && s.live.values().all(|l| l.failed.is_none()), "{what}: it asks for no page");
        }
        for what in ["nothing else", "its space goes", "the private space closes", "its tab goes"] {
            let mut s = fresh();
            let home = s.model.current_space().unwrap().space.clone();
            let [a, _] = ["a.test", "b.test"].map(|host| tab(&mut s, host));
            s.select_key(a);
            s.core.disk.create_space(home.profile_id, "Second", "").unwrap();
            let second = open(&mut s, Start::Private);
            enter(&mut s, Some(MAIN));
            s.end_window();
            poll(&mut s, "closed");
            enter(&mut s, Some(&second));
            match what {
                "its space goes" => s.core.disk.delete_space(home.id).unwrap(),
                "the private space closes" => crate::views::run_command(&mut s, Command::ClosePrivateSpace, &mut Tx::default()),
                "its tab goes" => s.core.disk.delete_tab(a.id).unwrap(),
                _ => {}
            }
            poll(&mut s, what);
            assert!(s.model.active.is_none(), "{what}: it shows no tab");
            s.switch_space(0);
            poll(&mut s, "a space was picked for it");
            enter(&mut s, Some(&second));
            assert_eq!(open(&mut s, Start::New), MAIN);
            enter(&mut s, Some(MAIN));
            s.follow_others();
            assert!(s.open && s.on_start_page(), "{what}: it opens again");
            let c = tab(&mut s, "c.test");
            assert_eq!(s.on_screen(), [c]);
        }
    }

    #[test]
    fn each_window_keeps_its_own_tab_and_fields_and_shares_the_settings() {
        let mut s = fresh();
        let a = tab(&mut s, "a.test");
        let second = open(&mut s, Start::New);
        enter(&mut s, Some(&second));
        assert!(s.on_start_page() && s.current().tabs.len() == 1, "the same space, its own start page");
        s.open_command();
        s.prefs.reduce_motion = true;
        enter(&mut s, Some(MAIN));
        assert!(s.model.active == Some(a) && s.command.is_none() && s.prefs.reduce_motion);
        enter(&mut s, Some(SETTINGS));
        assert_eq!(s.at, second, "Settings works on the browser window in front");
    }

    #[test]
    fn a_tab_opened_or_closed_in_one_window_shows_in_the_other() {
        let mut s = fresh();
        let a = tab(&mut s, "a.test");
        let second = open(&mut s, Start::New);
        enter(&mut s, Some(&second));
        s.follow_others();
        s.select_key(a);
        enter(&mut s, Some(MAIN));
        let b = tab(&mut s, "b.test");
        s.close_tab(a);
        enter(&mut s, Some(&second));
        assert!(s.follow_others());
        assert!(s.tab(a).is_none() && s.model.active == Some(b), "the closed tab makes way for one that is there");
        assert!(!s.follow_others() || !s.follow_others(), "it comes to rest");
    }

    #[test]
    fn favorites_show_in_every_space_only_when_asked_and_in_all_windows_at_once() {
        use browser_core::prefs::FAVORITES_EVERYWHERE;
        let mut s = fresh();
        let a = tab(&mut s, "a.test");
        s.drop_at(a, browser_core::sidebar::DropAt::zone(TabKind::Tile, None, None));
        let profile = s.model.profile().unwrap().1;
        s.core.disk.create_space(profile, "B", "").unwrap();
        let core = s.core.clone();
        s.model.reload_spaces(&core);
        let second = open(&mut s, Start::New);
        for window in [MAIN, second.as_str()] {
            enter(&mut s, Some(window));
            s.switch_space(1);
            assert!(s.current().tiles.is_empty());
        }
        s.set_switch(FAVORITES_EVERYWHERE, true);
        for window in [MAIN, second.as_str()] {
            enter(&mut s, Some(window));
            assert_eq!(s.current().tiles.iter().map(|t| t.key).collect::<Vec<_>>(), [a]);
        }
        s.select_key(a);
        s.set_switch(FAVORITES_EVERYWHERE, false);
        assert!(s.current().tiles.is_empty() && s.model.active.is_none(), "the tab that went is no longer the one shown");
    }

    #[test]
    fn clearing_history_forgets_the_closed_tabs_of_every_window() {
        let mut s = fresh();
        s.prefs.keep_closed = true;
        let a = tab(&mut s, "a.test");
        s.close_tab(a);
        let kept = |s: &State| s.core.disk.setting("desktop.recently_closed").unwrap().unwrap_or_default().contains("a.test");
        assert!(kept(&s) && !s.model.closed_tabs.is_empty());
        let second = open(&mut s, Start::New);
        enter(&mut s, Some(&second));
        s.clear_history(browser_core::library::HistoryRange::All);
        enter(&mut s, Some(MAIN));
        assert!(s.model.closed_tabs.is_empty(), "nothing to reopen in the other window");
        s.save_recent();
        assert!(!kept(&s), "and nothing it writes back");
    }

    #[test]
    fn icons_are_read_as_they_are_shown_and_cleared_history_leaves_only_those_of_open_tabs() {
        let mut s = fresh();
        let profile = s.model.profile().unwrap();
        let png = engine::favicon::png_from_premultiplied(1, 1, vec![255; 4]).unwrap();
        for host in ["a.test", "b.test", "c.test", "d.test"] {
            s.core.disk.set_favicon(profile.1, host, &png).unwrap();
        }
        s.forget_icons(|_| true);
        let a = tab(&mut s, "a.test");
        s.sync();
        let read = |s: &State| s.icons.borrow().keys().map(|(_, host)| host.clone()).collect::<Vec<_>>();
        assert!(s.tab(a).unwrap().icon.is_some());
        assert_eq!(read(&s), ["a.test"], "the other site's icon is not read before it is shown");
        assert!(s.host_icon("c.test").is_some());
        let space = s.core.disk.create_space(profile.1, "Other", "").unwrap();
        s.core.disk.create_tab(space.id, TabKind::Ephemeral, None, "https://d.test/", "").unwrap();
        s.clear_history(browser_core::library::HistoryRange::All);
        s.sync();
        assert!(s.tab(a).unwrap().icon.is_some() && s.host_icon("d.test").is_some(), "tabs of every space keep theirs");
        assert!(s.host_icon("b.test").is_none() && s.host_icon("c.test").is_none());
    }

    #[test]
    fn a_new_icon_takes_the_place_of_the_menu_bars() {
        let mut s = fresh();
        let a = tab(&mut s, "a.test");
        let site = (s.model.profile().unwrap(), "a.test".to_owned());
        s.menubar.icons.insert(site.clone(), [0].as_slice().into());
        let png = engine::favicon::png_from_premultiplied(1, 1, vec![255; 4]).unwrap();
        s.set_icon(a, "a.test", &png);
        assert_eq!(s.menubar.icons[&site][..], png[..]);
    }

    #[test]
    fn a_torn_tab_moves_to_a_temporary_window_whose_tabs_go_with_it() {
        let mut s = fresh();
        let (a, b) = (tab(&mut s, "a.test"), tab(&mut s, "b.test"));
        s.tear_off(b, Some([400.0, 900.0]), &mut Tx::default());
        assert!(s.tab(b).is_none() && s.model.active == Some(a));
        let torn = s.front.clone();
        enter(&mut s, Some(&torn));
        assert_eq!((s.model.active, s.spaces.len()), (Some(b), 1));
        s.end_window();
        assert_eq!((s.at.as_str(), s.front.as_str(), s.parked.len()), (MAIN, MAIN, 0));
        assert!(s.core.disk.tab(b.id).is_err() && s.tab(a).is_some());
    }

    /// Starts Tarn again over the same data, after Quit or a crash, with every saved window open.
    fn relaunch(mut s: State, dir: &std::path::Path, crash: bool) -> State {
        if crash {
            std::mem::forget(s);
        } else {
            s.each_window(|s| quitting(s, &mut Tx::default()));
            drop(s);
        }
        let mut s = State::open(dir);
        s.restore_windows(&mut Tx::default());
        s
    }

    /// The tab each window shows and whether the window is a temporary one, first window first.
    fn shown(s: &State) -> Vec<(Option<Id>, bool)> {
        let own = |tab: Option<TabKey>, model: &Model| (tab.map(|k| k.id), model.confined.is_some());
        let mut keys: Vec<_> = s.parked.keys().collect();
        keys.sort();
        std::iter::once(own(s.model.active, &s.model)).chain(keys.into_iter().map(|k| own(s.parked[k].model.active, &s.parked[k].model))).collect()
    }

    #[test]
    fn torn_and_new_windows_come_back_after_a_quit_and_a_crash_until_they_are_closed() {
        for crash in [false, true] {
            let dir = tempfile::tempdir().unwrap().keep();
            let mut s = State::open(&dir);
            let [a, b, c] = ["a.test", "b.test", "c.test"].map(|host| tab(&mut s, host));
            s.select_key(a);
            s.save_changes();
            s.tear_off(b, None, &mut Tx::default());
            s.set_switch(browser_core::prefs::TEAR_OFF_TEMPORARY, false);
            s.tear_off(c, None, &mut Tx::default());
            open(&mut s, Start::New);
            for start in [Start::Private, Start::Burner] {
                let key = open(&mut s, start);
                enter(&mut s, Some(&key));
                tab(&mut s, "secret.test");
                s.save_changes();
                enter(&mut s, Some(MAIN));
            }
            let windows = [(Some(a.id), false), (Some(b.id), true), (Some(c.id), false)];
            let mut s = relaunch(s, &dir, crash);
            assert_eq!(shown(&s)[..3], windows, "crash {crash}");
            assert_eq!(s.parked.len(), 3, "the private and the burner window are gone");
            assert!(s.core.disk.tab_ids().unwrap() == [a.id, b.id, c.id].into() && s.core.store(true).profiles().unwrap().is_empty());

            enter(&mut s, Some("window-1"));
            assert_eq!(s.model.active, Some(b));
            s.end_window();
            let s = relaunch(s, &dir, crash);
            assert_eq!((shown(&s)[1], s.parked.len()), ((Some(c.id), false), 2), "closed on purpose, it stays closed");
            assert!(s.core.disk.tab(b.id).is_err());
            drop(s);
            std::fs::remove_dir_all(&dir).ok();
        }
    }

    #[test]
    fn a_restored_window_keeps_its_tab_beside_an_empty_one() {
        for empty_first in [false, true] {
            let dir = tempfile::tempdir().unwrap().keep();
            let mut s = State::open(&dir);
            let [a, b] = ["a.test", "b.test"].map(|host| tab(&mut s, host));
            s.select_key(b);
            s.save_changes();
            open(&mut s, Start::New);
            let mut rows = s.core.disk.windows().unwrap();
            assert_eq!(rows.iter().map(|w| w.active_tab_id).collect::<Vec<_>>(), [Some(b.id), None]);
            std::mem::forget(s);
            let mut expected = [(Some(b.id), false), (Some(a.id), false)];
            if empty_first {
                let core = Core::open(&dir, true);
                (rows[0].active_tab_id, rows[1].active_tab_id) = (None, Some(b.id));
                rows.iter().for_each(|w| core.disk.update_window(w).unwrap());
                expected.reverse();
            }
            let mut s = State::open(&dir);
            s.restore_windows(&mut Tx::default());
            assert_eq!(shown(&s), expected, "empty first {empty_first}");
            drop(s);
            std::fs::remove_dir_all(&dir).ok();
        }
    }

    #[test]
    fn another_client_finds_the_torn_window_and_one_whose_row_was_never_written() {
        let dir = tempfile::tempdir().unwrap().keep();
        let mut s = State::open(&dir);
        let [a, b, c] = ["a.test", "b.test", "c.test"].map(|host| tab(&mut s, host));
        s.select_key(a);
        s.save_changes();
        s.tear_off(b, None, &mut Tx::default());
        s.model.tear_off(&s.core, c, "https://c.test/", true).unwrap();
        std::mem::forget(s);
        let core = Core::open(&dir, true);
        let rows = core.disk.windows().unwrap();
        assert_eq!(rows.iter().map(|w| w.active_tab_id).collect::<Vec<_>>(), [a, b, c].map(|k| Some(k.id)));
        for (row, key) in rows[1..].iter().zip([b, c]) {
            assert!(row.width >= f64::from(MIN_SIZE.0) && row.height >= f64::from(MIN_SIZE.1));
            let mut model = Model::new(4);
            model.reload_spaces(&core);
            let ix = model.launch_space(&core, row);
            model.switch_space(&core, ix);
            assert_eq!((model.confined, model.pick(|_| false)), (Some((false, row.space_id.unwrap())), Some(key)));
        }
        drop(core);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn closing_the_last_window_forgets_everything_private_and_the_first_comes_back() {
        let mut s = fresh();
        let second = open(&mut s, Start::Private);
        enter(&mut s, Some(&second));
        assert!(s.model.private());
        tab(&mut s, "secret.test");
        enter(&mut s, Some(MAIN));
        s.end_window();
        assert!(!s.open && !s.core.store(true).profiles().unwrap().is_empty(), "the private window is still open");
        enter(&mut s, Some(&second));
        s.end_window();
        assert!(s.core.store(true).profiles().unwrap().is_empty());
        assert!(!reopened(&mut s, false, &mut Tx::default()));
        assert!(s.open && s.on_start_page() && !s.model.private());
    }

    #[test]
    fn a_private_window_has_the_level_of_the_profile_shown_where_it_was_opened() {
        for (first, second) in [(ShieldLevel::Standard, ShieldLevel::Lockdown), (ShieldLevel::Lockdown, ShieldLevel::Standard)] {
            let mut s = fresh();
            let home = s.model.profile().unwrap().1;
            s.core.disk.set_profile_shield_level(home, first).unwrap();
            let other = s.core.disk.create_profile("Other", "other", false).unwrap().id;
            s.core.disk.set_profile_shield_level(other, second).unwrap();
            s.core.disk.create_space(other, "Other", "").unwrap();
            s.model.reload_spaces(&s.core.clone());
            s.switch_space(1);
            assert_eq!(s.model.profile(), Some((false, other)));
            let window = open(&mut s, Start::Private);
            enter(&mut s, Some(&window));
            assert_eq!((s.model.private(), s.shield()), (true, second));
            let again = open(&mut s, Start::Private);
            enter(&mut s, Some(&again));
            assert_eq!(s.shield(), second, "opened from the private window itself");
            s.end_window();
            enter(&mut s, Some(MAIN));
            s.switch_space(0);
            let again = open(&mut s, Start::Private);
            enter(&mut s, Some(&again));
            assert_eq!(s.shield(), ShieldLevel::Lockdown, "up from the stricter one, never down");
            for key in [again, window, MAIN.to_owned()] {
                enter(&mut s, Some(&key));
                s.end_window();
            }
            assert!(s.core.store(true).profiles().unwrap().is_empty());
            s.core.disk.set_profile_shield_level(home, ShieldLevel::Strict).unwrap();
            reopened(&mut s, false, &mut Tx::default());
            s.switch_space(0);
            let fresh = open(&mut s, Start::Private);
            enter(&mut s, Some(&fresh));
            assert_eq!(s.shield(), ShieldLevel::Strict, "a new one after the last window closed");
        }
    }

    #[test]
    fn a_private_window_a_later_launch_opens_has_the_level_of_the_window_in_front() {
        let mut s = fresh();
        let strict = s.core.disk.create_profile("Other", "other", false).unwrap().id;
        s.core.disk.set_profile_shield_level(strict, ShieldLevel::Strict).unwrap();
        s.core.disk.create_space(strict, "Other", "").unwrap();
        s.model.reload_spaces(&s.core.clone());
        let front = open(&mut s, Start::New);
        enter(&mut s, Some(&front));
        s.switch_space(1);
        enter(&mut s, Some(MAIN));
        assert_eq!((s.shield(), s.front.clone()), (ShieldLevel::Standard, front));
        crate::state::incoming::open_args(&mut s, rune::LaunchArgs::new(vec!["--private-window".into()], None), &mut Tx::default());
        let private = s.front.clone();
        enter(&mut s, Some(&private));
        assert_eq!((s.model.private(), s.shield()), (true, ShieldLevel::Strict));
    }

    #[test]
    fn a_profiles_downloads_leave_the_list_with_it() {
        use crate::web::Msg;
        type Does = fn(&mut State);
        let ways: [(&str, Does, Does); 7] = [
            ("the last window closes", |s| s.private_space(), |s| s.end_window()),
            ("the burner is left", |s| s.open_burner(), |s| s.switch_space(0)),
            (
                "the burner's window closes",
                |s| {
                    let burner = open(s, Start::Burner);
                    enter(s, Some(&burner));
                },
                |s| s.end_window(),
            ),
            (
                "the agent's window closes",
                |s| {
                    let agent = open(s, Start::Agent(None));
                    enter(s, Some(&agent));
                },
                |s| s.end_window(),
            ),
            ("the profile is deleted", |s| s.developer_profile(), |s| delete_shown(s)),
            ("its data is deleted", |s| s.developer_profile(), |s| s.delete_profile_data()),
            ("a private profile's data is deleted", |s| s.private_space(), |s| s.delete_profile_data()),
        ];
        for (way, begin, end) in ways {
            let mut s = fresh();
            let kept = s.model.profile().unwrap();
            begin(&mut s);
            let profile = s.model.profile().unwrap();
            assert_ne!(profile, kept, "{way}");
            let reports = |s: &State, of| (s.engine.download_sink(of, Msg::Download), s.engine.download_sink(of, Msg::ChromiumDownload));
            let (webkit, chromium) = reports(&s, profile);
            let progress = |id, paused| {
                let path = format!("/tmp/{id}.zip").into();
                engine::Event::DownloadProgress { id, retry: None, path, done: 1, total: None, paused }
            };
            webkit(progress(1, true));
            chromium(progress(2, false));
            reports(&s, kept).0(progress(3, true));
            crate::web::settle_downloads(&mut s, |_| true);
            assert_eq!(s.transfers().count(), 2, "{way}");
            let late = |s: &mut State| {
                for (tell, id) in [(&webkit, 1), (&chromium, 2), (&webkit, 4), (&chromium, 5)] {
                    tell(progress(id, false));
                    crate::web::settle_downloads(s, |_| true);
                    assert_eq!(s.transfers().filter(|t| t.id != 3).count(), 0, "{way}: {id}");
                    tell(engine::Event::DownloadFinished {
                        id,
                        url: None,
                        path: format!("/tmp/{id}.zip").into(),
                        started: std::time::SystemTime::UNIX_EPOCH,
                        quarantined: true,
                    });
                    crate::web::settle_downloads(s, |_| true);
                    assert!(s.saved_downloads().is_empty(), "{way}: {id}");
                }
            };
            end(&mut s);
            late(&mut s);
            while s.any_open() {
                s.end_window();
            }
            assert_eq!(s.library.transfers.iter().filter(|t| t.id != 3).count(), 0, "{way}");
            reopened(&mut s, false, &mut Tx::default());
            s.private_space();
            late(&mut s);
        }
    }

    #[test]
    fn a_private_profiles_downloads_stop_before_it_goes() {
        type Does = fn(&mut State);
        let ways: [(&str, Does, Does); 4] = [
            ("the burner is left", |s| s.open_burner(), |s| s.switch_space(0)),
            (
                "the burner's window closes beside another",
                |s| {
                    let burner = open(s, Start::Burner);
                    enter(s, Some(&burner));
                },
                |s| s.end_window(),
            ),
            (
                "the agent's window closes beside another",
                |s| {
                    let agent = open(s, Start::Agent(None));
                    enter(s, Some(&agent));
                },
                |s| s.end_window(),
            ),
            ("the last window closes", |s| s.private_space(), |s| s.end_window()),
        ];
        for (way, begin, end) in ways {
            let mut s = fresh();
            begin(&mut s);
            let tell = s.engine.download_sink(s.model.profile().unwrap(), crate::web::Msg::Download);
            tell(engine::Event::DownloadProgress { id: 1, retry: None, path: "/tmp/1.zip".into(), done: 1, total: None, paused: false });
            crate::web::settle_downloads(&mut s, |_| true);
            assert!(s.library.stopped.borrow().is_empty(), "{way}");
            end(&mut s);
            assert_eq!(*s.library.stopped.borrow(), [(1, true)], "{way}: stopped at once, while its store is in reach");
        }
    }

    #[test]
    fn closing_the_private_space_forgets_it_in_every_window_and_asks_only_while_a_download_runs() {
        let (mut s, mut tx) = (fresh(), Tx::default());
        let profile = s.model.profile().unwrap();
        s.core.disk.create_space(profile.1, "Second", "").unwrap();
        s.model.reload_spaces(&s.core.clone());
        s.switch_space(1);
        s.private_space();
        let private = s.model.profile().unwrap();
        let a = tab(&mut s, "a.test");
        s.core.store(true).add_history_bulk(private.1, [("https://a.test/", "A", 1)]).unwrap();
        let second = open(&mut s, Start::Private);
        enter(&mut s, Some(&second));
        assert_eq!(s.model.profile(), Some(private));
        tab(&mut s, "b.test");
        enter(&mut s, Some(MAIN));
        let tell = s.engine.download_sink(private, crate::web::Msg::Download);
        tell(engine::Event::DownloadProgress { id: 1, retry: None, path: "/tmp/1.zip".into(), done: 1, total: None, paused: false });
        crate::web::settle_downloads(&mut s, |_| true);
        let close = |s: &mut State, tx: &mut Tx| crate::views::run_command(s, Command::ClosePrivateSpace, tx);
        close(&mut s, &mut tx);
        assert!(s.menu.is_some() && s.model.profile() == Some(private), "it asks and nothing went yet");
        crate::menus::pick(&mut s, "cancel", &mut tx);
        assert_eq!((s.model.profile(), s.library.transfers.len()), (Some(private), 1));
        close(&mut s, &mut tx);
        crate::menus::pick(&mut s, "close", &mut tx);
        assert!(s.library.transfers.is_empty() && s.model.current_space().is_some_and(|sp| sp.space.name == "Second"), "where it was opened from");
        assert!(s.core.store(true).tab(a.id).is_err() && s.core.store(true).history(private.1, 10).unwrap().is_empty());
        assert!(s.model.closed_tabs.is_empty() && !s.runs(Command::ClosePrivateSpace, &s.palette_state()));
        enter(&mut s, Some(&second));
        assert!(!s.model.private() && s.model.spaces.iter().all(|sp| !sp.private), "the other window left it too");
        s.private_space();
        assert!(s.model.profile().is_some_and(|next| next.0 && next != private) && s.model.tabs.is_empty());
        close(&mut s, &mut tx);
        assert!(s.menu.is_none() && !s.model.private(), "no question without a download");
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn a_download_still_running_as_tarn_quits_is_listed_as_failed() {
        let mut s = fresh();
        let profile = s.model.profile().unwrap();
        let tell = s.engine.download_sink(profile, crate::web::Msg::ChromiumDownload);
        let progress = |id: u64| {
            let retry = format!("https://a.test/{id}.zip").parse().ok();
            engine::Event::DownloadProgress { id, retry, path: format!("/tmp/{id}.zip").into(), done: 1, total: None, paused: false }
        };
        tell(progress(1));
        crate::web::settle_downloads(&mut s, |_| true);
        tell(progress(2));
        s.leave(true, true);
        tell(progress(1));
        tell(engine::Event::DownloadCancelled(1));
        crate::web::settle_downloads(&mut s, |_| true);
        let mut rows: Vec<_> = s.saved_downloads().into_iter().map(|d| (d.url, d.state)).collect();
        rows.sort();
        assert_eq!(rows, [1, 2].map(|id| (format!("https://a.test/{id}.zip"), "failed".to_owned())));
    }

    #[test]
    fn a_store_saves_while_a_download_of_its_own_runs_or_rests() {
        let mut s = fresh();
        let profile = s.model.profile().unwrap();
        let tells = [s.engine.download_sink(profile, crate::web::Msg::ChromiumDownload), s.engine.download_sink(profile, crate::web::Msg::Download)];
        for (id, (tell, saves)) in (1..).zip(tells.iter().zip([false, true])) {
            tell(engine::Event::DownloadProgress { id, retry: None, path: "/tmp/1.zip".into(), done: 1, total: None, paused: saves });
            crate::web::settle_downloads(&mut s, |_| true);
            assert_eq!(s.saves_in(profile), saves);
        }
        assert!(!s.saves_in((true, profile.1)), "another profile's");
        tells[1](engine::Event::DownloadCancelled(2));
        crate::web::settle_downloads(&mut s, |_| true);
        assert!(!s.saves_in(profile), "it ended");
    }

    #[test]
    fn a_profile_that_could_not_be_deleted_keeps_its_downloads() {
        let mut s = fresh();
        s.developer_profile();
        let profile = s.model.profile().unwrap();
        let tell = s.engine.download_sink(profile, crate::web::Msg::Download);
        let progress = |done| engine::Event::DownloadProgress { id: 1, retry: None, path: "/tmp/1.zip".into(), done, total: None, paused: false };
        tell(progress(1));
        s.core.disk.delete_profile(profile.1).unwrap();
        s.delete_profile_data();
        assert!(s.toast.as_ref().is_some_and(|t| t.text.starts_with("Deleting failed")));
        tell(progress(2));
        crate::web::settle_downloads(&mut s, |_| true);
        assert_eq!(s.library.transfers.iter().map(|t| t.done).collect::<Vec<_>>(), [2], "its line stays open");
    }

    fn delete_shown(s: &mut State) {
        let name = s.core.disk.profile(s.model.profile().unwrap().1).unwrap().name;
        s.edit_space(Command::DeleteProfile);
        s.submit_prompt(&name);
    }

    #[test]
    fn what_a_window_draws_leaves_the_others_as_they_were() {
        use crate::{safety::with_its_blur, themes::Sheet};
        let mut s = fresh();
        s.sheet_kind.set(Sheet::System);
        s.marks_bar.set(true);
        s.safety.card_view.replace(Some(rune::NativeView::new()));
        let second = open(&mut s, Start::New);
        enter(&mut s, Some(&second));
        assert_eq!((s.drawn_size.get(), s.sheet_kind.get(), s.marks_bar.get()), (None, Sheet::Solid, false));
        with_its_blur(&s, None);
        s.drawn_size.set(Some([900.0, 700.0]));
        s.sheet_kind.set(Sheet::Drawn);
        enter(&mut s, Some(MAIN));
        assert!(s.safety.card_view.borrow().is_some(), "the card here is still blurred");
        assert!(s.drawn_size.get().is_none() && s.sheet_kind.get() == Sheet::System && s.marks_bar.get());
    }

    #[test]
    fn a_new_window_brings_back_the_hidden_first_one() {
        let mut s = fresh();
        let second = open(&mut s, Start::New);
        s.end_window();
        enter(&mut s, Some(&second));
        s.open_window(Start::New, &mut Tx::default());
        assert_eq!((s.parked.len(), s.parked[MAIN].open), (1, true));
    }

    #[test]
    fn lockdown_asks_before_it_deletes_what_the_profile_keeps() {
        let mut s = fresh();
        s.choose_shield(ShieldLevel::Strict);
        assert_eq!(s.shield(), ShieldLevel::Strict);
        s.choose_shield(ShieldLevel::Lockdown);
        assert_eq!(s.shield(), ShieldLevel::Strict, "nothing changes before the answer");
        let asked = s.toast.take().unwrap();
        assert!(asked.text.starts_with("Use Lockdown for the profile"), "{}", asked.text);
        asked.action().unwrap()(&mut s, &mut Tx::default());
        assert_eq!(s.shield(), ShieldLevel::Lockdown);
        s.private_space();
        s.choose_shield(ShieldLevel::Lockdown);
        assert_eq!(s.shield(), ShieldLevel::Lockdown, "a private space keeps nothing, so nothing is asked");
    }

    #[test]
    fn a_shield_change_reaches_the_pages_of_every_window() {
        let mut s = fresh();
        let a = tab(&mut s, "a.test");
        s.pages.insert(a, crate::web::tests_page());
        open(&mut s, Start::New);
        let second = s.front.clone();
        enter(&mut s, Some(&second));
        s.set_shield(ShieldLevel::Lockdown);
        enter(&mut s, Some(MAIN));
        assert!(s.pages.is_empty(), "a page made at the old level does not stay");
    }

    /// A tab a page's link opened behind the one shown, and the page it came from.
    fn linked(s: &mut State) -> (TabKey, Option<Option<url::Url>>) {
        let a = tab(s, "a.test");
        let from = url::Url::parse("https://a.test/").ok();
        let url = url::Url::parse("https://b.test/").unwrap();
        crate::web::kit_event(s, a, engine::Event::OpenTab { url, from: from.clone(), background: true, split: false });
        let key = s.model.tabs.iter().find(|t| t.url == "https://b.test/").map(|t| TabKey { private: false, id: t.id }).unwrap();
        assert!(s.model.active == Some(a) && link_opener(&s.core, key) == Some(from.clone()));
        (key, Some(from))
    }

    #[test]
    fn a_links_tab_first_shown_in_another_window_stays_a_link() {
        let mut s = fresh();
        let (key, from) = linked(&mut s);
        let second = open(&mut s, Start::New);
        enter(&mut s, Some(&second));
        s.follow_others();
        s.select_key(key);
        assert!(link_opener(&s.core, key) == from);
    }

    #[test]
    fn a_links_tab_torn_off_before_it_loads_stays_a_link() {
        let mut s = fresh();
        let (key, from) = linked(&mut s);
        s.tear_off(key, None, &mut Tx::default());
        let torn = s.front.clone();
        enter(&mut s, Some(&torn));
        assert!(s.at != MAIN && s.model.active == Some(key));
        assert!(link_opener(&s.core, key) == from);
    }

    #[test]
    fn a_links_tab_moved_to_another_space_stays_a_link() {
        let mut s = fresh();
        let (key, from) = linked(&mut s);
        s.core.disk.create_space(s.model.profile().unwrap().1, "B", "").unwrap();
        let core = s.core.clone();
        s.model.reload_spaces(&core);
        s.move_to_space(key, 1);
        s.switch_space(1);
        assert!(s.model.tab(key).is_some() && link_opener(&s.core, key) == from);
    }

    #[test]
    fn a_links_tab_put_to_sleep_and_woken_in_another_window_stays_a_link() {
        let mut s = fresh();
        let (key, from) = linked(&mut s);
        s.select_key(key);
        s.pages.insert(key, crate::web::tests_page());
        s.drop_page(key);
        assert!(link_opener(&s.core, key) == from);
        let second = open(&mut s, Start::New);
        enter(&mut s, Some(&second));
        s.follow_others();
        s.select_key(key);
        assert!(link_opener(&s.core, key) == from);
    }

    #[test]
    fn a_links_page_that_hangs_crashes_or_is_reloaded_before_it_shows_stays_a_link() {
        let mut s = fresh();
        let (key, from) = linked(&mut s);
        s.select_key(key);
        s.pages.insert(key, crate::web::tests_page());
        s.reload_page();
        assert!(s.pages.contains_key(&key) && link_opener(&s.core, key) == from);
        s.tests_settle();
        s.reload_hung();
        assert!(!s.pages.contains_key(&key) && link_opener(&s.core, key) == from);
        s.pages.insert(key, crate::web::tests_page());
        crate::web::kit_event(&mut s, key, engine::Event::ContentProcessTerminated);
        s.reload_page();
        assert!(!s.stands_in(key) && link_opener(&s.core, key) == from);
    }

    #[test]
    fn a_link_that_fails_in_the_tab_of_its_page_stays_that_pages_link() {
        let failed = |url: &str| engine::Event::Failed { url: url::Url::parse(url).ok(), code: -1004, message: "It failed.".into() };
        let mut s = fresh();
        let key = tab(&mut s, "a.test");
        crate::web::kit_event(&mut s, key, failed("https://a.test/"));
        assert!(link_opener(&s.core, key).is_none(), "the user's own address stays the user's");
        crate::web::tests_commit(&mut s, key, "https://a.test/");
        crate::web::kit_event(&mut s, key, failed("https://b.test/"));
        assert_eq!(s.model.tab(key).unwrap().url, "https://b.test/");
        assert!(link_opener(&s.core, key) == Some(url::Url::parse("https://a.test/").ok()));
        s.load_in(key, "https://c.test/");
        crate::web::kit_event(&mut s, key, failed("https://c.test/x"));
        assert!(link_opener(&s.core, key).is_none(), "as does where it led");
    }

    #[test]
    fn a_link_a_site_rule_sends_to_another_space_stays_a_link() {
        let mut s = fresh();
        let a = tab(&mut s, "a.test");
        let profile = s.model.profile().unwrap().1;
        let to = s.core.disk.create_space(profile, "B", "").unwrap();
        s.core.disk.set_space_rule("b.test", to.id).unwrap();
        let core = s.core.clone();
        s.model.reload_spaces(&core);
        let from = url::Url::parse("https://a.test/").ok();
        let url = url::Url::parse("https://b.test/").unwrap();
        crate::web::kit_event(&mut s, a, engine::Event::OpenTab { url, from: from.clone(), background: true, split: false });
        let key = s.model.active.unwrap();
        assert_eq!((s.model.spaces[s.model.space_ix].space.id, s.model.tab(key).unwrap().url.as_str()), (to.id, "https://b.test/"));
        assert!(link_opener(&s.core, key) == Some(from));
    }

    #[test]
    fn a_links_tab_pinned_before_it_shows_keeps_the_page_it_then_shows() {
        use browser_core::sidebar::DropAt;
        let ways: [fn(&mut State, TabKey); 4] = [
            |s, key| s.toggle_pin(key),
            |s, key| s.toggle_tile(key),
            |s, key| s.drop_at(key, DropAt::zone(TabKind::Pinned, None, None)),
            |s, key| s.drop_at(key, DropAt::zone(TabKind::Tile, None, None)),
        ];
        for pin in ways {
            let dir = tempfile::tempdir().unwrap();
            let mut s = State::open(dir.path());
            let (key, _) = linked(&mut s);
            let pinned = |s: &State| s.core.disk.tab(key.id).unwrap().pinned_url;
            pin(&mut s, key);
            assert!(s.core.disk.tab(key.id).unwrap().kind != TabKind::Ephemeral && pinned(&s).is_none());
            s.save_changes();
            drop(s);
            let mut s = State::open(dir.path());
            assert!(pinned(&s).is_none() && link_opener(&s.core, key).is_some(), "still a link after a restart");
            crate::web::tests_commit(&mut s, key, "https://b.test/shown");
            assert_eq!(pinned(&s).as_deref(), Some("https://b.test/shown"));
            crate::web::tests_commit(&mut s, key, "https://b.test/next");
            assert_eq!(pinned(&s).as_deref(), Some("https://b.test/shown"));
        }
    }

    #[test]
    fn a_links_address_becomes_the_pinned_page_only_once_it_was_shown() {
        let mut s = fresh();
        let (key, _) = linked(&mut s);
        s.toggle_pin(key);
        s.core.disk.set_pinned_url(key.id, "https://pin.test/").unwrap();
        let pinned = |s: &State| s.core.disk.tab(key.id).unwrap().pinned_url.unwrap();
        s.pinned_url(key, true);
        assert_eq!(pinned(&s), "https://pin.test/");
        crate::web::tests_commit(&mut s, key, "https://b.test/");
        s.pinned_url(key, true);
        assert_eq!(pinned(&s), "https://b.test/");
    }

    #[test]
    fn a_links_tab_closed_and_reopened_or_copied_stays_a_link() {
        let mut s = fresh();
        let (key, from) = linked(&mut s);
        s.duplicate(key);
        let copy = s.model.active.unwrap();
        assert!(copy != key && link_opener(&s.core, copy) == from);
        s.close_tab(copy);
        s.close_tab(key);
        s.reopen_tab();
        let back = s.model.active.unwrap();
        assert_eq!(s.model.tab(back).unwrap().url, "https://b.test/");
        assert!(link_opener(&s.core, back) == from);
    }

    #[test]
    fn a_links_tab_stays_a_link_after_a_restart_until_it_shows_a_page() {
        let dir = tempfile::tempdir().unwrap().keep();
        let mut s = State::open(&dir);
        let (key, _) = linked(&mut s);
        drop(s);
        let mut s = State::open(&dir);
        s.select_key(key);
        assert!(link_opener(&s.core, key) == Some(None), "judged as a link of no page");
        let commits = |url: &str, error_page| engine::Event::Committed {
            url: url::Url::parse(url).unwrap(),
            title: String::new(),
            can_go_back: false,
            can_go_forward: false,
            error_page,
        };
        s.safety_event(key, commits("about:blank", false));
        assert!(link_opener(&s.core, key).is_some(), "the empty page before it does not count");
        s.safety_event(key, commits("https://b.test/", true));
        assert!(link_opener(&s.core, key).is_some(), "nor does an error page");
        s.safety_event(key, commits("https://b.test/", false));
        assert!(link_opener(&s.core, key).is_none());
        drop(s);
        assert!(link_opener(&State::open(&dir).core, key).is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_load_of_the_users_own_is_no_link() {
        let mut s = fresh();
        let (key, _) = linked(&mut s);
        s.load_in(key, "https://c.test/");
        assert!(link_opener(&s.core, key).is_none());
        s.new_tab("http://192.168.1.1/");
        let typed = s.model.active.unwrap();
        assert!(link_opener(&s.core, typed).is_none(), "an address the user typed on their own network opens");
    }
}
