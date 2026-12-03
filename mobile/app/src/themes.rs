// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::{Path, PathBuf};

use browser_core::theme::{Active, Backing, Scheme, Selection, ThemeRef};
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
    /// The space theme shown.
    pub space: Option<ThemeRef>,
}

impl Themes {
    pub fn open(store: &Store, dir: &Path) -> Themes {
        let catalog_dir = dir.join("catalog-themes");
        browser_core::theme_fetch::merge_cached_catalog(store, &catalog_dir);
        Themes { active: library::current(store, false, false), light: false, appearance: Appearance::System, catalog_dir, space: None }
    }
}

impl<D: Platform> Shell<D> {
    /// Shows the theme of the current space, else the chosen one; website styles stay the chosen
    /// theme's.
    pub fn apply_theme(&mut self) {
        let store = &self.core.disk;
        let active = library::current(store, self.themes.light, false);
        let pick = library::space_pick(self.model.current_space());
        let space = library::for_space(store, pick.as_ref(), false);
        let shown = space.as_ref().unwrap_or(&active);
        let p = &shown.parsed;
        Theme::set_tokens(browser_core::prefs::accented(library::look(store, shown, false, Backing::Opaque).tokens, store), p.meta.scheme, p.font.clone());
        Theme::set_search_effect(library::search_effect(store, shown).style);
        Theme::set_scene(library::scene(store, shown));
        Theme::set_compact(browser_core::prefs::COMPACT.on(store));
        tarn_nsh_shared::motion::set_reduced(browser_core::prefs::REDUCE_MOTION.on(store));
        tarn_nsh_shared::haptics::set_on(browser_core::prefs::HAPTICS.on(store));
        self.themes.appearance = match p.meta.scheme {
            _ if Selection::load(store).match_system => Appearance::System,
            Scheme::Light => Appearance::Light,
            Scheme::Dark => Appearance::Dark,
        };
        Theme::set_frame(browser_core::frame::margin(store));
        let liquid = tarn_nsh_shared::glass::available() && library::LIQUID_GLASS.on(store);
        Theme::set_liquid(liquid.then(|| library::liquid_clearness(store)));
        Theme::set_liquid_clear(library::LIQUID_CLEAR.on(store));
        self.themes.active = active;
        self.themes.space = pick;
    }

    /// Shows the current space's theme when another one shows.
    pub fn follow_space_theme(&mut self) {
        if self.themes.space != library::space_pick(self.model.current_space()) {
            self.apply_theme();
        }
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
