// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use browser_core::haptics::{Event, Kind};

use crate::prefs::Pref;

/// Plays `event` on a haptic trackpad unless Settings › Appearance › Haptics is off.
pub(crate) fn play(event: Event, cx: &gpui::App) {
    if crate::shared::core(cx).pref(Pref::Haptics) {
        tap(event.kind());
    }
}

#[cfg(target_os = "macos")]
fn tap(kind: Kind) {
    use platform::haptics::Pattern;
    platform::haptics::play(match kind {
        Kind::Selection => Pattern::Alignment,
        Kind::Error => Pattern::LevelChange,
        Kind::Light | Kind::Medium | Kind::Success => Pattern::Generic,
    });
}

#[cfg(windows)]
fn tap(_kind: Kind) {}
