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
    /// The scheme of the theme shown, never the one the start page's backdrop asks of the chrome.
    pub dark: bool,
    /// Whether the chrome lies on the start page's backdrop, and that backdrop's own tone.
    start: bool,
    backdrop: Option<bool>,
    pub lake: bool,
    pub catalog_dir: PathBuf,
    /// The space theme shown.
    pub space: Option<ThemeRef>,
}

impl Themes {
    pub fn open(store: &Store, dir: &Path) -> Themes {
        let catalog_dir = dir.join("catalog-themes");
        browser_core::theme_fetch::merge_cached_catalog(store, &catalog_dir);
        Themes {
            active: library::current(store, false, false),
            light: false,
            appearance: Appearance::System,
            dark: true,
            start: false,
            backdrop: None,
            lake: false,
            catalog_dir,
            space: None,
        }
    }
}

impl<D: Platform> Shell<D> {
    /// Shows the theme of the current space, else the chosen one; website styles stay the chosen
    /// theme's. Over a backdrop of the other tone the chrome takes the built-in theme of that tone.
    pub fn apply_theme(&mut self) {
        let store = &self.core.disk;
        let active = library::current(store, self.themes.light, false);
        let pick = library::space_pick(self.model.current_space());
        let space = library::for_space(store, pick.as_ref(), false);
        let shown = space.as_ref().unwrap_or(&active);
        self.themes.dark = shown.parsed.meta.scheme == Scheme::Dark;
        self.themes.appearance = match shown.parsed.meta.scheme {
            _ if Selection::load(store).match_system => Appearance::System,
            Scheme::Light => Appearance::Light,
            Scheme::Dark => Appearance::Dark,
        };
        Theme::set_search_effect(library::search_effect(store, shown).style);
        self.themes.lake = library::draws_lake(store, shown);
        self.themes.backdrop = library::backdrop_tone(store);
        let facing = self.themes.backdrop.filter(|_| self.themes.start).and_then(|light| library::facing(store, shown, light, false));
        let shown = facing.as_ref().unwrap_or(shown);
        let p = &shown.parsed;
        let look = library::look(store, shown, false, crate::platform::BACKING);
        crate::platform::set_see_through(look.window != Backing::Opaque);
        Theme::set_tokens(browser_core::prefs::accented(look.tokens, store), p.meta.scheme, p.font.clone());
        Theme::set_scene(library::scene(store, shown));
        Theme::set_compact(browser_core::prefs::COMPACT.on(store));
        tarn_nsh_shared::motion::set_reduced(browser_core::prefs::REDUCE_MOTION.on(store));
        tarn_nsh_shared::haptics::set_on(browser_core::prefs::HAPTICS.on(store));
        Theme::set_frame(browser_core::frame::margin(store));
        Theme::set_liquid_from(store);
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

    pub fn follow_appearance(&mut self, light: bool, start: bool) {
        let turned = self.themes.start != start && self.themes.backdrop.is_some();
        self.themes.start = start;
        if self.themes.light != light || turned {
            self.themes.light = light;
            self.apply_theme();
        }
    }

    pub fn theme_styles(&self, private: bool, profile_id: store::Id) -> Vec<(String, String)> {
        library::profile_sheets(&self.core.disk, &self.themes.active, false, private, profile_id)
    }
}
