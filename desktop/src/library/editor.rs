// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The one editor for what the user writes in the library: a note, a snippet or a quick link. Its
//! two fields save when it is left, so closing the library loses nothing; Cancel throws the change
//! away.

use browser_core::{notes, quick_links, snippets};
use rune::{El, Key, KeyEvent, ScrollSpec, TextEdit, TextStyle, Tx, col, el, row, text, text_input};
use store::Id;

use super::view::pill;
use crate::design::{Palette, radius, space, text as type_};
use crate::state::State;
use crate::views::prose;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Note,
    Snippet,
    /// A site on the start page; its id is its place in the row.
    Link,
}

pub struct Editor {
    pub kind: Kind,
    pub id: Option<Id>,
    /// The profile it was opened in, which is where it is saved.
    owner: (bool, Id),
    pub(super) title: TextEdit,
    pub(super) body: TextEdit,
    was: (String, String),
    pub(super) error: Option<String>,
    /// When what it opened was saved last.
    pub(super) updated: Option<i64>,
}

impl Editor {
    /// Whether it holds something other than what was saved.
    pub(super) fn changed(&self) -> bool {
        let now = (self.title.text.as_str(), self.body.text.as_str());
        now != (self.was.0.as_str(), self.was.1.as_str()) && !(now.0.trim().is_empty() && now.1.trim().is_empty())
    }

    pub(super) fn unfocus(&mut self) {
        (self.title.focused, self.body.focused) = (false, false);
    }
}

#[cfg(test)]
impl Editor {
    pub fn texts(&self) -> (&str, &str) {
        (&self.title.text, &self.body.text)
    }

    pub fn type_in(&mut self, title: &str, body: &str) {
        (self.title, self.body) = (TextEdit::new(title), TextEdit::new(body));
    }
}

const NAME: TextStyle = TextStyle::new(20.0, 600.0);
const CARD_NAME: TextStyle = TextStyle::new(15.0, 600.0);

impl State {
    pub fn edit(&mut self, kind: Kind, id: Option<Id>, title: &str, body: &str) {
        self.leave_editor();
        let Some(owner) = self.model.profile() else { return };
        let (mut name, mut words) = (TextEdit::new(title), TextEdit::new(body));
        self.library.query.focused = false;
        // Something new is named first; something kept is changed where its text ends.
        if id.is_none() || kind == Kind::Link {
            name.focused = true;
        } else {
            words.focused = true;
        }
        self.library.editing = Some(Editor { kind, id, owner, title: name, body: words, was: (title.into(), body.into()), error: None, updated: None });
    }

    /// Saves the open note if it was changed, and leaves it open.
    pub fn keep_note(&mut self) {
        if self.open_note().is_some_and(Editor::changed) {
            self.save_editor();
        }
    }

    /// Saves what the editor holds and closes it, a note only where the list is out of sight; with an
    /// error it stays open and says why.
    pub fn save_editor(&mut self) -> bool {
        let Some(e) = &self.library.editing else { return true };
        let (disk, (private, profile)) = (&self.core.disk, e.owner);
        let (title, body) = (e.title.text.to_string(), e.body.text.to_string());
        let mut note = None;
        let saved = match e.kind {
            _ if private => Ok(()),
            Kind::Note => {
                let was = (title.clone(), body.clone());
                notes::Draft { id: e.id, title, body }.save(disk, profile).map(|n| note = Some((n, was)))
            }
            Kind::Snippet => snippets::save(disk, profile, e.id, &title, &body).map(|_| self.core.snippets_changed()),
            Kind::Link => {
                let edit = match e.id {
                    Some(ix) => quick_links::Edit::Replace { ix: ix as usize, title, url: body },
                    None => quick_links::Edit::Add { title, url: body },
                };
                self.core.edit_quick_links(Some(e.owner), edit).map(drop).map_err(str::to_owned)
            }
        };
        let stays = self.shows_both();
        let Some(e) = &mut self.library.editing else { return true };
        match (saved, note) {
            (Err(why), _) => {
                e.error = Some(why);
                return false;
            }
            (Ok(()), Some((note, was))) if stays => {
                (e.id, e.updated, e.was, e.error) = (Some(note.id), Some(note.updated), was, None);
                self.library.note = Some(note.id);
            }
            _ => self.library.editing = None,
        }
        true
    }

    /// Closes the editor, keeping a changed note or snippet; whether it was open.
    pub fn leave_editor(&mut self) -> bool {
        let Some(e) = &self.library.editing else { return false };
        if e.changed() && e.kind != Kind::Link && !self.save_editor() {
            let why = self.library.editing.as_ref().and_then(|e| e.error.clone()).unwrap_or_default();
            self.show_toast(format!("Not saved. {why}"));
        }
        self.library.editing = None;
        true
    }

    /// The same for a key or button in the editor: the keyboard goes on to the entry's row.
    pub(super) fn back_to_row(&mut self, tx: &mut Tx) {
        let row = self.library.editing.as_ref().and_then(|e| e.id).map_or("new-entry".into(), |id| format!("entry-{id}-row"));
        self.leave_editor();
        self.library.query.focused = false;
        tx.focus(row, tx.focus_visible());
        tx.instant();
    }
}

pub(super) fn field(edit: &TextEdit, second: bool, name: &'static str, hint: &'static str, style: TextStyle, p: &Palette) -> El {
    text_input(edit, style)
        .key(if second { "editor-body" } else { "editor-title" })
        .label(name)
        .w_full()
        .color(p.ink)
        .caret_color(p.accent)
        .placeholder(hint, p.ink_faint)
        .on_edit(rune::edit_access(move |s: &mut State| {
            // A field is only drawn while the editor is open; an edit that arrives late goes nowhere.
            let library = &mut s.library;
            match &mut library.editing {
                Some(e) => {
                    if second {
                        &mut e.body
                    } else {
                        &mut e.title
                    }
                }
                None => &mut library.nowhere,
            }
        }))
        .on_input_change(|s: &mut State, _| {
            if let Some(e) = &mut s.library.editing {
                e.error = None;
            }
        })
        .on_input_key(|s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
            let escape = ev.key == Key::Escape;
            if escape {
                s.back_to_row(tx);
            }
            escape
        })
        .on_submit(|s: &mut State, tx: &mut Tx| {
            s.save_editor();
            tx.instant();
        })
}

fn buttons(e: &Editor, p: &Palette) -> El {
    row()
        .gap(space::S2)
        .center_y()
        .child(text(e.error.clone().unwrap_or_default()).font(type_::LABEL).color(p.danger).wrap().grow(1.0).shrink().min_w(0.0))
        .child(pill("editor-cancel", "Cancel", false, p, |s, tx| {
            s.library.editing = None;
            tx.instant();
        }))
        .child(pill("editor-save", "Save", true, p, |s, tx| {
            s.save_editor();
            tx.instant();
        }))
}

/// A snippet, filling the shelf.
pub fn page(s: &State, e: &Editor, p: &Palette) -> El {
    let title = field(&e.title, false, "Name", "name", NAME.lh(28.0), p).max_len(snippets::MAX_SNIPPET_NAME);
    let body = field(&e.body, true, "Text", "Text to insert", TextStyle::new(14.0, 400.0).lh(22.0), p).return_inserts_newline(true).min_h(240.0);
    let out = col().w_full().grow(1.0).min_h(0.0).max_w(super::view::WIDTH).px(space::S6 + space::S5).pb(space::S6).gap(space::S4);
    let out = out.child(title.single_line()).child(text(snippets::NAME_RULE).font(type_::LABEL).color(p.ink_faint));
    out.child(el().h(1.0).w_full().fill(p.line))
        .child(col().key("editor-scroll").grow(1.0).w_full().min_h(0.0).scroll(ScrollSpec::default()).child(prose(s, body)))
        .child(buttons(e, p))
}

/// A quick link's name and address, in a small card of glass on the start page.
pub fn card(s: &State, e: &Editor, p: &Palette) -> El {
    let what = if e.id.is_some() { quick_links::EDIT } else { quick_links::ADD };
    let address = e.body.text.trim();
    let host = quick_links::parse_url(address).ok().and_then(|u| u.host_str().map(str::to_owned)).unwrap_or_default();
    let (icon, name) = (super::view::mark_icon(s, address, "link", p), e.title.text.trim());
    let line = |label: &'static str, f: El| {
        row().h(40.0).px(space::S5).center_y().child(text(label).font(type_::BODY).color(p.ink_muted).w(50.0)).child(f.single_line().grow(1.0).min_w(0.0))
    };
    let head = row()
        .gap(space::S5)
        .px(space::S1)
        .center_y()
        .child(el().size(44.0, 44.0).radius(radius::card()).fill(p.tile).border(0.5, p.line).center().child(icon))
        .child(
            col()
                .min_w(0.0)
                .shrink()
                .child(text(if name.is_empty() { what.to_owned() } else { name.to_owned() }).font(CARD_NAME).color(p.ink).truncate())
                .children((!host.is_empty()).then(|| text(host).font(type_::LABEL).color(p.ink_muted).truncate())),
        );
    let fields = col()
        .w_full()
        .child(line(quick_links::NAME, field(&e.title, false, quick_links::NAME, quick_links::NAME, type_::BODY.lh(18.0), p)))
        .child(el().h(1.0).w_full().fill(p.line))
        .child(line(quick_links::URL, field(&e.body, true, quick_links::URL, "example.com", type_::BODY.lh(18.0), p)));
    let button = |key: &'static str, label: &'static str, ink| {
        row()
            .key(key)
            .role("button")
            .label(label)
            .focusable(true)
            .h(36.0)
            .grow(1.0)
            .flex_basis(0.0)
            .radius(18.0)
            .center()
            .child(text(label).font(type_::STRONG).color(ink))
    };
    let cancel = s.lens(button("editor-cancel", "Cancel", p.ink), true, p).hover_fill(p.press).on_press(|s: &mut State, tx: &mut Tx| {
        s.library.editing = None;
        tx.animated();
    });
    let save = button("editor-save", if e.id.is_some() { "Save" } else { "Add" }, p.card).fill(p.accent).on_press(|s: &mut State, tx: &mut Tx| {
        s.save_editor();
        tx.animated();
    });
    col()
        .key("link-card")
        .role("dialog")
        .on_key_preview(crate::views::tab_in_card)
        .label(what)
        .w_full()
        .padding(space::S6)
        .gap(14.0)
        .child(head)
        .child(s.lens(fields.radius(radius::row()), false, p))
        .children(e.error.clone().map(|why| text(why).font(type_::LABEL).color(p.danger).wrap()))
        .child(row().gap(9.0).child(cancel).child(save))
}
