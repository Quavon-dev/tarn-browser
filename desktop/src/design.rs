// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tarn's design tokens. The page fills the window; the sidebar and the bar float over it. Colours
//! are the shared theme core's; every surface reads them, sizes and curves from here.

use browser_core::theme::{DANGER_DARK, DANGER_LIGHT, NOT_SECURE_DARK, NOT_SECURE_LIGHT, Tokens, WARNING_DARK, WARNING_LIGHT, over};
use rune::{Color, Spring};

#[derive(Clone, Copy)]
pub struct Palette {
    /// The window behind the sidebar and around the card.
    pub backdrop: Color,
    /// The window at its bottom edge, where a theme's colour runs from one to another.
    pub backdrop_to: Color,
    /// Favourite tiles and quiet controls on the backdrop.
    pub tile: Color,
    /// The content card: toolbar and page.
    pub card: Color,
    pub card_edge: Color,
    /// The selected tab row, lifted off the backdrop.
    pub selected: Color,
    /// The same without glass: the selected tab and the address field, opaque.
    pub raised: Color,
    pub float: Color,
    pub ink: Color,
    pub ink_muted: Color,
    pub ink_faint: Color,
    /// Hints, headings and second words straight on a sheet, under at most the pointer's fill.
    pub ink_quiet: Color,
    pub line: Color,
    pub hover: Color,
    pub press: Color,
    pub accent: Color,
    pub lift: Color,
    pub shadow: Color,
    pub danger: Color,
    pub warning: Color,
    /// The mark of a page that is not secure, which has this yellow to itself.
    pub not_secure: Color,
}

/// `0xRRGGBBAA`, as the core's themes write a colour.
pub fn packed(c: Color) -> u32 {
    u32::from_str_radix(c.hex().trim_start_matches('#'), 16).unwrap_or(0xff)
}

/// The colour `share` of the way from `a` to `b`.
pub fn mixed(a: Color, b: Color, share: f32) -> Color {
    Color::srgba(browser_core::theme::blend(packed(a), packed(b), share))
}

/// A theme's tokens as this shell's surfaces. The page card and floats are opaque, since a page in
/// Chromium's own view is cut out around them; `danger` is never the theme's to set.
pub fn themed(t: &Tokens, dark: bool) -> Palette {
    let ground = |side: u32, behind: u32| over(side, over(behind, 0xff));
    let top = ground(t.sidebar.from, t.backdrop.from);
    let card = over(t.page, top);
    let c = Color::srgba;
    let black = |a: f32| Color::BLACK.alpha((a * t.shadow).min(1.0));
    Palette {
        backdrop: c(top),
        backdrop_to: c(ground(t.sidebar.to, t.backdrop.to)),
        tile: c(t.control),
        card: c(card),
        card_edge: c(t.surface_edge),
        selected: c(t.selected),
        raised: c(if dark { over(t.selected, top) } else { over(t.surface, card) }),
        float: c(over(t.surface, card)),
        ink: c(t.text),
        ink_muted: c(t.muted),
        ink_faint: c(t.faint),
        ink_quiet: c(t.muted),
        line: c(t.separator),
        hover: c(t.hover),
        press: c(t.pressed),
        accent: c(t.accent_text()),
        lift: black(if dark { 0.35 } else { 0.15 }),
        shadow: black(if dark { 0.5 } else { 0.27 }),
        danger: c(if dark { DANGER_DARK } else { DANGER_LIGHT }),
        warning: c(if dark { WARNING_DARK } else { WARNING_LIGHT }),
        not_secure: c(if dark { NOT_SECURE_DARK } else { NOT_SECURE_LIGHT }),
    }
}

/// Tarn's own theme for one appearance.
pub fn palette(dark: bool) -> Palette {
    themed(if dark { &Tokens::DARK } else { &Tokens::LIGHT }, dark)
}

/// A pane of glass set into a sheet of it, such as the search field: next to no fill, a line of light
/// along its top and its bottom, a soft one inside, a fine dark rim and a soft shadow.
#[derive(Clone, Copy)]
pub struct Lens {
    pub fill: Color,
    pub top: Color,
    pub edge: Color,
    pub glow: Color,
    pub rim: Color,
    pub shadow: Color,
}

impl Lens {
    pub fn of(dark: bool, raised: bool) -> Lens {
        let [fill, top, edge, glow, rim, shadow] = match (dark, raised) {
            (false, true) => [0xffffffa6, 0xffffffff, 0xffffffff, 0xffffff99, 0x1a263821, 0x00000026],
            (false, false) => [0xffffff52, 0xffffffd9, 0xffffffb3, 0xffffff66, 0x1a26381a, 0x00000012],
            (true, true) => [0xb4ceff26, 0xffffff42, 0xffffff30, 0xffffff14, 0x00000059, 0x0000002e],
            (true, false) => [0xdce8ff14, 0xffffff33, 0xffffff26, 0xffffff0f, 0x00000047, 0],
        }
        .map(Color::srgba);
        Lens { fill, top, edge, glow, rim, shadow }
    }

    pub fn set(self, el: rune::El) -> rune::El {
        let light = |y: f32, blur: f32, color: Color| rune::Shadow { y, blur, color, inset: true, ..Default::default() };
        el.fill(self.fill)
            .box_shadow(light(EDGE, 0.5, self.top))
            .box_shadow(light(-EDGE, 0.5, self.edge))
            .box_shadow(light(0.0, 9.0, self.glow))
            .box_shadow(rune::Shadow { spread: 0.6, color: self.rim, ..Default::default() })
            .shadow(2.0, 7.0, self.shadow)
    }
}

/// The light on the edge of a dark sheet: a hairline all round and a
/// brighter, softer one along the top.
pub fn dark_rim(el: rune::El) -> rune::El {
    let inset = |y: f32, blur: f32, spread: f32, light: u32| rune::Shadow { y, blur, spread, color: Color::srgba(light), inset: true, ..Default::default() };
    el.box_shadow(inset(0.0, 0.0, 0.5, 0xffffff40)).box_shadow(inset(1.5, 1.5, 0.0, 0xffffff48))
}

/// The selected tab without glass, and the address field wherever that is opaque.
pub fn raised(el: rune::El, p: &Palette) -> rune::El {
    el.radius(radius::row()).fill(p.raised).border(0.5, p.line).shadow(1.0, 4.0, p.lift)
}

/// Off the Mac, Rune's default runs Inter's hints, which draw small letters a sixth too tall;
/// `Windfoil` closes the gap under an i's dot.
pub const FONT_SMOOTHING: rune::FontSmoothing = if cfg!(target_os = "macos") { rune::FontSmoothing::On } else { rune::FontSmoothing::Slug };

/// A browser window's title bar, over the sidebar and the page.
pub fn titlebar() -> rune::Titlebar {
    rune::Titlebar::new(size::HEADER).traffic_lights(size::LIGHTS.0, size::LIGHTS.1)
}

/// The Settings window's.
pub fn settings_titlebar() -> rune::Titlebar {
    rune::Titlebar::new(size::HEADER).traffic_lights(size::SETTINGS_LIGHTS.0, size::SETTINGS_LIGHTS.1)
}

/// The buttons and wells of the site card on glass, light and dark.
pub const SITE_PLATE: [u32; 2] = [0xe4e6e9ff, 0x33373dff];

/// A row or tile held by the pointer, tilted a little. Its fill is even whatever it passes.
pub fn held(el: rune::El, dark: bool) -> rune::El {
    let (fill, edge) = if dark { (0x262b33ff, 0xffffff3d) } else { (0xfafbfdff, 0xffffffd0) };
    el.fill(Color::srgba(fill)).border(0.5, Color::srgba(edge)).shadow(10.0, 26.0, Color::srgba(0x0a193047)).rotate(-2f32.to_radians())
}

/// Where letting go would put it.
pub fn drop_target(el: rune::El, p: &Palette) -> rune::El {
    el.fill(p.accent.alpha(0.18)).border(1.5, p.accent)
}

/// The light edge of a glass pane.
pub const EDGE: f32 = 0.75;

/// Spacing: nothing in between these.
pub mod space {
    pub const S1: f32 = 2.0;
    pub const S2: f32 = 4.0;
    /// From a row of the sidebar to what opens beside the sidebar.
    pub const BESIDE: f32 = super::size::INSET + S2 + 1.0;
    pub const S3: f32 = 6.0;
    pub const S4: f32 = 8.0;
    pub const S5: f32 = 12.0;
    pub const S6: f32 = 16.0;
    pub const S7: f32 = 24.0;
}

/// Controls are full pills, rows and tiles 12, panels 22.
pub mod radius {
    pub const CONTROL: f32 = 17.0;
    /// A button in Settings, such as Check Now.
    pub const BUTTON: f32 = 13.0;
    pub const ROW: f32 = 12.0;
    pub const CARD: f32 = 12.0;
    pub const FLOAT: f32 = 22.0;
    pub const SEARCH: f32 = 27.0;
    /// A page's, where it does not meet the window.
    const PAGE: f32 = 16.0;

    thread_local! {
        static SHAPE: std::cell::Cell<[f32; 4]> = const { std::cell::Cell::new([ROW, CARD, PAGE, FLOAT]) };
    }

    /// Follows Settings' corners and the theme's; the window sets them before it draws.
    pub fn set(corners: browser_core::theme::Corners, theme: [f32; 6]) {
        SHAPE.set([(1, ROW), (2, CARD), (3, PAGE), (5, FLOAT)].map(|(slot, own)| corners.shape(slot, own, theme)));
    }
    /// A row's, a tab's and a field's.
    pub fn row() -> f32 {
        SHAPE.get()[0]
    }
    /// Inside a box of the corner `outer`, `gap` away from its edge, so both follow one curve.
    pub fn inside(outer: f32, gap: f32) -> f32 {
        (outer - gap).max(0.0)
    }
    pub fn card() -> f32 {
        SHAPE.get()[1]
    }
    pub fn page() -> f32 {
        SHAPE.get()[2]
    }
    /// What floats: the sidebar, menus, cards over the page.
    pub fn float() -> f32 {
        SHAPE.get()[3]
    }
}

pub mod size {
    /// The titlebar band: the traffic lights sit in its middle, and so do the sidebar's header, the
    /// bar over the page and the tab row.
    pub const HEADER: f32 = 2.0 * INSET + 44.0;
    /// The compact bar over the page.
    pub const SLIM_BAR: f32 = 2.0 * INSET + TAB;
    /// The close button's place, on the line the sidebar's rows start at.
    pub const LIGHTS: (f32, f32) = (INSET + 15.0, HEADER / 2.0 - 7.0);
    /// The same in Settings, whose buttons sit nearer the corner.
    pub const SETTINGS_LIGHTS: (f32, f32) = (12.0, 13.0);
    /// The site card, and how far from the window's top it stays beside the sidebar.
    pub const SITE_CARD: f32 = 368.0;
    pub const SITE_CARD_TOP: f32 = 2.0 * INSET;
    /// The bar of a tool in the page's place.
    pub const TOOLBAR: f32 = 38.0;
    pub const FIELD: f32 = 34.0;
    pub const FIELD_MAX: f32 = 560.0;
    /// The start page's search field, and the command bar's.
    pub const SEARCH: f32 = 54.0;
    /// The search icon in both.
    pub const SEARCH_ICON: f32 = 18.0;
    /// A row of what a search field found.
    pub const RESULT: f32 = 36.0;
    pub const RESIZE_HANDLE: f32 = 8.0;
    pub const FOOTER: f32 = 36.0;
    /// The sheet over the page with the tabs on top: a row of tabs and one with the address.
    pub const TOP_BAR: f32 = 82.0;
    pub const TOP_FIELD: f32 = 600.0;
    /// The least and most room for the spaces beside it.
    pub const TOP_SPACES: (f32, f32) = (60.0, 220.0);
    /// The widest a tab on top grows.
    pub const TOP_TAB: f32 = 210.0;
    /// The narrowest it gets; more tabs than fit scroll.
    pub const TOP_TAB_MIN: f32 = 148.0;
    pub const BUTTON: f32 = 28.0;
    static COMPACT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

    /// Follows the core's density switch; the window sets it before it draws.
    pub fn set_compact(on: bool) {
        COMPACT.store(on, std::sync::atomic::Ordering::Relaxed);
    }

    /// A sidebar row's height.
    pub fn row() -> f32 {
        if COMPACT.load(std::sync::atomic::Ordering::Relaxed) { 27.0 } else { 32.0 }
    }
    /// Between sidebar rows: a little air, less when compact.
    pub fn row_gap() -> f32 {
        if COMPACT.load(std::sync::atomic::Ordering::Relaxed) { 1.0 } else { 3.0 }
    }
    pub const TILE: f32 = 34.0;
    pub const TAB: f32 = 30.0;
    pub const ICON: f32 = 16.0;
    pub const FAVICON: f32 = 16.0;
    /// The profile's letter where there are several.
    pub const AVATAR: f32 = 20.0;
    /// What floats keeps this far from the window's edges.
    pub const INSET: f32 = 7.0;
}

pub mod text {
    use rune::TextStyle;
    pub const LABEL: TextStyle = TextStyle::new(12.0, 500.0);
    /// A quiet second line or word.
    pub const NOTE: TextStyle = TextStyle::new(12.0, 400.0);
    /// The name of a folder or group in the sidebar.
    pub const HEADER: TextStyle = TextStyle::new(13.0, 600.0);
    /// A title over quieter lines, as on a hover card.
    pub const STRONG: TextStyle = TextStyle::new(13.0, 500.0);
    pub const BODY: TextStyle = TextStyle::new(13.0, 400.0);
    pub const FIELD: TextStyle = TextStyle::new(16.0, 400.0);
    pub const HERO: TextStyle = TextStyle::new(26.0, 600.0);
}

/// The only curves Tarn uses. Menus and the command bar appear on the frame they are asked for
/// and leave on `EXIT`; switching tabs or spaces is instant.
pub mod motion {
    use super::Spring;
    /// Follows input directly: a dragged edge.
    pub const INSTANT: Spring = Spring::new(0.001, 0.0);
    /// The sidebar showing or hiding.
    pub const PANEL: Spring = Spring::new(0.2, 0.0);
    /// Menus and popovers grow from what opened them, as Rune's own overlays do.
    pub const POP_IN: Spring = Spring::new(0.18, 0.0);
    pub const EXIT: Spring = Spring::new(0.11, 0.0);
    pub const LEAVE: Spring = Spring::new(0.35, 0.0);
    /// The selected tab taking the colour of the page beside it.
    pub const BLEND: Spring = Spring::new(0.15, 0.0);
}
