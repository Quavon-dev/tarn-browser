// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use browser_core::bookmarks;
use browser_core::library::{self, Counts, LIBRARY, OPEN_TABS, RowKind, Shelf};
use browser_core::space_card::{NEW_SPACE_NOTE, SEPARATE, SEPARATE_NOTE, SpaceDraft, share_question};
use browser_core::text::bounded_title;
use browser_core::theme::ThemeRef;
use browser_core::theme_library::space_choice;
use nsh_core::file_dialog::{FileDialog, FileFilter};
use nsh_core::prelude::*;
use store::{Bookmark, Id, Profile, Schedule};
use tarn_nsh_shared::grouped;
use tarn_nsh_shared::icons::SPACE_ICONS;
use tarn_nsh_shared::theme::PROFILE_COLORS;

use super::panels::{capitalised, heading, popover, section};
use super::tools::{line, note};
use super::{Panel, Ui, act, read, site_tile};
use crate::browser::Browser;
use crate::browser::tools::READING_LIST;
use crate::controls::{accent_pill, label, pill, pressable, small, title};
use crate::icons;
use crate::memory;
use crate::theme::Theme;
use crate::webview;
use crate::webview::browse::{self, Rules, Seen};
use browser_core::closed::ARCHIVE_FOLDER;
use futures_channel::oneshot;
use nsh_core::JsonValue;
use std::rc::Rc;
use tarn_nsh_shared::easels::RefreshStep;

const HIDDEN_VIEW: (f32, f32) = (1280., 800.);

#[derive(Clone, PartialEq)]
pub(super) enum Focused {
    Mark(Id),
    Visit(String),
}

/// Remembers while `row` or a button in it has the keyboard focus, for `bind_row_keys`.
pub(super) fn focus_row(ui: Ui, row: nsh_base::ButtonElement, what: Focused) -> nsh_base::ButtonElement {
    let r = element_ref();
    let (into, out) = (what.clone(), what);
    r.on_focus_in(move || ui.library_focus.set(Some(into.clone())));
    r.on_focus_out(move || {
        if ui.library_focus.with_untracked(|f| f.as_ref() == Some(&out)) {
            ui.library_focus.set(None);
        }
    });
    row.element_ref(&r)
}

/// Opens a Library row's item; with Ctrl held, by click or Ctrl+Enter, the Library stays open, as
/// on macOS (`open_and_stay`).
pub(super) fn open_item(ui: Ui, open: impl FnOnce(&mut Browser) + 'static) {
    drop(spawn(async move {
        if !super::peek::held(webkit6::gdk::ModifierType::CONTROL_MASK).await {
            ui.panel.set(Panel::None);
        }
        act(ui, open);
    }));
}

/// F2 renames the focused bookmark row; Delete deletes it (asking first) or removes the focused
/// History row, only while `query` is empty, as the macOS Library does.
pub(super) fn bind_row_keys(ui: Ui, query: Signal<String>) {
    let keys = KeyOptions { when: nsh_core::keymap::When::NotEditing, pass_through: true, ..KeyOptions::default() };
    let focused = move || ui.library_focus.get_untracked();
    on_key_with("f2", keys, move |_| {
        if let Some(Focused::Mark(id)) = focused() {
            ui.mark_edit.set(Some(MarkEdit::Rename(id)));
            act(ui, |_| {});
        }
    });
    on_key_with("delete", keys, move |_| {
        if !query.with_untracked(|q| q.trim().is_empty()) {
            return;
        }
        match focused() {
            Some(Focused::Mark(id)) => {
                ui.confirm.set(Some(format!("bookmark {id}")));
                act(ui, |_| {});
            }
            Some(Focused::Visit(url)) => super::remove_history(ui, url),
            None => {}
        }
    });
}

const MAX_FOUND: usize = 200;
/// The key that removes the Library row it is on (`bind_row_keys`).
const REMOVE_KEY: &str = "Delete";
const FIELD_WIDTH: f32 = 388.;
const DAYS: [(&str, u8); 7] = [("Mon", 1), ("Tue", 2), ("Wed", 3), ("Thu", 4), ("Fri", 5), ("Sat", 6), ("Sun", 0)];

fn hour(value: u8, set: impl Fn(u8) + Copy + 'static) -> View {
    view()
        .flex_row()
        .items_center()
        .gap_1()
        .child(crate::controls::icon_button(icons::CHEVRON_LEFT, "Earlier", move || set((value + 23) % 24)))
        .child(small(format!("{value:02}:00")).w(px(44.)).text_center())
        .child(crate::controls::icon_button(icons::CHEVRON_RIGHT, "Later", move || set((value + 1) % 24)))
}

fn draft<R>(ui: Ui, f: impl FnOnce(&SpaceDraft) -> R) -> Option<R> {
    ui.space_draft.with(|d| d.as_ref().map(f))
}

fn edit_draft(ui: Ui, f: impl FnOnce(&mut SpaceDraft)) {
    ui.space_draft.update(|d| {
        if let Some(d) = d {
            f(d);
        }
    });
}

fn profiles(ui: Ui) -> Vec<Profile> {
    read(ui, |b| b.core.disk.profiles().unwrap_or_default()).unwrap_or_default()
}

fn ready(ui: Ui, profiles: &[Profile]) -> bool {
    let Some(d) = ui.space_draft.with(Clone::clone) else { return false };
    read(ui, |b| d.ready(&b.model.spaces, profiles).is_some()) == Some(true)
}

/// What `Ui::confirm` holds while the panel asks before the draft's own sign-ins are deleted.
fn sharing(d: &SpaceDraft) -> Option<String> {
    d.store.as_ref().filter(|_| d.separation() == Some(false)).map(|store| format!("share {store}"))
}

fn confirm(ui: Ui) {
    let Some(d) = ui.space_draft.get_untracked().filter(|_| ready(ui, &profiles(ui))) else { return };
    let question = sharing(&d);
    if question.is_some() && ui.confirm.get_untracked() != question {
        return ui.confirm.set(question);
    }
    let saved = std::cell::Cell::new(false);
    act(ui, |b| saved.set(b.save_space(&d)));
    if saved.get() {
        super::show(ui, Panel::None);
        if d.separation().is_some() {
            super::sync_others(ui);
        }
    }
}

/// Gives the current space sign-ins of its own, or shows its panel with the question before they go.
pub(super) fn toggle_separate(ui: Ui) {
    let Some(mut d) = read(ui, |b| b.model.current_space().filter(|s| !s.private).map(SpaceDraft::edit)).flatten() else { return };
    d.separate = !d.separate;
    if !d.separate && ui.panel.get_untracked() != Panel::Space {
        super::show(ui, Panel::Space);
    }
    ui.space_draft.set(Some(d));
    confirm(ui);
}

fn separate_row(ui: Ui) -> View {
    let on = move || draft(ui, |d| d.separate) == Some(true);
    let toggle = move || edit_draft(ui, |d| d.separate = !d.separate);
    view().flex_col().pt_2().child(tarn_nsh_shared::controls::switch_row(SEPARATE, on, toggle)).child(note(SEPARATE_NOTE).px_3())
}

fn field(ui: Ui, name: &str, get: fn(&SpaceDraft) -> String, set: fn(&mut SpaceDraft, String)) -> nsh_base::Input {
    super::bound_field(move || draft(ui, get).unwrap_or_default(), move |v| edit_draft(ui, |d| set(d, v)), name, FIELD_WIDTH)
        .on_submit(move |_: &str| confirm(ui))
}

fn close_pill(ui: Ui) -> nsh_base::ButtonElement {
    pill("Cancel", move || super::show(ui, Panel::None))
}

fn footer(ui: Ui, name: &str, cancel: nsh_base::ButtonElement) -> View {
    let known = profiles(ui);
    view()
        .flex_row()
        .justify_end()
        .gap_2()
        .child(cancel)
        .child(accent_pill(name, move || confirm(ui)).disabled(move || !ready(ui, &known)).disabled_style(|s| s.text_color(Theme::faint())))
}

fn swatches(ui: Ui, chosen: &str, none: bool, set: fn(&mut SpaceDraft, String)) -> View {
    let dots: Vec<AnyElement> = none
        .then_some("")
        .into_iter()
        .chain(PROFILE_COLORS.iter().map(|(name, _)| *name))
        .map(|name| {
            let label = if name.is_empty() { "No Colour".to_owned() } else { capitalised(name) };
            pressable(label, move || edit_draft(ui, |d| set(d, name.to_owned())))
                .w(px(22.))
                .h(px(22.))
                .rounded_full()
                .items_center()
                .justify_center()
                .border_1()
                .border_color(Theme::hairline())
                .bg(Theme::profile_color(name).unwrap_or(Theme::control()))
                .text_color(if name.is_empty() { Theme::text() } else { rgb(0xffffff) })
                .children((name == chosen).then(|| icons::icon(icons::CHECK, 12.)))
                .into_element()
        })
        .collect();
    let custom = chosen.starts_with('#');
    view().flex_row().flex_wrap().gap_2().children(dots).children(none.then(|| {
        pressable("Custom Colour", move || edit_draft(ui, |d| set(d, if d.color.starts_with('#') { d.color.clone() } else { "#".to_owned() })))
            .w(px(22.))
            .h(px(22.))
            .rounded_full()
            .items_center()
            .justify_center()
            .border_1()
            .border_color(Theme::hairline())
            .bg(Theme::profile_color(chosen).filter(|_| custom).unwrap_or(Theme::control()))
            .text_color(if custom && Theme::profile_color(chosen).is_some() { rgb(0xffffff) } else { Theme::text() })
            .child(icons::icon(if custom { icons::CHECK } else { icons::PALETTE }, 12.))
    }))
}

fn custom_color(ui: Ui) -> AnyElement {
    when(
        move || draft(ui, |d| d.color.starts_with('#')) == Some(true),
        move || {
            super::bound_field(
                move || draft(ui, |d| d.color.clone()).unwrap_or_default(),
                move |v| edit_draft(ui, |d| d.color = format!("#{}", v.trim().trim_start_matches('#'))),
                "Custom colour, such as #3a7bd5",
                FIELD_WIDTH,
            )
            .on_submit(move |_: &str| confirm(ui))
        },
    )
    .into_element()
}

fn icon_grid(ui: Ui, d: &SpaceDraft) -> View {
    let tint = Theme::profile_color(&d.color).unwrap_or(Theme::accent());
    let chosen = if d.icon.is_empty() { SPACE_ICONS[0].0 } else { d.icon.as_str() };
    let cells: Vec<AnyElement> = SPACE_ICONS
        .iter()
        .map(|&(name, glyph)| {
            let on = name == chosen;
            crate::controls::row(capitalised(name), move || edit_draft(ui, |d| d.icon = name.to_owned()))
                .w(px(30.))
                .h(px(30.))
                .px_0()
                .justify_center()
                .bg(if on { Theme::selected() } else { Theme::clear() })
                .text_color(if on { tint } else { Theme::muted() })
                .child(icons::icon(glyph, 16.))
                .into_element()
        })
        .collect();
    view().flex_row().flex_wrap().gap_1().children(cells)
}

fn theme_row(ui: Ui, choices: Rc<Vec<(Option<ThemeRef>, String)>>, chosen: Option<&ThemeRef>) -> View {
    let name = space_choice(&choices, chosen, 0).map(|(_, name)| name.clone()).unwrap_or_default();
    let step = |by: isize| {
        let choices = choices.clone();
        move || edit_draft(ui, |d| d.theme = space_choice(&choices, d.theme.as_ref(), by).and_then(|(id, _)| id.clone()))
    };
    view()
        .flex_row()
        .items_center()
        .gap_1()
        .child(crate::controls::icon_button(icons::CHEVRON_LEFT, "Previous Theme", step(-1)))
        .child(label(name).w(px(160.)).text_center().truncate())
        .child(crate::controls::icon_button(icons::CHEVRON_RIGHT, "Next Theme", step(1)))
}

fn space_themes(ui: Ui) -> Rc<Vec<(Option<ThemeRef>, String)>> {
    Rc::new(read(ui, |b| browser_core::theme_library::space_choices(&b.core.disk)).unwrap_or_default())
}

fn profile_rows(ui: Ui, profiles: &[Profile], chosen: Option<Id>) -> View {
    let choice = |name: String, id: Option<Id>, lead: View| {
        crate::controls::row(name.clone(), move || edit_draft(ui, |d| d.profile = id))
            .bg(if chosen == id { Theme::selected() } else { Theme::clear() })
            .child(lead.w(px(16.)).items_center())
            .child(label(name).flex_1().truncate())
            .into_element()
    };
    let rows: Vec<AnyElement> = profiles
        .iter()
        .map(|p| {
            let dot = view().w(px(8.)).h(px(8.)).rounded_full().bg(Theme::profile_color(&p.color).unwrap_or(Theme::faint()));
            choice(p.name.clone(), Some(p.id), view().child(dot))
        })
        .chain([choice("New Profile…".to_owned(), None, view().text_color(Theme::muted()).child(icons::icon(icons::PLUS, 14.)))])
        .collect();
    view().flex_col().gap(px(2.)).children(rows)
}

fn schedule_rows(ui: Ui, schedule: Schedule) -> View {
    let set = move |f: fn(&mut Schedule, u8), value: u8| edit_draft(ui, |d| f(&mut d.schedule, value));
    let days: Vec<AnyElement> = DAYS
        .iter()
        .map(|(name, bit)| {
            let on = schedule.days & (1 << bit) != 0;
            let bit = *bit;
            crate::controls::row(Some(SharedString::from(*name)), move || set(|s, b| s.days ^= 1 << b, bit))
                .w(px(44.))
                .justify_center()
                .rounded(px(Theme::radius_control(crate::theme::ROW_HEIGHT)))
                .bg(if on { Theme::accent_soft() } else { Theme::control() })
                .selected(on)
                .child(small(*name).text_color(if on { Theme::accent_text() } else { Theme::muted() }))
                .into_element()
        })
        .collect();
    let overnight = schedule.end <= schedule.start;
    view()
        .flex_col()
        .gap_2()
        .child(view().flex_row().gap_1().children(days))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .child(label("From"))
                .child(hour(schedule.start, move |h| set(|s, h| s.start = h, h)))
                .child(label("to"))
                .child(hour(schedule.end, move |h| set(|s, h| s.end = h, h)))
                .children(overnight.then(|| small("next day"))),
        )
        .child(note("On these days and hours each window switches to this space, unless you changed space in the last hour. No days, no schedule."))
}

pub fn new_space_panel(ui: Ui) -> AnyElement {
    if ui.space_draft.with_untracked(Option::is_none) {
        ui.space_draft.set(read(ui, Browser::new_space_draft));
    }
    let profiles = read(ui, |b| b.core.disk.profiles().unwrap_or_default()).unwrap_or_default();
    let names: Vec<String> = profiles.iter().map(|p| p.name.clone()).collect();
    let themes = space_themes(ui);
    let new_profile = move || {
        view()
            .flex_col()
            .gap_2()
            .child(note("Starts empty, with its own logins, cookies, site data, history and bookmarks."))
            .child(section("Profile Name"))
            .child(field(ui, "Profile Name", |d| d.profile_name.clone(), |d, v| d.profile_name = v))
            .child(super::profiles::name_note(move || draft(ui, |d| d.profile_name.clone()).unwrap_or_default(), names.clone()))
            .child(section("Profile Colour"))
            .child(dynamic(move || draft(ui, |d| swatches(ui, &d.profile_color, false, |d, c| d.profile_color = c))))
    };
    popover()
        .child(heading(ui, title("New Space")))
        .child(note(NEW_SPACE_NOTE))
        .child(section("Profile"))
        .child(dynamic(move || draft(ui, |d| profile_rows(ui, &profiles, d.profile))))
        .child(when(move || draft(ui, |d| d.profile.is_none()) == Some(true), new_profile))
        .child(section("Space Name"))
        .child(field(ui, "Space Name", |d| d.name.clone(), |d, v| d.name = v))
        .child(section("Colour"))
        .child(dynamic(move || draft(ui, |d| swatches(ui, &d.color, true, |d, c| d.color = c))))
        .child(custom_color(ui))
        .child(section("Icon"))
        .child(dynamic(move || draft(ui, |d| icon_grid(ui, d))))
        .child(section("Theme"))
        .child(dynamic(move || draft(ui, |d| theme_row(ui, themes.clone(), d.theme.as_ref()))))
        .child(separate_row(ui))
        .child(footer(ui, "Create Space", close_pill(ui)))
        .into_element()
}

/// The space's form, or the question before its own sign-ins are deleted in its place.
pub fn space_panel(ui: Ui) -> AnyElement {
    let asking = move || draft(ui, sharing).flatten().is_some_and(|question| ui.confirm.with(|c| c.as_ref() == Some(&question)));
    when(asking, move || sharing_panel(ui)).otherwise(move || space_form(ui)).into_element()
}

fn sharing_panel(ui: Ui) -> AnyElement {
    let name = draft(ui, |d| d.name.clone()).unwrap_or_default();
    let keep = move || {
        edit_draft(ui, |d| d.separate = true);
        ui.confirm.set(None);
    };
    let first = element_ref();
    let cancel = pill("Cancel", keep).element_ref(&first);
    drop(set_timeout(std::time::Duration::ZERO, move || first.focus()));
    popover().child(heading(ui, title("Edit Space"))).child(note(share_question(&name))).child(footer(ui, "Delete and Save", cancel)).into_element()
}

fn space_form(ui: Ui) -> AnyElement {
    let Some((current, snapshots)) = read(ui, |b| (b.model.current_space().map(SpaceDraft::edit), b.snapshots())) else {
        return view().into_element();
    };
    let target = |d: &SpaceDraft| (d.editing, d.private);
    if ui.space_draft.with_untracked(|d| d.as_ref().map(target)) != current.as_ref().map(target) {
        ui.space_draft.set(current);
    }
    let private = ui.space_draft.with_untracked(|d| d.as_ref().is_some_and(|d| d.private));
    let renaming = ui
        .rename_for
        .with_untracked(|t| t.strip_prefix("snapshot ").and_then(|id| id.parse::<store::Id>().ok()))
        .filter(|id| snapshots.iter().any(|s| s.id == *id));
    let mut body = popover()
        .child(heading(ui, title("Edit Space")))
        .child(note("Rename the space, give it another colour, icon or theme, or schedule it."))
        .child(section("Name"))
        .child(field(ui, "Name", |d| d.name.clone(), |d, v| d.name = v));
    if !private {
        body = body.child(section("Colour")).child(dynamic(move || draft(ui, |d| swatches(ui, &d.color, true, |d, c| d.color = c)))).child(custom_color(ui));
    }
    body = body.child(section("Icon")).child(dynamic(move || draft(ui, |d| icon_grid(ui, d))));
    if !private {
        let themes = space_themes(ui);
        body = body.child(section("Theme")).child(dynamic(move || draft(ui, |d| theme_row(ui, themes.clone(), d.theme.as_ref())))).child(separate_row(ui));
    }
    body = if private {
        body.child(note("A private space has no schedule or snapshots."))
    } else {
        body.child(section("Schedule")).child(dynamic(move || draft(ui, |d| schedule_rows(ui, d.schedule))))
    };
    body = body.child(footer(ui, "Save", close_pill(ui)));
    body = body.children(ui.snap.with_untracked(|s| s.space).and_then(|key| super::profiles::space_delete(ui, key)));
    let rows: Vec<AnyElement> = snapshots
        .into_iter()
        .map(|saved| {
            let id = saved.id;
            if renaming == Some(id) {
                return snapshot_rename(ui, id, &saved.name).into_element();
            }
            let (a, b, c, name) = (saved.clone(), saved.clone(), saved.clone(), saved.name.clone());
            line(saved.name.clone())
                .child(small(crate::browser::spaces::date(saved.created_at)))
                .child(pill("Restore in New Space", move || act(ui, |br| br.restore_snapshot(&a, true))))
                .child(pill("Restore in This Space", move || act(ui, |br| br.restore_snapshot(&b, false))))
                .child(pill("Rename", move || {
                    ui.rename_for.set(format!("snapshot {id}"));
                    ui.rename.set(name.clone());
                    act(ui, |_| {});
                }))
                .child(super::confirmed(ui, format!("snapshot{}", saved.id), "Delete", move || act(ui, |br| br.delete_snapshot(&c))))
                .into_element()
        })
        .collect();
    let empty = rows.is_empty().then(|| note("Save a space with “Save Space as Snapshot”"));
    body.child(
        view()
            .flex_row()
            .items_center()
            .child(section("Snapshots").flex_1())
            .child(accent_pill("Save Space as Snapshot", move || act(ui, Browser::save_snapshot))),
    )
    .children(empty)
    .child(view().flex_col().children(rows))
    .child(super::profiles::switcher(ui))
    .into_element()
}

fn snapshot_rename(ui: Ui, id: store::Id, name: &str) -> View {
    let done = move || {
        ui.rename_for.set(String::new());
        ui.rename.set(String::new());
    };
    super::panels::rename_row(ui, format!("snapshot {id}"), name, move |name| {
        done();
        act(ui, |b| b.rename_snapshot(id, &name));
    })
    .child(pill("Cancel", move || {
        done();
        act(ui, |_| {});
    }))
}

/// What Return and Delete do on the focused row of a Library list, said once under it while
/// `query` is its search.
pub(super) fn key_hints(ui: Ui, query: Signal<String>) -> AnyElement {
    dynamic(move || {
        let row = ui.library_focus.get().map(|f| match f {
            Focused::Mark(_) => RowKind::Bookmark,
            Focused::Visit(_) => RowKind::Visit,
        });
        Some(grouped::hint_row(&library::footer_hints(REMOVE_KEY, row, query.get().trim())).pt_1())
    })
}

fn section_rows(name: &'static str, rows: Vec<AnyElement>) -> Option<View> {
    (!rows.is_empty()).then(|| view().flex_col().gap(px(1.)).child(section(name)).children(rows))
}

fn library_links(ui: Ui, reading_list: bool, private: bool, counts: Counts, query: &str) -> Option<View> {
    let link = |glyph: &'static str, name: &'static str, shelf: Shelf, panel: Panel| {
        if !browser_core::library::matches(query, name, "") {
            return None;
        }
        let row = super::panels::named_row(glyph, name, None, move || super::show(ui, panel)).relative().child(tarn_nsh_shared::grouped::rule());
        let row = match shelf {
            Shelf::Memory => row.child(dynamic(move || ui.memory_used.get().map(grouped::quiet_count))),
            _ => row.children(counts.label(shelf).map(grouped::quiet_count)),
        };
        Some(grouped::raised_when_focused(row))
    };
    let links = [
        link("history", "History", Shelf::History, Panel::History),
        link("bookmark", "Bookmarks", Shelf::Bookmarks, Panel::Bookmarks(None)),
        reading_list.then(|| link("book-open", "Reading List", Shelf::ReadingList, Panel::ReadingList)).flatten(),
        link("circle-arrow-down", "Downloads", Shelf::Downloads, Panel::Downloads),
        (!private).then(|| link("group", "Snapshots", Shelf::Snapshots, Panel::Space)).flatten(),
        link("gauge", "Memory", Shelf::Memory, Panel::Memory),
        (!private).then(|| link("pencil", "Notes", Shelf::Notes, Panel::Notes)).flatten(),
        (!private).then(|| link("file-text", "Snippets", Shelf::Snippets, Panel::SnippetList)).flatten(),
        (!private).then(|| link("layout-grid", "Easels", Shelf::Easels, Panel::Easels)).flatten(),
    ];
    let links: Vec<_> = links.into_iter().flatten().collect();
    (!links.is_empty()).then(|| view().flex_col().pt_3().child(section(LIBRARY)).child(crate::controls::group().children(links)))
}

fn library_results(ui: Ui, history: &[store::HistoryEntry], home: (Counts, bool, bool), query: &str) -> View {
    let (counts, reading_list, private) = home;
    let Some(found) = read(ui, |b| b.library_search(query, history)) else {
        return view();
    };
    let shelves = library_links(ui, reading_list, private, counts, query);
    let nothing = !query.is_empty() && found.is_empty() && shelves.is_none();
    let tabs: Vec<AnyElement> = found
        .tabs
        .into_iter()
        .map(|(key, name, url)| {
            let host = url::Url::parse(&url).ok().and_then(|u| u.host_str().map(str::to_owned)).unwrap_or_default();
            grouped::raised_when_focused(super::panels::library_row(ui, Some(SharedString::from(name.clone())), &host, name, move || {
                open_item(ui, move |b| b.activate(key));
            }))
            .into_element()
        })
        .collect();
    let open = (query.is_empty() || !tabs.is_empty()).then(|| {
        let empty = (query.is_empty() && tabs.is_empty()).then(|| note("No open tabs"));
        view()
            .flex_col()
            .gap(px(1.))
            .child(
                view()
                    .flex_row()
                    .items_end()
                    .justify_between()
                    .child(section(OPEN_TABS))
                    .child(small(found.tab_count.to_string()).text_color(Theme::faint()).px_2().pb_2()),
            )
            .children(empty)
            .children(tabs)
    });
    let links = |rows: Vec<crate::browser::library::Link>| -> Vec<AnyElement> {
        rows.into_iter().map(|link| super::panels::link_row(ui, link, None).into_element()).collect()
    };
    let downloads: Vec<AnyElement> = found.downloads.into_iter().map(|d| super::panels::saved_download(ui, d)).collect();
    view()
        .flex_col()
        .gap_3()
        .children(open)
        .children(section_rows("Bookmarks", links(found.bookmarks)))
        .children(section_rows("History", links(found.history)))
        .children(section_rows("Downloads", downloads))
        .children(nothing.then(|| super::panels::no_results(query)))
        .children(shelves)
}

#[derive(Clone, Copy)]
struct Notes(Ui);

impl tarn_nsh_shared::snippets::Host for Notes {
    fn profile(self) -> Option<store::Id> {
        read(self.0, |b| b.model.profile().filter(|(private, _)| !private).map(|(_, id)| id)).flatten()
    }
    fn with_store<R>(self, f: impl FnOnce(&store::Store) -> R) -> R {
        f(&super::core().disk)
    }
    fn changed(self) {
        act(self.0, |b| b.snippets_changed());
    }
    fn warn(self, text: String) {
        act(self.0, |b| b.show_toast_as(browser_core::toast::Tone::Warning, text, None));
    }
}

impl tarn_nsh_shared::notes::Host for Notes {
    fn profile(self) -> Option<store::Id> {
        tarn_nsh_shared::snippets::Host::profile(self)
    }
    fn with_store<R>(self, f: impl FnOnce(&store::Store) -> R) -> R {
        tarn_nsh_shared::snippets::Host::with_store(self, f)
    }
    fn ask(self, note: &store::Note) {
        super::assistant::open(self.0, false);
        self.0.chat.attach_note(super::assistant::Host(self.0), note);
    }
    fn export(self, markdown: String) {
        let ui = self.0;
        let dialog = FileDialog::new()
            .file_name(browser_core::notes::EXPORT_NAME)
            .filter(FileFilter::new("Markdown", ["md"]))
            .directory(webview::session::downloads_dir());
        ui.root.run(|| {
            drop(spawn(async move {
                let said = match dialog.save_file().await {
                    Ok(None) => return,
                    Ok(Some(path)) if std::fs::write(&path, markdown).is_ok() => "Notes exported",
                    _ => "The notes could not be exported",
                };
                act(ui, |b| b.show_toast(said, None));
            }))
        });
    }
}

pub fn notes_panel(ui: Ui) -> AnyElement {
    popover().child(heading(ui, title("Notes"))).child(tarn_nsh_shared::notes::pane(Notes(ui))).into_element()
}

impl tarn_nsh_shared::easels::Host for Notes {
    fn profile(self) -> Option<store::Id> {
        tarn_nsh_shared::snippets::Host::profile(self)
    }
    fn with_store<R>(self, f: impl FnOnce(&store::Store) -> R) -> R {
        tarn_nsh_shared::snippets::Host::with_store(self, f)
    }
    fn open(self, url: &str) {
        super::show(self.0, Panel::None);
        act(self.0, |b| b.open_url(url));
    }
    fn level_of(self, url: &url::Url) -> shield::ShieldLevel {
        read(self.0, |b| b.model.profile().and_then(|(private, id)| b.core.level(private, id, Some(url)))).flatten().unwrap_or(shield::ShieldLevel::Lockdown)
    }
    fn refresh(self, step: RefreshStep) {
        match step {
            RefreshStep::Load { run, url } => {
                let window = self.0.window;
                let rules = read(self.0, |b| {
                    let (private, id) = b.model.profile()?;
                    Some(Rules { store: Some(b.store_prop_in(private, id, None)), shown_in: Some(window), ..super::assistant::hidden_rules(b)? })
                });
                match rules.flatten() {
                    Some(rules) => self.0.root.run(|| drop(spawn(refresh_clip(self, run, url, rules)))),
                    None => self.0.live.skipped(self, run),
                }
            }
            RefreshStep::Close { run } => drop(run_on_main_thread(move || browse::close(browse::LIVE | run))),
        }
    }
}

async fn refresh_clip(notes: Notes, run: u64, url: url::Url, rules: Rules) {
    let live = notes.0.live;
    let (tx, rx) = oneshot::channel();
    if run_on_main_thread(move || browse::load(browse::LIVE | run, url, rules, tx)).await.is_err() {
        return live.skipped(notes, run);
    }
    let shown = match rx.await {
        Ok(Seen::Shown(shown)) => shown,
        Ok(_) => return live.skipped(notes, run),
        Err(_) => return,
    };
    let (tx, rx) = oneshot::channel();
    if run_on_main_thread(move || browse::still(browse::LIVE | run, tx)).await.is_err() {
        return live.skipped(notes, run);
    }
    match rx.await {
        Ok(Seen::Read(_, png)) => live.taken(notes, run, &shown, Some(png.as_str()).filter(|p| !p.is_empty())),
        Ok(_) => live.skipped(notes, run),
        Err(_) => {}
    }
}

pub fn easels_panel(ui: Ui) -> AnyElement {
    cleanup(move || ui.live.stop(Notes(ui)));
    popover()
        .child(heading(ui, title("Easels")))
        .child(tarn_nsh_shared::easels::pane(Notes(ui), ui.live))
        .child(
            native(browse::SLOT)
                .prop("window", JsonValue::from(ui.window))
                .absolute()
                .left(px(0.))
                .top(px(0.))
                .w(px(HIDDEN_VIEW.0))
                .h(px(HIDDEN_VIEW.1))
                .opacity(0.),
        )
        .into_element()
}

pub fn snippets_panel(ui: Ui) -> AnyElement {
    popover().child(heading(ui, title("Snippets"))).child(tarn_nsh_shared::snippets::pane(Notes(ui))).into_element()
}

pub fn library_panel(ui: Ui) -> AnyElement {
    let history = std::rc::Rc::new(read(ui, Browser::library_history).unwrap_or_default());
    let Some(home) = read(ui, |b| {
        let (counts, reading_list) = b.library_home();
        (counts, reading_list, b.model.private())
    }) else {
        return view().into_element();
    };
    ui.memory_used.set(home.0.label(Shelf::Memory));
    let results = dynamic(move || {
        let query = ui.library_query.get();
        Some(library_results(ui, &history, home, query.trim()))
    });
    popover()
        .child(super::panels::heading(
            ui,
            view().flex_row().items_center().gap_2().flex_1().child(title(LIBRARY).flex_1()).child(grouped::well(super::panels::search_field(ui))),
        ))
        .child(results)
        .child(grouped::hint_row(&library::footer_hints(REMOVE_KEY, None, "")).pt_1())
        .into_element()
}

pub fn memory_panel(ui: Ui) -> AnyElement {
    let Some(rows) = read(ui, |b| {
        let costs = b.tab_costs();
        let live: std::collections::HashSet<_> = b.model.lifecycle.live().collect();
        b.model
            .tabs
            .iter()
            .map(|t| {
                let key = b.model.key(t);
                let host = b.page_url(key).and_then(|u| u.host_str().map(str::to_owned)).unwrap_or_default();
                (
                    key,
                    crate::snapshot::tab_label(t, b, key),
                    host,
                    memory::detail(costs.get(&key).copied(), !live.contains(&key)),
                    live.contains(&key) && b.model.active != Some(key) && !b.in_split(key),
                )
            })
            .collect::<Vec<_>>()
    }) else {
        return view().into_element();
    };
    let items: Vec<AnyElement> = rows
        .into_iter()
        .map(|(key, name, host, detail, sleepable)| {
            view()
                .flex_row()
                .items_center()
                .gap(px(10.))
                .h(px(44.))
                .px_2()
                .child(site_tile(ui, &host, 16.))
                .child(view().flex_col().flex_1().child(label(name).truncate()).child(small(detail)))
                .children(sleepable.then(|| pill("Sleep Tab", move || act(ui, |b| b.sleep_tab(key)))))
                .into_element()
        })
        .collect();
    popover()
        .child(super::panels::heading(
            ui,
            view().flex_row().items_center().flex_1().child(title("Memory")).child(view().flex_1()).child(pill("Sleep all inactive tabs", move || act(ui, Browser::sleep_inactive_tabs))),
        ))
        .child(note("Memory and CPU of each tab's web content process over the last minute, read from /proc. Tabs WebKitGTK runs in one process each show its total; a tab whose process could not be told apart is not measured."))
        .child(view().flex_col().children(items))
        .into_element()
}

pub fn reading_list_panel(ui: Ui) -> AnyElement {
    folder_panel(ui, READING_LIST, "Nothing saved yet. Save for Later files the page here.", ("Archived Tabs", Panel::Archived))
}

pub fn archived_panel(ui: Ui) -> AnyElement {
    folder_panel(
        ui,
        ARCHIVE_FOLDER,
        "Nothing archived. Settings › Browsing › Tabs can close tabs you have not opened for a while.",
        ("Reading List", Panel::ReadingList),
    )
}

/// The pages in the bookmark folder `name`, to open or remove; `other` names the sibling panel.
fn folder_panel(ui: Ui, name: &'static str, empty: &'static str, other: (&'static str, Panel)) -> AnyElement {
    let items: Vec<AnyElement> = read(ui, |b| b.folder_pages(name))
        .unwrap_or_default()
        .into_iter()
        .map(|b| {
            let url = b.url.clone().unwrap_or_default();
            let host = url::Url::parse(&url).ok().and_then(|u| u.host_str().map(str::to_owned)).unwrap_or_default();
            let open = url.clone();
            let name = if b.title.is_empty() { url.clone() } else { b.title.clone() };
            super::panels::library_row(ui, Some(SharedString::from(b.title.clone())), &host, name, move || {
                let url = open.clone();
                open_item(ui, move |br| {
                    br.new_tab(&url);
                });
            })
            .child(super::panels::copy_link(ui, "Copy Link", url))
            .child(crate::controls::icon_button(icons::TRASH, "Remove", move || act(ui, |br| br.remove_bookmark(b.id))))
            .into_element()
        })
        .collect();
    let count = items.len();
    let empty = items.is_empty().then(|| note(empty));
    popover()
        .child(super::panels::heading(
            ui,
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .flex_1()
                .child(super::panels::counted(name, count))
                .child(pill(other.0, move || super::show(ui, other.1)))
                .child(pill("Bookmarks", move || super::show(ui, Panel::Bookmarks(None))))
                .child(pill("History", move || super::show(ui, Panel::History))),
        ))
        .children(empty)
        .child(view().flex_col().gap(px(2.)).children(items))
        .into_element()
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MarkEdit {
    Rename(store::Id),
    Move(store::Id),
}

pub fn open_bookmarks(ui: Ui, folder: Option<store::Id>, edit: Option<store::Id>) {
    if ui.panel.get_untracked() != Panel::Bookmarks(folder) {
        super::show(ui, Panel::Bookmarks(folder));
    }
    ui.mark_query.set(String::new());
    ui.mark_edit.set(edit.map(MarkEdit::Rename));
    act(ui, |_| {});
}

pub fn bookmark_tab(ui: Ui, key: Option<browser_core::tabs::TabKey>) {
    let mut id = None;
    act(ui, |b| id = b.bookmark_tab(key));
    let Some(id) = id else { return };
    let parent = read(ui, |b| b.bookmarks().into_iter().find(|m| m.id == id).and_then(|m| m.parent_id)).flatten();
    open_bookmarks(ui, parent, Some(id));
}

pub fn bookmark_all_tabs(ui: Ui) {
    let mut folder = None;
    act(ui, |b| folder = b.bookmark_all_tabs());
    if folder.is_some() {
        open_bookmarks(ui, None, folder);
    }
}

fn mark_row(ui: Ui, marks: &[Bookmark], mark: &Bookmark, edit: Option<MarkEdit>, actions: bool) -> AnyElement {
    let (id, parent) = (mark.id, mark.parent_id);
    let name = bookmarks::title_or_host(&mark.title, mark.url.as_deref().unwrap_or_default());
    let edit_button = |glyph: &'static str, tip: &'static str, next: MarkEdit| {
        crate::controls::icon_button(glyph, tip, move || {
            ui.mark_edit.set(if ui.mark_edit.get_untracked() == Some(next) { None } else { Some(next) });
        })
    };
    let row = match &mark.url {
        Some(url) => {
            let host = url::Url::parse(url).ok().and_then(|u| u.host_str().map(str::to_owned)).unwrap_or_default();
            let open = url.clone();
            super::panels::library_row(ui, Some(SharedString::from(name.clone())), &host, name.clone(), move || {
                let url = open.clone();
                open_item(ui, move |b| b.open_bookmark(&url));
            })
            .child(super::panels::copy_link(ui, "Copy Link", url.clone()))
        }
        None => crate::controls::row(Some(SharedString::from(name.clone())), move || super::show(ui, Panel::Bookmarks(Some(id))))
            .h(px(30.))
            .child(view().w(px(16.)).items_center().text_color(Theme::muted()).child(icons::icon(icons::FOLDER, 15.)))
            .child(label(name.clone()).flex_1().truncate()),
    };
    let row = focus_row(ui, row, Focused::Mark(id));
    if !actions {
        let actions_width = 3. * tarn_nsh_shared::controls::target_size() + 2. * 8.;
        return row.child(view().w(px(actions_width)).flex_none()).into_element();
    }
    let alone = mark.url.is_some() || !marks.iter().any(|m| m.parent_id == Some(id));
    let deletion = crate::controls::icon_button(icons::TRASH, "Delete", move || {
        ui.confirm.set(Some(format!("bookmark {id}")));
        act(ui, |_| {});
    });
    let asked = ui.confirm.with_untracked(|c| c.as_deref() == Some(format!("bookmark {id}").as_str())).then(|| {
        view()
            .flex_row()
            .items_center()
            .gap_2()
            .child(note(if alone { format!("Delete “{name}”?") } else { format!("Delete “{name}” and everything in it?") }))
            .child(crate::controls::accent_pill("Delete", move || {
                ui.confirm.set(None);
                act(ui, |b| b.delete_bookmark(id));
            }))
            .child(pill("Cancel", move || {
                ui.confirm.set(None);
                act(ui, |_| {});
            }))
    });
    let row = row
        .child(edit_button(icons::PENCIL, "Rename", MarkEdit::Rename(id)))
        .child(edit_button(icons::FOLDER_OPEN, "Move to Folder", MarkEdit::Move(id)))
        .child(deletion);
    let editor = match edit {
        Some(MarkEdit::Rename(e)) if e == id => Some(super::panels::rename_row(ui, format!("bookmark {id}"), &mark.title, move |title| {
            ui.mark_edit.set(None);
            act(ui, |b| {
                let stored = b.bookmarks().into_iter().find(|m| m.id == id).map(|m| m.title);
                if stored.as_deref() != Some(title.trim()) {
                    b.rename_bookmark(id, &title);
                }
            });
        })),
        Some(MarkEdit::Move(e)) if e == id => {
            let to = move |target: Option<store::Id>| {
                move || {
                    ui.mark_edit.set(None);
                    act(ui, |b| b.move_bookmark(id, target));
                }
            };
            let mut targets = vec![pill("Bookmarks", to(None)).disabled(parent.is_none()).into_element()];
            targets.extend(
                bookmarks::move_targets(marks, id)
                    .into_iter()
                    .map(|f| pill(bounded_title(&f.title), to(Some(f.id))).disabled(parent == Some(f.id)).into_element()),
            );
            let searching = ui.mark_query.with_untracked(|q| !q.trim().is_empty());
            let step = |name: &'static str, up: bool| {
                let to = bookmarks::step(marks, id, up).filter(|_| !searching);
                pill(name, move || {
                    if let Some((target, place)) = to {
                        act(ui, move |b| b.drop_bookmark(id, target, place));
                    }
                })
                .disabled(to.is_none())
            };
            let order = view().flex_row().gap_2().child(step("Move Up", true)).child(step("Move Down", false));
            Some(view().flex_col().gap_1().child(order).child(note("Move to folder")).child(view().flex_row().flex_wrap().gap_2().children(targets)))
        }
        _ => asked,
    };
    view().flex_col().child(row).children(editor.map(|e| e.pl(px(34.)).py_1())).into_element()
}

fn mark_list(ui: Ui, folder: Option<store::Id>) -> AnyElement {
    dynamic(move || {
        ui.rev.get();
        let query = ui.mark_query.get();
        let edit = ui.mark_edit.get();
        let marks = untracked(|| read(ui, Browser::bookmarks)).unwrap_or_default();
        let rows = |list: Vec<&Bookmark>, actions: bool| list.into_iter().map(|m| mark_row(ui, &marks, m, edit, actions)).collect::<Vec<_>>();
        let query = query.trim();
        let mut out = view().flex_col().gap(px(2.));
        if !query.is_empty() {
            let found = rows(bookmarks::search(&marks, query, MAX_FOUND), true);
            let none = found.is_empty().then(|| note(format!("No results for “{}”", bounded_title(query))));
            return Some(out.children(none).children(found));
        }
        let recent = if folder.is_none() { rows(bookmarks::recent(&marks, bookmarks::RECENT), false) } else { Vec::new() };
        if !recent.is_empty() {
            out = out.child(section("Recent")).children(recent).child(section("All Bookmarks"));
        }
        let inside = rows(marks.iter().filter(|m| m.parent_id == folder).collect(), true);
        let empty = inside.is_empty().then(|| note(if folder.is_none() { "No bookmarks yet" } else { "This folder is empty" }));
        Some(out.children(empty).children(inside))
    })
}

pub fn bookmarks_panel(ui: Ui, folder: Option<store::Id>) -> AnyElement {
    let marks = read(ui, Browser::bookmarks).unwrap_or_default();
    let current = folder.and_then(|id| marks.iter().find(|m| m.id == id));
    let name = current.map_or_else(|| "Bookmarks".to_owned(), |m| bounded_title(&m.title));
    let parent = current.and_then(|m| m.parent_id);
    let back = folder.is_some().then(|| crate::controls::icon_button(icons::CHEVRON_LEFT, "Back", move || super::show(ui, Panel::Bookmarks(parent))));
    let count = marks.iter().filter(|m| m.parent_id == folder).count();
    let new_folder = pill(bookmarks::NEW_FOLDER, move || {
        let mut id = None;
        act(ui, |b| id = b.new_bookmark_folder(folder));
        ui.mark_query.set(String::new());
        ui.mark_edit.set(id.map(MarkEdit::Rename));
        act(ui, |_| {});
    });
    popover()
        .child(super::panels::heading(
            ui,
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .flex_1()
                .children(back)
                .child(super::panels::counted(&name, count))
                .child(new_folder)
                .child(pill("Bookmark All Tabs", move || bookmark_all_tabs(ui)))
                .child(pill("History", move || super::show(ui, Panel::History))),
        ))
        .child(grouped::well(super::text_field(ui.mark_query, "Search bookmarks", 260.)))
        .child({
            bind_row_keys(ui, ui.mark_query);
            mark_list(ui, folder)
        })
        .child(key_hints(ui, ui.mark_query))
        .into_element()
}
