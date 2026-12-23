// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The sidebar's pinned and unpinned lists as lines of one height, and where a dragged tab may land
//! between them: a folder or group only shows as its header and the tabs under it, so a gap between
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
}
