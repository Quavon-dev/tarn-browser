// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The sidebar's pinned and unpinned lists as lines of one height, and where a dragged tab may land
//! between them, or a dragged folder between its like: a folder or group only shows as its header and the tabs under it, so a gap between
//! two lines can belong to more than one of them.

use store::{Id, TabKind};

use crate::sidebar::{DropAt, Row, RowKind, Sidebar};
use crate::tabs::{Model, TabKey};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    Tab(TabKey),
    Split(Vec<TabKey>),
    Folder(Id),
    Group(Id),
}

impl Item {
    pub fn holds(&self, key: TabKey) -> bool {
        match self {
            Item::Tab(k) => *k == key,
            Item::Split(keys) => keys.contains(&key),
            _ => false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub item: Item,
    pub depth: usize,
    /// The folder or group the line sits in; for a header, the one it opens.
    pub folder: Option<Id>,
    pub group: Option<Id>,
    /// A header whose tabs are listed below it.
    pub open: bool,
}

impl Line {
    pub fn header(&self) -> bool {
        matches!(self.item, Item::Folder(_) | Item::Group(_))
    }
}

/// The pinned and the unpinned list, in the order of `sidebar`.
pub fn lines(model: &Model, sidebar: &Sidebar) -> (Vec<Line>, Vec<Line>) {
    let line = |row: &Row, depth: usize, group: Option<Id>| {
        let folder_of = |key: &TabKey| model.tab(*key).and_then(|t| t.folder_id);
        let (item, folder, open) = match &row.kind {
            RowKind::Tab(key) => (Item::Tab(*key), folder_of(key), false),
            RowKind::Split(keys) => (Item::Split(keys.clone()), keys.first().and_then(folder_of), false),
            RowKind::Folder(id) => (Item::Folder(*id), Some(*id), model.expanded.contains(id)),
        };
        Line { item, depth, folder, group, open }
    };
    let pinned = sidebar.pinned.iter().flatten().map(|row| line(row, row.depth, None)).collect();
    let mut tabs = Vec::new();
    let group_lines = |(id, rows): &(Id, Vec<Row>)| {
        let open = model.groups.iter().any(|g| g.id == *id && !g.collapsed);
        let header = Line { item: Item::Group(*id), depth: 0, folder: None, group: Some(*id), open };
        std::iter::once(header).chain(rows.iter().map(|row| line(row, 1, Some(*id)))).collect::<Vec<_>>()
    };
    tabs.extend(sidebar.top.iter().flat_map(group_lines));
    if model.loose_first {
        tabs.extend(sidebar.loose.iter().map(|row| line(row, 0, None)));
    }
    tabs.extend(sidebar.groups.iter().flat_map(group_lines));
    if !model.loose_first {
        tabs.extend(sidebar.loose.iter().map(|row| line(row, 0, None)));
    }
    (pinned, tabs)
}

/// A place a dragged tab may land: before the line at `slot`, `depth` deep.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Landing {
    pub slot: usize,
    pub depth: usize,
    pub at: DropAt,
}

/// Share of a header's height, from its top, that means its edge rather than its middle.
const EDGE: f32 = 0.25;

/// Where a tab may land among `lines`, the list without the dragged tab.
fn landings(model: &Model, lines: &[Line], kind: TabKind) -> Vec<Landing> {
    let mut out = Vec::new();
    let mut place = |rows: Vec<usize>, end: usize, depth: usize, folder: Option<Id>, group: Option<Id>| {
        let zone = DropAt::zone(kind, folder, group);
        let first = |line: &Line| match &line.item {
            Item::Tab(key) => Some(*key),
            Item::Split(keys) => keys.iter().copied().min_by_key(|k| model.tab(*k).map(|t| t.position)),
            _ => None,
        };
        out.extend(rows.iter().filter_map(|&ix| Some(Landing { slot: ix, depth, at: DropAt { before: Some(first(&lines[ix])?), ..zone } })));
        // Past the container's last tab, stated against that tab: the list goes on behind it.
        let last = rows.last().and_then(|&ix| match &lines[ix].item {
            Item::Tab(key) => Some(*key),
            Item::Split(keys) => keys.iter().copied().max_by_key(|k| model.tab(*k).map(|t| t.position)),
            _ => None,
        });
        out.push(Landing { slot: end, depth, at: DropAt { before: last, below: last.is_some(), ..zone } });
    };
    let loose: Vec<usize> = (0..lines.len()).filter(|&ix| !lines[ix].header() && lines[ix].folder.is_none() && lines[ix].group.is_none()).collect();
    // Loose pinned tabs are listed before the folders, loose unpinned ones after the groups.
    let none_yet = if kind == TabKind::Pinned { 0 } else { lines.len() };
    let end = loose.last().map_or(none_yet, |ix| ix + 1);
    place(loose, end, 0, None, None);
    for (ix, header) in lines.iter().enumerate().filter(|(_, l)| l.header() && l.open) {
        let inside = |l: &Line| !l.header() && l.folder == header.folder && l.group == header.group;
        let rows: Vec<usize> = (ix + 1..lines.len()).take_while(|&i| inside(&lines[i])).collect();
        let end = rows.last().map_or(ix + 1, |i| i + 1);
        place(rows, end, header.depth + 1, header.folder, header.group);
    }
    out
}

/// What letting go of a tab does: it lands between two lines, or in the folder or group whose
/// header (a line of the list without the tab) it is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Aim {
    Between(Landing),
    Into(usize, DropAt),
}

impl Aim {
    pub fn at(&self) -> DropAt {
        match self {
            Aim::Between(l) => l.at,
            Aim::Into(_, at) => *at,
        }
    }
}

/// What a dragged tab or folder snaps into, felt as one tap on the trackpad.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Snap {
    Favorites,
    Folder(Id),
    Group(Id),
    Split,
}

impl Snap {
    /// What a tab let go at `at` is in; the bare rows of a list are nothing to snap into.
    pub fn of(at: &DropAt) -> Option<Snap> {
        let holder = at.group.map(Snap::Group).or(at.folder.map(Snap::Folder));
        holder.or((at.kind == TabKind::Tile).then_some(Snap::Favorites))
    }

    /// Whether a drag that was over `before` and is over `now` taps: on the way in, not for the rows
    /// it passes inside.
    pub fn taps(before: Option<Snap>, now: Option<Snap>) -> bool {
        now.is_some() && now != before
    }
}

/// Where a tab over `lines` (the list without it) is aimed: `y` is its centre in lines from the
/// list's top, `depth` how far it is indented, in levels. The nearest legal place wins, and where
/// two containers meet the indent decides.
pub fn aim(model: &Model, lines: &[Line], kind: TabKind, y: f32, depth: f32) -> Option<Aim> {
    let y = y.max(0.);
    let (over, share) = (y as usize, y.fract());
    let header = lines.get(over).filter(|l| l.header());
    if let Some(l) = header.filter(|_| (EDGE..1. - EDGE).contains(&share)) {
        return Some(Aim::Into(over, DropAt::zone(kind, l.folder, l.group)));
    }
    let slot = over + usize::from(header.is_some() && share >= 1. - EDGE);
    landings(model, lines, kind)
        .into_iter()
        .min_by(|a, b| {
            let cost = |l: &Landing| (l.slot.abs_diff(slot), (l.depth as f32 - depth).abs());
            let (a, b) = (cost(a), cost(b));
            a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))
        })
        .map(Aim::Between)
}

/// How wide each tab on top stays while the pointer rests there after closing the one at `closed`
/// of tabs `width` wide with `gap` between them, so that the next close button lands under the
/// pointer: the following tab takes the place at the same width, and once the last one is closed
/// the `left` others widen up to where it ended, to at most `most` each.
pub fn strip_width(closed: usize, left: usize, width: f32, gap: f32, most: f32) -> f32 {
    if closed < left || left == 0 { width } else { ((left + 1) as f32 / left as f32 * (width + gap) - gap).min(most) }
}

/// Where a tab over the tabs on top lands: `strip` lists them without it, the pinned ones first, and
/// `x` is its centre in tabs from the first. Folders and groups have no header there. Between two
/// lists or folders the tab keeps to its own, and it stays in its group.
pub fn aim_strip(model: &Model, strip: &[TabKey], dragged: TabKey, x: f32) -> Option<Aim> {
    let own = model.tab(dragged)?;
    let slot = (x.max(0.) as usize).min(strip.len());
    let next = strip.get(slot).map(|k| (*k, false));
    let last = slot.checked_sub(1).and_then(|ix| strip.get(ix)).map(|k| (*k, true));
    let rank = |t: &store::Tab| if t.kind != own.kind { 2 } else { u8::from(t.folder_id != own.folder_id) };
    let beside = next.into_iter().chain(last).filter_map(|(k, below)| Some((k, below, model.tab(k)?))).min_by_key(|(.., t)| rank(t));
    let group = own.group_id;
    let at = match beside {
        // Behind the last pinned tab the unpinned ones begin.
        Some((_, true, t)) if t.kind != own.kind && t.kind != TabKind::Ephemeral => DropAt::zone(TabKind::Ephemeral, None, None),
        Some((key, below, t)) => DropAt { before: Some(key), below, ..DropAt::zone(t.kind, t.folder_id, group.filter(|_| t.kind == TabKind::Ephemeral)) },
        None => DropAt::zone(TabKind::Ephemeral, None, None),
    };
    Some(Aim::Between(Landing { slot, depth: 0, at }))
}

/// Where a dragged folder goes: `index` among the folders of `parent`, itself not counted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FolderAt {
    pub parent: Option<Id>,
    pub index: usize,
}

/// What letting go of a folder does: it lands before the line at `slot`, `depth` deep, or in the
/// folder whose header is at `line`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FolderAim {
    Between { slot: usize, depth: usize, at: FolderAt },
    Into { line: usize, at: FolderAt },
}

impl FolderAim {
    pub fn at(&self) -> FolderAt {
        match self {
            FolderAim::Between { at, .. } | FolderAim::Into { at, .. } => *at,
        }
    }
}

/// Where a folder over the pinned `lines` (the list without it and what is in it) is aimed, as
/// `aim` does for a tab. `dragged` keeps it out of the count of its siblings.
pub fn aim_folder(model: &Model, lines: &[Line], dragged: Id, y: f32, depth: f32) -> Option<FolderAim> {
    let siblings = |parent: Option<Id>| model.folders.iter().filter(|f| f.parent_id == parent && f.id != dragged).count();
    let parent_of = |id: Id| model.folders.iter().find(|f| f.id == id).and_then(|f| f.parent_id);
    let header = |line: &Line| if let Item::Folder(id) = line.item { Some(id) } else { None };
    let y = y.max(0.);
    let (over, share) = (y as usize, y.fract());
    let hovered = lines.get(over).and_then(header);
    if let Some(id) = hovered.filter(|_| (EDGE..1. - EDGE).contains(&share)) {
        return Some(FolderAim::Into { line: over, at: FolderAt { parent: Some(id), index: siblings(Some(id)) } });
    }
    let slot_at = over + usize::from(hovered.is_some() && share >= 1. - EDGE);
    // Every folder can be landed before, and every open one, and the list itself, behind its last line.
    let mut places: Vec<(usize, usize, FolderAt)> = Vec::new();
    let mut seen: Vec<(Option<Id>, usize)> = Vec::new();
    for (slot, line) in lines.iter().enumerate() {
        let Some(id) = header(line) else { continue };
        let parent = parent_of(id);
        let index = match seen.iter_mut().find(|(p, _)| *p == parent) {
            Some((_, n)) => {
                *n += 1;
                *n
            }
            None => {
                seen.push((parent, 0));
                0
            }
        };
        places.push((slot, line.depth, FolderAt { parent, index }));
        if line.open {
            let end = (slot + 1..lines.len()).find(|&i| lines[i].depth <= line.depth).unwrap_or(lines.len());
            places.push((end, line.depth + 1, FolderAt { parent: Some(id), index: siblings(Some(id)) }));
        }
    }
    places.push((lines.len(), 0, FolderAt { parent: None, index: siblings(None) }));
    let cost = |(slot, d, _): &(usize, usize, FolderAt)| (slot.abs_diff(slot_at), (*d as f32 - depth).abs());
    places
        .into_iter()
        .min_by(|a, b| {
            let (a, b) = (cost(a), cost(b));
            a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))
        })
        .map(|(slot, depth, at)| FolderAim::Between { slot, depth, at })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TestCore;
    use crate::sidebar::{drop_tab, sidebar};
    use crate::split::Splits;

    struct Fixture {
        _dir: tempfile::TempDir,
        core: TestCore,
        model: Model,
        folder: Id,
        group: Id,
        tabs: Vec<TabKey>,
    }

    /// Pinned: p, then the open folder with f. Unpinned: the open group with g, then a and b.
    fn fixture() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let core = TestCore::open(dir.path(), false);
        let mut model = Model::new(4);
        model.reload_spaces(&core);
        model.switch_space(&core, 0).unwrap();
        let space = model.spaces[0].space.id;
        let folder = model.new_folder(&core, None).unwrap().id;
        let group = core.disk.create_group(space, "Work").unwrap().id;
        let make = |kind, folder| TabKey { private: false, id: core.disk.create_tab(space, kind, folder, "https://a.test/", "").unwrap().id };
        let tabs = vec![
            make(TabKind::Pinned, None),
            make(TabKind::Pinned, Some(folder)),
            make(TabKind::Ephemeral, None),
            make(TabKind::Ephemeral, None),
            make(TabKind::Ephemeral, None),
        ];
        core.disk.set_tab_group(tabs[2].id, Some(group)).unwrap();
        model.reload_space(&core);
        Fixture { _dir: dir, core, model, folder, group, tabs }
    }

    fn lists(f: &Fixture) -> (Vec<Line>, Vec<Line>) {
        lines(&f.model, &sidebar(&f.model, &Splits::default()))
    }

    #[test]
    fn the_next_close_button_on_top_lands_where_the_last_one_was() {
        let end = |ix: usize, w: f32| (ix + 1) as f32 * (w + 8.) - 8.;
        for (count, closed) in [(6usize, 0usize), (6, 3), (6, 4), (6, 5), (2, 1)] {
            let left = count - 1;
            let w = strip_width(closed, left, 60., 8., 1000.);
            assert!((end(closed.min(left - 1), w) - end(closed, 60.)).abs() < 0.001, "{closed} of {count}");
        }
        assert_eq!(strip_width(2, 2, 200., 8., 210.), 210., "never wider than a tab may be");
        assert_eq!(strip_width(0, 0, 200., 8., 210.), 200.);
    }

    #[test]
    fn a_drag_taps_once_for_each_place_it_snaps_into() {
        let row = DropAt::zone(TabKind::Ephemeral, None, None);
        let inside = |folder, group, id| DropAt { before: Some(TabKey { private: false, id }), ..DropAt::zone(TabKind::Pinned, folder, group) };
        let tile = DropAt::zone(TabKind::Tile, None, None);
        let way = [row, inside(Some(1), None, 5), inside(Some(1), None, 6), inside(Some(2), None, 7), row, inside(None, Some(1), 8), tile, tile, row, tile];
        let mut last = None;
        let taps = way.map(|at| {
            let now = Snap::of(&at);
            Snap::taps(std::mem::replace(&mut last, now), now)
        });
        assert_eq!(taps, [false, true, false, true, false, true, true, false, false, true]);
        assert!(Snap::taps(None, Some(Snap::Split)) && !Snap::taps(Some(Snap::Split), Some(Snap::Split)) && !Snap::taps(Some(Snap::Split), None));
    }

    #[test]
    fn folders_and_groups_list_as_headers_above_their_tabs() {
        let f = fixture();
        let (pinned, tabs) = lists(&f);
        assert_eq!(
            pinned.iter().map(|l| (l.item.clone(), l.depth)).collect::<Vec<_>>(),
            [(Item::Tab(f.tabs[0]), 0), (Item::Folder(f.folder), 0), (Item::Tab(f.tabs[1]), 1)]
        );
        assert_eq!(
            tabs.iter().map(|l| (l.item.clone(), l.depth)).collect::<Vec<_>>(),
            [(Item::Group(f.group), 0), (Item::Tab(f.tabs[2]), 1), (Item::Tab(f.tabs[3]), 0), (Item::Tab(f.tabs[4]), 0)]
        );
    }

    #[test]
    fn the_middle_of_a_header_drops_into_it_and_its_edges_beside_it() {
        let f = fixture();
        let (pinned, _) = lists(&f);
        let at = aim(&f.model, &pinned, TabKind::Pinned, 1.5, 0.).unwrap();
        assert_eq!(at, Aim::Into(1, DropAt::zone(TabKind::Pinned, Some(f.folder), None)));
        let Some(Aim::Between(above)) = aim(&f.model, &pinned, TabKind::Pinned, 1.1, 0.) else { panic!() };
        assert_eq!((above.slot, above.at.folder), (1, None));
        let Some(Aim::Between(below)) = aim(&f.model, &pinned, TabKind::Pinned, 1.9, 0.) else { panic!() };
        assert_eq!((below.slot, below.at.folder, below.at.before), (2, Some(f.folder), Some(f.tabs[1])));
    }

    #[test]
    fn where_a_group_ends_the_indent_says_whether_the_tab_stays_in_it() {
        let f = fixture();
        let (_, tabs) = lists(&f);
        let aimed = |depth| aim(&f.model, &tabs, TabKind::Ephemeral, 2.4, depth).unwrap().at();
        assert_eq!((aimed(0.).group, aimed(0.).before), (None, Some(f.tabs[3])));
        assert_eq!((aimed(1.).group, aimed(1.).before, aimed(1.).below), (Some(f.group), Some(f.tabs[2]), true));
    }

    #[test]
    fn a_tab_on_top_lands_where_its_gap_is_and_keeps_its_list_and_group_at_a_border() {
        let mut f = fixture();
        let strip = |f: &Fixture| {
            let mut tabs: Vec<_> = f.model.tabs.iter().filter(|t| t.kind != TabKind::Tile).collect();
            tabs.sort_by_key(|t| (t.kind == TabKind::Ephemeral, t.folder_id, t.position));
            tabs.into_iter().map(|t| f.model.key(t)).collect::<Vec<_>>()
        };
        let [p, inside, grouped, a, b] = f.tabs[..] else { panic!() };
        let (folder, group) = (Some(f.folder), Some(f.group));
        let mut land = |dragged: TabKey, x: f32| {
            let rest: Vec<TabKey> = strip(&f).into_iter().filter(|k| *k != dragged).collect();
            let at = aim_strip(&f.model, &rest, dragged, x).unwrap().at();
            drop_tab(&mut f.model, &f.core, dragged, at);
            let t = f.model.tab(dragged).unwrap();
            (strip(&f), t.kind, t.folder_id, t.group_id)
        };
        assert_eq!(land(b, 3.5), (vec![p, inside, grouped, b, a], TabKind::Ephemeral, None, None));
        assert_eq!(land(b, 2.5), (vec![p, inside, b, grouped, a], TabKind::Ephemeral, None, None), "first of its list, not pinned");
        assert_eq!(land(grouped, 9.), (vec![p, inside, b, a, grouped], TabKind::Ephemeral, None, group), "past the end, still in its group");
        assert_eq!(land(a, 0.1), (vec![a, p, inside, b, grouped], TabKind::Pinned, None, None));
        assert_eq!(land(a, 1.5), (vec![p, a, inside, b, grouped], TabKind::Pinned, None, None));
        assert_eq!(land(p, 1.5), (vec![a, p, inside, b, grouped], TabKind::Pinned, None, None));
        assert_eq!(land(p, 2.5), (vec![a, inside, p, b, grouped], TabKind::Pinned, folder, None), "after a tab of a folder, in it");
        assert_eq!(land(p, 0.5), (vec![p, a, inside, b, grouped], TabKind::Pinned, None, None));
        assert_eq!(land(a, 3.5), (vec![p, inside, b, a, grouped], TabKind::Ephemeral, None, None));
    }

    #[test]
    fn a_favorite_brought_back_among_the_tabs_on_top_is_a_tab_again() {
        let mut f = fixture();
        let [p, _, grouped, a, b] = f.tabs[..] else { panic!() };
        drop_tab(&mut f.model, &f.core, a, DropAt::zone(TabKind::Tile, None, None));
        let at = |f: &Fixture, strip: &[TabKey]| aim_strip(&f.model, strip, a, 9.).unwrap().at();
        assert_eq!(at(&f, &[p, grouped, b]), DropAt { before: Some(b), below: true, ..DropAt::zone(TabKind::Ephemeral, None, None) });
        assert_eq!([at(&f, &[p]), at(&f, &[])], [DropAt::zone(TabKind::Ephemeral, None, None); 2]);
    }

    #[test]
    fn a_closed_folder_takes_tabs_only_on_its_header() {
        let mut f = fixture();
        f.model.toggle_folder(f.folder);
        let (pinned, _) = lists(&f);
        assert_eq!(pinned.len(), 2);
        let Some(Aim::Between(l)) = aim(&f.model, &pinned, TabKind::Pinned, 5., 1.) else { panic!() };
        assert_eq!((l.slot, l.at.folder), (1, None), "past the folder it lands with the loose pinned tabs above");
    }

    #[test]
    fn a_landing_puts_the_tab_where_the_gap_was() {
        let mut f = fixture();
        let dragged = f.tabs[4];
        let (_, tabs) = lists(&f);
        let rest: Vec<Line> = tabs.into_iter().filter(|l| !l.item.holds(dragged)).collect();
        for (y, depth, want) in [(1.2, 1., 1), (2.2, 1., 2), (2.2, 0., 2), (3.2, 0., 3)] {
            let landed = aim(&f.model, &rest, TabKind::Ephemeral, y, depth).unwrap();
            drop_tab(&mut f.model, &f.core, dragged, landed.at());
            let (_, now) = lists(&f);
            assert_eq!(now.iter().position(|l| l.item.holds(dragged)), Some(want), "y {y}, depth {depth}");
        }
    }

    #[test]
    fn an_empty_list_takes_a_tab() {
        let f = fixture();
        assert_eq!(aim(&f.model, &[], TabKind::Ephemeral, 0.5, 0.).map(|a| a.at()), Some(DropAt::zone(TabKind::Ephemeral, None, None)));
    }

    #[test]
    fn a_folder_lands_between_its_like_or_inside_one_with_all_it_holds() {
        use crate::sidebar::move_folder;
        let mut f = fixture();
        let (a, b) = (f.folder, f.model.new_folder(&f.core, None).unwrap().id);
        let c = f.model.new_folder(&f.core, None).unwrap().id;
        f.model.reload_space(&f.core);
        // p, a (open, with f), b, c; c is dragged.
        let shown = |f: &Fixture, without: Id| -> Vec<Line> { lists(f).0.into_iter().filter(|l| l.item != Item::Folder(without)).collect() };
        let over = shown(&f, c);
        let at = |f: &Fixture, y: f32, depth: f32| aim_folder(&f.model, &over, c, y, depth).unwrap();
        assert_eq!(at(&f, 1.5, 0.), FolderAim::Into { line: 1, at: FolderAt { parent: Some(a), index: 0 } });
        assert_eq!(at(&f, 1.1, 0.).at(), FolderAt { parent: None, index: 0 }, "above the first folder");
        assert_eq!(at(&f, 0.2, 0.).at(), FolderAt { parent: None, index: 0 }, "never above the loose pinned tabs");
        assert_eq!(at(&f, 3.0, 0.).at(), FolderAt { parent: None, index: 1 });
        assert_eq!(at(&f, 3.0, 1.).at(), FolderAt { parent: Some(a), index: 0 }, "the indent decides where two meet");
        assert_eq!(at(&f, 9.0, 0.).at(), FolderAt { parent: None, index: 2 });
        let order = |f: &Fixture| lists(f).0.iter().filter_map(|l| if let Item::Folder(id) = l.item { Some((id, l.depth)) } else { None }).collect::<Vec<_>>();
        assert!(move_folder(&mut f.model, &f.core, c, None, 0));
        assert_eq!(order(&f), [(c, 0), (a, 0), (b, 0)]);
        assert!(move_folder(&mut f.model, &f.core, a, Some(b), 0));
        assert_eq!(order(&f), [(c, 0), (b, 0), (a, 1)], "its new parent opens");
        assert!(!move_folder(&mut f.model, &f.core, b, Some(a), 0), "never into itself");
        assert_eq!(f.model.tab(f.tabs[1]).unwrap().folder_id, Some(a), "its tabs went along");
    }
}
