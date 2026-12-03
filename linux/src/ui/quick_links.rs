// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::rc::Rc;

use browser_core::quick_links::{self, ADD, EDIT, Edit, MAX};
use nsh_core::prelude::*;

use super::panels::{heading, popover};
use super::tools::note;
use super::{Panel, Ui, act, read, show};
use crate::controls::{accent_pill, pill, small, title};
use crate::theme::Theme;

pub fn row(ui: Ui) -> View {
    tarn_nsh_shared::controls::quick_links(move || {
        let (links, editable) = ui.snap.with(|s| s.quick_links.clone())?;
        let add = (editable && links.len() < MAX).then(|| Rc::new(move || open_card(ui, None)) as Rc<dyn Fn()>);
        let tiles = links
            .into_iter()
            .enumerate()
            .map(|(ix, link)| {
                let host = url::Url::parse(&link.url).ok().and_then(|u| u.host_str().map(str::to_owned)).unwrap_or_default();
                let icon = ui.icons.with(|i| i.find(&host)).map(|icon| icon.to_string());
                let url = link.url.clone();
                let open: Rc<dyn Fn()> = Rc::new(move || act(ui, |b| b.navigate_in(&url, false)));
                let menu = editable.then(|| Rc::new(move || open_card(ui, Some(ix))) as Rc<dyn Fn()>);
                (link.label(), host, icon, open, menu)
            })
            .collect();
        Some((tiles, add))
    })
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
    let len = ui.snap.with_untracked(|s| s.quick_links.as_ref().map_or(0, |(links, _)| links.len()));
    let manage = ix.map(|ix| {
        view()
            .flex_row()
            .flex_wrap()
            .gap_2()
            .child(pill("Move Left", move || run(ui, Edit::MoveLeft(ix))).disabled(ix == 0).disabled_style(|s| s.opacity(0.45)))
            .child(pill("Move Right", move || run(ui, Edit::MoveRight(ix))).disabled(ix + 1 >= len).disabled_style(|s| s.opacity(0.45)))
            .child(pill("Remove", move || run(ui, Edit::Remove(ix))))
            .child(pill("Hide Quick Links", move || {
                show(ui, Panel::None);
                super::set_pref(quick_links::SHOW, false);
            }))
    });
    let error = ui.form.with_untracked(|f| f.error.clone());
    popover()
        .child(heading(ui, title(if ix.is_some() { EDIT } else { ADD })))
        .child(field(ui, ix, quick_links::NAME, quick_links::NAME, ui.card_name))
        .child(field(ui, ix, quick_links::URL, "example.com", ui.card_space))
        .children(error.map(|e| note(e).text_color(Theme::warning())))
        .children(manage)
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
