// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashSet;
use std::ops::Range;

use browser_core::{bookmark_html, bookmarks};
use gpui::{
    AnyElement, Entity, FocusHandle, Focusable, KeyDownEvent, MouseButton, ScrollStrategy, Subscription, UniformListScrollHandle, Window, div, prelude::*, px,
    uniform_list,
};
use store::Id;
use ui::{
    controls::{button, field},
    icon::{Icon, icon},
    text::OneLine,
    text_input::{TextInput, TextInputEvent},
    theme::Theme,
};

use crate::{
    browser::{
        Browser,
        context::{BarAction, bar_label},
    },
    prefs::Pref,
    sidebar::{DraggedBookmark, site_icon},
};

pub(crate) struct Manager {
    profile: (bool, Id),
    folder: Option<Id>,
    pub selected: HashSet<Id>,
    query: Entity<TextInput>,
    _events: [Subscription; 2],
    pub moving: bool,
    cursor: usize,
    pub list: FocusHandle,
    scroll: UniformListScrollHandle,
    nav: FocusHandle,
    nav_cursor: usize,
    nav_scroll: UniformListScrollHandle,
}

impl Manager {
    pub(crate) fn retain(&mut self, ids: &HashSet<Id>) {
        self.selected.retain(|id| ids.contains(id));
        self.folder = self.folder.filter(|id| ids.contains(id));
        self.moving &= !self.selected.is_empty();
    }
}

fn step_cursor(key: &str, cursor: usize, last: usize) -> Option<usize> {
    match key {
        "up" => Some(cursor.saturating_sub(1)),
        "down" => Some((cursor + 1).min(last)),
        "pageup" => Some(cursor.saturating_sub(10)),
        "pagedown" => Some((cursor + 10).min(last)),
        "home" => Some(0),
        "end" => Some(last),
        _ => None,
    }
}

impl Browser {
    pub(crate) fn manage_marks(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(profile) = self.model.profile() else { return };
        self.close_command(w, cx);
        self.reload_bookmarks(cx);
        let query = cx.new(|cx| TextInput::new("Search bookmarks", cx).tab_stop());
        let events = cx.subscribe_in(&query, w, |b, _, ev, w, cx| {
            let Some(m) = &mut b.manager else { return };
            match ev {
                TextInputEvent::Changed => {
                    m.selected.clear();
                    m.moving = false;
                    m.cursor = 0;
                    m.scroll.scroll_to_item(0, ScrollStrategy::Top);
                    cx.notify();
                }
                TextInputEvent::Down | TextInputEvent::Submit => w.focus(&m.list),
                TextInputEvent::Cancel => b.close_command(w, cx),
                _ => {}
            }
        });
        let lost = cx.on_focus_lost(w, |b, w, _| {
            if let Some(m) = b.manager.as_ref().filter(|_| b.bar.editor.is_none()) {
                w.focus(&m.list);
            }
        });
        for view in self.views.values() {
            view.set_visible(false);
        }
        if let Some(host) = &self.host {
            host.focus();
        }
        w.focus(&query.focus_handle(cx));
        self.manager = Some(Manager {
            profile,
            folder: None,
            selected: HashSet::new(),
            query,
            _events: [events, lost],
            moving: false,
            cursor: 0,
            list: cx.focus_handle().tab_stop(true),
            scroll: UniformListScrollHandle::new(),
            nav: cx.focus_handle().tab_stop(true),
            nav_cursor: 0,
            nav_scroll: UniformListScrollHandle::new(),
        });
        cx.notify();
    }

    pub(crate) fn import_html(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        const REFUSED: &str = "Switch to a space of a normal profile to import into it.";
        let Some((private, profile)) = self.model.profile() else { return };
        if self.core.import_target(private, profile).is_err() {
            return self.show_toast(REFUSED, None, cx);
        }
        let paths =
            cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: true, prompt: Some("Import Bookmarks HTML".into()) });
        cx.spawn_in(w, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else { return };
            for path in paths {
                let read = cx.background_executor().spawn(async move { bookmark_html::read(&path) }).await;
                this.update_in(cx, |b, _, cx| {
                    if b.model.profile() != Some((private, profile)) {
                        return;
                    }
                    let Ok(parsed) = read else {
                        return b.show_toast("Could not import. Choose a bookmarks HTML file in UTF-8.", None, cx);
                    };
                    match b.core.import_html(private, profile, &parsed) {
                        Ok(Ok(out)) => {
                            b.reload_bookmarks(cx);
                            b.set_pref(Pref::BookmarkBar, true, cx);
                            b.show_toast(format!("{} bookmarks imported • {} skipped", out.imported, out.skipped), None, cx);
                        }
                        Ok(Err(_)) => b.show_toast("Could not save the imported bookmarks.", None, cx),
                        Err(_) => b.show_toast(REFUSED, None, cx),
                    }
                })
                .ok();
            }
        })
        .detach();
    }

    fn export_html(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some((private, profile)) = self.model.profile() else { return };
        let export = match self.core.export_bookmarks(private, profile) {
            Ok(export) => export,
            Err(message) => return self.show_toast(message, None, cx),
        };
        let dir =
            std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(std::path::PathBuf::from).unwrap_or_else(|| std::path::PathBuf::from("."));
        let path = cx.prompt_for_new_path(&dir, Some("tarn-bookmarks.html"));
        cx.spawn_in(w, async move |this, cx| {
            let Ok(Ok(Some(dest))) = path.await else { return };
            let notice = export.notice();
            let saved = cx.background_executor().spawn(async move { bookmark_html::save(&dest, &export.html) }).await;
            this.update_in(cx, |b, _, cx| {
                b.show_toast(if saved.is_ok() { notice } else { "Could not save the HTML file. Try another name or folder.".to_owned() }, None, cx);
            })
            .ok();
        })
        .detach();
    }

    fn visit_folder(&mut self, folder: Option<Id>, cx: &mut Context<Self>) {
        if let Some(m) = &mut self.manager {
            m.folder = folder;
            m.selected.clear();
            m.moving = false;
            m.cursor = 0;
            m.scroll.scroll_to_item(0, ScrollStrategy::Top);
            m.query.update(cx, |q, cx| q.set_text("", cx));
            cx.notify();
        }
    }

    pub(crate) fn drop_marks(&mut self, source: Id, target: Id, place: bookmarks::Place, cx: &mut Context<Self>) {
        let Some(m) = self.manager.as_ref().filter(|m| m.selected.contains(&source)) else { return self.drop_bookmark(source, target, place, cx) };
        if m.selected.contains(&target) || Some(m.profile) != self.model.profile() {
            return;
        }
        match bookmarks::drop_many(self.store(m.profile.0), m.profile.1, &self.bookmarks, &m.selected, target, place) {
            Some(dest) => {
                self.reload_bookmarks(cx);
                self.visit_folder(dest, cx);
            }
            None => self.show_toast("Nothing was moved: that folder cannot take these items.", None, cx),
        }
    }

    pub(crate) fn drop_at_end(&mut self, id: Id, dest: Option<Id>, cx: &mut Context<Self>) {
        if self.manager.as_ref().is_some_and(|m| m.selected.contains(&id)) {
            self.move_selected(dest, cx);
        } else {
            self.move_bookmark(id, dest, cx);
        }
    }

    fn move_selected(&mut self, folder: Option<Id>, cx: &mut Context<Self>) {
        let Some(m) = &self.manager else { return };
        if self.model.profile() != Some(m.profile) {
            return;
        }
        let ids = bookmarks::ordered(&self.bookmarks, &m.selected);
        if bookmarks::move_many(self.store(m.profile.0), m.profile.1, &ids, folder).is_ok() {
            self.reload_bookmarks(cx);
            self.visit_folder(folder, cx);
            self.show_toast(format!("{} items moved", ids.len()), None, cx);
        } else {
            self.show_toast("Nothing was moved: that folder cannot take these items.", None, cx);
        }
    }

    fn open_selected(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(m) = &self.manager else { return };
        let urls = self.bookmarks.iter().filter(|b| m.selected.contains(&b.id)).filter_map(|b| url::Url::parse(b.url.as_deref()?).ok()).collect();
        self.open_marks(urls, BarAction::Tabs, String::new(), w, cx);
    }

    fn open_row(&mut self, id: Id, w: &mut Window, cx: &mut Context<Self>) {
        let Some(mark) = self.bookmarks.iter().find(|m| m.id == id) else { return };
        match mark.url.clone() {
            Some(url) => {
                self.close_command(w, cx);
                self.open_url(&url, w, cx);
            }
            None => self.visit_folder(Some(id), cx),
        }
    }

    fn toggle_selected(&mut self, id: Id, cx: &mut Context<Self>) {
        if let Some(m) = &mut self.manager {
            m.moving = false;
            if !m.selected.remove(&id) {
                m.selected.insert(id);
            }
            cx.notify();
        }
    }

    fn select_marks(&mut self, ids: HashSet<Id>, cx: &mut Context<Self>) {
        if let Some(m) = &mut self.manager {
            m.selected = ids;
            m.moving = false;
            cx.notify();
        }
    }

    fn manager_key(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let Some(m) = &self.manager else { return };
        let rows = bookmarks::listed(&self.bookmarks, m.folder, m.query.read(cx).text());
        let last = rows.len().saturating_sub(1);
        let cursor = m.cursor.min(last);
        let at = rows.get(cursor).map(|r| r.id);
        let parent = m.folder.and_then(|f| self.bookmarks.iter().find(|b| b.id == f)).map(|f| f.parent_id);
        let key = &event.keystroke;
        if let Some(to) = step_cursor(&key.key, cursor, last) {
            if let Some(m) = &mut self.manager {
                m.cursor = to;
                m.scroll.scroll_to_item(to, ScrollStrategy::Top);
                cx.notify();
            }
            return cx.stop_propagation();
        }
        let target = at.or(m.folder).unwrap_or(0);
        let delete = key.key == "delete" || (key.key == "backspace" && key.modifiers.secondary());
        match key.key.as_str() {
            _ if delete => {
                let ids = if m.selected.is_empty() { at.into_iter().collect() } else { m.selected.clone() };
                self.ask_delete(ids, w, cx);
            }
            "backspace" | "left" => {
                if let Some(parent) = parent {
                    self.visit_folder(parent, cx);
                }
            }
            "enter" if !event.is_held => {
                if let Some(id) = at {
                    self.open_row(id, w, cx);
                }
            }
            "space" => {
                if let Some(id) = at {
                    self.toggle_selected(id, cx);
                }
            }
            "f10" if key.modifiers.shift => self.bar_menu(target, false, w, cx),
            "menu" => self.bar_menu(target, false, w, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn pick_folder(&mut self, folder: Option<Id>, cx: &mut Context<Self>) {
        if self.manager.as_ref().is_some_and(|m| m.moving) {
            self.move_selected(folder, cx);
        } else {
            self.visit_folder(folder, cx);
        }
    }

    fn nav_key(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let Some(m) = &self.manager else { return };
        let rows = bookmarks::folder_rows(&self.bookmarks);
        let last = rows.len() - 1;
        let cursor = m.nav_cursor.min(last);
        let at = rows[cursor].0.map(|f| f.id);
        let key = &event.keystroke;
        if let Some(to) = step_cursor(&key.key, cursor, last) {
            if let Some(m) = &mut self.manager {
                m.nav_cursor = to;
                m.nav_scroll.scroll_to_item(to, ScrollStrategy::Top);
                cx.notify();
            }
            return cx.stop_propagation();
        }
        match key.key.as_str() {
            "enter" | "space" if !event.is_held => self.pick_folder(at, cx),
            "f10" if key.modifiers.shift => self.bar_menu(at.unwrap_or(0), false, w, cx),
            "menu" => self.bar_menu(at.unwrap_or(0), false, w, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn folder_rows(&mut self, range: Range<usize>, w: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(m) = &self.manager else { return Vec::new() };
        let focused = m.nav.is_focused(w);
        bookmarks::folder_rows(&self.bookmarks)
            .into_iter()
            .enumerate()
            .skip(range.start)
            .take(range.len())
            .map(|(ix, (folder, depth))| {
                let id = folder.map(|f| f.id);
                div()
                    .id(("mark-dest", id.unwrap_or(0) as u64))
                    .flex()
                    .items_center()
                    .gap_2()
                    .w_full()
                    .h(px(36.))
                    .pl(px(10. + depth.min(6) as f32 * 14.))
                    .pr_2()
                    .rounded(px(Theme::radius_row()))
                    .border_2()
                    .border_color(if focused && ix == m.nav_cursor { Theme::accent_text() } else { gpui::rgba(0) })
                    .cursor_pointer()
                    .when(id == m.folder, |d| d.bg(Theme::accent_soft()))
                    .hover(|s| s.bg(Theme::hover()))
                    .child(icon(Icon::Folder, 15., Theme::muted()))
                    .child(div().flex_1().min_w_0().one_line(folder.map_or_else(|| "Bookmarks bar".to_owned(), bar_label)))
                    .on_click(cx.listener(move |b, _, _, cx| {
                        if let Some(m) = &mut b.manager {
                            m.nav_cursor = ix;
                        }
                        b.pick_folder(id, cx);
                    }))
                    .drag_over::<DraggedBookmark>(|s, _, _, _| s.bg(Theme::accent_soft()))
                    .on_drop(cx.listener(move |b, d: &DraggedBookmark, _, cx| {
                        if d.profile == b.model.profile()
                            && let Some(source) = d.seen.id(&b.bookmarks)
                        {
                            b.drop_at_end(source, id, cx);
                        }
                    }))
                    .into_any_element()
            })
            .collect()
    }

    fn manager_rows(&mut self, range: Range<usize>, w: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(m) = &self.manager else { return Vec::new() };
        let focused = m.list.is_focused(w);
        let rows = bookmarks::listed(&self.bookmarks, m.folder, m.query.read(cx).text());
        rows.iter()
            .enumerate()
            .skip(range.start)
            .take(range.len())
            .map(|(ix, r)| {
                let id = r.id;
                let selected = m.selected.contains(&id);
                let url = r.url.clone();
                let title = bar_label(r);
                let leading = match &url {
                    Some(s) => site_icon(self, s, 16.),
                    None => icon(Icon::Folder, 16., Theme::muted()).into_any_element(),
                };
                let row = div()
                    .id(("manage-row", id as u64))
                    .relative()
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_2()
                    .w_full()
                    .h(px(40.))
                    .rounded(px(Theme::radius_row()))
                    .border_2()
                    .border_color(if focused && ix == m.cursor { Theme::accent_text() } else { gpui::rgba(0) })
                    .cursor_pointer()
                    .hover(|s| s.bg(Theme::hover()))
                    .when(selected, |d| d.bg(Theme::accent_soft()))
                    .child(div().id(("select-mark", id as u64)).w(px(24.)).child(if selected { "☑" } else { "☐" }).on_click(cx.listener(move |b, _, _, cx| {
                        cx.stop_propagation();
                        b.toggle_selected(id, cx);
                    })))
                    .child(leading)
                    .child(div().min_w_0().flex_1().one_line(title.clone()))
                    .when_some(url, |d, s| d.child(div().flex_1().min_w_0().text_color(Theme::muted()).one_line(bookmarks::shown_url(&s))))
                    .child(div().id(("mark-more", id as u64)).px_3().child("⋮").on_click(cx.listener(move |b, _, w, cx| {
                        cx.stop_propagation();
                        b.bar_menu(id, false, w, cx);
                    })))
                    .on_mouse_down(MouseButton::Right, cx.listener(move |b, _, w, cx| b.bar_menu(id, false, w, cx)))
                    .on_click(cx.listener(move |b, _, w, cx| b.open_row(id, w, cx)));
                crate::sidebar::bookmark_drag(self, row, id, Some(false), r.url.is_none(), title.into(), cx).into_any_element()
            })
            .collect()
    }
}

pub(crate) fn render(b: &mut Browser, w: &mut Window, cx: &mut Context<Browser>) -> AnyElement {
    let profile = b.model.profile();
    if b.manager.as_ref().is_some_and(|m| Some(m.profile) != profile) {
        b.close_command(w, cx);
    }
    let Some(m) = &mut b.manager else { return div().into_any_element() };
    let folder = m.folder;
    let query = m.query.read(cx).text().trim().to_owned();
    let rows = bookmarks::listed(&b.bookmarks, folder, &query);
    m.cursor = m.cursor.min(rows.len().saturating_sub(1));
    let all: HashSet<Id> = rows.iter().map(|r| r.id).collect();
    let pages: HashSet<Id> = rows.iter().filter(|r| r.url.is_some()).map(|r| r.id).collect();
    let folders: HashSet<Id> = rows.iter().filter(|r| r.url.is_none()).map(|r| r.id).collect();
    let selected_pages = pages.intersection(&m.selected).count();
    let count = m.selected.len();
    let total = rows.len();

    let folders_shown = bookmarks::folder_rows(&b.bookmarks).len();
    m.nav_cursor = m.nav_cursor.min(folders_shown - 1);
    let nav = div()
        .id("mark-nav")
        .track_focus(&m.nav)
        .w(px(238.))
        .flex_none()
        .h_full()
        .flex()
        .flex_col()
        .p_2()
        .on_key_down(cx.listener(|b, e, w, cx| b.nav_key(e, w, cx)))
        .child(
            uniform_list("mark-folders", folders_shown, cx.processor(|b, range, w, cx| b.folder_rows(range, w, cx)))
                .track_scroll(m.nav_scroll.clone())
                .flex_1()
                .min_h_0(),
        );
    let list = if total == 0 {
        div().p_4().text_color(Theme::muted()).child("No bookmarks here.").into_any_element()
    } else {
        uniform_list("mark-pages", total, cx.processor(|b, range, w, cx| b.manager_rows(range, w, cx)))
            .track_scroll(m.scroll.clone())
            .flex_1()
            .min_h_0()
            .px_2()
            .into_any_element()
    };
    let list = div()
        .id("mark-list")
        .track_focus(&m.list)
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .on_key_down(cx.listener(|b, e, w, cx| b.manager_key(e, w, cx)))
        .child(list);
    let head = div()
        .flex()
        .items_center()
        .gap_3()
        .p_3()
        .child(div().w(px(205.)).text_size(px(19.)).child("Bookmarks"))
        .child(field(m.query.focus_handle(cx).is_focused(w)).flex_1().child(m.query.clone()))
        .child(button("marks-html", "Import HTML", false).on_click(cx.listener(|b, _, w, cx| b.import_html(w, cx))))
        .child(button("marks-export", "Export HTML", false).on_click(cx.listener(|b, _, w, cx| b.export_html(w, cx))))
        .child(button("marks-folder", "New Folder", false).on_click(cx.listener(move |b, _, w, cx| b.edit_bar(None, folder, true, w, cx))))
        .child(button("marks-close", "Close", false).on_click(cx.listener(|b, _, w, cx| b.close_command(w, cx))));
    let moving = m.moving;
    let select = |id: &'static str, label: &str, ids: HashSet<Id>, cx: &mut Context<Browser>| {
        button(id, format!("{label} ({})", ids.len()), false).on_click(cx.listener(move |b, _, _, cx| b.select_marks(ids.clone(), cx)))
    };
    let mut tools = div().flex().gap_2().items_center().flex_wrap().p_2();
    if !all.is_empty() {
        tools = tools.child(select("select-all", "Select All", all, cx));
    }
    if !pages.is_empty() {
        tools = tools.child(select("select-loose", "Select Links", pages, cx));
    }
    if !folders.is_empty() {
        tools = tools.child(select("select-folders", "Select Folders", folders, cx));
    }
    if total > 1 && query.is_empty() {
        tools = tools.child(button("sort-az", "Sort A–Z", false).on_click(cx.listener(move |b, _, _, cx| {
            let Some(profile) = b.manager.as_ref().map(|m| m.profile).filter(|p| Some(*p) == b.model.profile()) else { return };
            if bookmarks::sort_folder(b.store(profile.0), profile.1, &b.bookmarks, folder) {
                b.reload_bookmarks(cx);
            }
        })));
    }
    if count > 0 {
        let label = if moving { "Pick a folder on the left, or press again to cancel".to_owned() } else { format!("Move {count} items") };
        tools = tools.child(button("move-selected", label, true).on_click(cx.listener(|b, _, _, cx| {
            if let Some(m) = &mut b.manager {
                m.moving = !m.moving;
                cx.notify();
            }
        })));
        if selected_pages > 0 {
            tools = tools
                .child(button("open-selected", format!("Open Links ({selected_pages})"), false).on_click(cx.listener(|b, _, w, cx| b.open_selected(w, cx))));
        }
        tools = tools
            .child(button("delete-selected", format!("Delete ({count})"), false).on_click(cx.listener(|b, _, w, cx| {
                if let Some(ids) = b.manager.as_ref().map(|m| m.selected.clone()) {
                    b.ask_delete(ids, w, cx);
                }
            })))
            .child(button("clear-marks", "Clear Selection", false).on_click(cx.listener(|b, _, _, cx| b.select_marks(HashSet::new(), cx))));
    }
    if !bookmarks::imported_toolbars(&b.bookmarks).is_empty() {
        tools = tools.child(button("restore-marks", "Move Imported Toolbar to Top", false).on_click(cx.listener(|b, _, _, cx| {
            let Some((private, profile)) = b.model.profile() else { return };
            if bookmarks::restore_toolbar(b.store(private), profile).is_ok() {
                b.reload_bookmarks(cx);
                b.visit_folder(None, cx);
                b.set_pref(Pref::BookmarkBar, true, cx);
            } else {
                b.show_toast("Could not reorganise the bookmarks bar.", None, cx);
            }
        })));
    }
    div()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .bg(Theme::panel())
        .text_size(px(13.))
        .on_key_down(crate::bar::tab_moves)
        .child(head)
        .child(
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .child(nav)
                .child(div().flex_1().min_w_0().flex().flex_col().bg(Theme::raised()).rounded(px(10.)).m_2().child(tools).child(list)),
        )
        .into_any_element()
}
