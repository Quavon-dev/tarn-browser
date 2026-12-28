// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::{Path, PathBuf};

use browser_core::backdrop::Scene;
use browser_core::effects::Style;
use browser_core::theme::{Active, Backing, Scheme, Selection, ThemeRef, Tokens};
use browser_core::theme_library as library;
use store::Store;

use crate::data::Platform;
use crate::shell::Shell;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

/// What the chrome draws with.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub tokens: Tokens,
    pub scheme: Scheme,
    pub font: Option<String>,
    pub scene: Scene,
    pub search_effect: Style,
    pub compact: bool,
    pub reduce_motion: bool,
    pub haptics: bool,
    /// The room between the page and the window (`browser_core::frame`).
    pub margin: u8,
    /// How clear Liquid Glass is, while it is on.
    pub glass: Option<u8>,
    pub clear_glass: bool,
    /// The wallpaper shows behind the chrome.
    pub see_through: bool,
}

pub struct Themes {
    look: Option<Look>,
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
            look: None,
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
        self.themes.lake = library::draws_lake(store, shown);
        self.themes.backdrop = library::backdrop_tone(store);
        self.themes.look = Some(self.look_of(shown));
        self.themes.active = active;
        self.themes.space = pick;
    }

    fn look_of(&self, own: &Active) -> Look {
        let store = &self.core.disk;
        let facing = self.themes.backdrop.filter(|_| self.themes.start).and_then(|light| library::facing(store, own, light, false));
        let shown = facing.as_ref().unwrap_or(own);
        let p = &shown.parsed;
        let look = library::look(store, shown, false, crate::device::BACKING);
        Look {
            tokens: browser_core::prefs::accented(look.tokens, store),
            scheme: p.meta.scheme,
            font: p.font.clone(),
            scene: library::scene(store, shown),
            search_effect: library::search_effect(store, own).style,
            compact: browser_core::prefs::COMPACT.on(store),
            reduce_motion: browser_core::prefs::REDUCE_MOTION.on(store),
            haptics: browser_core::prefs::HAPTICS.on(store),
            margin: browser_core::frame::margin(store),
            glass: library::glass_on(store).then_some(library::LIQUID_CLEARNESS),
            clear_glass: library::LIQUID_CLEAR.on(store),
            see_through: look.window != Backing::Opaque,
        }
    }

    /// The colours that space `ix` blends into `shown` on the way there: none between dark and
    /// light, where nothing on the way would read, and none with a private space, which shows as
    /// one at once.
    pub(crate) fn blends_into(&self, ix: usize, shown: Scheme) -> Option<Tokens> {
        let space = self.model.spaces.get(ix).filter(|space| !space.private && !self.model.private())?;
        let own = library::for_space(&self.core.disk, library::space_pick(Some(space)).as_ref(), false);
        let look = self.look_of(own.as_ref().unwrap_or(&self.themes.active));
        (look.scheme == shown).then_some(look.tokens)
    }

    /// The look `apply_theme` chose since the last call, for the chrome to take over.
    pub fn take_look(&mut self) -> Option<Look> {
        self.themes.look.take()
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
