//! Several browser windows over one `State`. What belongs to one window (its space, tabs on
//! screen, pages, open menus and fields) sits in `State`'s own fields while that window has its
//! turn and in `parked` otherwise; `enter`, Rune's turn scope, swaps it in. Everything not listed
//! in `per_window!` is shared by all windows.

use std::time::{Duration, Instant};

use browser_core::tabs::Torn;
use browser_core::windows::{Frame, onto_screen};
use rune::{SharedWindowSpec, Titlebar, Tx, WindowOptions, WindowPlacement};
use store::SavedWindow;

use super::*;
use crate::design;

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
    sidebar: bool = true;
    sidebar_width: f32 = 240.0;
    saved: Option<Saved> = None;
    command: Option<TextEdit> = None;
    picked: usize = 0;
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
    typed_address: String = String::new();
    address_target: Option<url::Url> = None;
    toast: Option<crate::toast::Toast> = None;
    setup: Option<usize> = None;
    rest: browsing::Rest = Default::default();
    library: crate::library::Library = Default::default();
    tools: crate::tools::Tools = Default::default();
    cursor: engine::osr::Cursor = engine::osr::Cursor::Pointer;
    hover_link: Option<String> = None;
    history_menu: Option<crate::menus::HistoryRequest> = None;
    page_menu: Option<(TabKey, engine::osr::Menu)> = None;
    page_fullscreen: Option<TabKey> = None;
    fullscreen_applied: bool = false;
    page_pointer: (f32, f32) = (0.0, 0.0);
    page_dark: bool = false;
    drawn_dark: std::cell::Cell<bool> = std::cell::Cell::new(false);
    safety: safety::Safety = Default::default();
    ext_here: extensions::Here = Default::default();
    assistant: assistant::Assistant = Default::default();
    drag: Option<crate::drag::TabDrag> = None;
    zones: Vec<(crate::drag::Zone, [f32; 4])> = Vec::new();
    splits: browser_core::split::Splits<TabKey> = Default::default();
    bar: sidebar::Bar = sidebar::Bar::load(&core.disk);
    burner_from: Option<(bool, Id)> = None;
    switcher: Option<(browser_core::switcher::Switcher, Instant)> = None;
    find_tabs: Option<crate::find_tabs::Search> = None;
    find_after: Option<(TabKey, String)> = None;
}

/// What a new window shows first.
#[derive(Clone, Debug)]
pub enum Start {
    /// The start page of the space it was opened from.
    New,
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
    let key = key.unwrap_or(MAIN);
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
        s.focused = tx.window_key().unwrap_or(MAIN).to_owned();
        if s.focused != SETTINGS {
            s.front.clone_from(&s.focused);
        }
    }
}

/// The window moved or was resized; one that opened off every screen comes back onto the first.
pub fn placed(s: &mut State, at: WindowPlacement, tx: &mut Tx) -> bool {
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

/// A window closed. As the app quits its row stays, so the next launch opens it again.
pub fn closed(s: &mut State, _: &mut Tx) {
    if !rune::quitting() {
        s.end_window();
    }
}

/// As Tarn quits, in each open window: saves where it stands, stops downloads, lets a downloaded
/// update start before Chromium, which can take seconds, shuts down.
pub fn quitting(s: &mut State, _: &mut Tx) {
    s.save_frame_after(Duration::ZERO);
    s.core.profiles.borrow().values().for_each(|rt| rt.data.quit_downloads());
    s.core.retired_stores.borrow().iter().for_each(engine::DataStore::quit_downloads);
    s.finish_updates();
    s.engine.shutdown();
}

/// The Dock icon was clicked: with no window open, the first one comes back (Rune shows it).
pub fn reopened(s: &mut State, _: bool, _: &mut Tx) -> bool {
    if !s.any_open() {
        s.show(MAIN);
        s.begin_window(Start::New);
    }
    false
}

impl Own {
    /// The sidebar as in the window `s` shows, and as last saved, so opening or closing a window
    /// writes no setting.
    fn looks_like(&mut self, s: &State) {
        (self.sidebar, self.sidebar_width, self.saved) = (s.sidebar, s.sidebar_width, s.saved.clone());
    }

    pub(super) fn takes_links(&self) -> bool {
        self.open && !self.model.burner_shown() && self.model.confined.is_none()
    }
}

impl Own {
    /// Whether this is an open window of the user's, neither an agent's nor a burner.
    pub fn users(&self) -> bool {
        self.open && self.model.agent_profile.is_none() && !self.model.burner_shown()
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

    /// Whether another window shows `key` in a page of its own.
    pub fn live_elsewhere(&self, key: TabKey) -> bool {
        self.parked.values().any(|w| w.pages.contains_key(&key))
    }

    /// The tab a window falls back to: not one another window shows already.
    pub(super) fn pick_tab(&mut self) -> Option<TabKey> {
        let parked = &self.parked;
        self.model.pick(|k| parked.values().any(|w| w.pages.contains_key(&k)))
    }

    /// Whether another window's pages sent something it has not read yet.
    pub fn others_waiting(&self) -> bool {
        self.parked.values().any(|w| w.queue.waiting())
    }

    /// Reads spaces and tabs again when another window changed them; true when it did.
    pub fn follow_others(&mut self) -> bool {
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
        self.model.reload_space(&core);
        if self.model.active.is_some_and(|k| self.model.tab(k).is_none()) {
            self.model.active = None;
            if let Some(key) = self.pick_tab() {
                self.select_key(key);
            }
        }
        self.sync();
        true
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
        let (here, private) = (self.at.clone(), self.model.private());
        let from = self.model.current_space().filter(|_| !private && self.model.confined.is_none()).map(|s| s.space.id);
        let row = match &start {
            Start::Saved(row) | Start::Torn(_, row) => row.clone(),
            _ => self.window_beside(from),
        };
        let main_hidden = if here == MAIN { !self.open } else { self.parked.get(MAIN).is_some_and(|w| !w.open) };
        if main_hidden && !matches!(start, Start::Torn(..) | Start::Agent(_)) {
            self.show(MAIN);
            self.window = SavedWindow { id: 0, ..row };
            self.begin_window(start);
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
        self.begin_window(start);
        self.show(&here);
        self.front.clone_from(&key);
        let spec = SharedWindowSpec::new(key, "Tarn", (row.width as f32, row.height as f32), crate::views::view)
            .min_size(MIN_SIZE)
            .poll(crate::poll)
            .on_key(crate::views::number_keys)
            .on_focus(focused)
            .on_close(closed)
            .on_placement(placed)
            .titlebar(Titlebar::new(design::size::HEADER))
            .options(WindowOptions::default().transparent(crate::views::GLASS))
            .logical_position((row.x, row.y));
        Some(tx.open_shared_window(spec))
    }

    /// The window's size in points, once it is known.
    pub fn size(&self) -> Option<[f32; 2]> {
        let (w, h) = self.frame.map_or((self.window.width, self.window.height), |([_, _, w, h], _)| (w, h));
        (w > 0.0 && h > 0.0).then_some([w as f32, h as f32])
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

    /// Shows what a window that just opened starts with.
    fn begin_window(&mut self, start: Start) {
        self.open = true;
        let core = self.core.clone();
        self.model.reload_spaces(&core);
        let ix = match &start {
            Start::Saved(row) => Some(self.model.launch_space(&core, row)),
            Start::Torn(torn, _) => self.model.launch_torn(&core, *torn),
            Start::Private => self.model.private_space(&core),
            Start::Burner => self.model.open_burner(&core),
            Start::Agent(None) => self.model.open_agent(&core),
            Start::Agent(Some(profile)) => self.model.open_agent_in(&core, *profile),
            Start::New => self.window.space_id.and_then(|id| self.model.spaces.iter().position(|s| !s.private && s.space.id == id)),
        };
        self.model.switch_space(&core, ix.or_else(|| self.model.spaces.iter().position(|s| !s.private)).unwrap_or(0));
        let tab = match &start {
            Start::Torn(torn, _) => Some(torn.key),
            Start::Saved(_) => self.pick_tab(),
            _ => None,
        };
        if let Some(key) = tab {
            self.select_key(key);
        }
        self.sync();
        if self.on_start_page() {
            self.focus_start();
        }
    }

    /// Ends this window: its pages go, a temporary or burner space with it, and with the last
    /// window everything private.
    fn end_window(&mut self) {
        let core = self.core.clone();
        if self.model.burner.is_some() {
            self.model.burn(&core);
        }
        self.agent_window_ended();
        self.pages.retain(|_, _| self.model.agent_profile.is_none());
        self.model.burn_agent(&core);
        self.model.release_confined(&core);
        self.live.clear();
        self.pages.clear();
        core.disk.delete_window(self.window.id).ok();
        self.engine.keep_downloads();
        let key = self.at.clone();
        let mut fresh = Own::fresh(&core, SavedWindow::default());
        fresh.open = false;
        fresh.looks_like(self);
        self.swap(&mut fresh);
        self.keys_applied.retain(|(w, _)| *w != key || key == MAIN);
        let next = self.parked.iter().find(|(_, w)| w.open).map(|(k, _)| k.clone());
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
        let core = self.core.clone();
        core.profiles.borrow_mut().retain(|(private, _), _| !*private);
        core.burners.borrow_mut().clear();
        for profile in core.store(true).profiles().unwrap_or_default() {
            core.store(true).delete_profile(profile.id).ok();
        }
        self.icons.retain(|((private, _), _), _| !*private);
        self.icons_loaded.retain(|(private, _)| !*private);
        self.history.take();
        self.model.reload_spaces(&core);
    }

    /// The windows of the last run besides the first, which the app itself opens.
    pub fn restore_windows(&mut self, tx: &mut Tx) {
        for row in std::mem::take(&mut self.restore) {
            self.open_window(Start::Saved(row), tx);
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
        self.forget_tab(key);
        self.after_removal(&[key], next);
        self.open_window(Start::Torn(torn, row), tx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::tests::fresh;

    fn open(s: &mut State, start: Start) -> String {
        s.open_window(start, &mut Tx::default());
        s.front.clone()
    }

    fn tab(s: &mut State, host: &str) -> TabKey {
        s.new_tab(&format!("https://{host}/"));
        s.model.active.unwrap()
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
        let yes = s.toast.take().and_then(|t| t.action()).unwrap();
        yes(&mut s, &mut Tx::default());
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
}
