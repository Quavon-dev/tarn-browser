// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::f32::consts::TAU;
use std::time::Duration;

use browser_core::effects::{self, Effect, Style};
use nsh_core::element::{BoxShadow, Color};
use nsh_core::prelude::*;

use crate::theme::{Theme, themed};

pub use effects::STILL;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dot {
    pub x: f32,
    pub y: f32,
    pub radius: f32,
    pub fill: Rgba,
    pub soft: bool,
}

pub fn dots(style: &Style, width: f32, height: f32, t: f32) -> Vec<Dot> {
    let mut dots = effects::frame(style, width, height, Theme::radius_card(), t)
        .into_iter()
        .enumerate()
        .filter(|(_, p)| p.alpha > 0.01)
        .flat_map(|(i, p)| {
            let color = rgba(style.color(i).unwrap_or(u32::MAX));
            let (((r, g, b), a), glint) = effects::shade(&p, (color.r, color.g, color.b));
            let glow = Dot { x: p.x, y: p.y, radius: p.radius * effects::HALO, fill: Rgba { r, g, b, a }, soft: true };
            let glint = glint.map(|((r, g, b), a)| Dot { radius: p.radius * effects::GLINT, fill: Rgba { r, g, b, a }, soft: false, ..glow });
            std::iter::once(glow).chain(glint)
        })
        .collect::<Vec<Dot>>();
    dots.sort_by_key(|d| !d.soft);
    dots
}

fn paint(painter: Painter, d: Dot, (dx, dy): (f32, f32)) -> Painter {
    let (x, y) = (dx + d.x, dy + d.y);
    let painter = if d.soft {
        let at = Point::new(Points(x), Points(y));
        let gradient = nsh_core::canvas::CanvasGradient::radial(at, Points(0.), at, Points(d.radius));
        painter.fill_style(
            effects::GLOW_STOPS.into_iter().fold(gradient, |g, (at, share)| g.add_color_stop(Percentage(at), Rgba { a: d.fill.a * share, ..d.fill })),
        )
    } else {
        painter.fill_style(d.fill)
    };
    painter.begin_path().arc(x, y, d.radius, 0., TAU).fill()
}

fn glow(style: &Style, t: f32) -> Vec<BoxShadow> {
    let color = rgba(style.color(0).unwrap_or(u32::MAX));
    let alpha = (0.55 * style.pulse(t) * color.a * 255.).round() as u32;
    let byte = |v: f32| (v * 255.).round() as u32;
    vec![BoxShadow {
        offset_x: Points(0.),
        offset_y: Points(0.),
        blur: Points(effects::GLOW_BLUR),
        spread: Points(effects::GLOW_SPREAD),
        color: Color(byte(color.r) << 24 | byte(color.g) << 16 | byte(color.b) << 8 | alpha),
        inset: false,
    }]
}

pub fn search_fx(row: f32) -> AnyElement {
    themed(move || {
        let style = Theme::search_effect();
        let effect = style.kind;
        if effect == Effect::None {
            return None;
        }
        let t = signal(STILL);
        let size = signal((0f32, 0f32));
        crate::motion::while_active(Duration::from_secs_f32(1. / effect.fps().max(1.)), || true, move |held| t.set(style.clock(held)));
        nsh_core::prelude::effect(move || {
            if crate::motion::reduced() {
                t.set(STILL);
            }
        });
        let (side, rise) = effects::reach(effect, row);
        let card = move || view().absolute().top(px(rise)).left(px(side)).right(px(side)).bottom(px(side)).rounded(px(Theme::radius_card()));
        let underlay = card().bg(Rgba { a: 1., ..Theme::page() });
        let layer = view()
            .absolute()
            .top(px(-rise))
            .left(px(-side))
            .right(px(-side))
            .bottom(px(-side))
            .overflow_hidden()
            .pointer_events(PointerEvents::None)
            .accessibility_elements_hidden(true);
        let painter = move || {
            let (w, h) = size.get();
            let width = w - 2. * side;
            let height = if effect.around_card() { h - rise - side } else { row };
            dots(&style, width, height, t.get()).into_iter().fold(Painter::new(), |p, d| paint(p, d, (side, rise)))
        };
        let canvas = canvas(painter).size_full();
        let layer = layer.on_layout(move |b: &Bounds<Points>| {
            let next = (b.size.width.0, b.size.height.0);
            if size.get_untracked() != next {
                size.set(next);
            }
        });
        Some(match effect {
            Effect::Glow => layer.child(dynamic(move || card().shadow(glow(&style, t.get())))).child(canvas).child(underlay),
            _ => layer.child(canvas).child(underlay),
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_particle_is_a_soft_glow_and_sparks_add_a_glint() {
        let blue = |kind| Style::new(kind, &[0x1f75b0ff], 100, 50);
        let aurora = dots(&blue(Effect::Aurora), 400., 54., STILL);
        assert!(!aurora.is_empty() && aurora.iter().all(|d| d.soft), "no hard edges in the aurora");
        let sparkle = dots(&blue(Effect::Sparkle), 400., 54., STILL);
        let glints: Vec<&Dot> = sparkle.iter().filter(|d| !d.soft).collect();
        assert!(
            !glints.is_empty() && glints.iter().all(|g| sparkle.iter().any(|d| d.soft && d.x == g.x && d.radius > g.radius)),
            "a glint sits inside its glow"
        );
        assert!(sparkle.windows(2).all(|w| w[0].soft || !w[1].soft), "glints paint last");
        assert!(!dots(&blue(Effect::Glow), 400., 54., 1.).is_empty(), "the glow carries its running light");
        assert!(dots(&blue(Effect::Glow), 400., 54., STILL).is_empty(), "but not in a still frame");
        assert_eq!(dots(&blue(Effect::Sparkle), 400., 54., STILL), dots(&blue(Effect::Sparkle), 400., 54., STILL));
        let ring = glow(&blue(Effect::Glow), 0.)[0].color.0;
        assert_eq!(ring >> 8, 0x1f75b0);
        assert!((ring & 0xff) > 0 && (ring & 0xff) <= 0x8d);
    }

    #[test]
    fn particles_take_the_colours_in_turn_and_intensity_dims_them() {
        let (red, green) = (0xff0000ff, 0x00ff00ff);
        let both = dots(&Style::new(Effect::Aurora, &[red, green], 100, 50), 400., 54., STILL);
        assert_eq!(both[0], dots(&Style::new(Effect::Aurora, &[red], 100, 50), 400., 54., STILL)[0]);
        assert_eq!(both[1], dots(&Style::new(Effect::Aurora, &[green], 100, 50), 400., 54., STILL)[1]);
        let faint = dots(&Style::new(Effect::Aurora, &[red], 30, 50), 400., 54., STILL);
        assert!(faint.iter().map(|d| d.fill.a).sum::<f32>() < both.iter().map(|d| d.fill.a).sum::<f32>());
        let dim = glow(&Style::new(Effect::Glow, &[red], 30, 50), 0.)[0].color.0 & 0xff;
        assert!(dim < glow(&Style::new(Effect::Glow, &[red], 100, 50), 0.)[0].color.0 & 0xff);
    }
}
