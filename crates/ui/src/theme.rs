// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, PoisonError, RwLock};

use browser_core::backdrop::Scene;
use browser_core::effects::Style;
use browser_core::floating::{self, Floating};
use browser_core::theme::{self, Behind, DrawnGlass, GlassInk, GlassPopup, Scheme, SystemGlass, Tokens};
pub use browser_core::type_scale;
use gpui::{Background, BoxShadow, FontWeight, Rgba, SharedString, linear_color_stop, linear_gradient, point, px, rgb, rgba};

pub struct Theme;

pub const TOOLBAR_HEIGHT: f32 = 46.;
pub const ROW_HEIGHT: f32 = 34.;
/// Sidebar and tab strip rows and the gap between them, regular then compact (`prefs::COMPACT`).
pub const TAB_ROW: [f32; 2] = [30., 24.];
pub const ROW_GAP: [f32; 2] = [1., 0.];
pub const TEXT: f32 = type_scale::BODY.size;
pub const TEXT_SMALL: f32 = type_scale::DETAIL.size;
pub const TEXT_LABEL: f32 = type_scale::LABEL.size;
pub const TEXT_TITLE: f32 = type_scale::TITLE.size;
/// What the user types into the start card and the command bar.
pub const TEXT_QUERY: f32 = 15.;
/// The system's monospaced font, for code.
#[cfg(not(windows))]
pub const MONO_FONT: &str = "Menlo";
#[cfg(windows)]
pub const MONO_FONT: &str = "Consolas";
/// A modal card's heading.
pub const TEXT_HEADING: f32 = type_scale::TITLE.size;
/// A letter in a small badge.
pub const TEXT_TINY: f32 = 10.;
/// Clearance for the window's traffic lights, matching `traffic_light_position` in the app.
/// Windows draws its window controls at the toolbar's right instead.
pub const TRAFFIC_LIGHT_INSET: f32 = if cfg!(target_os = "macos") { 84. } else { 10. };
/// GPUI's name for the platform's interface font.
pub const SYSTEM_FONT: &str = ".SystemUIFont";

pub use browser_core::prefs::ACCENTS;

pub use browser_core::space_card::PROFILE_COLORS;

/// The active theme's tokens, shared by every window on the main thread.
static TOKENS: RwLock<Tokens> = RwLock::new(Tokens::DARK);
static SEARCH_EFFECT: RwLock<Option<Style>> = RwLock::new(None);
static SCENE: RwLock<Option<Arc<Scene>>> = RwLock::new(None);
static FONT: RwLock<Option<SharedString>> = RwLock::new(None);
static LIGHT: AtomicBool = AtomicBool::new(false);
static COMPACT: AtomicBool = AtomicBool::new(false);
static FRAME: AtomicU32 = AtomicU32::new(browser_core::frame::DEFAULT as u32);
static GENERATION: AtomicU32 = AtomicU32::new(0);
static ACCENT_TEXT: AtomicU32 = AtomicU32::new(0);
static CHIP_FILL: AtomicU32 = AtomicU32::new(Tokens::DARK.panel_nav);
static SURFACE_FILL: AtomicU32 = AtomicU32::new(Tokens::DARK.surface);

const MONOGRAM: [u32; 10] = [0xff453a, 0xff9f0a, 0xe6b800, 0x30d158, 0x40c8e0, 0x0a84ff, 0x5e5ce6, 0xbf5af2, 0xff375f, 0x8e8e93];

static LIQUID: AtomicU32 = AtomicU32::new(u32::MAX);
static LIQUID_CLEAR: AtomicBool = AtomicBool::new(false);
static FLOATING: RwLock<Option<[Floating; 2]>> = RwLock::new(None);
static MATCHED: AtomicBool = AtomicBool::new(true);
static DRAWN: RwLock<Option<(u8, [DrawnGlass; 2])>> = RwLock::new(None);

thread_local! {
    static INK: std::cell::Cell<Option<GlassInk>> = const { std::cell::Cell::new(None) };
}

pub(crate) fn glass_ink() -> Option<GlassInk> {
    INK.get().filter(|ink| !ink.opaque)
}

fn ink(pick: fn(&GlassInk) -> u32, theirs: impl FnOnce() -> u32) -> Rgba {
    rgba(glass_ink().as_ref().map_or_else(theirs, pick))
}

/// `style`'s weight as GPUI takes it.
pub fn weight(style: type_scale::Style) -> FontWeight {
    FontWeight(f32::from(style.weight))
}

fn get<T>(f: impl FnOnce(&Tokens) -> T) -> T {
    f(&TOKENS.read().unwrap_or_else(PoisonError::into_inner))
}

/// `c` as `0xRRGGBBAA`.
pub fn pack(c: Rgba) -> u32 {
    let byte = |v: f32| (v.clamp(0., 1.) * 255.).round() as u32;
    byte(c.r) << 24 | byte(c.g) << 16 | byte(c.b) << 8 | byte(c.a)
}

fn gradient(g: browser_core::theme::Gradient) -> Background {
    linear_gradient(g.angle, linear_color_stop(rgba(g.from), 0.), linear_color_stop(rgba(g.to), 1.))
}

impl Theme {
    /// Makes `tokens` the look of every window; the caller refreshes the windows.
    pub fn set_tokens(tokens: Tokens, scheme: Scheme, font: Option<String>) {
        *TOKENS.write().unwrap_or_else(PoisonError::into_inner) = tokens;
        ACCENT_TEXT.store(tokens.accent_text(), Ordering::Relaxed);
        CHIP_FILL.store(browser_core::theme::secure_fill(&tokens, scheme == Scheme::Light, |t| t.panel_nav), Ordering::Relaxed);
        SURFACE_FILL.store(browser_core::theme::secure_fill(&tokens, scheme == Scheme::Light, |t| t.surface), Ordering::Relaxed);
        *FLOATING.write().unwrap_or_else(PoisonError::into_inner) = Some([true, false].map(|m| Floating::of(&tokens, scheme == Scheme::Light, m)));
        *FONT.write().unwrap_or_else(PoisonError::into_inner) = font.map(SharedString::from);
        LIGHT.store(scheme == Scheme::Light, Ordering::Relaxed);
        Theme::set_drawn_glass(Theme::drawn_clearness());
        GENERATION.fetch_add(1, Ordering::Relaxed);
    }
    /// Changes whenever the tokens change, for caches of drawn colours.
    pub fn generation() -> u32 {
        GENERATION.load(Ordering::Relaxed)
    }
    pub fn tokens() -> Tokens {
        get(|t| *t)
    }
    pub fn is_light() -> bool {
        LIGHT.load(Ordering::Relaxed)
    }
    /// The room between the page and the window (`browser_core::frame`).
    pub fn set_frame(margin: u8) {
        FRAME.store(u32::from(margin), Ordering::Relaxed);
    }
    pub fn frame() -> f32 {
        FRAME.load(Ordering::Relaxed) as f32
    }
    pub fn set_compact(on: bool) {
        COMPACT.store(on, Ordering::Relaxed);
    }
    pub fn tab_row() -> f32 {
        let row = TAB_ROW[usize::from(COMPACT.load(Ordering::Relaxed))];
        if Theme::floats() { row + 6. } else { row }
    }
    pub fn row_gap() -> f32 {
        ROW_GAP[usize::from(COMPACT.load(Ordering::Relaxed))]
    }
    /// The theme's interface font, else the system font.
    pub fn font() -> SharedString {
        FONT.read().unwrap_or_else(PoisonError::into_inner).clone().unwrap_or(SharedString::new_static(SYSTEM_FONT))
    }
    pub fn backdrop() -> Background {
        get(|t| gradient(t.backdrop))
    }
    /// Liquid Glass's clearness, 0 to 100, while it is on.
    pub fn liquid() -> Option<u8> {
        u8::try_from(LIQUID.load(Ordering::Relaxed)).ok().filter(|v| *v <= 100)
    }
    /// Whether the chrome floats as rounded cards: on the system's glass, and on Windows on Tarn's own.
    pub fn floats() -> bool {
        Self::liquid().is_some() || cfg!(windows) && Self::drawn_clearness().is_some()
    }
    /// `floats` on glass Tarn draws itself.
    pub fn floats_drawn() -> bool {
        Self::floats() && Self::liquid().is_none()
    }
    /// The colours of the chrome that floats over a page (`browser_core::floating`).
    pub fn floating() -> Floating {
        let matched = MATCHED.load(Ordering::Relaxed);
        FLOATING.read().unwrap_or_else(PoisonError::into_inner).map_or_else(|| Floating::of(&Tokens::DARK, false, matched), |f| f[usize::from(!matched)])
    }
    /// `fill` of the floating chrome as thin as the system's glass beneath it allows.
    pub fn over_system_glass(fill: Rgba) -> Rgba {
        match Theme::liquid_clear() {
            true => fill,
            false => {
                #[cfg(target_os = "macos")]
                let macos = Some(engine::macos_version());
                #[cfg(not(target_os = "macos"))]
                let macos = None;
                let light = Self::is_light();
                rgba(Self::floating().over_system_glass(pack(fill), &Self::tokens(), floating::system_glass_over(light, macos), light))
            }
        }
    }
    /// Whether the page beneath the floating chrome is as light or as dark as the theme.
    pub fn set_matched(on: bool) {
        MATCHED.store(on, Ordering::Relaxed);
    }
    /// `fill` over a page as clear as the theme's glass while the fixed colours `inks` read on it.
    pub fn hiding(fill: Rgba, inks: &[Rgba]) -> Rgba {
        let inks: Vec<u32> = inks.iter().map(|c| pack(*c)).collect();
        rgba(floating::hiding(pack(fill), floating::wanted(&Self::tokens(), MATCHED.load(Ordering::Relaxed)), &inks))
    }
    /// `hiding` that keeps `inks` readable under each of `tints` too, and takes Tarn's `own`
    /// where they cannot read on `fill`.
    pub fn guarded(fill: Rgba, own: fn(&Tokens) -> u32, inks: &[Rgba], tints: &[Rgba]) -> Rgba {
        let [inks, tints] = [inks, tints].map(|all| all.iter().map(|c| pack(*c)).collect::<Vec<u32>>());
        rgba(floating::guarded(pack(fill), own(Secure::base()), floating::wanted(&Self::tokens(), MATCHED.load(Ordering::Relaxed)), &inks, &tints))
    }
    /// The text colours on `floating`'s glass, or Tarn's own for `secure` UI. Security colours stay
    /// the scheme's own.
    pub fn floating_ink(secure: bool) -> GlassInk {
        let f = Self::floating();
        let (text, muted) = if secure { (pack(Secure::text()), pack(Secure::muted())) } else { (f.text, f.muted) };
        GlassInk {
            text,
            muted,
            faint: muted,
            accent_text: pack(Self::accent_text()),
            hairline: pack(if secure { Secure::hairline() } else { Self::hairline() }),
            ring: pack(if secure { Secure::ring() } else { Self::ring() }),
            warning: pack(Secure::warning()),
            danger: pack(Secure::danger()),
            success: pack(Secure::success()),
            shield_raised: pack(Secure::shield_raised()),
            opaque: false,
        }
    }
    /// A flat fill on glass, as strong as `share` of the text over it.
    pub fn flat(share: f32) -> Rgba {
        Rgba { a: share, ..Theme::text() }
    }
    /// Liquid Glass in the system's clear style.
    pub fn liquid_clear() -> bool {
        LIQUID_CLEAR.load(Ordering::Relaxed)
    }
    pub fn set_liquid_clear(on: bool) {
        LIQUID_CLEAR.store(on, Ordering::Relaxed);
    }
    pub fn set_liquid(clearness: Option<u8>) {
        LIQUID.store(clearness.map_or(u32::MAX, |v| u32::from(v.min(100))), Ordering::Relaxed);
    }
    /// Builds `f` without Liquid Glass, for an in-window modal: the platform draws its glass below
    /// all of GPUI's drawing, so glass and its fills under a modal card would show through it.
    pub fn without_liquid<R>(f: impl FnOnce() -> R) -> R {
        let kept = LIQUID.swap(u32::MAX, Ordering::Relaxed);
        let built = f();
        LIQUID.store(kept, Ordering::Relaxed);
        built
    }
    /// Liquid Glass drawn by Tarn where the system has none, at `clearness` (0 to 100), or off.
    pub fn set_drawn_glass(clearness: Option<u8>) {
        *DRAWN.write().unwrap_or_else(PoisonError::into_inner) = drawn_for(&Self::tokens(), clearness);
    }
    fn drawn_clearness() -> Option<u8> {
        DRAWN.read().unwrap_or_else(PoisonError::into_inner).map(|(c, _)| c)
    }
    /// The drawn Liquid Glass of a control over `behind`, while it is on.
    pub fn drawn_glass(behind: Behind) -> Option<DrawnGlass> {
        DRAWN.read().unwrap_or_else(PoisonError::into_inner).map(|(_, g)| g[usize::from(behind == Behind::Page)])
    }
    /// Liquid Glass is on, the system's or the drawn one.
    pub fn glass_on() -> bool {
        Self::liquid().is_some() || Self::drawn_clearness().is_some()
    }
    /// The edges of raised cards and controls are outlines Glass keeps (`Tokens::outlined`).
    pub fn outlined() -> bool {
        get(|t| t.outlined())
    }
    /// The text colours on the system's Liquid Glass over a page in `under`, while it is on.
    pub fn glass_ink(popup: GlassPopup, under: Option<u32>) -> Option<GlassInk> {
        let glass = SystemGlass { popup, light: Theme::is_light(), clear: Theme::liquid_clear(), clearness: Theme::liquid()? };
        theme::glass_ink(&Theme::tokens(), glass, under?)
    }
    pub fn with_ink<R>(ink: Option<GlassInk>, f: impl FnOnce() -> R) -> R {
        let before = INK.replace(ink);
        let out = f();
        INK.set(before);
        out
    }
    /// A card over the page is drawn on its opaque fill instead of the glass (`GlassInk::opaque`).
    pub fn opaque_over_page() -> bool {
        INK.get().is_some_and(|ink| ink.opaque)
    }
    /// The theme's surface, as strong as Liquid Glass is tinted.
    pub fn liquid_tint() -> Option<Rgba> {
        Theme::liquid_tint_of(Theme::surface())
    }
    /// `color` as strong as Liquid Glass is tinted.
    pub fn liquid_tint_of(color: Rgba) -> Option<Rgba> {
        Theme::liquid().map(|clear| Rgba { a: color.a * (100 - clear) as f32 / 100. * 0.9, ..color })
    }
    pub fn surface_gradient() -> browser_core::theme::Gradient {
        get(|t| browser_core::theme::Gradient { angle: 180., from: t.surface, to: t.surface })
    }
    pub fn backdrop_gradient() -> browser_core::theme::Gradient {
        get(|t| t.backdrop)
    }
    pub fn sidebar_gradient(card: bool) -> browser_core::theme::Gradient {
        get(|t| if card { t.sidebar_card() } else { t.sidebar })
    }
    pub fn sidebar() -> Background {
        get(|t| gradient(t.sidebar))
    }
    /// The sidebar as Classic draws it, for a card over the page, where nothing may show through.
    pub fn sidebar_solid() -> Background {
        get(|t| gradient(t.sidebar_card()))
    }
    /// The sidebar gradient washed with a space's colour, kept close to the theme so text keeps
    /// its contrast; the tint's alpha scales the wash.
    pub fn sidebar_tinted(tint: Rgba, solid_card: bool) -> Background {
        let mix = |base: u32, t: f32| {
            let (base, t) = (rgba(base), t * tint.a);
            Rgba { r: base.r + (tint.r - base.r) * t, g: base.g + (tint.g - base.g) * t, b: base.b + (tint.b - base.b) * t, a: base.a }
        };
        let g = Theme::sidebar_gradient(solid_card);
        linear_gradient(g.angle, linear_color_stop(mix(g.from, 0.12), 0.), linear_color_stop(mix(g.to, 0.2), 1.))
    }
    /// The sidebar's gradient, washed with `tint` as `sidebar_tinted` draws it.
    pub fn sidebar_tinted_gradient(tint: Option<Rgba>, solid_card: bool) -> browser_core::theme::Gradient {
        let g = Theme::sidebar_gradient(solid_card);
        let Some(tint) = tint else { return g };
        let mix = |base: u32, t: f32| {
            let (base, t) = (rgba(base), t * tint.a);
            pack(Rgba { r: base.r + (tint.r - base.r) * t, g: base.g + (tint.g - base.g) * t, b: base.b + (tint.b - base.b) * t, a: base.a })
        };
        browser_core::theme::Gradient { from: mix(g.from, 0.12), to: mix(g.to, 0.2), ..g }
    }
    pub fn sidebar_edge() -> Rgba {
        get(|t| rgba(t.sidebar_edge))
    }
    pub fn space_label() -> Rgba {
        if glass_ink().is_some() { Self::muted() } else { get(|t| rgba(t.space_label)) }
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
        if glass_ink().is_some() { rgba(Self::floating().selected) } else { get(|t| rgba(t.selected)) }
    }
    pub fn lifted() -> Rgba {
        rgba(browser_core::theme::lifted(&Self::tokens(), Self::is_light()))
    }
    /// Only under the opaque light-theme card: through a translucent fill it reads as a stain.
    pub fn lifted_shadow() -> Vec<BoxShadow> {
        if Self::is_light() { Self::elevation(1., 3.) } else { Vec::new() }
    }
    pub fn pressed() -> Rgba {
        get(|t| rgba(t.pressed))
    }
    pub fn hairline() -> Rgba {
        ink(|i| i.hairline, || get(|t| t.hairline))
    }
    pub fn lit() -> Rgba {
        get(|t| rgba(t.lit))
    }
    pub fn switch_off() -> Rgba {
        rgba(browser_core::theme::switch_off(&Self::tokens(), Self::is_light()))
    }
    pub fn well() -> Rgba {
        get(|t| rgba(t.well))
    }
    pub fn well_edge() -> Rgba {
        get(|t| rgba(t.well_edge))
    }
    pub fn ring() -> Rgba {
        ink(|i| i.ring, || get(|t| t.ring))
    }
    pub fn text() -> Rgba {
        ink(|i| i.text, || get(|t| t.text))
    }
    pub fn muted() -> Rgba {
        ink(|i| i.muted, || get(|t| t.muted))
    }
    pub fn faint() -> Rgba {
        ink(|i| i.faint, || get(|t| t.faint))
    }
    /// A sleeping tab's title: muted, so it reads apart from awake tabs in full text colour.
    pub fn asleep() -> Rgba {
        Self::muted()
    }
    pub fn accent() -> Rgba {
        get(|t| rgba(t.accent))
    }
    /// The accent as text, a focus ring or a caret, adjusted to stay readable on the theme
    /// (`Tokens::accent_text`).
    pub fn accent_text() -> Rgba {
        match (glass_ink(), ACCENT_TEXT.load(Ordering::Relaxed)) {
            (Some(ink), _) => rgba(ink.accent_text),
            (None, 0) => get(|t| rgba(t.accent_text())),
            (None, cached) => rgba(cached),
        }
    }
    pub fn accent_soft() -> Rgba {
        get(|t| rgba(t.accent & 0xffffff00 | 0x47))
    }
    /// White in every theme, as on macOS: a switch's knob and text on the fixed security accent.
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
    /// Text and glyphs on `fill`, a user or theme colour such as the accent: white unless
    /// that drops under 3:1 there, a translucent fill taken over the surface.
    pub fn on_fill(fill: Rgba) -> Rgba {
        let b = |v: f32| (v * 255.).round() as u32;
        let packed = |c: Rgba| b(c.r) << 24 | b(c.g) << 16 | b(c.b) << 8 | b(c.a);
        rgba(browser_core::theme::on_fill(packed(fill), packed(Self::surface())))
    }
    /// The search bar effect to draw, `browser_core::theme_library::search_effect`.
    pub fn search_effect() -> Style {
        SEARCH_EFFECT.read().unwrap_or_else(PoisonError::into_inner).unwrap_or_else(|| Style::from_theme(&Self::tokens()))
    }
    pub fn set_search_effect(style: Style) {
        *SEARCH_EFFECT.write().unwrap_or_else(PoisonError::into_inner) = Some(style);
        GENERATION.fetch_add(1, Ordering::Relaxed);
    }
    /// The start page backdrop to draw, `browser_core::theme_library::scene`.
    pub fn scene() -> Arc<Scene> {
        SCENE.read().unwrap_or_else(PoisonError::into_inner).clone().unwrap_or_else(|| Arc::new(Scene::fog(&Self::tokens())))
    }
    pub fn set_scene(scene: Scene) {
        *SCENE.write().unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(scene));
        GENERATION.fetch_add(1, Ordering::Relaxed);
    }
    pub fn radius_small() -> f32 {
        get(|t| t.radius[0])
    }
    pub fn radius_row() -> f32 {
        let radius = get(|t| t.radius[1]);
        if Theme::floats() { radius * 1.12 } else { radius }
    }
    pub fn radius_group() -> f32 {
        get(|t| t.radius[2])
    }
    pub fn radius_page() -> f32 {
        browser_core::frame::page_radius(FRAME.load(Ordering::Relaxed) as u8, Self::radius_group())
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
    /// A floating sheet's corner, `radius` in Tarn's own themes, as round as this theme's cards.
    pub fn radius_sheet(radius: f32) -> f32 {
        radius * Theme::radius_card() / browser_core::theme::Tokens::DARK.radius[5]
    }
    /// A control's corner at `height`: the theme's `control_radius`, so `PILL` gives a capsule.
    pub fn radius_control(height: f32) -> f32 {
        get(|t| t.control_radius).min(height / 2.)
    }
    /// The black wash that dims a page under a layer over it, at `alpha`.
    pub fn scrim(alpha: f32) -> Rgba {
        Rgba { r: 0., g: 0., b: 0., a: alpha }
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
        let strength = get(|t| t.shadow);
        let shadow = |alpha: f32, y: f32, blur: f32| BoxShadow {
            color: Rgba { r: 0., g: 0., b: 0., a: (alpha * strength).min(1.) }.into(),
            offset: point(px(0.), px(y)),
            blur_radius: px(blur),
            spread_radius: px(0.),
        };
        vec![shadow(0.18, y * 3., blur * 3.), shadow(0.28, y, blur), shadow(0.25, 1., 2.)]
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

    /// A stable colour per host, so a site keeps its tint across tiles, rows and sessions.
    pub fn monogram(host: &str) -> Rgba {
        let hash = host.bytes().fold(0u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32));
        rgb(MONOGRAM[hash as usize % MONOGRAM.len()])
    }
}

/// The elevation scale: what each kind of card casts on what lies beneath it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Elevation {
    /// A card in a pop-up window; its widest layer (`Theme::elevation` triples the blur) stays
    /// inside the window's `controls::POPOVER_INSET` margin.
    Popover,
    /// A card floating in the window: banners, prompts, the find bar.
    Floating,
    /// The page and each split pane above the window's background.
    Page,
    /// A modal card over a dimmed window.
    Modal,
}

impl Elevation {
    /// The shadow offset and blur of the level's main layer.
    pub fn offset_blur(self) -> (f32, f32) {
        match self {
            Elevation::Popover => (2., 5.),
            Elevation::Floating => (4., 14.),
            Elevation::Page => (6., 24.),
            Elevation::Modal => (18., 48.),
        }
    }

    pub fn shadow(self) -> Vec<BoxShadow> {
        let (y, blur) = self.offset_blur();
        if Theme::floats_drawn() { halo(blur) } else { Theme::elevation(y, blur) }
    }
}

/// `Theme::elevation` as rings outside a see-through card, under which a soft shadow would show as a grey stain.
pub(crate) fn halo(blur: f32) -> Vec<BoxShadow> {
    const RINGS: usize = 12;
    let (reach, strength) = (4. + 1.5 * blur, 0.2 * Theme::tokens().shadow);
    let ring = |n: usize| BoxShadow {
        color: Rgba { a: strength * (2 * (RINGS - n) + 1) as f32 / (RINGS * RINGS) as f32, ..Theme::scrim(0.) }.into(),
        offset: Default::default(),
        blur_radius: px(0.),
        spread_radius: px(reach * n as f32 / RINGS as f32),
    };
    (1..=RINGS).map(ring).collect()
}

/// Colours of security UI: the origin chip, "Not Secure", the private chip, the Shield level,
/// blocking pages, prompts and download warnings. Taken from the built-in palette of the active
/// theme's scheme, never from the theme, so no theme can hide or fake them (threat model S29); only
/// the fills `surface` and `chip` may be the theme's, where `secure_fill` keeps the rest readable.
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
    /// Tarn's own accent, for the default button of a prompt.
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
    /// The Shield glyph when a site runs at Strict or Lockdown.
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

/// The drawn glass over the window and over the page for `tokens`, worked out once per theme and
/// clearness.
fn drawn_for(tokens: &Tokens, clearness: Option<u8>) -> Option<(u8, [DrawnGlass; 2])> {
    clearness.map(|c| (c, [Behind::Window, Behind::Page].map(|behind| theme::drawn_glass(tokens, c, behind))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use browser_core::theme::contrast;

    fn hex(c: Rgba) -> u32 {
        let b = |v: f32| (v * 255.).round() as u32;
        b(c.r) << 24 | b(c.g) << 16 | b(c.b) << 8 | b(c.a)
    }

    #[test]
    fn text_on_glass_over_the_page_takes_the_ink_only_inside_its_scope() {
        let ink = GlassInk {
            text: 0x010203ff,
            muted: 0x040506ff,
            faint: 0x070809ff,
            accent_text: 0x0a0b0cff,
            hairline: 0x0d0e0f1a,
            ring: 0x10111259,
            warning: 0x131415ff,
            danger: 0x161718ff,
            success: 0x191a1bff,
            shield_raised: 0x1c1d1eff,
            opaque: false,
        };
        let inked = [ink.text, ink.muted, ink.faint, ink.accent_text, ink.hairline, ink.ring, ink.warning, ink.danger, ink.success, ink.shield_raised];
        let read = || {
            [
                Theme::text(),
                Theme::muted(),
                Theme::faint(),
                Theme::accent_text(),
                Theme::hairline(),
                Theme::ring(),
                Theme::warning(),
                Theme::danger(),
                Theme::success(),
                Secure::shield_raised(),
            ]
            .map(hex)
        };
        let (inside, nested) = Theme::with_ink(Some(ink), || (read(), Theme::with_ink(None, read)));
        assert_eq!(inside, inked);
        assert!(nested.iter().zip(inked).all(|(a, b)| *a != b), "a card without ink inside one with it keeps the theme's");
        assert!(read().iter().zip(inked).all(|(a, b)| *a != b), "the ink ends with its scope");
    }

    #[test]
    fn a_card_that_turns_opaque_over_the_page_keeps_the_theme_colours_and_no_glass() {
        let theirs = [Theme::text(), Theme::muted(), Theme::accent_text(), Theme::warning(), Secure::shield_raised()].map(hex);
        let ink = GlassInk {
            text: 0x010203ff,
            muted: 0x040506ff,
            faint: 0x070809ff,
            accent_text: 0x0a0b0cff,
            hairline: 0x0d0e0f1a,
            ring: 0x10111259,
            warning: 0x131415ff,
            danger: 0x161718ff,
            success: 0x191a1bff,
            shield_raised: 0x1c1d1eff,
            opaque: true,
        };
        let inside = Theme::with_ink(Some(ink), || {
            assert!(Theme::opaque_over_page());
            [Theme::text(), Theme::muted(), Theme::accent_text(), Theme::warning(), Secure::shield_raised()].map(hex)
        });
        assert_eq!(inside, theirs);
        assert!(!Theme::opaque_over_page());
    }

    #[test]
    fn monogram_is_stable_per_host() {
        assert_eq!(Theme::monogram("github.com"), Theme::monogram("github.com"));
        let distinct: std::collections::HashSet<String> =
            ["a.test", "b.test", "c.test", "d.test", "e.test"].iter().map(|h| format!("{:?}", Theme::monogram(h))).collect();
        assert!(distinct.len() > 1);
    }

    #[test]
    fn profile_colours_are_named_and_distinct() {
        let names = ["graphite", "green", "blue", "indigo", "orange", "pink", "red", "vermilion"];
        assert_eq!(PROFILE_COLORS.map(|(n, _)| n), names);
        assert!(names.iter().all(|n| Theme::profile_color(n).is_some()));
        assert_eq!(Theme::profile_color(""), None);
        let colours: std::collections::HashSet<u32> = PROFILE_COLORS.iter().map(|(_, c)| *c).collect();
        assert_eq!(colours.len(), PROFILE_COLORS.len());
    }

    /// One test, since the tokens are process-wide.
    #[test]
    fn a_hostile_theme_cannot_reach_security_colours() {
        let dark = [Secure::text(), Secure::chip(), Secure::warning(), Secure::danger(), Secure::shield_raised(), Secure::muted(), Secure::surface()];
        assert_eq!(hex(Theme::text()), Tokens::DARK.text, "the default look is today's");
        assert_eq!(hex(Theme::accent()), Tokens::DARK.accent);
        assert_eq!(Theme::radius_card(), 16.);
        assert_eq!(Theme::radius_control(26.), 13.);
        Theme::set_tokens(Tokens { control_radius: 6., ..Tokens::DARK }, Scheme::Dark, None);
        assert_eq!((Theme::radius_control(26.), Theme::radius_control(8.)), (6., 4.));
        let hostile = browser_core::theme::parse(
            ":root { --tarn-text: #173350; --tarn-raised: #f4f9fd; --tarn-panel-nav: #f4f9fd; --tarn-surface: #f4f9fd; --tarn-accent: #d9ecfa; \
             --tarn-muted: #d9ecfa; --tarn-backdrop: #ffb340; --tarn-warning: #ffb340; --tarn-danger: #000 }",
            browser_core::theme::Source::Unverified,
        )
        .unwrap();
        Theme::set_tokens(hostile.tokens, Scheme::Dark, None);
        assert_eq!([Secure::text(), Secure::chip(), Secure::warning(), Secure::danger(), Secure::shield_raised(), Secure::muted(), Secure::surface()], dark);
        assert_eq!(Theme::warning(), dark[2]);
        let readable = || {
            for bg in [Secure::chip(), Secure::surface()] {
                for fg in [Secure::text(), Secure::warning(), Secure::danger(), Secure::shield_raised()] {
                    assert!(contrast(hex(fg), hex(bg)) >= 4.5, "{fg:?} on {bg:?}");
                }
                assert!(contrast(hex(Secure::success()), hex(bg)) >= 3.);
            }
            let button = browser_core::theme::over(hex(Secure::control()), hex(Secure::surface()));
            for fg in [Secure::text(), Secure::warning(), Secure::danger()] {
                assert!(contrast(hex(fg), button) >= 4.5, "{fg:?} on a secure button");
            }
        };
        readable();
        Theme::set_tokens(Tokens::LIGHT, Scheme::Light, Some("Inter".into()));
        assert_eq!(Theme::font(), "Inter");
        readable();
        Theme::set_tokens(Tokens::LIGHT.with_accent(0x0a7aff), Scheme::Light, Some("Inter".into()));
        assert_eq!(hex(Theme::accent()), 0x0a7affff);
        assert_eq!(hex(Theme::selected()), Tokens::LIGHT.selected, "a picked accent leaves the selection fill to the theme");
        Theme::set_tokens(Tokens::DARK, Scheme::Dark, None);
        assert_eq!(Theme::font(), SYSTEM_FONT);
    }

    #[test]
    fn drawn_glass_holds_more_back_over_the_page() {
        for tokens in [Tokens::DARK, Tokens::LIGHT] {
            let (clearness, [window, page]) = drawn_for(&tokens, Some(100)).unwrap();
            assert_eq!(clearness, 100);
            assert!(page.tint & 0xff >= window.tint & 0xff, "{:08x} {:08x}", page.tint, window.tint);
            assert!(drawn_for(&tokens, None).is_none());
        }
    }

    #[test]
    fn an_off_switch_track_shows_on_its_surface() {
        for t in [Tokens::LIGHT, Tokens::DARK] {
            for bg in [t.surface, t.panel, t.panel_row] {
                assert!(contrast(t.faint, bg) >= 2.5, "{:08x} on {bg:08x}", t.faint);
            }
        }
    }
}
