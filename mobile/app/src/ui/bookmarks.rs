// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;

use browser_core::bookmarks;
use browser_core::tabs::TabKey;
use browser_core::text::bounded_title;
use nsh_base::alert_dialog;
use nsh_core::prelude::*;
use store::{Bookmark, Id};
use tarn_nsh_shared::icons as glyphs;

use super::controls::icon;
use super::{Screen, Ui, address_caption, caption, detail_row, framed, glyph_icon, icons, label, pill, section, text_field};
use crate::theme::{TOUCH_TARGET, Theme};

const MAX_FOUND: usize = 50;

thread_local! {
    static RENAME_NEXT: Cell<Option<Id>> = const { Cell::new(None) };
}

fn open(ui: Ui, folder: Option<Id>, rename: Option<Id>) {
    RENAME_NEXT.set(rename);
    ui.show(Screen::Bookmarks(folder));
}

/// Bookmark Tab…: bookmarks the page and shows it in the manager, named for a rename.
pub fn bookmark_tab(ui: Ui, key: Option<TabKey>) {
    if let Some(id) = bookmark(ui, key) {
        show(ui, id);
    }
}

/// Bookmarks the page, or finds its bookmark.
pub fn bookmark(ui: Ui, key: Option<TabKey>) -> Option<Id> {
    act_id(ui, |s| s.bookmark_tab(key))
}

/// Shows the bookmark `id` in the manager, named for a rename.
pub fn show(ui: Ui, id: Id) {
    let parent = ui.read(|s| s.bookmarks().into_iter().find(|m| m.id == id).and_then(|m| m.parent_id));
    open(ui, parent, Some(id));
}

pub fn bookmark_all_tabs(ui: Ui) {
    if let Some(folder) = act_id(ui, |s| s.bookmark_all_tabs()) {
        open(ui, None, Some(folder));
    }
}

fn act_id(ui: Ui, f: impl FnOnce(&mut crate::shell::Shell<crate::data::Data>) -> Option<Id>) -> Option<Id> {
    let out = Cell::new(None);
    ui.act(|s| {
        out.set(f(s));
        Vec::new()
    });
    out.get()
}

fn change(ui: Ui, rev: Signal<u32>, f: impl FnOnce(&mut crate::shell::Shell<crate::data::Data>)) {
    ui.act(|s| {
        f(s);
        Vec::new()
    });
    rev.update(|r| *r += 1);
}

fn row_menu(ui: Ui, rev: Signal<u32>, renaming: Signal<Option<Id>>, mark: &Bookmark) {
    let (id, parent) = (mark.id, mark.parent_id);
    let name = bookmarks::title_or_host(&mark.title, mark.url.as_deref().unwrap_or_default());
    let marks = ui.read(|s| s.bookmarks());
    let mut dialog = alert_dialog().title(bounded_title(&name)).action_sheet().action("rename", "Rename").action("move", "Move…");
    for (key, name, up) in [("up", "Move Up", true), ("down", "Move Down", false)] {
        if bookmarks::step(&marks, id, up).is_some() {
            dialog = dialog.action(key, name);
        }
    }
    let answer = dialog.destructive("delete", "Delete").cancel("cancel", "Cancel").show();
    spawn(async move {
        match answer.await.ok().and_then(|a| a.action).as_deref() {
            Some("rename") => renaming.set(Some(id)),
            Some("move") => move_menu(ui, rev, id, parent),
            Some(step @ ("up" | "down")) => change(ui, rev, |s| s.step_bookmark(id, step == "up")),
            Some("delete") => change(ui, rev, |s| s.delete_bookmark(id)),
            _ => {}
        }
    });
}

fn move_menu(ui: Ui, rev: Signal<u32>, id: Id, parent: Option<Id>) {
    let marks = ui.read(|s| s.bookmarks());
    let targets: Vec<(Option<Id>, String)> = std::iter::once((None, "Bookmarks".to_owned()))
        .chain(bookmarks::move_targets(&marks, id).into_iter().map(|f| (Some(f.id), bounded_title(&f.title))))
        .filter(|(target, _)| *target != parent)
        .collect();
    let mut dialog = alert_dialog().title("Move to").action_sheet().cancel("cancel", "Cancel");
    for (ix, (_, name)) in targets.iter().enumerate() {
        dialog = dialog.action(ix.to_string(), name.clone());
    }
    let answer = dialog.show();
    spawn(async move {
        let picked = answer.await.ok().and_then(|a| a.action).and_then(|ix| ix.parse::<usize>().ok()).and_then(|ix| targets.get(ix).map(|t| t.0));
        if let Some(target) = picked {
            change(ui, rev, |s| s.move_bookmark(id, target));
        }
    });
}

fn mark_row(ui: Ui, rev: Signal<u32>, renaming: Signal<Option<Id>>, mark: Bookmark, actions: bool) -> AnyElement {
    let id = mark.id;
    let url = mark.url.clone();
    let name = bookmarks::title_or_host(&mark.title, url.as_deref().unwrap_or_default());
    if actions && renaming.get_untracked() == Some(id) {
        let draft = signal(name);
        let done = move || {
            let title = draft.get_untracked();
            renaming.set(None);
            change(ui, rev, |s| s.rename_bookmark(id, &title));
        };
        return view()
            .px_3()
            .py_1()
            .child(
                text_field("Name", "Bookmark name")
                    .auto_focus(true)
                    .value(move || draft.get())
                    .on_change(move |v: &str| draft.set(v.to_owned()))
                    .on_submit(move |_: &str| done()),
            )
            .into_element();
    }
    let open_row = match url.clone() {
        // A button does not see modifier keys, so the page row is pressable itself: ⌘ or Ctrl opens
        // the page in a tab and keeps the manager open, as the desktop Library does.
        Some(url) => view()
            .accessible(true)
            .role(AccessibilityRole::Button)
            .label(name.clone())
            .flex_row()
            .items_center()
            .gap_3()
            .min_h(px(TOUCH_TARGET))
            .px_3()
            .py_1()
            .relative()
            .child(tarn_nsh_shared::grouped::rule())
            .active(|s| tarn_nsh_shared::motion::pressed(s.bg(Theme::pressed)))
            .on_press({
                let url = url.clone();
                move |e: &PressEvent| {
                    if !(e.modifiers.cmd || e.modifiers.ctrl) {
                        ui.show(Screen::Browse);
                        ui.act(|s| s.navigate(&url));
                    } else {
                        ui.act(|s| s.open_bookmark(&url));
                    }
                }
            })
            .child(icon(icons::BOOKMARK, Theme::muted))
            .child(view().flex_1().child(label(name).number_of_lines(1)).child(address_caption(&url, 1, false)))
            .flex_1()
            .into_element(),
        None => detail_row(Some(icons::FOLDER_OPEN), name, None, move || open(ui, Some(id), None)).flex_1().into_element(),
    };
    let more = actions.then(|| tarn_nsh_shared::controls::icon_button(glyph_icon(glyphs::ELLIPSIS), "More", move || row_menu(ui, rev, renaming, &mark)));
    view().flex_row().items_center().child(open_row).children(more).into_element()
}

/// The bookmarks manager at `folder`: search, recent bookmarks at the top level, the folder's
/// bookmarks and folders with Rename, Move and Delete, New Folder and Bookmark All Tabs.
pub fn sheet(ui: Ui, folder: Option<Id>) -> impl IntoElement {
    let rev = signal(0u32);
    let query = signal(String::new());
    let renaming = signal(RENAME_NEXT.take());
    let current = ui.read(|s| folder.and_then(|id| s.bookmarks().into_iter().find(|m| m.id == id)));
    let up = current.as_ref().map(|m| m.parent_id);
    let actions = view()
        .flex_row()
        .gap_2()
        .children(up.map(|parent| pill("Back", move || open(ui, parent, None))))
        .child(pill(bookmarks::NEW_FOLDER, move || {
            let id = act_id(ui, |s| s.new_bookmark_folder(folder));
            query.set(String::new());
            renaming.set(id);
            rev.update(|r| *r += 1);
        }))
        .child(pill("Bookmark All Tabs", move || bookmark_all_tabs(ui)));
    let list = dynamic(move || {
        rev.get();
        renaming.get();
        let query = query.get();
        let marks = untracked(|| ui.read(|s| s.bookmarks()));
        let rows = |list: Vec<&Bookmark>, actions: bool| list.into_iter().map(|m| mark_row(ui, rev, renaming, m.clone(), actions)).collect::<Vec<_>>();
        let query = query.trim();
        let mut out = view().gap_2();
        if !query.is_empty() {
            let found = rows(bookmarks::search(&marks, query, MAX_FOUND), true);
            let none = found.is_empty().then(|| caption(format!("No results for \u{201C}{}\u{201D}", bounded_title(query))));
            return Some(out.children(none).child(framed(view().children(found))));
        }
        let recent = if folder.is_none() { rows(bookmarks::recent(&marks, bookmarks::RECENT), false) } else { Vec::new() };
        if !recent.is_empty() {
            out = out.child(section("Recent")).child(framed(view().children(recent))).child(section("All Bookmarks"));
        }
        let inside = rows(marks.iter().filter(|m| m.parent_id == folder).collect(), true);
        let empty = inside.is_empty().then(|| caption(if folder.is_none() { "No bookmarks yet" } else { "This folder is empty" }));
        Some(out.children(empty).child(framed(view().children(inside))))
    });
    view()
        .gap_2()
        .children(current.map(|m| section(bounded_title(&m.title))))
        .child(actions)
        .child(text_field("Search Bookmarks", "Search Bookmarks").value(move || query.get()).on_change(move |v: &str| query.set(v.to_owned())))
        .child(list)
}
