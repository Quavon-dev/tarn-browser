// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The chrome that floats over a web page on Liquid Glass: how much of the page each theme lets
//! through while its text stays readable on any page, and the lake on the start page.

use crate::theme::{Tokens, contrast, over, toward};

const WHITE: u32 = 0xffffffff;
const BLACK: u32 = 0x000000ff;
const NIGHT: u32 = 0x05080cff;
const READABLE: f32 = 4.5;
/// How much of the page the clearest glass lets through, over a page of the theme's own scheme
/// and over one of the other, where thin glass turns muddy.
const CLEAREST: [f32; 2] = [0.62, 0.16];

/// The colours of a theme's chrome over a page. `bar` and `card` carry in their alpha how much of
/// the page they hide.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Floating {
    pub bar: u32,
    pub card: u32,
    pub text: u32,
    pub muted: u32,
    pub label: u32,
    pub selected: u32,
}

fn mix(a: u32, b: u32, share: f32) -> u32 {
    toward(b, a, share) | 0xff
}

fn alpha(c: u32, a: f32) -> u32 {
    c & !0xff | (a.clamp(0., 1.) * 255.).round() as u32
}

fn opacity(c: u32) -> f32 {
    (c & 0xff) as f32 / 255.
}

/// `fg`'s lowest contrast on `glass`, under the fill `on`, over a white and a black page. Every
/// other page lies between the two.
fn lowest(fg: u32, glass: u32, on: u32) -> f32 {
    [WHITE, BLACK].map(|page| contrast(fg, over(on, over(glass, page)))).into_iter().fold(f32::MAX, f32::min)
}

fn steps(from: f32) -> impl Iterator<Item = f32> {
    (0..=100).map(move |n| from + n as f32 / 100.).take_while(|k| *k < 1.).chain([1.])
}

/// `fill` as clear as `wanted` allows, hiding more of the page until every one of `inks` reads on
/// it over any page. For colours that stay fixed, such as the address and its warnings.
pub fn hiding(fill: u32, wanted: f32, inks: &[u32]) -> u32 {
    let at = steps(wanted.clamp(0., 1.)).find(|k| inks.iter().all(|ink| lowest(*ink, alpha(fill, *k), 0) >= READABLE));
    alpha(fill, at.unwrap_or(1.))
}

/// `hiding` for security colours: `own`, Tarn's fill, where some ink cannot read on `fill` at all.
/// `inks` read on the bare fill, the first two also under the fixed tint `on`.
pub fn guarded(fill: u32, own: u32, wanted: f32, inks: &[u32], on: u32) -> u32 {
    let reads = |glass: u32| inks.iter().all(|ink| lowest(*ink, glass, 0) >= READABLE) && inks.iter().take(2).all(|ink| lowest(*ink, glass, on) >= READABLE);
    let fill = if reads(fill | 0xff) { fill } else { own };
    alpha(fill, steps(wanted.clamp(0., 1.)).find(|k| reads(alpha(fill, *k))).unwrap_or(1.))
}

/// How much of a page a theme's glass hides before readability asks for more. `matched`: the page
/// is as light or as dark as the theme.
pub fn wanted(t: &Tokens, matched: bool) -> f32 {
    1. - CLEAREST[usize::from(!matched)] * f32::from(t.glass.min(100)) / 100.
}

/// The ends of a card filled with the theme's accent, dark enough for white words.
pub fn banner(t: &Tokens) -> [u32; 2] {
    let mut from = t.accent | 0xff;
    while contrast(WHITE, from) < READABLE {
        from = mix(BLACK, from, 0.04);
    }
    [from, mix(BLACK, from, 0.5)]
}

impl Floating {
    /// Keeps the glass as clear as the theme asks: text grows stronger first, then the marked row
    /// softer, and only then does the glass hide more of the page.
    pub fn of(t: &Tokens, light: bool, matched: bool) -> Floating {
        let wanted = wanted(t, matched);
        let solid = t.glass == 0;
        let text = if solid { t.text } else { mix(if light { NIGHT } else { WHITE }, t.text, 0.6) };
        let mut selected = if lowest(t.text, t.sidebar.from | 0xff, t.selected) < 5.5 { alpha(t.text, 0.12) } else { t.selected };
        let marked = selected;
        let mut fit = |glass: u32| {
            for k in steps(wanted) {
                let glass = alpha(glass, k);
                if [t.hover, t.control].iter().any(|on| lowest(text, glass, *on) < READABLE) {
                    continue;
                }
                let softer = (0..=9).map(|n| alpha(marked, opacity(marked) * (1. - n as f32 * 0.05)));
                if let Some(fill) = softer.into_iter().find(|fill| lowest(text, glass, *fill) >= READABLE) {
                    if fill & 0xff < selected & 0xff {
                        selected = fill;
                    }
                    return glass;
                }
            }
            glass | 0xff
        };
        let mut glass = |colour: u32, enough: f32| {
            let mut colour = colour | 0xff;
            let mut found = fit(colour);
            for _ in 0..if light || solid { 0 } else { 8 } {
                if opacity(found) <= wanted.max(enough) {
                    break;
                }
                colour = mix(t.backdrop.from, colour, 0.3);
                found = fit(colour);
            }
            found
        };
        let (bar, card) = (glass(t.sidebar.from, 0.7), glass(t.surface, 0.72));
        let reads = |c: u32| [bar, card].iter().all(|g| [0, t.hover].iter().all(|on| lowest(c, *g, *on) >= READABLE));
        let lift = |c: u32| {
            (0..=10).map(|n| n as f32 / 10.).map(|k| alpha(if k > 0. { mix(text, c, k) } else { c }, opacity(c) + k)).find(|c| reads(*c)).unwrap_or(text)
        };
        Floating { bar, card, text, muted: lift(t.muted), label: lift(t.space_label), selected }
    }
}

/// The share of the start page's height at which the lake begins.
pub const SHORE: f32 = 0.58;
const LAND: (f32, f32) = (1280., 400.);
const PEAK: f32 = 764.;
const FAR: &str = "M0 250C80 200 140 190 200 215C270 160 330 130 400 170C470 210 520 180 590 150C660 120 740 190 800 180C880 160 940 110 1010 150C1080 190 1160 170 1280 130V400H0Z";
const MOUNTAIN: &str = "M400 400C510 330 580 240 648 150C685 98 706 66 728 66C752 66 775 98 812 152C880 250 970 340 1080 400Z";
const SHADED: &str = "M728 66C752 66 775 98 812 152C880 250 970 340 1080 400H800L764 336L806 280L762 216L782 170L742 122Z";
const SNOW: &str =
    "M728 66C752 66 772 93 796 128C784 142 774 130 762 144C750 156 742 134 728 148C714 160 706 138 694 148C684 156 674 140 664 128C688 93 706 66 728 66Z";
const NEAR: &str = "M0 400V292C120 252 230 300 330 340C420 374 500 392 580 400ZM1280 400V270C1180 252 1090 318 1000 354C930 380 880 394 820 400Z";

struct Lake {
    sky: [u32; 2],
    far: u32,
    mountain: u32,
    shaded: u32,
    snow: u32,
    near: u32,
    water: [u32; 2],
}

/// Where the names under the start page's sites sit on the water.
fn under_names(water: [u32; 2]) -> u32 {
    mix(water[0], water[1], 0.35)
}

impl Lake {
    fn of(t: &Tokens, light: bool) -> Lake {
        let [haze, ridge, crest, _] = t.fog.map(|c| c | 0xff);
        let (back, page, accent, text) = (t.backdrop.from | 0xff, t.page | 0xff, t.accent | 0xff, t.text | 0xff);
        let mut lake = if light {
            Lake {
                sky: [haze, page],
                far: mix(ridge, haze, 0.6),
                mountain: mix(accent, WHITE, 0.74),
                shaded: mix(accent, text, 0.84),
                snow: WHITE,
                near: mix(crest, text, 0.6),
                water: [mix(ridge, haze, 0.6), mix(crest, text, 0.7)],
            }
        } else {
            Lake {
                sky: [back, haze],
                far: mix(haze, ridge, 0.72),
                mountain: mix(accent, back, 0.5),
                shaded: mix(accent, back, 0.3),
                snow: crest,
                near: mix(back, BLACK, 0.86),
                water: [haze, back],
            }
        };
        while contrast(WHITE, under_names(lake.water)) < 4.6 {
            lake.water = lake.water.map(|c| mix(BLACK, c, 0.04));
        }
        lake
    }
}

/// The start page's lake in the theme's colours, as an SVG `width` by `height`. `None` for a theme
/// without glass, such as High Contrast, whose start page stays plain.
pub fn lake(t: &Tokens, light: bool, width: f32, height: f32) -> Option<String> {
    if t.glass == 0 || width <= 0. || height <= 0. {
        return None;
    }
    let Lake { sky, far, mountain, shaded, snow, near, water } = Lake::of(t, light);
    let hex = |c: u32| format!("#{:06x}", c >> 8);
    let shore = height * SHORE;
    let deep = height - shore;
    let scale = (width / LAND.0).max(height * 0.5 / LAND.1);
    let x = (width / 2. - PEAK * scale).clamp(width - LAND.0 * scale, 0.);
    let path = |d: &str, c: u32| format!("<path fill=\"{}\" d=\"{d}\"/>", hex(c));
    let land = format!(
        "{}<g transform=\"translate(36)\">{}{}{}</g>{}",
        path(FAR, far),
        path(MOUNTAIN, mountain),
        path(SHADED, shaded),
        path(SNOW, snow),
        path(NEAR, near)
    );
    let gradient = |id: &str, stops: [(f32, u32, f32); 2], from: f32, to: f32| {
        let stops = stops.map(|(at, c, o)| format!("<stop offset=\"{at}\" stop-color=\"{}\" stop-opacity=\"{o}\"/>", hex(c))).concat();
        format!("<linearGradient id=\"{id}\" gradientUnits=\"userSpaceOnUse\" x1=\"0\" y1=\"{from}\" x2=\"0\" y2=\"{to}\">{stops}</linearGradient>")
    };
    let defs = [
        gradient("sky", [(0., sky[0], 1.), (1., sky[1], 1.)], 0., shore),
        gradient("water", [(0., water[0], 1.), (1., water[1], 1.)], shore, height),
        gradient("deep", [(0.2, water[1], 0.), (0.92, water[1], 1.)], shore, height),
    ]
    .concat();
    let lake = |fill: &str| format!("<rect y=\"{shore}\" width=\"{width}\" height=\"{deep}\" fill=\"url(#{fill})\"/>");
    let (above, mirrored) = (shore - LAND.1 * scale, shore + LAND.1 * scale);
    Some(format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\" viewBox=\"0 0 {width} {height}\"><defs>{defs}</defs>\
         <rect width=\"{width}\" height=\"{height}\" fill=\"url(#sky)\"/><g transform=\"translate({x} {above}) scale({scale})\">{land}</g>{}\
         <g opacity=\"0.42\" transform=\"translate({x} {mirrored}) scale({scale} -{scale})\">{land}</g>{}\
         <rect y=\"{shore}\" width=\"{width}\" height=\"1\" fill=\"#fff\" fill-opacity=\"0.3\"/></svg>",
        lake("water"),
        lake("deep"),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{
        BUILT_IN, DANGER_DARK, DANGER_LIGHT, RETIRED, SHIELD_RAISED_DARK, SHIELD_RAISED_LIGHT, Scheme, Source, WARNING_DARK, WARNING_LIGHT, parse, secure_fill,
    };

    fn themes() -> impl Iterator<Item = (&'static str, Tokens, bool)> {
        BUILT_IN.iter().chain(&RETIRED).map(|(id, css)| {
            let p = parse(css, Source::BuiltIn).unwrap();
            (*id, p.tokens, p.meta.scheme == Scheme::Light)
        })
    }

    fn reads_everywhere(t: &Tokens, light: bool, at: &str) {
        for matched in [true, false] {
            let f = Floating::of(t, light, matched);
            for glass in [f.bar, f.card] {
                for ink in [f.text, f.muted, f.label] {
                    for on in [0, t.hover] {
                        assert!(lowest(ink, glass, on) >= READABLE, "{at}: {ink:08x} on {glass:08x}");
                    }
                }
                assert!(lowest(f.text, glass, t.control) >= READABLE, "{at}: a button on {glass:08x}");
                assert!(lowest(f.text, glass, f.selected) >= READABLE, "{at}: the marked row on {glass:08x}");
            }
        }
    }

    #[test]
    fn every_theme_reads_over_any_page() {
        for (id, t, light) in themes() {
            reads_everywhere(&t, light, id);
        }
    }

    #[test]
    fn a_theme_of_any_two_colours_reads_over_any_page() {
        for a in (0..=0xff).step_by(51) {
            for b in (0..=0xff).step_by(51) {
                for (scheme, light) in [("dark", false), ("light", true)] {
                    let css = format!(
                        "@tarn-theme {{ name: \"x\"; scheme: {scheme}; }} :root {{ --tarn-sidebar: rgb({a}, {b}, 90); --tarn-surface: rgb({b}, {a}, 160); --tarn-backdrop: rgb({b}, 40, {a}); --tarn-glass: 100; }}"
                    );
                    reads_everywhere(&parse(&css, Source::Yours).unwrap().tokens, light, &css);
                }
            }
        }
    }

    #[test]
    fn glass_themes_let_the_page_through() {
        for (id, t, light) in themes().filter(|(_, t, _)| t.glass > 0) {
            let f = Floating::of(&t, light, true);
            assert!(opacity(f.bar) <= 0.8 && opacity(f.card) <= 0.85, "{id}: {:.2} {:.2}", opacity(f.bar), opacity(f.card));
            assert!(opacity(Floating::of(&t, light, false).bar) >= opacity(f.bar), "{id}: thicker over the other kind of page");
        }
    }

    #[test]
    fn high_contrast_has_no_glass_and_no_lake() {
        let (_, t, light) = themes().find(|(id, ..)| *id == "high-contrast").unwrap();
        let f = Floating::of(&t, light, true);
        assert_eq!((f.bar & 0xff, f.card & 0xff, f.text), (0xff, 0xff, t.text));
        assert_eq!(lake(&t, light, 400., 800.), None);
    }

    #[test]
    fn fixed_colours_read_on_every_themes_address() {
        for (id, t, light) in themes() {
            let base = if light { Tokens::LIGHT } else { Tokens::DARK };
            let warnings = if light { [WARNING_LIGHT, DANGER_LIGHT] } else { [WARNING_DARK, DANGER_DARK] };
            let raised = if light { SHIELD_RAISED_LIGHT } else { SHIELD_RAISED_DARK };
            for inks in [vec![base.text, base.muted], vec![base.text, raised], vec![base.text, base.muted, warnings[0], warnings[1]]] {
                for matched in [true, false] {
                    let chip = hiding(secure_fill(&t, light, |t| t.panel_nav), wanted(&t, matched), &inks);
                    for ink in &inks {
                        assert!(lowest(*ink, chip, 0) >= READABLE, "{id}: {ink:08x} on {chip:08x}");
                    }
                }
            }
        }
    }

    #[test]
    fn fixed_colours_read_on_every_guarded_card_even_in_a_hostile_theme() {
        let hostile = [WARNING_DARK, DANGER_LIGHT, WHITE, BLACK, 0x808080ff].into_iter().flat_map(|c| {
            [(Tokens::DARK, false), (Tokens::LIGHT, true)]
                .map(|(t, light)| ("hostile", Tokens { surface: c, sidebar: crate::theme::Gradient { from: c, ..t.sidebar }, glass: 100, ..t }, light))
        });
        for (id, t, light) in themes().chain(hostile) {
            let base = if light { Tokens::LIGHT } else { Tokens::DARK };
            let inks = [base.text, base.muted, if light { WARNING_LIGHT } else { WARNING_DARK }];
            for matched in [true, false] {
                let f = Floating::of(&t, light, matched);
                for fill in [f.bar, f.card, secure_fill(&t, light, |t| t.surface)] {
                    let card = guarded(fill, base.surface | 0xff, wanted(&t, matched), &inks, base.control);
                    for (ink, on) in inks.into_iter().map(|ink| (ink, 0)).chain([(inks[0], base.control), (inks[1], base.control)]) {
                        assert!(lowest(ink, card, on) >= READABLE, "{id}: {ink:08x} on {card:08x} under {on:08x}");
                    }
                }
            }
        }
    }

    #[test]
    fn white_words_read_on_every_themes_banner() {
        for (id, t, _) in themes() {
            for accent in std::iter::once(t.accent).chain(crate::prefs::ACCENTS.map(|(_, c)| c << 8 | 0xff)).chain([WHITE]) {
                assert!(banner(&Tokens { accent, ..t }).iter().all(|c| contrast(WHITE, *c) >= READABLE), "{id}: {accent:08x}");
            }
        }
    }

    #[test]
    fn names_on_the_water_read_in_every_theme() {
        for (id, t, light) in themes() {
            assert!(contrast(WHITE, under_names(Lake::of(&t, light).water)) >= 4.6, "{id}");
        }
    }

    #[test]
    fn the_lake_covers_a_phone_and_a_wide_window() {
        for (w, h) in [(402., 874.), (1280., 800.), (2560., 900.), (700., 1400.)] {
            let svg = lake(&Tokens::DARK, false, w, h).unwrap();
            let x: f32 = svg.split("translate(").nth(1).unwrap().split(' ').next().unwrap().parse().unwrap();
            let scale: f32 = svg.split("scale(").nth(1).unwrap().split(')').next().unwrap().parse().unwrap();
            assert!(x <= 0. && x + LAND.0 * scale >= w - 0.5, "{w}x{h}: land from {x} at {scale}");
            assert!(!svg.contains("NaN"));
        }
    }
}
