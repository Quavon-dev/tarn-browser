// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The first-launch dive, the same on every client that draws it: the Tarn mark parts around its
//! lake, the view falls through the surface and sinks into dark water. A shell draws each layer at
//! the pose `pose` gives it for the progress `t` from 0 to 1.

use std::time::Duration;

use crate::motion::spring;

pub const DURATION: Duration = Duration::from_millis(8000);
pub const LINE: &str = "Under the surface, nothing is watching.";
pub const MOTES: usize = 28;
/// The lake's centre in the mark, as fractions of its side; the view falls towards it.
pub const FOCUS: (f32, f32) = (0.5, 0.6);
/// The top of the mountains in the mark, as a fraction of its side; at rest it sits just below
/// the top of the window, with the hills running off its bottom.
pub const PEAK: f32 = 0.29;
/// How far the view zooms into the mark before the water takes over.
pub const DEPTH: f32 = 9.;
/// The mark's background, and the water near the surface and in the deep, as `0xRRGGBB`.
pub const SKY: u32 = 0xece3df;
pub const SHALLOW: [u32; 2] = [0x6cc0ec, 0x2f86c6];
pub const DEEP: [u32; 2] = [0x123150, 0x050b16];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer {
    Veil,
    /// The parts of the mark, back to front.
    Mountains,
    Ridge,
    Front,
    Lake,
    Water,
    /// The bright band of the surface, sweeping up as the view breaks through; `y` is its centre.
    Surface,
    /// The light from the surface above, fading on the way down.
    Glow,
    /// A speck drifting up through the water.
    Mote(usize),
    Line,
    /// The light trail along the bottom; its `scale` is how far it has run.
    Trail,
    /// "Press any key to skip".
    Hint,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub opacity: f32,
    /// Offset as a fraction of the mark's side at rest (for the mark) or of the window (otherwise).
    pub x: f32,
    pub y: f32,
    pub scale: f32,
}

impl Pose {
    const HIDDEN: Pose = Pose { opacity: 0., x: 0., y: 0., scale: 1. };
}

fn phase(t: f32, from: f32, to: f32) -> f32 {
    ((t - from) / (to - from)).clamp(0., 1.)
}

fn ease_in_out(p: f32) -> f32 {
    if p < 0.5 { 4. * p * p * p } else { 1. - (-2. * p + 2.).powi(3) / 2. }
}

/// Rises from 0 to 1 over `from..to` and falls back over `out..end`.
fn swell(t: f32, (from, to): (f32, f32), (out, end): (f32, f32)) -> f32 {
    spring(phase(t, from, to)) * (1. - phase(t, out, end))
}

/// How far the push into the lake has gone, from 0 to 1.
fn push(t: f32) -> f32 {
    ease_in_out(phase(t, 0.1, 0.46))
}

/// The mark's side at rest and where its lake sits (x, y) in a `w` × `h` window: full width with the
/// hills running off the bottom at rest, the lake gliding to the centre as the view falls in.
pub fn place(w: f32, h: f32, t: f32) -> (f32, f32, f32) {
    let side = w.max(h * 1.3);
    let rest = h * 0.08 + (FOCUS.1 - PEAK) * side;
    (side, w / 2., rest + (h / 2. - rest) * push(t))
}

/// The view's zoom into the mark.
pub fn zoom(t: f32) -> f32 {
    DEPTH.powf(push(t))
}

/// The water's colours, top and bottom, as it darkens on the way down.
pub fn water(t: f32) -> [u32; 2] {
    let d = ease_in_out(phase(t, 0.5, 0.8));
    let mix = |a: u32, b: u32| {
        let channel = |shift: u32| {
            let (a, b) = ((a >> shift & 0xff) as f32, (b >> shift & 0xff) as f32);
            ((a + (b - a) * d).round() as u32) << shift
        };
        channel(16) | channel(8) | channel(0)
    };
    [mix(SHALLOW[0], DEEP[0]), mix(SHALLOW[1], DEEP[1])]
}

fn hash(ix: usize, seed: u32) -> f32 {
    let mut x = (ix as u32).wrapping_mul(0x9e37_79b9) ^ seed;
    x ^= x >> 16;
    x = x.wrapping_mul(0x85eb_ca6b);
    x ^= x >> 13;
    (x % 1000) as f32 / 1000.
}

/// Where mote `ix` sits, as fractions of the window, and its diameter in points.
pub fn spot(layer: Layer) -> (f32, f32, f32) {
    match layer {
        Layer::Mote(ix) => (hash(ix, 0x41), 0.15 + 0.85 * hash(ix, 0x53), 1.5 + 3. * hash(ix, 0x67)),
        _ => (0.5, 0.5, 0.),
    }
}

pub fn pose(layer: Layer, t: f32) -> Pose {
    let p = push(t);
    let mark =
        |spread: f32, lift: f32| Pose { opacity: phase(t, 0., 0.06) * (1. - phase(t, 0.4, 0.47)), x: 0., y: lift * p, scale: zoom(t) * (1. + spread * p) };
    match layer {
        Layer::Veil => Pose { opacity: 1. - ease_in_out(phase(t, 0.93, 1.)), ..Pose::HIDDEN },
        Layer::Mountains => mark(0.35, -0.05),
        Layer::Ridge => mark(0.15, -0.02),
        Layer::Front => mark(0.6, 0.06),
        Layer::Lake => mark(0., 0.),
        Layer::Water => Pose { opacity: phase(t, 0.36, 0.46), ..Pose::HIDDEN },
        Layer::Surface => Pose { opacity: swell(t, (0.33, 0.37), (0.43, 0.48)), y: 1.3 - 1.8 * ease_in_out(phase(t, 0.33, 0.48)), ..Pose::HIDDEN },
        Layer::Glow => Pose { opacity: swell(t, (0.42, 0.5), (0.62, 0.86)), y: -0.12 - 0.2 * phase(t, 0.46, 0.86), ..Pose::HIDDEN },
        Layer::Mote(ix) => {
            let start = 0.46 + 0.2 * hash(ix, 0x79);
            Pose { opacity: (0.25 + 0.45 * hash(ix, 0x83)) * swell(t, (start, start + 0.08), (0.84, 0.93)), y: -0.18 * phase(t, start, 1.), ..Pose::HIDDEN }
        }
        Layer::Line => {
            let shown = spring(phase(t, 0.6, 0.7));
            Pose { opacity: shown * (1. - phase(t, 0.86, 0.92)), x: 0., y: (1. - shown) * 0.03 - 0.04 * phase(t, 0.7, 0.92), scale: 1. }
        }
        Layer::Trail => Pose { opacity: swell(t, (0.74, 0.78), (0.86, 0.92)), scale: ease_in_out(phase(t, 0.74, 0.88)).max(0.001), ..Pose::HIDDEN },
        Layer::Hint => Pose { opacity: 0.6 * phase(t, 0.08, 0.16) * (1. - phase(t, 0.86, 0.92)), ..Pose::HIDDEN },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MARK: [Layer; 4] = [Layer::Mountains, Layer::Ridge, Layer::Front, Layer::Lake];

    fn all() -> Vec<Layer> {
        let mut layers = MARK.to_vec();
        layers.extend([Layer::Water, Layer::Line, Layer::Trail, Layer::Hint]);
        layers.extend([Layer::Surface, Layer::Glow]);
        layers.extend((0..MOTES).map(Layer::Mote));
        layers
    }

    #[test]
    fn opens_on_the_veil_and_ends_on_setup() {
        assert_eq!(pose(Layer::Veil, 0.).opacity, 1.);
        assert_eq!(pose(Layer::Veil, 1.).opacity, 0.);
        for layer in all() {
            assert_eq!(pose(layer, 0.).opacity, 0., "{layer:?} hidden at the start");
            assert!(layer == Layer::Water || pose(layer, 1.).opacity < 0.01, "{layer:?} gone at the end, under the veil's fade");
        }
    }

    #[test]
    fn the_view_only_ever_falls_deeper() {
        let zooms: Vec<f32> = (0..=100).map(|i| zoom(i as f32 / 100.)).collect();
        assert!(zooms.windows(2).all(|w| w[1] >= w[0]));
        assert_eq!((zooms[0], zooms[100]), (1., DEPTH));
    }

    #[test]
    fn the_water_covers_the_view_before_the_mark_leaves_and_the_line_shows() {
        let t = 0.46;
        assert!(pose(Layer::Water, t).opacity >= 0.99 && MARK.iter().all(|l| pose(*l, t).opacity > 0.));
        assert!(pose(Layer::Line, t).opacity == 0. && pose(Layer::Line, 0.75).opacity > 0.9);
        assert_eq!(water(0.3), SHALLOW);
        assert_eq!(water(0.9), DEEP);
    }

    #[test]
    fn the_mark_parts_around_the_lake() {
        let t = 0.4;
        assert!(pose(Layer::Mountains, t).y < 0. && pose(Layer::Front, t).y > 0. && pose(Layer::Lake, t).y == 0.);
        assert!(pose(Layer::Front, t).scale > pose(Layer::Lake, t).scale);
        let (side, _, rest) = place(1440., 900., 0.);
        assert!(rest - (FOCUS.1 - PEAK) * side > 0., "the peak shows at rest");
        assert_eq!(place(1440., 900., 1.).2, 450., "the lake ends in the middle");
    }
}
