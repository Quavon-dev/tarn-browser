// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::rc::Rc;

use browser_core::quick_links::{self, ADD, EDIT, Edit, MAX, MenuCommand, MenuItem};
use browser_core::tabs::Opened;
use nsh_core::prelude::*;

use super::panels::{heading, menu_row, popover};
use super::tools::note;
use super::{Panel, Ui, act, read, show};
use crate::controls::{accent_pill, pill, small, title};
use crate::theme::Theme;

pub fn row(ui: Ui) -> AnyElement {
    tarn_nsh_shared::controls::quick_links(
        |v| v.w(px(super::CARD_WIDTH)).mt(px(12.)),
        move || {
            let (links, editable) = ui.snap.with(|s| s.quick_links.clone())?;
            let add = (editable && links.len() < MAX).then(|| Rc::new(move || open_card(ui, None)) as Rc<dyn Fn()>);
            let tiles = links
                .iter()
                .enumerate()
                .map(|(ix, link)| {
                    let host = url::Url::parse(&link.url).ok().and_then(|u| u.host_str().map(str::to_owned)).unwrap_or_default();
                    let icon = ui.icons.with(|i| i.find(&host)).map(|icon| icon.to_string());
                    let url = link.url.clone();
                    let open: Rc<dyn Fn(bool)> = Rc::new(move |background| open(ui, &url, background));
                    let menu: Rc<dyn Fn()> = Rc::new(move || show(ui, Panel::QuickLinkMenu(ix)));
                    (link.label(), host, icon, open, Some(menu))
                })
                .collect();
            Some((tiles, add))
        },
    )
}

fn open(ui: Ui, url: &str, background: bool) {
    let Ok(parsed) = url::Url::parse(url) else { return };
    act(ui, |b| {
        if !background || b.model.burner_shown() || b.routed_space(&parsed).is_some() {
            return b.navigate_in(url, false);
        }
        let clean = b.core.clean_counted_url(b.model.profile(), parsed);
        if b.model.open_tab(&b.core, clean.as_str(), None, Opened::Typed, b.tab_placement).is_some() {
            b.model.reload_space(&b.core);
        }
    });
}

pub fn menu_panel(ui: Ui, ix: usize) -> AnyElement {
    let Some((links, editable)) = ui.snap.with_untracked(|s| s.quick_links.clone()) else { return view().into_element() };
    let Some(link) = links.get(ix).cloned() else { return view().into_element() };
    let rows: Vec<AnyElement> = quick_links::menu(ix, links.len(), editable)
        .into_iter()
        .map(|item| match item {
            MenuItem::Command(command, label, enabled) => {
                let url = link.url.clone();
                menu_row(label, None, move || {
                    show(ui, Panel::None);
                    match (command, quick_links::menu_edit(command, ix)) {
                        (MenuCommand::OpenInNewTab, _) => open(ui, &url, true),
                        (MenuCommand::Edit, _) => open_card(ui, Some(ix)),
                        (MenuCommand::Hide, _) => super::set_pref(quick_links::SHOW, false),
                        (_, Some(edit)) => run(ui, edit),
                        (_, None) => {}
                    }
                })
                .disabled(!enabled)
                .into_element()
            }
            MenuItem::Separator => view().h(px(1.)).my_1().bg(Theme::hairline()).into_element(),
            MenuItem::Shown(label) => menu_row(label, None, move || {
                show(ui, Panel::None);
                super::set_pref(quick_links::SHOW, false);
            })
            .into_element(),
        })
        .collect();
    popover().child(heading(ui, title(link.label()))).children(rows).into_element()
}

pub fn open_card(ui: Ui, ix: Option<usize>) {
    let Some((links, editable)) = read(ui, |b| (b.core.quick_links(b.model.profile()), b.core.quick_links_editable(b.model.profile()))) else { return };
    let refused = match ix {
        _ if !editable => Some(quick_links::READ_ONLY),
        None if links.len() >= MAX => Some(quick_links::FULL),
        Some(ix) if ix >= links.len() => return,
        _ => None,
    };
    if let Some(why) = refused {
        return act(ui, |b| b.show_toast_as(browser_core::toast::Tone::Warning, why, None));
    }
    let link = ix.and_then(|ix| links.get(ix).cloned());
    ui.card_name.set(link.as_ref().map(|l| l.title.clone()).unwrap_or_default());
    ui.card_space.set(link.map(|l| l.url).unwrap_or_default());
    ui.form.update(|f| f.error = None);
    ui.panel.set(Panel::None);
    show(ui, Panel::QuickLink(ix));
}

fn run(ui: Ui, edit: Edit) {
    let mut result = Err(quick_links::NOT_SAVED);
    act(ui, |b| result = b.core.edit_quick_links(b.model.profile(), edit).map(drop));
    match result {
        Ok(()) => {
            show(ui, Panel::None);
            super::sync_others(ui);
        }
        Err(why) => {
            ui.form.update(|f| f.error = Some(why.to_owned()));
            act(ui, |_| {});
        }
    }
}

fn save(ui: Ui, ix: Option<usize>) {
    let (title, url) = (ui.card_name.get_untracked(), ui.card_space.get_untracked());
    run(
        ui,
        match ix {
            Some(ix) => Edit::Replace { ix, title, url },
            None => Edit::Add { title, url },
        },
    );
}

fn field(ui: Ui, ix: Option<usize>, name: &str, placeholder: &str, value: Signal<String>) -> View {
    view().flex_col().gap_1().child(small(name.to_owned())).child(super::text_field(value, placeholder, 320.).on_submit(move |_: &str| save(ui, ix)))
}

pub fn card_panel(ui: Ui, ix: Option<usize>) -> AnyElement {
    let error = ui.form.with_untracked(|f| f.error.clone());
    popover()
        .child(heading(ui, title(if ix.is_some() { EDIT } else { ADD })))
        .child(field(ui, ix, quick_links::NAME, quick_links::NAME, ui.card_name))
        .child(field(ui, ix, quick_links::URL, "example.com", ui.card_space))
        .children(error.map(|e| note(e).text_color(Theme::warning())))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .pt_2()
                .child(view().flex_1())
                .child(pill("Cancel", move || show(ui, Panel::None)))
                .child(accent_pill(if ix.is_some() { "Save" } else { "Add" }, move || save(ui, ix))),
        )
        .into_element()
}
