//! The easels as a wall of boards, the one used last the largest. Each shows its newest notes and
//! clips the way they lie on it.

use std::collections::HashMap;

use browser_core::easel::{self as core_easel, Faced};
use rune::{El, Pixels, TextStyle, Tx, col, el, row, text};
use store::{EaselItem, EaselItemKind, Id};

use super::view::{acts, rename_field, search, tool};
use super::{Row, Shelf, Stamp, entries, frame};
use crate::design::{Palette, space};
use crate::menus::shared::opens_here;
use crate::state::State;

/// The widest the wall gets, with its margins.
const WIDTH: f32 = 1180.0;
const GAP: f32 = 26.0;
const TALL: f32 = 560.0;
const RADIUS: f32 = 26.0;
/// What the largest board has of the width beside the others.
const LARGEST: f32 = 1.72 / 2.72;
const NAME: f32 = 34.0;
const INSET: f32 = 14.0;

/// The easels' items and pictures, kept in memory while the wall shows.
#[derive(Default)]
pub struct Wall {
    read: Option<Stamp>,
    items: HashMap<Id, Vec<EaselItem>>,
    /// `None` for one that could not be read.
    pictures: HashMap<Id, Option<Pixels>>,
}

impl State {
    /// Reads the easels the wall shows, and one picture of a clip at a time; true when there is
    /// something new to draw. An easel opened meanwhile may change, so the wall forgets them.
    pub(super) fn poll_wall(&mut self) -> bool {
        let shown = self.library.shelf == Some(Shelf::Easels) && self.library.easel.is_none();
        let Some(profile) = self.saved_profile().filter(|_| shown) else {
            self.library.wall = Wall::default();
            return false;
        };
        let ids: Vec<Id> = self.library.rows.iter().filter_map(|r| if let Row::Entry { id, .. } = r { Some(*id) } else { None }).collect();
        let (disk, wall) = (&self.core.disk, &mut self.library.wall);
        let mut came = false;
        if wall.read != self.library.stamp {
            wall.read = self.library.stamp.clone();
            wall.items = ids.iter().map(|id| (*id, disk.easel_items(profile, *id).unwrap_or_default())).collect();
            came = true;
        }
        for (ix, id) in ids.iter().enumerate() {
            let most = if ix == 0 { core_easel::FIRST_FACE } else { core_easel::FACE };
            let items = wall.items.get(id).map_or(&[][..], Vec::as_slice);
            let faces = &items[items.len().saturating_sub(most)..];
            let Some(next) = faces.iter().find(|i| i.kind == EaselItemKind::Clip && !wall.pictures.contains_key(&i.id)).map(|i| i.id) else { continue };
            let picture = disk.easel_image(profile, next).ok().flatten().and_then(|png| rune::image::png_rgba_bytes(&png)).map(|(w, h, rgba)| {
                let half = core_easel::halved((w, h), &rgba).filter(|_| ix > 0);
                half.map_or_else(|| Pixels::from_rgba(w, h, rgba), |((w, h), rgba)| Pixels::from_rgba(w, h, rgba))
            });
            wall.pictures.insert(next, picture);
            return true;
        }
        came
    }
}

fn faced(s: &State, f: &Faced, i: &EaselItem, scale: f32, p: &Palette) -> El {
    let (x, y, w, h) = f.frame;
    let sheet = el().key(format!("face-{}", i.id)).absolute(x, y).size(w, h).rotate(f.turn.to_radians());
    if i.kind == EaselItemKind::Note {
        let [paper, ink] = super::easel::paper(s);
        let words = text(i.text.clone())
            .key(format!("face-{}-words", i.id))
            .font(TextStyle::new((15.0 * scale).max(6.0), 400.0).lh((21.0 * scale).max(8.0)))
            .color(ink)
            .wrap_anywhere();
        // The words are clipped, not the turned sheet: clipping that dents its edges.
        let words = col().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).clip_rounded(14.0 * scale).padding(16.0 * scale).child(words);
        return sheet.radius(14.0 * scale).fill(paper).shadow(2.0, 8.0, p.lift).child(words);
    }
    let sheet = sheet.radius(14.0).clip_rounded(14.0).fill(p.hover).shadow(8.0, 24.0, p.shadow);
    match s.library.wall.pictures.get(&i.id).and_then(Option::as_ref) {
        Some(px) => sheet.child(el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).pixels_fit(px, rune::SurfaceFit::Fill)),
        None => sheet,
    }
}

fn board(s: &State, ix: usize, (w, h): (f32, f32), p: &Palette) -> Option<El> {
    let Row::Entry { id, title, detail, .. } = s.library.rows.get(ix)? else { return None };
    let (id, anchor) = (*id, format!("entry-{id}-row"));
    let picked = s.library.picked == Some(ix);
    let [fill, edge] = super::easel::card(s);
    let items = s.library.wall.items.get(&id).map_or(&[][..], Vec::as_slice);
    let most = if ix == 0 { core_easel::FIRST_FACE } else { core_easel::FACE };
    let (scale, faces) = core_easel::face(items, (w - 2.0 * GAP, h - 2.0 * GAP - NAME), most);
    let faces = el().absolute(GAP, GAP).a11y_hidden().children(faces.iter().map(|f| faced(s, f, &items[f.item], scale, p)));
    let name = if s.library.renaming.as_ref().is_some_and(|(r, _)| *r == id) {
        rename_field(s, p).max_w(320.0).fill(p.float)
    } else {
        let name = text(title.clone()).font(TextStyle::new(14.0, 600.0)).color(p.ink).truncate().shrink().min_w(0.0);
        let when = text(detail.clone()).font(TextStyle::new(12.5, 400.0)).color(p.ink_muted);
        row().h(NAME).px(15.0).gap(7.0).center_y().radius(NAME / 2.0).fill(p.float).shadow(2.0, 10.0, p.lift).child(name).child(when)
    };
    let more = tool(format!("entry-{id}-more"), "ellipsis", "Options", p, move |s, tx| entries::menu(s, id, format!("entry-{id}-more"), tx));
    let more = el().pin(None, Some(INSET), Some(INSET), None).radius(12.0).fill(p.float).shadow(2.0, 10.0, p.lift).group_opacity(0.0, 1.0).child(more);
    let b = el().key(anchor.clone()).role("button").label(format!("{title}, {detail}")).focusable(true).hover_group().size(w, h);
    // The board itself is not clipped, which would take its focus ring away.
    let faces = el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).clip_rounded(RADIUS).child(faces);
    let b = b.radius(RADIUS).fill(fill).border(if picked { 2.5 } else { 1.0 }, if picked { p.accent } else { edge });
    let b = b.shadow(12.0, 40.0, p.shadow).hover_scale(1.008).on_press(move |s: &mut State, tx: &mut Tx| {
        s.open_entry(id);
        tx.instant();
    });
    let b = opens_here(s, b, &anchor, move |s, at, tx| entries::menu(s, id, at, tx));
    let foot = row().pin(Some(INSET), None, Some(INSET), Some(INSET)).child(name.key(format!("entry-{id}-name")).shrink().min_w(0.0));
    Some(el().key(format!("entry-{id}")).child(b.child(faces).child(foot).child(more)))
}

/// The boards in their places: the largest with two beside it, then rows of three; one below the
/// other in a narrow window.
fn boards(s: &State, p: &Palette) -> El {
    let count = s.library.rows.len();
    let narrow = s.narrow_page();
    let room = s.page_room().min(WIDTH) - 2.0 * if narrow { space::S6 } else { frame::SIDE };
    let all = col().key("easel-wall").w_full().gap(GAP);
    if narrow {
        return all.children((0..count).filter_map(|ix| board(s, ix, (room, if ix == 0 { 320.0 } else { 240.0 }), p)));
    }
    let large = (room - GAP) * LARGEST;
    let beside = col().gap(GAP).children((1..count.min(3)).filter_map(|ix| board(s, ix, (room - GAP - large, (TALL - GAP) / 2.0), p)));
    let top = row().gap(GAP).children(board(s, 0, (if count == 1 { room } else { large }, TALL), p)).child(beside);
    let third = (room - 2.0 * GAP) / 3.0;
    let rest = (3..count).step_by(3).map(|at| row().gap(GAP).children((at..(at + 3).min(count)).filter_map(|ix| board(s, ix, (third, third * 0.75), p))));
    all.child(top).children(rest)
}

pub fn page(s: &State, p: &Palette) -> El {
    let private = s.model.private();
    let mut beside = acts(s, Shelf::Easels, p);
    beside.insert(0, search(s, Shelf::Easels, p));
    let note = matches!(s.library.rows[..], [Row::Note(_)]);
    let fresh = note && s.library.query.text.trim().is_empty() && !private;
    let says = if private { Some(core_easel::PRIVATE) } else { fresh.then_some("Boards for notes and clips of pages") };
    let head = frame::head(s, Shelf::Easels.label(), says.map(str::to_owned), None, beside, p);
    let body = match &s.library.rows[..] {
        [Row::Note(note)] => {
            let icon = if fresh || private { Shelf::Easels.icon() } else { "search" };
            frame::empty(s, icon, note.trim_end_matches('.'), fresh.then_some(core_easel::INTRO), p)
        }
        _ => boards(s, p),
    };
    frame::page(s, Shelf::Easels, WIDTH, vec![head, body])
}
