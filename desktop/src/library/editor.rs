//! The one editor for what the user writes in the library: a note, a snippet or a quick link. Its
//! two fields save when it is left, so closing the library loses nothing; Cancel throws the change
//! away.

use browser_core::{notes, quick_links, snippets};
use rune::{El, Key, KeyEvent, ScrollSpec, TextEdit, TextStyle, Tx, col, el, row, spacer, text, text_input};
use store::Id;

use super::view::pill;
use crate::design::{Palette, radius, size, space, text as type_};
use crate::state::State;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Note,
    Snippet,
    /// A site on the start page; its id is its place in the row.
    Link,
}

pub struct Editor {
    pub kind: Kind,
    id: Option<Id>,
    /// The profile it was opened in, which is where it is saved.
    owner: (bool, Id),
    title: TextEdit,
    body: TextEdit,
    was: (String, String),
    error: Option<String>,
}

#[cfg(test)]
impl Editor {
    pub fn type_in(&mut self, title: &str, body: &str) {
        (self.title, self.body) = (TextEdit::new(title), TextEdit::new(body));
    }
}

const NAME: TextStyle = TextStyle::new(20.0, 600.0);

impl State {
    pub fn edit(&mut self, kind: Kind, id: Option<Id>, title: &str, body: &str) {
        self.leave_editor();
        let Some(owner) = self.model.profile() else { return };
        let (mut name, mut words) = (TextEdit::new(title), TextEdit::new(body));
        // Something new is named first; something kept is changed where its text ends.
        if id.is_none() || kind == Kind::Link {
            name.focused = true;
        } else {
            words.focused = true;
        }
        self.library.editing = Some(Editor { kind, id, owner, title: name, body: words, was: (title.into(), body.into()), error: None });
    }

    /// Saves what the editor holds and closes it; with an error it stays open and says why.
    pub fn save_editor(&mut self) -> bool {
        let Some(e) = &self.library.editing else { return true };
        let (disk, (private, profile)) = (&self.core.disk, e.owner);
        let (title, body) = (e.title.text.to_string(), e.body.text.to_string());
        let saved = match e.kind {
            _ if private => Ok(()),
            Kind::Note => notes::Draft { id: e.id, title, body }.save(disk, profile).map(drop),
            Kind::Snippet => snippets::save(disk, profile, e.id, &title, &body).map(|_| self.core.snippets_changed()),
            Kind::Link => {
                let edit = match e.id {
                    Some(ix) => quick_links::Edit::Replace { ix: ix as usize, title, url: body },
                    None => quick_links::Edit::Add { title, url: body },
                };
                self.core.edit_quick_links(Some(e.owner), edit).map(drop).map_err(str::to_owned)
            }
        };
        let Some(e) = &mut self.library.editing else { return true };
        match saved {
            Ok(()) => self.library.editing = None,
            Err(why) => e.error = Some(why),
        }
        self.library.editing.is_none()
    }

    /// Closes the editor, keeping a changed note or snippet; whether it was open.
    pub fn leave_editor(&mut self) -> bool {
        let Some(e) = &self.library.editing else { return false };
        let now = (e.title.text.as_str(), e.body.text.as_str());
        let changed = now != (e.was.0.as_str(), e.was.1.as_str()) && !(now.0.trim().is_empty() && now.1.trim().is_empty());
        if changed && e.kind != Kind::Link && !self.save_editor() {
            let why = self.library.editing.as_ref().and_then(|e| e.error.clone()).unwrap_or_default();
            self.show_toast(format!("Not saved. {why}"));
        }
        self.library.editing = None;
        true
    }
}

fn field(edit: &TextEdit, second: bool, name: &'static str, hint: &'static str, style: TextStyle, p: &Palette) -> El {
    text_input(edit, style)
        .key(if second { "editor-body" } else { "editor-title" })
        .label(name)
        .w_full()
        .color(p.ink)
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
                s.leave_editor();
                tx.instant();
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

/// A note or snippet, filling the shelf.
pub fn page(e: &Editor, p: &Palette) -> El {
    let snippet = e.kind == Kind::Snippet;
    let title = match e.kind {
        Kind::Snippet => field(&e.title, false, "Name", "name", NAME.lh(28.0), p).max_len(snippets::MAX_SNIPPET_NAME),
        _ => field(&e.title, false, "Title", "Title", NAME.lh(28.0), p).max_len(store::MAX_NOTE_TITLE),
    };
    let hint = if snippet { "Text to insert" } else { "Write something" };
    let body =
        field(&e.body, true, if snippet { "Text" } else { "Note" }, hint, TextStyle::new(14.0, 400.0).lh(22.0), p).return_inserts_newline(true).min_h(240.0);
    let mut out =
        col().w_full().grow(1.0).min_h(0.0).max_w(super::view::WIDTH).px(space::S6 + space::S5).pb(space::S6).gap(space::S4).child(title.single_line());
    if snippet {
        out = out.child(text(snippets::NAME_RULE).font(type_::LABEL).color(p.ink_faint));
    }
    out.child(el().h(1.0).w_full().fill(p.line))
        .child(col().key("editor-scroll").grow(1.0).w_full().min_h(0.0).scroll(ScrollSpec::default()).child(body))
        .child(buttons(e, p))
}

/// A quick link's name and address, in a small card on the start page.
pub fn card(e: &Editor, p: &Palette) -> El {
    let line = |f: El| row().h(32.0).px(space::S4).radius(radius::CONTROL).fill(p.hover).center_y().child(f.single_line());
    col()
        .key("link-card")
        .role("dialog")
        .label(if e.id.is_some() { quick_links::EDIT } else { quick_links::ADD })
        .w(360.0)
        .padding(space::S5)
        .gap(space::S4)
        .radius(radius::FLOAT)
        .fill(p.float)
        .border(1.0, p.line)
        .shadow(6.0, 20.0, p.shadow)
        .transition(crate::menus::pop(rune::Side::Bottom, rune::Align::Center))
        .child(
            row()
                .h(size::ICON)
                .center_y()
                .child(text(if e.id.is_some() { quick_links::EDIT } else { quick_links::ADD }).font(type_::STRONG).color(p.ink))
                .child(spacer()),
        )
        .child(line(field(&e.title, false, quick_links::NAME, quick_links::NAME, type_::BODY.lh(18.0), p)))
        .child(line(field(&e.body, true, quick_links::URL, "example.com", type_::BODY.lh(18.0), p)))
        .child(buttons(e, p))
}
