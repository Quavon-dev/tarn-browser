// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Dragging in the sidebar and among the tabs on top. A tab moves within its list, into another one
//! (the Favorites tiles, Pinned, the tabs), into or out of a folder or group, onto the page to open the two side by side,
//! or out of the window into one of its own; a folder moves among the pinned ones with all it
//! holds. The rows it passes step aside on springs; the dragged row follows the pointer exactly.
//! Where it may land is the core's call (`browser_core::sidebar_lines`).

use browser_core::prefs::TileShape;
use browser_core::sidebar::DropAt;
use browser_core::sidebar_lines::{Aim, FolderAim, Landing, Line, Snap, aim, aim_folder, aim_strip};
use browser_core::tabs::{Model, TabKey};
use store::{Id, TabKind};

use crate::design::{size, space};

/// From one tab row to the next.
pub fn pitch() -> f32 {
    size::row() + size::row_gap()
}
/// How far a tab in a folder or group is set in from it.
pub const INDENT: f32 = 14.0;
/// Between Favorites tiles, across and down.
pub const TILE_GAP: f32 = 6.0;
/// Between the tabs on top, and between the Favorites before them.
pub const STRIP_GAP: f32 = space::S4;
pub const STRIP_TILE_GAP: f32 = space::S1;
/// Points the pointer travels before a press on a tab becomes a drag.
const SLOP: f32 = 4.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zone {
    Tiles,
    Pinned,
    Tabs,
}

impl Zone {
    pub fn kind(self) -> TabKind {
        match self {
            Zone::Tiles => TabKind::Tile,
            Zone::Pinned => TabKind::Pinned,
            Zone::Tabs => TabKind::Ephemeral,
        }
    }
}

/// What letting go now does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    Tile(DropAt),
    List(Zone, Aim),
    /// Joins the page shown in a split, on its left or not.
    Page(bool),
    /// A folder's new place among the pinned ones.
    Folder(FolderAim),
    Spot(Spot),
    /// Let go outside the window: a window of its own.
    Window,
}

/// A place at the foot of the sidebar to let a tab go on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    Bookmark,
    /// The space on disk used last before the shown one.
    Space(Id),
}

/// What is being dragged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Held {
    Tab(TabKey),
    Folder(Id),
}

/// What a drag can aim at, without what is dragged.
#[derive(Default)]
pub struct Field {
    pub shape: TileShape,
    pub tiles: Option<([f32; 4], Vec<TabKey>)>,
    pub lists: Vec<(Zone, [f32; 4], Vec<Line>)>,
    /// The tabs on top, pinned ones first; `lists` then holds only the zone to pin the first one.
    pub strip: Option<([f32; 4], Vec<TabKey>)>,
    pub spots: Vec<(Spot, [f32; 4])>,
    /// The page's rect, while the tab may join it in a split.
    pub page: Option<[f32; 4]>,
    /// The window's size, while the tab may leave it.
    pub window: Option<[f32; 2]>,
}

impl Field {
    fn spot(&self, at: [f32; 2]) -> Option<Spot> {
        self.spots.iter().find(|(_, r)| inside(*r, at)).map(|(spot, _)| *spot)
    }
}

/// How many of `count` Favorites tiles sit in one row of a sidebar list `width` wide, and how tall they are.
pub fn tile_grid(width: f32, count: usize, shape: TileShape) -> (usize, f32) {
    let grid = |count, min| browser_core::tabs::tile_row_sized(width, TILE_GAP, count, min);
    match shape {
        TileShape::Wide => (grid(count, size::TILE + 6.0).0, size::TILE),
        _ => (grid(count, shape.min_width()).0, shape.height(grid(usize::MAX, shape.min_width()).1)),
    }
}

/// A press on a tab or folder, and once it moves past the slop, the drag it became.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TabDrag {
    pub held: Held,
    pub from: Zone,
    /// Its line in its own list when the press began, and how deep it sat.
    pub index: usize,
    pub depth: usize,
    /// How many lines go with it: one, or a folder's header and all it lists.
    pub span: usize,
    /// Where the press began and where the pointer is, in window points.
    pub press: [f32; 2],
    pub at: [f32; 2],
    /// The row's top in the window when the press began, and where layout puts it now (drop
    /// zones appearing above it move it, and the pointer must not lose it).
    pub top0: f32,
    pub top: f32,
    /// Where layout puts its left edge now.
    pub x: f32,
    /// The row's left edge in the window and its size, when the press began.
    pub left: f32,
    pub size: [f32; 2],
    pub lifted: bool,
    /// Among the tabs on top: from one of them to the next.
    pub across: Option<f32>,
    pub target: Option<Target>,
    /// What it is in: at first where it came from, then what it last snapped into.
    pub snap: Option<Snap>,
    /// The spots it can be let go on.
    pub spots: [Option<Spot>; 2],
    /// Whether it has left the spot that appeared under it, which counts only from then on.
    pub strayed: bool,
    /// The spots' top, over which the copy stops so that their words stay in sight.
    pub over: Option<f32>,
}

fn inside(r: [f32; 4], [x, y]: [f32; 2]) -> bool {
    x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3]
}

impl TabDrag {
    pub fn new(key: TabKey, from: Zone, index: usize, depth: usize, press: [f32; 2], top: f32) -> TabDrag {
        TabDrag {
            held: Held::Tab(key),
            from,
            index,
            depth,
            span: 1,
            press,
            at: press,
            top0: top,
            top,
            x: press[0],
            left: press[0],
            size: [0.0, size::row()],
            lifted: false,
            across: None,
            target: None,
            snap: None,
            spots: [None; 2],
            strayed: false,
            over: None,
        }
    }

    /// The drag of a pinned folder that lists `span` lines, its header among them.
    pub fn folder(id: Id, index: usize, depth: usize, span: usize, press: [f32; 2], top: f32) -> TabDrag {
        let tab = TabKey { private: false, id: 0 };
        TabDrag { held: Held::Folder(id), span, ..TabDrag::new(tab, Zone::Pinned, index, depth, press, top) }
    }

    pub fn tab(&self) -> Option<TabKey> {
        if let Held::Tab(key) = self.held { Some(key) } else { None }
    }

    pub fn holds(&self, key: TabKey) -> bool {
        self.held == Held::Tab(key)
    }

    /// Whether line `index` of `zone` is inside the lifted folder, and so out of sight.
    pub fn carries(&self, zone: Zone, index: usize) -> bool {
        self.lifted && zone == self.from && (self.index + 1..self.index + self.span).contains(&index)
    }

    pub fn with_box(self, left: f32, size: [f32; 2]) -> TabDrag {
        TabDrag { left, x: left, size, ..self }
    }

    /// Where the dragged row is drawn, its top-left corner in window points: under the pointer
    /// as it was pressed.
    pub fn drawn_at(&self) -> [f32; 2] {
        [self.left + self.at[0] - self.press[0], self.top0 + self.at[1] - self.press[1]]
    }

    /// Whether a tab from the wide ones on top is over the Favorites, whose size it then takes.
    pub fn as_tile(&self) -> bool {
        self.across.is_some() && self.from != Zone::Tiles && matches!(self.target, Some(Target::Tile(_)))
    }

    /// Where the lifted copy is drawn and its size: a tile right under the pointer over Favorites.
    pub fn drawn(&self) -> ([f32; 2], [f32; 2]) {
        let mut at = self.drawn_at();
        if let Some(top) = self.over {
            at[1] = at[1].min(top - self.size[1] - space::S3);
        }
        if self.as_tile() { ([self.at[0] - size::TAB / 2.0, at[1]], [size::TAB; 2]) } else { (at, self.size) }
    }

    /// The pointer moved to `at`; past the slop the row lifts.
    pub fn move_to(&mut self, at: [f32; 2]) {
        self.at = at;
        if !self.lifted && ((at[0] - self.press[0]).abs() > SLOP || (at[1] - self.press[1]).abs() > SLOP) {
            self.lifted = true;
        }
    }

    /// How far the dragged row is drawn from where layout puts it, so it stays under the pointer.
    pub fn lift_offset(&self) -> (f32, f32) {
        (self.at[0] - self.press[0] - (self.x - self.left), self.at[1] - self.press[1] - (self.top - self.top0))
    }

    /// The dragged row's centre, in window points.
    fn centre_y(&self) -> f32 {
        self.top0 + size::row() / 2.0 + (self.at[1] - self.press[1])
    }

    /// Aims at what is under the pointer: the page, the tiles, or the list there at the line its
    /// centre is over.
    pub fn aim(&mut self, model: &Model, field: &Field) {
        self.across = field.strip.as_ref().map(|(r, tabs)| (r[2] + STRIP_GAP) / (tabs.len() + 1) as f32);
        self.strayed |= field.spot(self.press) != field.spot(self.at);
        let near = field.spots.iter().filter(|(_, r)| r[3] > 0.0 && self.at[0] <= r[0] + r[2] + size::TAB).map(|(_, r)| r[1]).reduce(f32::min);
        self.over = near.filter(|top| self.strayed || self.press[1] < *top);
        self.target = self.lifted.then(|| self.aimed(model, field)).flatten();
    }

    /// Whether the last move snapped it into something else, for the trackpad to tap.
    pub fn snaps(&mut self) -> bool {
        if !self.lifted {
            return false;
        }
        let now = match self.target {
            Some(Target::Tile(at)) => Snap::of(&at),
            Some(Target::List(_, aim)) => Snap::of(&aim.at()),
            Some(Target::Folder(aim)) => aim.at().parent.map(Snap::Folder),
            Some(Target::Page(_)) => Some(Snap::Split),
            Some(Target::Spot(_) | Target::Window) | None => None,
        };
        Snap::taps(std::mem::replace(&mut self.snap, now), now)
    }

    fn aimed(&self, model: &Model, field: &Field) -> Option<Target> {
        if let Held::Folder(id) = self.held {
            let (_, r, lines) = field.lists.iter().find(|(z, ..)| *z == Zone::Pinned)?;
            let depth = self.depth as f32 + (self.at[0] - self.press[0]) / INDENT;
            return aim_folder(model, lines, id, (self.centre_y() - r[1]) / pitch(), depth).map(Target::Folder);
        }
        if field.window.is_some_and(|[w, h]| !inside([0.0, 0.0, w, h], self.at)) {
            return Some(Target::Window);
        }
        if let Some(spot) = field.spot(self.at).filter(|_| self.strayed) {
            return Some(Target::Spot(spot));
        }
        if let Some(r) = field.page.filter(|r| inside(*r, self.at)) {
            return Some(Target::Page(browser_core::split::drops_before((self.at[0] - r[0]) / r[2].max(1.0))));
        }
        if let Some((r, tabs)) = &field.strip {
            return self.aimed_on_top(model, field, *r, tabs);
        }
        let [x, y] = self.at;
        let below_tiles = field.lists.iter().map(|(_, r, _)| r[1]).fold(f32::INFINITY, f32::min);
        if let Some((r, tiles)) = field.tiles.as_ref().filter(|(r, _)| y < (r[1] + r[3]).min(below_tiles)) {
            let (columns, high) = tile_grid(r[2], tiles.len() + 1, field.shape);
            let column = ((x - r[0]) / (r[2] / columns as f32).max(1.0)).clamp(0.0, columns as f32 - 1.0) as usize;
            let row = ((y - r[1]) / (high + TILE_GAP)).max(0.0) as usize;
            let zone = DropAt::zone(TabKind::Tile, None, None);
            return Some(Target::Tile(DropAt { before: tiles.get(row * columns + column).copied(), ..zone }));
        }
        // Between two lists it is still over the upper one; below them all, over the tabs.
        let (zone, r, lines) = field.lists.iter().rev().find(|(_, r, _)| y >= r[1]).or(field.lists.first())?;
        let depth = self.depth as f32 + (x - self.press[0]) / INDENT;
        aim(model, lines, zone.kind(), (self.centre_y() - r[1]) / pitch(), depth).map(|a| Target::List(*zone, a))
    }

    fn aimed_on_top(&self, model: &Model, field: &Field, r: [f32; 4], tabs: &[TabKey]) -> Option<Target> {
        let x = self.at[0];
        // A zone that appears before the first tab pushes it aside and lands under the pointer: it
        // counts once the tab moves towards it or on to another one.
        let over = |r: &[f32; 4]| {
            let end = r[0] + r[2] + STRIP_GAP;
            x < end && (self.from == Zone::Tiles || x < self.press[0] || !(r[0]..end).contains(&self.press[0]))
        };
        if let Some((r, tiles)) = field.tiles.as_ref().filter(|(r, _)| over(r)) {
            let column = ((x - r[0]) / (size::TAB + STRIP_TILE_GAP)).max(0.0) as usize;
            let zone = DropAt::zone(TabKind::Tile, None, None);
            return Some(Target::Tile(DropAt { before: tiles.get(column).copied(), ..zone }));
        }
        if field.lists.first().is_some_and(|(_, r, _)| x >= r[0] && over(r)) {
            let at = DropAt::zone(TabKind::Pinned, None, None);
            return Some(Target::List(Zone::Pinned, Aim::Between(Landing { slot: 0, depth: 0, at })));
        }
        let centre = self.drawn_at()[0] + self.size[0] / 2.0;
        aim_strip(model, tabs, self.tab()?, (centre - r[0]) / self.across?.max(1.0)).map(|aim| Target::List(Zone::Tabs, aim))
    }

    /// Where a Favorite lifted off the tabs on top would become one of them.
    pub fn strip_gap(&self) -> Option<usize> {
        match self.target {
            Some(Target::List(Zone::Tabs, Aim::Between(l))) if self.lifted && self.across.is_some() && self.from == Zone::Tiles => Some(l.slot),
            _ => None,
        }
    }

    /// How far line `index` of list `zone` steps aside, in points: lines after the dragged one's
    /// old place close its gap, lines from its landing place on open one.
    pub fn shift(&self, zone: Zone, index: usize) -> f32 {
        if !self.lifted {
            return 0.0;
        }
        let slot = self.slot(zone, index);
        let opened = match self.target {
            Some(Target::List(z, Aim::Between(l))) => z == zone && slot >= l.slot && self.strip_gap().is_none(),
            Some(Target::Folder(FolderAim::Between { slot: gap, .. })) => zone == Zone::Pinned && slot >= gap,
            _ => false,
        };
        (slot as f32 + f32::from(opened) - index as f32) * self.across.unwrap_or_else(pitch)
    }

    /// How far what lies below the pinned list steps aside as that list grows or shrinks; not
    /// where it is empty, whose drop zone takes the line.
    pub fn makes_way(&self, pinned_empty: bool) -> f32 {
        if !self.lifted || self.across.is_some() || pinned_empty {
            return 0.0;
        }
        let opened = matches!(self.target, Some(Target::List(Zone::Pinned, Aim::Between(_)) | Target::Folder(FolderAim::Between { .. })));
        let gone = if self.from == Zone::Pinned { self.span } else { 0 };
        (f32::from(opened) - gone as f32) * pitch()
    }

    /// Line `index` of `zone` counted without the dragged ones.
    fn slot(&self, zone: Zone, index: usize) -> usize {
        if zone == self.from && index > self.index { index.saturating_sub(self.span).max(self.index) } else { index }
    }

    /// Whether letting go now puts the tab into the folder or group whose header is this line.
    pub fn enters(&self, zone: Zone, index: usize) -> bool {
        let line = match self.target {
            Some(Target::List(z, Aim::Into(line, _))) if z == zone => line,
            Some(Target::Folder(FolderAim::Into { line, .. })) if zone == Zone::Pinned => line,
            _ => return false,
        };
        let own = zone == self.from && (self.index..self.index + self.span).contains(&index);
        self.lifted && !own && line == self.slot(zone, index)
    }

    pub fn aims_at(&self, zone: Zone) -> bool {
        match self.target {
            Some(Target::Tile(_)) => zone == Zone::Tiles,
            Some(Target::List(z, _)) => z == zone,
            Some(Target::Folder(_)) => zone == Zone::Pinned,
            _ => false,
        }
    }

    /// Whether a drop now would change anything.
    pub fn moves(&self) -> bool {
        match self.target.filter(|_| self.lifted) {
            Some(Target::List(z, Aim::Between(l))) => (z, l.slot, l.depth) != (self.from, self.index, self.depth),
            Some(Target::Folder(FolderAim::Between { slot, depth, .. })) => (slot, depth) != (self.index, self.depth),
            target => target.is_some(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use browser_core::sidebar_lines::{Item, Landing};

    fn key(id: i64) -> TabKey {
        TabKey { private: false, id }
    }

    fn tab(id: i64) -> Line {
        Line { item: Item::Tab(key(id)), depth: 0, folder: None, group: None, open: false }
    }

    /// Two pinned tabs, and two tabs below them besides the dragged one.
    fn field() -> Field {
        Field {
            shape: TileShape::Wide,
            tiles: None,
            strip: None,
            lists: vec![
                (Zone::Pinned, [0.0, 100.0, 200.0, 2.0 * pitch()], vec![tab(11), tab(12)]),
                (Zone::Tabs, [0.0, 200.0, 200.0, 3.0 * pitch()], vec![tab(2), tab(3)]),
            ],
            spots: vec![(Spot::Bookmark, [0.0, 700.0, 100.0, 60.0]), (Spot::Space(7), [106.0, 700.0, 100.0, 60.0])],
            page: Some([240.0, 40.0, 600.0, 700.0]),
            window: Some([1000.0, 800.0]),
        }
    }

    fn press() -> TabDrag {
        TabDrag::new(key(1), Zone::Tabs, 0, 0, [10.0, 210.0], 200.0)
    }

    fn dragged(at: [f32; 2]) -> TabDrag {
        let mut d = press();
        d.move_to(at);
        d.aim(&Model::new(4), &field());
        d
    }

    fn landing(d: &TabDrag) -> (Zone, usize) {
        match d.target {
            Some(Target::List(z, Aim::Between(Landing { slot, .. }))) => (z, slot),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_short_move_is_still_a_click() {
        let d = dragged([12.0, 212.0]);
        assert!(!d.lifted && !d.moves());
    }

    #[test]
    fn dragging_down_its_list_moves_it_and_the_rows_it_passes_step_up() {
        let d = dragged([10.0, 210.0 + pitch() * 1.2]);
        assert_eq!(landing(&d), (Zone::Tabs, 1));
        assert_eq!((d.shift(Zone::Tabs, 1), d.shift(Zone::Tabs, 2)), (-pitch(), 0.0));
        assert!(d.moves());
        assert!(!dragged([10.0, 215.0]).moves(), "back over its own place nothing changes");
    }

    #[test]
    fn dragging_into_pinned_opens_a_gap_there_and_closes_its_own() {
        let d = dragged([10.0, 110.0 + pitch()]);
        assert_eq!(landing(&d), (Zone::Pinned, 1));
        assert_eq!((d.shift(Zone::Pinned, 0), d.shift(Zone::Pinned, 1), d.shift(Zone::Tabs, 1)), (0.0, pitch(), -pitch()));
    }

    #[test]
    fn what_lies_below_the_pinned_list_makes_way_for_its_gap() {
        let into = dragged([10.0, 110.0 + pitch()]);
        assert_eq!((into.makes_way(false), into.makes_way(true)), (pitch(), 0.0));
        assert_eq!(dragged([10.0, 210.0 + pitch()]).makes_way(false), 0.0);
        let mut out = TabDrag::new(key(11), Zone::Pinned, 0, 0, [10.0, 110.0], 100.0);
        out.move_to([10.0, 115.0]);
        out.aim(&Model::new(4), &field());
        assert_eq!(out.makes_way(false), 0.0, "in its own list");
        out.move_to([10.0, 250.0]);
        out.aim(&Model::new(4), &field());
        assert_eq!(out.makes_way(false), -pitch());
    }

    #[test]
    fn over_the_page_it_joins_on_the_side_it_is_let_go() {
        assert_eq!(dragged([300.0, 300.0]).target, Some(Target::Page(true)));
        assert_eq!(dragged([800.0, 300.0]).target, Some(Target::Page(false)));
    }

    #[test]
    fn a_spot_that_appears_under_the_tab_counts_once_the_tab_has_left_it() {
        assert_eq!(dragged([50.0, 720.0]).target, Some(Target::Spot(Spot::Bookmark)));
        assert_eq!(dragged([150.0, 720.0]).target, Some(Target::Spot(Spot::Space(7))));
        let mut d = TabDrag::new(key(1), Zone::Tabs, 0, 0, [50.0, 730.0], 715.0);
        let mut aimed = |at| {
            d.move_to(at);
            d.aim(&Model::new(4), &field());
            d.target
        };
        assert!(matches!(aimed([50.0, 720.0]), Some(Target::List(..))), "still where it was picked up");
        assert_eq!(aimed([150.0, 720.0]), Some(Target::Spot(Spot::Space(7))));
        assert_eq!(aimed([50.0, 730.0]), Some(Target::Spot(Spot::Bookmark)));
    }

    #[test]
    fn let_go_outside_the_window_it_gets_one_of_its_own() {
        for at in [[-20.0, 300.0], [500.0, 900.0]] {
            assert_eq!(dragged(at).target, Some(Target::Window));
        }
        let mut d = press();
        d.move_to([-20.0, 300.0]);
        d.aim(&Model::new(4), &Field { window: None, ..field() });
        assert!(matches!(d.target, Some(Target::List(..))), "a tab that must stay aims at the lists");
    }

    #[test]
    fn a_dragged_folder_takes_the_lines_it_lists_along() {
        let mut d = TabDrag::folder(7, 1, 0, 3, [10.0, 200.0], 190.0);
        d.move_to([10.0, 400.0]);
        assert!(d.carries(Zone::Pinned, 2) && d.carries(Zone::Pinned, 3) && !d.carries(Zone::Pinned, 4));
        assert_eq!((d.shift(Zone::Pinned, 0), d.shift(Zone::Pinned, 4), d.shift(Zone::Tabs, 0)), (0.0, -3.0 * pitch(), 0.0));
    }

    #[test]
    fn tiles_are_aimed_at_across_and_down() {
        let mut d = press();
        d.move_to([150.0, 30.0]);
        let tiles: Vec<TabKey> = (21..29).map(key).collect();
        let field = Field { tiles: Some(([0.0, 10.0, 200.0, 74.0], tiles)), ..field() };
        assert_eq!(tile_grid(200.0, 9, TileShape::Wide), (4, size::TILE));
        assert!(tile_grid(200.0, 9, TileShape::Compact).0 > 4 && tile_grid(200.0, 9, TileShape::Square).1 > size::TILE);
        d.aim(&Model::new(4), &field);
        assert!(matches!(d.target, Some(Target::Tile(at)) if at.before == Some(key(24))));
        d.move_to([10.0, 60.0]);
        d.aim(&Model::new(4), &field);
        assert!(matches!(d.target, Some(Target::Tile(at)) if at.before == Some(key(25))));
    }

    #[test]
    fn the_lifted_copy_follows_the_pointer_from_where_the_row_was_pressed() {
        let mut d = TabDrag::new(key(1), Zone::Tabs, 0, 0, [30.0, 210.0], 200.0).with_box(16.0, [200.0, size::row()]);
        d.move_to([40.0, 120.0]);
        d.top = 240.0;
        assert_eq!(d.drawn_at(), [26.0, 110.0]);
    }

    #[test]
    fn the_row_stays_under_the_pointer_when_layout_moves_it() {
        let mut d = press();
        d.move_to([10.0, 250.0]);
        d.top = 240.0;
        assert_eq!(d.lift_offset(), (0.0, 0.0));
    }
}
