// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The first launch's movement: setup's first scene plays the opening (`Tour::lake`) while this
//! lies over the window, takes the keys and clicks and says that they end it.

use std::time::{Duration, Instant};

use browser_core::onboarding::glide::NAME;
use browser_core::onboarding::{intro_due, opening, take_intro};
use rune::{Color, El, TextStyle, Tx, el, row, text};

use crate::state::State;

const FRAME: Duration = Duration::from_millis(16);

pub struct Intro;

impl State {
    /// Plays the intro once, over setup on a first launch.
    pub(super) fn play_intro(&mut self) {
        if self.setup_shown().is_some() && intro_due(&self.core.disk) && take_intro(&self.core.disk) {
            std::thread::spawn(opening::warm);
            self.intro = Some(Intro);
            if let Some(setup) = &self.setup {
                setup.tour.play();
            }
        }
    }

    /// Ends the intro; whether one was playing.
    pub fn end_intro(&mut self) -> bool {
        if let Some(setup) = self.setup.as_mut().filter(|_| self.intro.is_some()) {
            setup.clear = Instant::now();
            if setup.tour.skip() {
                setup.since = setup.clear;
            }
        }
        self.intro.take().is_some()
    }

    pub fn poll_intro(&mut self, tx: &mut Tx) -> bool {
        if self.intro.is_none() {
            return false;
        }
        if self.still() || self.setup_shown().is_none_or(|setup| setup.tour.lake() >= 1.0) {
            self.end_intro();
        } else {
            tx.wake_after(FRAME);
        }
        true
    }
}

/// What lies over the whole window during the intro, never while nothing may move.
pub fn view(s: &State, (w, h): (f32, f32)) -> Option<El> {
    s.intro.as_ref().filter(|_| !s.still())?;
    let (t, tones) = (s.setup_shown()?.tour.lake(), s.setup_stage_look().glide_palette());
    let hint = text("Press any key to skip").font(TextStyle::new(12.0, 400.0).lh(16.0)).color(Color::srgba(tones.hint));
    let hint = row().px(12.0).py(5.0).radius(13.0).fill(Color::srgba(tones.sky[1]).alpha(0.62)).child(hint);
    let hint = row().key("intro-hint").pin(Some(0.0), None, Some(0.0), Some(24.0)).justify_center().opacity(opening::hint(t)).child(hint);
    let over = el().key("setup-intro").role("button").label(NAME).absolute(0.0, 0.0).size(w, h);
    Some(over.on_press(|s: &mut State| _ = s.end_intro()).child(hint))
}
