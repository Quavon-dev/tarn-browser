// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The import step's illustration, on a loop: the old browser's saved pages lift out of its
//! sidebar one by one, arc across and land as rows in Tarn's sidebar, then a pill says what came
//! over. Every client draws the same scene, in points, from these numbers.

use std::time::Duration;

pub const PAGES: usize = 6;
pub const LOOP: Duration = Duration::from_millis(7000);

pub const SCENE: [f32; 2] = [300., 236.];
/// The old browser's window, behind Tarn's: `[x, y, width, height]` in the scene, turned by
/// `OLD_TILT` degrees (negative turns it anticlockwise) and scaled by `OLD_SCALE` about its centre.
pub const OLD: [f32; 4] = [0., 40., 132., 168.];
pub const OLD_TILT: f32 = -5.;
pub const OLD_SCALE: f32 = 0.94;
pub const OLD_OPACITY: f32 = 0.92;
pub const OLD_SIDEBAR: f32 = 58.;
/// Tarn's window, in front.
pub const NEW: [f32; 4] = [136., 18., 164., 196.];
pub const NEW_SIDEBAR: f32 = 72.;
/// The title bar of both windows.
pub const BAR: f32 = 16.;
/// The sidebar's inset from the bar and its side.
pub const INSET: f32 = 6.;
/// The "From …" line over Tarn's rows, and the room under it.
pub const HEADING: f32 = 15.;
pub const ICON: f32 = 9.;
/// A page in flight, before its scale.
pub const PAGE: f32 = 16.;
/// How far a landed row slides in from the left.
pub const ROW_SHIFT: f32 = 6.;
/// The accent's strength behind a row the moment it lands.
pub const FLASH: f32 = 0.25;
/// How far the pill rises as it shows.
pub const PILL_RISE: f32 = 6.;

const OLD_ROW: (f32, f32) = (12., 17.);
const NEW_ROW: (f32, f32) = (13., 18.);
const OLD_SIDE: f32 = 5.;
const ROW_PAD: f32 = 3.;

const FIRST: Duration = Duration::from_millis(500);
const BETWEEN: Duration = Duration::from_millis(550);
const FLIGHT: Duration = Duration::from_millis(1100);
const GROW: f32 = 0.105;
const SHRINK: f32 = 0.07;
const SCALES: (f32, f32, f32, f32) = (0.7, 1.15, 1., 0.8);
const LIFT: [f32; 2] = [70., -90.];
const DIVE: [f32; 2] = [-40., -80.];
const ROW_IN: f32 = 0.21;
const FLASH_FOR: f32 = 0.35;
const PILL_AFTER: f32 = 0.21;
const PILL_IN: f32 = 0.28;
const HOLD: f32 = 6.02;
const GONE: f32 = 6.58;

/// A row of the old browser's sidebar, `[x, y, width, height]` within its window.
pub fn old_row(ix: usize) -> [f32; 4] {
    [OLD_SIDE, BAR + INSET + ix as f32 * OLD_ROW.1, OLD_SIDEBAR - 2. * OLD_SIDE, OLD_ROW.0]
}

/// A row of Tarn's sidebar under "From …", within its window.
pub fn new_row(ix: usize) -> [f32; 4] {
    [INSET, BAR + INSET + HEADING + ix as f32 * NEW_ROW.1, NEW_SIDEBAR - 2. * INSET, NEW_ROW.0]
}

/// The left inset of a row's icon, which sits centred on the row's height.
pub fn icon_left(old: bool) -> f32 {
    if old { 0. } else { ROW_PAD }
}

fn icon_centre(window: [f32; 4], row: [f32; 4], old: bool) -> [f32; 2] {
    [window[0] + row[0] + icon_left(old) + ICON / 2., window[1] + row[1] + row[3] / 2.]
}

/// Where page `ix` lifts off: its icon in the old sidebar, after the window's tilt.
pub fn lift_point(ix: usize) -> [f32; 2] {
    tilt(icon_centre(OLD, old_row(ix), true))
}

/// Where page `ix` lands: its icon's place in Tarn's sidebar.
pub fn land_point(ix: usize) -> [f32; 2] {
    icon_centre(NEW, new_row(ix), false)
}

/// A point of the old window as drawn, turned and scaled about the window's centre.
pub fn tilt([x, y]: [f32; 2]) -> [f32; 2] {
    let (cx, cy) = (OLD[0] + OLD[2] / 2., OLD[1] + OLD[3] / 2.);
    let (sin, cos) = OLD_TILT.to_radians().sin_cos();
    let (dx, dy) = ((x - cx) * OLD_SCALE, (y - cy) * OLD_SCALE);
    [cx + dx * cos - dy * sin, cy + dx * sin + dy * cos]
}

/// The path of a page from `from` to `to` at `along` (0 to 1): up out of the old sidebar and down
/// into Tarn's.
pub fn arc(from: [f32; 2], to: [f32; 2], along: f32) -> [f32; 2] {
    let (c1, c2) = ([from[0] + LIFT[0], from[1] + LIFT[1]], [to[0] + DIVE[0], to[1] + DIVE[1]]);
    let u = along.clamp(0., 1.);
    let v = 1. - u;
    std::array::from_fn(|i| v * v * v * from[i] + 3. * v * v * u * c1[i] + 3. * v * u * u * c2[i] + u * u * u * to[i])
}

pub fn lift_off(ix: usize) -> Duration {
    FIRST + BETWEEN * ix as u32
}

pub fn landing(ix: usize) -> Duration {
    lift_off(ix) + FLIGHT
}

/// When the pill has fully shown.
pub fn told() -> Duration {
    landing(PAGES - 1) + Duration::from_secs_f32(PILL_AFTER + PILL_IN)
}

/// A page on its way: its centre in the scene, its scale and opacity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flight {
    pub at: [f32; 2],
    pub scale: f32,
    pub opacity: f32,
}

/// One saved page at a moment: in flight or not, how far its row in Tarn has shown (0 to 1),
/// and how bright the flash behind that row is (0 to 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Page {
    pub flight: Option<Flight>,
    pub row: f32,
    pub flash: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub pages: [Page; PAGES],
    /// How far the pill that says what came over has shown.
    pub pill: f32,
}

/// Everything landed and said: Reduce Motion shows this, still.
pub const FINISHED: Frame = Frame { pages: [Page { flight: None, row: 1., flash: 0. }; PAGES], pill: 1. };

/// The scene `elapsed` into the loop.
pub fn frame(elapsed: Duration, reduced: bool) -> Frame {
    if reduced {
        return FINISHED;
    }
    let t = elapsed.as_secs_f32() % LOOP.as_secs_f32();
    let leaving = 1. - ramp(t, HOLD, GONE - HOLD);
    let pages = std::array::from_fn(|ix| {
        let (lift, land) = (lift_off(ix).as_secs_f32(), landing(ix).as_secs_f32());
        Page {
            flight: (lift..land).contains(&t).then(|| flight(ix, t - lift)),
            row: ramp(t, land - SHRINK, ROW_IN) * leaving,
            flash: if t >= land { (1. - (t - land) / FLASH_FOR).max(0.) } else { 0. },
        }
    });
    Frame { pages, pill: ramp(t, landing(PAGES - 1).as_secs_f32() + PILL_AFTER, PILL_IN) * leaving }
}

fn flight(ix: usize, x: f32) -> Flight {
    let (small, big, rest, end) = SCALES;
    let flight = FLIGHT.as_secs_f32();
    let lerp = |a: f32, b: f32, f: f32| a + (b - a) * f.clamp(0., 1.);
    let (scale, opacity) = if x < GROW {
        (lerp(small, big, x / GROW), x / GROW)
    } else if x < flight - SHRINK {
        (lerp(big, rest, (x - GROW) / (flight - SHRINK - GROW)), 1.)
    } else {
        let f = (x - flight + SHRINK) / SHRINK;
        (lerp(rest, end, f), 1. - f)
    };
    Flight { at: arc(lift_point(ix), land_point(ix), ease(x / flight)), scale, opacity }
}

fn ease(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    if t < 0.5 { 4. * t * t * t } else { 1. - (2. - 2. * t).powi(3) / 2. }
}

fn ramp(t: f32, start: f32, length: f32) -> f32 {
    ease((t - start) / length)
}

/// `count` evenly spaced frames of one loop, the last the same as the first, for a client that
/// plays keyframes.
pub fn sampled(count: usize) -> Vec<Frame> {
    (0..=count).map(|i| frame(LOOP.mul_f32(i as f32 / count as f32), false)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: fn(u64) -> Duration = Duration::from_millis;

    fn inside(p: [f32; 2], r: [f32; 4]) -> bool {
        p[0] >= r[0] && p[0] <= r[0] + r[2] && p[1] >= r[1] && p[1] <= r[1] + r[3]
    }

    #[test]
    fn pages_lift_off_one_by_one_and_all_land_before_the_pill_and_the_loop_ends() {
        for ix in 1..PAGES {
            assert_eq!(lift_off(ix) - lift_off(ix - 1), MS(550));
            assert!(landing(ix - 1) > lift_off(ix), "flights overlap, so the pages stream across");
        }
        assert_eq!(landing(0), MS(1600));
        assert!(told() < Duration::from_secs_f32(HOLD) && Duration::from_secs_f32(GONE) < LOOP);
    }

    #[test]
    fn a_page_flies_from_its_old_row_to_its_new_one() {
        for ix in 0..PAGES {
            let start = frame(lift_off(ix), false).pages[ix].flight.expect("in flight once it lifts off");
            assert_eq!(start.at, lift_point(ix));
            assert_eq!(start.opacity, 0.);
            let end = frame(landing(ix) - MS(1), false).pages[ix].flight.expect("still in flight");
            assert!((end.at[0] - land_point(ix)[0]).abs() < 0.5 && (end.at[1] - land_point(ix)[1]).abs() < 0.5, "{end:?}");
            assert!(end.opacity < 0.05);
            assert_eq!(frame(landing(ix), false).pages[ix].flight, None);
            let mid = frame(lift_off(ix) + MS(550), false).pages[ix].flight.unwrap();
            assert!(mid.at[1] < lift_point(ix)[1].min(land_point(ix)[1]), "it arcs up between the windows: {mid:?}");
            assert_eq!((mid.opacity, mid.scale > 1.), (1., true));
        }
    }

    #[test]
    fn the_ends_of_each_flight_sit_on_the_rows_drawn() {
        let old = [0., 0., OLD_SIDEBAR, OLD[3]];
        for ix in 0..PAGES {
            let lifted = lift_point(ix);
            assert!(lifted[0] < NEW[0] && inside(lifted, OLD), "{lifted:?}");
            assert!(inside([old_row(ix)[0], old_row(ix)[1] + old_row(ix)[3]], old));
            let landed = land_point(ix);
            let row = new_row(ix);
            assert!(inside(landed, [NEW[0] + row[0], NEW[1] + row[1], row[2], row[3]]), "{landed:?}");
            assert!(row[1] + row[3] < NEW[3] && row[0] + row[2] <= NEW_SIDEBAR);
        }
    }

    #[test]
    fn tilt_turns_the_old_window_about_its_centre() {
        let centre = [OLD[0] + OLD[2] / 2., OLD[1] + OLD[3] / 2.];
        assert_eq!(tilt(centre), centre);
        let [x, y] = tilt([OLD[0] + OLD[2], centre[1]]);
        assert!((x - centre[0] - OLD[2] / 2. * OLD_SCALE * OLD_TILT.to_radians().cos()).abs() < 1e-3);
        assert!(y < centre[1], "turned anticlockwise, its right edge rises");
    }

    #[test]
    fn a_row_shows_as_its_page_lands_and_flashes_once() {
        for ix in 0..PAGES {
            let before = frame(landing(ix) - MS(200), false).pages[ix];
            assert_eq!((before.row, before.flash), (0., 0.));
            let landed = frame(landing(ix), false).pages[ix];
            assert!(landed.row > 0. && landed.flash == 1.);
            let settled = frame(landing(ix) + MS(400), false).pages[ix];
            assert_eq!((settled.row, settled.flash), (1., 0.));
        }
    }

    #[test]
    fn the_pill_follows_the_last_page_and_everything_clears_before_the_loop_restarts() {
        assert_eq!(frame(landing(PAGES - 1), false).pill, 0.);
        assert!(frame(told(), false).pill > 0.999);
        let held = frame(Duration::from_secs_f32(HOLD), false);
        assert!(held.pill == 1. && held.pages.iter().all(|p| p.row == 1. && p.flight.is_none()));
        let gone = frame(Duration::from_secs_f32(GONE), false);
        assert!(gone.pill == 0. && gone.pages.iter().all(|p| p.row == 0. && p.flight.is_none()));
        assert_eq!(frame(MS(0), false), frame(LOOP, false));
        assert_eq!(frame(MS(2500), false), frame(LOOP * 2 + MS(2500), false));
    }

    #[test]
    fn reduce_motion_shows_the_finished_picture_still() {
        for t in [MS(0), MS(900), MS(4400), MS(6900)] {
            assert_eq!(frame(t, true), FINISHED);
        }
        assert!(FINISHED.pages.iter().all(|p| p.flight.is_none() && p.row == 1.) && FINISHED.pill == 1.);
    }

    #[test]
    fn samples_cover_one_loop_and_close_it() {
        let frames = sampled(140);
        assert_eq!(frames.len(), 141);
        assert_eq!(frames[0], frames[140]);
        assert!(frames.iter().any(|f| f.pages.iter().any(|p| p.flight.is_some())));
    }
}
