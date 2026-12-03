// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::PathBuf;

use nsh_core::prelude::*;
use store::{Id, Store};
use tarn_nsh_shared::appearance::{Host, Layout, appearance};

use super::{SHELL, Ui};

#[derive(Clone, Copy)]
struct Looks(Ui);

impl Host for Looks {
    type Transport = crate::platform::Transport;
    fn transport() -> crate::platform::Transport {
        crate::platform::Transport
    }
    fn catalog_dir(self) -> PathBuf {
        SHELL.with(|s| s.borrow().as_ref().map(|s| s.themes.catalog_dir.clone())).unwrap_or_else(|| std::env::temp_dir().join("tarn-catalog-themes"))
    }
    fn with_store<R>(self, f: impl FnOnce(&Store) -> R) -> R {
        SHELL.with(|s| f(&s.borrow().as_ref().expect("the shell opens with the app").core.disk))
    }
    fn changed(self) {
        self.0.act(|s| {
            // A removed theme's spaces are back on Default, and a later theme may take its id.
            s.model.reload_spaces(&s.core);
            s.apply_theme();
            Vec::new()
        });
    }
    fn profile(self) -> Option<(Id, String)> {
        SHELL.with(|s| {
            let shell = s.borrow();
            let shell = shell.as_ref()?;
            let space = shell.model.current_space().filter(|s| !s.private)?;
            Some((space.space.profile_id, shell.core.disk.profile(space.space.profile_id).ok()?.name))
        })
    }
    fn safe(self) -> bool {
        false
    }
    fn open_link(self, url: &'static str) {
        self.0.act(|s| {
            s.new_tab(Some(url));
            Vec::new()
        });
        self.0.show(super::Screen::Browse);
    }
    fn store_link_allowed(self, tab: browser_core::tabs::TabKey, store_url: &str) -> bool {
        self.0.read(|s| s.store_link_allowed(tab, store_url))
    }
    fn notice(self) -> Option<String> {
        SHELL.with(|s| s.borrow().as_ref().and_then(|s| s.themes.active.notice.clone()))
    }
    fn system_light(self) -> bool {
        !dark()
    }
    fn themes_dir(self) -> PathBuf {
        std::env::temp_dir().join("tarn-themes")
    }
    fn desktop(self) -> bool {
        false
    }
    fn motion(self) -> bool {
        true
    }
    fn haptics(self) -> bool {
        true
    }
    fn layout(self) -> Option<Layout> {
        let wrap = |rows: Vec<AnyElement>| rows.into_iter().map(|row| view().child(row)).collect();
        Some(Layout { lead: wrap(super::panels::layout_rows(self.0)), sidebar: wrap(super::panels::sidebar_rows(self.0)), tail: Vec::new() })
    }
}

pub(super) fn pane(ui: Ui) -> AnyElement {
    appearance(Looks(ui))
}

pub(super) fn store_link(ui: Ui, key: browser_core::tabs::TabKey, id: &str) {
    match tarn_nsh_shared::appearance::store_link(Looks(ui), key, id) {
        Ok(()) => {
            let pane = tarn_nsh_shared::panes::Pane::Appearance;
            ui.settings_pane.set(pane);
            ui.show(super::Screen::Settings);
            if !ui.mac.get_untracked() {
                ui.settings_query.set(tarn_nsh_shared::panes::name(pane).to_owned());
            }
        }
        Err(why) => ui.act_on_screen(|s| {
            s.notice = Some(why);
            Vec::new()
        }),
    }
}
