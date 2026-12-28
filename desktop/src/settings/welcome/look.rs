// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The Look scene: Tarn's own window in small, drawn from the active theme at the sizes of the real
//! one and scaled down, and under it the looks, where the tabs are and the way to the theme store.

use browser_core::backdrop::{Input, Rect, Stage};
use browser_core::onboarding::tour::{ArrowKey, TourFocus, arrow_key, tabs_label};
use browser_core::theme::{Scheme, ThemeRef};
use browser_core::theme_library;
use rune::{ShapeGradient, Spring};

use super::flow::placement;
use super::scenes::{Paints, column, error, watched};
use super::*;
use crate::design::{motion, radius, space};
use crate::views::letter_icon;

/// The window's size, and how much of it the stage shows.
const WINDOW: (f32, f32) = (1200.0, 670.0);
const SMALL: f32 = 0.62;
const CORNER: f32 = 14.0;
/// How the window's parts go from one place of the tabs to the other.
const MOVES: Spring = Spring::new(0.45, 0.0);

const FAVORITES: [(char, u32); 4] = [('M', 5), ('C', 12), ('T', 112), ('D', 310)];
/// The second tab stands in the folder while the tabs are on the side.
const TABS: [(char, u32, &str); 4] = [
    ('R', 255, "Getting started with Rill"),
    ('M', 118, "The Morrow: Sunday edition and more"),
    ('K', 8, "Kiln & Oat: cups and bowls"),
    ('U', 345, "Undertow: Low Tide Radio"),
];

/// A theme of the user's own, which joins the three looks once it was in front.
pub(super) type Own = (ThemeRef, Scheme, String);

impl State {
    /// The theme in front where it is neither one of the looks nor one Tarn made from colours.
    pub(super) fn own_theme(&self) -> Option<Own> {
        let shown = self.shown_theme(self.drawn_dark.get());
        let meta = &shown.active.parsed.meta;
        let own = !shown.plain && !theme_library::your_colours_active(&self.core.disk);
        own.then(|| (shown.active.id.clone(), meta.scheme, meta.name.clone()))
    }

    fn setup_own_theme(&mut self) {
        if let Some((id, scheme, _)) = self.setup.as_ref().and_then(|setup| setup.tour.own.clone()) {
            self.choose_theme(id, scheme);
        }
    }

    /// Opens the theme store's website in a tab, with a way back to setup beside it.
    fn setup_store(&mut self) {
        self.new_tab(engine::tarn_ext::THEME_STORE_URL);
        self.offer("Setup waits for you on the New Tab page.", "Back to Setup", |s, _| s.new_tab_key());
        self.hold_toast();
    }
}

/// The window's start page: the theme's backdrop beside the sidebar or, where it fills the window, under it.
fn backdrop(p: &Paints, dark: bool, side: bool) -> El {
    let shown = p.s.shown_theme(dark);
    let from = shown.active.parsed.tokens.backdrop;
    let (w, h) = WINDOW;
    let left = if side && shown.scene.stands() { size::INSET + SIDEBAR } else { 0.0 };
    let mut kept = p.setup.tour.window.borrow_mut();
    if kept.as_ref().is_none_or(|stage| *stage.scene() != shown.scene) {
        *kept = Some(Stage::new(shown.scene.clone()));
    }
    let prims = match kept.as_mut() {
        Some(stage) if p.still || !shown.scene.moves() => stage.still((w - left, h), Rect::default()),
        Some(stage) => stage.frame((w - left, h), Rect::default(), p.age, &Input::default()),
        None => Vec::new(),
    };
    let ground = Shape::new().rounded_rect_gradient(
        [0.0, 0.0, w, h],
        0.0,
        ShapeGradient::linear_angle(std::f32::consts::PI, [(0.0, Color::srgba(from.from | 0xff)), (1.0, Color::srgba(from.to | 0xff))]),
    );
    let scene = el().absolute(left, 0.0).size(w - left, h).clip_rounded(0.0).children(crate::backdrop::paint(prims, [w - left, h], Color::TRANSPARENT));
    el().absolute(0.0, 0.0).size(w, h).child(el().absolute(0.0, 0.0).size(w, h).shape(ground)).child(scene)
}

const SIDEBAR: f32 = 240.0;

/// The window itself, at its own size.
fn window(p: &Paints) -> El {
    let (s, dark, side) = (p.s, p.s.drawn_dark.get(), p.s.layout != Layout::TopTabs);
    let (w, h) = WINDOW;
    let (sheet_w, sheet_h) = if side { (SIDEBAR, h - 2.0 * size::INSET) } else { (w - 2.0 * size::INSET, size::TOP_BAR) };
    let ink = s.sheet_palette(if side { SIDEBAR } else { size::TOP_BAR }, dark);
    let ink = &ink;
    let moves = if p.still { motion::INSTANT } else { MOVES };
    let at = |key: String, [x, y, w, h]: [f32; 4]| row().key(key).absolute(x, y).size(w, h).center_y().motion(moves);
    let shows = |el: El, on: bool| el.opacity(if on { 1.0 } else { 0.0 }).opacity_motion(moves);
    let icon = |name: &'static str, (x, y): (f32, f32), px: f32| at(name.to_owned(), [x - px / 2.0, y - px / 2.0, px, px]).child(glyph(name, px, ink.ink));
    let words = |words: &str, font: rune::TextStyle| text(words.to_owned()).font(font).color(ink.ink).truncate_fade().min_w(0.0);
    let letter = |(initial, hue): (char, u32)| letter_icon(initial, hue, size::FAVICON, ink, dark);

    let sheet = at("pane".into(), [size::INSET, size::INSET, sheet_w, sheet_h]);
    let sheet = s.glass(None, sheet, if side { SIDEBAR } else { size::TOP_BAR }, radius::float(), dark);
    let lights = [0xec6a5e, 0xf4bf4f, 0x61c554].into_iter().enumerate().filter(|_| cfg!(target_os = "macos"));
    let lights = lights.map(|(ix, colour)| el().absolute(22.0 + 23.0 * ix as f32, 22.0).size(14.0, 14.0).radius(7.0).fill(Color::srgb(colour)));
    let tools = ["sidebar", "chevron-left", "chevron-right", "reload"].into_iter().enumerate().map(|(ix, name)| {
        let centre = if side { (132.0 + 31.0 * ix as f32, 29.0) } else { (33.0 + 28.0 * ix as f32, 64.0) };
        icon(name, centre, size::ICON).opacity(if ix == 1 || ix == 2 { 0.35 } else { 1.0 })
    });
    let favorites = FAVORITES.into_iter().enumerate().map(|(ix, of)| {
        let ix = ix as f32;
        let r = if side { [15.0 + 57.6 * ix, 51.0, 51.5, size::TILE] } else { [94.0 + 32.0 * ix, 14.0, size::TAB, size::TAB] };
        let plate = s.lens(el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).radius(radius::row()), false, ink);
        at(format!("favorite-{ix}"), r).justify_center().child(shows(plate, side)).child(letter(of))
    });
    let room = ((w - 285.0) / TABS.len() as f32 - space::S4).min(size::TOP_TAB);
    let tabs = TABS.into_iter().enumerate().map(|(ix, (initial, hue, title))| {
        let r =
            if side { [15.0, [121.0, 156.0, 249.0, 284.0][ix], 224.0, size::row()] } else { [228.0 + ix as f32 * (room + space::S4), 14.0, room, size::TAB] };
        let tab = at(format!("tab-{ix}"), r).px(space::S4).gap(if side { 10.0 } else { space::S4 });
        shows(tab.child(letter((initial, hue))).child(words(title, type_::BODY).grow(1.0)), !side || ix != 1)
    });
    let on_side = |key: &str, r: [f32; 4]| shows(at(key.to_owned(), r).px(space::S4).gap(10.0).radius(radius::row()), side);
    let folder = s.lens(on_side("folder", [15.0, 156.0, 224.0, size::row()]), false, ink).child(glyph("folder-open", 15.0, ink.ink));
    let folder = folder.child(words("Reading", type_::HEADER)).child(glyph("globe", 15.0, ink.ink)).child(words("1", type_::BODY));
    let folder = folder.child(spacer()).child(glyph("chevron-right", 14.0, ink.ink));
    let new_tab =
        s.lens(on_side("new", [15.0, 214.0, 224.0, size::row()]), true, ink).child(glyph("plus", 14.0, ink.ink)).child(words("New Tab", type_::STRONG));
    let name = on_side("space", [14.0, 98.0, 200.0, 18.0]).child(text("Home").font(type_::LABEL).color(ink.ink_quiet));
    let line = shows(at("line".into(), [21.0, 201.0, 212.0, 1.0]).fill(ink.line), side);
    let field = at("address".into(), [w / 2.0 - size::TOP_FIELD / 2.0, 49.0, size::TOP_FIELD, size::TAB]).pl(18.0).pr(10.0).gap(16.0).radius(radius::row());
    let field = s.lens(field, true, ink).child(glyph("search", size::ICON, ink.ink)).child(words("New Tab", type_::BODY).grow(1.0));
    let field = shows(field.child(glyph("shield", size::ICON, ink.ink)).child(glyph("ellipsis", size::ICON, ink.ink)), !side);
    let plus = shows(icon("plus", (242.0 + TABS.len() as f32 * (room + space::S4), 29.0), size::ICON), !side);
    let foot = if side { h - 25.0 } else { 64.0 };
    let foot_at = |on_side: f32, on_top: f32| if side { on_side } else { w - on_top };
    let dash = at("dash".into(), [foot_at(84.0, 108.0), foot - 3.0, 16.0, 6.0]).radius(3.0).fill(ink.ink);
    let home = at("home".into(), [foot_at(115.0, 77.0), foot - 9.0, 40.0, 18.0]).child(words("Home", type_::BODY));
    let foot = [
        icon("circle-arrow-down", (foot_at(29.0, 157.0), foot), size::ICON),
        icon("person", (foot_at(225.0, 127.0), foot), size::ICON),
        dash,
        home,
        icon("chevron-up", (foot_at(162.0, 30.0), foot), 14.0),
    ];
    let left = if side { size::INSET + SIDEBAR } else { 0.0 };
    let wide = size::FIELD_MAX.min(w - left - 2.0 * space::S6);
    let place = [left + (w - left - wide) / 2.0, h * browser_core::floating::SHORE + size::SEARCH / 2.0, wide, size::SEARCH];
    let (search, hint) = s.search_glass(at("search".into(), place), dark);
    let search = search.child(
        row()
            .px(20.0)
            .gap(space::S5)
            .center_y()
            .child(glyph("search", size::SEARCH_ICON, hint.ink))
            .child(text("Search or enter address").font(type_::FIELD).color(hint.ink_quiet)),
    );
    let all = el().size(w, h).child(backdrop(p, dark, side)).child(sheet).children(lights).children(tools).children(favorites);
    all.children(tabs).child(folder).child(new_tab).child(name).child(line).child(field).child(plus).children(foot).child(search)
}

/// The window scaled onto the stage.
fn small(p: &Paints) -> El {
    let (k, (w, h)) = (SMALL * p.k, WINDOW);
    let corner = p.u(CORNER);
    let inner = el().absolute(w * (k - 1.0) / 2.0, h * (k - 1.0) / 2.0).size(w, h).scale(k).scale_motion(Anim::INSTANT).child(window(p));
    let frame = el().size(w * k, h * k).radius(corner).box_shadow(p.shade(40.0, 90.0, -30.0, 0.8)).a11y_hidden().inert();
    let edge = el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).radius(corner).border(1.0, Color::srgba(p.c.line));
    frame.child(el().size(w * k, h * k).radius(corner).clip_rounded(corner).child(inner)).child(edge)
}

/// A choice in the bar under the window.
fn choice(p: &Paints, key: String, label: &str, on: bool, swatch: Option<[u32; 2]>) -> El {
    let choice = row().key(key.clone()).label(label.to_owned()).focusable(true).h(p.u(38.0)).px(p.u(16.0)).gap(p.u(9.0)).radius(p.u(19.0)).center_y();
    let choice = if on {
        choice.fill(p.lit())
    } else if p.over(&key) {
        choice.fill(p.fg().alpha(0.06))
    } else {
        choice
    };
    let swatch = swatch.map(|[from, to]| {
        let dot = el().size(p.u(18.0), p.u(18.0)).radius(p.u(9.0)).border(1.0, p.fg().alpha(0.25));
        dot.linear_gradient(std::f32::consts::PI * 0.75, [(0.0, Color::srgb(from)), (1.0, Color::srgb(to))])
    });
    watched(choice, &key).children(swatch).child(p.words(label, 13.5, 500.0).color(if on || p.over(&key) { p.fg() } else { p.fg2() }))
}

fn swatch(look: Look) -> [u32; 2] {
    match look {
        Look::Night => [0x2f7fd6, 0x0b1a2e],
        Look::Daylight => [0xffffff, 0xc3d9ef],
        Look::Dusk => [0xf08a6a, 0x5b3fa8],
    }
}

/// The looks, and beside them the user's own theme.
fn themes(p: &Paints) -> El {
    let own = p.setup.tour.own.clone();
    let on_own = p.s.own_theme().is_some();
    let theirs = own.is_some();
    let looks = Look::ALL.into_iter().enumerate().map(|(ix, look)| {
        let on = look == p.shown && !on_own;
        let choice = choice(p, format!("setup-look-{ix}"), look.label(), on, Some(swatch(look))).role("radio").checked(on);
        let choice = choice.on_key(move |s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
            let name = match ev.key {
                Key::Left => "left",
                Key::Right => "right",
                _ => return false,
            };
            if ev.mods != Mods::default() {
                return false;
            }
            if name == "right" && theirs && ix + 1 == Look::ALL.len() {
                s.setup_own_theme();
                tx.focus("setup-own-theme", true);
                return true;
            }
            match arrow_key(name, Scene::Look, TourFocus::Look(ix), ix) {
                Some(ArrowKey::Look(to)) => {
                    s.setup_look(Look::ALL[to]);
                    tx.focus(format!("setup-look-{to}"), true);
                }
                Some(ArrowKey::Back) => s.setup_back(),
                None => return false,
            }
            true
        });
        choice.on_press(move |s: &mut State| s.setup_look(look))
    });
    let own = own.map(|(_, _, name)| {
        let t = &p.s.shown_theme(p.s.drawn_dark.get()).active.parsed.tokens;
        let colours = on_own.then_some([t.accent >> 8, t.backdrop.from >> 8]);
        let choice = choice(p, "setup-own-theme".into(), &name, on_own, colours).role("radio").checked(on_own);
        let choice = choice.on_key(|s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
            let back = ev.key == Key::Left && ev.mods == Mods::default();
            if back {
                let last = Look::ALL.len() - 1;
                s.setup_look(Look::ALL[last]);
                tx.focus(format!("setup-look-{last}"), true);
            }
            back
        });
        choice.on_press(|s: &mut State| s.setup_own_theme())
    });
    row().key("setup-looks").role("radiogroup").label("Look").gap(p.u(2.0)).children(looks).children(own)
}

pub(super) fn view(p: &Paints) -> El {
    let rule = || el().size(1.0, p.u(24.0)).mx(p.u(8.0)).fill(Color::srgba(p.c.line));
    let places = [Layout::Sidebar, Layout::TopTabs];
    let tabs = p.setup.flow.offers_tabs().then(|| {
        let tabs = places.into_iter().enumerate().map(|(ix, layout)| {
            let on = p.s.layout == layout;
            let choice = choice(p, format!("setup-layout-{ix}"), tabs_label(placement(layout)), on, None).role("radio").checked(on);
            arrows(choice, "setup-layout", ix, places.len(), move |s, to| s.setup_layout(places[to])).on_press(move |s: &mut State| s.setup_layout(layout))
        });
        [rule(), row().role("radiogroup").label("Tabs").gap(p.u(2.0)).children(tabs)]
    });
    let store = choice(p, "setup-store".into(), "Theme store", false, None).role("button");
    let store = store.child(glyph("arrow-up-right", p.u(13.0), p.fg2())).on_press(|s: &mut State| s.setup_store());
    let bar = p.glass(row().center_y(), 25.0).padding(p.u(5.0) + 1.0).child(themes(p)).children(tabs.into_iter().flatten()).child(rule()).child(store);
    let title = |size: f32, words: El| words.font(rune::TextStyle::new(p.u(size), 600.0).lh(p.u(size * 1.08)));
    column()
        .child(p.rise(title(40.0, p.h1(Scene::Look.heading())), 1))
        .child(p.rise(p.words("This is your Tarn. You can change it any time in Settings.", 15.0, 400.0).color(p.fg2()).mt(p.u(6.0)), 2))
        .child(p.rise(small(p).mt(p.u(12.0)), 3))
        .child(p.rise(bar.mt(p.u(10.0)), 4))
        .children(error(p, p.s))
        .child(p.rise(p.cta(Scene::Look.primary(), State::setup_primary).mt(p.u(12.0)), 5))
}
