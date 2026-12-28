// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The notes as a notebook: the list on the left and the open note on paper beside it. A narrow
//! page shows one of the two.

use browser_core::{notes, pages};
use rune::{Color, El, GrowthSpec, ScrollSpec, TextStyle, Tx, col, el, row, text};

use super::editor::{self, Editor, Kind};
use super::view::{self, row_tool, search};
use super::{Row, Shelf, entries, frame};
use crate::design::{Palette, space, text as type_};
use crate::icons::glyph;
use crate::menus::shared::opens_here;
use crate::reader::SERIF;
use crate::state::State;

/// From this width of the page on, the list and a note lie beside each other.
const BOTH: f32 = 700.0;
const LIST: f32 = 286.0;
const ITEM: f32 = 64.0;
const CORNER: f32 = 28.0;
const NAME: TextStyle = TextStyle::new(14.0, 600.0);
const HEAD: TextStyle = TextStyle::new(36.0, 700.0).lh(44.0).tracking(-0.6).family(SERIF);
const WORDS: TextStyle = TextStyle::new(18.0, 400.0).lh(31.0).family(SERIF);
/// The mark where one types, in Tarn's own themes.
const CARET: u32 = 0xb8860bff;

impl State {
    fn one_pane(&self) -> bool {
        self.page_room() < BOTH
    }

    /// Whether the open note stays beside the list once it is saved.
    pub(super) fn shows_both(&self) -> bool {
        self.library.shelf == Some(Shelf::Notes) && !self.one_pane()
    }

    /// Whether the page is the notebook, rather than empty or closed to a private space.
    pub fn shows_notebook(&self) -> bool {
        let empty = matches!(&self.library.rows[..], [Row::Note(_)]) && self.library.query.text.trim().is_empty();
        self.library.shelf == Some(Shelf::Notes) && self.saved_profile().is_some() && (!empty || self.open_note().is_some())
    }

    pub fn open_note(&self) -> Option<&Editor> {
        self.library.editing.as_ref().filter(|e| e.kind == Kind::Note)
    }

    /// Lays a note beside the list while none is open there: the one open last, else the first. The
    /// keyboard stays where it is.
    pub fn keep_note_open(&mut self) -> bool {
        if self.library.shelf != Some(Shelf::Notes) || self.library.editing.is_some() || self.one_pane() {
            return false;
        }
        let listed = |id: i64| self.library.rows.iter().any(|r| matches!(r, Row::Entry { id: row, .. } if *row == id));
        let first = || self.library.rows.iter().find_map(|r| if let Row::Entry { id, .. } = r { Some(*id) } else { None });
        let Some(id) = self.library.note.filter(|id| listed(*id)).or_else(first) else { return false };
        let searching = self.library.query.focused;
        self.open_entry(id);
        self.library.query.focused = searching;
        if let Some(e) = &mut self.library.editing {
            e.unfocus();
        }
        self.library.editing.is_some()
    }
}

fn list(s: &State, p: &Palette) -> El {
    let sort = notes::Sort::load(&s.core.disk).name();
    let new = frame::round_button(s, "new-entry", "square-pen", "New Note", p, |s, tx| {
        s.new_entry(Shelf::Notes);
        tx.instant();
    });
    let head = row().w_full().pl(14.0).pr(space::S1).mb(14.0).center_y();
    let head = head.child(text("Notes").font(frame::TITLE.lh(33.0)).color(p.ink).role("heading").grow(1.0)).child(new);
    let sort_by = row()
        .key("sort-notes")
        .role("button")
        .label(format!("Sorted by {sort}"))
        .focusable(true)
        .h(32.0)
        .px(14.0)
        .gap(5.0)
        .radius(16.0)
        .center_y()
        .hover_fill(p.hover)
        .on_press(|s: &mut State| s.flip_note_sort())
        .child(text(sort).font(type_::NOTE).color(p.ink_muted))
        .child(glyph("chevrons-up-down", 13.0, p.ink_muted));
    let ink = *p;
    let below = match &s.library.rows[..] {
        [Row::Note(none)] => text(none.clone()).font(type_::BODY).color(p.ink_muted).wrap(),
        _ => text(notes::INTRO).font(type_::NOTE.lh(17.0)).color(p.ink_muted).wrap(),
    };
    let count = s.library.rows.iter().filter(|r| matches!(r, Row::Entry { .. })).count();
    let rows = col().key("shelf-rows").w_full().growth(GrowthSpec::default()).virtual_rows(
        count,
        ITEM,
        |s: &State, i| view::row_key(s, i).into(),
        move |s: &State, i| item(s, i, &ink),
    );
    let scroll = col().key("shelf-list-Notes").grow(1.0).w_full().min_h(0.0).scroll(ScrollSpec::default());
    let list = col().key("notes-list").h_full().min_h(0.0).pt(14.0).pl(if s.one_pane() { space::S6 } else { frame::SIDE - 14.0 }).pr(space::S5);
    let list = if s.one_pane() { list.grow(1.0).min_w(0.0) } else { list.w(LIST) };
    list.child(head)
        .child(row().w_full().mb(space::S3).child(search(s, Shelf::Notes, p).grow(1.0)))
        .child(row().w_full().child(sort_by))
        .child(scroll.child(rows).child(col().w_full().px(14.0).pt(space::S5).pb(space::S7).child(below)))
}

fn item(s: &State, i: usize, p: &Palette) -> El {
    let Some(Row::Entry { id, title, detail, .. }) = s.library.rows.get(i) else { return el() };
    let (id, key) = (*id, format!("entry-{id}"));
    let open = s.open_note().is_some_and(|e| e.id == Some(id));
    let anchor = format!("{key}-row");
    let more_at = anchor.clone();
    let more = row_tool(format!("{key}-more"), "ellipsis", "Options", p, move |s, tx| entries::menu(s, id, more_at.clone(), tx));
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(space::S1)
        .child(text(title.clone()).font(NAME.lh(18.0)).color(p.ink).truncate())
        .child(text(detail.clone()).font(type_::NOTE.lh(17.0)).color(p.ink_muted).truncate());
    let r = row()
        .key(anchor.clone())
        .role("listitem")
        .label(title.clone())
        .a11y_selected(open)
        .focusable(true)
        .hover_group()
        .w_full()
        .h(ITEM - 2.0)
        .pl(14.0)
        .pr(space::S4)
        .radius(16.0)
        .center_y();
    let r = match s.notebook_colours() {
        Some([_, _, picked]) if open => r.fill(picked),
        _ if open || s.library.picked == Some(i) => r.fill(p.press),
        _ => r.hover_fill(p.hover),
    };
    let r = r
        .on_press(move |s: &mut State, tx: &mut Tx| {
            s.open_entry(id);
            tx.instant();
        })
        .child(words)
        .child(row().group_opacity(0.0, 1.0).child(more));
    let r = opens_here(s, r, &anchor, move |s, at, tx| entries::menu(s, id, at, tx));
    col().w_full().h(ITEM).child(r)
}

impl State {
    /// The paper, its edge and the open note's row; none in High Contrast.
    fn notebook_colours(&self) -> Option<[Color; 3]> {
        let dark = self.drawn_dark.get();
        let shown = self.shown_theme(dark);
        pages::notebook(&shown.active.parsed.tokens, !dark, shown.plain).map(|c| c.map(Color::srgba))
    }
}

fn paper(s: &State, e: &Editor, p: &Palette) -> El {
    let own = s.shown_theme(s.drawn_dark.get()).plain;
    let changed = e.changed();
    let said = match e.updated {
        _ if changed => "Not saved yet".to_owned(),
        Some(at) => format!("Edited {}", browser_core::library::ago(&s.core.disk, at, crate::state::now()).to_lowercase()),
        None => "New note".to_owned(),
    };
    let said = e.error.clone().map_or_else(|| text(said).color(p.ink_muted), |why| text(why).color(p.danger));
    let back = s.one_pane().then(|| frame::back("all-notes", "Notes".into(), "Back to all notes", p, |s, tx| s.back_to_row(tx)));
    let cancel = changed.then(|| {
        frame::button(s, "editor-cancel", None, "Cancel", p, |s, tx| {
            s.library.editing = None;
            s.keep_note_open();
            tx.instant();
        })
    });
    let bar = row()
        .w_full()
        .gap(space::S4)
        .center_y()
        .child(said.font(type_::BODY).wrap().grow(1.0).shrink().min_w(0.0))
        .children(cancel)
        .child(frame::button(s, "export-notes", None, "Export…", p, |s, tx| s.export_notes(tx)).label("Export all notes"))
        .child(frame::main_button(s, "editor-save", None, "Save", |s, tx| {
            s.save_editor();
            tx.instant();
        }));
    let caret = |field: El| if own { field.caret_color(Color::srgba(CARET)) } else { field };
    let title = caret(editor::field(&e.title, false, "Title", "Title", HEAD, p)).max_len(store::MAX_NOTE_TITLE).single_line();
    let words = caret(editor::field(&e.body, true, "Note", "Write something", WORDS, p)).return_inserts_newline(true).min_h(240.0);
    let heading = row().w_full().pt(20.0).pb(14.0).child(crate::views::prose(s, title));
    let heading = if e.title.focused { heading } else { heading.clip_fade_x_edges(0.0, space::S7) };
    let scroll =
        col().key("editor-scroll").grow(1.0).w_full().min_h(0.0).scroll(ScrollSpec::default()).child(heading).child(crate::views::prose(s, words)).child(
            el().key("note-below").a11y_hidden().grow(1.0).w_full().min_h(space::S7).on_press(|s: &mut State| {
                if let Some(e) = &mut s.library.editing {
                    (e.title.focused, e.body.focused) = (false, true);
                }
            }),
        );
    let sheet = el().a11y_hidden().pin(Some(0.0), Some(0.0), Some(0.0), Some(-CORNER)).radius(CORNER);
    let sheet = match s.notebook_colours() {
        Some([fill, edge, _]) => sheet.fill(fill).border(0.5, edge).shadow(10.0, 40.0, Color::srgba(0x3a2c101f)),
        None => sheet.fill(p.card).border(1.0, p.line),
    };
    let side = if s.one_pane() { space::S7 } else { 58.0 };
    let inner = col().w_full().h_full().min_h(0.0).px(side).pt(26.0).children(back).child(bar).child(scroll);
    let edge = if s.one_pane() { space::S6 } else { frame::SIDE };
    col()
        .key("notes-open")
        .grow(1.0)
        .h_full()
        .min_w(0.0)
        .min_h(0.0)
        .pt(space::S4)
        .pr(edge)
        .pl(if s.one_pane() { space::S6 } else { space::S3 })
        .child(col().key("note-paper").grow(1.0).w_full().min_h(0.0).child(sheet).child(inner))
}

pub fn page(s: &State, p: &Palette) -> El {
    let note = s.open_note().map(|e| paper(s, e, p));
    let body = row().grow(1.0).w_full().max_w(frame::WIDTH).min_h(0.0).pt(frame::TOP + space::S6).items_stretch();
    let body = match note {
        Some(note) if s.one_pane() => body.child(note),
        note => body.child(list(s, p)).children(note),
    };
    frame::shell(s, Shelf::Notes, col().grow(1.0).w_full().min_h(0.0).items_center().child(body))
}
