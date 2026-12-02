// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::{Path, PathBuf};

use browser_core::theme::{Active, Backing, Scheme, Selection};
use browser_core::theme_library as library;
use nsh_core::platform::Appearance;
use store::Store;
use tarn_nsh_shared::theme::Theme;

use crate::data::Platform;
use crate::shell::Shell;

pub struct Themes {
    pub active: Active,
    pub light: bool,
    pub appearance: Appearance,
    pub catalog_dir: PathBuf,
}

impl Themes {
    pub fn open(store: &Store, dir: &Path) -> Themes {
        let catalog_dir = dir.join("catalog-themes");
        browser_core::theme_fetch::merge_cached_catalog(store, &catalog_dir);
        Themes { active: library::current(store, false, false), light: false, appearance: Appearance::System, catalog_dir }
    }
}

impl<D: Platform> Shell<D> {
    pub fn apply_theme(&mut self) {
        let store = &self.core.disk;
        let active = library::current(store, self.themes.light, false);
        let p = &active.parsed;
        Theme::set_tokens(browser_core::prefs::accented(library::look(store, &active, false, Backing::Opaque).tokens, store), p.meta.scheme, p.font.clone());
        Theme::set_search_effect(library::search_effect(store, &active).style);
        Theme::set_scene(library::scene(store, &active));
        Theme::set_compact(browser_core::prefs::COMPACT.on(store));
        self.themes.appearance = match p.meta.scheme {
            _ if Selection::load(store).match_system => Appearance::System,
            Scheme::Light => Appearance::Light,
            Scheme::Dark => Appearance::Dark,
        };
        Theme::set_frame(browser_core::frame::margin(store));
        self.themes.active = active;
    }

    pub fn toggle_glass_design(&mut self) {
        if let Err(e) = library::set_glass_on(&self.core.disk, !library::glass_on(&self.core.disk)) {
            self.toast_as(browser_core::toast::Tone::Warning, e);
        }
        self.apply_theme();
    }

    pub fn follow_appearance(&mut self, light: bool) {
        if self.themes.light != light {
            self.themes.light = light;
            self.apply_theme();
        }
    }

    pub fn theme_styles(&self, private: bool, profile_id: store::Id) -> Vec<(String, String)> {
        library::profile_sheets(&self.core.disk, &self.themes.active, false, private, profile_id)
    }
}
