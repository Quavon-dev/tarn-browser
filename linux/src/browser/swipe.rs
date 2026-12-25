// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::Instant;

pub use browser_core::sidebar::{Drag, SWIPE_GAP, Step, WheelPan, follow};

use super::Browser;

/// A two-finger swipe over the sidebar. NSH 0.11 passes GDK's scroll-stop event to no `on_wheel`,
/// so a pause ends it; GDK's deltas follow the content, the reverse of macOS's natural ones.
pub struct Swipe {
    pan: WheelPan,
    /// Where the list stands now, for the next space's list to start its slide from.
    shown: f32,
}

impl Default for Swipe {
    fn default() -> Self {
        Swipe { pan: WheelPan::new(false), shown: 0. }
    }
}

impl Browser {
    /// Feeds a scroll over the sidebar, `width` wide: where the list stands while it follows.
    pub fn swiped(&mut self, dx: f32, dy: f32, at: Instant, width: f32) -> Option<f32> {
        if !self.pref(browser_core::prefs::GESTURES) {
            return None;
        }
        let Some(Drag::Follow(dx)) = self.swipe.pan.feed(dx, dy, at, width) else { return None };
        let neighbour = self.neighbour_space(if dx < 0. { Step::Next } else { Step::Previous }).is_some();
        self.swipe.shown = follow(dx, width, neighbour);
        Some(self.swipe.shown)
    }

    /// Ends the gesture once scrolling has paused for `SWIPE_GAP`: `Ok` with the space to switch to
    /// and where its list starts its slide, or `Err` with where the list springs back from.
    pub fn swipe_paused(&mut self, at: Instant, width: f32, reduce: bool) -> Option<Result<(usize, f32), f32>> {
        let Some(Drag::Release(step)) = self.swipe.pan.paused(at, width) else { return None };
        let shown = if reduce { 0. } else { std::mem::take(&mut self.swipe.shown) };
        self.swipe.shown = 0.;
        let Some(to) = step.and_then(|s| self.neighbour_space(s)) else { return Some(Err(shown)) };
        Some(Ok((to, browser_core::sidebar::slide_start(Some(shown), self.model.space_ix, to, width, reduce).unwrap_or(0.))))
    }

    pub fn neighbour_space(&self, step: Step) -> Option<usize> {
        browser_core::sidebar::neighbour_space(&self.model, step, |_| true)
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    const WIDTH: f32 = 240.;

    fn land(b: &mut Browser, at: Instant, reduce: bool) -> Option<Result<f32, f32>> {
        let landed = b.swipe_paused(at, WIDTH, reduce)?;
        Some(landed.map(|(to, start)| {
            b.switch_space_by_user(to);
            start
        }))
    }

    fn gesture(b: &mut Browser, at: Instant, moves: &[(f32, f32)]) -> Option<Result<f32, f32>> {
        let ms = |n: u64| at + Duration::from_millis(n);
        for (n, (dx, dy)) in moves.iter().enumerate() {
            b.swiped(*dx, *dy, ms(n as u64 * 10), WIDTH);
            assert_eq!(b.swipe_paused(ms(n as u64 * 10 + 5), WIDTH, false), None, "no end while scrolling goes on");
        }
        land(b, ms(moves.len() as u64 * 10 + SWIPE_GAP.as_millis() as u64), false)
    }

    #[test]
    fn the_list_follows_and_lands_on_the_next_space_only_when_it_exists() {
        let dir = tempfile::tempdir().unwrap();
        let mut b = Browser::open(dir.path());
        let t = Instant::now();
        assert_eq!(b.swiped(40., 0., t, WIDTH), Some(0.), "no space after the only one, so the list stays");
        assert_eq!(gesture(&mut b, t + Duration::from_secs(1), &[(40., 0.), (60., 0.)]), Some(Err(0.)));
        b.save_space(&b.new_space_draft());
        b.switch_space_by_user(0);

        assert_eq!(gesture(&mut b, t + Duration::from_secs(2), &[(-40., 0.)]), Some(Err(0.)), "no space before the first");
        assert_eq!(b.swiped(40., 0., t + Duration::from_secs(3), WIDTH), Some(-40.), "content-direction deltas pull the list the other way");
        assert_eq!(b.swiped(900., 0., t + Duration::from_secs(3) + Duration::from_millis(10), WIDTH), Some(-WIDTH));
        let landed = land(&mut b, t + Duration::from_secs(4), false);
        assert_eq!(landed, Some(Ok(0.)), "the next list starts where the old one left the sidebar");
        assert_eq!(b.model.space_ix, 1);

        assert_eq!(gesture(&mut b, t + Duration::from_secs(5), &[(-20., 0.), (-2., 0.)]), Some(Err(22.)), "short and slow springs back");
        assert_eq!(b.model.space_ix, 1);
        assert_eq!(gesture(&mut b, t + Duration::from_secs(6), &[(-2., 40.), (-60., 0.)]), None, "a vertical scroll never drags");
        assert_eq!(gesture(&mut b, t + Duration::from_secs(7), &[(-50., 0.), (-60., 0.)]), Some(Ok(110. - WIDTH)));
        assert_eq!(b.model.space_ix, 0);
        assert_eq!(land(&mut b, t + Duration::from_secs(9), true), None);
    }

    #[test]
    fn reduce_motion_lands_without_a_slide() {
        let dir = tempfile::tempdir().unwrap();
        let mut b = Browser::open(dir.path());
        b.save_space(&b.new_space_draft());
        b.switch_space_by_user(0);
        let t = Instant::now();
        b.swiped(120., 0., t, WIDTH);
        assert_eq!(land(&mut b, t + Duration::from_secs(1), true), Some(Ok(0.)));
        assert_eq!(b.model.space_ix, 1);
        b.swiped(-20., 0., t + Duration::from_secs(2), WIDTH);
        b.swiped(-2., 0., t + Duration::from_millis(2010), WIDTH);
        assert_eq!(land(&mut b, t + Duration::from_secs(3), true), Some(Err(0.)), "nothing was shown, so nothing springs back");
    }

    #[test]
    fn touchpad_gestures_off_leaves_the_list_still() {
        let dir = tempfile::tempdir().unwrap();
        let mut b = Browser::open(dir.path());
        b.set_pref(browser_core::prefs::GESTURES, false);
        assert_eq!(b.swiped(80., 0., Instant::now(), WIDTH), None);
        assert_eq!(b.swipe_paused(Instant::now() + Duration::from_secs(1), WIDTH, false), None);
    }
}
