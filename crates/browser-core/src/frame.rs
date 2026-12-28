// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The room between the page and the window, the same on every client.

use store::Store;

pub const SETTING: &str = "frame.margin";
pub const DEFAULT: u8 = 8;
pub const MAX: u8 = 12;
pub const THIN: u8 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    Framed,
    Thin,
    Edge,
}

/// What the frame does where a page lies beneath the glass.
pub const GLASS_NOTE: &str = "With Liquid Glass a page on its own fills the window; the frame shows around split pages.";

impl Preset {
    pub const ALL: [Preset; 3] = [Preset::Framed, Preset::Thin, Preset::Edge];

    pub fn label(self) -> &'static str {
        match self {
            Preset::Framed => "Framed",
            Preset::Thin => "Thin",
            Preset::Edge => "Edge to edge",
        }
    }

    pub fn note(self) -> &'static str {
        match self {
            Preset::Framed => "Rounded corners with a little room around the page.",
            Preset::Thin => "A slim frame and softer corners.",
            Preset::Edge => "No frame: the page meets the window and the sidebar.",
        }
    }

    pub fn margin(self) -> u8 {
        match self {
            Preset::Framed => DEFAULT,
            Preset::Thin => THIN,
            Preset::Edge => 0,
        }
    }

    pub fn of(margin: u8) -> Preset {
        match margin {
            0 => Preset::Edge,
            m if m < DEFAULT => Preset::Thin,
            _ => Preset::Framed,
        }
    }
}

pub fn margin(store: &Store) -> u8 {
    chosen(store).unwrap_or(DEFAULT)
}

/// The margin the user picked, for a shell whose own design has another one than `DEFAULT`.
pub fn chosen(store: &Store) -> Option<u8> {
    store.setting(SETTING).ok().flatten().and_then(|v| v.parse::<u8>().ok()).map(|m| m.min(MAX))
}

pub fn choose(store: &Store, margin: Option<u8>) -> Result<(), String> {
    margin.map_or_else(|| store.delete_setting(SETTING).map_err(|e| e.to_string()), |m| set_margin(store, m))
}

pub fn set_margin(store: &Store, margin: u8) -> Result<(), String> {
    store.set_setting(SETTING, &margin.min(MAX).to_string()).map_err(|e| e.to_string())
}

/// The thicknesses Settings and setup offer, in points.
pub const STEPS: [u8; 6] = [2, 4, 6, 8, 10, 12];

/// The offered thickness nearest to `margin`.
pub fn snap(margin: u8) -> u8 {
    STEPS.into_iter().min_by_key(|s| s.abs_diff(margin)).unwrap_or(DEFAULT)
}

/// The page's corner radius inside a frame of `margin`: a thinner frame softens the corners, and
/// a page that meets the window has none.
pub fn page_radius(margin: u8, theme_radius: f32) -> f32 {
    theme_radius.min(f32::from(margin) * 2.)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_keeps_todays_page() {
        let store = Store::open_in_memory().unwrap();
        assert_eq!(margin(&store), 8);
        assert_eq!(page_radius(margin(&store), 14.), 14.);
        assert_eq!(Preset::of(margin(&store)), Preset::Framed);
    }

    #[test]
    fn a_shell_can_tell_a_picked_margin_from_the_default() {
        let store = Store::open_in_memory().unwrap();
        assert_eq!(chosen(&store), None);
        choose(&store, Some(DEFAULT)).unwrap();
        assert_eq!((chosen(&store), margin(&store)), (Some(DEFAULT), DEFAULT));
        choose(&store, None).unwrap();
        assert_eq!((chosen(&store), margin(&store)), (None, DEFAULT));
    }

    #[test]
    fn presets_and_thickness_round_trip() {
        let store = Store::open_in_memory().unwrap();
        for preset in Preset::ALL {
            set_margin(&store, preset.margin()).unwrap();
            assert_eq!(Preset::of(margin(&store)), preset);
        }
        assert_eq!(page_radius(0, 14.), 0.);
        assert_eq!(page_radius(THIN, 14.), 8.);
        set_margin(&store, 200).unwrap();
        assert_eq!(margin(&store), MAX);
        store.set_setting(SETTING, "wide").unwrap();
        assert_eq!((margin(&store), chosen(&store)), (DEFAULT, None), "an unknown value reads as the default");
        assert_eq!((snap(7), snap(1), snap(12), snap(0)), (6, 2, 12, 2), "a thickness lands on an offered step");
    }
}
