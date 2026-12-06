// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use objc2::msg_send;
use objc2::runtime::{AnyClass, AnyObject};

/// `NSHapticFeedbackPattern`: what a haptic trackpad plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(isize)]
pub enum Pattern {
    Generic = 0,
    Alignment = 1,
    LevelChange = 2,
}

/// `NSHapticFeedbackPerformanceTimeNow`.
const NOW: usize = 1;

/// Plays `pattern` on the trackpad under the user's fingers; a Mac without a haptic trackpad plays
/// nothing.
pub fn play(pattern: Pattern) {
    let Some(manager) = AnyClass::get(c"NSHapticFeedbackManager") else { return };
    // SAFETY: `defaultPerformer` is a class method returning the shared performer or nil, and
    // `performFeedbackPattern:performanceTime:` takes an NSInteger and an NSUInteger.
    unsafe {
        let performer: *mut AnyObject = msg_send![manager, defaultPerformer];
        if let Some(performer) = performer.as_ref() {
            let _: () = msg_send![performer, performFeedbackPattern: pattern as isize, performanceTime: NOW];
        }
    }
}
