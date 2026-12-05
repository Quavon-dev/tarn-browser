// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use browser_core::quick_links::{self, Edit, MAX, QuickLink};
use std::rc::Rc;

use nsh_core::prelude::*;

use super::{Screen, Ui, accent_pill, caption, pill, section, text_field};
use crate::theme::Secure;

fn links(ui: Ui) -> Rc<Vec<QuickLink>> {
    ui.read_data(|s| s.core.quick_links(s.model.profile()))
}

fn editable(ui: Ui) -> bool {
    ui.read_data(|s| s.core.quick_links_editable(s.model.profile()))
}

type Owner = (Option<(bool, store::Id)>, usize);

fn owner(ui: Ui) -> Owner {
    ui.read(|s| (s.model.profile(), s.model.space_ix))
}

fn edit(ui: Ui, from: Owner, edit: Edit) -> Result<(), &'static str> {
    let mut result = Err(quick_links::NOT_SAVED);
    ui.act(|s| {
        if (s.model.profile(), s.model.space_ix) == from {
            result = s.core.edit_quick_links(s.model.profile(), edit).map(drop);
        }
        Vec::new()
    });
    result
}

fn hide(ui: Ui) {
    ui.act(|s| {
        s.set_switch(quick_links::SHOW, false);
        Vec::new()
    });
}

fn open(ui: Ui, url: String) {
    ui.act(move |s| s.navigate(&url));
}

pub fn row(ui: Ui, frame: impl Fn(View) -> View + 'static) -> AnyElement {
    tarn_nsh_shared::controls::quick_links(frame, move || {
        if !ui.read_data(|s| s.switch_on(quick_links::SHOW)) {
            return None;
        }
        let editable = editable(ui);
        let tiles = links(ui)
            .iter()
            .enumerate()
            .map(|(ix, link)| {
                let url = link.url.clone();
                let host = url::Url::parse(&url).ok().and_then(|u| u.host_str().map(str::to_owned)).unwrap_or_default();
                let icon = ui.read(|s| s.site_icon(&url));
                let menu: Option<Rc<dyn Fn()>> = editable.then(|| Rc::new(move || ui.show(Screen::QuickLink(Some(ix)))) as Rc<dyn Fn()>);
                let open: Rc<dyn Fn(bool)> = Rc::new(move |_| open(ui, url.clone()));
                (link.label(), host, icon, open, menu)
            })
            .collect();
        Some((tiles, None))
    })
}

pub fn settings_row(ui: Ui) -> AnyElement {
    when(
        move || editable(ui) && ui.read_data(|s| s.switch_on(quick_links::SHOW)) && links(ui).len() < MAX,
        move || super::row(super::icons::PLUS, format!("{}\u{2026}", quick_links::ADD), move || ui.show(Screen::QuickLink(None))),
    )
    .into_element()
}

pub fn sheet(ui: Ui, ix: Option<usize>) -> impl IntoElement {
    let current = ix.and_then(|ix| links(ui).get(ix).cloned());
    let name = signal(current.as_ref().map(|l| l.title.clone()).unwrap_or_default());
    let address = signal(current.as_ref().map(|l| l.url.clone()).unwrap_or_default());
    let error = signal(None::<&'static str>);
    let len = links(ui).len();
    let from = owner(ui);
    let close = move || ui.show(Screen::Browse);
    let run = move |change: Edit| match edit(ui, from, change) {
        Ok(()) => close(),
        Err(e) => error.set(Some(e)),
    };
    let save = move || {
        let (title, url) = (name.get_untracked(), address.get_untracked());
        run(match ix {
            Some(ix) => Edit::Replace { ix, title, url },
            None => Edit::Add { title, url },
        })
    };
    let manage = ix.filter(|_| current.is_some()).map(|ix| {
        view()
            .flex_row()
            .flex_wrap()
            .gap_2()
            .child(pill("Move Left", move || run(Edit::MoveLeft(ix))).disabled(ix == 0).disabled_style(|s| s.opacity(0.35)))
            .child(pill("Move Right", move || run(Edit::MoveRight(ix))).disabled(ix + 1 >= len).disabled_style(|s| s.opacity(0.35)))
            .child(pill("Remove", move || run(Edit::Remove(ix))))
            .children((len < MAX).then(|| pill(quick_links::ADD, move || ui.show(Screen::QuickLink(None)))))
            .child(pill("Hide Quick Links", move || {
                hide(ui);
                close();
            }))
    });
    view()
        .gap_2()
        .child(section(quick_links::NAME))
        .child(
            text_field(quick_links::NAME, quick_links::NAME)
                .value(move || name.get())
                .on_change(move |v: &str| name.set(v.to_owned()))
                .on_submit(move |_: &str| save()),
        )
        .child(section(quick_links::URL))
        .child(
            text_field("example.com", quick_links::URL)
                .value(move || address.get())
                .on_change(move |v: &str| {
                    address.set(v.to_owned());
                    error.set(None);
                })
                .on_submit(move |_: &str| save()),
        )
        .child(dynamic(move || error.get().map(|e| caption(e).text_color(Secure::danger))))
        .children(manage)
        .child(
            view()
                .flex_row()
                .justify_end()
                .gap_2()
                .pt_2()
                .child(pill("Cancel", close))
                .child(accent_pill(if current.is_some() { "Save" } else { "Add" }, save)),
        )
}
