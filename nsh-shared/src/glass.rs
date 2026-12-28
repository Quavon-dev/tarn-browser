// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{PoisonError, RwLock};

use browser_core::theme::{Behind, DrawnGlass, Tokens, drawn_glass, over};
use nsh_core::GlassEffect;
use nsh_core::element::{BoxShadow, Color, StyleRefinement};
use nsh_core::prelude::*;

use crate::theme::{Paint, SURFACE_LIFT, Theme};

static AVAILABLE: AtomicBool = AtomicBool::new(false);

type Cache = RwLock<Option<(Tokens, u8, [DrawnGlass; 2])>>;
static DRAWN: Cache = RwLock::new(None);

/// Whether the system draws Liquid Glass (iOS 26 and later); the shell says so once it starts.
/// Elsewhere Tarn draws it: a tinted fill with a sheen, a light rim and a low rim.
pub fn available() -> bool {
    AVAILABLE.load(Ordering::Relaxed)
}

pub fn set_available(on: bool) {
    AVAILABLE.store(on, Ordering::Relaxed);
    browser_core::theme_library::set_system_glass(on);
}

/// Glass behind a control's content, given as its first child. Glass set on a view that holds
/// buttons shows on every button, so only this empty view carries it.
pub fn backdrop(radius: f32, color: impl Fn() -> Rgba + 'static) -> View {
    view().absolute().inset_0().rounded(px(radius)).glass(move || Some(color()), || false)
}

/// The label colour on `filled_backdrop(Theme::accent)`: the system's glass shows only Liquid
/// Glass's tint of the accent, drawn glass the opaque accent.
pub fn on_accent() -> Rgba {
    Theme::liquid_tint_of(Theme::accent()).filter(|_| available()).map_or_else(Theme::accent_label, Theme::on_fill)
}

/// `backdrop` for a filled control, such as a primary button, which drawn glass keeps opaque.
pub fn filled_backdrop(radius: f32, color: impl Fn() -> Rgba + 'static) -> View {
    view().absolute().inset_0().rounded(px(radius)).liquid_tinted(color)
}

/// `shown` with its fill and edge cleared while Liquid Glass is on, and its backdrop behind it,
/// filled while `filled` holds. Call it before adding the view's children, so the glass comes
/// first and lies under them.
pub fn behind(shown: View, radius: f32, color: impl Fn() -> Rgba + Clone + 'static, filled: impl Fn() -> bool + 'static) -> View {
    let clear = color.clone();
    shown
        .style_with(move |s| match Theme::liquid_tint_of(clear()) {
            Some(tint) => s.bg(Rgba { a: 0., ..tint }).border_color(Rgba { a: 0., ..tint }),
            None => s,
        })
        .child(view().absolute().inset_0().rounded(px(radius)).glass(move || Some(color()), filled))
}

/// `behind` for the address field: the glass tinted with a fixed `Secure` fill, opaque where Tarn
/// draws it, and without the theme's outline, so the field keeps its own edge (threat model S29).
pub fn secure<E: ParentElement>(shown: E, radius: impl Fn() -> f32 + 'static, color: impl Fn() -> Rgba + Clone + 'static) -> E {
    let clear = color.clone();
    shown
        .style_with(move |s| match Theme::liquid_tint_of(clear()) {
            Some(tint) if available() => s.bg(Rgba { a: 0., ..tint }).shadow(Vec::new()),
            Some(tint) => s.bg(Rgba { a: 0., ..tint }),
            None => s,
        })
        .child(view().absolute().inset_0().rounded(move || px(radius())).style_with(move |s| glassy(s, Some(color()), true, false)))
}

/// How much of the page a control's glass hides under its colour.
const VEIL: f32 = 0.78;

/// Lies over a control's glass while `over_page` holds: the system's glass takes on the page's
/// brightness, so the control's own colour keeps its label readable over any page.
pub fn veil(radius: f32, color: impl Fn() -> Rgba + 'static, over_page: impl Fn() -> bool + 'static) -> View {
    let shown = move || Rgba { a: if over_page() { VEIL } else { 0. }, ..color() };
    view().absolute().inset_0().rounded(px(radius)).pointer_events(PointerEvents::None).bg(shown)
}

/// The system's Liquid Glass under a view while it is on (iOS 26 and later), in place of its
/// fill and edge; nothing changes while it is off. For a button, use `backdrop`.
pub trait Liquid: Styled + Sized {
    /// Glass only while `when` holds, such as on the selected tab.
    fn liquid_when(self, when: impl Fn() -> bool + 'static) -> Self {
        self.glass(move || when().then(Theme::surface), || false)
    }

    /// Glass tinted with `color`, such as a filled button's.
    fn liquid_tinted(self, color: impl Fn() -> Rgba + 'static) -> Self {
        self.glass(move || Some(color()), || true)
    }

    /// Glass tinted with `color` while it is `Some`; drawn glass keeps a control see-through and
    /// paints it opaque while `filled` holds, as GPUI's `glass::control` and `glass::tinted` do.
    fn glass(self, color: impl Fn() -> Option<Rgba> + 'static, filled: impl Fn() -> bool + 'static) -> Self {
        self.style_with(move |s| glassy(s, color(), filled(), true))
    }

    /// Drawn Liquid Glass over the web page while it is on and the system draws none, such as a
    /// pop-up's card; nothing changes otherwise.
    fn glass_over_page(self) -> Self {
        self.style_with(|s| if Theme::liquid().is_some() && !available() { drawn(s, Theme::surface(), false, Behind::Page, SURFACE_LIFT, true) } else { s })
    }
}

fn glassy(s: StyleRefinement, color: Option<Rgba>, filled: bool, outlined: bool) -> StyleRefinement {
    match color.and_then(Theme::liquid_tint_of) {
        Some(tint) if available() => s
            .glass_effect(if Theme::liquid_clear() { GlassEffect::Clear } else { GlassEffect::Regular })
            .glass_tint_color(Some(AdaptiveColor::from(tint)))
            .bg(Rgba { a: 0., ..tint })
            .border_color(Rgba { a: 0., ..tint }),
        Some(_) => drawn(s, color.unwrap_or_else(Theme::surface), filled, Behind::Window, (2., 6.), outlined),
        None => s,
    }
}

fn packed(c: Rgba) -> u32 {
    let b = |v: f32| (v.clamp(0., 1.) * 255.).round() as u32;
    b(c.r) << 24 | b(c.g) << 16 | b(c.b) << 8 | b(c.a)
}

/// The drawn glass over `behind` for the theme and clearness in `cache`, worked out again only
/// when either changes.
fn cached(cache: &Cache, tokens: Tokens, clearness: u8, behind: Behind) -> DrawnGlass {
    let ix = usize::from(behind == Behind::Page);
    if let Some((t, c, g)) = *cache.read().unwrap_or_else(PoisonError::into_inner)
        && t == tokens
        && c == clearness
    {
        return g[ix];
    }
    let g = [Behind::Window, Behind::Page].map(|b| drawn_glass(&tokens, clearness, b));
    *cache.write().unwrap_or_else(PoisonError::into_inner) = Some((tokens, clearness, g));
    g[ix]
}

/// The fill under drawn glass: a control's colour as clear as the glass lets it be, and a filled
/// control's, such as a primary button's, opaque as GPUI draws it.
fn fill(color: Rgba, filled: bool, g: DrawnGlass) -> u32 {
    if filled { packed(color) } else { packed(Rgba { a: color.a * (g.tint & 0xff) as f32 / 255., ..color }) }
}

fn drawn(s: StyleRefinement, color: Rgba, filled: bool, behind: Behind, (y, blur): (f32, f32), outlined: bool) -> StyleRefinement {
    let g = cached(&DRAWN, Theme::tokens(), Theme::liquid().unwrap_or(0), behind);
    let tint = fill(color, filled, g);
    let rim =
        |color: u32, y: f32| BoxShadow { offset_x: Points(0.), offset_y: Points(y), blur: Points(0.), spread: Points(0.), color: Color(color), inset: true };
    let sheen = g.sheen & 0xffffff00 | ((g.sheen & 0xff) / 3);
    let top = over(sheen, tint) & 0xffffff00 | (tint & 0xff);
    s.paint(crate::theme::Gradient { angle: 180., from: rgba(top), to: rgba(tint) })
        .border_color(Theme::clear())
        .shadow([rim(g.rim, 1.), rim(g.rim_low, -1.)].into_iter().chain(outline().filter(|_| outlined)).chain(Theme::elevation(y, blur)))
}

/// The theme's outline around a glass control, where it keeps one (`Theme::outlined`).
fn outline() -> Option<BoxShadow> {
    Theme::outlined().then(|| crate::theme::layer(Theme::ring(), 0., 0., 1., false))
}

impl<S: Styled> Liquid for S {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drawn_glass_is_worked_out_again_when_the_theme_or_clearness_changes() {
        let cache = Cache::new(None);
        for (tokens, clearness) in [(Tokens::DARK, 40), (Tokens::DARK, 40), (Tokens::LIGHT, 40), (Tokens::LIGHT, 100)] {
            for behind in [Behind::Window, Behind::Page] {
                assert_eq!(cached(&cache, tokens, clearness, behind), drawn_glass(&tokens, clearness, behind));
            }
        }
    }

    #[test]
    fn a_tinted_control_stays_opaque_on_drawn_glass_as_on_the_mac() {
        let g = drawn_glass(&Tokens::DARK, 100, Behind::Window);
        let (surface, accent, raised) = (rgba(Tokens::DARK.surface), rgba(Tokens::DARK.accent), rgba(Tokens::DARK.raised | 0xff));
        assert_eq!(fill(accent, true, g), Tokens::DARK.accent);
        assert!(fill(surface, false, g) & 0xff < 0xff, "the window's own glass lets the backdrop through");
        assert!(fill(raised, false, g) & 0xff < 0xff, "a control in another colour, such as the active tab, stays see-through");
    }
}
