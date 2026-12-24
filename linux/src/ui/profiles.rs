// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use browser_core::command::ENGINES;
use browser_core::profiles::NewProfile;
use browser_core::space_card::{name_too_long, profile_color_index, profile_color_name};
use browser_core::space_share;
use nsh_core::file_dialog::{FileFilter, SaveDialog};
use nsh_core::prelude::*;
use shield::ShieldLevel;
use store::Id;

use super::panels::{heading, levels, menu_row, popover, section};
use super::tools::{line, note};
use super::{Panel, Ui, act, confirmed, read, show};
use crate::browser::profiles::SpaceKey;
use crate::controls::{accent_pill, body, group, label, pill, segmented, small, switch, title};
use crate::icons;
use crate::theme::Theme;
use tarn_nsh_shared::theme::PROFILE_COLORS;

const SWATCH: f32 = 24.;

#[derive(Clone, Debug, PartialEq)]
pub struct Form {
    color: Option<usize>,
    level: ShieldLevel,
    engine: usize,
    share: Option<Id>,
    pub(super) error: Option<String>,
}

impl Default for Form {
    fn default() -> Form {
        Form { color: profile_color_index(None, &PROFILE_COLORS), level: ShieldLevel::Standard, engine: 0, share: None, error: None }
    }
}

fn open(ui: Ui, editing: Option<Id>) {
    ui.panel.set(Panel::None);
    show(ui, Panel::Card(editing));
}

pub fn open_profile_card(ui: Ui, editing: Option<Id>) {
    let profile = editing.and_then(|id| read(ui, |b| b.core.disk.profile(id).ok()).flatten());
    if editing.is_some() && profile.is_none() {
        return;
    }
    ui.form.set(Form { color: profile_color_index(profile.as_ref().map(|p| p.color.as_str()), &PROFILE_COLORS), ..Form::default() });
    ui.card_name.set(profile.map(|p| p.name).unwrap_or_default());
    open(ui, editing);
}

fn update(ui: Ui, f: impl FnOnce(&mut Form)) {
    ui.form.update(|form| {
        f(form);
        form.error = None;
    });
    act(ui, |_| {});
}

fn swatches(ui: Ui, selected: Option<usize>, none: bool, pick: fn(&mut Form, Option<usize>)) -> View {
    let swatch = move |ix: Option<usize>| {
        let (name, fill) = match ix {
            Some(ix) => (PROFILE_COLORS[ix].0, Theme::profile_color(PROFILE_COLORS[ix].0).unwrap_or(Theme::faint())),
            None => ("No Color", Theme::control()),
        };
        let on = selected == ix;
        crate::controls::pressable(name.to_owned(), move || update(ui, |f| pick(f, ix)))
            .w(px(SWATCH))
            .h(px(SWATCH))
            .flex_none()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(fill)
            .border_1()
            .border_color(if on { Theme::text() } else { Theme::hairline() })
            .selected(on)
            .text_color(Theme::on_fill(fill))
            .children(on.then(|| icons::icon(icons::CHECK, 13.)))
            .into_element()
    };
    let all: Vec<AnyElement> = none.then_some(None).into_iter().chain((0..PROFILE_COLORS.len()).map(Some)).map(swatch).collect();
    view().flex_row().flex_wrap().gap_2().children(all)
}

/// Says so while the typed profile name is too long or another profile's (`space_card::profile_name_note`).
pub(super) fn name_note(typed: impl Fn() -> String + 'static, names: Vec<String>) -> AnyElement {
    dynamic(move || browser_core::space_card::profile_name_note(&typed(), names.iter().map(String::as_str)).map(|text| note(text).text_color(Theme::warning())))
}

fn field(ui: Ui, name: &str, value: Signal<String>) -> View {
    view().flex_col().gap_1().child(small(name.to_owned())).child(super::text_field(value, name, 320.).on_submit(move |_: &str| confirm(ui)))
}

fn profile_card(ui: Ui, editing: Option<Id>) -> View {
    let form = ui.form.get_untracked();
    let others = read(ui, |b| b.saved_profiles()).unwrap_or_default();
    let (title_text, subtitle) = match editing {
        Some(_) => ("Edit Profile", "Rename the profile or give it another colour."),
        None => ("Create Profile", "Each profile keeps its own logins, cookies, site data, history, bookmarks and tabs."),
    };
    let mut body = view()
        .flex_col()
        .gap_3()
        .child(note(subtitle))
        .child(field(ui, "Name", ui.card_name))
        .child(name_note(move || ui.card_name.get(), others.iter().filter(|p| Some(p.id) != editing).map(|p| p.name.clone()).collect()))
        .child(view().flex_col().gap_1().child(small("Color")).child(swatches(ui, form.color, editing.is_some(), |f, ix| f.color = ix)));
    if editing.is_none() {
        let engines: Vec<(usize, String)> = ENGINES.iter().enumerate().map(|(ix, e)| (ix, e.name.to_owned())).collect();
        body = body
            .child(section("Protection and Search"))
            .child(segmented("profile-shield", levels(), form.level, move |level| update(ui, move |f| f.level = level)))
            .child(segmented("profile-engine", engines, form.engine, move |ix| update(ui, move |f| f.engine = ix)))
            .child(note("How strictly this profile blocks trackers, and where it searches. Both can be changed later in Settings."));
        if !others.is_empty() {
            let first = others.first().map(|p| p.id);
            let shared = form.share;
            body = body.child(group().child(switch(shared.is_some(), "Share data with another profile", move || {
                update(ui, move |f| f.share = if shared.is_some() { None } else { first })
            })));
            body = body.child(note("Both profiles use the same logins, cookies and site data, so sites can link them. Deleting data in either, or choosing Lockdown in the one whose data is shared, clears it for both."));
            if shared.is_some() {
                let rows: Vec<AnyElement> =
                    others.iter().map(|p| profile_choice(ui, p, shared == Some(p.id), |f, id| f.share = Some(id)).into_element()).collect();
                body = body.child(group().children(rows));
            }
        }
    }
    let confirm_name = if editing.is_some() { "Save" } else { "Create Profile" };
    popover()
        .child(heading(ui, title(title_text)))
        .child(body)
        .children(form.error.map(|e| note(e).text_color(Theme::warning())))
        .child(footer(ui, confirm_name))
}

fn profile_choice(ui: Ui, p: &store::Profile, on: bool, pick: fn(&mut Form, Id)) -> nsh_base::ButtonElement {
    let id = p.id;
    crate::controls::row(p.name.clone(), move || update(ui, move |f| pick(f, id)))
        .bg(if on { Theme::selected() } else { Theme::clear() })
        .selected(on)
        .child(dot(&p.color))
        .child(label(engine::view_policy::title(&p.name)).flex_1().truncate())
        .children(on.then(|| icons::icon(icons::CHECK, 13.)))
}

pub(super) fn dot(color: &str) -> View {
    view().w(px(10.)).h(px(10.)).flex_none().rounded_full().bg(Theme::profile_color(color).unwrap_or(Theme::faint()))
}

fn footer(ui: Ui, confirm_name: &'static str) -> View {
    view().flex_row().items_center().gap_2().pt_2().child(view().flex_1()).child(pill("Cancel", move || show(ui, Panel::None))).child(
        accent_pill(confirm_name, move || confirm(ui)).disabled(move || name_too_long(&ui.card_name.get())).disabled_style(|s| s.text_color(Theme::faint())),
    )
}

fn confirm(ui: Ui) {
    let Panel::Card(editing) = ui.panel.get_untracked() else { return };
    let form = ui.form.get_untracked();
    let name = ui.card_name.get_untracked();
    if name_too_long(&name) {
        return;
    }
    let mut result: Result<(), String> = Ok(());
    act(ui, |b| {
        result = match editing {
            Some(id) if b.edit_profile(id, &name, profile_color_name(form.color, &PROFILE_COLORS)) => Ok(()),
            Some(_) => Err("Choose a name no other profile has.".to_owned()),
            None => b.create_profile(&new_profile(&form, &name, [name.as_str(), "", ""])),
        };
    });
    match result {
        Ok(()) => {
            show(ui, Panel::None);
            super::sync_others(ui);
        }
        Err(error) => {
            ui.form.update(|f| f.error = Some(error));
            act(ui, |_| {});
        }
    }
}

fn new_profile<'a>(form: &Form, name: &'a str, space: [&'a str; 3]) -> NewProfile<'a> {
    NewProfile { name, color: profile_color_name(form.color, &PROFILE_COLORS), level: form.level, engine: ENGINES[form.engine].name, share: form.share, space }
}

pub fn card_panel(ui: Ui, editing: Option<Id>) -> AnyElement {
    profile_card(ui, editing).into_element()
}

pub fn space_menu(ui: Ui, key: SpaceKey) -> AnyElement {
    let labels: Vec<(usize, String)> =
        ui.snap.with_untracked(|s| s.spaces.iter().filter(|x| x.shown).map(|x| (x.ix, browser_core::text::bounded_title(&x.label))).collect());
    let Some((name, state)) = read(ui, |b| {
        let ix = b.model.spaces.iter().position(|s| (s.private, s.space.id) == key)?;
        let s = &b.model.spaces[ix];
        let name = if s.private { "Private".to_owned() } else { engine::view_policy::title(&s.space.name) };
        let current = ix == b.model.space_ix;
        Some((
            name,
            browser_core::menus::Space {
                current,
                ix,
                switchable: if current { labels } else { Vec::new() },
                private: s.private,
                importable: !b.model.private(),
                hidden: s.space.hidden,
                hideable: b.model.can_hide_space(ix),
                deletable: b.model.can_delete_space(ix),
            },
        ))
    })
    .flatten() else {
        return view().into_element();
    };
    let deletable = state.deletable;
    let items = browser_core::menus::space(&state)
        .into_iter()
        .filter(|i| !matches!(i, browser_core::menus::Item::Command { command: browser_core::menus::Command::DeleteSpace, .. }))
        .collect();
    let run = move |command| {
        use browser_core::menus::Command as C;
        match command {
            C::SwitchSpace(ix) => {
                ui.panel.set(Panel::None);
                tarn_nsh_shared::motion::space_switch();
                act(ui, |b| b.switch_space_by_user(ix));
            }
            C::RenameSpace => show(ui, Panel::Space),
            C::EditSpace => edit_space(ui, key),
            C::NewSpace => show(ui, Panel::NewSpace),
            C::ShareSpace => share_space(ui, key),
            C::ShareAllSpaces => share_all_spaces(ui),
            C::ImportSpace => import_space(ui),
            C::HideSpace(hidden) => {
                ui.panel.set(Panel::None);
                act(ui, |b| b.set_space_hidden(key, hidden));
                super::sync_others(ui);
            }
            _ => {}
        }
    };
    popover()
        .child(heading(ui, title(format!("Space “{name}”")).truncate()))
        .children(super::panels::menu_rows(ui, items, std::rc::Rc::new(run)))
        .children(deletable.then(|| delete_row(ui, key)))
        .into_element()
}

#[derive(Clone, Copy)]
struct SharedSpaces(Ui);

impl tarn_nsh_shared::space_share::Host for SharedSpaces {
    fn target(self) -> Option<(Id, String)> {
        read(self.0, |b| space_share::target(&b.model, &b.core.disk)).flatten()
    }
    fn with_store<R>(self, f: impl FnOnce(&store::Store) -> R) -> R {
        f(&super::core().disk)
    }
    fn import(self, profile: Id, shared: Vec<space_share::Shared>, update: bool) {
        act(self.0, |b| b.import_spaces(profile, &shared, update));
        super::sync_others(self.0);
    }
    fn say(self, text: &str) {
        act(self.0, |b| b.show_toast(text, None));
    }
    fn confirmations(self) -> tarn_nsh_shared::confirm::Confirmations {
        self.0.confirmations
    }
}

pub fn open_space_files(ui: Ui, paths: &[std::path::PathBuf]) {
    match space_share::single(paths) {
        Ok(Some(path)) => tarn_nsh_shared::space_share::open(SharedSpaces(ui), path),
        Ok(None) => {}
        Err(notice) => act(ui, |b| b.show_toast(notice, None)),
    }
}

pub fn import_space(ui: Ui) {
    ui.panel.set(Panel::None);
    tarn_nsh_shared::space_share::pick(SharedSpaces(ui));
}

/// Saves the space as a `.tarnspace` file where the person picks; private spaces are refused.
pub fn share_space(ui: Ui, key: SpaceKey) {
    ui.panel.set(Panel::None);
    let Some((json, name)) = read(ui, |b| {
        let space = b.model.spaces.iter().find(|s| (s.private, s.space.id) == key)?;
        Some((space_share::export(b.core.store(space.private), space), space_share::file_name(&space.space.name)))
    })
    .flatten() else {
        return;
    };
    save_space_file(ui, json, name, "Space saved. Whoever opens the file in Tarn can add it, and a newer file updates it.");
}

/// Saves every space of the current profile that can be shared as one `.tarnspace` file.
pub fn share_all_spaces(ui: Ui) {
    ui.panel.set(Panel::None);
    let Some((json, name)) = read(ui, |b| {
        let (profile, name) = space_share::target(&b.model, &b.core.disk)?;
        Some((space_share::export_all(&b.core.disk, &b.model.spaces, profile), space_share::file_name_all(&name)))
    })
    .flatten() else {
        return act(ui, |b| b.show_toast("Switch to a space of the profile to share its spaces.", None));
    };
    save_space_file(ui, json, name, "Spaces saved. Whoever opens the file in Tarn can add them, and a newer file updates them.");
}

fn save_space_file(ui: Ui, json: Result<String, &'static str>, name: String, saved: &'static str) {
    let json = match json {
        Ok(json) => json,
        Err(e) => return act(ui, |b| b.show_toast(e, None)),
    };
    let dialog =
        SaveDialog::new().file_name(name).filter(FileFilter::new("Tarn Space", [space_share::EXTENSION])).directory(crate::webview::session::downloads_dir());
    ui.root.run(|| {
        drop(spawn(async move {
            let said = match pick_save_path(dialog).await {
                Ok(None) => return,
                Ok(Some(path)) if std::fs::write(&path, json).is_ok() => saved,
                _ => "The file could not be saved.",
            };
            act(ui, |b| b.show_toast(said, None));
        }))
    });
}

fn edit_space(ui: Ui, key: SpaceKey) {
    ui.panel.set(Panel::None);
    tarn_nsh_shared::motion::space_switch();
    act(ui, |b| {
        if let Some(ix) = b.model.spaces.iter().position(|s| (s.private, s.space.id) == key) {
            b.switch_space_by_user(ix);
        }
    });
    show(ui, Panel::Space);
}

pub fn space_delete(ui: Ui, key: SpaceKey) -> Option<View> {
    let deletable =
        read(ui, |b| b.model.spaces.iter().position(|s| (s.private, s.space.id) == key).is_some_and(|ix| b.model.can_delete_space(ix))).unwrap_or(false);
    deletable.then(|| delete_row(ui, key))
}

fn delete_row(ui: Ui, key: SpaceKey) -> View {
    // The last space of a profile takes the profile with it.
    let (profile, sign_ins) = read(ui, |b| {
        let ix = b.model.spaces.iter().position(|s| (s.private, s.space.id) == key)?;
        Some((b.model.profile_deleted_with(ix), browser_core::space_card::delete_note(&b.model.spaces[ix].space)))
    })
    .flatten()
    .unwrap_or_default();
    let delete = line("Delete Space…").child(confirmed(ui, format!("space {key:?}"), "Delete", move || {
        ui.panel.set(Panel::None);
        act(ui, |b| b.delete_space_or_profile(key, profile));
        super::sync_others(ui);
    }));
    let detail = if profile.is_some() {
        "The last space of its profile: deletes the profile too, with its spaces, tabs and history, and its cookies and website data unless another profile shares them."
    } else {
        "Deletes the space and all its tabs."
    };
    view().flex_col().gap_2().child(delete).child(note(format!("{detail}{sign_ins}")))
}

pub fn switcher(ui: Ui) -> View {
    let (profiles, current) = read(ui, |b| (b.saved_profiles(), b.current_profile())).unwrap_or_default();
    let rows: Vec<AnyElement> = profiles
        .into_iter()
        .map(|p| {
            let (id, on) = (p.id, current == Some(p.id));
            crate::controls::row(p.name.clone(), move || {
                ui.panel.set(Panel::None);
                act(ui, |b| b.switch_profile(id));
            })
            .selected(on)
            .child(dot(&p.color))
            .child(label(engine::view_policy::title(&p.name)).flex_1().truncate())
            .children(on.then(|| icons::icon(icons::CHECK, 13.)))
            .into_element()
        })
        .collect();
    view().flex_col().child(section("Profiles")).child(
        group().children(rows).child(menu_row("New Profile…", None, move || open_profile_card(ui, None))).child(menu_row(
            "Manage Profiles…",
            None,
            move || super::open_settings(ui, tarn_nsh_shared::panes::Pane::Profile),
        )),
    )
}

pub fn profiles_pane(ui: Ui) -> View {
    let profiles = read(ui, |b| b.saved_profiles()).unwrap_or_default();
    let deletable = profiles.iter().filter(|p| !p.is_private).count() > 1;
    let rows: Vec<AnyElement> = profiles
        .into_iter()
        .map(|p| {
            let id = p.id;
            let mut row = view()
                .flex_row()
                .items_center()
                .gap_2()
                .min_h(px(32.))
                .child(dot(&p.color))
                .child(body(engine::view_policy::title(&p.name)).flex_1().truncate());
            if p.is_private {
                row = row.child(small("Private, not saved"));
            }
            if p.is_dev {
                row = row.child(small("Developer"));
            }
            row = row.child(small(p.shield_level.label()));
            if !p.is_private {
                row = row.child(pill("Edit…", move || open_profile_card(ui, Some(id))));
            }
            if !p.is_private && deletable {
                row = row.child(confirmed(ui, format!("profile {id}"), "Delete", move || {
                    let mut deleted = false;
                    super::in_other_windows(ui, move |b| b.close_auth_of(id));
                    act(ui, |b| deleted = b.delete_profile(id));
                    if deleted {
                        super::sync::forget_stale_key(ui);
                        super::forget_chats();
                        browser_core::ext_package::remove_tree(&crate::data::root().join("extensions").join(id.to_string())).ok();
                        super::sync_others(ui);
                    }
                }));
            }
            row.into_element()
        })
        .collect();
    view()
        .flex_col()
        .child(view().flex_row().items_center().pt_3().child(section("Profiles").flex_1()).child(pill("New Profile…", move || open_profile_card(ui, None))))
        .child(view().flex_col().children(rows))
        .child(note("Delete removes a profile with its spaces, tabs, history and website data. Website data another profile shares stays for that profile."))
}
