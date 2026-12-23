//! Tarn's design tokens. The window is a translucent-looking sidebar and one content card inset a
//! few points from the window edges; floats (command bar, menus) sit above both. Every surface
//! reads from here; no other file writes a colour, size or curve.

use browser_core::theme::{Tokens, over};
use rune::{Color, Spring, oklch, oklcha};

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
    pub float: Color,
    pub ink: Color,
    pub ink_muted: Color,
    pub ink_faint: Color,
    pub line: Color,
    pub hover: Color,
    pub press: Color,
    pub accent: Color,
    pub lift: Color,
    pub shadow: Color,
    pub danger: Color,
}

impl Palette {
    /// The user's own accent, when they chose one.
    pub fn accented(mut self, accent: Option<u32>) -> Palette {
        self.accent = accent.map_or(self.accent, Color::srgb);
        self
    }

    /// The colours of security UI: the quiet ink at 4.5:1 on the fill and under every tint, which
    /// also leaves a theme's fill room to pass (threat model S29).
    pub fn secured(mut self) -> Palette {
        self.ink_faint = if self.ink.r > 0.5 { oklch(0.73, 0.004, 285.0) } else { oklch(0.52, 0.008, 70.0) };
        self
    }

    /// Over the system material, fills are see-through white (or black) so the glass shows; a
    /// solid window keeps the opaque ones.
    pub fn on_glass(mut self, glass: bool) -> Palette {
        if !glass {
            return self;
        }
        let dark = self.ink.r > 0.5;
        if dark {
            self.selected = oklcha(1.0, 0.0, 0.0, 0.17);
            self.tile = oklcha(1.0, 0.0, 0.0, 0.07);
            self.hover = oklcha(1.0, 0.0, 0.0, 0.07);
            self.press = oklcha(1.0, 0.0, 0.0, 0.12);
        } else {
            self.selected = oklcha(1.0, 0.0, 0.0, 0.9);
            self.tile = oklcha(0.0, 0.0, 0.0, 0.05);
            self.hover = oklcha(0.0, 0.0, 0.0, 0.045);
            self.press = oklcha(0.0, 0.0, 0.0, 0.08);
        }
        self
    }
}

/// `0xRRGGBBAA`, as the core's themes write a colour.
pub fn packed(c: Color) -> u32 {
    u32::from_str_radix(c.hex().trim_start_matches('#'), 16).unwrap_or(0xff)
}

/// A theme's tokens as this shell's surfaces. The page card and floats are opaque, since a page in
/// Chromium's own view is cut out around them; `danger` is never the theme's to set.
pub fn themed(t: &Tokens, dark: bool) -> Palette {
    let own = palette(dark);
    let ground = |side: u32, behind: u32| over(side, over(behind, 0xff));
    let top = ground(t.sidebar.from, t.backdrop.from);
    let card = over(t.page, top);
    let c = Color::srgba;
    Palette {
        backdrop: c(top),
        backdrop_to: c(ground(t.sidebar.to, t.backdrop.to)),
        tile: c(t.control),
        card: c(card),
        card_edge: c(t.surface_edge),
        selected: c(t.selected),
        float: c(over(t.surface, card)),
        ink: c(t.text),
        ink_muted: c(t.muted),
        ink_faint: c(t.faint),
        line: c(t.separator),
        hover: c(t.hover),
        press: c(t.pressed),
        accent: c(t.accent_text()),
        lift: own.lift.alpha((own.lift.a * t.shadow).min(1.0)),
        shadow: own.shadow.alpha((own.shadow.a * t.shadow).min(1.0)),
        danger: own.danger,
    }
}

/// The tint over the window's glass: in dark mode light enough that the desktop shows through, as Aside's; in light mode a solid #F2F2F2. Rune skips the fill of an element with a native material,
/// so the tint is a layer of its own (`glass_layer`).
/// `clear` lets more of it through.
pub fn glass_tint(dark: bool, clear: bool) -> Color {
    match (dark, clear) {
        (true, false) => oklcha(0.3, 0.002, 200.0, 0.74),
        (true, true) => oklcha(0.3, 0.002, 200.0, 0.42),
        (false, false) => Color::srgb(0xF2F2F2),
        (false, true) => Color::srgb(0xF2F2F2).alpha(0.66),
    }
}

/// The sidebar material, dark and wallpaper-tinted in dark mode. The popover material is a
/// light grey there, which reads as a flat grey slab.
pub const GLASS_MATERIAL: rune::SystemMaterial = rune::SystemMaterial::Sidebar;

/// The tint as a layer filling its parent, drawn before the parent's other children.
pub fn glass_layer(top: Color, bottom: Color) -> rune::El {
    rune::el().key("glass-tint").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).gradient(top, bottom).a11y_hidden()
}

pub fn palette(dark: bool) -> Palette {
    if dark {
        Palette {
            backdrop: oklch(0.31, 0.002, 200.0),
            backdrop_to: oklch(0.31, 0.002, 200.0),
            tile: oklcha(1.0, 0.0, 0.0, 0.07),
            card: oklch(0.21, 0.002, 285.0),
            card_edge: oklcha(1.0, 0.0, 0.0, 0.08),
            selected: oklch(0.43, 0.003, 200.0),
            float: oklch(0.26, 0.004, 285.0),
            ink: oklch(0.93, 0.002, 285.0),
            ink_muted: oklch(0.75, 0.004, 285.0),
            ink_faint: oklch(0.6, 0.004, 285.0),
            line: oklcha(1.0, 0.0, 0.0, 0.08),
            hover: oklcha(1.0, 0.0, 0.0, 0.045),
            press: oklcha(1.0, 0.0, 0.0, 0.075),
            accent: oklch(0.74, 0.1, 182.0),
            lift: oklcha(0.0, 0.0, 0.0, 0.35),
            shadow: oklcha(0.0, 0.0, 0.0, 0.5),
            danger: oklch(0.74, 0.14, 25.0),
        }
    } else {
        Palette {
            backdrop: Color::srgb(0xF2F2F2),
            backdrop_to: Color::srgb(0xF2F2F2),
            tile: oklch(0.918, 0.003, 285.0),
            card: oklch(0.993, 0.001, 220.0),
            card_edge: oklcha(0.25, 0.01, 60.0, 0.14),
            selected: oklch(1.0, 0.0, 0.0),
            float: oklch(1.0, 0.0, 0.0),
            ink: oklch(0.24, 0.004, 90.0),
            ink_muted: oklch(0.42, 0.005, 90.0),
            ink_faint: oklch(0.58, 0.008, 70.0),
            line: oklcha(0.25, 0.01, 60.0, 0.1),
            hover: oklcha(0.25, 0.01, 285.0, 0.05),
            press: oklcha(0.25, 0.01, 285.0, 0.09),
            accent: oklch(0.52, 0.09, 182.0),
            lift: oklcha(0.2, 0.01, 285.0, 0.09),
            shadow: oklcha(0.2, 0.02, 285.0, 0.16),
            danger: oklch(0.54, 0.17, 25.0),
        }
    }
}

/// Spacing: nothing in between these.
pub mod space {
    pub const S1: f32 = 2.0;
    pub const S2: f32 = 4.0;
    pub const S3: f32 = 6.0;
    pub const S4: f32 = 8.0;
    pub const S5: f32 = 12.0;
    pub const S6: f32 = 16.0;
    pub const S7: f32 = 24.0;
}

pub mod radius {
    pub const CONTROL: f32 = 6.0;
    pub const ROW: f32 = 8.0;
    /// A sidebar tab: rounder than a list row, as Aside's.
    pub const TAB: f32 = 10.0;
    pub const CARD: f32 = 10.0;
    pub const FLOAT: f32 = 12.0;
}

pub mod size {
    /// The titlebar band: the traffic lights sit in its middle, and the sidebar's header and the
    /// tab row fill it. The toolbar, inside the card, shares its middle line.
    pub const HEADER: f32 = 48.0;
    pub const TOOLBAR: f32 = HEADER - 2.0 * INSET;
    pub const RESIZE_HANDLE: f32 = 8.0;
    pub const FOOTER: f32 = 44.0;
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
        if COMPACT.load(std::sync::atomic::Ordering::Relaxed) { 1.0 } else { 4.0 }
    }
    pub const TILE: f32 = 34.0;
    pub const TAB: f32 = 30.0;
    pub const ICON: f32 = 16.0;
    pub const FAVICON: f32 = 16.0;
    /// The card's gap to the window's top, right and bottom edges.
    pub const INSET: f32 = 5.0;
}

pub mod text {
    use rune::TextStyle;
    pub const LABEL: TextStyle = TextStyle::new(12.0, 500.0);
    /// The name of a folder or group in the sidebar.
    pub const HEADER: TextStyle = TextStyle::new(12.0, 600.0);
    /// A title over quieter lines, as on a hover card.
    pub const STRONG: TextStyle = TextStyle::new(13.0, 500.0);
    pub const BODY: TextStyle = TextStyle::new(13.0, 400.0);
    pub const FIELD: TextStyle = TextStyle::new(15.0, 400.0);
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
}
