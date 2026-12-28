// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The bookmarks' page: folders as cards with the icons of what is inside, pages in lists under
//! them. An open folder shows the folders in it the same way, over one list.

use browser_core::bookmarks::{self, Place};
use rune::{El, GrowthSpec, Key, KeyEvent, TextStyle, Tx, col, el, row, text};
use store::Id;

use super::view::{ROW, draw_row, glyph_tile, listed, row_key, row_tool, site_tile};
use super::{Row, frame};
use crate::design::{self, Palette, motion, space, text as type_};
use crate::menus::{more, shared::opens_here};
use crate::state::State;

const GAP: f32 = 14.0;
const CARD: f32 = 114.0;
/// A card is never narrower, and there are never more than four beside each other.
const CARD_MIN: f32 = 200.0;
const FACE: f32 = 36.0;
const RING: f32 = 2.5;
const NAME: TextStyle = TextStyle::new(14.0, 600.0);

/// Where each row of the page lies: folders first, then pages in one or two lists.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Places {
    folders: usize,
    pages: usize,
    cols: usize,
    lists: usize,
    width: f32,
}

impl Places {
    fn new(folders: usize, pages: usize, lists: usize, width: f32) -> Places {
        Places { folders, pages, cols: (((width + GAP) / (CARD_MIN + GAP)) as usize).clamp(1, 4), lists: lists.min(pages).max(1), width }
    }

    fn part(&self, of: usize) -> f32 {
        (self.width - GAP * (of - 1) as f32) / of as f32
    }

    fn per_list(&self) -> usize {
        self.pages.div_ceil(self.lists).max(1)
    }

    /// Row `i` from the top left of the first card or list: x, y, width and height.
    fn rect(&self, i: usize) -> [f32; 4] {
        if i < self.folders {
            let w = self.part(self.cols);
            return [(i % self.cols) as f32 * (w + GAP), (i / self.cols) as f32 * (CARD + GAP), w, CARD];
        }
        let (i, w) = (i - self.folders, self.part(self.lists));
        let top = if self.folders > 0 { self.folders.div_ceil(self.cols) as f32 * (CARD + GAP) - GAP + frame::LABEL } else { 0.0 };
        let (list, at) = (i / self.per_list(), i % self.per_list());
        [list as f32 * (w + GAP) + frame::PAD, top + frame::PAD + at as f32 * ROW, w - 2.0 * frame::PAD, ROW]
    }

    /// Where row `from` goes when it is let go at `at`: before or after one of its kind, or into the
    /// folder there.
    fn target(&self, from: usize, at: [f32; 2]) -> Option<(usize, Place)> {
        let away = |i: usize| {
            let [x, y, w, h] = self.rect(i);
            (at[0] - at[0].clamp(x, x + w)).hypot(at[1] - at[1].clamp(y, y + h))
        };
        let over = (0..self.folders + self.pages).min_by(|a, b| away(*a).total_cmp(&away(*b))).filter(|over| *over != from)?;
        let [x, y, w, h] = self.rect(over);
        match (from < self.folders, over < self.folders) {
            (true, true) => Some((over, bookmarks::drop_place(true, false, (at[0] - x) / w))),
            (true, false) => None,
            (false, true) => Some((over, Place::Into)),
            (false, false) => Some((over, bookmarks::drop_place(false, false, (at[1] - y) / h))),
        }
    }

    /// How far row `i` steps aside while row `from` is held over `target`.
    fn aside(&self, i: usize, from: usize, target: (usize, Place)) -> (f32, f32) {
        let (over, place) = target;
        if place == Place::Into {
            return (0.0, 0.0);
        }
        // The gap opens at `slot` of the rows without the held one.
        let slot = over + usize::from(place == Place::After) - usize::from(over > from);
        let mine = i - usize::from(i > from);
        let ([x, y, ..], [to_x, to_y, ..]) = (self.rect(i), self.rect(mine + usize::from(mine >= slot)));
        (to_x - x, to_y - y)
    }
}

/// A bookmark pressed on its page, and once it moved past the slop, the drag it became.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MarkDrag {
    id: Id,
    index: usize,
    /// Where the press was, from the top left of the row, and where the row lay in the window.
    grab: [f32; 2],
    at: [f32; 4],
    by: [f32; 2],
    lifted: bool,
    target: Option<(usize, Place)>,
}

impl State {
    fn places(&self) -> Places {
        let folders = self.library.rows.iter().take_while(|r| matches!(r, Row::Folder { .. })).count();
        let lists = if self.library.folder.is_some() || !self.library.query.text.trim().is_empty() || self.narrow_page() { 1 } else { 2 };
        Places::new(folders, self.library.rows.len() - folders, lists, self.page_width(frame::WIDTH))
    }

    /// A press on a bookmark: let go in place it opens, dragged it moves among its kind or into the
    /// folder it is let go on. A searched list has no order to change.
    pub fn drag_mark(&mut self, id: Id, d: &rune::Drag) -> bool {
        const SLOP: f32 = 4.0;
        let row_of = |s: &State| s.library.rows.iter().position(|r| r.mark() == Some(id));
        match d.phase {
            rune::Phase::Down => {
                let [x, y] = d.window_point();
                self.library.drag = row_of(self).map(|index| MarkDrag {
                    id,
                    index,
                    grab: [d.x, d.y],
                    at: [x - d.x, y - d.y, d.w, d.h],
                    by: [0.0; 2],
                    lifted: false,
                    target: None,
                });
            }
            rune::Phase::Move => {
                let (away, ordered, places) = (d.dx.hypot(d.dy) > SLOP, self.library.query.text.trim().is_empty(), self.places());
                if away && !ordered {
                    self.library.drag = None;
                }
                let Some(m) = self.library.drag.as_mut().filter(|m| m.id == id && ordered) else { return false };
                m.by = [d.dx, d.dy];
                m.lifted |= away;
                let [x, y, ..] = places.rect(m.index);
                m.target = m.lifted.then(|| places.target(m.index, [x + m.grab[0] + d.dx, y + m.grab[1] + d.dy])).flatten();
            }
            rune::Phase::Up => {
                let Some(m) = self.library.drag.take().filter(|m| m.id == id) else { return false };
                if !m.lifted {
                    if let Some(ix) = row_of(self).filter(|_| !d.cancelled()) {
                        self.open_row(ix);
                    }
                    return false;
                }
                let target = m.target.and_then(|(over, place)| Some((self.library.rows.get(over)?.mark()?, place)));
                if let Some((target, place)) = target.filter(|_| !d.cancelled()) {
                    let marks = self.bookmarks();
                    self.place_mark(&marks, id, target, place);
                    self.refresh_library();
                }
            }
        }
        true
    }
}

/// What a click, a drag, Return and a second click on a bookmark do, and how it is drawn while one
/// is held; `copy` follows the pointer.
pub fn drag_pose(s: &State, r: El, id: Id, i: usize, p: &Palette, copy: impl FnOnce() -> El) -> El {
    let anchor = format!("mark-{id}-row");
    let own = anchor.clone();
    let r = r.on_drag(move |s: &mut State, d: &mut rune::Drag, tx: &mut Tx| if s.drag_mark(id, d) { tx.animated() } else { tx.instant() }).on_key(
        move |s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
            // A button inside has Return for itself.
            let open = ev.key == Key::Enter && tx.focused() == Some(&*own);
            if open {
                s.open_row(i);
                tx.instant();
            }
            open
        },
    );
    let r = opens_here(s, r, &anchor, move |s, at, tx| more::bookmark(s, id, at, tx));
    let Some(m) = s.library.drag.filter(|m| m.lifted) else { return r };
    if m.id == id {
        let ([x, y, w, h], [dx, dy]) = (m.at, m.by);
        let copy = copy().key("lifted").a11y_hidden().absolute(x + dx, y + dy).size(w, h).motion(motion::INSTANT);
        let copy = design::held(copy, s.drawn_dark.get());
        return r.offset(dx, dy).offset_motion(rune::Anim::INSTANT).opacity(0.0).motion(motion::INSTANT).portal(crate::sidebar::DRAGGED, copy);
    }
    match m.target {
        Some((over, Place::Into)) if over == i => design::drop_target(r, p),
        Some(target) => {
            let (x, y) = s.places().aside(i, m.index, target);
            r.offset(x, y)
        }
        None => r,
    }
}

/// A folder's card: the icons of its first pages, its name and how much it holds.
pub fn card(s: &State, i: usize, on: bool, p: &Palette) -> El {
    let Some(Row::Folder { id, title, first, more: rest, note }) = s.library.rows.get(i) else { return el() };
    let id = *id;
    let ring = |face: El| el().size(FACE + 2.0 * RING, FACE + 2.0 * RING).radius(11.0 + RING).fill(p.raised).center().child(face);
    let body = || {
        let mut faces: Vec<El> = first.iter().map(|url| site_tile(s, url, "bookmark", FACE, p)).collect();
        if faces.is_empty() {
            faces.push(glyph_tile("folder", FACE, p));
        } else if *rest > 0 {
            faces.push(el().size(FACE, FACE).radius(11.0).fill(p.press).center().child(text(format!("+{rest}")).font(type_::LABEL).color(p.ink)));
        }
        let faces = faces.into_iter().enumerate().map(|(n, face)| ring(face).absolute(n as f32 * (FACE - 7.0) - RING, -RING));
        s.sheet_of_page(col().w_full().h(CARD).padding(GAP), 20.0)
            .child(el().w_full().h(FACE).mb(13.0).a11y_hidden().children(faces))
            .child(text(title.clone()).font(NAME.lh(19.0)).color(p.ink).truncate())
            .child(text(note.clone()).font(type_::NOTE.lh(18.0)).color(p.ink_muted).truncate())
    };
    let anchor = format!("mark-{id}-row");
    let more_at = anchor.clone();
    let options = row_tool(format!("mark-{id}-more"), "ellipsis", "Folder options", p, move |s, tx| more::bookmark(s, id, more_at.clone(), tx));
    let shown = body()
        .key(anchor)
        .role("listitem")
        .label(format!("{title}, {note}"))
        .focusable(true)
        .hover_group()
        .hover_scale(1.012)
        .hover_fill(p.hover)
        .child(row().pin(None, Some(space::S4), Some(space::S4), None).group_opacity(0.0, 1.0).child(options));
    let shown = if on { shown.border(1.5, p.accent) } else { shown };
    drag_pose(s, shown, id, i, p, body)
}

/// The page under its title.
pub fn content(s: &State, p: &Palette) -> Vec<El> {
    let (places, ink) = (s.places(), *p);
    let mut out = Vec::new();
    if places.folders > 0 {
        let w = places.part(places.cols);
        out.push(
            col()
                .key("shelf-folders")
                .w_full()
                .gap(GAP)
                .growth(GrowthSpec::default())
                .virtual_grid(
                    places.folders,
                    (w, CARD),
                    |s: &State, i| row_key(s, i).into(),
                    move |s: &State, i| col().size(w, CARD).justify_center().child(draw_row(s, i, &ink)),
                )
                .virtual_grid_cols(places.cols),
        );
    }
    if places.pages == 0 {
        return out;
    }
    if places.folders > 0 {
        out.push(frame::label("Pages", None, p));
    }
    let lists = (0..places.lists).map(|list| {
        let from = places.folders + list * places.per_list();
        let key = if list == 0 { "shelf-rows" } else { "shelf-rows-2" };
        listed(s, key, from..(from + places.per_list()).min(places.folders + places.pages), p).w(places.part(places.lists))
    });
    out.push(row().w_full().gap(GAP).items_start().children(lists));
    out
}

/// The sign of the page while there is nothing on it.
pub fn icon(s: &State) -> &'static str {
    let marks = s.bookmarks();
    match s.library.folder {
        None => "bookmark",
        open if open == bookmarks::reading_list(&marks) => "book-open",
        open if open == bookmarks::top_folder(&marks, browser_core::closed::ARCHIVE_FOLDER) => "archive",
        Some(_) => "folder",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_held_row_goes_among_its_kind_or_into_a_folder_and_the_others_make_way() {
        let places = Places::new(5, 7, 2, 900.0);
        assert_eq!((places.cols, places.per_list()), (4, 4));
        let middle = |i: usize| {
            let [x, y, w, h] = places.rect(i);
            [x + w / 2.0, y + h / 2.0]
        };
        assert_eq!(places.target(6, middle(1)), Some((1, Place::Into)), "a page into a folder");
        assert_eq!(places.target(0, middle(4)), Some((4, Place::Into)), "a folder into another");
        assert_eq!(places.target(0, middle(6)), None, "a folder among pages");
        assert_eq!(places.target(6, middle(6)), None, "where it lay");
        let [x, y, w, _] = places.rect(2);
        assert_eq!(places.target(0, [x + w * 0.9, y + 9.0]), Some((2, Place::After)));
        let [x, y, ..] = places.rect(9);
        assert_eq!(places.target(5, [x + 4.0, y + 4.0]), Some((9, Place::Before)), "the head of the second list");
        // Held over the second list, the first list closes up and the second one's head moves over.
        let target = (9, Place::After);
        assert_eq!(places.aside(6, 5, target), (0.0, -ROW));
        let (x, y) = places.aside(9, 5, target);
        assert!(x < 0.0 && y > 0.0, "{x} {y}");
        assert_eq!((places.aside(10, 5, target), places.aside(3, 5, target)), ((0.0, 0.0), (0.0, 0.0)));
        assert_eq!(Places::new(2, 1, 2, 420.0).cols, 2);
        assert_eq!(Places::new(0, 1, 2, 900.0).rect(0)[2], 900.0 - 2.0 * frame::PAD, "one page has the whole width");
    }
}
