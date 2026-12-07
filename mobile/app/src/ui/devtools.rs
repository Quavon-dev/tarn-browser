// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The developer tools beyond Web Inspector and Measure: the JSON viewer and the local servers, with the developer tools on or in the Developer profile.

use browser_core::tabs::TabKey;
use devkit::json_view::Tree;
use devkit::responsive::Fit;
use nsh_core::prelude::*;
use serde_json::Value;
use tarn_nsh_shared::controls::pill;

use super::{Screen, Ui, caption};
use crate::theme::Theme;

const MONO: &str = if cfg!(target_os = "ios") { "Menlo" } else { "monospace" };

/// Parses a JSON page's text away from the main thread, then shows it if the tab still holds that page.
pub(super) fn json_text(ui: Ui, key: browser_core::tabs::TabKey, data: Value) {
    let text = data["text"].as_str().unwrap_or_default().to_owned();
    spawn(async move {
        let tree = if text.is_empty() { None } else { blocking(move || Tree::parse(&text).ok()).await.ok().flatten() };
        ui.act_on_screen(|s| {
            if s.json_answer(key, &data)
                && let Some(tree) = tree
            {
                s.show_json(key, &data, tree);
            }
            Vec::new()
        });
    });
}

/// The JSON viewer in place of the active page.
pub(super) fn json_page(ui: Ui) -> impl IntoElement {
    let tree = computed(move || ui.read(|s| s.active_json()));
    dynamic(move || {
        let browsing = ui.screen.get() == Screen::Browse && !ui.editing.get();
        let tree = tree.get().filter(|_| browsing)?;
        let _redraw_on_theme_change = Theme::tokens();
        let toggle = move |path: Vec<usize>| {
            ui.act_on_screen(|s| {
                s.toggle_json_node(&path);
                Vec::new()
            })
        };
        let set_raw = move |raw: bool| {
            ui.act_on_screen(|s| {
                s.set_json_raw(raw);
                Vec::new()
            })
        };
        Some(view().absolute().inset(px(0.)).child(tarn_nsh_shared::json_view::viewer(&tree, MONO, toggle, set_raw)))
    })
}

pub(super) fn refresh_servers(ui: Ui) {
    ui.root.run(|| {
        spawn(async move {
            let ports = blocking(devkit::localhost::open_dev_ports).await.unwrap_or_default();
            ui.act_on_screen(|s| {
                s.local_servers = Some(ports);
                Vec::new()
            });
        });
    });
}

fn open_server(ui: Ui, port: u16) {
    ui.act(|s| {
        s.open_local_server(port);
        Vec::new()
    });
    ui.show(Screen::Browse);
}

fn server_pills(ui: Ui) -> View {
    let servers = ui.read(|s| s.local_servers.clone());
    let pills: Vec<AnyElement> =
        servers.clone().unwrap_or_default().into_iter().map(|port| pill(format!("localhost:{port}"), move || open_server(ui, port)).into_element()).collect();
    view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_2()
        .child(caption(devkit::localhost::heading(servers.as_deref())))
        .children(pills)
        .child(pill("Refresh", move || refresh_servers(ui)))
}

/// The local servers under the start page's search, with the developer tools on.
pub(super) fn server_strip(ui: Ui) -> impl IntoElement {
    let shown = computed(move || ui.read_data(|s| s.measures()) && !ui.editing.get());
    effect(move || {
        if shown.get() && untracked(|| ui.read(|s| s.local_servers.is_none())) {
            refresh_servers(ui);
        }
    });
    dynamic(move || shown.get().then(|| server_pills(ui).w_full().p_2().rounded(px(Theme::radius_panel())).bg(Theme::surface())))
}

/// Settings › Developer: the local servers, probed when the pane opens.
pub(super) fn servers_section(ui: Ui) -> View {
    refresh_servers(ui);
    view().gap_2().px_1().child(dynamic(move || Some(server_pills(ui)))).child(caption(
        "With Web Inspector on, Tarn also shows JSON pages as a tree, and lists servers on common dev ports (3000, 5173, 8080 and others) here and on the start page.",
    ))
}

/// Where the tab `key` sits in the page area at the chosen responsive size.
pub(super) fn fit(ui: Ui, key: TabKey) -> Option<Fit> {
    let preset = ui.read(|s| s.responsive_preset().filter(|_| s.model.active == Some(key))).filter(|_| ui.page_drop.get().is_none())?;
    let area = ui.area.get();
    Some(devkit::responsive::fit(&preset, area.size.width.0, area.size.height.0))
}

pub(super) fn responsive_label(ui: Ui) -> Option<String> {
    ui.read(|s| s.responsive_preset()).map(|p| format!("{} {}\u{d7}{}", p.name, p.width, p.height))
}

pub(super) fn cycle_responsive(ui: Ui) {
    ui.act_on_screen(|s| {
        s.cycle_responsive();
        Vec::new()
    });
}
