// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, Ordering};

use browser_core::haptics::{Event, Kind};
use browser_core::prefs::HAPTICS;
use nsh_core::prelude::{Haptic, HapticImpact, HapticNotification, haptic};

static ON: AtomicBool = AtomicBool::new(HAPTICS.default);

pub fn set_on(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

pub fn play(event: Event) {
    if ON.load(Ordering::Relaxed) {
        haptic(match event.kind() {
            Kind::Selection => Haptic::Selection,
            Kind::Light => Haptic::Impact(HapticImpact::Light),
            Kind::Medium => Haptic::Impact(HapticImpact::Medium),
            Kind::Success => Haptic::Notification(HapticNotification::Success),
            Kind::Error => Haptic::Notification(HapticNotification::Error),
        });
    }
}
