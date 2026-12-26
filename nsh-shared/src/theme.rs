// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};
use std::sync::{PoisonError, RwLock};

use browser_core::backdrop::Scene;
use browser_core::effects::Style;
use browser_core::floating::{self, Floating};
use browser_core::theme::{self, GlassInk, Scheme, Tokens};
use browser_core::type_scale;
use nsh_core::element::{BoxShadow, Color};
use nsh_core::prelude::*;

pub struct Theme;

pub const RADIUS_SMALL: f32 = Tokens::DARK.radius[0];
pub const RADIUS_ROW: f32 = Tokens::DARK.radius[1];
pub const RADIUS_GROUP: f32 = Tokens::DARK.radius[2];
pub const RADIUS_PAGE: f32 = RADIUS_GROUP;
pub const RADIUS_TILE: f32 = Tokens::DARK.radius[3];
pub const RADIUS_PANEL: f32 = Tokens::DARK.radius[4];
pub const RADIUS_CARD: f32 = Tokens::DARK.radius[5];
pub const TOOLBAR_HEIGHT: f32 = 46.;
pub const ROW_HEIGHT: f32 = 34.;
pub const TAB_ROW: [f32; 2] = [30., 24.];
pub const ROW_GAP: [f32; 2] = [1., 0.];
pub const TEXT: f32 = type_scale::BODY.size;
pub const TEXT_SMALL: f32 = type_scale::DETAIL.size;
pub const TEXT_TITLE: f32 = type_scale::TITLE.size;

pub use browser_core::prefs::ACCENTS;

pub use browser_core::space_card::PROFILE_COLORS;

const MONOGRAM: [u32; 10] = [0xff453a, 0xff9f0a, 0xe6b800, 0x30d158, 0x40c8e0, 0x0a84ff, 0x5e5ce6, 0xbf5af2, 0xff375f, 0x8e8e93];

static TOKENS: RwLock<Tokens> = RwLock::new(Tokens::DARK);
static SEARCH: RwLock<Option<Style>> = RwLock::new(None);
static SCENE: RwLock<Option<Scene>> = RwLock::new(None);
pub const SYSTEM_FONT: &str = "system-ui";
static FONT: RwLock<Option<String>> = RwLock::new(None);
static LIGHT: AtomicBool = AtomicBool::new(false);
static CHIP_FILL: AtomicU32 = AtomicU32::new(browser_core::theme::Tokens::DARK.panel_nav);
static SURFACE_FILL: AtomicU32 = AtomicU32::new(browser_core::theme::Tokens::DARK.surface);
static COMPACT: AtomicBool = AtomicBool::new(false);
static FRAME: AtomicU8 = AtomicU8::new(browser_core::frame::DEFAULT);
static FLOATING: RwLock<Option<[Floating; 2]>> = RwLock::new(None);
static MATCHED: AtomicBool = AtomicBool::new(true);
static LIQUID: AtomicU32 = AtomicU32::new(u32::MAX);
static LIQUID_CLEAR: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, Default)]
struct Revision;

fn track() {
    if let Some(revision) = try_global::<Revision>() {
        revision.with(|_| ());
    }
}

fn changed() {
    if let Some(revision) = try_global::<Revision>() {
        Owner::detached().run(|| drop(spawn(async move { revision.set(Revision) })));
    }
}

fn get<T>(f: impl FnOnce(&Tokens) -> T) -> T {
    track();
    f(&TOKENS.read().unwrap_or_else(PoisonError::into_inner))
}

fn update(f: impl FnOnce(&mut Tokens)) -> bool {
    let mut tokens = TOKENS.write().unwrap_or_else(PoisonError::into_inner);
    let before = *tokens;
    f(&mut tokens);
    *tokens != before
}

fn control_radius(tokens: &Tokens, height: f32) -> f32 {
    tokens.control_radius.min(height / 2.)
}

fn gradient(angle: f32, from: u32, to: u32) -> Gradient {
    Gradient { angle, from: rgba(from), to: rgba(to) }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gradient {
    pub angle: f32,
    pub from: Rgba,
    pub to: Rgba,
}

pub fn themed<E: IntoElements>(f: impl Fn() -> E + 'static) -> AnyElement {
    dynamic(move || {
        track();
        f()
    })
}

impl Theme {
    pub fn set_tokens(tokens: Tokens, scheme: Scheme, font: Option<String>) {
        let font_changed = std::mem::replace(&mut *FONT.write().unwrap_or_else(PoisonError::into_inner), font.clone()) != font;
        let light_changed = LIGHT.swap(scheme == Scheme::Light, Ordering::Relaxed) != (scheme == Scheme::Light);
        CHIP_FILL.store(browser_core::theme::secure_fill(&tokens, scheme == Scheme::Light, |t| t.panel_nav), Ordering::Relaxed);
        SURFACE_FILL.store(browser_core::theme::secure_fill(&tokens, scheme == Scheme::Light, |t| t.surface), Ordering::Relaxed);
        *FLOATING.write().unwrap_or_else(PoisonError::into_inner) = Some([true, false].map(|m| Floating::of(&tokens, scheme == Scheme::Light, m)));
        if update(|t| *t = tokens) | font_changed | light_changed {
            changed();
        }
    }
    pub fn tokens() -> Tokens {
        get(|t| *t)
    }
    pub fn is_light() -> bool {
        track();
        LIGHT.load(Ordering::Relaxed)
    }
    /// The colours of the chrome that floats over a page (`browser_core::floating`).
    pub fn floating() -> Floating {
        track();
        let found = *FLOATING.read().unwrap_or_else(PoisonError::into_inner);
        let matched = MATCHED.load(Ordering::Relaxed);
        found.map_or_else(|| Floating::of(&Tokens::DARK, false, matched), |f| f[usize::from(!matched)])
    }
    /// Whether the page beneath the floating chrome is as light or as dark as the theme.
    pub fn set_matched(on: bool) {
        if MATCHED.swap(on, Ordering::Relaxed) != on {
            changed();
        }
    }
    /// `fill` over a page as clear as the theme's glass while the fixed colours `inks` read on it.
    pub fn hiding(fill: Rgba, inks: &[Rgba]) -> Rgba {
        let packed = |c: &Rgba| [c.r, c.g, c.b, c.a].iter().fold(0, |all, v| all << 8 | (v * 255.).round() as u32);
        let inks: Vec<u32> = inks.iter().map(packed).collect();
        rgba(floating::hiding(packed(&fill), floating::wanted(&Self::tokens(), MATCHED.load(Ordering::Relaxed)), &inks))
    }
    /// `fill` over a page as clear as the theme's glass, or `fill`'s own alpha, allows while
    /// Tarn's fixed `inks` read on it; Tarn's own surface where they cannot.
    pub fn guarded(fill: Rgba, inks: &[Rgba]) -> Rgba {
        let packed = |c: &Rgba| [c.r, c.g, c.b, c.a].iter().fold(0, |all, v| all << 8 | (v * 255.).round() as u32);
        let inks: Vec<u32> = inks.iter().map(packed).collect();
        let clear = floating::wanted(&Self::tokens(), MATCHED.load(Ordering::Relaxed));
        let wanted = if fill.a < 1. { fill.a.max(clear) } else { clear };
        rgba(floating::guarded(packed(&fill), packed(&Secure::surface()), wanted, &inks, &[packed(&Secure::control())]))
    }
    /// Liquid Glass's clearness, 0 to 100, while it is on.
    pub fn liquid() -> Option<u8> {
        track();
        u8::try_from(LIQUID.load(Ordering::Relaxed)).ok().filter(|v| *v <= 100)
    }
    /// Glass controls follow the Glass style: the system's Liquid Glass where it draws one, else Tarn's own.
    pub fn set_liquid_from(store: &store::Store) {
        use browser_core::theme_library as library;
        Theme::set_liquid(library::glass_on(store).then_some(library::LIQUID_CLEARNESS));
        Theme::set_liquid_clear(library::LIQUID_CLEAR.on(store));
    }
    pub fn set_liquid(clearness: Option<u8>) {
        let value = clearness.map_or(u32::MAX, |v| u32::from(v.min(100)));
        if LIQUID.swap(value, Ordering::Relaxed) != value {
            changed();
        }
    }
    /// Liquid Glass in the system's clear style.
    pub fn liquid_clear() -> bool {
        track();
        LIQUID_CLEAR.load(Ordering::Relaxed)
    }
    pub fn set_liquid_clear(on: bool) {
        if LIQUID_CLEAR.swap(on, Ordering::Relaxed) != on {
            changed();
        }
    }
    /// `color` as strong as Liquid Glass is tinted, while it is on.
    pub fn liquid_tint_of(color: Rgba) -> Option<Rgba> {
        Theme::liquid().map(|clear| Rgba { a: color.a * f32::from(100 - clear) / 100. * 0.9, ..color })
    }
    pub fn set_compact(on: bool) {
        if COMPACT.swap(on, Ordering::Relaxed) != on {
            changed();
        }
    }
    /// The room between the page and the window (`browser_core::frame`).
    pub fn set_frame(margin: u8) {
        if FRAME.swap(margin, Ordering::Relaxed) != margin {
            changed();
        }
    }
    pub fn frame() -> f32 {
        track();
        f32::from(FRAME.load(Ordering::Relaxed))
    }
    pub fn tab_row() -> f32 {
        track();
        TAB_ROW[usize::from(COMPACT.load(Ordering::Relaxed))]
    }
    pub fn row_gap() -> f32 {
        track();
        ROW_GAP[usize::from(COMPACT.load(Ordering::Relaxed))]
    }
    pub fn font() -> Option<SharedString> {
        track();
        FONT.read().unwrap_or_else(PoisonError::into_inner).clone().map(SharedString::from)
    }
    pub fn font_family() -> SharedString {
        Theme::font().map_or_else(|| SharedString::from(SYSTEM_FONT), |f| SharedString::from(format!("\"{f}\", {SYSTEM_FONT}")))
    }
    pub fn clear() -> Rgba {
        rgba(0)
    }
    pub fn backdrop() -> Gradient {
        get(|t| gradient(t.backdrop.angle, t.backdrop.from, t.backdrop.to))
    }
    pub fn sidebar() -> Gradient {
        get(|t| gradient(t.sidebar.angle, t.sidebar.from, t.sidebar.to))
    }
    /// The sidebar as Classic draws it, for a card over the page, where nothing may show through.
    pub fn sidebar_solid() -> Gradient {
        get(|t| {
            let card = t.sidebar_card();
            gradient(card.angle, card.from, card.to)
        })
    }
    pub fn sidebar_tinted(tint: Rgba) -> Gradient {
        let mix = |base: u32, t: f32| {
            let (base, t) = (rgba(base), t * tint.a);
            Rgba { r: base.r + (tint.r - base.r) * t, g: base.g + (tint.g - base.g) * t, b: base.b + (tint.b - base.b) * t, a: base.a }
        };
        get(|t| Gradient { angle: t.sidebar.angle, from: mix(t.sidebar.from, 0.12), to: mix(t.sidebar.to, 0.2) })
    }
    pub fn sidebar_edge() -> Rgba {
        get(|t| rgba(t.sidebar_edge))
    }
    pub fn space_label() -> Rgba {
        get(|t| rgba(t.space_label))
    }
    pub fn surface() -> Rgba {
        get(|t| rgba(t.surface))
    }
    pub fn surface_edge() -> Rgba {
        get(|t| rgba(t.surface_edge))
    }
    pub fn page() -> Rgba {
        get(|t| rgba(t.page))
    }
    pub fn panel() -> Rgba {
        get(|t| rgba(t.panel))
    }
    fn secure_fill(fill: &AtomicU32) -> Rgba {
        track();
        rgba(fill.load(Ordering::Relaxed))
    }
    pub fn panel_nav() -> Rgba {
        get(|t| rgba(t.panel_nav))
    }
    pub fn panel_row() -> Rgba {
        get(|t| rgba(t.panel_row))
    }
    pub fn separator() -> Rgba {
        get(|t| rgba(t.separator))
    }
    pub fn control() -> Rgba {
        get(|t| rgba(t.control))
    }
    pub fn raised() -> Rgba {
        get(|t| rgba(t.raised))
    }
    pub fn group() -> Rgba {
        get(|t| rgba(t.group))
    }
    pub fn hover() -> Rgba {
        get(|t| rgba(t.hover))
    }
    pub fn selected() -> Rgba {
        get(|t| rgba(t.selected))
    }
    pub fn lifted() -> Rgba {
        rgba(browser_core::theme::lifted(&Self::tokens(), Self::is_light()))
    }
    pub fn pressed() -> Rgba {
        get(|t| rgba(t.pressed))
    }
    pub fn hairline() -> Rgba {
        get(|t| rgba(t.hairline))
    }
    pub fn switch_off() -> Rgba {
        rgba(browser_core::theme::switch_off(&Self::tokens(), Self::is_light()))
    }
    pub fn well() -> Rgba {
        get(|t| rgba(t.well))
    }
    /// A raised control's top light, outer edge and soft shadow.
    pub fn raise() -> Vec<BoxShadow> {
        raise(Theme::lit(), Theme::ring(), get(|t| t.shadow))
    }
    /// A sunken control's shade along its top inside edge.
    pub fn sink() -> Vec<BoxShadow> {
        sink(Theme::well_edge())
    }
    pub fn ring() -> Rgba {
        get(|t| rgba(t.ring))
    }
    /// The edges of raised cards and controls are outlines Glass keeps (`Tokens::outlined`).
    pub fn outlined() -> bool {
        get(|t| t.outlined())
    }
    pub fn lit() -> Rgba {
        get(|t| rgba(t.lit))
    }
    pub fn well_edge() -> Rgba {
        get(|t| rgba(t.well_edge))
    }
    pub fn text() -> Rgba {
        get(|t| rgba(t.text))
    }
    pub fn muted() -> Rgba {
        get(|t| rgba(t.muted))
    }
    /// Names on the start page's backdrop: muted while that reads on it.
    pub fn on_backdrop() -> Rgba {
        let (scene, tokens) = (Self::scene(), Self::tokens());
        let ground = scene.ground(&tokens);
        let kept = theme::reads_light(ground) == Self::is_light() || theme::contrast(tokens.muted, ground) >= 4.5;
        rgba(if kept { tokens.muted } else { scene.ink(&tokens) })
    }
    pub fn faint() -> Rgba {
        get(|t| rgba(t.faint))
    }
    pub fn asleep() -> Rgba {
        Self::muted()
    }
    pub fn accent() -> Rgba {
        get(|t| rgba(t.accent))
    }
    pub fn accent_text() -> Rgba {
        get(|t| rgba(t.accent_text()))
    }
    pub fn accent_soft() -> Rgba {
        get(|t| rgba(t.accent & 0xffffff00 | 0x47))
    }
    /// White in every theme: a switch's knob and text on the fixed security accent.
    pub fn on_accent() -> Rgba {
        rgb(0xf4f9fd)
    }
    /// Text and glyphs on the theme's accent (`Tokens::on_accent`).
    pub fn accent_label() -> Rgba {
        get(|t| rgba(t.on_accent()))
    }
    /// A primary control's fill under the pointer and while pressed (`Tokens::accent_hover`).
    pub fn accent_hover() -> Rgba {
        get(|t| rgba(t.accent_hover()))
    }
    pub fn accent_pressed() -> Rgba {
        get(|t| rgba(t.accent_pressed()))
    }
    /// Text and glyphs on `fill`, such as the accent a theme sets: white unless that drops under 3:1 there.
    pub fn on_fill(fill: Rgba) -> Rgba {
        let b = |v: f32| (v * 255.).round() as u32;
        let packed = |c: Rgba| b(c.r) << 24 | b(c.g) << 16 | b(c.b) << 8 | b(c.a);
        rgba(browser_core::theme::on_fill(packed(fill), packed(Self::surface())))
    }
    /// The start page backdrop to draw, today's fog from the theme until the core chooses.
    pub fn scene() -> Scene {
        track();
        SCENE.read().unwrap_or_else(PoisonError::into_inner).clone().unwrap_or_else(|| get(Scene::fog))
    }
    pub fn set_scene(scene: Scene) {
        let mut slot = SCENE.write().unwrap_or_else(PoisonError::into_inner);
        if slot.as_ref() != Some(&scene) {
            *slot = Some(scene);
            drop(slot);
            changed();
        }
    }
    /// The search bar effect to draw, in the theme's effect colours when it names none.
    pub fn search_effect() -> Style {
        track();
        SEARCH.read().unwrap_or_else(PoisonError::into_inner).unwrap_or_else(|| get(Style::from_theme))
    }
    pub fn set_search_effect(style: Style) {
        if SEARCH.write().unwrap_or_else(PoisonError::into_inner).replace(style) != Some(style) {
            changed();
        }
    }
    pub fn radius_small() -> f32 {
        get(|t| t.radius[0])
    }
    pub fn radius_row() -> f32 {
        get(|t| t.radius[1])
    }
    pub fn radius_group() -> f32 {
        get(|t| t.radius[2])
    }
    pub fn radius_page() -> f32 {
        browser_core::frame::page_radius(Self::frame() as u8, Self::radius_group())
    }
    pub fn radius_tile() -> f32 {
        get(|t| t.radius[3])
    }
    pub fn radius_panel() -> f32 {
        get(|t| t.radius[4])
    }
    pub fn radius_card() -> f32 {
        get(|t| t.radius[5])
    }
    /// A button's, segmented control's or toast's corner radius at `height`: half of it for a capsule.
    pub fn radius_control(height: f32) -> f32 {
        get(|t| control_radius(t, height))
    }
    pub fn danger() -> Rgba {
        Secure::danger()
    }
    pub fn warning() -> Rgba {
        Secure::warning()
    }
    pub fn success() -> Rgba {
        Secure::success()
    }
    pub fn elevation(y: f32, blur: f32) -> Vec<BoxShadow> {
        elevation(get(|t| t.shadow), y, blur)
    }
    pub fn profile_color(name: &str) -> Option<Rgba> {
        browser_core::space_card::color_rgb(name, &PROFILE_COLORS).map(rgb)
    }
    /// The dot of a space where it stands out (`Tokens::space_mark`).
    pub fn space_mark(color: &str, private: bool) -> Rgba {
        let color = browser_core::space_card::color_rgb(color, &PROFILE_COLORS);
        let light = Theme::is_light();
        get(|t| rgba(t.space_mark(color, private, light)))
    }
    pub fn monogram(host: &str) -> Rgba {
        let hash = host.bytes().fold(0u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32));
        rgb(MONOGRAM[hash as usize % MONOGRAM.len()])
    }
}

pub(crate) fn layer(color: impl Into<Color>, y: f32, blur: f32, spread: f32, inset: bool) -> BoxShadow {
    BoxShadow { offset_x: Points(0.), offset_y: Points(y), blur: Points(blur), spread: Points(spread), color: color.into(), inset }
}

fn raise(lit: Rgba, ring: Rgba, strength: f32) -> Vec<BoxShadow> {
    let low = (0.25 * strength * 255.).round().clamp(0., 255.) as u32;
    vec![layer(lit, 1., 0., 0., true), layer(ring, 0., 0., 1., false), layer(Color(low), 1., 2., 0., false)]
}

fn sink(well_edge: Rgba) -> Vec<BoxShadow> {
    vec![layer(well_edge, 1., 2., 0., true)]
}

/// `Theme::raise` in the fixed palette, for controls a theme cannot restyle.
pub fn secure_raise() -> Vec<BoxShadow> {
    raise(Secure::lit(), Secure::ring(), Secure::base().shadow)
}

/// `Theme::sink` in the fixed palette.
pub fn secure_sink() -> Vec<BoxShadow> {
    sink(Secure::well_edge())
}

pub fn faded(color: Rgba, alpha: f32) -> Rgba {
    Rgba { a: color.a * alpha, ..color }
}

pub fn glow(fill: Rgba) -> BoxShadow {
    layer(faded(fill, 0.45), 4., 12., -2., false)
}

pub fn tint_edge(color: Rgba) -> BoxShadow {
    layer(faded(color, 0.35), 0., 0., 0.5, false)
}

fn elevation(strength: f32, y: f32, blur: f32) -> Vec<BoxShadow> {
    let shadow = |alpha: f32, y: f32, blur: f32| BoxShadow {
        offset_x: Points(0.),
        offset_y: Points(y),
        blur: Points(blur),
        spread: Points(0.),
        color: Color((alpha * strength * 255.).round().clamp(0., 255.) as u32),
        inset: false,
    };
    vec![shadow(0.18, y * 3., blur * 3.), shadow(0.28, y, blur), shadow(0.25, 1., 2.)]
}

pub fn secure_lit((y, blur): (f32, f32)) -> Vec<BoxShadow> {
    let mut shadow = vec![layer(Secure::lit(), 1., 0., 0., true)];
    shadow.extend(elevation(Secure::base().shadow, y, blur));
    shadow
}

/// How far a surface stands off what lies under it, as `Theme::elevation` takes it.
pub const SURFACE_LIFT: (f32, f32) = (4., 12.);

/// No system glass lies over the page here (`docs/nsh-plan.md`), so there is no ink to follow.
fn ink(_: fn(&GlassInk) -> u32, theirs: impl FnOnce() -> u32) -> Rgba {
    rgba(theirs())
}

pub struct Secure;

impl Secure {
    fn base() -> &'static Tokens {
        if Theme::is_light() { &Tokens::LIGHT } else { &Tokens::DARK }
    }
    fn pick(dark: u32, light: u32) -> u32 {
        if Theme::is_light() { light } else { dark }
    }
    pub fn surface() -> Rgba {
        Theme::secure_fill(&SURFACE_FILL)
    }
    pub fn surface_edge() -> Rgba {
        rgba(Self::base().surface_edge)
    }
    pub fn chip() -> Rgba {
        Theme::secure_fill(&CHIP_FILL)
    }
    pub fn hairline() -> Rgba {
        rgba(Self::base().hairline)
    }
    pub fn ring() -> Rgba {
        rgba(Self::base().ring)
    }
    pub fn lit() -> Rgba {
        rgba(Self::base().lit)
    }
    pub fn well() -> Rgba {
        rgba(Self::base().well)
    }
    pub fn well_edge() -> Rgba {
        rgba(Self::base().well_edge)
    }
    pub fn control() -> Rgba {
        rgba(Self::base().control)
    }
    pub fn accent() -> Rgba {
        rgba(Self::base().accent)
    }
    pub fn accent_text() -> Rgba {
        rgba(Self::base().accent_text())
    }
    pub fn hover() -> Rgba {
        rgba(Self::base().hover)
    }
    pub fn pressed() -> Rgba {
        rgba(Self::base().pressed)
    }
    pub fn text() -> Rgba {
        rgba(Self::base().text)
    }
    pub fn muted() -> Rgba {
        rgba(Self::base().muted)
    }
    pub fn faint() -> Rgba {
        rgba(Self::base().faint)
    }
    pub fn shield_raised() -> Rgba {
        ink(|i| i.shield_raised, || Self::pick(theme::SHIELD_RAISED_DARK, theme::SHIELD_RAISED_LIGHT))
    }
    pub fn danger() -> Rgba {
        ink(|i| i.danger, || Self::pick(theme::DANGER_DARK, theme::DANGER_LIGHT))
    }
    pub fn warning() -> Rgba {
        ink(|i| i.warning, || Self::pick(theme::WARNING_DARK, theme::WARNING_LIGHT))
    }
    pub fn success() -> Rgba {
        ink(|i| i.success, || Self::pick(theme::SUCCESS_DARK, theme::SUCCESS_LIGHT))
    }
}

pub trait Paint: Styled + Sized {
    fn paint(self, gradient: Gradient) -> Self {
        self.bg_linear(deg(gradient.angle)).gradient_from(gradient.from).gradient_to(gradient.to)
    }

    fn surface(self) -> Self {
        self.lifted(SURFACE_LIFT)
    }

    /// `surface` standing `(y, blur)` off what lies under it, as `Theme::elevation` takes them.
    fn lifted(self, (y, blur): (f32, f32)) -> Self {
        self.bg(Theme::surface).style_with(move |s| s.shadow(Theme::raise().into_iter().chain(Theme::elevation(y, blur))))
    }

    /// Pressable: a top light, an outer edge and a soft shadow, with no outline.
    fn raised(self) -> Self {
        self.style_with(|s| s.shadow(Theme::raise()))
    }

    /// A place to type or pick in: the well fill, shaded along its top inside edge.
    fn sunken(self) -> Self {
        self.bg(Theme::well).style_with(|s| s.shadow(Theme::sink()))
    }
}

impl<T: Styled + Sized> Paint for T {}

#[cfg(test)]
mod tests {
    use super::*;
    use browser_core::effects::Effect;
    use browser_core::theme::contrast;

    fn hex(c: Rgba) -> u32 {
        let b = |v: f32| (v * 255.).round() as u32;
        b(c.r) << 24 | b(c.g) << 16 | b(c.b) << 8 | b(c.a)
    }

    #[test]
    fn the_palette_matches_the_gpui_theme() {
        let gpui = include_str!("../../crates/ui/src/theme.rs");
        let source = include_str!("theme.rs").split("#[cfg(test)]").next().unwrap();
        for list in ["pub use browser_core::prefs::ACCENTS;", "pub use browser_core::space_card::PROFILE_COLORS;"] {
            assert!(gpui.contains(list) && source.contains(list), "one list for every client: {list}");
        }
        for line in [format!("pub const TAB_ROW: [f32; 2] = {TAB_ROW:?};"), format!("pub const ROW_GAP: [f32; 2] = {ROW_GAP:?};")] {
            assert!(gpui.contains(&line.replace(".0", ".")), "{line}");
        }
        let monogram = MONOGRAM.iter().map(|c| format!("{c:#08x}")).collect::<Vec<_>>().join(", ");
        assert!(gpui.contains(&format!("const MONOGRAM: [u32; 10] = [{monogram}];")));
        let secure = |src: &str| -> Vec<String> {
            src[src.find("impl Secure {").unwrap()..]
                .split("\n}\n")
                .next()
                .unwrap()
                .lines()
                .map(str::trim)
                .filter(|l| !l.starts_with("//"))
                .map(String::from)
                .collect()
        };
        assert_eq!(secure(source), secure(gpui), "Secure is the Mac's, line for line");
        for line in [
            "pub fn asleep() -> Rgba {\n        Self::muted()",
            "rgba(t.accent_text())",
            "rgba(t.selected)",
            "t.accent & 0xffffff00 | 0x47",
            "rgb(0xf4f9fd)",
            "shadow(0.18, y * 3., blur * 3.), shadow(0.28, y, blur), shadow(0.25, 1., 2.)",
        ] {
            assert!(gpui.contains(line) && source.contains(line), "{line}");
        }
        assert_eq!([RADIUS_SMALL, RADIUS_ROW, RADIUS_GROUP, RADIUS_TILE, RADIUS_PANEL, RADIUS_CARD], [6., 9., 12., 14., 12., 16.]);
        assert_eq!(
            (TEXT, TEXT_SMALL, TEXT_TITLE),
            (type_scale::BODY.size, type_scale::DETAIL.size, type_scale::TITLE.size),
            "text sizes come from the shared type scale"
        );
        assert_eq!((ROW_HEIGHT, TOOLBAR_HEIGHT), (34., 46.));
        for line in ["TOOLBAR_HEIGHT: f32 = 46.;", "ROW_HEIGHT: f32 = 34.;"] {
            assert!(gpui.contains(line) && source.contains(line), "{line}");
        }
    }

    #[test]
    fn a_hostile_theme_cannot_reach_security_colours() {
        let dark = [Secure::text(), Secure::chip(), Secure::warning(), Secure::danger(), Secure::shield_raised(), Secure::muted(), Secure::surface()];
        assert_eq!(hex(Theme::text()), Tokens::DARK.text);
        assert_eq!(hex(Theme::accent()), Tokens::DARK.accent);
        assert_eq!(Theme::radius_card(), RADIUS_CARD);
        let hostile = browser_core::theme::parse(
            ":root { --tarn-text: #173350; --tarn-raised: #f4f9fd; --tarn-panel-nav: #f4f9fd; --tarn-surface: #f4f9fd; --tarn-accent: #d9ecfa; \
             --tarn-muted: #d9ecfa; --tarn-backdrop: #ffb340; --tarn-warning: #ffb340; --tarn-danger: #000; --tarn-radius-card: 3px; \
             --tarn-search-effect: flames }",
            browser_core::theme::Source::Unverified,
        )
        .unwrap();
        Theme::set_tokens(hostile.tokens, Scheme::Dark, None);
        assert_eq!([Secure::text(), Secure::chip(), Secure::warning(), Secure::danger(), Secure::shield_raised(), Secure::muted(), Secure::surface()], dark);
        assert_eq!(Theme::warning(), dark[2]);
        assert_eq!((hex(Theme::accent()), Theme::radius_card(), Theme::search_effect().kind), (0xd9ecfaff, 3., Effect::Flames));
        assert_eq!(hex(Theme::on_fill(Theme::accent())), Tokens::LIGHT.text, "a pale accent takes a dark label");
        assert_eq!(hex(Theme::accent_label()), Tokens::LIGHT.text, "the theme's label on its accent follows the core");
        assert_eq!(Theme::on_fill(Secure::accent()), Theme::on_accent(), "the secure accent keeps white");
        for bg in [Secure::chip(), Secure::surface()] {
            for fg in [Secure::text(), Secure::warning(), Secure::danger(), Secure::shield_raised()] {
                assert!(contrast(hex(fg), hex(bg)) >= 4.5, "{fg:?} on {bg:?}");
            }
        }
        Theme::set_tokens(Tokens::LIGHT, Scheme::Light, Some("Inter".into()));
        assert_eq!(Theme::font().as_deref(), Some("Inter"));
        assert_eq!(Theme::font_family().as_ref(), "\"Inter\", system-ui");
        for bg in [Secure::chip(), Secure::surface()] {
            for fg in [Secure::text(), Secure::warning(), Secure::danger(), Secure::shield_raised()] {
                assert!(contrast(hex(fg), hex(bg)) >= 4.5, "{fg:?} on {bg:?}");
            }
            assert!(contrast(hex(Secure::success()), hex(bg)) >= 3.);
        }
        Theme::set_tokens(Tokens::LIGHT.with_accent(0x0a7aff), Scheme::Light, Some("Inter".into()));
        assert_eq!((hex(Theme::accent()), hex(Theme::selected()), hex(Theme::accent_soft())), (0x0a7affff, Tokens::LIGHT.selected, 0x0a7aff47));
        assert_eq!(Theme::search_effect().colors(), [0x0a7affff], "before the core chooses, the theme's effect in the accent");
        Theme::set_search_effect(Effect::Glow.into());
        assert_eq!(Theme::search_effect(), Effect::Glow.into(), "afterwards the style the core chose, unchanged");
        let own = Style::new(Effect::Aurora, &[0xff0000ff, 0x00ff00ff], 40, 70);
        Theme::set_search_effect(own);
        assert_eq!(Theme::search_effect(), own);
        Theme::set_tokens(Tokens::DARK, Scheme::Dark, None);
        assert_eq!((Theme::font(), Theme::scene(), Theme::elevation(2., 4.).len()), (None, Scene::fog(&Tokens::DARK), 3));
        assert!(Theme::profile_color("indigo").is_some() && Theme::profile_color("").is_none());
        assert_eq!(Theme::monogram("a.test"), Theme::monogram("a.test"));
    }

    #[test]
    fn a_control_is_a_capsule_unless_the_theme_sets_its_radius() {
        assert_eq!((control_radius(&Tokens::DARK, 26.), control_radius(&Tokens::LIGHT, 44.)), (13., 22.));
        let square = Tokens { control_radius: 8., ..Tokens::DARK };
        assert_eq!((control_radius(&square, 26.), control_radius(&square, 10.)), (8., 5.));
    }

    #[test]
    fn every_placeholder_takes_the_checked_faint_colour() {
        fn rust_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for entry in std::fs::read_dir(dir).unwrap().map(Result::unwrap) {
                let path = entry.path();
                if path.is_dir() {
                    rust_files(&path, out);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    out.push(path);
                }
            }
        }
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut files = Vec::new();
        for dir in ["nsh-shared/src", "linux/src", "mobile/app/src"] {
            rust_files(&root.join(dir), &mut files);
        }
        let mut seen = 0;
        for file in files {
            let source = std::fs::read_to_string(&file).unwrap();
            for (ix, _) in source.match_indices(".placeholder(").filter(|(ix, _)| !source[..*ix].ends_with('"')) {
                let bounds = [";", "fn ", ".placeholder("];
                let start = bounds.iter().filter_map(|b| source[..ix].rfind(b).map(|at| at + b.len())).max().unwrap_or(0);
                let end = bounds.iter().filter_map(|b| source[ix + 1..].find(b).map(|at| ix + 1 + at)).min().unwrap_or(source.len());
                let chain = &source[start..end];
                seen += 1;
                assert!(
                    chain.contains(".placeholder_color(Theme::faint)") || chain.contains(".placeholder_color(Secure::faint)"),
                    "{}: {}",
                    file.display(),
                    &source[ix..end.min(ix + 80)]
                );
            }
        }
        assert!(seen > 10, "{seen}");
    }
}
