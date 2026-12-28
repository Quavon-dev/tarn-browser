// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A backdrop's shapes as plain numbers, for shells that cross a language border on every frame.

use std::time::Duration;

use browser_core::backdrop::{Paint, Prim};
use browser_core::effects::{self, Effect, Style};

pub const RECT: f32 = 0.;
pub const CIRCLE: f32 = 1.;
pub const LINE: f32 = 2.;
pub const TEXT: f32 = 3.;
pub const SCRIM: f32 = 4.;
pub const GLOW: f32 = 5.;

/// How strong the ring of the glow is at its brightest.
const RING: f32 = 0.55;
const MAX_SECONDS: f32 = 1e6;

/// A colour as its red and green, then its blue and alpha: 32 bits do not fit one `f32`.
fn color(c: u32) -> [f32; 2] {
    [(c >> 16) as f32, (c & 0xffff) as f32]
}

fn paint(paint: &Paint) -> [f32; 6] {
    let (kind, from, to, angle) = match *paint {
        Paint::Solid(c) => (0., c, c, 0.),
        Paint::Linear { angle, from, to } => (1., from, to, angle),
        Paint::Radial { inner, outer } => (2., inner, outer, 0.),
    };
    let ([a, b], [c, d]) = (color(from), color(to));
    [kind, a, b, c, d, angle]
}

/// Each shape as its kind and that kind's numbers, one after the other.
pub fn pack(prims: &[Prim]) -> Vec<f32> {
    let mut out = Vec::with_capacity(prims.len() * 11);
    for prim in prims {
        match prim {
            Prim::Rect { rect, radius, paint: p } => {
                out.extend([RECT, rect.x, rect.y, rect.w, rect.h, *radius]);
                out.extend(paint(p));
            }
            Prim::Circle { center, radius, paint: p } => {
                out.extend([CIRCLE, center.0, center.1, *radius]);
                out.extend(paint(p));
            }
            Prim::Line { from, to, width, color: c } => {
                out.extend([LINE, from.0, from.1, to.0, to.1, *width]);
                out.extend(color(*c));
            }
            Prim::Text { origin, text, size, color: c } => {
                out.extend([TEXT, origin.0, origin.1, *size]);
                out.extend(color(*c));
                out.push(text.chars().count() as f32);
                out.extend(text.chars().map(|c| u32::from(c) as f32));
            }
            Prim::Scrim { rect, radius, alpha, feather } => out.extend([SCRIM, rect.x, rect.y, rect.w, rect.h, *radius, *alpha, *feather]),
        }
    }
    out
}

/// The search bar effect around a field of `w` by `h` with round `corner`s, `seconds` after it
/// began or at rest: its ring first, in the effect's first colour, then what glows, then what glints.
pub fn effect(style: &Style, (w, h): (f32, f32), corner: f32, seconds: Option<f32>) -> Vec<f32> {
    let t = seconds.filter(|s| s.is_finite()).map_or(effects::STILL, |s| style.clock(Duration::from_secs_f32(s.clamp(0., MAX_SECONDS))));
    let mut out = Vec::new();
    if style.kind == Effect::Glow {
        let by = effects::GLOW_SPREAD;
        out.extend([SCRIM, -by, -by, w + 2. * by, h + 2. * by, corner + by, RING * style.pulse(t), effects::GLOW_BLUR]);
    }
    let byte = |c: f32| (c.clamp(0., 1.) * 255.).round() as u32;
    let mut glints = Vec::new();
    for (ix, p) in effects::frame(style, w, h, corner, t).into_iter().enumerate().filter(|(_, p)| p.alpha > 0.01) {
        let own = style.color(ix).unwrap_or(u32::MAX);
        let channel = |shift: u32| (own >> shift & 0xff) as f32 / 255.;
        let packed = |((r, g, b), a): effects::Paint| color(byte(r) << 24 | byte(g) << 16 | byte(b) << 8 | byte(a));
        let (glow, glint) = effects::shade(&p, (channel(24), channel(16), channel(8)));
        out.extend([GLOW, p.x, p.y, p.radius * effects::HALO]);
        out.extend(packed(glow));
        out.extend(effects::GLOW_STOPS.into_iter().flat_map(|(at, share)| [at, share]));
        if let Some(glint) = glint {
            let ([a, b], r) = (packed(glint), p.radius * effects::GLINT);
            glints.extend([CIRCLE, p.x, p.y, r, 0., a, b, a, b, 0.]);
        }
    }
    out.extend(glints);
    out
}

#[cfg(test)]
mod tests {
    use browser_core::backdrop::Rect;

    use super::*;

    #[test]
    fn every_shape_keeps_its_numbers_and_all_of_its_colour() {
        let rect = Rect::new(1., 2., 3., 4.);
        let prims = [
            Prim::Rect { rect, radius: 5., paint: Paint::Linear { angle: 90., from: 0x11223344, to: 0xffffffff } },
            Prim::Circle { center: (6., 7.), radius: 8., paint: Paint::Radial { inner: 0xff, outer: 0 } },
            Prim::Line { from: (1., 1.), to: (2., 2.), width: 0.5, color: 0xaabbccdd },
            Prim::Text { origin: (3., 4.), text: "~é".into(), size: 10., color: 0x010203ff },
            Prim::Scrim { rect, radius: 1., alpha: 0.5, feather: 40. },
        ];
        assert_eq!(
            pack(&prims),
            [
                [RECT, 1., 2., 3., 4., 5., 1., 4386., 13124., 65535., 65535., 90.].as_slice(),
                &[CIRCLE, 6., 7., 8., 2., 0., 255., 0., 0., 0.],
                &[LINE, 1., 1., 2., 2., 0.5, 43707., 52445.],
                &[TEXT, 3., 4., 10., 258., 1023., 2., 126., 233.],
                &[SCRIM, 1., 2., 3., 4., 1., 0.5, 40.],
            ]
            .concat()
        );
    }

    fn kinds(frame: &[f32]) -> Vec<f32> {
        let (mut at, mut kinds) = (0, Vec::new());
        while let Some(kind) = frame.get(at) {
            kinds.push(*kind);
            at += if *kind == GLOW {
                14
            } else if *kind == CIRCLE {
                10
            } else {
                8
            };
        }
        assert_eq!(at, frame.len());
        kinds
    }

    #[test]
    fn a_search_bar_effect_glows_beneath_its_glints_and_rests_without_a_time() {
        let blue = |kind| Style::new(kind, &[0x1f75b0ff], 100, 50);
        let field = (400., 54.);
        assert!(effect(&blue(Effect::None), field, 27., Some(1.)).is_empty());
        let sparks = kinds(&effect(&blue(Effect::Sparkle), field, 27., None));
        assert!(sparks.contains(&GLOW) && sparks.contains(&CIRCLE) && sparks.is_sorted_by(|a, b| a >= b), "{sparks:?}");
        assert_eq!(kinds(&effect(&blue(Effect::Glow), field, 27., None)), [SCRIM], "the running light is no still picture");
        let running = kinds(&effect(&blue(Effect::Glow), field, 27., Some(1.)));
        assert!(running[0] == SCRIM && running.contains(&GLOW), "{running:?}");
        assert_eq!(effect(&blue(Effect::Aurora), field, 27., None), effect(&blue(Effect::Aurora), field, 27., Some(0.)));
        assert!(effect(&blue(Effect::Aurora), field, 27., Some(f32::NAN)).iter().all(|n| n.is_finite()));
    }
}
