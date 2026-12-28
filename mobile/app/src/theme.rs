// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use nsh_core::platform::Appearance;
pub use tarn_nsh_shared::theme::*;

use crate::themes::{self, Look};

pub const TOUCH_TARGET: f32 = 44.;
pub const ICON: f32 = 20.;
pub const SHEET_WIDTH: f32 = 640.;
pub const WIDE_LAYOUT: f32 = browser_core::layout::MAC_WIDTH;
pub const TEXT_HEADING: f32 = 20.;
pub const MARK_SIZE: f32 = 72.;
pub const BADGE_SIZE: f32 = 22.;
pub const TAB_PREVIEW_HEIGHT: f32 = 96.;
pub const TAB_MIN_WIDTH: f32 = 120.;
pub const GAP: f32 = 12.;

pub fn show(look: Look) {
    Theme::set_search_effect(look.search_effect);
    Theme::set_tokens(look.tokens, look.scheme, look.font);
    Theme::set_scene(look.scene);
    Theme::set_compact(look.compact);
    tarn_nsh_shared::motion::set_reduced(look.reduce_motion);
    tarn_nsh_shared::haptics::set_on(look.haptics);
    Theme::set_frame(look.margin);
    Theme::set_liquid(look.glass);
    Theme::set_liquid_clear(look.clear_glass);
}

pub fn appearance(chosen: themes::Appearance) -> Appearance {
    match chosen {
        themes::Appearance::System => Appearance::System,
        themes::Appearance::Light => Appearance::Light,
        themes::Appearance::Dark => Appearance::Dark,
    }
}
