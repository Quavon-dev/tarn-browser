// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashSet;

use browser_core::bookmarks;
use gpui::{AnyElement, Entity, Focusable, KeyDownEvent, Subscription, Window, div, prelude::*, px, relative};
use store::Id;
use ui::{
    controls::{button, field, raised_surface},
    text_input::{TextInput, TextInputEvent},
    theme::{Elevation, Theme},
};

use crate::browser::{
    Browser,
    context::{BarAction, bar_label},
};

#[derive(Default)]
pub(crate) struct State {
    pub editor: Option<Editor>,
    pub clipboard: Option<bookmarks::Clip>,
    pub strip: gpui::ScrollHandle,
}

pub(crate) struct Editor {
    profile: (bool, Id),
    seen: Option<bookmarks::Seen>,
    parent: Option<bookmarks::Seen>,
    name: Entity<TextInput>,
    url: Option<Entity<TextInput>>,
    _events: Vec<Subscription>,
    error: Option<&'static str>,
}

/// Tab and Shift+Tab leave a text field, which the window's own handler does not do.
pub(crate) fn tab_moves(event: &KeyDownEvent, window: &mut Window, cx: &mut gpui::App) {
    let m = event.keystroke.modifiers;
    if event.keystroke.key == "tab" && !(m.control || m.platform || m.alt || m.function) {
        if m.shift {
            window.focus_prev()
        } else {
            window.focus_next()
        }
        cx.stop_propagation();
    }
}

impl Browser {
    pub(crate) fn edit_bar(&mut self, id: Option<Id>, parent: Option<Id>, folder: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(profile) = self.model.profile() else { return };
        let (name, url) = if let Some(id) = id {
            let Some(m) = self.bookmarks.iter().find(|m| m.id == id) else { return };
            (m.title.clone(), m.url.clone())
        } else if folder {
            (bookmarks::NEW_FOLDER.to_owned(), None)
        } else {
            let (title, url) = self.bookmark_target(None).unwrap_or_default();
            (title, Some(url))
        };
        let seen_of = |id: Option<Id>| id.and_then(|id| self.bookmarks.iter().find(|m| m.id == id)).map(bookmarks::Seen::of);
        let (seen, parent_seen) = (seen_of(id), seen_of(parent));
        if parent.is_some() && parent_seen.is_none() {
            return;
        }
        if self.manager.is_none() {
            self.close_command(w, cx);
        }
        let mut events = vec![];
        let mut input = |label, value: String| {
            let entry = cx.new(|cx| {
                let mut t = TextInput::new(label, cx).tab_stop();
                t.set_text(value, cx);
                t.select_all_from_start(cx);
                t
            });
            events.push(cx.subscribe_in(&entry, w, |b, _, ev, w, cx| match ev {
                TextInputEvent::Submit => b.save_bar(w, cx),
                TextInputEvent::Cancel => b.close_editor(w, cx),
                _ => {}
            }));
            entry
        };
        let name = input("Name", name);
        let url = url.map(|s| input("URL", s));
        for view in self.views.values() {
            view.set_visible(false);
        }
        if let Some(host) = &self.host {
            host.focus();
        }
        w.focus(&name.focus_handle(cx));
        events.push(cx.on_focus_lost(w, |b, w, cx| {
            if let Some(e) = &b.bar.editor {
                w.focus(&e.name.focus_handle(cx));
            }
        }));
        self.bar.editor = Some(Editor { profile, seen, parent: parent_seen, name, url, _events: events, error: None });
        cx.notify();
    }

    pub(crate) fn close_editor(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.bar.editor.take().is_none() {
            return;
        }
        self.reveal_page(w, cx);
        self.prepare_prompt(w, cx);
        if let Some(m) = &self.manager {
            w.focus(&m.list);
        }
    }

    fn save_bar(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(e) = &self.bar.editor else { return };
        if Some(e.profile) != self.model.profile() {
            return;
        }
        let title = e.name.read(cx).text().trim().to_owned();
        let url = e.url.as_ref().map(|u| u.read(cx).text().trim().to_owned());
        let old = self.bookmarks.iter().find(|m| Some(bookmarks::Seen::of(m)) == e.seen).and_then(|m| m.url.as_deref());
        let store = self.store(e.profile.0);
        let error = if url.as_deref().is_some_and(|u| !bookmarks::accepts_url(u, old)) {
            Some("Enter a full web address, starting with http:// or https://.")
        } else if title.is_empty() && url.is_none() {
            Some("Enter a name.")
        } else if bookmarks::save(store, e.profile.1, e.seen, e.parent, &title, url.as_deref(), browser_core::now()).is_err() {
            Some("This bookmark or its folder no longer exists.")
        } else {
            None
        };
        if let Some(e) = &mut self.bar.editor {
            e.error = error;
        }
        if error.is_none() {
            self.reload_bookmarks(cx);
            self.close_editor(w, cx);
        }
        cx.notify();
    }

    pub(crate) fn open_marks(&mut self, urls: Vec<url::Url>, how: BarAction, group: String, w: &mut Window, cx: &mut Context<Self>) {
        let total = urls.len();
        let (urls, ask) = bookmarks::opening(urls);
        if !ask {
            return self.open_now(urls, how, group, w, cx);
        }
        let Some(profile) = self.model.profile() else { return };
        let message = if total > urls.len() { format!("Open the first {} of {total} bookmarks?", urls.len()) } else { format!("Open {total} bookmarks?") };
        self.confirm(&message, "Open", w, cx, move |b, w, cx| {
            if b.model.profile() == Some(profile) {
                b.open_now(urls, how, group, w, cx);
            }
        });
    }

    fn open_now(&mut self, urls: Vec<url::Url>, how: BarAction, group: String, w: &mut Window, cx: &mut Context<Self>) {
        let Some(profile) = self.model.profile() else { return };
        if urls.is_empty() {
            return;
        }
        if matches!(how, BarAction::Window | BarAction::Private) {
            let private = profile.0 || matches!(how, BarAction::Private);
            let start = match self.model.current_space() {
                _ if private => crate::browser::WindowStart::Private,
                Some(space) => crate::browser::WindowStart::Space(space.space.id, space.space.profile_id),
                None => return,
            };
            return cx.defer(move |cx| {
                if let Some(handle) = crate::shared::open_new_window(start, cx) {
                    handle
                        .update(cx, |b, w, cx| {
                            if b.model.profile().is_some_and(|p| if private { p.0 } else { p == profile }) {
                                for url in urls {
                                    b.new_tab(&url, w, cx);
                                }
                            }
                        })
                        .ok();
                }
            });
        }
        let group = matches!(how, BarAction::Group)
            .then(|| self.model.current_space().and_then(|s| self.store(profile.0).create_group(s.space.id, &group).ok()))
            .flatten();
        for url in urls {
            let before = self.model.active;
            self.new_tab(&url, w, cx);
            if let Some(g) = &group
                && let Some(key) = self.model.active.filter(|k| Some(*k) != before)
            {
                self.set_tab_group(key, Some(g.id), cx);
            }
        }
    }

    pub(crate) fn ask_delete(&mut self, ids: HashSet<Id>, w: &mut Window, cx: &mut Context<Self>) {
        let Some(profile) = self.model.profile() else { return };
        let doomed = bookmarks::Doomed::new(&self.bookmarks, &ids);
        let total = doomed.len();
        let message = match self.bookmarks.iter().find(|m| ids.len() == 1 && ids.contains(&m.id)) {
            _ if total == 0 => return,
            Some(m) if total == 1 => format!("Delete “{}”?", bar_label(m)),
            Some(m) => format!("Delete “{}” and everything in it, {total} items in all?", bar_label(m)),
            None => format!("Delete {total} bookmarks and folders?"),
        };
        self.confirm(&message, "Delete", w, cx, move |b, w, cx| {
            if b.model.profile() != Some(profile) {
                return;
            }
            match doomed.delete(b.store(profile.0), profile.1) {
                Ok(true) => {}
                Ok(false) => {
                    b.reload_bookmarks(cx);
                    let ids = doomed.chosen(&b.bookmarks);
                    return b.ask_delete(ids, w, cx);
                }
                Err(_) => b.show_toast("Could not delete those bookmarks.", None, cx),
            }
            if let Some(m) = &mut b.manager {
                m.selected.retain(|id| !ids.contains(id));
                m.moving = false;
            }
            b.reload_bookmarks(cx);
        });
    }
}

pub(crate) fn render_editor(b: &mut Browser, w: &mut Window, cx: &mut Context<Browser>) -> Option<AnyElement> {
    if b.bar.editor.as_ref().is_some_and(|e| Some(e.profile) != b.model.profile()) {
        b.close_editor(w, cx);
    }
    let e = b.bar.editor.as_ref()?;
    let title = match (e.seen, &e.url) {
        (None, Some(_)) => "Add Page",
        (Some(_), Some(_)) => "Edit Bookmark",
        (Some(_), None) => "Rename Folder",
        (None, None) => "Add Folder",
    };
    let mut card = raised_surface(Theme::radius_card(), Elevation::Modal.offset_blur())
        .w(px(380.))
        .max_w_full()
        .flex()
        .flex_col()
        .gap_2()
        .p_3()
        .text_color(Theme::text())
        .on_key_down(tab_moves)
        .child(title)
        .child(field(e.name.focus_handle(cx).is_focused(w)).child(e.name.clone()));
    if let Some(url) = &e.url {
        card = card.child(field(url.focus_handle(cx).is_focused(w)).child(url.clone()));
    }
    if let Some(error) = e.error {
        card = card.child(div().text_color(Theme::danger()).child(error));
    }
    let card = card.child(
        div()
            .flex()
            .justify_end()
            .gap_2()
            .child(button("cancel-bar", "Cancel", false).on_click(cx.listener(|b, _, w, cx| b.close_editor(w, cx))))
            .child(button("save-bar", "Save", true).on_click(cx.listener(|b, _, w, cx| b.save_bar(w, cx)))),
    );
    Some(div().flex_1().flex().flex_col().items_center().pt(relative(0.12)).px_4().child(card).into_any_element())
}
