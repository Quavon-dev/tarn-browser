// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What Tarn's own pages (history, bookmarks, notes and the like) lie on.

use crate::floating::{self, mix};
use crate::theme::{Tokens, contrast, over};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ground {
    Flat,
    /// An article, all but white.
    Page,
    /// Warm, for notes.
    Paper,
    Slate,
    Dusk,
    /// A dotted board.
    Dots,
}

const READABLE: f32 = 4.5;
/// The most of a backdrop that shows behind words, in percent, and the share of it left at the foot.
const BEHIND: u32 = 50;
const FOOT: f32 = 0.5;
/// The most accent a dark pane is made to be read on.
const MOST_TINT: f32 = 0.14;
const DOT: f32 = 22.;

type Stop = (f32, u32);

impl Ground {
    /// Tarn's own colours, from the top to the bottom.
    fn own(self, light: bool) -> [Stop; 3] {
        match (self, light) {
            (Ground::Flat, true) => [(0., 0xf5f7faff); 3],
            (Ground::Flat, false) => [(0., 0x11161cff); 3],
            (Ground::Page, true) => [(0., 0xfbfaf7ff); 3],
            (Ground::Page, false) => [(0., 0x14171bff); 3],
            (Ground::Paper, true) => [(0., 0xf3ecdbff), (0.5, 0xf6f0e1ff), (1., 0xf8f3e7ff)],
            (Ground::Paper, false) => [(0., 0x1e1b15ff), (0.5, 0x1c1914ff), (1., 0x191712ff)],
            (Ground::Slate, true) => [(0., 0xe9eef5ff), (0.5, 0xf0f4f8ff), (1., 0xf7f9fbff)],
            (Ground::Slate, false) => [(0., 0x171d26ff), (0.5, 0x141a21ff), (1., 0x11161cff)],
            (Ground::Dusk, true) => [(0., 0xece6f3ff), (0.7, 0xf8f4f1ff), (1., 0xf8f4f1ff)],
            (Ground::Dusk, false) => [(0., 0x201a2eff), (0.7, 0x12151cff), (1., 0x12151cff)],
            (Ground::Dots, true) => [(0., 0xedf1f5ff); 3],
            (Ground::Dots, false) => [(0., 0x12171eff); 3],
        }
    }

    /// How much of the theme's accent is in the top and the middle.
    fn tint(self) -> [f32; 2] {
        match self {
            Ground::Paper | Ground::Slate | Ground::Dusk => [0.08, 0.04],
            Ground::Flat | Ground::Page | Ground::Dots => [0.; 2],
        }
    }

    /// The ground's colours: Tarn's own in its `own` theme, else the theme's page with some of its
    /// accent, as much as its text allows; plain in High Contrast.
    pub fn stops(self, t: &Tokens, light: bool, own: bool) -> [(f32, u32); 3] {
        let page = t.page | 0xff;
        if t.outlined() {
            return [(0., page); 3];
        }
        if own {
            return self.own(light);
        }
        let [top, middle] = self.tint().map(|share| tinted(t, page, share));
        [(0., top), (0.35, middle), (1., page)]
    }
}

const TILES: [u32; 8] = [0x2a7f86, 0x33679c, 0x8a4fa3, 0x3f7a4c, 0xc2456e, 0xa85b17, 0x44506a, 0x6b568f];

/// The letter a site without an icon is shown with, white on its colour (`0xRRGGBB`); the same for
/// a site every time.
pub fn letter_tile(host: &str) -> Option<(char, u32)> {
    let host = host.strip_prefix("www.").unwrap_or(host);
    let letter = host.chars().find(|c| c.is_alphanumeric())?.to_uppercase().next()?;
    let hash = host.bytes().fold(0u32, |h, b| h.wrapping_mul(31).wrapping_add(b.into()));
    Some((letter, TILES[hash as usize % TILES.len()]))
}

/// The pale pane a page's content lies on and its edge; in High Contrast the theme's own surface.
pub fn surface(t: &Tokens, light: bool) -> [u32; 2] {
    if t.outlined() {
        return [over(t.surface, t.page | 0xff), t.surface_edge];
    }
    if light {
        return [0xffffffc9, 0x0a193012];
    }
    let page = t.page | 0xff;
    let grounds = [page, tinted(t, page, MOST_TINT)];
    let shows = (0..=0x0d).rev().find(|a| grounds.iter().all(|on| reads(t, page, over(0xffffff00 | a, *on))));
    [0xffffff00 | shows.unwrap_or(0), 0xffffff14]
}

/// The bar that floats over every page: its fill and edge, the chosen page's pill, and the inks.
pub struct Bar {
    pub fill: u32,
    pub edge: u32,
    pub chosen: u32,
    pub chosen_edge: u32,
    pub ink: u32,
    pub muted: u32,
    pub accent: u32,
}

/// The bar's colours, paler than the page in a light theme and lighter in a dark one. `clear` lets
/// some of what scrolls under it through, as far as its words read over black and white.
pub fn bar(t: &Tokens, light: bool, clear: bool) -> Bar {
    let page = t.page | 0xff;
    let surface = over(t.surface, page);
    let text_reads = |on: &u32| contrast(t.text, *on) >= READABLE;
    let (solid, chosen, chosen_edge) = if t.outlined() {
        (surface, over(t.selected, surface), t.text)
    } else {
        let fill = mix(surface, page, 0.4);
        let lit = |n: u32| mix(over(t.text, fill), fill, n as f32 / 100.);
        let chosen = if light { surface } else { (0..=16).rev().map(lit).find(text_reads).unwrap_or(fill) };
        (fill, chosen, t.surface_edge)
    };
    let fill = if clear && !t.outlined() { floating::hiding(solid, 0.8, &[t.text, t.muted]) } else { solid };
    let under = [0x000000ff, 0xffffffff].map(|page| over(fill, page));
    let reads = |ink: u32| under.iter().all(|on| [0, t.hover].iter().all(|tint| contrast(ink, over(*tint, *on)) >= READABLE));
    Bar {
        fill,
        edge: t.surface_edge,
        chosen,
        chosen_edge,
        ink: t.text,
        muted: floating::strengthened(t.muted, t.text, reads),
        accent: floating::strengthened(t.accent_text(), t.text, |ink| contrast(ink, chosen) >= READABLE),
    }
}

/// The paper a note is written on, its edge and the row of the open note: warm in Tarn's own themes,
/// else from the theme's colours. High Contrast has none and keeps the theme's plain surfaces.
pub fn notebook(t: &Tokens, light: bool, own: bool) -> Option<[u32; 3]> {
    if t.outlined() {
        return None;
    }
    if own {
        return Some(if light { [0xfffdf8ff, 0x5b43140f, 0xefdfb4ff] } else { [0x25211aff, 0xffffff14, 0x453a20ff] });
    }
    let page = t.page | 0xff;
    let [fill, edge] = surface(t, light);
    Some([over(fill, page), edge, tinted(t, page, 0.22)])
}

/// A key a snippet's name stands on: its face from the top to the bottom, its side and the name.
/// High Contrast has none and keeps the theme's plain surfaces.
pub fn key_cap(t: &Tokens, light: bool, own: bool) -> Option<[u32; 4]> {
    if t.outlined() {
        return None;
    }
    if own {
        return Some(if light { [0xffffffff, 0xeef1f5ff, 0xc5ced9ff, 0x1f3f82ff] } else { [0x374252ff, 0x2a3340ff, 0x161c24ff, 0xb7cdfaff] });
    }
    let page = t.page | 0xff;
    let ink = over(t.text, page);
    Some([tinted(t, page, 0.06), tinted(t, page, 0.14), mix(ink, page, 0.24), ink])
}

fn reads(t: &Tokens, page: u32, on: u32) -> bool {
    [t.text, t.muted].iter().all(|&ink| contrast(ink, on) >= contrast(ink, page).min(READABLE))
}

fn tinted(t: &Tokens, page: u32, mut share: f32) -> u32 {
    while share > 0. && !reads(t, page, mix(t.accent | 0xff, page, share)) {
        share -= 0.01;
    }
    mix(t.accent | 0xff, page, share.max(0.))
}

/// How much of a backdrop in `colours` shows behind the words of a page, at the page's top and at its
/// foot: nowhere so much that they could not be read, also on a pane. None in High Contrast.
pub fn behind_words(t: &Tokens, light: bool, colours: &[u32]) -> [f32; 2] {
    if t.outlined() {
        return [0.; 2];
    }
    let (page, [pane, _]) = (t.page | 0xff, surface(t, light));
    let clear = |shows: f32| colours.iter().map(|c| mix(c | 0xff, page, shows)).all(|on| reads(t, page, on) && reads(t, page, over(pane, on)));
    let top = (0..=BEHIND).rev().map(|n| n as f32 / 100.).find(|shows| clear(*shows)).unwrap_or(0.);
    [top, top * FOOT]
}

/// The ground as an SVG `width` by `height`, in the theme's colours; `None` where one colour, the
/// first of `Ground::stops`, is all there is to it.
pub fn ground(kind: Ground, t: &Tokens, light: bool, own: bool, width: f32, height: f32) -> Option<String> {
    if width <= 0. || height <= 0. || t.outlined() {
        return None;
    }
    let stops = kind.stops(t, light, own);
    let dotted = kind == Ground::Dots;
    if !dotted && stops.iter().all(|s| s.1 == stops[0].1) {
        return None;
    }
    let hex = |c: u32| format!("#{:06x}", c >> 8);
    let marks: String = stops.iter().map(|(at, c)| format!("<stop offset=\"{at}\" stop-color=\"{}\"/>", hex(*c))).collect();
    let mut defs = format!("<linearGradient id=\"g\" gradientUnits=\"userSpaceOnUse\" x1=\"0\" y1=\"0\" x2=\"0\" y2=\"{height}\">{marks}</linearGradient>");
    let mut upon = String::new();
    if dotted {
        let c = if light { (0x0a1930, 0.14) } else { (0xffffff, 0.12) };
        defs += &format!(
            "<pattern id=\"d\" width=\"{DOT}\" height=\"{DOT}\" patternUnits=\"userSpaceOnUse\"><circle cx=\"11\" cy=\"11\" r=\"1.2\" fill=\"#{:06x}\" fill-opacity=\"{}\"/></pattern>",
            c.0, c.1
        );
        upon = format!("<rect width=\"{width}\" height=\"{height}\" fill=\"url(#d)\"/>");
    }
    Some(format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\" viewBox=\"0 0 {width} {height}\"><defs>{defs}</defs>\
         <rect width=\"{width}\" height=\"{height}\" fill=\"url(#g)\"/>{upon}</svg>"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backdrop::Scene;
    use crate::theme::{BUILT_IN, Scheme, Source, parse};

    const ALL: [Ground; 6] = [Ground::Flat, Ground::Page, Ground::Paper, Ground::Slate, Ground::Dusk, Ground::Dots];

    #[test]
    fn a_site_without_an_icon_gets_a_letter_readable_on_its_colour() {
        assert!(TILES.iter().all(|c| contrast(0xffffffff, c << 8 | 0xff) >= READABLE));
        assert_eq!(letter_tile("www.tides.test"), letter_tile("tides.test"));
        assert_eq!(letter_tile("tides.test").map(|t| t.0), Some('T'));
        assert_eq!(letter_tile("[::1]").map(|t| t.0), Some('1'));
        assert_eq!(letter_tile(""), None);
    }

    #[test]
    fn text_reads_on_every_ground_in_every_theme() {
        for (id, css) in BUILT_IN {
            let theme = parse(css, Source::BuiltIn).unwrap();
            let (t, light) = (theme.tokens, theme.meta.scheme == Scheme::Light);
            for ground in ALL {
                let stops = ground.stops(&t, light, false);
                for (_, on) in stops {
                    assert!(reads(&t, t.page | 0xff, on), "{id} {ground:?}");
                    let pane = over(surface(&t, light)[0], on);
                    assert!(reads(&t, t.page | 0xff, pane), "{id} {ground:?} on a pane");
                }
            }
        }
        for (t, light) in [(Tokens::LIGHT, true), (Tokens::DARK, false)] {
            for ground in ALL {
                let stops = ground.stops(&t, light, true);
                for (_, on) in stops {
                    assert!([t.text, t.muted].iter().all(|&ink| contrast(ink, on) >= READABLE), "{ground:?} {on:08x}");
                }
            }
        }
    }

    #[test]
    fn the_bar_reads_over_anything_and_shows_the_chosen_page_in_every_theme() {
        let own = [("light", Tokens::LIGHT, true), ("dark", Tokens::DARK, false)];
        let built_in = BUILT_IN.iter().map(|(id, css)| {
            let theme = parse(css, Source::BuiltIn).unwrap();
            (*id, theme.tokens, theme.meta.scheme == Scheme::Light)
        });
        for (id, t, light) in own.into_iter().chain(built_in) {
            for clear in [true, false] {
                let b = bar(&t, light, clear);
                assert!(clear || b.fill & 0xff == 0xff, "{id} hides the page without glass");
                for page in [0x000000ff, 0xffffffff, t.page | 0xff] {
                    for tint in [0, t.hover] {
                        let on = over(tint, over(b.fill, page));
                        assert!(contrast(b.muted, on) >= READABLE, "{id}: {:08x} on {on:08x}", b.muted);
                    }
                }
                for ink in [b.ink, b.accent] {
                    assert!(contrast(ink, b.chosen) >= READABLE, "{id}: {ink:08x} on the pill {:08x}", b.chosen);
                }
                assert_eq!(b.chosen & 0xff, 0xff, "{id}");
                let edge = contrast(b.chosen_edge, b.chosen);
                assert!(!t.outlined() || edge >= 3., "{id}: the pill's outline has {edge}:1");
            }
        }
        assert_eq!(bar(&Tokens::LIGHT, true, true).chosen, 0xffffffff);
        assert!(contrast(bar(&Tokens::DARK, false, false).chosen, bar(&Tokens::DARK, false, false).fill) > 1.3);
    }

    #[test]
    fn high_contrast_and_plain_grounds_are_one_colour() {
        let (_, css) = BUILT_IN.iter().find(|(id, _)| *id == "high-contrast").unwrap();
        let t = parse(css, Source::BuiltIn).unwrap().tokens;
        for kind in ALL {
            assert_eq!(kind.stops(&t, false, false), [(0., t.page | 0xff); 3]);
            assert!(ground(kind, &t, false, false, 900., 600.).is_none());
        }
        assert!(ground(Ground::Flat, &Tokens::LIGHT, true, true, 900., 600.).is_none());
        assert!(ground(Ground::Dusk, &Tokens::LIGHT, true, true, 900., 600.).is_some());
        assert!(ground(Ground::Dusk, &Tokens::LIGHT, true, true, 0., 600.).is_none());
    }

    #[test]
    fn a_page_reads_on_every_backdrop_and_shows_it() {
        let built_in = BUILT_IN.iter().map(|(id, css)| {
            let theme = parse(css, Source::BuiltIn).unwrap();
            (*id, theme.tokens, theme.meta.scheme == Scheme::Light, theme.backdrop)
        });
        let own = [("light", Tokens::LIGHT, true, None), ("dark", Tokens::DARK, false, None)];
        for (id, t, light, scene) in own.into_iter().chain(built_in) {
            let scene = scene.map_or_else(|| Scene::fog(&t), |s| s.with_theme(&t));
            for colours in [scene.colours(&t), floating::lake_colours(&t, light), vec![0x000000ff, 0xffffffff]] {
                let [top, foot] = behind_words(&t, light, &colours);
                assert_eq!(t.outlined(), top == 0., "{id}");
                assert!(foot <= top);
                let page = t.page | 0xff;
                for on in colours.iter().map(|c| mix(c | 0xff, page, top)) {
                    let least = |ink: u32| contrast(ink, page).min(READABLE);
                    assert!([t.text, t.muted].iter().all(|&ink| contrast(ink, on) >= least(ink)), "{id} on {on:08x}");
                }
            }
        }
    }

    #[test]
    fn notes_are_warm_only_in_tarns_own_themes() {
        let warm = |c: u32| (c >> 24) > (c >> 8 & 0xff);
        assert!(warm(Ground::Paper.stops(&Tokens::LIGHT, true, true)[0].1) && warm(Ground::Paper.stops(&Tokens::DARK, false, true)[0].1));
        let t = Tokens::LIGHT;
        assert_eq!(Ground::Paper.stops(&t, true, false)[2].1, t.page | 0xff, "another theme keeps its own page");
    }

    #[test]
    fn a_name_reads_on_its_key_in_every_theme() {
        let reads = |[top, bottom, _, ink]: [u32; 4], least: f32| contrast(ink, top) >= least && contrast(ink, bottom) >= least;
        for (t, light) in [(Tokens::LIGHT, true), (Tokens::DARK, false)] {
            assert!(reads(key_cap(&t, light, true).unwrap(), READABLE));
        }
        for (id, css) in BUILT_IN {
            let t = parse(css, Source::BuiltIn).unwrap().tokens;
            match key_cap(&t, false, false) {
                Some(key) => assert!(reads(key, contrast(t.text, t.page | 0xff).min(READABLE)), "{id}"),
                None => assert!(t.outlined(), "{id}"),
            }
        }
    }

    #[test]
    fn a_note_reads_on_its_paper_in_every_theme() {
        for (t, light) in [(Tokens::LIGHT, true), (Tokens::DARK, false)] {
            let [paper, _, picked] = notebook(&t, light, true).unwrap();
            assert!([paper, picked].iter().all(|on| [t.text, t.muted].iter().all(|&ink| contrast(ink, *on) >= READABLE)));
        }
        for (id, css) in BUILT_IN {
            let theme = parse(css, Source::BuiltIn).unwrap();
            let (t, light) = (theme.tokens, theme.meta.scheme == Scheme::Light);
            match notebook(&t, light, false) {
                Some([paper, _, picked]) => assert!(reads(&t, t.page | 0xff, paper) && reads(&t, t.page | 0xff, picked), "{id}"),
                None => assert!(t.outlined(), "{id}"),
            }
        }
    }
}
