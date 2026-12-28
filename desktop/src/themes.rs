// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The theme in use: which one shows, what its tokens become on this shell's surfaces, and what
//! security surfaces may take from it (threat model S29). Which theme applies, whether its text
//! reads and which fill is safe are the core's decisions; the views only ask for a `Palette`.

pub mod library;

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;

use browser_core::backdrop::Scene;
use browser_core::command::Connection;
use browser_core::effects::Style;
use browser_core::floating::{self, Floating};
use browser_core::pages::Ground;
use browser_core::tabs::TabKey;
use browser_core::theme::{self, Active, Scheme, ThemeRef, Tokens};
use browser_core::theme_library as core_library;
use rune::{Color, ColorScheme, El, Transition};

use crate::design::{self, Palette, radius, size};
use crate::reader::Paper;
use crate::state::safety::Slim;
use crate::state::{State, Theme};

/// The edge of the open tab and the address field in a theme that promises outlines.
const OUTLINE: f32 = 1.5;
const SHEET_BLUR: f32 = 22.0;
const SHEET_SATURATION: f32 = 1.9;
/// The site card's blur in points, under which even a letter as tall as the card is a blot, and in
/// how many steps the shell draws it.
pub const SITE_BLUR: f32 = 130.0;
const SITE_BLURS: usize = 3;
/// How much of the page frosted and clear glass hide, light and dark, where the text on them reads
/// at that.
const FROSTED: [u32; 2] = [0x40, 0x80];
const CLEAR: [u32; 2] = [0x1f, 0x73];
/// How much the start page's search field hides at most for its hint, of 255.
const SEARCH_HIDES: u32 = 0xd8;

/// What a sheet that floats over the window is made of.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Sheet {
    #[default]
    Solid,
    /// macOS's own glass, over a page that lies under what this shell draws.
    System,
    /// A blur of what this shell drew itself.
    Drawn,
}

impl Sheet {
    /// `chosen` is the user's Glass style, `system` whether this macOS has glass, `reduced` whether
    /// the user asked macOS for less transparency.
    fn of(chosen: bool, system: bool, reduced: bool, over_page: bool) -> Self {
        match (chosen && system && !reduced, over_page) {
            (false, _) => Sheet::Solid,
            (true, true) => Sheet::System,
            (true, false) => Sheet::Drawn,
        }
    }
}

/// The site card's colours. On glass what can be pressed or typed in lies on opaque plates, and the
/// faint words take the muted ink.
#[derive(Clone, Copy)]
pub struct SiteLook {
    pub glass: bool,
    pub p: Palette,
    /// For its wells and its strong button, whose fills are `hover` and, under the pointer, `press`.
    pub plate: Palette,
    /// For its other buttons and its red words, which read on white alone in light.
    pub button: Palette,
    /// A switch's track, its knob and the ring around it, off and on.
    pub switches: [(Color, Color, Option<Color>); 2],
}

impl SiteLook {
    fn opaque(p: Palette) -> Self {
        SiteLook { glass: false, p, plate: p, button: p, switches: [p.press, p.accent].map(|track| (track, Color::WHITE, None)) }
    }

    fn glass(p: Palette, dark: bool) -> Self {
        let over = |tint: Color, under: Color| Color::srgba(theme::over(design::packed(tint), design::packed(under)));
        let p = Palette { ink_faint: p.ink_muted, ..p };
        let on = |plate: Color| Palette { hover: plate, press: over(p.hover, plate), ..p };
        let plate = Color::srgba(design::SITE_PLATE[usize::from(dark)]);
        let accent = Color::srgba(if dark { Tokens::DARK } else { Tokens::LIGHT }.accent | 0xff);
        SiteLook {
            glass: true,
            p,
            plate: on(plate),
            button: on(if dark { plate } else { Color::WHITE }),
            switches: [(plate, p.ink_muted, Some(p.ink_muted)), (accent, Color::WHITE, Some(p.ink_muted))],
        }
    }

    /// All text, icons and controls the card draws, each with the fills between it and the glass.
    pub fn drawn(&self) -> Vec<(Color, Vec<Color>)> {
        let (p, plate, button) = (&self.p, &self.plate, &self.button);
        let mut drawn = vec![(p.ink, vec![]), (p.ink_muted, vec![]), (p.card, vec![p.ink])];
        drawn.extend([p.hover, p.press, plate.hover, plate.press, button.hover, button.press, p.raised].map(|fill| (p.ink, vec![fill])));
        drawn.extend([plate.hover, plate.press].map(|fill| (p.ink_muted, vec![fill])));
        drawn.extend([button.hover, button.press].map(|fill| (p.danger, vec![fill])));
        // The chosen part of a row of choices, and selected text in a field.
        drawn.extend([p.press, p.ink.alpha(0.2)].map(|fill| (p.ink, vec![plate.hover, fill])));
        for (track, knob, ring) in self.switches {
            drawn.push((knob, vec![track]));
            drawn.extend(ring.map(|ring| (ring, vec![])));
        }
        drawn
    }

    /// The fill that `decides` gives a surface with all that can be drawn on it.
    fn pane(&self, card: floating::SiteCard, decides: Decides) -> u32 {
        let drawn: Vec<(u32, Vec<u32>)> =
            self.drawn().into_iter().map(|(ink, fills)| (design::packed(ink), fills.into_iter().map(design::packed).collect())).collect();
        let drawn: Vec<(u32, &[u32])> = drawn.iter().map(|(ink, fills)| (*ink, &fills[..])).collect();
        decides(card, &drawn)
    }
}

/// `floating::site_card_pane` or `floating::slim_notice_pane`.
type Decides = fn(floating::SiteCard, &[(u32, &[u32])]) -> u32;

/// What the glass this shell draws shows of a page that is `edge` there.
fn under_drawn(edge: u32) -> u32 {
    let page = [24, 16, 8, 0].map(|n| (edge >> n & 0xff) as f32 / 255.);
    rune::ColorMatrix::saturate(SHEET_SATURATION).apply_srgb(page).into_iter().fold(0, |colour, part| colour << 8 | (part * 255.).round() as u32)
}

/// One theme as drawn.
pub struct Shown {
    pub active: Active,
    pub scene: Scene,
    pub effect: Style,
    pub effect_notice: Option<String>,
    /// Tarn's own theme.
    pub plain: bool,
    /// The start page is the lake in the theme's colours.
    pub lake: bool,
}

type Key = (Scheme, Option<ThemeRef>);

/// How long after one another the polls ask for the keys held at launch.
pub const LAUNCH_KEYS: std::time::Duration = std::time::Duration::from_millis(50);

#[derive(Default)]
pub struct Themes {
    /// Shift was held at launch: Tarn's own theme shows, without website styles, until it quits.
    pub safe: bool,
    /// Linux tells a window the keys held only after it got the keyboard, so Shift is asked for in
    /// this many polls from then on.
    pub keys_due: Option<u8>,
    shown: RefCell<Vec<(Key, Rc<Shown>)>>,
    /// The appearance chosen or taken from the system, whatever a space shows, and the one the
    /// profiles' website styles were last read for.
    dark: Cell<bool>,
    styled: Cell<Option<bool>>,
    /// Whether the user asked the system for less transparency, and for more contrast.
    pub asked: Cell<(bool, bool)>,
    /// The last colours between two spaces, which one frame asks for many times.
    blended: Cell<Option<(Blended, Tokens)>>,
    /// The tokens last given the user's glass colour, which takes several tries to fit: at the glass's
    /// strength, and at the normal one.
    tinted: Cell<[Option<(Tinted, Tokens)>; 2]>,
    sheets: RefCell<VecDeque<(SheetKey, Floating)>>,
    /// The version of macOS, whose glass the address field's contrast rests on.
    pub macos: Option<(u32, u32)>,
    /// The page beside the sidebar has another colour, which the selected tab has yet to take.
    pub edge_moved: bool,
    pub pane: library::Pane,
}

/// How many sheets are kept: each floating surface in both appearances, at two strengths.
const SHEETS: usize = 24;

/// All a sheet's colours come from: the theme's tokens, the user's glass colour, the shorter side,
/// the appearance with the strength and the clear glass, the material and the version of macOS.
type SheetKey = (Tokens, Option<u32>, u32, (bool, u8, bool), Sheet, Option<(u32, u32)>);

/// A theme's tokens, the glass colour given to them and whether the look is dark.
type Tinted = (Tokens, u32, bool);

/// The tokens of two spaces and how far the swipe is from the first to the second.
type Blended = (Tokens, Tokens, f32);

fn scheme(dark: bool) -> Scheme {
    if dark { Scheme::Dark } else { Scheme::Light }
}

/// The appearance a profile from Tarn's earlier shell starts in: the one of its theme when that
/// theme showed whatever the system's appearance was.
pub fn first_appearance(disk: &store::Store) -> Theme {
    if disk.setting(theme::MATCH_SYSTEM_SETTING).ok().flatten().as_deref() != Some("off") {
        return Theme::System;
    }
    match core_library::current(disk, false, false).parsed.meta.scheme {
        Scheme::Dark => Theme::Dark,
        Scheme::Light => Theme::Light,
    }
}

/// The opaque cover of a sheet that travels (`State::moving_glass`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cover {
    /// The sheet stands, and the cover fades from its glass.
    Open,
    /// Over the glass, which goes once the cover is on screen.
    Closing,
    /// On its way, without glass.
    Alone,
}

/// Whether `kept` blurs WebKit's pages under a surface; made at the first call where the system can.
fn blurs_widely(kept: &RefCell<Option<rune::NativeView>>) -> bool {
    let mut kept = kept.borrow_mut();
    if kept.is_none() {
        let slot = rune::NativeView::new();
        let host = crate::native::Host::from_window(&slot);
        *kept = host.is_some_and(|host| host.blur_widely(SITE_BLUR.into(), radius::float().into())).then_some(slot);
    }
    kept.is_some()
}

/// The view `kept` in the window at `rect`.
pub fn blur_pane(key: &str, [x, y, w, h]: [f32; 4], kept: &RefCell<Option<rune::NativeView>>) -> Option<El> {
    let pane = pane(key, radius::float(), 0).pin(Some(x), Some(y), None, None).size(w, h);
    Some(pane.inert().motion(design::motion::INSTANT).transition(Transition::none()).native_view_under(kept.borrow().as_ref()?))
}

/// Whether what blurs under `sheet` blurs every page, each told by whether it is WebKit's.
fn blurs_all(sheet: Sheet, mut webkit: impl Iterator<Item = bool>) -> bool {
    match sheet {
        Sheet::Solid => false,
        Sheet::System => webkit.all(|webkit| webkit),
        Sheet::Drawn => !webkit.any(|webkit| webkit),
    }
}

pub(crate) fn pane(key: &str, corner: f32, fill: u32) -> El {
    rune::el().key(key.to_owned()).pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).radius(corner).a11y_hidden().fill(Color::srgba(fill))
}

impl State {
    /// Whether the window draws dark: the user's choice, else the system's; a space with a theme of
    /// its own shows in that theme's appearance.
    pub fn draws_dark(&self, system: bool) -> bool {
        let chosen = match self.theme {
            Theme::Light => false,
            Theme::Dark => true,
            Theme::System => self.dark.unwrap_or(system),
        };
        self.themes.dark.set(chosen);
        self.own_dark()
    }

    /// `draws_dark` apart from the paper an article is read on.
    fn own_dark(&self) -> bool {
        let chosen = self.themes.dark.get();
        self.space_theme().map_or(chosen, |pick| self.shown_with(chosen, Some(pick)).active.parsed.meta.scheme == Scheme::Dark)
    }

    /// The paper the user chose for the article shown, whose colours the window takes on. A private
    /// space and High Contrast stay as they are.
    pub fn paper(&self) -> Option<Paper> {
        self.chosen_paper().filter(|_| self.reading())
    }

    pub fn takes_paper(&self) -> bool {
        !self.shows_night() && !self.shown_with(self.themes.dark.get(), self.space_theme()).active.parsed.tokens.outlined()
    }

    /// The colour of Tarn's own paper, and of the words on it.
    pub fn own_paper(&self) -> [u32; 2] {
        let dark = self.own_dark();
        let shown = self.shown_with(dark, self.space_theme());
        let t = &shown.active.parsed.tokens;
        [Ground::Page.stops(t, !dark, shown.plain)[0].1, t.text]
    }

    /// `t` while an article is read: the sidebar and the bars are glass over its paper.
    fn on_paper(&self, t: Tokens) -> Tokens {
        if !self.reading() || t.outlined() {
            return t;
        }
        let paper = self.paper().map_or_else(|| self.own_paper()[0], Paper::fill);
        let light = theme::contrast(paper, 0xff) > theme::contrast(paper, 0xffffffff);
        let glass = theme::blend(paper, 0xffffffff, if light { 0.5 } else { 0.04 });
        let side = |c: u32| theme::blend(glass, c | 0xff, 0.15);
        let sidebar = theme::Gradient { from: side(t.sidebar.from), to: side(t.sidebar.to), ..t.sidebar };
        Tokens { page: paper, backdrop: theme::Gradient { from: paper, to: paper, ..t.backdrop }, sidebar, ..t }
    }

    /// Whether the window is drawn dark in any theme, as a private space is, so that it is told apart
    /// at once. A theme of the space's own and High Contrast stay as the user chose them.
    pub fn shows_night(&self) -> bool {
        self.current().private && self.space_theme().is_none() && !self.shown_with(self.themes.dark.get(), None).active.parsed.tokens.outlined()
    }

    /// The colour scheme sites see, which a private space and the reader's paper do not change.
    pub fn sites_see_dark(&self) -> bool {
        match self.paper() {
            Some(_) => self.own_dark(),
            None if self.shows_night() => self.themes.dark.get(),
            None => self.drawn_dark.get(),
        }
    }

    /// The appearance the window itself takes: the drawn one, unless that is the system's anyway.
    pub fn window_scheme(&self) -> ColorScheme {
        match (self.theme, self.space_theme(), self.drawn_dark.get()) {
            (Theme::System, None, _) if !self.shows_night() && self.paper().is_none() => ColorScheme::System,
            (_, _, true) => ColorScheme::Dark,
            (_, _, false) => ColorScheme::Light,
        }
    }

    fn space_theme(&self) -> Option<ThemeRef> {
        self.theme_of(self.model.current_space())
    }

    fn theme_of(&self, space: Option<&browser_core::tabs::SpaceRef>) -> Option<ThemeRef> {
        core_library::space_pick(space).filter(|_| !self.themes.safe)
    }

    /// The theme for one appearance, read once and kept until `theme_changed`.
    pub fn shown_theme(&self, dark: bool) -> Rc<Shown> {
        let pick = self.paper().map(|_| if dark { ThemeRef::DARK } else { ThemeRef::LIGHT });
        self.shown_with(dark, pick.or_else(|| self.space_theme()))
    }

    fn shown_with(&self, dark: bool, pick: Option<ThemeRef>) -> Rc<Shown> {
        let key = (scheme(dark), pick);
        if let Some((_, shown)) = self.themes.shown.borrow().iter().find(|(k, _)| *k == key) {
            return shown.clone();
        }
        let (disk, safe) = (&self.core.disk, self.themes.safe);
        let active = core_library::for_space(disk, key.1.as_ref(), safe).unwrap_or_else(|| core_library::for_scheme(disk, key.0, safe));
        let effect = core_library::search_effect(disk, &active);
        let plain = [ThemeRef::DARK, ThemeRef::LIGHT].contains(&active.id);
        let lake = core_library::draws_lake(disk, &active);
        let shown = Rc::new(Shown {
            scene: if lake { Scene::default() } else { core_library::scene(disk, &active) },
            plain,
            lake,
            effect: effect.style,
            effect_notice: effect.notice,
            active,
        });
        self.themes.shown.borrow_mut().push((key, shown.clone()));
        shown
    }

    /// The colours in use: the theme's, on the way to those of the space a swipe pulls in. Security
    /// surfaces keep to the theme of the space shown (`secured`).
    pub fn tokens(&self, dark: bool) -> Tokens {
        let own = |shown: &Shown| browser_core::prefs::accented(shown.active.parsed.tokens, &self.core.disk);
        let from = own(&self.shown_theme(dark));
        let Some((space, share)) = self.pulled_space() else { return self.on_paper(from) };
        let space = &self.model.spaces[space];
        let pick = self.theme_of(Some(space));
        let to = self.shown_with(self.themes.dark.get(), pick.clone());
        let same = if pick.is_some() { to.active.parsed.meta.scheme == scheme(dark) } else { self.themes.dark.get() == dark };
        // Between dark and light nothing on the way would read, and a private space shows as one at once.
        if !same || space.private || self.current().private {
            return from;
        }
        let key = (from, own(&to), share);
        if let Some((_, tokens)) = self.themes.blended.get().filter(|(k, _)| *k == key) {
            return tokens;
        }
        let tokens = key.0.blend(&key.1, share);
        self.themes.blended.set(Some((key, tokens)));
        tokens
    }

    /// The window's colours in the theme in use, with the user's accent.
    pub fn palette(&self, dark: bool) -> Palette {
        design::themed(&self.tokens(dark), dark)
    }

    /// Whether surfaces are Liquid Glass: the user's switch, where macOS has the material and the
    /// user has not asked it for less transparency.
    pub fn liquid(&self) -> bool {
        self.sheet_kind.get() != Sheet::Solid
    }

    /// Decides what the window's floating sheets are made of, before it draws them.
    pub fn choose_sheet(&self, reduced: bool, over_page: bool) {
        self.sheet_kind.set(Sheet::of(core_library::glass_on(&self.core.disk), core_library::system_glass(), reduced, over_page));
    }

    /// Sets the corners the window is drawn with: the design's, the theme's or the user's.
    pub fn choose_corners(&self, dark: bool) {
        let corners = if self.themes.safe { theme::Corners::Theme } else { core_library::picked_corners(&self.core.disk) };
        radius::set(corners, self.shown_theme(dark).active.parsed.tokens.radius);
    }

    fn glass_strength(&self) -> u8 {
        if self.themes.safe { floating::NORMAL } else { core_library::glass_strength(&self.core.disk) }
    }

    fn glass_tint(&self) -> Option<u32> {
        browser_core::prefs::glass_tint(&self.core.disk).filter(|_| !self.themes.safe)
    }

    fn floating(&self, dark: bool, strength: u8) -> (Tokens, Floating) {
        let t = floating::see_through(&self.tokens(dark), strength);
        let t = self.glass_tint().map_or(t, |colour| {
            let key = (t, colour, dark);
            let (mut kept, at) = (self.themes.tinted.get(), usize::from(strength == floating::NORMAL));
            let own = kept[at].filter(|(k, _)| *k == key).map_or_else(|| floating::tinted(&t, colour, !dark), |(_, own)| own);
            kept[at] = Some((key, own));
            self.themes.tinted.set(kept);
            own
        });
        (t, Floating::of(&t, !dark, true))
    }

    /// `palette` for what sits on a `glass` sheet whose shorter side is `side`; `raised` is its
    /// selected tab.
    pub fn sheet_palette(&self, side: f32, dark: bool) -> Palette {
        let p = self.palette(dark);
        if !self.liquid() {
            return p;
        }
        let f = self.sheet(side, dark);
        let raised = self.tab_look(side, dark).fill;
        let quiet = Color::srgba(f.quiet(self.floating(dark, self.glass_strength()).0.muted, self.pages(side, dark), design::packed(p.hover)));
        Palette { ink: Color::srgba(f.text), ink_muted: Color::srgba(f.muted), ink_faint: Color::srgba(f.label), ink_quiet: quiet, raised, ..p }
    }

    /// `sheet_palette` for the sidebar. While it is docked, its selected tab has the one colour that
    /// the address field above it shows over the page beside them, as the glass under the two shows
    /// different parts of the page.
    pub fn sidebar_palette(&self, docked: bool, dark: bool) -> Palette {
        let p = self.sheet_palette(self.sidebar_width, dark);
        let edge = self.page_beside().filter(|_| docked).and_then(|key| self.pages.get(&key)?.edge);
        Palette { raised: edge.and_then(|edge| self.tab_beside(edge, dark)).unwrap_or(p.raised), ..p }
    }

    fn tab_beside(&self, edge: u32, dark: bool) -> Option<Color> {
        let side = self.sidebar_width;
        let (glass, sheet) = (self.tab_glass(side, dark, self.shown_connection())?, self.sheet(side, dark).bar);
        let seen = if self.over_page() { floating::seen_under(edge, self.pages(side, dark))? } else { under_drawn(edge) };
        floating::tab_beside(seen, design::packed(glass.fill), sheet, &self.tab_inks(side, dark), &self.tints(dark)).map(Color::srgba)
    }

    /// The page that goes on under the sidebar, while the selected tab and the address field there are
    /// glass over it.
    pub fn page_beside(&self) -> Option<TabKey> {
        let site = self.active_tab().is_some_and(|t| t.connection != Connection::Unknown);
        let glass = if cfg!(target_os = "macos") { self.over_page() } else { self.liquid() };
        if !site || !glass || self.page_replaced() || !crate::views::toolbar_in_sidebar(self) {
            return None;
        }
        let alone = crate::split::shown(self).is_none();
        self.on_screen().into_iter().find(|key| alone || crate::split::is_flush(self, *key)).filter(|key| !self.stands_in(*key))
    }

    /// The start page's search field: its glass, with the selected tab's pane in it, and the colours
    /// on it. It may hide more of what is under it than other sheets so that its hint stays softer
    /// than what is typed.
    pub fn search_glass(&self, el: El, dark: bool) -> (El, Palette) {
        let side = size::SEARCH;
        let under = if self.shows_lake() { floating::lake_shore(&self.shown_theme(dark).active.parsed.tokens, !dark) } else { self.pages(side, dark).to_vec() };
        let mut p = self.sheet_palette(side, dark);
        let bar = if self.liquid() {
            let (bar, hint) = self.search_bar(&under, dark);
            p.ink_quiet = Color::srgba(hint);
            bar
        } else {
            0
        };
        // A tight shadow in place of a sheet's wide one, which would blur the backdrop at the field's edge.
        let el = el.radius(radius::SEARCH).shadow(2.0, 8.0, p.lift).shadow_outside();
        let edge = self.outline(dark).or((!dark).then_some(p.shadow));
        (self.glass_of(None, el, bar, radius::SEARCH, dark, edge), p)
    }

    /// The see-through colour of that field over any of `under`, and its hint's: soft while the field
    /// stays glass, else as much stronger as it takes to read.
    fn search_bar(&self, under: &[u32], dark: bool) -> (u32, u32) {
        let (side, hover) = (size::SEARCH, design::packed(self.palette(dark).hover));
        let (sheet, soft) = (self.sheet(side, dark), self.floating(dark, self.glass_strength()).0.muted);
        let bar = self.tab_glass(side, dark, Connection::Secure).map_or(sheet.bar, |tab| floating::stacked(design::packed(tab.fill), sheet.bar));
        let wanted = Floating { bar, ..sheet }.for_quiet(soft, under, hover).bar;
        let bar = bar & !0xff | (wanted & 0xff).min((bar & 0xff).max(SEARCH_HIDES));
        (bar, Floating { bar, ..sheet }.quiet(soft, under, hover))
    }

    /// Makes `el` a sheet that floats over the window: Liquid Glass, or the same shape in the
    /// theme's opaque colour. `side` is the least its shorter side can be. One that has a `blur`, by a
    /// name of its own, lies on the system's too, as glass that thin leaves a page's letters to be read.
    pub fn glass(&self, blur: Option<&str>, el: El, side: f32, corner: f32, dark: bool) -> El {
        let bar = if self.liquid() { self.sheet(side, dark).bar } else { 0 };
        self.glass_of(blur, self.sheet_shape(el, corner, dark), bar, corner, dark, self.outline(dark))
    }

    /// `glass` for a sheet that travels, which is opaque on its way: the system's views under it run
    /// a frame ahead of what this shell draws.
    pub fn moving_glass(&self, name: &str, el: El, side: f32, corner: f32, dark: bool, cover: Cover) -> El {
        let system = self.sheet_kind.get() == Sheet::System;
        let el = if system && cover == Cover::Alone { self.sheet_shape(el, corner, dark) } else { self.glass(Some(name), el, side, corner, dark) };
        if !system {
            return el;
        }
        let shut = pane("glass-cover", corner, self.glass_now(side, dark));
        let shut = match self.outline(dark) {
            Some(edge) => shut.border(1.0, edge),
            None if dark => design::dark_rim(shut),
            None => shut,
        };
        let shut = shut.transition(Transition::none());
        el.child(match cover {
            Cover::Open => shut.opacity(0.0).motion(design::motion::EXIT),
            Cover::Closing | Cover::Alone => shut.motion(design::motion::INSTANT),
        })
    }

    /// The colour a sheet has over the page shown, in one opaque colour.
    fn glass_now(&self, side: f32, dark: bool) -> u32 {
        let colour = |key| self.pages.get(&key).and_then(crate::web::Page::colour);
        let page = match self.shown_peek() {
            Some(peek) if self.peek_grows() || self.page_covered(peek.key) => Some(design::packed(self.palette(dark).card)),
            Some(peek) => colour(peek.key),
            None => self.model.active.and_then(colour),
        };
        let page = page.unwrap_or(0xffffffff);
        // As under a tall sheet, which the system's glass dims a dark theme's page more for.
        theme::over(self.sheet(side, dark).bar, floating::page_under(page, self.pages(self.sidebar_width, dark)))
    }

    /// `colour` for a small mark on the sidebar: as it is where it stands out on every page's glass
    /// or on the window's own ground, else as much darker or lighter as that takes.
    pub fn mark_ink(&self, colour: Color, dark: bool) -> Color {
        let ground = [design::packed(self.palette(dark).backdrop)];
        let pages = if self.over_page() { self.pages(self.sidebar_width, dark) } else { &ground };
        self.stands_out(colour, self.sidebar_width, pages, 3.0, dark)
    }

    /// `colour` for words on a `glass` sheet whose shorter side is `side`, as much darker or lighter as
    /// they need to read over every page.
    pub fn sheet_ink(&self, colour: Color, side: f32, dark: bool) -> Color {
        self.stands_out(colour, side, self.pages(side, dark), 4.5, dark)
    }

    fn least_contrast(&self, ink: Color, side: f32, pages: &[u32], dark: bool) -> f32 {
        let bar = self.sheet(side, dark).bar;
        pages.iter().map(|page| theme::contrast(design::packed(ink), theme::over(bar, *page))).fold(f32::MAX, f32::min)
    }

    #[cfg(test)]
    pub fn reads_on_sheet(&self, ink: Color, side: f32, dark: bool) -> bool {
        self.least_contrast(ink, side, self.pages(side, dark), dark) >= 4.5
    }

    fn stands_out(&self, colour: Color, side: f32, pages: &[u32], least: f32, dark: bool) -> Color {
        let clear = |c: &Color| self.least_contrast(*c, side, pages, dark) >= least;
        let end = if dark { Color::WHITE } else { Color::BLACK };
        (0..=10).map(|n| design::mixed(colour, end, n as f32 / 10.0)).find(clear).unwrap_or(end)
    }

    fn sheet_shape(&self, el: El, corner: f32, dark: bool) -> El {
        self.sheet_shadow(el, corner, dark).clip_rounded(corner)
    }

    /// The shadow of a glass sheet of the shape of `el`, which lies under it: a sheet clips its own.
    pub fn sheet_shadow(&self, el: El, corner: f32, dark: bool) -> El {
        let p = self.palette(dark);
        el.radius(corner).shadow(10.0, 30.0, p.shadow.alpha(p.shadow.a * 0.7)).shadow_outside()
    }

    /// The edge of a sheet in a theme that promises outlines, such as High Contrast.
    fn outline(&self, dark: bool) -> Option<Color> {
        self.outlined(dark).then(|| self.palette(dark).card_edge)
    }

    pub fn outlined(&self, dark: bool) -> bool {
        self.shown_theme(dark).active.parsed.tokens.outlined()
    }

    /// `glass` whose see-through colour is `bar`, with `outline` in place of the light on its edge.
    fn glass_of(&self, blur: Option<&str>, el: El, bar: u32, corner: f32, dark: bool, outline: Option<Color>) -> El {
        let p = self.palette(dark);
        // The system's glass lies under what this shell draws, so it cannot blur that.
        let drawn = rune::BackdropBlur::new(SHEET_BLUR).saturate(SHEET_SATURATION);
        let tint = |fill: u32| pane("glass-tint", corner, fill).backdrop_blur(drawn).transition(Transition::none());
        match self.sheet_kind.get() {
            Sheet::Solid => {
                let whole = pane("glass-solid", corner, design::packed(p.backdrop)).transition(Transition::none());
                el.child(whole.border(if outline.is_some() { 1.0 } else { 0.5 }, p.card_edge))
            }
            Sheet::System => {
                let tint = match outline {
                    Some(edge) => tint(bar).border(1.0, edge),
                    None if dark => design::dark_rim(tint(bar)),
                    None => tint(bar),
                };
                let glass = |el: El| el.system_material(rune::SystemMaterial::Glass);
                let el = match blur {
                    Some(name) => el.child(self.blur(name, corner)).child(glass(pane("glass", corner, 0).transition(Transition::none()))),
                    None => glass(el),
                };
                el.child(tint)
            }
            Sheet::Drawn => {
                let lens = design::Lens::of(dark, false);
                el.child(match outline {
                    Some(edge) => tint(bar).border(1.0, edge),
                    None if dark => tint(bar).border_gradient(design::EDGE, lens.top, lens.edge),
                    // A light edge would be lost on a light ground.
                    None => tint(bar).border(0.5, p.card_edge),
                })
            }
        }
    }

    fn blur(&self, name: &str, corner: f32) -> El {
        let mut blurs = self.blurs.borrow_mut();
        let slot = blurs.entry(name.to_owned()).or_insert_with(|| {
            let slot = rune::NativeView::new();
            if let Some(host) = crate::native::Host::from_window(&slot) {
                host.blur_beneath();
            }
            slot
        });
        pane("glass-blur", corner, 0).inert().transition(Transition::none()).native_view_under(slot)
    }

    /// The colours on a glass sheet; `bar` is the see-through one it lays over what is under it.
    fn sheet(&self, side: f32, dark: bool) -> Floating {
        self.sheet_at(side, dark, self.glass_strength())
    }

    /// `sheet_of`, kept by all it is made from, as every frame asks for the same few many times.
    fn sheet_at(&self, side: f32, dark: bool, strength: u8) -> Floating {
        let clear = core_library::LIQUID_CLEAR.on(&self.core.disk);
        let key = (self.tokens(dark), self.glass_tint(), side.to_bits(), (dark, strength, clear), self.sheet_kind.get(), self.themes.macos);
        if let Some((_, sheet)) = self.themes.sheets.borrow().iter().find(|(k, _)| *k == key) {
            return *sheet;
        }
        let sheet = self.sheet_of(side, dark, strength, clear);
        let mut kept = self.themes.sheets.borrow_mut();
        if kept.len() == SHEETS {
            kept.pop_front();
        }
        kept.push_back((key, sheet));
        sheet
    }

    fn sheet_of(&self, side: f32, dark: bool, strength: u8, clear: bool) -> Floating {
        let f = self.floating(dark, strength).1;
        if !self.over_page() || f.bar & 0xff == 0xff {
            return f;
        }
        // The grey in a dark theme's colour would wash out the page's own, which the system's glass
        // has greyed already.
        let grey = [24, 16, 8].map(|n| f.bar >> n & 0xff).into_iter().min().unwrap_or(0);
        let grey = grey * u32::from(strength.min(floating::NORMAL)) / u32::from(floating::NORMAL);
        let bar = if dark && !self.reading() { f.bar - grey * 0x0101_0100 } else { f.bar };
        let least = if clear { CLEAR } else { FROSTED }[usize::from(dark)];
        let panes = [false, true].map(|raised| design::packed(design::Lens::of(dark, raised).fill));
        let design = bar & !0xff | least.min(bar & 0xff);
        let (sheet, pages, tints) = (floating::at_strength(bar, design, strength), self.pages(side, dark), self.tints(dark));
        match self.glass_tint() {
            Some(colour) => f.on_tinted_sheet(sheet, design, colour, pages, &panes, &tints),
            None => f.on_sheet(sheet, pages, &panes, &tints),
        }
    }

    /// What a sheet can have under it.
    fn pages(&self, side: f32, dark: bool) -> &'static [u32] {
        if self.over_page() { floating::under_sheet(!dark, self.themes.macos, side) } else { &floating::ANY_PAGE }
    }

    /// The hover and pressed fills on glass, the theme's and Tarn's own (S29).
    fn tints(&self, dark: bool) -> [u32; 4] {
        let (p, own) = (self.palette(dark), design::palette(dark));
        [p.hover, p.press, own.hover, own.press].map(design::packed)
    }

    /// What the address field says about the page shown.
    fn shown_connection(&self) -> Connection {
        self.active_tab().map_or(Connection::Secure, |t| t.connection)
    }

    /// The selected tab on glass, and the address field of a page with this `connection`: one pane, so
    /// the two never differ. The core makes it as opaque as the words on both need, Tarn's own (S29)
    /// included. `None` where they cannot be read.
    fn tab_glass(&self, side: f32, dark: bool, connection: Connection) -> Option<design::Lens> {
        let lens = design::Lens::of(dark, true);
        let sheet = self.sheet(side, dark).bar;
        let (inks, tints) = (self.tab_inks(side, dark), self.tints(dark));
        let fill = floating::address_pane(connection, design::packed(lens.fill), sheet, self.pages(side, dark), &inks, &tints)?;
        Some(design::Lens { fill: Color::srgba(fill), ..lens })
    }

    /// What is written on the selected tab and in the address field.
    fn tab_inks(&self, side: f32, dark: bool) -> Vec<u32> {
        let lockdown = (self.shield() == shield::ShieldLevel::Lockdown).then(|| design::packed(design::palette(dark).danger));
        [Self::address_ink(dark).text, self.sheet(side, dark).text].into_iter().chain(lockdown).collect()
    }

    /// The selected tab in a sheet: `tab_glass`, or the opaque pane of the address field while that
    /// is opaque, so the two never differ whatever page is under the sheet.
    fn tab_look(&self, side: f32, dark: bool) -> design::Lens {
        self.tab_glass(side, dark, self.shown_connection())
            .or_else(|| self.opaque_tab(side, dark))
            .or_else(|| self.tab_glass(side, dark, Connection::Secure))
            .unwrap_or_else(|| self.opaque_pane(side, dark))
    }

    /// `tab_glass` in one opaque colour where it cannot be glass, which only the theme and the
    /// scheme decide: that of the glass at its normal strength, as at another the sheet around it
    /// could come out the same.
    fn opaque_pane(&self, side: f32, dark: bool) -> design::Lens {
        let (p, own, sheet) = (design::palette(dark), Self::address_ink(dark), self.sheet(side, dark));
        let lens = design::Lens::of(dark, true);
        let inks = [own.text, sheet.text, design::packed(p.ink), design::packed(p.not_secure), design::packed(p.danger)];
        let bar = self.sheet_at(side, dark, floating::NORMAL).bar;
        let fill = floating::plain_pane(design::packed(lens.fill), bar, own.bar, !dark, &inks, &[p.hover, p.press].map(design::packed));
        design::Lens { fill: Color::srgba(fill), ..lens }
    }

    /// The address field's opaque fill for the selected tab, where the theme's own text reads on it.
    fn opaque_tab(&self, side: f32, dark: bool) -> Option<design::Lens> {
        let (fill, text) = if self.liquid() {
            (self.opaque_pane(side, dark).fill, self.sheet(side, dark).text)
        } else {
            (self.address_solid(rune::el(), dark).1.raised, design::packed(self.palette(dark).ink))
        };
        let reads = theme::contrast(text, design::packed(fill)) >= 4.5;
        reads.then(|| design::Lens { fill, ..design::Lens::of(dark, true) })
    }

    fn address_ink(dark: bool) -> Floating {
        Floating::of(if dark { &Tokens::DARK } else { &Tokens::LIGHT }, !dark, true)
    }

    /// The address field and the colours of what is on it, which no theme reaches (S29): the
    /// selected tab's glass for a page with a site, on the sheet whose shorter side is `aside` or on one of
    /// its own, else the same pane in one opaque colour.
    pub fn address_look(&self, name: &str, el: El, connection: Connection, aside: Option<f32>, dark: bool) -> (El, Palette) {
        self.address_shape(name, el, connection, aside, dark, if self.liquid() { radius::CONTROL } else { radius::row() })
    }

    /// `address_look` with corners of its own.
    pub fn address_shape(&self, name: &str, el: El, connection: Connection, aside: Option<f32>, dark: bool, corner: f32) -> (El, Palette) {
        let el = el.radius(corner);
        // A pane is whole in its first frame, while a fill of the field's own would spring in from what was before it.
        let shown = |name| pane(name, corner, 0).transition(Transition::none());
        let edged = |el: El| if self.outlined(dark) { el.border(OUTLINE, design::palette(dark).ink_muted) } else { el };
        if !self.liquid() {
            let (cover, p) = self.address_solid(shown("address-cover"), dark);
            return (el.child(edged(cover.radius(corner))), p);
        }
        let side = aside.unwrap_or(size::FIELD);
        let lens = self.tab_glass(side, dark, connection).unwrap_or_else(|| self.opaque_pane(side, dark));
        let own = Self::address_ink(dark);
        let reads = |ink: u32| floating::tab_pane(design::packed(lens.fill), self.sheet(side, dark).bar, self.pages(side, dark), &[ink], &self.tints(dark));
        let muted = Color::srgba(floating::strengthened(own.muted, own.text, |ink| reads(ink) == Some(design::packed(lens.fill))));
        let p = Palette { ink: Color::srgba(own.text), ink_muted: muted, ink_faint: muted, raised: lens.fill, ..design::palette(dark) };
        let el = match aside {
            Some(_) => el,
            None => self.glass_of(Some(name), self.sheet_shape(el, corner, dark), self.sheet(side, dark).bar, corner, dark, None),
        };
        (el.child(edged(lens.set(shown(if lens.fill.a == 1.0 { "address-cover" } else { "address-pane" })))), p)
    }

    /// Whether glass has a page under it that the system blurs.
    pub fn over_page(&self) -> bool {
        self.sheet_kind.get() == Sheet::System
    }

    /// The address field without glass.
    fn address_solid(&self, el: El, dark: bool) -> (El, Palette) {
        let mut p = design::palette(dark);
        let shown = self.shown_theme(dark);
        let slot: fn(&Tokens) -> u32 =
            if dark { |t| design::packed(design::themed(t, true).raised) } else { |t| design::packed(design::themed(t, false).raised) };
        p.raised = Color::srgba(slot(if dark { &Tokens::DARK } else { &Tokens::LIGHT }));
        if !shown.plain {
            p.raised = secure_fill(&shown.active.parsed.tokens, dark, slot, p.raised);
        }
        p.ink_faint = p.ink_muted;
        (design::raised(el, &p), p)
    }

    /// A lens in a sheet with the colours of `sheet_palette`: the search field, a tile, the selected
    /// tab (`raised`).
    pub fn lens(&self, el: El, raised: bool, p: &Palette) -> El {
        if self.liquid() {
            let dark = self.drawn_dark.get();
            let lens = design::Lens::of(dark, raised);
            return if raised { design::Lens { fill: p.raised, ..lens } } else { lens }.set(el);
        }
        if !raised {
            return el.fill(p.tile);
        }
        let fill = self.opaque_tab(size::FIELD, self.drawn_dark.get()).map_or(p.raised, |tab| tab.fill);
        design::raised(el, &Palette { raised: fill, ..*p })
    }

    /// The selected tab's pane, which every tab has under its content so that the selection moves softly
    /// between them. Glass and a solid fill are two panes: the one gives way to the other in one frame,
    /// as in the address field.
    pub fn tab_pane(&self, on: bool, p: &Palette) -> El {
        let name = if self.liquid() && self.shown_connection() == Connection::Secure { "tab-glass" } else { "tab-solid" };
        let pane = pane(name, radius::row(), 0).transition(Transition::none());
        if !on {
            return pane;
        }
        let pane = self.lens(pane, true, p);
        match self.outline(self.drawn_dark.get()) {
            Some(edge) => pane.border(OUTLINE, edge),
            None => pane,
        }
    }

    /// The colours of security UI (S29): Tarn's own for the appearance, which no theme, space or
    /// accent reaches, on the theme's fill where `browser_core::theme` finds it safe. Its cards have
    /// `card_edge` around them, the stronger of two of Tarn's own where the theme promises outlines.
    pub fn secure_palette(&self) -> Palette {
        self.secure_palette_in(self.drawn_dark.get())
    }

    pub fn secure_palette_in(&self, dark: bool) -> Palette {
        self.secured(dark, |t| t.surface, |p| p.float)
    }

    /// Whether all of the pages on screen lies under a blur where the site card is glass: the system's
    /// under a page of WebKit's, this shell's own over a page it draws.
    fn blurs_pages(&self) -> bool {
        blurs_all(self.sheet_kind.get(), self.on_screen().into_iter().map(|key| crate::split::is_webkit(self, key)))
    }

    /// The colours of a surface over a page with this `connection`: glass where `decides` allows it and
    /// `blur`, one view for each surface, blurs WebKit's pages under it, else `secure_palette`.
    fn look_over(&self, connection: Connection, decides: Decides, blur: &RefCell<Option<rune::NativeView>>) -> SiteLook {
        let dark = self.drawn_dark.get();
        let opaque = self.secure_palette();
        let glass = SiteLook::glass(opaque, dark);
        let shown = self.shown_theme(dark);
        let (less_transparency, more_contrast) = self.themes.asked.get();
        let own = opaque.float == design::palette(dark).float;
        let card = floating::SiteCard {
            light: !dark,
            connection,
            opaque: design::packed(opaque.float),
            tint: if own { floating::SITE_GLASS[usize::from(dark)] } else { design::packed(opaque.float) },
            blurred: self.blurs_pages(),
            less_transparency,
            more_contrast,
            solid: !self.liquid() || shown.active.parsed.tokens.glass == 0,
        };
        let fill = glass.pane(card, decides);
        // The system's blur is made last, as only a surface that is glass needs it.
        if fill & 0xff == 0xff || self.sheet_kind.get() == Sheet::System && !blurs_widely(blur) {
            return SiteLook::opaque(opaque);
        }
        SiteLook { p: Palette { float: Color::srgba(fill), ..glass.p }, ..glass }
    }

    /// The site card for a page with this `connection`: glass where `floating::site_card_pane` finds
    /// that every page leaves all on it readable, else `secure_palette`.
    pub fn site_look(&self, connection: Connection) -> SiteLook {
        if self.asks_in_site_card() {
            return SiteLook::opaque(self.secure_palette());
        }
        self.look_over(connection, floating::site_card_pane, &self.safety.card_view)
    }

    /// The bar of `slim` as `site_look`, glass where `floating::slim_notice_pane` lets it be: over the
    /// page itself, not over one of Tarn's own in its place, nor under a link preview, whose page
    /// would lie under the blur. The system blurs only the page under the whole window for it.
    pub fn slim_look(&self, slim: Slim) -> SiteLook {
        let page = self.active_tab().filter(|_| self.slim_shows(slim) && !self.shows_load_error() && !self.covered_by_page());
        let stopped = self.tab_safety().is_some_and(|t| t.stopped.is_some());
        let beneath = !self.over_page() || crate::views::page_beneath(self) == self.model.active;
        match page.filter(|_| !stopped && beneath && self.shown_peek().is_none()) {
            Some(tab) => self.look_over(tab.connection, floating::slim_notice_pane, &self.slim(slim).view),
            None => SiteLook::opaque(self.secure_palette()),
        }
    }

    /// Makes `el`, laid out at `rect`, the site card's surface, whose glass lies under an opaque cover
    /// until it stands there. `site_blur_pane` goes beside it.
    pub fn site_surface(&self, el: El, look: &SiteLook, rect: Option<[f32; 4]>) -> El {
        if !look.glass {
            self.safety.card_stands.set(None);
        }
        self.surface(el, look, self.site_card_stands(rect))
    }

    /// `el` in the glass of `look` where it `stands`, else in the opaque fill of security surfaces.
    pub fn surface(&self, el: El, look: &SiteLook, stands: bool) -> El {
        let (p, corner) = (&look.p, radius::float());
        let el = el.radius(corner).shadow(10.0, 32.0, p.shadow);
        let cover = pane("glass-cover", corner, design::packed(self.secure_palette().float)).border(1.0, p.card_edge).transition(Transition::none());
        if !look.glass {
            // A fill of the card's own would spring in from nothing once the glass has gone.
            return el.child(cover.opacity_motion(rune::Anim::INSTANT));
        }
        // Rune draws a blur of at most 156 pixels. Blurs in a row add up by their squares, and they are
        // needed over WebKit's pages too, for what the shell draws under the card.
        let part = rune::BackdropBlur::new(SITE_BLUR / (SITE_BLURS as f32).sqrt());
        let blurs = (1..SITE_BLURS).map(|n| pane(&format!("glass-blur-{n}"), corner, 0).backdrop_blur(part).transition(Transition::none()));
        let tint = pane("glass-tint", corner, design::packed(p.float)).border(1.0, p.card_edge).transition(Transition::none());
        let el = el.children(blurs).child(tint.backdrop_blur(part.saturate(SHEET_SATURATION)));
        el.child(if stands { cover.opacity(0.0).opacity_motion(design::motion::EXIT) } else { cover.opacity_motion(rune::Anim::INSTANT) })
    }

    /// The blur of WebKit's pages under the site card.
    pub fn site_blur_pane(&self) -> Option<El> {
        blur_pane("site-blur", self.safety.card_blur?, &self.safety.card_view)
    }

    /// `secure_palette` for the address field and the chips beside it.
    pub fn chip_palette(&self) -> Palette {
        self.secured(self.drawn_dark.get(), |t| t.panel_nav, |p| p.card)
    }

    fn secured(&self, dark: bool, slot: fn(&Tokens) -> u32, own: fn(&Palette) -> Color) -> Palette {
        let shown = self.shown_theme(dark);
        let mut p = design::palette(dark);
        if !shown.plain {
            p.float = secure_fill(&shown.active.parsed.tokens, dark, slot, own(&p));
        }
        p.card_edge = if self.outlined(dark) { p.ink_muted } else { p.line };
        p
    }

    /// What a page Tarn shows in a site's place is drawn on.
    pub fn secure_ground(&self) -> Color {
        let p = self.secure_palette();
        if self.shown_theme(self.drawn_dark.get()).plain { p.card } else { p.float }
    }

    /// Reads the themes again and hands the profiles their website styles, after a choice, a theme
    /// or a file of one changed.
    pub fn theme_changed(&mut self) {
        self.themes.shown.take();
        self.themes.styled.set(None);
        self.themes.pane.cards.take();
        self.themes.pane.pictures.take();
        self.follow_theme();
    }

    /// The website styles of the theme shown, for every open profile; a page takes them as it loads.
    /// A space's own theme changes the shell only.
    pub fn follow_theme(&mut self) {
        let dark = self.themes.dark.get();
        if self.themes.styled.replace(Some(dark)) == Some(dark) {
            return;
        }
        let active = core_library::for_scheme(&self.core.disk, scheme(dark), self.themes.safe);
        PAGES.set(Some((active, self.themes.safe)));
        for (&(private, profile), rt) in self.core.profiles.borrow().iter() {
            crate::web::apply_styles(&self.core, private, profile, rt);
        }
    }
}

thread_local! {
    /// The theme whose website styles pages get, and whether safe mode keeps them off.
    static PAGES: RefCell<Option<(Active, bool)>> = const { RefCell::new(None) };
}

/// The website sheets of the theme in use for one profile, which go ahead of the user's own.
pub fn page_sheets(disk: &store::Store, private: bool, profile: store::Id) -> Vec<(String, String)> {
    PAGES.with_borrow(|theme| theme.as_ref().map(|(active, safe)| core_library::profile_sheets(disk, active, *safe, private, profile)).unwrap_or_default())
}

/// The theme's fill for a security surface, or `own`. The core judges it for the fixed colours every
/// client shares; this shell's own fixed colours have to pass the same test on it.
fn secure_fill(tokens: &Tokens, dark: bool, slot: fn(&Tokens) -> u32, own: Color) -> Color {
    let (fill, p) = (slot(tokens), design::palette(dark));
    let inks = [p.ink, p.ink_muted, p.ink_faint, p.accent, p.danger].map(design::packed);
    let tints = [p.hover, p.press, p.tile].map(design::packed);
    let tarns = slot(if dark { &Tokens::DARK } else { &Tokens::LIGHT });
    let safe = fill != tarns && theme::secure_fill(tokens, !dark, slot) == fill && theme::keeps_readable(fill, tarns, &inks, &tints);
    if safe { Color::srgba(fill) } else { own }
}

impl State {
    /// The accent of the theme itself, for the first swatch.
    pub fn theme_accent(&self, dark: bool) -> Color {
        let shown = self.shown_theme(dark);
        Color::srgba(shown.active.parsed.tokens.accent_text())
    }
}

impl State {
    /// A look for the headless `--snap` scenes.
    pub fn demo_look(&mut self, theme: &'static str, light: bool) {
        self.demo_tabs();
        let scheme = if light { Scheme::Light } else { Scheme::Dark };
        core_library::choose(&self.core.disk, ThemeRef::BuiltIn(theme), scheme).ok();
        self.theme = if light { Theme::Light } else { Theme::Dark };
        self.theme_changed();
    }

    /// The start page with a backdrop and a search bar effect of the core's own.
    pub fn demo_backdrop(&mut self, backdrop: &str, effect: &str) {
        self.demo_look("lake", false);
        self.model.active = None;
        let effect = browser_core::effects::RETIRED.iter().find(|(name, _)| *name == effect);
        if let Some((_, css)) = effect {
            core_library::add_effect(&self.core.disk, css, crate::state::now()).ok();
        }
        if !backdrop.is_empty() {
            core_library::add_backdrop(&self.core.disk, backdrop, crate::state::now()).ok();
        }
        self.theme_changed();
        self.sync();
        self.focus_start();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::tests::fresh;

    const MINE: &str = "@tarn-theme { name: \"Mine\"; scheme: dark; }\n:root { --tarn-page: #102030; --tarn-surface: #18283a; --tarn-panel-nav: #172739; }";
    const HOSTILE: &str = "@tarn-theme { name: \"Hostile\"; scheme: dark; }\n:root { --tarn-page: #ffb340; --tarn-surface: #ffb340; --tarn-panel-nav: #ff9a92; --tarn-text: #000000; }";

    const WIDE: f32 = 240.0;

    fn dark(css: &str) -> State {
        let mut s = fresh();
        s.theme = Theme::Dark;
        s.drawn_dark.set(true);
        if !css.is_empty() {
            s.add_css(library::Kind::Theme, Ok(css.into()));
            assert!(s.themes.pane.message.as_ref().is_some_and(|(error, _)| !error));
        }
        s
    }

    #[test]
    fn no_blur_counts_for_a_page_it_does_not_reach() {
        let blurs = |sheet, pages: &[bool]| blurs_all(sheet, pages.iter().copied());
        assert!(blurs(Sheet::System, &[true, true]) && blurs(Sheet::Drawn, &[false, false]));
        for split in [[true, false], [false, true]] {
            assert!(![Sheet::Solid, Sheet::System, Sheet::Drawn].into_iter().any(|sheet| blurs(sheet, &split)), "{split:?}");
        }
    }

    #[test]
    fn pasted_text_without_a_theme_changes_nothing_and_says_so() {
        let mut s = fresh();
        let matched = theme::Selection::load(&s.core.disk);
        s.add_css(library::Kind::Theme, Ok("Buy milk".into()));
        assert!(s.themes.pane.message.as_ref().is_some_and(|(error, words)| *error && words.contains("no theme")));
        assert!(s.core.disk.themes().unwrap().is_empty() && theme::Selection::load(&s.core.disk) == matched);
    }

    #[test]
    fn a_private_space_is_dark_and_sites_do_not_notice() {
        let mut s = fresh();
        s.theme = Theme::Light;
        s.private_space();
        let dark = |s: &State| s.draws_dark(false) || s.shows_night();
        assert!(dark(&s) && !s.draws_dark(false));
        s.drawn_dark.set(true);
        assert!(!s.sites_see_dark() && s.window_scheme() == ColorScheme::Dark);
        s.theme = Theme::System;
        assert!(!s.draws_dark(false) && s.window_scheme() == ColorScheme::Dark);
        s.open_burner();
        assert!(s.shows_night() && !s.sites_see_dark(), "a burner too");
        let mut s = fresh();
        s.demo_look("high-contrast", false);
        s.private_space();
        assert!(s.current().private && s.draws_dark(false) && s.outlined(true) && !s.shows_night(), "High Contrast stays as chosen");
    }

    #[test]
    fn tarns_own_theme_is_this_shells_design_and_another_recolours_it() {
        let s = dark("");
        assert_eq!(s.palette(true).card, design::palette(true).card);
        let s = dark(MINE);
        assert_eq!(design::packed(s.palette(true).card), 0x102030ff);
        assert_eq!(s.palette(false).card, design::palette(false).card, "the light appearance keeps its own theme");
    }

    #[test]
    fn a_themes_card_shows_its_lake_and_high_contrast_none() {
        use crate::settings::small::Behind;
        let mut s = fresh();
        let lake =
            |s: &State, id| s.theme_cards().iter().find(|c| c.id == ThemeRef::BuiltIn(id)).map(|c| matches!(s.theme_picture(c, 138.0, 86.0), Behind::Lake(_)));
        assert_eq!(lake(&s, "lake"), Some(false), "the backdrop is the theme's own until the lake is chosen");
        s.save_look(|disk| core_library::set_backdrop_choice(disk, core_library::BackdropChoice::Lake));
        for _ in 0..2 {
            assert_eq!(["lake", "lake-light", "high-contrast"].map(|id| lake(&s, id)), [Some(true), Some(true), Some(false)]);
        }
    }

    #[test]
    fn security_surfaces_take_only_a_theme_fill_their_own_colours_read_on() {
        let own = design::palette(true);
        let s = dark(MINE);
        let p = s.secure_palette();
        assert_eq!(design::packed(p.float), 0x18283aff);
        assert_eq!(design::packed(s.chip_palette().float), 0x172739ff);
        assert_eq!(
            [p.ink, p.ink_muted, p.accent, p.danger, p.hover, p.press, p.line],
            [own.ink, own.ink_muted, own.accent, own.danger, own.hover, own.press, own.line]
        );
        assert_eq!(p.card_edge, own.line);
        let mut s = fresh();
        s.demo_look("high-contrast", false);
        s.drawn_dark.set(true);
        let p = s.secure_palette();
        assert_eq!((p.card_edge, p.line), (own.ink_muted, own.line), "a clear edge, but one of Tarn's own");
        assert!(theme::contrast(design::packed(p.card_edge), design::packed(p.float)) >= 4.5);
        assert_eq!(s.outline(true), Some(s.palette(true).card_edge));
        let s = dark(HOSTILE);
        assert_eq!((s.secure_palette().float, s.chip_palette().float), (own.float, own.card), "a warning would vanish on its own colour");
    }

    #[test]
    fn a_theme_can_only_make_the_edge_of_security_surfaces_stronger() {
        let sheet = |vars: &str| format!("@tarn-theme {{ name: \"Mine\"; scheme: dark; }}\n:root {{ {vars} }}");
        let vars = ["--tarn-ring: #ffffff;", "--tarn-ring: #ff0000; --tarn-separator: #ff0000;", "--tarn-ring: #00000000; --tarn-separator: #00000000;"];
        let mut every: Vec<(State, bool)> = [MINE.to_owned(), HOSTILE.to_owned()].into_iter().chain(vars.map(sheet)).map(|css| (dark(&css), true)).collect();
        for (theme, css) in &theme::BUILT_IN {
            let on = theme::parse(css, theme::Source::BuiltIn).unwrap().meta.scheme == Scheme::Dark;
            let mut s = fresh();
            s.demo_look(theme, !on);
            s.drawn_dark.set(on);
            every.push((s, on));
        }
        let mut stronger = 0;
        for (s, on) in &every {
            let own = design::palette(*on);
            for p in [s.secure_palette(), s.chip_palette()] {
                assert!([own.line, own.ink_muted].contains(&p.card_edge), "{} is none of Tarn's own edges", p.card_edge.hex());
                let fill = design::packed(p.float);
                let seen = |edge: Color| theme::contrast(theme::over(design::packed(edge), fill), fill);
                assert!(seen(p.card_edge) >= seen(own.line), "{} on {fill:08x}", p.card_edge.hex());
                stronger += usize::from(p.card_edge == own.ink_muted);
            }
        }
        assert!(stronger > 0);
    }

    #[test]
    fn the_address_field_is_glass_only_for_a_secure_page_and_else_the_selected_tab() {
        let raised = |s: &State, c| design::packed(s.address_look("field", rune::el(), c, Some(WIDE), true).1.raised);
        let theme = |sidebar: &str| dark(&format!("@tarn-theme {{ name: \"Mine\"; scheme: dark; }}\n:root {{ --tarn-sidebar: {sidebar}; }}"));
        let s = theme("#0c181a");
        assert_ne!(s.palette(true).raised, design::palette(true).raised);
        assert_eq!(raised(&s, Connection::NotSecure), design::packed(s.palette(true).raised), "one look with the selected tab");
        let own = design::packed(design::palette(true).raised);
        assert_eq!(raised(&theme("#ffb340"), Connection::NotSecure), own, "the yellow would vanish on it");
        for light in [false, true] {
            let p = design::palette(!light);
            let reads = |ink: Color, tint: Color| theme::contrast(design::packed(ink), theme::over(design::packed(tint), design::packed(p.raised))) >= 4.5;
            for ink in [p.ink, p.ink_muted] {
                assert!([Color::TRANSPARENT, p.hover, p.press].iter().all(|tint| reads(ink, *tint)), "{light}: {}", ink.hex());
            }
            // The buttons these two are on have no pressed tint.
            for ink in [p.not_secure, p.danger] {
                assert!([Color::TRANSPARENT, p.hover].iter().all(|tint| reads(ink, *tint)), "{light}: {}", ink.hex());
            }
        }
        s.sheet_kind.set(Sheet::System);
        let glass = |c| raised(&s, c) & 0xff < 0xff;
        assert_eq!([Connection::Secure, Connection::NotSecure, Connection::Unknown].map(glass), [true, false, false]);
    }

    #[test]
    fn a_spaces_mark_stands_out_and_keeps_its_colour() {
        for on in [true, false] {
            let mut s = dark("");
            s.theme = if on { Theme::Dark } else { Theme::Light };
            s.draws_dark(on);
            s.themes.macos = Some((27, 0));
            for sheet in [Sheet::Solid, Sheet::Drawn, Sheet::System] {
                s.sheet_kind.set(sheet);
                for hue in [30.0, 90.0, 150.0, 250.0, 330.0] {
                    let mark = design::packed(s.mark_ink(crate::views::space_colour(hue, on), on));
                    let parts = [24, 16, 8].map(|n| mark >> n & 0xff);
                    let spread = parts.iter().max().unwrap() - parts.iter().min().unwrap();
                    assert!(spread >= 0x30, "{mark:08x} for {hue}, dark {on}, {sheet:?}");
                }
            }
        }
    }

    #[test]
    fn a_note_on_a_card_is_readable_in_every_theme() {
        for (theme, css) in &theme::BUILT_IN {
            let dark = theme::parse(css, theme::Source::BuiltIn).unwrap().meta.scheme == Scheme::Dark;
            let mut s = fresh();
            s.demo_look(theme, !dark);
            let p = s.palette(dark);
            let contrast = theme::contrast(design::packed(p.ink_muted), design::packed(p.float));
            assert!(contrast >= 4.5, "{theme}: {contrast:.2}");
        }
    }

    #[test]
    fn the_opaque_address_is_the_secure_glass_over_a_plain_page_in_every_theme() {
        for (theme, css) in &theme::BUILT_IN {
            let mut s = fresh();
            let light = theme::parse(css, theme::Source::BuiltIn).unwrap().meta.scheme == Scheme::Light;
            s.demo_look(theme, light);
            let on = !light;
            s.drawn_dark.set(on);
            s.themes.macos = Some((27, 0));
            for sheet in [Sheet::System, Sheet::Drawn] {
                s.sheet_kind.set(sheet);
                for side in [WIDE, size::TOP_BAR, size::FIELD] {
                    let p = s.address_look("field", rune::el(), Connection::Unknown, Some(side), on).1;
                    let fill = design::packed(p.raised);
                    assert_eq!(fill & 0xff, 0xff, "{theme}");
                    assert_eq!(p.raised, s.tab_look(side, on).fill, "{theme}: the search bar and the open tab are one");
                    if on {
                        assert!(theme::contrast(0xffffffff, fill) > 7.0, "{theme}: {fill:08x} is no dark pane");
                    } else {
                        assert!(theme::contrast(0x000000ff, fill) > 13.0, "{theme}: {fill:08x} is no light pane");
                    }
                    for ink in [p.ink, p.ink_muted, p.not_secure, p.danger, Color::srgba(s.sheet(side, on).text)] {
                        // The buttons the yellow and the red are on have no pressed tint.
                        let tints = [Some(Color::TRANSPARENT), Some(p.hover), [p.not_secure, p.danger].iter().all(|c| *c != ink).then_some(p.press)];
                        for tint in tints.into_iter().flatten() {
                            let contrast = theme::contrast(design::packed(ink), theme::over(design::packed(tint), fill));
                            assert!(contrast >= 4.5, "{theme}, {side}: {contrast:.2} of {} under {} on {fill:08x}", ink.hex(), tint.hex());
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn an_opaque_address_has_the_colour_of_the_selected_tab() {
        let bright = |scheme: &str, side: &str| format!("@tarn-theme {{ name: \"Bright {scheme}\"; scheme: {scheme}; }}\n:root {{ --tarn-sidebar: {side}; }}");
        for look in ["Tarn", "Lake", "a bright theme"] {
            let mut s = fresh();
            s.demo_tabs();
            for (scheme, lake, side) in [(Scheme::Dark, "lake", "#5a2a6e"), (Scheme::Light, "lake-light", "#ffd36b")] {
                let theme = match look {
                    "Tarn" => continue,
                    "Lake" => ThemeRef::BuiltIn(lake),
                    _ => ThemeRef::Stored(core_library::add(&s.core.disk, &bright(if scheme == Scheme::Dark { "dark" } else { "light" }, side), 1).unwrap()),
                };
                core_library::choose(&s.core.disk, theme, scheme).unwrap();
            }
            s.theme_changed();
            for on in [true, false] {
                s.drawn_dark.set(on);
                for sheet in [Sheet::Solid, Sheet::Drawn, Sheet::System] {
                    s.sheet_kind.set(sheet);
                    let field = s.address_look("field", rune::el(), Connection::Unknown, Some(WIDE), on).1;
                    let tab = s.opaque_tab(WIDE, on).expect("the theme's text reads on it").fill;
                    assert_eq!(field.raised, tab, "{look}, dark {on}");
                    if s.liquid() {
                        assert_eq!(field.raised, s.tab_look(WIDE, on).fill, "{look}, dark {on}");
                    }
                    for ink in [field.ink, field.ink_muted, field.not_secure].map(design::packed) {
                        let ground = theme::over(design::packed(field.hover), design::packed(field.raised));
                        assert!(
                            theme::contrast(ink, design::packed(field.raised)).min(theme::contrast(ink, ground)) >= 4.5,
                            "{look}, dark {on}: {ink:08x} on {ground:08x}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn without_the_systems_glass_the_address_and_the_selected_tab_are_opaque() {
        let cases = [
            ("Liquid Glass off", Sheet::of(false, true, false, true)),
            ("an older macOS", Sheet::of(true, false, false, true)),
            ("less transparency", Sheet::of(true, true, true, true)),
        ];
        let opaque = |c: Color| design::packed(c) & 0xff == 0xff;
        for (why, sheet) in cases {
            for css in ["", MINE, HOSTILE] {
                let s = dark(css);
                s.sheet_kind.set(sheet);
                for on in [true, false] {
                    for connection in [Connection::Secure, Connection::NotSecure, Connection::Unknown] {
                        let field = s.address_look("field", rune::el(), connection, Some(WIDE), on).1;
                        assert!(opaque(field.raised) && !s.liquid(), "{why}, {css}, dark {on}: {}", field.raised.hex());
                        assert_eq!(field.raised, s.address_solid(rune::el(), on).1.raised, "{why}, {css}, dark {on}");
                    }
                    assert!(opaque(s.sheet_palette(WIDE, on).raised), "{why}, {css}, dark {on}");
                }
            }
        }
        assert!(Sheet::of(true, true, false, true) == Sheet::System && Sheet::of(true, true, false, false) == Sheet::Drawn);
    }

    #[test]
    fn the_address_in_a_link_preview_reads_on_the_previews_own_bar() {
        for css in ["", MINE, HOSTILE] {
            let s = dark(css);
            for (sheet, on) in [Sheet::System, Sheet::Drawn, Sheet::Solid].into_iter().flat_map(|sheet| [(sheet, true), (sheet, false)]) {
                s.sheet_kind.set(sheet);
                let bar = design::packed(s.secure_palette_in(on).raised);
                assert_eq!(bar & 0xff, 0xff);
                for connection in [Connection::Secure, Connection::Unknown] {
                    let p = s.address_look("field", rune::el(), connection, Some(crate::peek::BAR), on).1;
                    let ground = theme::over(design::packed(p.raised), bar);
                    for ink in [p.ink, p.ink_muted].into_iter().chain((connection == Connection::Unknown).then_some(p.not_secure)) {
                        assert!(theme::contrast(design::packed(ink), ground) >= 4.5, "{css}, dark {on}: {} on {ground:08x}", ink.hex());
                    }
                }
            }
        }
    }

    #[test]
    fn a_secure_address_hides_more_of_the_page_on_a_macos_whose_glass_was_not_measured() {
        let mut s = dark("");
        s.sheet_kind.set(Sheet::System);
        let shows = |fill: u32| 1.0 - (fill & 0xff) as f32 / 255.0;
        let through = |s: &State, on| shows(design::packed(s.tab_look(WIDE, on).fill)) * shows(s.sheet(WIDE, on).bar);
        for on in [true, false] {
            s.themes.macos = Some((27, 0));
            let here = through(&s, on);
            assert_eq!(s.tab_look(WIDE, on).fill, design::Lens::of(on, true).fill, "the look the design has");
            for other in [None, Some((26, 4)), Some((27, 1))] {
                s.themes.macos = other;
                assert!(through(&s, on) < here, "{other:?}, dark {on}");
            }
        }
    }

    #[test]
    fn a_secure_address_on_glass_is_the_selected_tabs_pane() {
        for (css, sidebar) in [("", ""), (MINE, ""), (HOSTILE, ""), ("glass", "#0c181a"), ("glass", "#2a1030")] {
            let theme = format!("@tarn-theme {{ name: \"Mine\"; scheme: dark; }}\n:root {{ --tarn-sidebar: {sidebar}; --tarn-glass: 100; }}");
            let mut s = dark(if css == "glass" { &theme } else { css });
            s.themes.macos = Some((27, 0));
            for sheet in [Sheet::System, Sheet::Drawn] {
                s.sheet_kind.set(sheet);
                for on in [true, false] {
                    for side in [WIDE, size::TOP_BAR, size::FIELD] {
                        let tab = s.sheet_palette(side, on).raised;
                        for aside in [Some(side), None].into_iter().filter(|aside| aside.is_some() || side == size::FIELD) {
                            let field = s.address_look("field", rune::el(), Connection::Secure, aside, on).1.raised;
                            assert_eq!(field, tab, "{css} {sidebar} dark {on}, aside {aside:?}");
                        }
                        let clear = design::Lens::of(on, true).fill;
                        assert!(!css.is_empty() || !s.over_page() || tab == clear, "Tarn's own themes keep the design's pane over a page: {}", tab.hex());
                    }
                }
            }
        }
    }

    #[test]
    fn everything_on_glass_reads_over_a_page_of_any_colour() {
        let grounds = |sheet: u32, page: u32, fills: &[u32]| fills.iter().fold(theme::over(sheet, page), |under, fill| theme::over(*fill, under));
        for (theme, on) in [("tarn", true), ("lake", true), ("high-contrast", true), ("tarn-light", false), ("lake-light", false)] {
            for (clear, open) in [(false, false), (true, false), (false, true), (true, true)] {
                let mut s = fresh();
                s.demo_look(theme, !on);
                if !open {
                    s.model.active = None;
                }
                s.drawn_dark.set(on);
                s.themes.macos = Some((27, 0));
                s.sheet_kind.set(Sheet::System);
                core_library::LIQUID_CLEAR.set(&s.core.disk, clear);
                for side in [WIDE, size::TOP_BAR, size::FIELD] {
                    let opaque = design::packed(s.sheet_palette(side, on).raised) & 0xff == 0xff;
                    assert_eq!(opaque, open, "a page with no site of its own has an opaque tab");
                    let (sheet, p) = (s.sheet(side, on).bar, s.sheet_palette(side, on));
                    let field = s.address_look("field", rune::el(), Connection::Secure, Some(side), on).1;
                    let lens = design::Lens::of(on, false).fill;
                    let words = [p.ink, p.ink_muted, p.ink_faint];
                    for (tint, page) in [Color::TRANSPARENT, p.hover].into_iter().flat_map(|tint| s.pages(side, on).iter().map(move |page| (tint, *page))) {
                        let ground = grounds(sheet, page, &[design::packed(tint)]);
                        let reads = theme::contrast(design::packed(p.ink_quiet), ground);
                        assert!(reads >= 4.5, "{theme}, clear {clear}, {side}: {reads:.2} of quiet {} on {ground:08x}", p.ink_quiet.hex());
                    }
                    for (pane, inks) in
                        [(Color::TRANSPARENT, &words[..]), (lens, &words), (p.raised, &words), (field.raised, &[field.ink, field.ink_muted, field.ink_faint])]
                    {
                        for tint in [Color::TRANSPARENT, p.hover, p.press, field.hover, field.press] {
                            // Only the close button is tinted on an opaque tab, and an icon needs less than text.
                            let least = if open && pane == p.raised && tint != Color::TRANSPARENT { 3.0 } else { 4.5 };
                            for page in s.pages(side, on) {
                                let ground = grounds(sheet, *page, &[pane, tint].map(design::packed));
                                for ink in inks {
                                    let contrast = theme::contrast(design::packed(*ink), ground);
                                    assert!(
                                        contrast >= least,
                                        "{theme}, clear {clear}, open {open}, {side}: {contrast:.2} of {} on {ground:08x} over {page:08x}",
                                        ink.hex()
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    fn connect(s: &mut State, connection: Connection) {
        let key = s.model.active.unwrap();
        let space = &mut s.spaces[s.model.space_ix];
        let shown = space.tiles.iter_mut().chain(&mut space.pinned).chain(&mut space.tabs).find(|t| t.key == key);
        shown.unwrap().connection = connection;
    }

    /// How much of the page `key` hides, and in which colour, by its own fill or a pane as large.
    fn hides(rt: &rune::Runtime<State>, key: &str) -> (f32, Option<Color>) {
        let all = rt.elements();
        let el = all.iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key} is not on screen"));
        let fills = all
            .iter()
            .filter(|e| e.path.starts_with(&el.path))
            // Glass has nothing to hide at an edge or a corner that is still on its way.
            .filter(|e| {
                let ([x, y, w, h], [left, top, wide, high]) = (e.rect, el.rect);
                let beyond = [x - left, y - top, left + wide - x - w, top + high - y - h];
                let glass = e.effective_fill.is_some_and(|fill| fill.a < 1.0);
                if glass { beyond.iter().all(|by| by.abs() < 2.0) } else { beyond.iter().all(|by| *by < 0.01) && e.radius <= el.radius }
            })
            .filter_map(|e| Some((e.effective_fill?.a * e.opacity, e.effective_fill)));
        fills.fold((0.0, None), |most, fill| if fill.0 > most.0 { fill } else { most })
    }

    #[test]
    fn the_address_field_is_opaque_or_glass_in_the_very_frame_its_page_or_the_glass_changes() {
        type Place = (&'static str, &'static str, fn(&State) -> Option<f32>, fn(&mut State));
        let places: [Place; 5] = [
            ("in the sidebar", "field", |s| Some(s.sidebar_width), |s| s.set_switch(browser_core::prefs::SIDEBAR_TOOLBAR, true)),
            ("above the page", "field", |_| None, |s| s.set_switch(browser_core::prefs::SIDEBAR_TOOLBAR, false)),
            ("among the top tabs", "field", |_| Some(size::TOP_BAR), |s| s.layout = crate::state::Layout::TopTabs),
            ("in a mini window", "site", |_| Some(crate::peek::BAR), |_| {}),
            ("in a split view's pane", "pane-host", |_| None, |s| _ = s.pages.insert(s.model.active.unwrap(), crate::web::tests_page())),
        ];
        let view = |s: &State, _: &mut rune::Cx<State>| {
            let glass = if crate::native::DRAWN { Sheet::Drawn } else { Sheet::System };
            s.sheet_kind.set(if s.picked == 1 { Sheet::Solid } else { glass });
            let on = s.drawn_dark.get();
            let mini = crate::peek::field(s, s.active_tab().unwrap(), None, crate::peek::BAR, on);
            let pane = rune::col().key("pane").size(400.0, 60.0).hover_group().child(crate::split::host_pill(s, s.active_tab().unwrap()));
            rune::col().size(900.0, 200.0).child(crate::views::toolbar(s, on, (0.0, 0.0))).child(rune::row().w(400.0).child(mini)).child(pane)
        };
        for (on, (place, key, aside, put)) in [false, true].into_iter().flat_map(|on| places.map(|place| (on, place))) {
            for (solid, other) in [(false, Connection::NotSecure), (false, Connection::Unknown), (true, Connection::Secure)] {
                let mut s = fresh();
                s.demo_look(if on { "tarn" } else { "tarn-light" }, !on);
                s.drawn_dark.set(on);
                s.themes.macos = Some((27, 0));
                put(&mut s);
                s.picked = 0;
                connect(&mut s, Connection::Secure);
                let mut rt = rune::Runtime::new(s, view, (900.0, 200.0), rune::Env::new(true, 1.0));
                (0..60).for_each(|_| _ = rt.frame(1.0 / 60.0));
                let [x, y, w, h] = rt.elements().iter().find(|e| e.key.as_deref() == Some("pane")).unwrap().rect;
                rt.pointer_move(x + w / 2.0, y + h / 2.0);
                (0..60).for_each(|_| _ = rt.frame(1.0 / 60.0));
                let glass = hides(&rt, key);
                assert!(glass.0 > 0.0 && glass.0 < 1.0, "{place}, dark {on}: glass over a secure page");
                rt.update(|s, _| {
                    s.picked = usize::from(solid);
                    connect(s, other);
                });
                let seen = frames(&mut rt, |rt| hides(rt, key));
                let connection = rt.state.active_tab().unwrap().connection;
                let fill = rt.state.address_look("field", rune::el(), connection, aside(&rt.state), on).1.raised;
                assert_eq!(seen, [(1.0, Some(fill)); 40], "{place}, dark {on}, glass off {solid}, {other:?}: opaque in every frame");
                rt.update(|s, _| {
                    s.picked = 0;
                    connect(s, Connection::Secure);
                });
                assert_eq!(frames(&mut rt, |rt| hides(rt, key)), [glass; 40], "{place}, dark {on}, glass off {solid}, {other:?}: glass in every frame");
            }
        }
    }

    #[cfg(all(target_os = "linux", not(feature = "chromium-pages")))]
    #[test]
    fn a_panes_name_is_glass_over_a_secure_page_this_shell_draws_and_opaque_otherwise() {
        let view = |s: &State, _: &mut rune::Cx<State>| rune::col().size(400.0, 60.0).hover_group().child(crate::split::host_pill(s, s.active_tab().unwrap()));
        for on in [false, true] {
            for (sheet, connection, glass) in [
                (Sheet::Drawn, Connection::Secure, true),
                (Sheet::Drawn, Connection::NotSecure, false),
                (Sheet::Drawn, Connection::Unknown, false),
                (Sheet::Solid, Connection::Secure, false),
            ] {
                let mut s = fresh();
                s.demo_look(if on { "tarn" } else { "tarn-light" }, !on);
                s.drawn_dark.set(on);
                s.sheet_kind.set(sheet);
                s.pages.insert(s.model.active.unwrap(), crate::web::tests_page());
                connect(&mut s, connection);
                let mut rt = rune::Runtime::new(s, view, (400.0, 60.0), rune::Env::new(true, 1.0));
                (0..60).for_each(|_| _ = rt.frame(1.0 / 60.0));
                rt.pointer_move(200.0, 30.0);
                (0..60).for_each(|_| _ = rt.frame(1.0 / 60.0));
                let hidden = hides(&rt, "pane-host").0;
                assert!(if glass { hidden > 0.0 && hidden < 1.0 } else { hidden == 1.0 }, "dark {on}, {sheet:?}, {connection:?}: {hidden}");
            }
        }
    }

    fn frames<T>(rt: &mut rune::Runtime<State>, see: impl Fn(&rune::Runtime<State>) -> T) -> Vec<T> {
        let mut next = || {
            rt.frame(1.0 / 60.0);
            see(rt)
        };
        (0..40).map(|_| next()).collect()
    }

    #[test]
    fn the_selected_tab_has_the_address_fields_background_in_every_frame_and_the_selection_moves_softly() {
        type Place = (&'static str, fn(&mut State));
        let tile: fn(&mut State) = |s| {
            s.set_switch(browser_core::prefs::SIDEBAR_TOOLBAR, true);
            s.model.active = Some(s.current().tiles[0].key);
        };
        let places: [Place; 3] =
            [("tab", |s| s.set_switch(browser_core::prefs::SIDEBAR_TOOLBAR, true)), ("tile", tile), ("top-tab", |s| s.layout = crate::state::Layout::TopTabs)];
        let view = |s: &State, _: &mut rune::Cx<State>| {
            s.sheet_kind.set(if s.picked == 1 { Sheet::Solid } else { Sheet::System });
            let on = s.drawn_dark.get();
            if s.layout == crate::state::Layout::TopTabs {
                return crate::views::top_bar(s, on, (0.0, 0.0)).w(1200.0);
            }
            rune::col().size(s.sidebar_width, 800.0).child(crate::sidebar::sidebar(s, &s.sidebar_palette(true, on), on, 0.0))
        };
        for (on, (kind, put)) in [false, true].into_iter().flat_map(|on| places.map(|place| (on, place))) {
            for (solid, other) in [(false, Connection::NotSecure), (false, Connection::Unknown), (true, Connection::Secure)] {
                let mut s = fresh();
                s.demo_look(if on { "tarn" } else { "tarn-light" }, !on);
                s.drawn_dark.set(on);
                s.themes.macos = Some((27, 0));
                s.picked = 0;
                put(&mut s);
                connect(&mut s, Connection::Secure);
                let key = format!("{kind}-{}", crate::views::key_id(s.model.active.unwrap()));
                let mut rt = rune::Runtime::new(s, view, (1200.0, 800.0), rune::Env::new(true, 1.0));
                (0..60).for_each(|_| _ = rt.frame(1.0 / 60.0));
                let both = |rt: &rune::Runtime<State>| [&*key, "field"].map(|key| hides(rt, key));
                let glass = both(&rt)[0];
                assert!(glass.0 > 0.0 && glass.0 < 1.0, "{kind}, dark {on}: glass");
                rt.update(|s, _| {
                    s.picked = usize::from(solid);
                    connect(s, other);
                });
                let fill = frames(&mut rt, both);
                assert_eq!(fill[0][0].0, 1.0, "{kind}, dark {on}, {other:?}: opaque at once");
                assert_eq!(fill, [[fill[0][0]; 2]; 40], "{kind}, dark {on}, glass off {solid}, {other:?}");
                rt.update(|s, _| {
                    s.picked = 0;
                    connect(s, Connection::Secure);
                });
                assert_eq!(frames(&mut rt, both), [[glass; 2]; 40], "{kind}, dark {on}, glass off {solid}, {other:?}: glass again");
                rt.update(|s, _| s.model.active = None);
                let gone = frames(&mut rt, |rt| hides(rt, &key).0);
                assert!(gone[0] > gone[3] && gone[3] > gone[39], "{kind}, dark {on}: the selection leaves softly: {gone:?}");
            }
        }
    }

    #[test]
    fn a_sheet_is_opaque_in_the_very_frame_glass_is_switched_off() {
        let keys = ["sheet", "search", "command-bar"];
        let view = |s: &State, cx: &mut rune::Cx<State>| {
            s.sheet_kind.set([Sheet::System, Sheet::Drawn, Sheet::Solid][s.picked]);
            let on = s.drawn_dark.get();
            let sheet = s.glass(Some("sheet"), rune::el().key("sheet").size(300.0, 40.0), 40.0, 8.0, on);
            let search = s.search_glass(rune::el().key("search").size(300.0, 54.0), on).0;
            rune::col().size(900.0, 700.0).child(sheet).child(search).child(rune::el().key("toolbar").size(300.0, 40.0)).children(crate::grow::view(s, cx, on))
        };
        for (on, glass) in [(false, 0), (false, 1), (true, 0), (true, 1)] {
            let mut s = fresh();
            s.demo_look(if on { "tarn" } else { "tarn-light" }, !on);
            s.drawn_dark.set(on);
            s.themes.macos = Some((27, 0));
            s.picked = glass;
            s.open_command();
            let mut rt = rune::Runtime::new(s, view, (900.0, 700.0), rune::Env::new(true, 1.0));
            (0..60).for_each(|_| _ = rt.frame(1.0 / 60.0));
            assert!(keys.into_iter().all(|key| hides(&rt, key).0 < 1.0), "dark {on}: glass before");
            rt.update(|s, _| s.picked = 2);
            let p = rt.state.palette(on);
            for frame in 0..40 {
                rt.frame(1.0 / 60.0);
                assert_eq!(keys.map(|key| hides(&rt, key)), [p.backdrop, p.backdrop, p.float].map(|fill| (1.0, Some(fill))), "dark {on}, frame {frame}");
            }
        }
    }

    #[test]
    fn the_selected_tab_beside_a_secure_page_has_one_opaque_colour_its_title_reads_on() {
        for (theme, on) in [("tarn", true), ("lake", true), ("high-contrast", true), ("tarn-light", false), ("lake-light", false)] {
            let mut s = fresh();
            s.demo_look(theme, !on);
            s.drawn_dark.set(on);
            s.themes.macos = Some((27, 0));
            s.sheet_kind.set(Sheet::System);
            connect(&mut s, Connection::Secure);
            let ink = design::packed(s.sheet_palette(s.sidebar_width, on).ink);
            for edge in [0xffffffff, 0x000000ff, 0x3060a0ff, 0xff0000ff] {
                let tab = design::packed(s.tab_beside(edge, on).unwrap());
                assert_eq!(tab & 0xff, 0xff, "{theme} beside {edge:08x}");
                assert!(theme::contrast(ink, tab) >= 4.5, "{theme} beside {edge:08x}");
            }
            connect(&mut s, Connection::Unknown);
            let key = s.model.active.unwrap();
            s.pages.insert(key, crate::web::tests_page());
            s.pages.get_mut(&key).unwrap().edge = Some(0x3060a0ff);
            assert_eq!(s.page_beside(), None, "the field of a page with no site is opaque already");
            assert_eq!(s.sidebar_palette(true, on).raised, s.sheet_palette(s.sidebar_width, on).raised);
            connect(&mut s, Connection::Secure);
            s.themes.macos = Some((27, 1));
            assert_eq!(s.tab_beside(0xffffffff, on), None, "a glass nobody measured");
        }
    }

    #[test]
    fn the_selected_tab_follows_the_page_beside_it_only_while_the_page_shows() {
        let mut s = fresh();
        s.demo_look("tarn-light", true);
        s.drawn_dark.set(false);
        s.themes.macos = Some((27, 0));
        s.sheet_kind.set(if cfg!(target_os = "macos") { Sheet::System } else { Sheet::Drawn });
        connect(&mut s, Connection::Secure);
        let key = s.model.active.unwrap();
        s.pages.insert(key, crate::web::tests_page());
        s.pages.get_mut(&key).unwrap().edge = Some(0x000000ff);
        let plain = |s: &State| s.sidebar_palette(true, false).raised == s.sheet_palette(s.sidebar_width, false).raised;
        assert_eq!((s.page_beside(), plain(&s)), (Some(key), false));
        s.show_shelf(crate::library::Shelf::History);
        assert_eq!((s.page_beside(), plain(&s)), (None, true));
        s.close_shelf();
        assert_eq!((s.page_beside(), plain(&s)), (Some(key), false));
        s.demo_event(engine::Event::Blocked {
            url: url::Url::parse("https://b.test/").unwrap(),
            message: String::new(),
            category: Some(shield::Category::Malware),
        });
        assert_eq!((s.page_beside(), plain(&s)), (None, true), "a warning stands in its place");
    }

    #[test]
    fn beside_a_page_under_drawn_glass_the_selected_tab_has_the_address_fields_colour() {
        // The field as pictures of a window over an even page show it.
        for (theme, on, edge, field) in
            [("tarn-light", false, 0xe03010ff, 0xfdd5d3ff), ("tarn-light", false, 0x181818ff, 0xd6d7d7ff), ("tarn", true, 0x1040ffff, 0x273d71ff_u32)]
        {
            let mut s = fresh();
            s.demo_look(theme, !on);
            s.drawn_dark.set(on);
            s.sheet_kind.set(Sheet::Drawn);
            connect(&mut s, Connection::Secure);
            let tab = design::packed(s.tab_beside(edge, on).unwrap());
            for n in [24, 16, 8, 0] {
                assert!((tab >> n & 0xff).abs_diff(field >> n & 0xff) <= 8, "{theme} beside {edge:08x}: {tab:08x}, not {field:08x}");
            }
        }
    }

    #[test]
    fn the_site_card_is_glass_only_where_the_page_is_blurred_and_all_of_it_reads() {
        let look = |s: &State, connection| s.site_look(connection);
        for on in [false, true] {
            let s = {
                let mut s = fresh();
                s.theme = if on { Theme::Dark } else { Theme::Light };
                s.drawn_dark.set(on);
                s.demo_tabs();
                s
            };
            assert!(!s.on_screen().is_empty());
            assert!(!look(&s, Connection::Secure).glass, "no glass is chosen yet");
            s.sheet_kind.set(Sheet::Drawn);
            let opaque = s.secure_palette();
            let hides = |c| {
                let l = look(&s, c);
                assert!(l.glass && design::packed(l.p.float) >> 8 == floating::SITE_GLASS[usize::from(on)] >> 8);
                (l.p.float.a * 100.0).round() as u32
            };
            assert_eq!([Connection::Secure, Connection::NotSecure].map(hides), if on { [83, 83] } else { [80, 91] });
            for asked in [(true, false), (false, true)] {
                s.themes.asked.set(asked);
                let l = look(&s, Connection::Secure);
                assert!(!l.glass && l.p.float == opaque.float, "{asked:?}");
            }
            s.themes.asked.set((false, false));
            for p in [s.secure_palette(), s.chip_palette()] {
                assert_eq!(p.float.a, 1.0, "questions and warnings stay opaque");
            }
            s.sheet_kind.set(Sheet::System);
            assert!(!look(&s, Connection::Secure).glass, "the system blurs no page that this shell draws");
        }
        let mut s = fresh();
        s.demo_look("high-contrast", false);
        s.drawn_dark.set(true);
        s.sheet_kind.set(Sheet::Drawn);
        assert!(!look(&s, Connection::Secure).glass, "a theme without glass");
        let s = dark(HOSTILE);
        s.sheet_kind.set(Sheet::Drawn);
        assert_eq!(design::packed(look(&s, Connection::NotSecure).p.float) >> 8, floating::SITE_GLASS[1] >> 8, "its colour is not taken");
        assert_eq!(look(&s, Connection::NotSecure).p.not_secure, design::palette(true).not_secure);
    }

    #[test]
    fn the_start_pages_hint_is_softer_than_its_text_and_reads_over_any_backdrop() {
        for (theme, on) in [("tarn", true), ("lake", true), ("tarn-light", false), ("lake-light", false)] {
            let mut s = fresh();
            s.demo_look(theme, !on);
            s.drawn_dark.set(on);
            s.sheet_kind.set(Sheet::Drawn);
            let p = s.search_glass(rune::el(), on).1;
            let pages = s.pages(size::SEARCH, on);
            let (bar, hint) = s.search_bar(pages, on);
            assert_eq!(design::packed(p.ink_quiet), hint);
            let least = |ink: u32| pages.iter().map(|page| theme::contrast(ink, theme::over(bar, *page))).fold(f32::MAX, f32::min);
            for (ink, fill) in [p.ink, p.ink_muted].into_iter().flat_map(|ink| [p.hover, p.selected].map(|fill| (design::packed(ink), design::packed(fill)))) {
                let row = |page: &u32| theme::contrast(ink, theme::over(fill, theme::over(bar, *page)));
                assert!(pages.iter().all(|page| row(page) >= 4.5), "{theme}: a row of its list {ink:08x} on {fill:08x}");
            }
            assert!(
                least(hint) >= 4.5 && least(design::packed(p.ink)) > least(hint) + 0.5,
                "{theme}: {:.2} and {:.2}, {bar:08x}",
                least(hint),
                least(design::packed(p.ink))
            );
            assert!(bar & 0xff < 0xe0, "{theme}: it is still glass, {bar:08x}");
        }
    }

    #[test]
    fn a_new_profile_starts_on_the_themes_backdrop_with_the_search_bar_in_the_sidebar() {
        let mut s = dark("");
        s.model.active = None;
        assert!(crate::views::toolbar_in_sidebar(&s));
        for glass in [true, false] {
            s.save_look(|disk| core_library::set_glass_on(disk, glass));
            for dark in [true, false] {
                s.drawn_dark.set(dark);
                assert!(crate::backdrop::view(&s, false).is_some() && crate::backdrop::view(&s, true).is_none(), "the mountain stands in the page");
                assert!(s.has_backdrop() && !s.shows_lake(), "glass {glass}");
            }
        }
        s.save_look(|disk| core_library::set_backdrop_choice(disk, core_library::BackdropChoice::Lake));
        for glass in [false, true] {
            s.save_look(|disk| core_library::set_glass_on(disk, glass));
            assert!(s.shows_lake() && !s.has_backdrop(), "glass {glass}");
        }
        s.window_for_tests([400.0, 250.0]);
        assert!(s.poll_lake(1.0) && crate::backdrop::lake(&s).is_some(), "a sketch shows at once");
        s.save_look(|disk| core_library::set_backdrop_choice(disk, core_library::BackdropChoice::None));
        assert!(!s.shows_lake() && !s.has_backdrop());
    }

    #[test]
    fn pages_without_a_ground_of_their_own_lie_on_the_users_backdrop() {
        use crate::library::{Row, Shelf};
        let (view, lake) = (crate::backdrop::view, crate::backdrop::lake);
        let source = || import::Source { browser: import::Browser::Chrome, label: "Default".into(), dir: "/nowhere".into() };
        for shelf in [Shelf::History, Shelf::Bookmarks, Shelf::Downloads, Shelf::Snippets, Shelf::Snapshots, Shelf::Import] {
            let mut s = dark("");
            s.window_for_tests([400.0, 250.0]);
            s.show_shelf(shelf);
            match shelf {
                Shelf::Import => (s.library.import.sources, s.library.rows) = (vec![source()], vec![Row::Source(0)]),
                Shelf::Snapshots => s.library.rows = vec![Row::Note("None yet".into())],
                _ => {}
            }
            assert!(s.ground().is_none() && lake(&s).is_none(), "{shelf:?}");
            assert!(view(&s, false).is_some() && view(&s, true).is_none(), "{shelf:?}: the theme's stands in the page");
            s.save_look(|disk| core_library::set_backdrop_choice(disk, core_library::BackdropChoice::Lake));
            assert!(s.poll_lake(1.0) && lake(&s).is_some() && view(&s, false).is_none(), "{shelf:?}");
            assert_eq!(s.shows_lake(), shelf == Shelf::Import, "{shelf:?}: in full only where no words lie on it");
            s.save_look(|disk| core_library::set_backdrop_choice(disk, core_library::BackdropChoice::None));
            assert!(lake(&s).is_none() && view(&s, false).is_none() && view(&s, true).is_none(), "{shelf:?}: none chosen");
            assert!(crate::backdrop::ground(&s, &s.palette(true)).1.is_none(), "{shelf:?}: and no picture in its place");
        }
        let mut s = dark("");
        s.show_shelf(Shelf::Easels);
        s.library.rows.clear();
        assert!(s.ground().is_some() && view(&s, false).is_none() && lake(&s).is_none(), "a page with content keeps its own");
    }

    #[test]
    fn a_lake_drawn_before_the_window_knew_its_look_is_drawn_again() {
        let mut s = dark("");
        s.model.active = None;
        s.save_look(|disk| core_library::set_glass_on(disk, true));
        s.save_look(|disk| core_library::set_backdrop_choice(disk, core_library::BackdropChoice::Lake));
        s.window_for_tests([400.0, 250.0]);
        let drawn = |s: &mut State, look: bool| {
            s.drawn_dark.set(look);
            let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
            while !s.poll_lake(1.0) && std::time::Instant::now() < until {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        };
        s.drawn_dark.set(false);
        assert!(s.poll_lake(1.0), "the sketch");
        drawn(&mut s, true);
        assert!(s.lake_is_due(), "nothing wakes the window for it otherwise");
        drawn(&mut s, true);
        assert!(!s.lake_is_due());
    }

    #[test]
    fn a_travelling_sheet_is_covered_at_once_and_its_glass_shows_when_it_stands() {
        let view = |s: &State, _: &mut rune::Cx<State>| {
            s.sheet_kind.set(Sheet::System);
            let cover = [Cover::Alone, Cover::Open, Cover::Closing][s.picked];
            s.moving_glass("travels", rune::col().key("travels").size(200.0, 40.0), 40.0, 8.0, true, cover)
        };
        let mut s = dark("");
        s.picked = 0;
        let mut rt = rune::Runtime::new(s, view, (400.0, 300.0), rune::Env::new(true, 1.0));
        let look = |rt: &mut rune::Runtime<State>, frames: usize| {
            (0..frames).for_each(|_| _ = rt.frame(1.0 / 60.0));
            (rt.presented("glass-cover").unwrap().1, rt.find("glass").is_some())
        };
        assert_eq!(look(&mut rt, 1), (1.0, false));
        rt.update(|s, _| s.picked = 1);
        let (cover, glass) = look(&mut rt, 1);
        assert!(cover > 0.0 && glass, "the glass is there before the cover has gone");
        assert!(look(&mut rt, 60).0 < 0.01);
        rt.update(|s, _| s.picked = 2);
        let (cover, glass) = look(&mut rt, 2);
        assert!(cover > 0.99 && glass, "the glass waits for the cover");
        rt.update(|s, _| s.picked = 0);
        assert_eq!(look(&mut rt, 1), (1.0, false));
    }

    #[test]
    fn the_cover_of_a_travelling_sheet_has_the_colour_of_its_glass_and_text_reads_on_it() {
        let mut s = dark("");
        s.sheet_kind.set(Sheet::System);
        s.themes.macos = Some((27, 0));
        for on in [true, false] {
            let (cover, text) = (s.glass_now(size::FIELD, on), s.sheet(size::FIELD, on).text);
            assert!(cover & 0xff == 0xff && theme::contrast(text, cover) >= 4.5, "dark {on}: {cover:08x}");
            let bare = s.floating(on, s.glass_strength()).1.bar | 0xff;
            assert!(!on || theme::contrast(cover, 0x000000ff) > theme::contrast(bare, 0x000000ff), "a white page lights it up");
        }
    }

    #[test]
    fn text_reads_on_frosted_and_clear_glass_over_any_page() {
        let mut s = dark("");
        s.sheet_kind.set(Sheet::System);
        for (macos, brightest, dimmest) in [(Some((27, 0)), 0x909090ff, 0x707070ff), (Some((27, 1)), 0xffffffff, 0x000000ff), (None, 0xffffffff, 0x000000ff)] {
            s.themes.macos = macos;
            for clear in [false, true] {
                core_library::LIQUID_CLEAR.set(&s.core.disk, clear);
                for (on, pages) in [(true, [brightest, 0x000000ff]), (false, [0xffffffff, dimmest])] {
                    let (_, f) = s.floating(on, floating::NORMAL);
                    for page in pages {
                        let ground = theme::over(s.sheet(WIDE, on).bar, page);
                        assert!(theme::contrast(f.text, ground) >= 4.5, "{macos:?}, clear {clear}, dark {on}, over {page:08x}: {ground:08x}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_kept_sheet_is_never_that_of_another_theme_appearance_or_setting() {
        const CONTRAST: &str = "@tarn-theme { name: \"Contrast\"; scheme: dark; }\n:root { --tarn-page: #000000; --tarn-surface: #000000; --tarn-panel-nav: #000000; --tarn-text: #ffffff; }";
        let mut s = dark("");
        s.themes.macos = Some((27, 0));
        s.sheet_kind.set(Sheet::System);
        let clear = |s: &State| core_library::LIQUID_CLEAR.on(&s.core.disk);
        let mut seen = Vec::new();
        let mut look = |s: &State, what: &str, differs: bool| {
            let kept = [true, false].map(|on| s.sheet(WIDE, on));
            assert_eq!(kept, [true, false].map(|on| s.sheet_of(WIDE, on, s.glass_strength(), clear(s))), "{what}");
            assert_eq!(kept, [true, false].map(|on| s.sheet(WIDE, on)), "{what}");
            assert!(!differs || seen.last() != Some(&kept), "{what} changes it");
            seen.push(kept);
        };
        look(&s, "the first", true);
        for (strength, _) in core_library::STRENGTHS {
            core_library::set_glass_strength(&s.core.disk, strength).unwrap();
            look(&s, "see-through", false);
        }
        core_library::set_glass_strength(&s.core.disk, 0).unwrap();
        look(&s, "the least see-through", true);
        assert!(browser_core::prefs::set_glass_tint_choice(&s.core.disk, 3));
        look(&s, "a glass colour", true);
        assert!(browser_core::prefs::set_glass_tint_choice(&s.core.disk, 0));
        core_library::set_glass_strength(&s.core.disk, floating::NORMAL).unwrap();
        look(&s, "no glass colour", true);
        core_library::LIQUID_CLEAR.set(&s.core.disk, !clear(&s));
        look(&s, "clear or frosted", false);
        s.themes.macos = None;
        look(&s, "another macOS", true);
        s.sheet_kind.set(Sheet::Drawn);
        look(&s, "the drawn glass", true);
        s.add_css(library::Kind::Theme, Ok(CONTRAST.into()));
        look(&s, "a theme of more contrast", true);
        assert_ne!(s.sheet(WIDE, true), s.sheet(WIDE, false), "the two appearances differ");
        assert!(s.themes.sheets.borrow().len() <= SHEETS);
    }

    #[test]
    fn the_address_on_glass_reads_at_every_strength_and_in_every_colour_of_glass() {
        let mut s = dark("");
        for (sheet, macos) in [(Sheet::System, Some((27, 0))), (Sheet::System, None), (Sheet::Drawn, None)] {
            s.themes.macos = macos;
            s.sheet_kind.set(sheet);
            for (strength, tint) in core_library::STRENGTHS.into_iter().flat_map(|(v, _)| [0, 1, 4, 9].map(|tint| (v, tint))) {
                core_library::set_glass_strength(&s.core.disk, strength).unwrap();
                assert!(browser_core::prefs::set_glass_tint_choice(&s.core.disk, tint));
                for on in [true, false] {
                    let field = s.address_look("field", rune::el(), Connection::Secure, Some(WIDE), on).1;
                    let (tint, pages) = (s.sheet(WIDE, on).bar, s.pages(WIDE, on));
                    for (ink, page) in [field.ink, field.ink_muted].into_iter().flat_map(|ink| pages.iter().map(move |page| (ink, *page))) {
                        for on_it in [Color::TRANSPARENT, field.hover, field.press] {
                            let ground = theme::over(design::packed(field.raised), theme::over(tint, page));
                            let ground = theme::over(design::packed(on_it), ground);
                            assert!(theme::contrast(design::packed(ink), ground) >= 4.5, "{strength}, tint {tint}, dark {on}: {} on {ground:08x}", ink.hex());
                        }
                    }
                    let plain = s.address_look("field", rune::el(), Connection::Unknown, Some(WIDE), on).1.raised;
                    assert_eq!(design::packed(plain) & 0xff, 0xff, "a page with no site of its own keeps the opaque field");
                }
            }
        }
        assert_eq!(s.secure_palette().float, dark("").secure_palette().float, "questions keep their fill");
    }

    #[test]
    fn a_theme_from_the_store_takes_no_yes_in_its_first_moment_and_says_so() {
        let (mut s, tx) = (fresh(), &mut rune::Tx::default());
        s.new_tab("https://a.test/");
        let key = s.model.active.unwrap();
        s.themes.pane.offer.show(key, browser_core::theme_fetch::StoreOffer::Unlisted("rust".into()), std::time::Instant::now());
        s.came_forward();
        let token = s.themes.pane.offer.shown().unwrap().token.clone();
        s.poll_safety(tx);
        s.confirm_offer(&token);
        assert!(s.theme_offer_guarded() && s.themes.pane.offer.shown().is_some());
        std::thread::sleep(browser_core::prompts::BYPASS_DELAY);
        assert!(s.poll_safety(tx) && !s.theme_offer_guarded(), "it takes a yes and is drawn so");
    }

    #[test]
    fn the_address_field_of_a_page_that_is_not_secure_is_opaque_and_its_yellow_reads() {
        for (theme, css) in theme::BUILT_IN.iter().chain(&[("mine", MINE), ("hostile", HOSTILE)]) {
            let mut s = if [MINE, HOSTILE].contains(css) { dark(css) } else { fresh() };
            if ![MINE, HOSTILE].contains(css) {
                s.demo_look(theme, theme::parse(css, theme::Source::BuiltIn).unwrap().meta.scheme == Scheme::Light);
            }
            s.demo_tabs();
            connect(&mut s, Connection::NotSecure);
            for (sheet, macos) in [(Sheet::System, Some((27, 0))), (Sheet::System, None), (Sheet::Drawn, None)] {
                s.themes.macos = macos;
                s.sheet_kind.set(sheet);
                for (strength, tint) in core_library::STRENGTHS.into_iter().flat_map(|(v, _)| [0, 1, 4, 9].map(|tint| (v, tint))) {
                    core_library::set_glass_strength(&s.core.disk, strength).unwrap();
                    assert!(browser_core::prefs::set_glass_tint_choice(&s.core.disk, tint));
                    for (on, side) in [true, false].into_iter().flat_map(|on| [WIDE, size::TOP_BAR, size::FIELD].map(|side| (on, side))) {
                        let field = s.address_look("field", rune::el(), Connection::NotSecure, Some(side), on).1;
                        assert_eq!(field.raised, s.tab_look(side, on).fill, "{theme}: the search bar and the open tab are one");
                        assert_eq!(field.not_secure, design::palette(on).not_secure, "{theme}: no theme reaches the yellow");
                        let fill = design::packed(field.raised);
                        assert_eq!((fill & 0xff, field.raised), (0xff, s.opaque_pane(side, on).fill), "{theme}");
                        for (ink, tint) in
                            [field.not_secure, field.ink, field.ink_muted].into_iter().flat_map(|ink| [Color::TRANSPARENT, field.hover].map(|tint| (ink, tint)))
                        {
                            let contrast = theme::contrast(design::packed(ink), theme::over(design::packed(tint), fill));
                            assert!(contrast >= 4.5, "{theme}, {strength}, dark {on}: {contrast:.2} of {} under {} on {fill:08x}", ink.hex(), tint.hex());
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn the_selected_tab_and_the_glass_colour_show_at_every_strength() {
        let mut s = dark("");
        s.themes.macos = Some((27, 0));
        s.sheet_kind.set(Sheet::System);
        for (strength, on) in core_library::STRENGTHS.into_iter().flat_map(|(v, _)| [(v, true), (v, false)]) {
            core_library::set_glass_strength(&s.core.disk, strength).unwrap();
            assert!(browser_core::prefs::set_glass_tint_choice(&s.core.disk, 0));
            let pages = s.pages(WIDE, on);
            let plain = s.sheet(WIDE, on).bar;
            for (what, tab) in [("glass", s.tab_glass(WIDE, on, Connection::Secure)), ("opaque", Some(s.opaque_pane(WIDE, on)))] {
                let Some(tab) = tab else { continue };
                for page in [pages[0], pages[pages.len() - 1]] {
                    let sheet = theme::over(plain, page);
                    let step = theme::contrast(theme::over(design::packed(tab.fill), sheet), sheet);
                    let least = if on { 1.1 } else { 1.0 };
                    assert!(step > least, "{strength} dark {on} {what} over {page:08x}: {step:.3}");
                }
            }
            // Graphite, the last, is no colour: dark glass leaves its grey to the page.
            for tint in 1..=8 {
                assert!(browser_core::prefs::set_glass_tint_choice(&s.core.disk, tint));
                let own = s.sheet(WIDE, on).bar;
                let far = pages.iter().map(|page| {
                    let [a, b] = [plain, own].map(|bar| theme::over(bar, *page));
                    [24, 16, 8].map(|n| (a >> n & 0xff).abs_diff(b >> n & 0xff)).into_iter().max().unwrap_or(0)
                });
                assert!(far.min() >= Some(3), "{strength} dark {on} tint {tint}");
            }
        }
    }

    #[test]
    fn corners_follow_the_users_pick_and_reset_brings_the_designs_back() {
        let mut s = dark("");
        s.choose_corners(true);
        let own = [radius::row(), radius::card(), radius::page(), radius::float()];
        s.save_look(|disk| core_library::pick_corners(disk, theme::Corners::Square));
        s.choose_corners(true);
        assert!(radius::float() < own[3] && radius::row() < own[0] && radius::float() >= radius::row());
        s.save_look(|disk| browser_core::frame::choose(disk, Some(12)));
        s.reset_look();
        s.choose_corners(true);
        assert_eq!([radius::row(), radius::card(), radius::page(), radius::float()], own);
        assert_eq!(browser_core::frame::chosen(&s.core.disk), None);
    }

    #[test]
    fn the_window_takes_the_appearance_that_is_drawn() {
        let mut s = dark("");
        for (theme, drawn, want) in
            [(Theme::Dark, true, ColorScheme::Dark), (Theme::Light, false, ColorScheme::Light), (Theme::System, true, ColorScheme::System)]
        {
            s.theme = theme;
            s.drawn_dark.set(drawn);
            assert!(s.window_scheme() == want);
        }
    }

    #[test]
    fn the_users_accent_never_reaches_security_surfaces() {
        let s = dark(MINE);
        browser_core::prefs::set_accent_choice(&s.core.disk, 5);
        assert_ne!(s.palette(true).accent, design::palette(true).accent);
        assert_eq!(s.secure_palette().accent, design::palette(true).accent);
    }

    #[test]
    fn safe_mode_shows_tarns_own_theme() {
        let mut s = dark(MINE);
        s.themes.safe = true;
        s.theme_changed();
        assert_eq!(s.palette(true).card, design::palette(true).card);
        assert!(page_sheets(&s.core.disk, false, 1).is_empty());
    }

    #[test]
    fn shift_held_as_the_first_window_gets_the_keyboard_starts_safe_mode_and_later_does_not() {
        for (held, safe) in [(&[true][..], true), (&[false, true], true), (&[false, false, false], false)] {
            let mut s = dark(MINE);
            s.themes.keys_due = Some(0);
            assert!(!s.poll_launch_keys(true) && !s.themes.safe, "no window has the keyboard yet");
            crate::state::windows::focused(&mut s, true, &mut rune::Tx::default());
            assert_eq!((held.iter().any(|shift| s.poll_launch_keys(*shift)), s.themes.safe), (safe, safe), "{held:?}");
            crate::state::windows::focused(&mut s, true, &mut rune::Tx::default());
            assert!(!s.poll_launch_keys(true) && s.themes.safe == safe, "asked once");
        }
    }

    #[test]
    fn choosing_a_light_theme_shows_the_light_appearance_unless_the_system_decides() {
        let mut s = dark("");
        s.choose_theme(ThemeRef::BuiltIn("lake-light"), Scheme::Light);
        assert_eq!(s.theme, Theme::Light);
        s.theme = Theme::System;
        s.choose_theme(ThemeRef::BuiltIn("lake-light"), Scheme::Light);
        assert_eq!(s.theme, Theme::System);
        assert!(s.themes.pane.message.is_some(), "it says when the theme shows");
        s.reset_look();
        assert!(s.shown_theme(false).plain && s.shown_theme(true).plain);
    }

    #[test]
    fn a_copy_is_edited_by_colour_and_a_bad_colour_is_refused() {
        let mut s = dark("");
        s.duplicate_theme(&ThemeRef::BuiltIn("lake"));
        let id = s.themes.pane.editing.unwrap();
        let ix = s.themes.pane.colours.iter().position(|(n, _)| *n == "page").unwrap();
        s.themes.pane.colours[ix].1.text = "#203040".into();
        s.save_colour(ix);
        assert_eq!(s.own_colours(id).iter().find(|(n, _)| *n == "page").unwrap().1, 0x203040ff);
        s.themes.pane.colours[ix].1.text = "url(x)".into();
        s.save_colour(ix);
        assert_eq!(s.themes.pane.colour_error.as_ref().map(|(at, _)| *at), Some(ix), "the reason shows at its field");
        s.themes.pane.colours[ix].1.text = "#203040".into();
        s.save_colour(ix);
        assert!(s.themes.pane.colour_error.is_none());
        s.remove_theme(id);
        assert!(s.shown_theme(true).plain || s.shown_theme(true).active.notice.is_some());
        assert!(s.themes.pane.editing.is_none());
    }

    #[test]
    fn nothing_is_asked_of_github_while_downloads_are_off() {
        let mut s = dark("");
        s.core.disk.set_setting(browser_core::theme_fetch::DOWNLOADS_SETTING, "off").unwrap();
        s.themes.pane.repo = rune::TextEdit::new("owner/theme");
        s.fetch_repo();
        s.fetch_theme_catalog();
        assert!(s.themes.pane.asking.is_none());
        assert!(s.themes.pane.message.as_ref().is_some_and(|(error, _)| *error));
    }
}
