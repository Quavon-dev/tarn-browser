// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the sidebar can do to its tabs: folders, groups, renaming in place, tidying up, splits and
//! the drag that moves them. The core decides and stores; this keeps what is open on screen.

use super::*;
use browser_core::closed::ClosedGroup;
use browser_core::hover::{Hover, Rest};
use browser_core::prefs::TileShape;
use browser_core::sidebar::{self as core_sidebar, DropAt};
use browser_core::sidebar_lines::{Line, Snap};
use browser_core::undo::{Away, Step};

use crate::design::{motion, size};
use crate::drag::{Field, Held, STRIP_GAP, Spot, TabDrag, Target, Zone};

/// What a name field, an icon picker or a menu in the sidebar is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Subject {
    Folder(Id),
    Group(Id),
    Tab(TabKey),
    /// The space on screen.
    Space(Id),
}

/// The sidebar's own state: its two lists as drawn, and what is open on it.
pub struct Bar {
    pub pinned: Vec<Line>,
    pub tabs: Vec<Line>,
    /// The row whose name is being typed, and the field.
    pub rename: Option<(Subject, TextEdit)>,
    /// The folder or group whose icon and colour are being picked, and its emoji field.
    pub style: Option<(Subject, TextEdit)>,
    pub rest: Rest,
    /// The tab whose card shows beside its row.
    pub card: Option<TabKey>,
    /// The hidden sidebar slid in over the page.
    pub peek: Hover,
    /// The bar above the page brought back while Hide Toolbar folds it away.
    pub toolbar: Hover,
    pub over_toolbar: bool,
    /// The tab on top under the pointer, which shows its close button.
    pub over_tab: Option<TabKey>,
    /// The group the tab opened from the command bar goes into.
    pub into_group: Option<Id>,
    /// Where the page, or the split, lies in the window.
    pub page: [f32; 4],
    pub hover_cards: bool,
    pub unread_dots: bool,
    pub dim_sleeping: bool,
    pub tiles: TileShape,
    /// A closed folder or group shows its first sites.
    pub cards: bool,
    pub contents: crate::sidebar::contents::Contents,
    /// Hover cards show the page as it was last on screen.
    pub previews: bool,
    /// Where a right click opened the sidebar's or the toolbar's menu.
    pub menu_at: (f32, f32),
    /// The picture on the open card.
    pub shot: Option<rune::Pixels>,
    /// The folder whose live source is being asked for.
    pub live: Option<Id>,
    /// The width the tabs on top keep after one was closed with the pointer, and which tabs they are.
    pub held: Option<(f32, Vec<TabKey>)>,
    /// Where the spots for a dragged tab lie in the window.
    pub spots: [[f32; 4]; 2],
}

impl Bar {
    pub fn load(disk: &store::Store) -> Bar {
        use browser_core::prefs::{DIM_SLEEPING, HOVER_CARDS, PAGE_PREVIEWS, SIDEBAR_CARDS, UNREAD_DOTS};
        Bar {
            pinned: Vec::new(),
            tabs: Vec::new(),
            rename: None,
            style: None,
            rest: Rest::default(),
            card: None,
            peek: Hover::default(),
            toolbar: Hover::default(),
            over_toolbar: false,
            over_tab: None,
            into_group: None,
            page: [0.0; 4],
            menu_at: (0.0, 0.0),
            hover_cards: HOVER_CARDS.on(disk),
            unread_dots: UNREAD_DOTS.on(disk),
            dim_sleeping: DIM_SLEEPING.on(disk),
            tiles: TileShape::chosen(disk).unwrap_or(TileShape::Wide),
            cards: SIDEBAR_CARDS.on(disk),
            contents: Default::default(),
            previews: PAGE_PREVIEWS.on(disk),
            shot: None,
            live: None,
            held: None,
            spots: [[0.0; 4]; 2],
        }
    }
}

impl State {
    pub(super) fn sync_lines(&mut self) {
        let model = &self.model;
        (self.bar.pinned, self.bar.tabs) = browser_core::sidebar_lines::lines(model, &core_sidebar::sidebar(model, &self.splits));
        if let Some(peek) = &self.tools.peek {
            self.bar.tabs.retain(|line| !line.item.holds(peek.key));
        }
    }

    pub fn set_layout(&mut self, layout: Layout) {
        self.layout = layout;
        self.zones.clear();
        if layout == Layout::Sidebar {
            self.sidebar = true;
        }
    }

    /// `layout`, or the sidebar again where it shows already.
    pub fn toggle_layout(&mut self, layout: Layout) {
        self.set_layout(if self.layout == layout { Layout::Sidebar } else { layout });
    }

    /// Whether the sidebar stands beside the page.
    pub fn docked(&self) -> bool {
        self.layout == Layout::Sidebar && self.sidebar
    }

    /// Whether Hide Toolbar applies: the address sits above the page and the sidebar is docked.
    pub fn toolbar_hides(&self) -> bool {
        use browser_core::prefs::{HIDE_TOOLBAR, SIDEBAR_TOOLBAR};
        self.docked() && HIDE_TOOLBAR.on(&self.core.disk) && !SIDEBAR_TOOLBAR.on(&self.core.disk)
    }

    pub fn toolbar_hidden(&self) -> bool {
        !self.bar.toolbar.open && self.toolbar_hides() && !self.toolbar_held()
    }

    fn toolbar_held(&self) -> bool {
        self.address.is_some() || self.menu.is_some() || self.safety.site_card || self.extension_popup_shows()
    }

    /// The pointer came to the window's top edge or the bar, or left them.
    pub fn over_toolbar(&mut self, inside: bool) {
        self.bar.over_toolbar = inside;
        if inside && !self.bar.toolbar.open && self.toolbar_hides() {
            self.bar.toolbar.opened();
        }
    }

    /// Folds the bar away once nothing has kept it for a moment; true when it moved, and how long until it does.
    fn settle_toolbar(&mut self, now: std::time::Instant) -> (bool, Option<std::time::Duration>) {
        let was = self.bar.toolbar.open;
        if !self.toolbar_hides() {
            self.bar.toolbar.closed();
            return (was, None);
        }
        let held = self.toolbar_held();
        if held && !was {
            self.bar.toolbar.opened();
        }
        if self.bar.toolbar.open {
            self.bar.toolbar.card(held || self.bar.over_toolbar, now);
        }
        let wait = self.bar.toolbar.next(now).map(|(_, wait)| wait);
        if wait.is_some_and(|w| w.is_zero()) {
            self.bar.toolbar.closed();
        }
        (was != self.bar.toolbar.open, wait)
    }

    /// Reads the space again after its tabs, folders or groups changed.
    pub(super) fn relist(&mut self) {
        self.model.reload_space(&self.core);
        self.sync();
    }

    pub fn set_tab_look(&mut self, switch: browser_core::prefs::Switch, on: bool) {
        self.set_tab_looks([(switch, on)]);
    }

    pub fn set_tab_looks(&mut self, switches: impl IntoIterator<Item = (browser_core::prefs::Switch, bool)>) {
        for (switch, on) in switches {
            switch.set(&self.core.disk, on);
        }
        self.each_window(|s| {
            let old = std::mem::replace(&mut s.bar, Bar::load(&s.core.disk));
            (s.bar.rename, s.bar.peek, s.bar.page, s.bar.contents) = (old.rename, old.peek, old.page, old.contents);
            s.sync();
        });
    }

    /// Closes a tab with the pointer: the next one takes its place under it, and the tabs on top
    /// share their row anew only once the pointer leaves it.
    pub fn close_here(&mut self, key: TabKey, tx: &mut rune::Tx) {
        let on_top = self.layout == Layout::TopTabs;
        let place = self.top_keys().iter().position(|k| *k == key);
        let count = self.top_keys().len();
        let row = self.zones.iter().find(|(z, _)| *z == Zone::Tabs).map(|(_, r)| r[2]);
        let width = self.top_width().or(row.filter(|_| count > 0).map(|w| (w + STRIP_GAP) / count as f32 - STRIP_GAP));
        self.close_tab(key);
        let left = self.top_keys();
        self.bar.held = place
            .zip(width)
            .filter(|_| on_top && !left.is_empty() && !left.contains(&key))
            .map(|(closed, width)| (browser_core::sidebar_lines::strip_width(closed, left.len(), width, STRIP_GAP, size::TOP_TAB), left));
        self.slide(if on_top { motion::EXIT } else { motion::POP_IN }, tx);
    }

    /// Closes the shown tab from the keyboard or a menu; the others close up as after the pointer.
    pub fn close_shown(&mut self, tx: &mut rune::Tx) {
        self.close_active();
        self.slide(if self.layout == Layout::TopTabs { motion::EXIT } else { motion::POP_IN }, tx);
    }

    /// The pointer left the tabs on top.
    pub fn leave_top(&mut self, tx: &mut rune::Tx) {
        if self.bar.held.take().is_some() {
            self.slide(motion::PANEL, tx);
        }
    }

    pub fn over_top_tab(&mut self, key: TabKey, inside: bool) {
        if inside {
            self.bar.over_tab = Some(key);
        } else if self.bar.over_tab == Some(key) {
            self.bar.over_tab = None;
        }
    }

    /// The width the tabs on top keep for now; any other change of the tabs ends that.
    pub fn top_width(&self) -> Option<f32> {
        self.bar.held.as_ref().filter(|(_, tabs)| *tabs == self.top_keys()).map(|(width, _)| *width)
    }

    fn top_keys(&self) -> Vec<TabKey> {
        self.top_entries().concat()
    }

    /// The tabs on top in their order; those split with each other stand together, as in the sidebar.
    pub fn top_entries(&self) -> Vec<Vec<TabKey>> {
        let space = self.current();
        let entries = |tabs: &[Tab]| {
            let keys: Vec<TabKey> = tabs.iter().map(|t| t.key).collect();
            keys.iter().filter_map(|key| self.splits.entry(*key, &keys)).collect::<Vec<_>>()
        };
        [entries(&space.pinned), entries(&space.tabs)].concat()
    }

    fn slide(&self, spring: rune::Spring, tx: &mut rune::Tx) {
        if self.still() {
            return tx.instant();
        }
        tx.animated();
        tx.motion(spring);
    }

    // Dragging.

    /// What a dragged folder can aim at: the pinned list without it and what is in it.
    fn folder_field(&self, id: Id) -> Field {
        let tree = self.model.folder_contents(id).1;
        let without = self.bar.pinned.iter().filter(|l| l.folder.is_none_or(|f| !tree.contains(&f))).cloned().collect();
        let rect = self.zones.iter().find(|(z, _)| *z == Zone::Pinned).map(|(_, r)| *r);
        Field { lists: rect.map(|r| (Zone::Pinned, r, without)).into_iter().collect(), ..Default::default() }
    }

    /// Lifts `drag` once it moves; it does not snap into where it already is.
    pub fn begin_drag(&mut self, drag: TabDrag) {
        let snap = match drag.held {
            Held::Tab(key) => DropAt::before(&self.model, key).and_then(|at| Snap::of(&at)),
            Held::Folder(id) => self.model.folders.iter().find(|f| f.id == id).and_then(|f| f.parent_id).map(Snap::Folder),
        };
        let spots = drag.tab().map_or([None; 2], |key| self.spots(key));
        self.drag = Some(TabDrag { snap, spots, ..drag });
    }

    fn spots(&self, key: TabKey) -> [Option<Spot>; 2] {
        if self.layout != Layout::Sidebar {
            return [None; 2];
        }
        let page = self.model.tab(key).is_some_and(|t| !matches!(&*t.url, "" | "about:blank"));
        let space = self.model.last_target(&self.core, key).map(|ix| Spot::Space(self.model.spaces[ix].space.id));
        [page.then_some(Spot::Bookmark), space]
    }

    fn drop_on(&mut self, key: TabKey, spot: Spot) {
        let Spot::Space(id) = spot else { return self.keep_bookmark(key) };
        let Some(ix) = self.model.spaces.iter().position(|s| !s.private && s.space.id == id) else { return };
        let (Some(away), name) = (Away::of(&self.model, key, ix), self.model.spaces[ix].space.name.clone()) else { return };
        self.move_to_space(key, ix);
        if self.model.tab(key).is_some() {
            return self.warn(format!("The tab could not be moved to {name}"));
        }
        self.offer(format!("Moved to {name}"), "Undo", move |s: &mut State, _| s.bring_back(away));
    }

    fn bring_back(&mut self, away: Away) {
        if !away.revert(&mut self.model, &self.core) {
            return self.warn("The tab is no longer there to bring back");
        }
        self.sync();
        if away.shown && self.model.tab(away.key()).is_some() {
            self.select_key(away.key());
        }
    }

    /// The pointer dragging `held` is at `at`; the trackpad taps as that snaps into something.
    pub fn drag_to(&mut self, held: Held, at: [f32; 2]) {
        let field = match held {
            Held::Tab(key) => self.drag_field(key),
            Held::Folder(id) => self.folder_field(id),
        };
        if let Some(d) = self.drag.as_mut().filter(|d| d.held == held) {
            d.move_to(at);
            d.aim(&self.model, &field);
            if d.snaps() {
                self.haptic(browser_core::haptics::Event::Snap);
            }
        }
    }

    /// What the drag of `key` can aim at.
    pub fn drag_field(&self, key: TabKey) -> Field {
        let rect = |zone| self.zones.iter().find(|(z, _)| *z == zone).map(|(_, r)| *r);
        let without = |lines: &[Line]| lines.iter().filter(|l| !l.item.holds(key)).cloned().collect();
        let tiles = self.current().tiles.iter().map(|t| t.key).filter(|k| *k != key).collect();
        let lists = [(Zone::Pinned, &self.bar.pinned), (Zone::Tabs, &self.bar.tabs)];
        let page = self.model.active.filter(|a| self.splits.can_join(*a, key)).map(|_| self.bar.page);
        let window = self.size().filter(|_| self.tear_off_label(key).is_some());
        if self.layout == Layout::TopTabs {
            let sp = self.current();
            let tabs = self.top_keys().into_iter().filter(|k| *k != key).collect();
            let pin = rect(Zone::Pinned).filter(|_| sp.pinned.is_empty()).map(|r| (Zone::Pinned, r, Vec::new()));
            return Field {
                shape: self.bar.tiles,
                tiles: rect(Zone::Tiles).map(|r| (r, tiles)),
                lists: pin.into_iter().collect(),
                strip: rect(Zone::Tabs).map(|r| (r, tabs)),
                spots: Vec::new(),
                page,
                window,
            };
        }
        Field {
            shape: self.bar.tiles,
            tiles: rect(Zone::Tiles).map(|r| (r, tiles)),
            lists: lists.into_iter().filter_map(|(z, l)| Some((z, rect(z)?, without(l)))).collect(),
            strip: None,
            spots: self.drag.iter().flat_map(|d| d.spots.into_iter().zip(self.bar.spots)).filter_map(|(spot, r)| Some((spot?, r))).collect(),
            page,
            window,
        }
    }

    /// Lets go of what is lifted where it aims. A tile another space shows stays as it is.
    pub fn drop_drag(&mut self, drag: TabDrag, tx: &mut rune::Tx) {
        let Some(target) = drag.target.filter(|_| drag.moves()) else { return };
        match (drag.held, target) {
            (Held::Tab(key), Target::Tile(at)) => self.drop_at(key, at),
            (Held::Tab(key), Target::List(_, aim)) => self.drop_at(key, aim.at()),
            (Held::Tab(key), Target::Page(before)) => {
                if self.model.active.is_some_and(|active| self.splits.join_at(active, key, before)) {
                    self.select_key(key);
                }
            }
            (Held::Tab(key), Target::Spot(spot)) => self.drop_on(key, spot),
            (Held::Tab(key), Target::Window) => self.tear_off(key, Some(drag.at), tx),
            (Held::Folder(id), Target::Folder(aim)) => {
                let at = aim.at();
                core_sidebar::move_folder(&mut self.model, &self.core, id, at.parent, at.index);
                self.sync();
            }
            _ => {}
        }
    }

    /// Runs `go`, which moves the tab. A link's address becomes its pinned URL only once its page
    /// is shown (`keep_pinned_page`).
    pub fn moving<R>(&mut self, key: TabKey, go: impl FnOnce(&mut State) -> R) -> R {
        let waits =
            browser_core::tabs::link_opener(&self.core, key).is_some() && self.model.stored_tab(&self.core, key).is_some_and(|t| t.pinned_url.is_none());
        let done = go(self);
        if waits {
            self.core.store(key.private).clear_pinned_url(key.id).ok();
            self.model.reload_space(&self.core);
        }
        done
    }

    pub fn keep_pinned_page(&mut self, key: TabKey, url: &str) {
        if self.model.stored_tab(&self.core, key).is_none_or(|t| t.kind == TabKind::Ephemeral || t.pinned_url.is_some()) {
            return;
        }
        self.core.store(key.private).set_pinned_url(key.id, url).ok();
        if let Some(t) = self.model.tab_mut(key) {
            t.pinned_url = Some(url.to_owned());
        }
    }

    pub fn drop_at(&mut self, key: TabKey, at: DropAt) {
        if self.moving(key, |s| core_sidebar::drop_tab(&mut s.model, &s.core, key, at)).is_some() {
            if at.kind != TabKind::Ephemeral || at.group.is_none() {
                return self.sync();
            }
            if let Some(id) = at.group.filter(|id| self.model.groups.iter().any(|g| g.id == *id && g.collapsed)) {
                self.toggle_group(id);
            }
            self.sync();
        }
    }

    // Names and looks.

    pub fn begin_rename(&mut self, subject: Subject) {
        let name = match subject {
            Subject::Folder(id) => self.model.folders.iter().find(|f| f.id == id).map(|f| f.name.clone()),
            Subject::Group(id) => self.model.groups.iter().find(|g| g.id == id).map(|g| g.name.clone()),
            Subject::Tab(key) => self.tab(key).filter(|t| t.kind != TabKind::Tile).map(|t| t.title.clone()),
            Subject::Space(id) => self.model.current_space().filter(|s| s.space.id == id).map(|s| s.space.name.clone()),
        };
        let Some(name) = name else { return };
        // The field is in the sidebar, so the sidebar shows.
        self.sidebar |= !self.bar.peek.open;
        self.bar.style = None;
        let mut edit = TextEdit::new(name.clone());
        edit.set_selection(0, name.len());
        edit.focused = true;
        self.bar.rename = Some((subject, edit));
    }

    /// Saves the name being typed; an empty one keeps the old, or gives a tab its page's title back.
    pub fn end_rename(&mut self) {
        let Some((subject, edit)) = self.bar.rename.take() else { return };
        let name = browser_core::text::bounded_title(edit.text.trim());
        let store = self.core.store(self.model.private());
        match subject {
            Subject::Tab(key) => return self.rename_tab(key, &name),
            _ if name.is_empty() => {}
            Subject::Folder(id) => drop(store.rename_folder(id, &name)),
            Subject::Group(id) => {
                let collapsed = self.model.groups.iter().any(|g| g.id == id && g.collapsed);
                drop(store.update_group(id, &name, collapsed));
            }
            Subject::Space(id) => {
                store.rename_space(id, &name).ok();
                self.model.reload_spaces(&self.core);
            }
        }
        self.relist();
    }

    pub fn begin_style(&mut self, subject: Subject) {
        let icon = self.icon_of(subject).unwrap_or_default();
        self.bar.style = Some((subject, TextEdit::new(browser_core::icon::emoji(&icon))));
    }

    pub fn icon_of(&self, subject: Subject) -> Option<String> {
        match subject {
            Subject::Folder(id) => self.model.folders.iter().find(|f| f.id == id).map(|f| f.icon.clone()),
            Subject::Group(id) => self.model.groups.iter().find(|g| g.id == id).map(|g| g.icon.clone()),
            Subject::Tab(_) | Subject::Space(_) => None,
        }
    }

    /// Gives a folder or group an icon: a symbol's name, one emoji, or none; false for other text.
    pub fn set_icon_of(&mut self, subject: Subject, icon: &str) -> bool {
        let store = self.core.store(self.model.private());
        let saved = match subject {
            Subject::Folder(id) => browser_core::icon::set_folder(store, id, icon).is_ok(),
            Subject::Group(id) => browser_core::icon::set_group(store, id, icon).is_ok(),
            Subject::Tab(_) | Subject::Space(_) => false,
        };
        self.relist();
        saved
    }

    pub fn set_group_colour(&mut self, id: Id, colour: &str) {
        self.core.store(self.model.private()).set_group_color(id, colour).ok();
        self.relist();
    }

    // Folders.

    /// Makes a folder and asks for its name.
    pub fn new_folder(&mut self, parent: Option<Id>) {
        if self.model.burner_shown() {
            return self.show_toast("A burner tab keeps no folders");
        }
        if let Some(id) = core_sidebar::new_folder(&mut self.model, &self.core, parent) {
            self.sync();
            self.begin_rename(Subject::Folder(id));
        }
    }

    pub fn toggle_folder(&mut self, id: Id) {
        self.model.toggle_folder(id);
        self.sync();
    }

    /// Deletes a folder, the folders in it and their tabs.
    pub fn delete_folder(&mut self, id: Id) {
        let (keys, _) = self.model.folder_contents(id);
        let next = self.after_closing(&keys);
        for key in &keys {
            self.forget_tab(*key);
        }
        core_sidebar::delete_folder(&mut self.model, &self.core, id);
        self.after_removal(&keys, next);
    }

    // Groups.

    pub fn new_group(&mut self, tab: Option<TabKey>) {
        // Without the sidebar a group shows by its tabs alone, so an empty one would not.
        let alone = self.layout != Layout::Sidebar;
        let tab = tab.or(self.model.active.filter(|_| alone)).filter(|k| self.model.tab(*k).is_some_and(|t| t.kind == TabKind::Ephemeral));
        if alone && tab.is_none() {
            return self.show_toast("Open a tab that is not pinned first");
        }
        if let Some(id) = core_sidebar::new_group(&mut self.model, &self.core, tab) {
            self.sync();
            self.begin_rename(Subject::Group(id));
        }
    }

    pub fn group_of(&self, key: TabKey) -> Option<&store::Group> {
        let id = self.model.tab(key)?.group_id?;
        self.model.groups.iter().find(|g| g.id == id)
    }

    pub fn set_group(&mut self, key: TabKey, group: Option<Id>) {
        core_sidebar::set_group(&mut self.model, &self.core, key, group);
        self.sync();
    }

    pub fn toggle_group(&mut self, id: Id) {
        self.model.toggle_group(&self.core, id);
        self.sync();
    }

    pub fn move_group(&mut self, id: Id, by: isize) {
        let Some(at) = self.model.groups.iter().position(|g| g.id == id) else { return };
        let to = (at as isize + by).clamp(0, self.model.groups.len() as isize - 1) as usize;
        self.core.store(self.model.private()).move_group(id, to).ok();
        self.relist();
    }

    pub fn close_group(&mut self, id: Id) {
        let group: Option<ClosedGroup> = core_sidebar::closed_group(&self.model, id);
        self.close_keys(core_sidebar::group_tabs(&self.model, id), group);
        self.ungroup(id);
    }

    pub fn ungroup(&mut self, id: Id) {
        core_sidebar::remove_group(&mut self.model, &self.core, id, true);
        self.sync();
    }

    /// Opens the command bar for a tab that joins the group.
    pub fn new_tab_in_group(&mut self, id: Id) {
        self.open_command();
        self.bar.into_group = Some(id);
    }

    // Tidying up.

    pub fn cleanable(&self) -> bool {
        core_sidebar::cleanable(&self.model)
    }

    /// Sorts the loose tabs into groups by what each page is, on this device, after moving tabs
    /// unused for longer than the archive setting allows into the profile's bookmarks.
    pub fn clean_up(&mut self) {
        let archived = self.archive_unused();
        let Some(done) = core_sidebar::clean_up(&mut self.model, &self.core, archived, |t| t.url.clone()) else { return };
        self.sync();
        match done.undo {
            Some((private, undo)) => {
                self.offer(done.text, "Undo", move |s: &mut State, _| s.take_back(Step::CleanUp(undo.clone()), private));
            }
            None => self.tell(done.tone, done.text),
        }
    }

    /// Takes back the newest close, Clean Up or sidebar move.
    pub fn undo_step(&mut self) {
        if let Some(step) = self.model.pop_undo(&self.core) {
            self.take_back(step, false);
        }
    }

    fn take_back(&mut self, step: Step, private: bool) {
        self.model.undo.forget(&step);
        match step {
            Step::Closed(serial) => self.reopen(Some(serial)),
            Step::CleanUp(undo) => {
                if !core_sidebar::undo_sort(&mut self.model, &self.core, &(private, undo.clone())) {
                    self.warn(undo.failed());
                }
            }
            Step::Moved(from) => {
                self.moving(from.key, |s| from.revert(&mut s.model, &s.core));
            }
        }
        self.sync();
    }

    // Tabs.

    pub fn sleeping(&self, key: TabKey) -> bool {
        !self.pages.contains_key(&key) && self.model.active != Some(key)
    }

    /// Puts the tabs that are not on screen to sleep.
    pub fn sleep(&mut self, keys: Vec<TabKey>) {
        for key in keys {
            if self.model.active == Some(key) || self.splits.contains(key) {
                continue;
            }
            self.ask_to_sleep(key, false);
        }
        self.sync();
    }

    // Splits.

    /// Shows the new tab `key`, a link from `opener`, beside it. A full split takes no more panes; the
    /// link still opens, as a tab of its own.
    pub fn split_link(&mut self, opener: TabKey, key: TabKey) {
        if self.model.active == Some(opener) || self.splits.contains(opener) {
            self.splits.join(opener, key);
        }
        self.select_key(key);
    }

    /// The tabs on screen: the shown tab, and those split with it.
    pub fn on_screen(&self) -> Vec<TabKey> {
        browser_core::split::on_screen(self.model.active.and_then(|a| self.splits.of(a)), self.model.active)
            .into_iter()
            .map(|(k, _)| k)
            .chain(self.shown_peek().map(|p| p.key))
            .collect()
    }

    /// Splits the shown tab with `key`, or with the tab used last before it.
    pub fn split_with(&mut self, key: Option<TabKey>) {
        let Some(active) = self.model.active else { return self.show_toast("Open a tab first to split it") };
        let recent = || self.splits.partner(active, self.model.tabs.iter().map(|t| (self.model.key(t), t.last_active)));
        let Some(other) = key.filter(|k| *k != active).or_else(recent) else { return self.show_toast("Open another tab to show beside this one") };
        if self.splits.join(active, other) {
            self.select_key(active);
        }
    }

    /// ⌃⌘N: opens a split, or closes the one shown.
    pub fn toggle_split(&mut self) {
        match self.model.active.filter(|a| self.splits.contains(*a)) {
            Some(active) => self.close_split(active),
            None => self.split_with(None),
        }
    }

    pub fn close_split(&mut self, key: TabKey) {
        self.splits.close(key);
        self.sync();
    }

    /// Takes a tab out of its split; it stays open.
    pub fn leave_split(&mut self, key: TabKey) {
        let heir = self.splits.leave(key);
        match heir.filter(|_| self.model.active == Some(key)) {
            Some(next) => self.select_key(next),
            None => self.sync(),
        }
    }

    pub fn rotate_split(&mut self, key: TabKey) {
        self.splits.rotate(key);
    }

    pub fn swap_panes(&mut self) {
        if let Some(active) = self.model.active
            && let Some(next) = self.splits.of(active).and_then(|s| s.next(active, true))
        {
            self.splits.swap(active, next);
            self.sync();
        }
    }

    /// The pane pressed or given the keyboard becomes the shown tab.
    pub fn focus_pane(&mut self, key: TabKey) {
        if self.model.active != Some(key) {
            self.select_key(key);
        }
    }

    pub fn step_pane(&mut self, forward: bool) {
        if let Some(next) = self.model.active.and_then(|a| self.splits.of(a)?.next(a, forward)) {
            self.select_key(next);
        }
    }

    // The hover card and the sidebar slid in.

    /// The pointer moved over a tab's row; true when it was not on it before.
    pub fn rest_on(&mut self, key: TabKey) -> bool {
        let now = std::time::Instant::now();
        let new = self.bar.rest.due(now).is_none_or(|(k, _)| k != key);
        if self.bar.rest.enter(key, now) {
            (self.bar.card, self.bar.shot) = (None, None);
        }
        new
    }

    /// The pointer left a tab's row, or the row the pointer.
    pub fn rest_off(&mut self, key: TabKey) {
        if self.bar.rest.leave(key) {
            (self.bar.card, self.bar.shot) = (None, None);
        }
    }

    /// Shows the card of the tab rested on once it is due, and slides the hidden sidebar in or out;
    /// true when something changed, and how long until the next change.
    pub fn poll_sidebar(&mut self) -> (bool, Option<std::time::Duration>) {
        let now = std::time::Instant::now();
        let busy = self.menu.is_some() || self.bar.rename.is_some() || self.bar.style.is_some() || self.drag.is_some();
        let due = self.bar.rest.due(now).filter(|_| self.bar.hover_cards && !busy);
        let card = due.filter(|(k, wait)| wait.is_zero() && self.tab(*k).is_some()).map(|(k, _)| k);
        let mut changed = std::mem::replace(&mut self.bar.card, card) != card;
        if changed {
            self.ask_shot();
        }
        if self.sidebar && self.bar.peek.open {
            self.bar.peek.closed();
            changed = true;
        }
        let slide = self.bar.peek.next(now).filter(|(open, _)| !self.sidebar && self.layout == Layout::Sidebar && (*open || !busy));
        match slide {
            Some((true, wait)) if wait.is_zero() => {
                self.bar.peek.opened();
                // The pointer may have gone meanwhile; one still there enters the sheet as it appears.
                self.bar.peek.card(false, now);
            }
            Some((false, wait)) if wait.is_zero() => self.bar.peek.closed(),
            _ => {}
        }
        changed |= slide.is_some_and(|(_, wait)| wait.is_zero());
        let (folded, fold) = self.settle_toolbar(now);
        changed |= folded;
        let (told, events) = self.poll_contents();
        changed |= told;
        let waits = [due.map(|(_, w)| w), slide.map(|(_, w)| w), fold, events];
        (changed, waits.into_iter().flatten().filter(|w| !w.is_zero()).min())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use browser_core::sidebar_lines::Item;

    /// A state with a tab open for each host, in that order; the last is shown.
    fn with_tabs(hosts: &[&str]) -> (State, Vec<TabKey>) {
        let mut s = crate::state::tests::fresh();
        let keys = hosts
            .iter()
            .map(|h| {
                s.new_tab(&format!("https://{h}/"));
                s.model.active.unwrap()
            })
            .collect();
        (s, keys)
    }

    fn items(lines: &[Line]) -> Vec<Item> {
        lines.iter().map(|l| l.item.clone()).collect()
    }

    fn typed(s: &mut State, name: &str) {
        s.bar.rename.as_mut().unwrap().1 = TextEdit::new(name);
        s.end_rename();
    }

    #[test]
    fn a_new_folder_is_named_in_place_folds_and_goes_with_its_tabs() {
        let (mut s, keys) = with_tabs(&["a.test", "b.test"]);
        s.new_folder(None);
        typed(&mut s, "  Reading ");
        let folder = s.model.folders[0].id;
        assert_eq!(s.model.folders[0].name, "Reading");
        s.drop_at(keys[0], DropAt::zone(TabKind::Pinned, Some(folder), None));
        assert_eq!(items(&s.bar.pinned), [Item::Folder(folder), Item::Tab(keys[0])]);
        s.toggle_folder(folder);
        assert_eq!(items(&s.bar.pinned), [Item::Folder(folder)]);
        s.delete_folder(folder);
        assert!(s.bar.pinned.is_empty() && s.tab(keys[0]).is_none() && s.tab(keys[1]).is_some());
    }

    #[test]
    fn leaving_a_name_empty_keeps_the_old_one() {
        let (mut s, _) = with_tabs(&["a.test"]);
        s.new_group(s.model.active);
        let name = s.model.groups[0].name.clone();
        typed(&mut s, " ");
        assert_eq!(s.model.groups[0].name, name);
    }

    #[test]
    fn favorites_are_short_and_wide_until_another_shape_is_picked() {
        let s = crate::state::tests::fresh();
        assert!(s.bar.tiles == TileShape::Wide);
        for shape in TileShape::ALL {
            for (switch, on) in shape.switches() {
                switch.set(&s.core.disk, on);
            }
            assert!(Bar::load(&s.core.disk).tiles == shape);
        }
    }

    #[test]
    fn a_closed_group_comes_back_whole() {
        let (mut s, keys) = with_tabs(&["a.test", "b.test", "c.test"]);
        s.new_group(Some(keys[0]));
        typed(&mut s, "Work");
        let id = s.model.groups[0].id;
        s.set_group(keys[1], Some(id));
        s.set_group_colour(id, "teal");
        assert!(s.set_icon_of(Subject::Group(id), "music") && !s.set_icon_of(Subject::Group(id), "no icon"));
        s.close_group(id);
        assert_eq!((s.model.groups.len(), s.current().tabs.len()), (0, 1));
        s.undo_step();
        let g = &s.model.groups[0];
        assert_eq!((&*g.name, &*g.color, &*g.icon, s.current().tabs.len()), ("Work", "teal", "music", 3));
        s.ungroup(g.id);
        assert_eq!((s.model.groups.len(), s.current().tabs.len()), (0, 3));
    }

    #[test]
    fn a_group_keeps_its_colour_when_it_is_renamed() {
        let (mut s, keys) = with_tabs(&["a.test"]);
        s.new_group(Some(keys[0]));
        typed(&mut s, "Trip");
        let id = s.model.groups[0].id;
        let hue = |s: &State| group_hue(&s.model.groups[0]);
        for picked in ["", "teal"] {
            s.set_group_colour(id, picked);
            let before = hue(&s);
            for name in ["Alps", "Trip"] {
                s.begin_rename(Subject::Group(id));
                typed(&mut s, name);
                assert_eq!((s.model.groups[0].name.as_str(), hue(&s)), (name, before));
            }
        }
        assert_eq!(hue(&s), colour_hue("teal", ""));
        let mut other = s.model.groups[0].clone();
        other.color.clear();
        let hues: std::collections::HashSet<u32> = (1..=8).map(|id| group_hue(&store::Group { id, ..other.clone() }) as u32).collect();
        assert_eq!(hues.len(), 8, "groups next to each other differ");
    }

    #[test]
    fn without_the_sidebar_a_new_group_takes_the_shown_tab() {
        let mut s = crate::state::tests::fresh();
        s.layout = Layout::TopTabs;
        s.new_tab("https://a.test/");
        s.new_group(None);
        assert!(s.group_of(s.model.active.unwrap()).is_some() && s.bar.rename.is_some());
        s.end_rename();
        s.toggle_pin(s.model.active.unwrap());
        s.new_group(None);
        assert_eq!(s.model.groups.len(), 1);
    }

    #[test]
    fn only_the_tab_opened_from_a_group_joins_it() {
        let (mut s, _) = with_tabs(&["a.test"]);
        s.new_group(None);
        let id = s.model.groups[0].id;
        s.new_tab_in_group(id);
        s.run(Pick::Go("b.test".into()));
        assert_eq!(s.model.active_tab().unwrap().group_id, Some(id));
        s.new_tab_in_group(id);
        s.close_overlays();
        s.run(Pick::Go("c.test".into()));
        assert_eq!(s.model.active_tab().unwrap().group_id, None, "the command bar was left without a pick");
    }

    #[test]
    fn tidying_sorts_into_groups_and_undoes_also_in_a_private_space() {
        for private in [false, true] {
            let mut s = crate::state::tests::fresh();
            if private {
                s.private_space();
            }
            for url in ["https://github.com/a", "https://www.youtube.com/", "https://gitlab.com/b", "https://vimeo.com/"] {
                s.new_tab(url);
            }
            let before = items(&s.bar.tabs);
            assert!(s.cleanable());
            s.clean_up();
            assert!(!s.model.groups.is_empty());
            let undo = s.toast.take().and_then(|t| t.action()).expect("the toast offers Undo");
            undo(&mut s, &mut rune::Tx::default());
            assert_eq!(items(&s.bar.tabs), before);
        }
    }

    #[test]
    fn a_link_opened_in_split_view_stands_beside_its_page() {
        let mut s = crate::state::tests::fresh();
        s.new_tab("https://a.test/");
        let opener = s.model.active.unwrap();
        let link = |split| engine::Event::OpenTab { url: "https://b.test/".parse().unwrap(), from: "https://a.test/".parse().ok(), background: false, split };
        crate::web::kit_event(&mut s, opener, link(true));
        let beside = s.model.active.unwrap();
        assert!(beside != opener && s.splits.of(opener).is_some_and(|split| split.shares().iter().any(|(k, _)| *k == beside)));
        s.close_split(opener);
        s.select_key(opener);
        crate::web::kit_event(&mut s, opener, link(false));
        assert!(!s.splits.contains(opener));
    }

    #[test]
    fn a_split_lists_as_one_row_and_ends_when_its_tab_closes() {
        let (mut s, keys) = with_tabs(&["a.test", "b.test", "c.test"]);
        s.toggle_split();
        assert_eq!(s.on_screen(), [keys[2], keys[1]], "the tab used last joins the shown one");
        assert_eq!(items(&s.bar.tabs).len(), 2);
        s.step_pane(true);
        assert_eq!(s.model.active, Some(keys[1]));
        s.close_active();
        assert_eq!((s.model.active, s.on_screen()), (Some(keys[2]), vec![keys[2]]));
        s.toggle_split();
        s.toggle_split();
        assert_eq!(s.on_screen(), [keys[2]]);
    }

    #[test]
    fn a_tab_let_go_over_the_page_joins_it() {
        let (mut s, keys) = with_tabs(&["a.test", "b.test"]);
        s.bar.page = [240.0, 0.0, 600.0, 700.0];
        let mut d = TabDrag::new(keys[0], Zone::Tabs, 0, 0, [20.0, 200.0], 190.0);
        d.move_to([300.0, 300.0]);
        d.aim(&s.model, &s.drag_field(keys[0]));
        s.drop_drag(d, &mut rune::Tx::default());
        assert_eq!(s.on_screen(), [keys[0], keys[1]]);
        assert!(s.drag_field(keys[0]).page.is_none(), "a pane cannot join its own split again");
    }

    #[test]
    fn the_switcher_goes_back_and_forth_on_a_quick_press() {
        let (mut s, keys) = with_tabs(&["a.test", "b.test", "c.test"]);
        for (i, key) in keys.iter().enumerate() {
            s.model.touch(&s.core.clone(), *key, i as i64 + 1);
        }
        s.press_switcher(true);
        assert_eq!(s.poll_switcher(false), (true, None));
        assert_eq!(s.model.active, Some(keys[1]));
        s.press_switcher(true);
        s.press_switcher(true);
        assert!(!s.poll_switcher(true).0, "nothing shows before the delay");
        s.poll_switcher(false);
        assert_eq!(s.model.active, Some(keys[0]));
    }

    #[test]
    fn find_in_tabs_lists_names_then_text_above_them() {
        let (mut s, keys) = with_tabs(&["rust.test", "news.test"]);
        s.open_find_in_tabs();
        s.command.as_mut().unwrap().text = "rust".into();
        s.search_tabs();
        assert_eq!(s.results("rust"), [Pick::Tab(keys[0])]);
        s.found_in_tab(keys[1], "stale", vec!["old".into()]);
        s.found_in_tab(keys[1], "rust", vec!["about rust".into()]);
        assert_eq!(s.results("rust"), [Pick::Text(keys[1], "rust".into(), "about rust".into()), Pick::Tab(keys[0])]);
        s.close_overlays();
        s.poll_find_tabs();
        assert!(s.find_tabs.is_none());
    }

    #[test]
    fn a_tab_that_retitles_itself_unseen_is_marked_until_shown() {
        let (mut s, keys) = with_tabs(&["a.test", "b.test"]);
        s.model.note_title(keys[0], "Inbox", "Inbox (1)", false);
        s.sync();
        assert!(s.tab(keys[0]).unwrap().unread && s.tab(keys[0]).unwrap().sleeping);
        s.select_key(keys[0]);
        assert!(!s.tab(keys[0]).unwrap().unread);
    }

    #[test]
    fn a_burner_goes_with_its_last_tab_or_when_left() {
        let (mut s, keys) = with_tabs(&["a.test"]);
        s.open_burner();
        assert!(s.model.burner_shown() && s.shield() == ShieldLevel::Strict);
        s.new_tab("https://b.test/");
        let burnt = s.model.active.unwrap();
        s.new_tab("https://c.test/");
        assert_eq!((s.model.active, s.model.tabs.len()), (Some(burnt), 1), "a burner keeps its one tab");
        assert_eq!(s.model.tabs[0].url, "https://c.test/");
        s.new_folder(None);
        assert!(s.model.folders.is_empty());
        s.close_active();
        assert!(s.model.burner.is_none() && s.core.store(true).tab(burnt.id).is_err());
        assert_eq!((s.model.active, s.spaces.len()), (Some(keys[0]), 1));
        s.open_burner();
        s.new_tab("https://c.test/");
        s.switch_space(0);
        assert_eq!((s.model.burner, s.spaces.len(), s.model.active), (None, 1, Some(keys[0])));
        s.undo_step();
        assert_eq!(s.spaces.len(), 1, "nothing of it can be reopened");
    }

    #[test]
    fn a_stored_old_default_does_not_take_the_switchers_keys() {
        let dir = tempfile::tempdir().unwrap();
        let s = State::open(dir.path());
        for (id, keys) in [("next-space", "ctrl+tab"), ("bookmark", "mod+d"), ("copy-link", "")] {
            s.core.disk.set_setting(&format!("desktop.keys.tarn.{id}"), keys).unwrap();
        }
        drop(s);
        let mut s = State::open(dir.path());
        assert_eq!((s.bindings.get(Command::RecentTab), s.bindings.get(Command::NextSpace)), (Some("ctrl+tab"), Some("mod+alt+down")));
        assert_eq!((s.bindings.get(Command::PinTab), s.bindings.get(Command::CopyLink)), (Some("mod+d"), Some("mod+shift+c")));
        s.bindings.set(Command::BookmarkPage, "mod+d");
        s.bindings.unbind(Command::CopyLink);
        s.save_changes();
        drop(s);
        let s = State::open(dir.path());
        let kept = [Command::BookmarkPage, Command::PinTab, Command::CopyLink].map(|c| s.bindings.get(c));
        assert_eq!(kept, [Some("mod+d"), None, None], "what the user chose since stays");
    }
}
