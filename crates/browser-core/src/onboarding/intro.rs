// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The first-launch intro, the same on every client: a shell draws each layer at the pose `pose`
//! gives it for the progress `t` from 0 to 1.

use std::time::Duration;

use crate::motion::{bounce, spring};

pub const DURATION: Duration = Duration::from_millis(6400);
pub const NAME: &str = "Tarn";
pub const TAGLINE: &str = "Private by default.";
pub const PROMISES: [&str; 3] = ["No trackers", "No telemetry", "No account"];
pub const RIPPLES: usize = 3;
pub const STARS: usize = 28;
/// The sky from top to bottom, and the light on the lake, as `0xRRGGBB`.
pub const NIGHT: u32 = 0x05080f;
pub const DUSK: u32 = 0x0b1c31;
pub const LAKE: u32 = 0x4a9be8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer {
    /// The backdrop over setup.
    Veil,
    Stars,
    /// The line of light; its `scale` is its width.
    Horizon,
    /// The light on the water under the horizon.
    Glow,
    Mark,
    Ripple(usize),
    /// One letter of `NAME`.
    Letter(usize),
    Tagline,
    Promise(usize),
    /// "Press any key to skip".
    Hint,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub opacity: f32,
    /// Vertical offset in points; positive is lower.
    pub rise: f32,
    pub scale: f32,
}

fn phase(t: f32, from: f32, to: f32) -> f32 {
    ((t - from) / (to - from)).clamp(0., 1.)
}

/// When the view moves in and everything but the veil leaves.
const EXIT: (f32, f32) = (0.8, 0.92);

fn exit(t: f32) -> f32 {
    spring(phase(t, EXIT.0, EXIT.1))
}

/// Fades in over `from..to` while rising `travel` points into place, then leaves with the rest.
fn arrive(t: f32, from: f32, to: f32, travel: f32) -> Pose {
    let shown = spring(phase(t, from, to));
    let gone = exit(t);
    Pose { opacity: shown * (1. - gone), rise: (1. - shown) * travel - gone * 16., scale: 1. }
}

pub fn pose(layer: Layer, t: f32) -> Pose {
    let gone = exit(t);
    match layer {
        Layer::Veil => Pose { opacity: 1. - spring(phase(t, 0.86, 1.)), rise: 0., scale: 1. },
        Layer::Stars => Pose { opacity: phase(t, 0., 0.22) * (1. - gone), rise: -10. * t, scale: 1. },
        Layer::Horizon => {
            let open = spring(phase(t, 0.04, 0.32));
            Pose { opacity: open * (1. - gone), rise: 0., scale: open.max(0.001) * (1. + 0.15 * gone) }
        }
        Layer::Glow => {
            let shown = spring(phase(t, 0.14, 0.42));
            Pose { opacity: shown * (1. - gone), rise: 0., scale: 0.6 + 0.4 * shown + 0.2 * gone }
        }
        Layer::Mark => {
            let shown = phase(t, 0.18, 0.44);
            Pose { opacity: spring(shown) * (1. - gone), rise: (1. - bounce(shown)) * 48. - gone * 12., scale: 0.86 + 0.14 * spring(shown) + 0.1 * gone }
        }
        Layer::Ripple(ix) => {
            let start = 0.3 + 0.09 * ix as f32;
            let p = phase(t, start, start + 0.4);
            let swell = (p * 5.).min(1.) * (1. - p);
            Pose { opacity: 0.6 * swell * (1. - gone), rise: 0., scale: 0.15 + 0.85 * spring(p) }
        }
        Layer::Letter(ix) => arrive(t, 0.42 + 0.045 * ix as f32, 0.56 + 0.045 * ix as f32, 14.),
        Layer::Tagline => arrive(t, 0.58, 0.7, 10.),
        Layer::Promise(ix) => arrive(t, 0.64 + 0.04 * ix as f32, 0.74 + 0.04 * ix as f32, 8.),
        Layer::Hint => Pose { opacity: 0.7 * phase(t, 0.12, 0.22) * (1. - gone), rise: 0., scale: 1. },
    }
}

/// Where star `ix` sits as fractions of the width and the height above the horizon, its size in
/// points and how bright it is; scattered the same way every time.
pub fn star(ix: usize) -> (f32, f32, f32, f32) {
    let hash = |seed: u32| {
        let mut x = (ix as u32).wrapping_mul(0x9e37_79b9) ^ seed;
        x ^= x >> 16;
        x = x.wrapping_mul(0x85eb_ca6b);
        x ^= x >> 13;
        (x % 1000) as f32 / 1000.
    };
    (hash(0x51), hash(0xa7), 1. + 2. * hash(0x3c), 0.25 + 0.6 * hash(0xe2))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layers() -> Vec<Layer> {
        let mut all = vec![Layer::Stars, Layer::Horizon, Layer::Glow, Layer::Mark, Layer::Tagline, Layer::Hint];
        all.extend((0..NAME.len()).map(Layer::Letter));
        all.extend((0..PROMISES.len()).map(Layer::Promise));
        all.extend((0..RIPPLES).map(Layer::Ripple));
        all
    }

    #[test]
    fn opens_on_the_veil_alone_and_ends_on_setup() {
        assert_eq!(pose(Layer::Veil, 0.).opacity, 1.);
        assert_eq!(pose(Layer::Veil, 1.).opacity, 0.);
        for layer in layers() {
            assert_eq!(pose(layer, 0.).opacity, 0., "{layer:?} hidden at the start");
            assert!(pose(layer, 0.95).opacity < 0.01, "{layer:?} gone before the veil clears");
        }
    }

    #[test]
    fn everything_is_on_screen_together_before_the_exit() {
        let t = 0.79;
        for layer in layers().into_iter().filter(|l| !matches!(l, Layer::Ripple(_))) {
            assert!(pose(layer, t).opacity > 0.6, "{layer:?} shown at {t}");
        }
        assert!((pose(Layer::Mark, t).rise).abs() < 1.);
        assert!((0..RIPPLES).any(|ix| pose(Layer::Ripple(ix), 0.5).opacity > 0.1), "ripples cross the water");
    }

    #[test]
    fn the_name_is_spelled_in_order() {
        let t = 0.5;
        let shown: Vec<f32> = (0..NAME.len()).map(|ix| pose(Layer::Letter(ix), t).opacity).collect();
        assert!(shown.windows(2).all(|w| w[0] >= w[1]), "{shown:?}");
    }

    #[test]
    fn stars_stay_in_the_sky() {
        for ix in 0..STARS {
            let (x, y, size, bright) = star(ix);
            assert!((0. ..1.).contains(&x) && (0. ..1.).contains(&y) && (1. ..=3.).contains(&size) && bright <= 0.85);
        }
    }
}
