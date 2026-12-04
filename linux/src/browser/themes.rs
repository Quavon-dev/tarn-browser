// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use browser_core::prefs;
use browser_core::tabs::TabKey;
use browser_core::theme::{Active, Backing, ThemeRef};
use browser_core::theme_library as library;
use serde_json::{Value, json};
use tarn_nsh_shared::theme::Theme;

use super::Browser;

#[derive(Clone)]
pub struct Themes {
    pub active: Active,
    pub safe: bool,
    pub light: bool,
    pub window: Backing,
}

thread_local! {
    /// The space theme the tokens show; every window draws with them.
    pub(super) static SHOWN: std::cell::RefCell<Option<ThemeRef>> = const { std::cell::RefCell::new(None) };
}

pub fn catalog_dir() -> std::path::PathBuf {
    crate::data::root().join("catalog-themes")
}

impl Themes {
    pub fn open(store: &store::Store, filters: &std::path::Path) -> Themes {
        library::merge_cached_bundle(store, filters);
        browser_core::theme_fetch::merge_cached_catalog(store, &catalog_dir());
        Themes { active: library::current(store, false, false), safe: false, light: false, window: Backing::Opaque }
    }
}

/// GTK 4 has no blur behind a window, so the most a composited display offers is a clear one.
pub fn desktop_backing() -> Backing {
    use webkit6::prelude::*;
    if webkit6::gdk::Display::default().is_some_and(|d| d.is_composited()) { Backing::Clear } else { Backing::Opaque }
}

impl Browser {
    /// Shows the theme of the current space, else the chosen one; website styles stay the chosen
    /// theme's. The tokens are shared by every window.
    pub fn apply_theme(&mut self) {
        let store = &self.core.disk;
        let active = library::current(store, self.themes.light, self.themes.safe);
        let pick = library::space_pick(self.model.current_space());
        let space = library::for_space(store, pick.as_ref(), self.themes.safe);
        SHOWN.set(pick);
        let shown = space.as_ref().unwrap_or(&active);
        let look = library::look(store, shown, self.themes.safe, desktop_backing());
        let p = &shown.parsed;
        Theme::set_tokens(prefs::accented(look.tokens, store), p.meta.scheme, p.font.clone());
        Theme::set_search_effect(library::search_effect(store, shown).style);
        Theme::set_scene(library::scene(store, shown));
        tarn_nsh_shared::motion::set_reduced(prefs::REDUCE_MOTION.on(store));
        Theme::set_compact(prefs::COMPACT.on(store));
        Theme::set_frame(browser_core::frame::margin(store));
        Theme::set_liquid_from(store);
        self.themes.active = active;
        self.themes.window = look.window;
    }

    /// Shows the theme of this window's space when the tokens show another space's.
    pub fn follow_space_theme(&mut self) {
        if SHOWN.with_borrow(|shown| *shown != library::space_pick(self.model.current_space())) {
            self.apply_theme();
        }
    }

    pub fn toggle_glass_design(&mut self) {
        if let Err(e) = library::set_glass_on(&self.core.disk, !library::glass_on(&self.core.disk)) {
            self.show_toast_as(browser_core::toast::Tone::Warning, e, None);
        }
    }

    pub fn follow_appearance(&mut self, light: bool) {
        if self.themes.light != light {
            self.themes.light = light;
            self.apply_theme();
        }
    }

    pub fn enter_safe_mode(&mut self) {
        self.themes.safe = true;
        self.apply_theme();
    }

    pub fn theme_styles(&self, key: TabKey) -> Value {
        self.theme_styles_in(key.private, self.model.profile_of(&self.core, key))
    }

    pub fn theme_styles_in(&self, private: bool, profile: Option<store::Id>) -> Value {
        let Some(profile) = profile else { return json!([]) };
        let sheets = library::profile_sheets(&self.core.disk, &self.themes.active, self.themes.safe, private, profile);
        Value::Array(sheets.into_iter().map(|(hosts, css)| json!([hosts, css])).collect())
    }
}
