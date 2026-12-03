// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, Ordering};

use nsh_core::GlassEffect;
use nsh_core::prelude::*;

use crate::theme::Theme;

static AVAILABLE: AtomicBool = AtomicBool::new(false);

/// Whether the system draws Liquid Glass (iOS 26 and later); the shell says so once it starts.
pub fn available() -> bool {
    AVAILABLE.load(Ordering::Relaxed)
}

pub fn set_available(on: bool) {
    AVAILABLE.store(on, Ordering::Relaxed);
}

/// Glass behind a view's content, given as its first child. Glass set on a view that holds
/// buttons shows on every button, so only this empty view carries it.
pub fn backdrop(radius: f32, color: impl Fn() -> Rgba + 'static) -> View {
    view().absolute().inset_0().rounded(px(radius)).liquid_tinted(color)
}

/// `view` with its fill and edge cleared while Liquid Glass is on, and `backdrop` behind it. Call
/// it before adding the view's children, so the glass comes first and lies under them.
pub fn behind(view: View, radius: f32, color: impl Fn() -> Rgba + Clone + 'static) -> View {
    let clear = color.clone();
    view.style_with(move |s| match Theme::liquid_tint_of(clear()) {
        Some(tint) => s.bg(Rgba { a: 0., ..tint }).border_color(Rgba { a: 0., ..tint }),
        None => s,
    })
    .child(backdrop(radius, color))
}

/// The system's Liquid Glass under a view while it is on (iOS 26 and later), in place of its
/// fill and edge; nothing changes while it is off. For a button, use `backdrop`.
pub trait Liquid: Styled + Sized {
    fn liquid(self) -> Self {
        self.liquid_tinted(Theme::surface)
    }

    /// Glass only while `when` holds, such as on the selected tab.
    fn liquid_when(self, when: impl Fn() -> bool + 'static) -> Self {
        self.glass(move || when().then(Theme::surface))
    }

    /// Glass tinted with `color`, such as a filled button's.
    fn liquid_tinted(self, color: impl Fn() -> Rgba + 'static) -> Self {
        self.glass(move || Some(color()))
    }

    fn glass(self, color: impl Fn() -> Option<Rgba> + 'static) -> Self {
        self.style_with(move |s| match color().and_then(Theme::liquid_tint_of) {
            Some(tint) => s
                .glass_effect(if Theme::liquid_clear() { GlassEffect::Clear } else { GlassEffect::Regular })
                .glass_tint_color(Some(AdaptiveColor::from(tint)))
                .bg(Rgba { a: 0., ..tint })
                .border_color(Rgba { a: 0., ..tint }),
            None => s,
        })
    }
}

impl<S: Styled> Liquid for S {}
