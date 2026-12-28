// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    AnyElement, AnyView, AnyWindowHandle, App, AppContext, Bounds, BoxShadow, Context, DisplayId, Div, ElementId, FontWeight, InteractiveElement, IntoElement,
    MouseButton, ParentElement, Pixels, Render, Rgba, SharedString, Stateful, StatefulInteractiveElement, Styled, Subscription, Svg, Transformation, Window,
    WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind, WindowOptions, canvas, div, linear_color_stop, linear_gradient, percentage, point,
    prelude::FluentBuilder, px,
};

use crate::glide::spot;
use crate::icon::{Icon, icon};
use crate::motion::{Hover, hover_fill, hover_fill_with, hover_text, on_pointer, press_body, press_fill};
use crate::text::OneLine;
use crate::theme::{Elevation, ROW_HEIGHT, SYSTEM_FONT, Secure, TEXT, TEXT_LABEL, TEXT_SMALL, Theme, type_scale, weight};

/// Depth: what you press is raised, with a light along its top and a thin edge in place of an
/// outline; where you type is sunken into a well. Liquid Glass draws its own rims instead.
pub trait Depth: Styled + ParentElement + Sized {
    fn raised(self, radius: f32) -> Self {
        if Theme::glass_on() && !Theme::outlined() { self } else { self.raised_in(radius, Theme::ring(), Theme::lit()) }
    }

    /// `raised` with the edge and light given, with Liquid Glass on or off, such as the fixed
    /// security palette's, which no setting may change.
    fn raised_in(self, radius: f32, ring: Rgba, lit: Rgba) -> Self {
        self.border_1().border_color(ring).child(lit_top(radius - 1., lit))
    }

    fn sunken(self, radius: f32) -> Self {
        self.bg(Theme::well()).border_1().border_color(gpui::transparent_black()).child(well_top(radius))
    }
}

impl<E: Styled + ParentElement> Depth for E {}

/// The light along the top edge of something raised, inside its `radius` corners.
pub fn lit_top(radius: f32, lit: Rgba) -> Div {
    div().absolute().inset_0().rounded(px(radius.max(0.))).border_t_1().border_color(lit)
}

/// Liquid Glass tints too faintly to show the off track's colour, so it is laid over the glass.
fn off_over_liquid(opacity: f32) -> Option<Div> {
    Theme::liquid().map(|_| div().absolute().inset_0().rounded_full().bg(Theme::switch_off()).opacity(opacity))
}

fn well_top(radius: f32) -> Div {
    div().absolute().inset_0().rounded(px((radius - 1.).max(0.))).border_t_1().border_color(Theme::well_edge())
}

/// Text set in one of `browser_core::type_scale`'s styles.
pub trait Type: Styled + Sized {
    fn type_style(self, style: type_scale::Style) -> Self {
        self.text_size(px(style.size)).font_weight(weight(style))
    }
}

impl<E: Styled> Type for E {}

pub fn button(id: impl Into<ElementId>, text: impl Into<SharedString>, primary: bool) -> Stateful<Div> {
    themed_button(id, None, text, primary, true)
}

/// `button` at `height`, for the one action a page leads with.
pub fn tall_button(id: impl Into<ElementId>, text: impl Into<SharedString>, primary: bool, height: f32) -> Stateful<Div> {
    let colors = if primary { (Theme::accent(), Theme::accent_label()) } else { (Theme::control(), Theme::text()) };
    pill(
        id,
        None,
        text.into().into_any_element(),
        height,
        (primary, true, true),
        (colors.0, Theme::ring(), Theme::lit(), colors.1),
        (Theme::hover(), Theme::pressed()),
    )
}

pub fn icon_text_button(id: impl Into<ElementId>, glyph: Icon, text: impl Into<SharedString>) -> Stateful<Div> {
    themed_button(id, Some(glyph), text, false, true)
}

fn themed_button(id: impl Into<ElementId>, glyph: Option<Icon>, text: impl Into<SharedString>, primary: bool, enabled: bool) -> Stateful<Div> {
    themed_pill(id, glyph, text.into().into_any_element(), primary, enabled)
}

fn themed_pill(id: impl Into<ElementId>, glyph: Option<Icon>, content: AnyElement, primary: bool, enabled: bool) -> Stateful<Div> {
    let colors = if primary { (Theme::accent(), Theme::accent_label()) } else { (Theme::control(), Theme::text()) };
    pill(id, glyph, content, BUTTON_HEIGHT, (primary, enabled, true), (colors.0, Theme::ring(), Theme::lit(), colors.1), (Theme::hover(), Theme::pressed()))
}

/// A button for an action that takes a while: while `busy` its label gives way to a spinner and
/// the button narrows to fit, and when the action ends `ok` a check mark stands in for `CONFIRM`.
pub fn progress_button(id: impl Into<ElementId>, text: impl Into<SharedString>, primary: bool, busy: bool, ok: bool) -> Stateful<Div> {
    let id = id.into();
    let color = if primary { Theme::accent_label() } else { Theme::text() };
    let label = crate::progress::label(ElementId::NamedChild(Box::new(id.clone()), "progress".into()), text.into(), busy, ok, color);
    themed_pill(id, None, label.into_any_element(), primary, true)
}

pub fn select_button(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Stateful<Div> {
    let chip = div().size(px(18.)).flex().flex_none().items_center().justify_center().rounded(px(Theme::radius_control(18.))).bg(Theme::accent()).child(icon(
        Icon::ChevronsUpDown,
        11.,
        Theme::accent_label(),
    ));
    themed_button(id, None, text, false, true).pr(px(4.)).gap_2().child(chip)
}

pub fn select<T: Clone + PartialEq + 'static>(
    id: impl Into<ElementId>,
    choices: Vec<(T, SharedString)>,
    current: &T,
    pick: impl Fn(T, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let shown = choices.iter().find(|(c, _)| c == current).map_or_else(|| SharedString::from("Custom"), |(_, text)| text.clone());
    let current = current.clone();
    let anchor = Rc::new(std::cell::Cell::new(Bounds::default()));
    let measured = anchor.clone();
    let pick = Rc::new(pick);
    select_button(id, shown).child(gpui::canvas(move |bounds, _, _| measured.set(bounds), |_, _, _, _| {}).absolute().inset_0()).on_click(
        move |_, window, cx| {
            let Some(host) = engine::Host::from_window(window) else { return };
            let at: Bounds<Pixels> = anchor.get();
            let at = (at.size.width > px(0.)).then(|| (f64::from(f32::from(at.origin.x)), f64::from(f32::from(at.bottom()))));
            let items = choices.iter().map(|(value, text)| engine::menu::Item::action(text.to_string(), value.clone()).checked(*value == current)).collect();
            let pick = pick.clone();
            window
                .spawn(cx, async move |cx| {
                    if let Some(value) = crate::menu::show(&host, items, at, false, cx).await {
                        cx.update(|window, cx| pick(value, window, cx)).ok();
                    }
                })
                .detach();
        },
    )
}

/// A button on a security surface (prompts, banners, blocking pages), in colours no theme sets.
pub fn secure_button(id: impl Into<ElementId>, text: impl Into<SharedString>, primary: bool) -> Stateful<Div> {
    secure_pill(id, text, primary, BUTTON_HEIGHT)
}

/// `secure_button` as tall as the answers of a question's card.
pub fn secure_answer(id: impl Into<ElementId>, text: impl Into<SharedString>, primary: bool) -> Stateful<Div> {
    secure_pill(id, text, primary, 36.).justify_center()
}

fn secure_pill(id: impl Into<ElementId>, text: impl Into<SharedString>, primary: bool, height: f32) -> Stateful<Div> {
    let colors = if primary { (Secure::accent(), Theme::on_accent()) } else { (Secure::control(), Secure::text()) };
    pill(
        id,
        None,
        text.into().into_any_element(),
        height,
        (primary, true, false),
        (colors.0, Secure::ring(), Secure::lit(), colors.1),
        (Secure::hover(), Secure::pressed()),
    )
    .font_family(SYSTEM_FONT)
    .when(primary, |d| d.shadow(glow(Secure::accent())))
}

pub fn secure_ghost_button(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Stateful<Div> {
    let colors = (Secure::surface(), Secure::surface(), Secure::surface(), Secure::text());
    pill(id, None, text.into().into_any_element(), BUTTON_HEIGHT, (false, true, false), colors, (Secure::hover(), Secure::pressed())).font_family(SYSTEM_FONT)
}

fn pill(
    id: impl Into<ElementId>,
    glyph: Option<Icon>,
    content: AnyElement,
    height: f32,
    (primary, enabled, themed): (bool, bool, bool),
    (fill, edge, lit, color): (Rgba, Rgba, Rgba, Rgba),
    (hover, pressed): (Rgba, Rgba),
) -> Stateful<Div> {
    // Glass shows through a filled button, so there it takes a light and a dark veil.
    let (hover, pressed) = match (primary, themed && !Theme::glass_on()) {
        (true, true) => (Theme::accent_hover(), Theme::accent_pressed()),
        (true, false) => (gpui::rgba(0xffffff26), gpui::rgba(0x00000026)),
        (false, _) => (hover, pressed),
    };
    let radius = Theme::radius_control(height);
    div()
        .id(id)
        .relative()
        .flex_none()
        .h(px(height))
        .px(px(13.))
        .flex()
        .items_center()
        .gap_1p5()
        .rounded(px(radius))
        .text_size(px(TEXT))
        .font_weight(weight(type_scale::ROW))
        .text_color(color)
        .map(|d| if enabled { tab_stop(d.cursor_pointer()) } else { d.opacity(0.4) })
        .map(|d| {
            let body = div().rounded(px(radius)).bg(fill);
            let body = match (themed, primary) {
                (false, _) => body.raised_in(radius, edge, lit),
                (true, true) => crate::glass::tinted(body.raised(radius), radius, fill),
                (true, false) => crate::glass::control(body.raised(radius), radius),
            };
            if enabled { d.child(press_body(body.child(hover_fill_with(radius, hover, pressed)))) } else { d.child(body.absolute().inset_0()) }
        })
        .children(glyph.map(|g| icon(g, 13., Theme::muted())))
        .child(content)
}

/// A key hint inside a button, such as "ESC" or "↩".
pub fn key_hint(text: impl Into<SharedString>) -> Div {
    div().text_size(px(TEXT_SMALL)).text_color(Theme::muted()).child(keys(&text.into()))
}

pub fn key_caps(glyphs: &str) -> Vec<String> {
    keys(glyphs)
        .split(' ')
        .flat_map(|chord| {
            if cfg!(windows) {
                return windows_caps(chord);
            }
            let mods = chord.chars().take_while(|c| "⌃⌥⇧⌘".contains(*c));
            let rest: String = chord.chars().skip_while(|c| "⌃⌥⇧⌘".contains(*c)).collect();
            mods.map(String::from).chain((!rest.is_empty()).then_some(rest)).collect()
        })
        .collect()
}

fn windows_caps(chord: &str) -> Vec<String> {
    let mut caps: Vec<String> = chord.split('+').filter(|k| !k.is_empty()).map(str::to_owned).collect();
    if chord.ends_with('+') {
        caps.push("+".to_owned());
    }
    caps
}

pub fn key_cap(key: impl Into<SharedString>) -> Div {
    cap(key).bg(Theme::control()).raised(Theme::radius_small()).text_color(Theme::muted())
}

pub fn key_cap_on(key: impl Into<SharedString>, color: Rgba) -> Div {
    cap(key).bg(faded(color, 0.18)).text_color(faded(color, 0.85))
}

fn cap(key: impl Into<SharedString>) -> Div {
    div()
        .h(px(18.))
        .min_w(px(18.))
        .px_1()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(Theme::radius_small()))
        .text_size(px(TEXT_LABEL))
        .child(key.into())
}

fn faded(color: Rgba, alpha: f32) -> Rgba {
    Rgba { a: color.a * alpha, ..color }
}

pub fn glow(fill: Rgba) -> Vec<BoxShadow> {
    vec![BoxShadow { color: faded(fill, 0.45).into(), offset: point(px(0.), px(4.)), blur_radius: px(12.), spread_radius: px(-2.) }]
}

pub fn tinted_tile(glyph: Icon, size: f32, color: Rgba) -> Div {
    let tint = linear_gradient(180., linear_color_stop(faded(color, 0.26), 0.), linear_color_stop(faded(color, 0.1), 1.));
    div()
        .size(px(size))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px((size * 0.28).round()))
        .bg(tint)
        .shadow(vec![ring(faded(color, 0.35), 0.5, 0.)])
        .child(icon(glyph, (size * 0.5).round(), color))
}

pub fn glowing_tile(glyph: Icon, size: f32, color: Rgba) -> Div {
    let glow = BoxShadow { color: faded(color, 0.45).into(), offset: point(px(0.), px(10.)), blur_radius: px(24.), spread_radius: px(-6.) };
    tinted_tile(glyph, size, color).shadow(vec![ring(faded(color, 0.4), 0.5, 0.), glow])
}

pub fn arc(share: f32, radius: f32, width: f32, color: Rgba) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let (center, radius) = (bounds.center(), px(radius));
            let angle = std::f32::consts::TAU * share.clamp(0.02, 0.999) - std::f32::consts::FRAC_PI_2;
            let mut path = gpui::PathBuilder::stroke(px(width));
            path.move_to(point(center.x, center.y - radius));
            path.arc_to(point(radius, radius), px(0.), share > 0.5, true, point(center.x + radius * angle.cos(), center.y + radius * angle.sin()));
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        },
    )
    .absolute()
    .inset_0()
}

/// A shortcut written with macOS glyphs (`⇧⌘J`) as the platform shows it. Windows writes
/// `Ctrl+Shift+J`; Ctrl with Cmd and Ctrl with a digit use Alt there (`app::bind_keys`).
pub fn keys(glyphs: &str) -> String {
    if !cfg!(windows) {
        return glyphs.to_owned();
    }
    glyphs.split(' ').map(|chord| if chord.is_empty() { String::new() } else { windows_chord(chord) }).collect::<Vec<_>>().join(" ")
}

fn windows_chord(glyphs: &str) -> String {
    let has = |c| glyphs.contains(c);
    let key: String = glyphs.chars().filter(|c| !"⌃⌥⇧⌘".contains(*c)).collect();
    let key = if key.len() > 1 { key.trim_start_matches('-').to_owned() } else { key };
    let key = match key.as_str() {
        "⇥" => "Tab".to_owned(),
        "⇞" => "Page Up".to_owned(),
        "⇟" => "Page Down".to_owned(),
        "←" => "Left".to_owned(),
        "→" => "Right".to_owned(),
        "↑" => "Up".to_owned(),
        "↓" => "Down".to_owned(),
        "↩" => "Enter".to_owned(),
        "⌫" => "Backspace".to_owned(),
        "⌦" => "Delete".to_owned(),
        "F" if has('⌘') && has('⌃') => return "F11".to_owned(),
        _ => key,
    };
    let (ctrl, alt, shift) = match (has('⌘'), has('⌃')) {
        (true, true) => (false, true, true),
        (true, false) => (true, has('⌥'), has('⇧')),
        (false, true) if !key.is_empty() && key.chars().all(|c| c.is_ascii_digit()) => (false, true, has('⇧')),
        (false, true) => (true, has('⌥'), has('⇧')),
        (false, false) => (false, has('⌥'), has('⇧')),
    };
    let mods = [(ctrl, "Ctrl"), (alt, "Alt"), (shift, "Shift")];
    mods.iter().filter(|(on, _)| *on).map(|(_, m)| *m).chain((!key.is_empty()).then_some(key.as_str())).collect::<Vec<_>>().join("+")
}

const BUTTON_HEIGHT: f32 = 26.;

/// A ring `width` wide just outside a round parent, which must be `relative`. A spread shadow
/// would keep the parent's own corner radius, a rounded square around a circle.
pub fn ring_outside(width: f32, colour: Rgba) -> Div {
    div().absolute().top(px(-width)).left(px(-width)).right(px(-width)).bottom(px(-width)).rounded_full().border(px(width)).border_color(colour)
}

fn ring(color: Rgba, spread: f32, blur: f32) -> BoxShadow {
    BoxShadow { color: color.into(), offset: point(px(0.), px(0.)), blur_radius: px(blur), spread_radius: px(spread) }
}

/// The flat opaque card behind every popover, banner, toast and centred card.
pub fn surface(radius: f32) -> Div {
    crate::glass::card(glass_surface(radius), radius, Theme::surface(), None)
}

/// `surface` with a shadow, its offset and blur as `Theme::elevation` takes them.
pub fn raised_surface(radius: f32, shadow: (f32, f32)) -> Div {
    crate::glass::card(glass_surface(radius), radius, Theme::surface(), Some(shadow))
}

/// `surface` without its fill under Liquid Glass, for a card that is glass itself.
pub fn glass_surface(radius: f32) -> Div {
    let card = div().rounded(px(radius)).bg(Theme::surface()).font_family(Theme::font()).overflow_hidden();
    if Theme::opaque_over_page() { card.raised_in(radius, Theme::ring(), Theme::lit()) } else { card.raised(radius) }
}

/// The transparent margin a pop-up window keeps around its card, room for the card's shadow.
pub const POPOVER_INSET: f32 = 16.;

/// A pop-up window's card: `surface` with the pop-up elevation, inset `top` from the window's
/// top edge and `POPOVER_INSET` from the others.
pub fn popover(radius: f32, top: f32) -> Div {
    let card = glass_surface(radius).absolute().top(px(top)).left(px(POPOVER_INSET)).right(px(POPOVER_INSET)).bottom(px(POPOVER_INSET));
    if Theme::liquid().is_some() && !Theme::opaque_over_page() {
        crate::glass::floating(card, radius)
    } else {
        crate::glass::floating(card, radius).shadow(Elevation::Popover.shadow())
    }
}

/// Opens a pop-up window at `bounds` without the system frame and shadow, clipped to its card
/// `inset` (top, left, right, bottom) from its edges with `radius` corners. The new window renders
/// at once, so this runs outside an update, as from `cx.defer`.
pub fn open_popup<V: Render + 'static>(
    cx: &mut App,
    bounds: Bounds<Pixels>,
    display: Option<DisplayId>,
    focus: bool,
    inset: [f32; 4],
    radius: f32,
    build: impl FnOnce(&mut Window, &mut Context<V>) -> V,
) -> (Option<WindowHandle<V>>, Option<engine::Host>) {
    hide_tooltip(cx);
    popup_window(cx, popup_options(bounds, display, focus), inset, radius, build)
}

/// `open_popup` for a focused card the user can move, by `engine::Host::drag_window`.
pub fn open_movable_popup<V: Render + 'static>(
    cx: &mut App,
    bounds: Bounds<Pixels>,
    display: Option<DisplayId>,
    inset: [f32; 4],
    radius: f32,
    build: impl FnOnce(&mut Window, &mut Context<V>) -> V,
) -> (Option<WindowHandle<V>>, Option<engine::Host>) {
    hide_tooltip(cx);
    popup_window(cx, WindowOptions { is_movable: true, ..popup_options(bounds, display, true) }, inset, radius, build)
}

fn popup_window<V: Render + 'static>(
    cx: &mut App,
    options: WindowOptions,
    inset: [f32; 4],
    radius: f32,
    build: impl FnOnce(&mut Window, &mut Context<V>) -> V,
) -> (Option<WindowHandle<V>>, Option<engine::Host>) {
    let mut popup = None;
    let handle = cx
        .open_window(options, |window, cx| {
            popup = engine::Host::from_window(window);
            if let Some(host) = &popup {
                host.strip_frame();
                let [top, left, right, bottom] = inset.map(f64::from);
                host.round_corners(top, left, right, bottom, f64::from(radius));
            }
            cx.new(|cx| build(window, cx))
        })
        .ok();
    (handle, popup)
}

fn secure_base(radius: f32) -> Div {
    div()
        .rounded(px(radius))
        .bg(Secure::surface())
        .raised_in(radius, Secure::ring(), Secure::lit())
        .text_color(Secure::text())
        .font_family(SYSTEM_FONT)
        .overflow_hidden()
}

/// `surface` in the fixed security palette and the system font, for prompts, banners and
/// blocking pages (threat model S29).
pub fn secure_surface(radius: f32) -> Div {
    crate::glass::card(secure_base(radius), radius, Secure::surface(), None)
}

/// `secure_surface` with a shadow, as `raised_surface`.
pub fn raised_secure_surface(radius: f32, shadow: (f32, f32)) -> Div {
    crate::glass::card(secure_base(radius), radius, Secure::surface(), Some(shadow))
}

pub fn lit_secure_surface(radius: f32, shadow: (f32, f32)) -> Div {
    raised_secure_surface(radius, shadow).border_color(gpui::transparent_black())
}

/// A text field frame: sunken into a well, with a macOS focus ring.
pub fn field(focused: bool) -> Div {
    // A shadow would tint the translucent fill, so the ring is a border just outside the field.
    let ring = div()
        .absolute()
        .top(px(-3.))
        .left(px(-3.))
        .right(px(-3.))
        .bottom(px(-3.))
        .rounded(px(Theme::radius_row() + 3.))
        .border_3()
        .border_color(Theme::accent_soft());
    div()
        .relative()
        .px_2p5()
        .py_1()
        .rounded(px(Theme::radius_row()))
        .sunken(Theme::radius_row())
        .map(|d| crate::glass::control(d, Theme::radius_row()))
        .when(focused, |d| d.border_color(Theme::accent_text()).child(ring))
}

pub fn switch(on: bool) -> Div {
    div()
        .w(px(34.))
        .h(px(20.))
        .flex_none()
        .flex()
        .items_center()
        .p(px(2.))
        .relative()
        .rounded_full()
        .bg(if on { Theme::accent_text() } else { Theme::switch_off() })
        .when(!on, |d| crate::glass::tinted(d, 10., Theme::switch_off()).children(off_over_liquid(1.)).child(well_top(11.)))
        .when(on, |d| d.justify_end())
        .child(knob(Theme::on_accent()))
}

/// A switch whose knob slides and whose track blends to its new state, turning round from
/// wherever it is when flipped again midway.
pub fn sliding_switch(id: impl Into<ElementId>, on: bool) -> gpui::AnyElement {
    held_switch(id, on, 0.)
}

/// `sliding_switch` while pressed `held` (0 to 1): the knob stretches toward the side it will
/// move to, and springs across once released.
fn held_switch(id: impl Into<ElementId>, on: bool, held: f32) -> gpui::AnyElement {
    let on_sheet = crate::theme::glass_ink().is_some();
    let (width, height) = if on_sheet { (38., 23.) } else { (34., 20.) };
    let grip = height - 4.;
    let track = div().relative().w(px(width)).h(px(height)).flex_none().rounded_full();
    let stretch = if crate::motion::reduced() { 0. } else { crate::motion::KNOB_STRETCH * held };
    crate::motion::transition(id, on as u8 as f32, crate::motion::SLIDE_TO, track, move |track, t| {
        let track = match Theme::glass_on() && crate::theme::glass_ink().is_none() {
            true => crate::glass::tinted(track, 10., Theme::switch_off())
                .children(off_over_liquid(1. - t))
                .child(div().absolute().inset_0().rounded_full().bg(Theme::accent_text()).opacity(t)),
            false => track.bg(crate::motion::mix(if on_sheet { Theme::flat(0.16) } else { Theme::switch_off() }, Theme::accent_text(), t)),
        };
        track
            .when(!on_sheet, |d| d.child(well_top(11.).opacity(1. - t)))
            .child(knob(Theme::on_accent()).absolute().top(px(2.)).left(px(2. + (width - height - stretch) * t)).w(px(grip + stretch)).h(px(grip)))
    })
    .into_any_element()
}

fn knob(fill: Rgba) -> Div {
    div().w(px(16.)).h(px(16.)).rounded_full().bg(fill).shadow(vec![ring(rgba_black(), 0., 2.)])
}

fn rgba_black() -> Rgba {
    gpui::rgba(0x0000004d)
}

/// Segments in a row; the selected one's pill and the pointer's highlight glide between them.
pub fn segmented(id: impl Into<ElementId>) -> crate::glide::Track<Div> {
    let (track, inner) = segment_radii();
    if crate::theme::glass_ink().is_some() {
        let row = div().relative().flex().flex_none().p(px(3.)).rounded(px(track)).bg(Secure::control());
        return crate::glide::track(id, row).pill(move || div().rounded(px(inner)).bg(Secure::surface()).shadow(vec![ring(rgba_black(), 0., 2.)]));
    }
    let row = crate::glass::control(div().relative().flex().flex_none().p(px(1.)).gap(px(2.)).rounded(px(track)).sunken(track), track);
    crate::glide::track(id, row)
        .pill(move || match Theme::glass_on() {
            true => div().rounded(px(inner)).bg(faded(Theme::text(), 0.12)),
            false => div().rounded(px(inner)).bg(Theme::lifted()).raised(inner),
        })
        .hover(move || div().rounded(px(inner)).bg(Theme::hover()))
}

fn segment_radii() -> (f32, f32) {
    if crate::theme::glass_ink().is_some() {
        let track = Theme::radius_row();
        return (track, (track - 3.).max(0.));
    }
    let track = Theme::radius_control(24.);
    (track, (track - 1.).max(0.))
}

pub fn segment(id: impl Into<ElementId>, text: impl Into<SharedString>, selected: bool) -> Hover<Stateful<Div>> {
    let id = id.into();
    let radius = segment_radii().1;
    let on_sheet = crate::theme::glass_ink().is_some();
    let segment = tab_stop(div().id(id.clone()))
        .h(px(22.))
        .px_2p5()
        .flex()
        .items_center()
        .rounded(px(radius))
        .cursor_pointer()
        .text_size(px(TEXT_SMALL))
        .relative()
        .child(spot(selected, radius).pressed(if on_sheet { Secure::pressed() } else { Theme::pressed() }))
        .font_weight(if selected && on_sheet { FontWeight::SEMIBOLD } else { weight(type_scale::ROW) })
        .child(text.into());
    hover_text(id, segment, if selected || on_sheet { Theme::text() } else { Theme::muted() }, Theme::text())
}

/// A segment that cannot be picked: dimmed, with no hover or pressed state.
pub fn disabled_segment(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Stateful<Div> {
    div().id(id).h(px(22.)).px_2p5().flex().items_center().text_size(px(TEXT_SMALL)).text_color(Theme::muted()).opacity(0.4).child(text.into())
}

/// A colour circle; the selected one gets a ring like the macOS accent picker.
pub fn swatch(id: impl Into<ElementId>, color: Rgba, selected: bool, size: f32) -> Hover<Stateful<Div>> {
    let id = id.into();
    let swatch = tab_stop(div().id(id.clone()))
        .w(px(size))
        .h(px(size))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .relative()
        .rounded_full()
        .cursor_pointer()
        .bg(color)
        .child(if selected { ring_outside(2., Theme::text()) } else { ring_outside(1., Theme::ring()) });
    on_pointer(id, swatch, |d, hovered, held| d.opacity(1. - 0.15 * hovered - 0.15 * held))
}

/// What the platform calls showing a file in its folder.
pub const REVEAL: &str = if cfg!(windows) { "Show in File Explorer" } else { "Show in Finder" };
/// The user's computer, as the platform names it.
pub const THIS_DEVICE: &str = if cfg!(windows) { "this PC" } else { "this Mac" };

/// Minimize, maximize and close for a window without a system title bar; macOS draws its own.
pub fn window_controls() -> Option<Div> {
    use gpui::WindowControlArea;
    let control = |id: &'static str, area: WindowControlArea, glyph: gpui::AnyElement, close: bool| {
        div()
            .id(id)
            .w(px(40.))
            .h(px(28.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(Theme::radius_small()))
            .text_color(Theme::muted())
            .hover(move |s| if close { s.bg(gpui::rgb(0xc42b1c)).text_color(gpui::white()) } else { s.bg(Theme::hover()) })
            .occlude()
            .window_control_area(area)
            .child(glyph)
    };
    let line = || div().w(px(10.)).h(px(1.)).bg(Theme::muted());
    let square = || div().w(px(10.)).h(px(10.)).border_1().border_color(Theme::muted());
    cfg!(windows).then(|| {
        div()
            .flex()
            .flex_none()
            .items_center()
            .child(control("window-minimize", WindowControlArea::Min, line().into_any_element(), false))
            .child(control("window-maximize", WindowControlArea::Max, square().into_any_element(), false))
            .child(control("window-close", WindowControlArea::Close, icon(Icon::Close, 14., Theme::muted()).into_any_element(), true))
    })
}

pub fn icon_button(id: impl Into<ElementId>, glyph: Icon, enabled: bool) -> Stateful<Div> {
    let dim = !enabled && crate::theme::glass_ink().is_some();
    icon_frame(id, enabled).when(dim, |d| d.opacity(0.38)).child(icon(glyph, 16., if enabled { Theme::muted() } else { Theme::faint() }))
}

/// `icon_button` for the bare buttons of the sidebar and the toolbar, larger on floating glass.
pub fn chrome_button(id: impl Into<ElementId>, glyph: Icon, enabled: bool) -> Stateful<Div> {
    if !Theme::floats() {
        return icon_button(id, glyph, enabled);
    }
    icon_frame(id, enabled).size(px(30.)).when(!enabled, |d| d.opacity(0.38)).child(icon(
        glyph,
        CHROME_ICON,
        if enabled { Theme::text() } else { Theme::faint() },
    ))
}

pub const CHROME_ICON: f32 = 18.;

/// The least time between two spinner frames: just under 1/30 s, so that 60, 120 and 144 Hz
/// displays all draw the spinner about 30 times a second, every few display frames. Each step
/// redraws the whole window, so the display's full rate would cost several times the CPU.
pub const SPIN_STEP: Duration = Duration::from_millis(30);

static SPIN_EPOCH: std::sync::LazyLock<std::time::Instant> = std::sync::LazyLock::new(std::time::Instant::now);

/// How far through its turn the spinner is now. Not rounded to whole frames: a redraw that comes
/// late would then skip a step.
fn spin_turn(elapsed: Duration) -> f32 {
    (elapsed.as_secs_f32() / crate::motion::SPIN_TURN.as_secs_f32()).fract()
}

/// The reload arrow where its turn is now, for a page that is loading; the caller redraws it
/// every `SPIN_STEP`.
pub fn spinner(size: f32, color: Rgba) -> Svg {
    icon(Icon::Reload, size, color).with_transformation(Transformation::rotate(percentage(spin_turn(SPIN_EPOCH.elapsed()))))
}

pub fn round_button(id: impl Into<ElementId>, size: f32) -> Stateful<Div> {
    let radius = Theme::radius_control(size);
    crate::glass::control(tab_stop(div().id(id)), radius)
        .size(px(size))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(radius))
        .cursor_pointer()
        .relative()
        .child(hover_fill(radius))
}

/// An icon button's frame, for a glyph the caller draws itself, such as a spinning one.
pub fn icon_frame(id: impl Into<ElementId>, enabled: bool) -> Stateful<Div> {
    div()
        .id(id)
        .w(px(28.))
        .h(px(28.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .relative()
        .rounded(px(Theme::radius_row()))
        .when(enabled, |d| tab_stop(d.cursor_pointer().child(press_fill(Theme::radius_row()))))
}

#[derive(Clone)]
pub struct Tooltip {
    text: SharedString,
    keys: Option<SharedString>,
    opener: Option<gpui::WindowId>,
}

impl Tooltip {
    fn card(&self) -> Div {
        let card = glass_surface(Theme::radius_small()).relative().px_2().py(px(3.)).flex().gap_1p5();
        crate::glass::floating(card, Theme::radius_small())
            .text_size(px(TEXT_SMALL))
            .text_color(Theme::text())
            .child(self.text.clone())
            .children(self.keys.clone().map(|keys| div().text_color(Theme::muted()).child(keys)))
    }
}

impl Render for Tooltip {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let under = self.opener.and_then(|opener| crate::glass::page_under(opener, window.bounds()));
        crate::glass::over_page(browser_core::theme::GlassPopup::Small, under, || {
            div().size_full().relative().child(self.card().absolute().top(px(POPOVER_INSET)).left(px(POPOVER_INSET)).shadow(Elevation::Popover.shadow()))
        })
    }
}

/// Where a tooltip's pop-up window is in its life.
enum TooltipPopup {
    Closed,
    Opening,
    Open(AnyWindowHandle),
    /// The tooltip was hidden; a pop-up still opening closes as soon as it is open.
    Gone,
}

/// What GPUI shows as a tooltip: the card, laid out but not painted where GPUI places it, and a
/// pop-up window over that spot that paints it. GPUI draws inside its window, under the native
/// web view, so a card drawn there is cut off where it meets the page.
struct TooltipAnchor {
    tip: Tooltip,
    popup: Rc<RefCell<TooltipPopup>>,
    _watch: [Subscription; 3],
}

thread_local! {
    /// The tooltip on screen; GPUI shows one at a time.
    static SHOWN: RefCell<Option<Rc<RefCell<TooltipPopup>>>> = const { RefCell::new(None) };
}

/// Hides `popup` for good: its anchor stays hovered when a pop-up opens over it or its window
/// moves, and GPUI then keeps the tooltip.
fn close_tooltip(popup: &RefCell<TooltipPopup>, cx: &mut App) {
    if let TooltipPopup::Open(handle) = popup.replace(TooltipPopup::Gone) {
        cx.defer(move |cx| drop(handle.update(cx, |_, window, _| window.remove_window())));
    }
}

/// Hides the tooltip on screen, if any.
fn hide_tooltip(cx: &mut App) {
    if let Some(popup) = SHOWN.take() {
        close_tooltip(&popup, cx);
    }
}

impl TooltipAnchor {
    fn new(tip: Tooltip, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let popup = Rc::new(RefCell::new(TooltipPopup::Closed));
        hide_tooltip(cx);
        SHOWN.set(Some(popup.clone()));
        let release = cx.on_release({
            let popup = popup.clone();
            move |_, cx| close_tooltip(&popup, cx)
        });
        let bounds = cx.observe_window_bounds(window, |this, _, cx| close_tooltip(&this.popup, cx));
        let activation = cx.observe_window_activation(window, |this, _, cx| close_tooltip(&this.popup, cx));
        TooltipAnchor { tip, popup, _watch: [release, bounds, activation] }
    }
}

impl Render for TooltipAnchor {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let (tip, popup) = (self.tip.clone(), self.popup.clone());
        div().invisible().child(self.tip.card()).on_children_prepainted(move |cards, window, cx| {
            // A pop-up window opened while another app is in front would bring Tarn's window up with it.
            let Some(card) = cards.first().filter(|_| engine::app_active() && matches!(*popup.borrow(), TooltipPopup::Closed)) else { return };
            *popup.borrow_mut() = TooltipPopup::Opening;
            let margin = px(POPOVER_INSET);
            let bounds = Bounds::new(window.bounds().origin + card.origin - point(margin, margin), card.size + gpui::size(margin * 2., margin * 2.));
            let (display, shell) = (window.display(cx).map(|d| d.id()), engine::Host::from_window(window));
            let (tip, popup) = (Tooltip { opener: Some(window.window_handle().window_id()), ..tip.clone() }, popup.clone());
            cx.defer(move |cx| {
                let (handle, host) = popup_window(cx, popup_options(bounds, display, false), [POPOVER_INSET; 4], Theme::radius_small(), |_, _| tip);
                if let Some(host) = &host {
                    host.ignore_mouse();
                    if let Some(shell) = &shell {
                        shell.follow(host);
                    }
                }
                let Some(handle) = handle else { return };
                let mut state = popup.borrow_mut();
                if matches!(*state, TooltipPopup::Opening) {
                    *state = TooltipPopup::Open(handle.into());
                } else {
                    drop(handle.update(cx, |_, window, _| window.remove_window()));
                }
            });
        })
    }
}

/// A tooltip for `.tooltip(...)`: a label and, optionally, its shortcut in muted text.
pub fn tooltip(text: impl Into<SharedString>, keys: Option<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let tip = Tooltip { text: text.into(), keys: keys.filter(|k| !k.is_empty()).map(|k| SharedString::from(self::keys(&k))), opener: None };
    move |window, cx| cx.new(|cx| TooltipAnchor::new(tip.clone(), window, cx)).into()
}

/// A borderless pop-up window at `bounds` in screen points, for what must show over the page.
pub fn popup_options(bounds: Bounds<Pixels>, display_id: Option<DisplayId>, focus: bool) -> WindowOptions {
    #[cfg(windows)]
    engine::chromium::open_next_window_inactive(!focus);
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: None,
        focus,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        display_id,
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    }
}

pub fn radio(on: bool) -> Div {
    div()
        .w(px(16.))
        .h(px(16.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded_full()
        .border_1()
        .border_color(if on { Theme::accent() } else { Theme::faint() })
        .when(on, |d| {
            d.relative()
                .bg(Theme::accent())
                .child(ring_outside(2., Theme::accent_soft()))
                .child(div().w(px(6.)).h(px(6.)).rounded_full().bg(Theme::accent_label()))
        })
}

/// A site's initial on its stable tint, standing in for a favicon.
pub fn favicon(host: &str, size: f32) -> Div {
    let letter = host.trim_start_matches("www.").chars().next().map(|c| c.to_uppercase().to_string());
    let base = div().w(px(size)).h(px(size)).flex().flex_none().items_center().justify_center().rounded(px(size * 0.28));
    match letter {
        Some(letter) => base
            .bg(Theme::monogram(host))
            .text_size(px(size * 0.62))
            .font_weight(FontWeight::BOLD)
            .text_color(Theme::on_fill(Theme::monogram(host)))
            .child(letter),
        None => base.bg(Theme::control()),
    }
}

pub fn group() -> Div {
    use crate::glass::GlassExt;
    div()
        .flex()
        .flex_col()
        .rounded(px(Theme::radius_group()))
        .relative()
        .panel(Theme::radius_group(), Theme::panel_row())
        .raised(Theme::radius_group())
        .overflow_hidden()
}

/// The corner of a row's fill where it meets the top or bottom of a `group`.
pub fn group_corner() -> Pixels {
    px((Theme::radius_group() - 1.).max(0.))
}

/// The last row of a `group`, its fill rounded to the group's bottom corners.
pub fn last_row<E: Styled>(row: E) -> E {
    row.rounded_b(group_corner())
}

/// A row's hover and press fill, keeping the group's corners where the row is `first` or `last`.
pub fn row_fill(first: bool, last: bool) -> Hover<Div> {
    let fill = div().when(first, |d| d.rounded_t(group_corner())).when(last, |d| d.rounded_b(group_corner()));
    crate::motion::hover_fill_in(fill, Theme::hover(), Theme::pressed())
}

pub fn row(first: bool) -> Div {
    div()
        .when(first, |d| d.rounded_t(group_corner()))
        .relative()
        .min_h(px(40.))
        .px_3()
        .py_2p5()
        .flex()
        .items_center()
        .gap_3()
        .text_size(px(TEXT))
        .when(!first, |d| d.child(div().absolute().top_0().left(px(12.)).right_0().h(px(1.)).bg(Theme::separator())))
}

/// A row with a wide control that moves under its text when the two do not fit side by side.
pub fn wide_row(first: bool, text: Div, control: impl IntoElement) -> Div {
    row(first).flex_wrap().child(text.min_w(px(200.))).child(control)
}

/// A row that toggles its switch: the whole row is the target, with hover and pressed fills, and
/// a tab stop. `body` is the row's text.
pub fn switch_row(id: impl Into<ElementId>, first: bool, body: impl IntoElement, on: bool) -> Hover<Stateful<Div>> {
    let id = id.into();
    let switch = ElementId::NamedChild(Box::new(id.clone()), "switch".into());
    let (hover, pressed) = (Theme::hover(), Theme::pressed());
    let clear = Rgba { a: 0., ..hover };
    let row = tab_stop(row(first).id(id.clone()).cursor_pointer().child(body));
    on_pointer(id, row, move |row, hovered, held| {
        row.bg(crate::motion::mix(crate::motion::mix(clear, hover, hovered), pressed, held)).child(held_switch(switch.clone(), on, held))
    })
}

/// An interactive list row: one line high (`ROW_HEIGHT`), highlighted while `selected`,
/// otherwise filled on hover and press.
pub fn list_row(id: impl Into<ElementId>, selected: bool) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(ROW_HEIGHT))
        .flex_none()
        .px_2p5()
        .flex()
        .items_center()
        .gap_2p5()
        .relative()
        .rounded(px(Theme::radius_row()))
        .cursor_pointer()
        .child(spot(selected, Theme::radius_row()))
}

/// The text column of a row: shrinks and wraps beside the row's control. `flex_1`'s relative
/// zero basis lets a block parent lay the text out at its unwrapped width, which GPUI then paints
/// over the control.
fn text_column() -> Div {
    div().flex_1().flex_basis(px(0.)).min_w_0()
}

/// A title over a muted detail; the detail wraps.
pub fn text_block(title: impl Into<SharedString>, detail: impl Into<SharedString>) -> Div {
    titled(title.into(), [detail.into()])
}

pub fn titled(title: impl IntoElement, details: impl IntoIterator<Item = SharedString>) -> Div {
    text_column()
        .flex()
        .flex_col()
        .gap_0p5()
        .child(div().font_weight(weight(type_scale::ROW)).child(title))
        .children(details.into_iter().map(|d| div().type_style(type_scale::DETAIL).text_color(Theme::muted()).child(d)))
}

/// `text_block` kept to one line each, cut with an ellipsis, for list rows.
pub fn text_lines(title: impl Into<SharedString>, detail: impl Into<SharedString>) -> Div {
    text_column().flex().flex_col().child(div().one_line(title)).child(div().text_size(px(TEXT_SMALL)).text_color(Theme::muted()).one_line(detail))
}

/// The heading of a group of rows in a pop-up or list, smaller and quieter than `section`.
pub fn caption(title: impl Into<SharedString>) -> Div {
    div().type_style(type_scale::LABEL).text_color(Theme::muted()).child(title.into())
}

/// What a list shows when it has nothing to list.
pub fn empty(text: impl Into<SharedString>) -> Div {
    div().h(px(ROW_HEIGHT + 10.)).flex_none().px_3().flex().items_center().justify_center().text_color(Theme::muted()).child(div().one_line(text))
}

/// Makes `control` reachable with Tab and rings it while it has the keyboard; Enter and Space
/// click it. A mouse press takes the focus off the field or control that had it without giving
/// it to `control`, so the ring shows only for the keyboard. Buttons, segments and swatches are
/// tab stops already; windows that move the focus on Tab are pop-ups and Settings.
pub fn tab_stop<E: InteractiveElement>(control: E) -> E {
    // A click moves no ring onto the control and clears one a Tab left elsewhere, but leaves a
    // text field focused so a button beside it (find's Next, a field's Clear) keeps its keys.
    control.tab_index(0).focus(|s| s.shadow(focus_ring())).on_mouse_down(MouseButton::Left, |_, window, _| {
        if !window.context_stack().iter().any(|c| c.contains("TextInput")) {
            window.blur();
        }
        window.prevent_default();
    })
}

/// The keyboard focus ring: 2 points of the readable accent outside the control, at least 3:1 on
/// the theme's backgrounds.
pub fn focus_ring() -> Vec<BoxShadow> {
    vec![ring(Theme::accent_text(), 2., 0.)]
}

/// The widest a paragraph of help text runs before it wraps.
pub const READABLE_WIDTH: f32 = 600.;

pub fn section(title: impl Into<SharedString>) -> Div {
    div().pt_6().pb_2().px_1().type_style(type_scale::SECTION).text_color(Theme::muted()).child(title.into())
}

/// Text to copy, such as a command or a config snippet: monospaced on a soft fill, with a Copy
/// button named by `tip`.
pub fn code_block(id: impl Into<ElementId>, text: impl Into<SharedString>, tip: &'static str) -> Div {
    let text: SharedString = text.into();
    let copied = text.clone();
    div()
        .w_full()
        .flex()
        .items_start()
        .gap_1()
        .p_2()
        .rounded(px(Theme::radius_small()))
        .bg(Theme::control())
        .child(div().flex_1().min_w_0().font_family(crate::theme::MONO_FONT).text_size(px(TEXT_SMALL)).child(text))
        .child(
            tab_stop(icon_button(id, Icon::Copy, true))
                .tooltip(tooltip(tip, None))
                .on_click(move |_, _, cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string(copied.to_string()))),
        )
}

pub fn note(text: impl Into<SharedString>) -> Div {
    div().pt_1p5().px_1().max_w(px(READABLE_WIDTH)).text_size(px(TEXT_SMALL)).text_color(Theme::muted()).child(text.into())
}

/// A compact icon button for an action on one row of a list, named by its tooltip.
pub fn row_action(id: impl Into<ElementId>, glyph: Icon, tip: impl Into<SharedString>) -> Stateful<Div> {
    icon_frame(id, true).child(icon(glyph, 15., Theme::muted())).tooltip(tooltip(tip, None))
}

/// Hides `control` until the pointer is over the element marked `.group(group)`, or the
/// keyboard reaches it.
pub fn shown_on_hover(control: Stateful<Div>, group: &'static str) -> Stateful<Div> {
    control.opacity(0.).group_hover(group, |s| s.opacity(1.)).focus(|s| s.shadow(focus_ring()).opacity(1.))
}

/// A row's leading glyph on a soft tile.
pub fn leading_icon(glyph: Icon) -> Div {
    div().w(px(28.)).h(px(28.)).flex().flex_none().items_center().justify_center().child(icon(glyph, 15., Theme::muted()))
}

/// What a card of rows shows while it has none: a glyph, one line and, from the caller, an action.
pub fn empty_state(glyph: Icon, text: impl Into<SharedString>) -> Div {
    group()
        .py_5()
        .px_4()
        .items_center()
        .gap_2()
        .child(div().w(px(36.)).h(px(36.)).flex().items_center().justify_center().rounded_full().bg(Theme::control()).child(icon(glyph, 16., Theme::muted())))
        .child(div().max_w(px(READABLE_WIDTH - 120.)).text_center().text_size(px(TEXT_SMALL)).text_color(Theme::muted()).child(text.into()))
}

#[cfg(test)]
mod tests {
    #[test]
    fn windows_chords_keep_a_plus_key() {
        assert_eq!(super::windows_caps("Ctrl++"), ["Ctrl", "+"]);
        assert_eq!(super::windows_caps("Ctrl+Shift+S"), ["Ctrl", "Shift", "S"]);
        assert_eq!(super::windows_caps("+"), ["+"]);
    }

    #[test]
    fn shortcuts_split_into_one_cap_per_key() {
        if cfg!(windows) {
            assert_eq!(super::key_caps("⇧⌘S"), ["Ctrl", "Shift", "S"]);
        } else {
            assert_eq!(super::key_caps("⇧⌘S"), ["⇧", "⌘", "S"]);
            assert_eq!(super::key_caps("⌘F5"), ["⌘", "F5"]);
        }
        assert!(super::key_caps("").is_empty());
    }

    #[test]
    fn the_spinner_turns_evenly_with_time() {
        use std::time::Duration;
        assert_eq!(super::spin_turn(Duration::ZERO), 0.);
        let turn = |ms| super::spin_turn(Duration::from_millis(ms));
        assert!((turn(225) - 0.25).abs() < 1e-4 && (turn(450) - 0.5).abs() < 1e-4, "a late redraw lands where the turn is, not a step behind");
        assert!(turn(900) < 1e-4, "a full turn starts over");
    }

    #[test]
    fn shortcuts_read_as_the_platform_writes_them() {
        let cases = [
            ("⇧⌘J", "Ctrl+Shift+J"),
            ("⌘,", "Ctrl+,"),
            ("⌥⌘G", "Ctrl+Alt+G"),
            ("⌃1", "Alt+1"),
            ("⌃⌘N", "Alt+Shift+N"),
            ("⌃⌘F", "F11"),
            ("⌃⇥", "Ctrl+Tab"),
            ("⌃⇟", "Ctrl+Page Down"),
            ("⌥⌘←", "Ctrl+Alt+Left"),
            ("⌘⌫", "Ctrl+Backspace"),
            ("Esc", "Esc"),
            ("⌘[  ⌘]", "Ctrl+[  Ctrl+]"),
            ("⇧-click", "Shift+click"),
            ("⌘-", "Ctrl+-"),
            ("Ctrl+T", "Ctrl+T"),
        ];
        for (glyphs, windows) in cases {
            assert_eq!(super::keys(glyphs), if cfg!(windows) { windows } else { glyphs });
        }
    }
}
