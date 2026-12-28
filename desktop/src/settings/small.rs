// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tarn's own window in small, as the pictures of themes and tab modes show it: the start page in
//! the theme's colours, on the theme's backdrop, with the tabs where the layout has them.

use browser_core::backdrop::{Prim, Rect, Stage};
use browser_core::floating::{self, Floating};
use browser_core::theme::Scheme;
use browser_core::theme_library::{self as library, Card};
use rune::{Anim, Pixels, Shape, ShapeGradient};

use super::*;
use crate::design::{Lens, themed};

/// How wide the window drawn is; its height follows the picture's.
const WIDE: f32 = 800.0;
const SIDEBAR: f32 = 216.0;
const BAR: f32 = size::HEADER - 2.0 * size::INSET;

/// What lies behind the window's sheets.
#[derive(Clone)]
pub enum Behind {
    Lake(Pixels),
    Scene(Vec<Prim>),
}

/// The backdrop of `c` for a start page `w` by `h`, as the user's choice of backdrop has it.
pub fn behind(s: &State, c: &Card, w: f32, h: f32) -> Behind {
    let lake = (library::backdrop_choice(&s.core.disk) == library::BackdropChoice::Lake)
        .then(|| floating::lake(&c.tokens, c.scheme == Scheme::Light, w, h, h * floating::NAMES))
        .flatten()
        .and_then(|svg| crate::backdrop::raster(&svg, 480));
    lake.map_or_else(|| Behind::Scene(Stage::new(c.scene.clone()).still((w, h), Rect::default())), Behind::Lake)
}

/// The window of `c` with its tabs as in `layout`, `w` by `h` points.
pub fn window(s: &State, c: &Card, layout: Layout, (w, h): (f32, f32)) -> El {
    let (t, light, k) = (&c.tokens, c.scheme == Scheme::Light, w / WIDE);
    let (wide, high) = (WIDE, h / k);
    let p = themed(t, !light);
    let glass = library::system_glass() && library::glass_on(&s.core.disk);
    let seen = floating::see_through(t, library::glass_strength(&s.core.disk));
    let look = Floating::of(&seen, light, true);
    let (sheet, ink) = if glass { (Color::srgba(look.bar), Color::srgba(look.text)) } else { (p.backdrop, p.ink) };
    let [tile, raised] = if glass { [false, true].map(|on| Lens::of(!light, on).fill) } else { [p.tile, p.raised] };
    let edge = if t.outlined() { p.card_edge } else { p.line };

    let side = layout == Layout::Sidebar;
    let left = if side { size::INSET + SIDEBAR } else { 0.0 };
    let from = if c.scene.stands() { left } else { 0.0 };
    let scene = el().absolute(from, 0.0).size(wide - from, high).clip_rounded(0.0);
    let scene = match s.theme_picture(c, wide - from, high) {
        Behind::Lake(lake) => scene.pixels_fit(&lake, rune::SurfaceFit::Stretch),
        Behind::Scene(prims) => scene.children(crate::backdrop::paint(prims, [wide - from, high], Color::TRANSPARENT)),
    };

    let whole = [0.0, 0.0, wide, high];
    let ground = ShapeGradient::linear_angle(std::f32::consts::PI, [(0.0, Color::srgba(t.backdrop.from | 0xff)), (1.0, Color::srgba(t.backdrop.to | 0xff))]);
    let ground = Shape::new().rounded_rect_gradient(whole, 0.0, ground);
    let line = |shape: Shape, x: f32, y: f32, w: f32, a: f32| shape.rounded_rect([x, y - 4.0, w, 8.0], 4.0, ink.alpha(ink.a * a));
    // What a sheet's blur leaves of the backdrop is its colour.
    let calm = p.backdrop.alpha(if glass { 0.75 } else { 1.0 });
    let pane = |shape: Shape, [x, y, w, h]: [f32; 4], corner: f32, fill: Color| {
        let r = [x, y, w, h];
        shape.rounded_rect([x - 1.5, y - 1.5, w + 3.0, h + 3.0], corner + 1.5, edge).rounded_rect(r, corner, calm).rounded_rect(r, corner, fill)
    };
    let tab = |shape: Shape, r: [f32; 4]| if t.outlined() { pane(shape, r, 10.0, raised) } else { shape.rounded_rect(r, 10.0, raised) };

    let mut shape = Shape::new();
    shape = match layout {
        Layout::Sidebar => {
            shape = pane(shape, [size::INSET, size::INSET, SIDEBAR, high - 2.0 * size::INSET], radius::float(), sheet);
            for x in [16.0, 67.0, 118.0, 169.0] {
                shape = shape.rounded_rect([x, 54.0, 45.0, 34.0], 10.0, tile);
            }
            shape = tab(shape, [16.0, 106.0, 198.0, 34.0]);
            for (n, w) in [84.0, 142.0, 108.0, 126.0].into_iter().enumerate() {
                let y = 123.0 + 36.0 * n as f32;
                shape = line(shape.rounded_rect([26.0, y - 7.0, 14.0, 14.0], 4.0, ink.alpha(0.45)), 52.0, y, w, if n == 0 { 0.9 } else { 0.5 });
            }
            line(shape, 84.0, high - 27.0, 62.0, 0.5)
        }
        Layout::TopTabs => {
            shape = pane(shape, [size::INSET, size::INSET, wide - 2.0 * size::INSET, size::TOP_BAR], radius::float(), sheet);
            shape = tab(shape, [100.0, 13.0, 176.0, 30.0]);
            for (n, w) in [84.0, 104.0, 76.0].into_iter().enumerate() {
                let x = 110.0 + 184.0 * n as f32;
                shape = line(shape.rounded_rect([x, 21.0, 14.0, 14.0], 4.0, ink.alpha(0.45)), x + 26.0, 28.0, w, if n == 0 { 0.9 } else { 0.5 });
            }
            line(tab(shape, [wide / 2.0 - 200.0, 50.0, 400.0, 30.0]), wide / 2.0 - 180.0, 65.0, 96.0, 0.5)
        }
        Layout::Gestures => {
            let y = high - size::INSET - BAR;
            shape = pane(shape, [size::INSET, y, wide - 2.0 * size::INSET, BAR], BAR / 2.0, sheet);
            shape = line(shape, wide / 2.0 - 60.0, y + BAR / 2.0, 120.0, 0.8);
            for x in [26.0, wide - 40.0] {
                shape = shape.rounded_rect([x, y + BAR / 2.0 - 7.0, 14.0, 14.0], 4.0, ink.alpha(0.6));
            }
            shape
        }
    };
    for (n, colour) in [0xec6a5e, 0xf4bf4f, 0x61c554].into_iter().enumerate().filter(|_| cfg!(target_os = "macos")) {
        shape = shape.rounded_rect([22.0 + 23.0 * n as f32, 22.0, 14.0, 14.0], 7.0, Color::srgb(colour));
    }
    let (long, y) = (340.0, high * floating::SHORE);
    let field = [left + (wide - left - long) / 2.0, y, long, 44.0];
    let shape = pane(shape, field, 22.0, sheet).rounded_rect(field, 22.0, raised);
    let shape = line(shape, field[0] + 24.0, y + 22.0, 150.0, 0.5);

    let layer = |shape: Shape| el().absolute(0.0, 0.0).size(wide, high).shape(shape);
    let inner = el().absolute(wide * (k - 1.0) / 2.0, high * (k - 1.0) / 2.0).size(wide, high).scale(k).scale_motion(Anim::INSTANT);
    el().size(w, h).a11y_hidden().inert().child(inner.child(layer(ground)).child(scene).child(layer(shape)))
}
