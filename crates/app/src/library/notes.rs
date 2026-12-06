// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use browser_core::notes::{Draft, EMPTY, EXPORT_NAME, INTRO, NO_MATCH, PRIVATE, Sort, markdown, sorted};
use gpui::{
    AnyElement, AppContext, Context, Entity, Focusable, IntoElement, ParentElement, StatefulInteractiveElement, Styled, Subscription, Window, div,
    prelude::FluentBuilder,
};
use shield::ShieldLevel;
use store::{Id, Note};
use ui::controls::{button, empty_state, group, icon_text_button, note, row, row_action, section, segment, segmented, tab_stop, text_lines};
use ui::icon::Icon;
use ui::text_input::{TextInput, TextInputEvent};

use super::LibraryWindow;
use crate::settings::{editor_actions, editor_row, heading, warning};

pub(super) struct Pane {
    title: Entity<TextInput>,
    body: Entity<TextInput>,
    editing: Option<Id>,
    adding: bool,
    error: Option<String>,
    exported: Option<String>,
    _inputs: [Subscription; 2],
}

impl Pane {
    pub(super) fn new(cx: &mut Context<LibraryWindow>) -> Pane {
        let title = cx.new(|cx| TextInput::new("Title", cx).tab_stop());
        let body = cx.new(|cx| TextInput::new("Note", cx).tab_stop());
        let submit = |this: &mut LibraryWindow, _: Entity<TextInput>, event: &TextInputEvent, cx: &mut Context<LibraryWindow>| match event {
            TextInputEvent::Submit => this.save_note(cx),
            TextInputEvent::Cancel => {
                this.clear_note_editor(cx);
                cx.notify();
            }
            _ => {}
        };
        Pane { _inputs: [cx.subscribe(&title, submit), cx.subscribe(&body, submit)], title, body, editing: None, adding: false, error: None, exported: None }
    }
}

impl LibraryWindow {
    fn save_note(&mut self, cx: &mut Context<Self>) {
        let Some(profile) = crate::settings::saved_profile(&self.browser, cx) else { return };
        let pane = &self.notes;
        let draft = Draft { id: pane.editing, title: pane.title.read(cx).text().to_owned(), body: pane.body.read(cx).text().to_owned() };
        match draft.save(&crate::shared::core(cx).disk, profile) {
            Ok(_) => self.clear_note_editor(cx),
            Err(e) => self.notes.error = Some(e),
        }
        cx.notify();
    }

    fn clear_note_editor(&mut self, cx: &mut Context<Self>) {
        self.notes.editing = None;
        self.notes.adding = false;
        self.notes.error = None;
        self.notes.title.update(cx, |i, cx| i.set_text("", cx));
        self.notes.body.update(cx, |i, cx| i.set_text("", cx));
    }

    fn edit_note(&mut self, note: Note, window: &mut Window, cx: &mut Context<Self>) {
        self.notes.title.update(cx, |i, cx| i.set_text(note.title.clone(), cx));
        self.notes.body.update(cx, |i, cx| i.set_text(note.body.clone(), cx));
        window.focus(&self.notes.body.focus_handle(cx));
        self.notes.editing = Some(note.id);
        self.notes.error = None;
        cx.notify();
    }

    fn delete_note(&mut self, profile: Id, id: Id, cx: &mut Context<Self>) {
        if crate::shared::core(cx).disk.delete_note(profile, id).is_ok() && self.notes.editing == Some(id) {
            self.clear_note_editor(cx);
        }
        cx.notify();
    }

    /// Writes every note as one Markdown file where the person picks; nothing leaves this computer.
    fn export_notes(&mut self, notes: Vec<Note>, window: &mut Window, cx: &mut Context<Self>) {
        let dir = engine::downloads::default_folder().unwrap_or_default();
        let path = cx.prompt_for_new_path(&dir, Some(EXPORT_NAME));
        self.holding = true;
        cx.spawn_in(window, async move |this, cx| {
            let picked = path.await;
            let written = match &picked {
                Ok(Ok(Some(path))) => Some((path.clone(), std::fs::write(path, markdown(&notes)))),
                _ => None,
            };
            this.update_in(cx, |this, window, cx| {
                this.holding = false;
                match written {
                    Some((path, Ok(()))) => (this.notes.exported, this.notes.error) = (Some(format!("Saved to {}.", path.display())), None),
                    Some((_, Err(e))) => (this.notes.exported, this.notes.error) = (None, Some(format!("The notes could not be saved: {e}"))),
                    None => {}
                }
                window.activate_window();
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn add_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.clear_note_editor(cx);
        self.notes.adding = true;
        window.focus(&self.notes.title.focus_handle(cx));
        cx.notify();
    }

    pub(super) fn notes_page(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let page = div().px_1p5().child(note(INTRO).pt_1());
        let Some(browser) = self.browser.upgrade() else { return page.into_any_element() };
        let b = browser.read(cx);
        let personal = b.current_profile().filter(|_| !b.model.private());
        let Some(profile) = personal.as_ref().map(|p| p.id) else {
            return page.child(div().pt_4().child(empty_state(Icon::Lock, PRIVATE))).into_any_element();
        };
        let ask = personal.as_ref().is_some_and(|p| p.ai_enabled && p.shield_level != ShieldLevel::Lockdown && !b.model.burner_shown());
        let pane = &self.notes;
        let focused = |input: &Entity<TextInput>| input.focus_handle(cx).is_focused(window);
        let saved = crate::shared::core(cx).disk.notes(profile).unwrap_or_default();
        let sort = Sort::load(&crate::shared::core(cx).disk);
        let shown = sorted(&saved, self.query.read(cx).text(), sort);
        let editing = pane.editing.is_some();
        let open = editing || pane.adding;
        let add = || icon_text_button("note-add", Icon::Plus, "New Note").on_click(cx.listener(|this, _, window, cx| this.add_note(window, cx)));
        let list = if saved.is_empty() {
            empty_state(Icon::Pencil, EMPTY).child(div().pt_1().children((!open).then(add))).into_any_element()
        } else if shown.is_empty() {
            empty_state(Icon::Search, NO_MATCH).into_any_element()
        } else {
            group()
                .children(shown.into_iter().enumerate().map(|(ix, r)| {
                    let (id, edit) = (r.id, saved.iter().find(|n| n.id == r.id).cloned());
                    let question = format!("Delete {}?", r.title);
                    let asked = edit.clone().filter(|_| ask);
                    row(ix == 0)
                        .child(text_lines(r.title, r.preview))
                        .children(asked.map(|note| {
                            row_action(("note-ask", ix), Icon::Sparkles, "Ask Assistant").on_click(cx.listener(move |this, _, window, cx| {
                                let note = note.clone();
                                this.main.update(cx, move |b, window, cx| b.ask_note(&note, window, cx)).ok();
                                this.close(false, window, cx);
                            }))
                        }))
                        .child(row_action(("note-edit", ix), Icon::Pencil, "Edit").on_click(cx.listener(move |this, _, window, cx| {
                            if let Some(note) = edit.clone() {
                                this.edit_note(note, window, cx);
                            }
                        })))
                        .child(row_action(("note-delete", ix), Icon::Trash, "Delete\u{2026}").on_click(cx.listener(move |this, _, window, cx| {
                            this.confirm(&question, Some("The note is removed from this profile."), "Delete", window, cx, move |this, cx| {
                                this.delete_note(profile, id, cx)
                            });
                        })))
                }))
                .into_any_element()
        };
        let order = segmented("notes-order").children(Sort::ALL.into_iter().enumerate().map(|(ix, choice)| {
            tab_stop(segment(("note-sort", ix), choice.name(), choice == sort)).on_click(cx.listener(move |_, _, _, cx| {
                choice.save(&crate::shared::core(cx).disk);
                cx.notify();
            }))
        }));
        let all = saved.clone();
        let export = tab_stop(button("note-export", "Export\u{2026}", false))
            .on_click(cx.listener(move |this, _, window, cx| this.export_notes(all.clone(), window, cx)));
        let actions = div().flex().gap_2().when(!saved.is_empty(), |d| d.child(export)).children((!open && !saved.is_empty()).then(add));
        let mut page = page.child(heading("Your notes", actions));
        if !saved.is_empty() {
            page = page.child(div().pb_2().child(order));
        }
        page = page.child(list).children(pane.exported.clone().map(note));
        if !open {
            return page.into_any_element();
        }
        let actions = editor_actions(
            "note-editor",
            editing,
            Box::new(cx.listener(|this, _, _, cx| {
                this.clear_note_editor(cx);
                cx.notify();
            })),
            Box::new(cx.listener(|this, _, _, cx| this.save_note(cx))),
        );
        page.child(section(if editing { "Edit note" } else { "New note" }))
            .child(group().child(editor_row(true, "Title", &pane.title, focused(&pane.title))).child(editor_row(
                false,
                "Note",
                &pane.body,
                focused(&pane.body),
            )))
            .children(pane.error.clone().map(warning))
            .child(actions)
            .into_any_element()
    }
}
