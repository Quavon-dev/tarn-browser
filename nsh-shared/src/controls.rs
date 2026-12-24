// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::motion::Smooth;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};

use browser_core::toast::Tone;
use nsh_base::{ButtonElement, Input, button, input};
use nsh_core::AccessibilityActionDef;
use nsh_core::element::IntoProp;
use nsh_core::prelude::*;

use crate::icons;
use crate::motion::{KNOB_STRETCH, POP, PRESS, SETTLE, SLIDE_TO, SPRING_DAMPING, ms, pressed, reduced, transition_ms};
use crate::theme::{Paint, SYSTEM_FONT, Secure, TEXT, TEXT_SMALL, Theme, faded, glow, secure_lit, secure_raise, secure_sink, tint_edge};
use browser_core::type_scale::{self, Style};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Density {
    Touch,
    Desktop,
}

struct Metrics {
    target: f32,
    text: f32,
    pill_height: f32,
    segment_height: f32,
    switch_row: f32,
    track: (f32, f32),
    thumb: f32,
    icon: f32,
}

const TOUCH: Metrics =
    Metrics { target: 44., text: TEXT + TOUCH_STEP, pill_height: 44., segment_height: 44., switch_row: 44., track: (51., 31.), thumb: 27., icon: 20. };

const MAX_SEGMENTS_IN_ROW: usize = 4;

/// How much larger touch sets every size of the type scale.
pub const TOUCH_STEP: f32 = 2.;

/// The group's padding around its segments and the gap between them, so their corners stay concentric.
const SEGMENT_INSET: f32 = 4.;

const DESKTOP: Metrics = Metrics { target: 28., text: TEXT, pill_height: 26., segment_height: 22., switch_row: 40., track: (34., 20.), thumb: 16., icon: 16. };

static DESKTOP_DENSITY: AtomicBool = AtomicBool::new(false);

pub fn set_density(density: Density) {
    DESKTOP_DENSITY.store(density == Density::Desktop, Ordering::Relaxed);
}

pub fn density() -> Density {
    if DESKTOP_DENSITY.load(Ordering::Relaxed) { Density::Desktop } else { Density::Touch }
}

fn metrics() -> &'static Metrics {
    match density() {
        Density::Touch => &TOUCH,
        Density::Desktop => &DESKTOP,
    }
}

pub fn target_size() -> f32 {
    metrics().target
}

pub fn icon_size() -> f32 {
    metrics().icon
}

pub fn label(content: impl IntoReactive<SharedString>) -> Text {
    text(content).text_size(px(metrics().text)).text_color(Theme::text)
}

/// `content` in one of the shared type scale's styles, a step larger on touch.
pub fn typeset(content: impl IntoReactive<SharedString>, style: Style) -> Text {
    let step = if density() == Density::Touch { TOUCH_STEP } else { 0. };
    text(content).text_size(px(style.size + step)).font_weight(FontWeight(style.weight))
}

pub fn pressable<M>(name: impl IntoProp<Option<SharedString>, M>, press: impl Fn() + 'static) -> ButtonElement {
    tab_stop(button().accessibility_label(name).on_press(press).smooth().hover(|s| s.bg(Theme::hover())).active(|s| pressed(s.bg(Theme::pressed()))))
}

/// A button reached with Tab: ringed while the keyboard focus shows on it, dimmed while disabled.
pub fn tab_stop(button: ButtonElement) -> ButtonElement {
    button.focus_visible(|s| s.ring(px(2.)).ring_color(Theme::accent_text())).disabled_style(|s| s.opacity(0.45))
}

pub fn icon_button<M>(icon: impl IntoElement, name: impl IntoProp<Option<SharedString>, M>, press: impl Fn() + 'static) -> ButtonElement {
    icon_frame(name, press).0.child(icon)
}

/// `icon_button` on Liquid Glass while it is on, for a toolbar.
pub fn glass_icon_button<M>(icon: impl IntoElement, name: impl IntoProp<Option<SharedString>, M>, press: impl Fn() + 'static) -> ButtonElement {
    let (button, radius) = icon_frame(name, press);
    button.child(crate::glass::backdrop(radius, Theme::surface)).child(icon)
}

/// `icon_button`, or with `glass` `glass_icon_button`, that also answers a long press, a
/// secondary click and a screen reader's action named `held`. It is a view, as a `Button` keeps
/// every press to itself, so a hold on one never reaches a view around it.
pub fn hold_icon_button(
    icon: impl IntoElement,
    name: impl Into<SharedString>,
    glass: bool,
    press: impl Fn() + 'static,
    (held, hold): (&'static str, impl Fn() + Clone + 'static),
) -> View {
    let m = metrics();
    let touch = density() == Density::Touch;
    let radius = if touch { Theme::radius_control(m.target) } else { Theme::radius_row() };
    let (secondary, assisted) = (hold.clone(), hold.clone());
    view()
        .accessible(true)
        .role(AccessibilityRole::Button)
        .label(name.into())
        .accessibility_actions(vec![AccessibilityActionDef { name: HELD_ACTION.into(), label: Some(held.into()) }])
        .on_accessibility_action(move |action: &str| {
            if action == HELD_ACTION {
                assisted()
            }
        })
        .on_press(press)
        .on_long_press(hold)
        .on_context_menu(move |_: &ContextMenuEvent| secondary())
        .smooth()
        .hover(|s| s.bg(Theme::hover()))
        .active(|s| pressed(s.bg(Theme::pressed())))
        .focus_visible(|s| s.ring(px(2.)).ring_color(Theme::accent_text()))
        .w(px(m.target))
        .h(px(m.target))
        .items_center()
        .justify_center()
        .rounded(px(radius))
        .text_color(move || if touch { Theme::text() } else { Theme::muted() })
        .when(glass, |v| v.child(crate::glass::backdrop(radius, Theme::surface)))
        .child(icon)
}

const HELD_ACTION: &str = "held";

fn icon_frame<M>(name: impl IntoProp<Option<SharedString>, M>, press: impl Fn() + 'static) -> (ButtonElement, f32) {
    let m = metrics();
    let button = pressable(name, press).w(px(m.target)).h(px(m.target)).items_center().justify_center();
    match density() {
        Density::Touch => (button.rounded(px(Theme::radius_control(m.target))).text_color(Theme::text), Theme::radius_control(m.target)),
        Density::Desktop => (button.rounded(px(Theme::radius_row())).text_color(Theme::muted), Theme::radius_row()),
    }
}

fn pill_button(name: String, glyph: Option<&str>, press: impl Fn() + 'static, primary: bool) -> ButtonElement {
    let m = metrics();
    pill_frame(name.clone(), press, primary)
        .children(glyph.map(|g| view().text_color(Theme::muted).child(icons::icon(g, m.text))))
        .child(pill_text(name, primary))
}

pub(crate) fn pill_frame(name: String, press: impl Fn() + 'static, primary: bool) -> ButtonElement {
    let m = metrics();
    let button = if primary {
        tab_stop(
            button()
                .accessibility_label(name)
                .on_press(press)
                .smooth()
                .hover(|s| if Theme::liquid().is_some() { s.opacity(0.88) } else { s.bg(Theme::accent_hover()) })
                .active(|s| pressed(if Theme::liquid().is_some() { s.opacity(0.7) } else { s.bg(Theme::accent_pressed()) })),
        )
    } else {
        pressable(name, press)
    }
    .flex_row()
    .items_center()
    .justify_center()
    .gap_1p5()
    .style_with(|s| if Theme::liquid().is_some() && !Theme::outlined() { s } else { s.shadow(Theme::raise()) })
    .bg(move || match (Theme::liquid(), primary) {
        (Some(_), _) => Theme::clear(),
        (None, true) => Theme::accent(),
        (None, false) => Theme::control(),
    })
    .child(if primary {
        crate::glass::filled_backdrop(Theme::radius_control(m.pill_height), Theme::accent)
    } else {
        crate::glass::backdrop(Theme::radius_control(m.pill_height), Theme::surface)
    });
    match density() {
        Density::Touch => button.min_h(px(m.pill_height)).px_4().rounded(px(Theme::radius_control(m.pill_height))),
        Density::Desktop => button.h(px(m.pill_height)).px_3().rounded(px(Theme::radius_control(m.pill_height))),
    }
}

pub(crate) fn pill_text(name: impl IntoReactive<SharedString>, primary: bool) -> Text {
    let text = label(name);
    if primary { text.font_weight(FontWeight::MEDIUM).text_color(crate::glass::on_accent) } else { text }
}

pub fn secure_button(name: impl Into<String>, press: impl Fn() + 'static, primary: bool) -> ButtonElement {
    let name: String = name.into();
    let m = metrics();
    let fill = if primary { Secure::accent() } else { Secure::control() };
    let button = button()
        .accessibility_label(name.clone())
        .on_press(press)
        .flex_row()
        .items_center()
        .justify_center()
        .gap_1p5()
        .shadow(if primary { secure_raise().into_iter().chain([glow(fill)]).collect() } else { secure_raise() })
        .bg(fill)
        .smooth()
        .hover(move |s| if primary { s.opacity(0.88) } else { s.bg(Secure::hover()) })
        .active(move |s| pressed(if primary { s.opacity(0.7) } else { s.bg(Secure::pressed()) }));
    let button = tab_stop(button);
    let text = text(name).text_size(px(m.text)).font_family(SYSTEM_FONT).text_color(if primary { Theme::on_fill(Secure::accent()) } else { Secure::text() });
    match density() {
        Density::Touch => button.min_h(px(m.pill_height)).px_4().rounded(px(Theme::radius_control(m.pill_height))),
        Density::Desktop => button.h(px(m.pill_height)).px_3().rounded(px(Theme::radius_control(m.pill_height))),
    }
    .child(if primary { text.font_weight(FontWeight::MEDIUM) } else { text })
}

/// `icon_pill` in the fixed palette and sunk like the address field, for a Shield level
/// (threat model S29).
pub fn secure_icon_pill(glyph: &str, name: impl Into<String>, press: impl Fn() + 'static) -> ButtonElement {
    let name: String = name.into();
    let m = metrics();
    let button = tab_stop(
        button()
            .accessibility_label(name.clone())
            .on_press(press)
            .flex_row()
            .items_center()
            .justify_center()
            .gap_1p5()
            .bg(Secure::chip())
            .shadow(secure_sink())
            .smooth()
            .hover(|s| s.bg(Secure::hover()))
            .active(|s| pressed(s.bg(Secure::pressed()))),
    )
    .text_color(Secure::muted())
    .child(icons::icon(glyph, m.text))
    .child(text(name).text_size(px(m.text)).font_family(SYSTEM_FONT).text_color(Secure::muted()));
    match density() {
        Density::Touch => button.min_h(px(m.pill_height)).px_4().rounded_full(),
        Density::Desktop => button.h(px(m.pill_height)).px_3().rounded(px(m.pill_height / 2.)),
    }
}

pub fn secure_ghost(name: impl Into<String>, press: impl Fn() + 'static) -> ButtonElement {
    let name: String = name.into();
    let m = metrics();
    tab_stop(
        button()
            .accessibility_label(name.clone())
            .on_press(press)
            .items_center()
            .justify_center()
            .h(px(m.pill_height))
            .px_3()
            .rounded(px(Theme::radius_control(m.pill_height)))
            .smooth()
            .hover(|s| s.bg(Secure::hover()))
            .active(|s| pressed(s.bg(Secure::pressed()))),
    )
    .child(text(name).text_size(px(m.text)).font_family(SYSTEM_FONT).font_weight(FontWeight::MEDIUM).text_color(Secure::text()))
}

pub fn secure_surface(radius: f32) -> View {
    view().rounded(px(radius)).bg(Secure::surface()).shadow(secure_raise()).text_color(Secure::text()).font_family(SYSTEM_FONT).overflow_hidden()
}

pub fn lit_secure_surface(radius: f32, lift: (f32, f32)) -> View {
    view().rounded(px(radius)).bg(Secure::surface()).shadow(secure_lit(lift)).text_color(Secure::text()).font_family(SYSTEM_FONT).overflow_hidden()
}

pub fn warning_head(glyph: &str, color: Rgba, heading: String, site: String) -> View {
    view().flex_row().items_center().gap_3().child(tinted_tile(glyph, 40., color)).child(
        view()
            .flex_col()
            .flex_1()
            .min_w(px(0.))
            .gap(px(2.))
            .child(typeset(heading, type_scale::TITLE).font_weight(FontWeight::SEMIBOLD).font_family(SYSTEM_FONT).text_color(Secure::text()))
            .child(typeset(site, type_scale::BODY).font_weight(FontWeight::MEDIUM).font_family(SYSTEM_FONT).text_color(Secure::muted()).truncate()),
    )
}

pub fn warning_band(row: bool) -> View {
    let band = view().gap_2().px_6().py_3().rounded_bl(px(Theme::radius_card())).rounded_br(px(Theme::radius_card())).bg(Secure::hover());
    if row { band.flex_row().flex_wrap().items_center() } else { band }
}

pub fn stopped_chip(count: String) -> View {
    let tint = Secure::success();
    view()
        .flex_row()
        .flex_none()
        .items_center()
        .gap_1()
        .h(px(20.))
        .px(px(7.))
        .rounded_full()
        .bg(faded(tint, 0.13))
        .text_color(tint)
        .accessible(true)
        .label(format!("{count} stopped on this site"))
        .child(icons::icon(icons::SHIELD, 11.))
        .child(typeset(count, type_scale::LABEL).font_weight(FontWeight::SEMIBOLD).font_family(SYSTEM_FONT).text_color(tint))
}

pub fn tinted_tile(source: &str, size: f32, color: Rgba) -> View {
    view()
        .w(px(size))
        .h(px(size))
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px((size * 0.28).round()))
        .bg_linear(deg(180.))
        .gradient_from(faded(color, 0.26))
        .gradient_to(faded(color, 0.1))
        .shadow(vec![tint_edge(color)])
        .text_color(color)
        .child(icons::icon(source, (size * 0.5).round()))
}

pub fn glowing_tile(source: &str, size: f32, color: Rgba) -> View {
    tinted_tile(source, size, color).shadow(vec![tint_edge(color), glow(color)])
}

pub fn pill(name: impl Into<String>, press: impl Fn() + 'static) -> ButtonElement {
    pill_button(name.into(), None, press, false)
}

pub fn icon_pill(glyph: &str, name: impl Into<String>, press: impl Fn() + 'static) -> ButtonElement {
    pill_button(name.into(), Some(glyph), press, false)
}

pub fn accent_pill(name: impl Into<String>, press: impl Fn() + 'static) -> ButtonElement {
    pill_button(name.into(), None, press, true)
}

pub fn pill_grid(pills: Vec<ButtonElement>) -> View {
    let mut pills = pills.into_iter().map(|p| p.flex_1().min_w_0().into_element());
    let mut grid = view().flex_col().gap_2();
    while let Some(first) = pills.next() {
        let second = pills.next().unwrap_or_else(|| view().flex_1().into_element());
        grid = grid.child(view().flex_row().gap_2().child(first).child(second));
    }
    grid
}

pub type Segment = (String, Box<dyn Fn() -> bool>, Box<dyn Fn()>);

/// The control's id, where its thumb stood and when.
type Pressed = (String, (f32, f32), std::time::Instant);

thread_local! {
    static SEGMENT_PRESSED: std::cell::RefCell<Option<Pressed>> = const { std::cell::RefCell::new(None) };
}

/// Where the thumb of the segmented control named `key` stood when one of its segments was pressed
/// just now, for the same control built again by that press.
fn pressed_from(key: &str) -> Option<(f32, f32)> {
    SEGMENT_PRESSED.with_borrow(|p| p.as_ref().filter(|(k, _, at)| k == key && at.elapsed() < crate::motion::GLIDE).map(|(_, span, _)| *span))
}

/// Segments side by side with a thumb under the chosen one; `id` tells this control from every
/// other on screen, so its thumb glides on its own.
pub fn segmented(id: impl Into<String>, options: Vec<Segment>) -> View {
    let m = metrics();
    let touch = density() == Density::Touch;
    let key: String = id.into();
    let thumb = crate::motion::Pill::from(pressed_from(&key));
    let inset = if touch { SEGMENT_INSET } else { 2. };
    let track = Theme::radius_control(m.segment_height + 2. * inset);
    let key = Rc::new(key);
    let frames = signal(vec![None::<Bounds<Points>>; options.len()]);
    let mut picks: Vec<Rc<dyn Fn() -> bool>> = Vec::new();
    let segments: Vec<AnyElement> = options
        .into_iter()
        .enumerate()
        .map(|(ix, (name, chosen, press))| {
            let chosen: Rc<dyn Fn() -> bool> = Rc::from(chosen);
            picks.push(chosen.clone());
            let selected = chosen.clone();
            let bold = chosen.clone();
            let size = if touch { TEXT } else { TEXT_SMALL };
            let key = key.clone();
            let press = move || {
                if let Some(span) = untracked(|| thumb.get()) {
                    SEGMENT_PRESSED.set(Some(((*key).clone(), span, std::time::Instant::now())));
                }
                press();
            };
            let segment = pressable(name.clone(), press)
                .flex_grow(1.)
                .min_h(px(m.segment_height))
                .px(px(12.))
                .items_center()
                .justify_center()
                .rounded(px((track - inset).max(0.)))
                .selected(move || selected())
                .child(
                    text(name)
                        .text_size(px(size))
                        .style_when(move || bold(), |s| s.font_weight(FontWeight::MEDIUM))
                        .text_color(move || if chosen() { Theme::text() } else { Theme::muted() }),
                );
            view()
                .flex_grow(1.)
                .flex_row()
                .on_layout(move |b: &Bounds<Points>| {
                    if frames.with_untracked(|f| f[ix]) != Some(*b) {
                        frames.update(|f| f[ix] = Some(*b));
                    }
                })
                .child(segment)
                .into_element()
        })
        .collect();
    let chosen = computed(move || {
        let ix = picks.iter().position(|chosen| chosen())?;
        Some((ix, frames.with(|f| f[ix])?))
    });
    let target = computed(move || chosen.get().map(|(_, b)| b));
    effect(move || {
        if let Some((ix, b)) = chosen.get() {
            untracked(|| thumb.to(ix as u64, b.origin.x.0, b.origin.x.0 + b.size.width.0));
        }
    });
    let thumb = view()
        .absolute()
        .left(move || px(thumb.get().map_or(0., |(start, _)| start)))
        .w(move || px(thumb.get().map_or(0., |(start, end)| end - start)))
        .top(move || px(target.get().map_or(0., |b| b.origin.y.0)))
        .h(move || px(target.get().map_or(0., |b| b.size.height.0)))
        .opacity(move || f32::from(u8::from(target.get().is_some())))
        .rounded(px((track - inset).max(0.)))
        .bg(Theme::lifted)
        .raised()
        .pointer_events(PointerEvents::None);
    let many = segments.len() > MAX_SEGMENTS_IN_ROW;
    let group = view().flex_row().when(!many, |v| v.flex_wrap()).p(px(inset)).gap(px(inset));
    // The glass goes in before the segments, so it lies under them.
    let group = crate::glass::behind(group.rounded(px(track)).sunken(), track, Theme::surface, || false).child(thumb).children(segments);
    if many { view().child(scroll().horizontal().scrollbar(false).child(group.min_w(relative(1.)))) } else { group }
}

pub fn choices(name: impl Into<String>, options: Vec<Segment>) -> View {
    let name = name.into();
    if in_menu(density(), options.iter().map(|(option, ..)| option.as_str())) { select(name, options) } else { segmented(name, options) }
}

/// On touch, segments share the row's width, so only more of them than fit in one row go in a menu.
fn in_menu<'a>(density: Density, options: impl ExactSizeIterator<Item = &'a str>) -> bool {
    match density {
        Density::Touch => options.len() > MAX_SEGMENTS_IN_ROW,
        Density::Desktop => browser_core::settings::in_menu(options),
    }
}

pub fn select(name: impl Into<String>, options: Vec<Segment>) -> View {
    let m = metrics();
    let name: String = name.into();
    let open = signal(false);
    let anchor = element_ref();
    let options = Rc::new(options);
    let chosen: Rc<dyn Fn() -> String> = {
        let options = options.clone();
        Rc::new(move || options.iter().find(|(_, chosen, _)| chosen()).map_or_else(|| "Custom".to_owned(), |(option, ..)| option.clone()))
    };
    let (spoken, shown) = (chosen.clone(), chosen);
    let chip = view()
        .w(px(18.))
        .h(px(18.))
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(Theme::radius_control(18.)))
        .bg(Theme::accent)
        .text_color(Theme::accent_label)
        .child(icons::icon(icons::CHEVRONS_UP_DOWN, 11.));
    let button = pressable(move || Some(SharedString::from(format!("{name}: {}", spoken()))), move || open.set(true))
        .element_ref(&anchor)
        .flex_row()
        .items_center()
        .gap_2()
        .h(px(m.pill_height))
        .pl_3()
        .pr_1()
        .rounded(px(Theme::radius_control(m.pill_height)))
        .bg(Theme::control)
        .raised()
        .child(label(move || SharedString::from(shown())).flex_1())
        .child(chip);
    let menu = move || {
        open.get().then(|| {
            let close = move || open.set(false);
            let rows = crate::sidebar::menu_list(|| {
                view().flex_col().children(
                    options
                        .iter()
                        .enumerate()
                        .map(|(ix, (option, chosen, _))| {
                            let options = options.clone();
                            crate::sidebar::menu_check(option.clone(), chosen(), move || {
                                open.set(false);
                                (options[ix].2)();
                            })
                            .when(density() == Density::Touch, |row| row.h(px(m.target)))
                        })
                        .collect::<Vec<_>>(),
                )
            });
            crate::popover::popover(crate::popover::Anchor::Below(anchor, Align::End), crate::popover::SELECT_WIDTH, close, view().p_1().child(rows))
        })
    };
    view().child(button).child(dynamic(menu))
}

pub fn switch_row(name: impl Into<String>, on: impl Fn() -> bool + Copy + 'static, toggle: impl Fn() + 'static) -> ButtonElement {
    switch_with(None, name.into(), on, toggle)
}

pub fn glyph_switch(glyph: &'static str, name: impl Into<String>, on: impl Fn() -> bool + Copy + 'static, toggle: impl Fn() + 'static) -> ButtonElement {
    switch_with(Some(glyph), name.into(), on, toggle)
}

fn switch_with(glyph: Option<&'static str>, name: String, on: impl Fn() -> bool + Copy + 'static, toggle: impl Fn() + 'static) -> ButtonElement {
    let m = metrics();
    let spoken = name.clone();
    let held = crate::motion::Tween::new(0.);
    let hold = move |down: bool| held.to(f32::from(u8::from(down)), if down { PRESS } else { SETTLE });
    let stretch = move || held.get() * KNOB_STRETCH;
    tab_stop(button())
        .flex_row()
        .items_center()
        .min_h(px(m.switch_row))
        .px_3()
        .accessibility_label(move || SharedString::from(format!("{spoken}: {}", if on() { "On" } else { "Off" })))
        .role(AccessibilityRole::Switch)
        .selected(on)
        .smooth()
        .hover(|s| s.bg(Theme::hover()))
        .active(|s| s.bg(Theme::pressed()))
        .on_press_down(move || hold(true))
        .on_press_up(move || hold(false))
        .on_press(move || {
            crate::motion::animate_next(crate::motion::POP);
            crate::haptics::play(browser_core::haptics::Event::Toggle);
            toggle();
        })
        .gap(px(10.))
        .children(glyph.map(|g| view().text_color(Theme::muted).child(icons::icon(g, GLYPH))))
        .child(label(name).flex_1())
        .child(switch_track(on, stretch))
}

/// A switch's track and knob, which slides across as `on` changes and stretches by `stretch`.
pub fn switch_track(on: impl Fn() -> bool + Copy + 'static, stretch: impl Fn() -> f32 + Copy + 'static) -> View {
    let m = metrics();
    let (width, height) = m.track;
    let knob = sliding_knob(move || if on() { width - height } else { 0. });
    view()
        .w(px(width))
        .h(px(height))
        .flex_none()
        .p(px((height - m.thumb) / 2.))
        .rounded_full()
        .flex_row()
        .bg(move || if on() { Theme::accent_text() } else { Theme::switch_off() })
        .style_with(move |s| if on() { s } else { s.shadow(Theme::sink()) })
        .transition_colors()
        .duration(move || transition_ms(POP))
        .child(
            view()
                .w(move || px(m.thumb + stretch()))
                .ml(move || px(if on() { -stretch() } else { 0. }))
                .h(px(m.thumb))
                .rounded_full()
                .bg(Theme::on_accent())
                .shadow(Theme::elevation(1., 2.))
                .bind_translate_x(&knob),
        )
}

fn sliding_knob(at: impl Fn() -> f32 + 'static) -> AnimatedValue {
    let knob = animated_value(untracked(&at));
    effect(move || {
        let to = at();
        if reduced() {
            knob.set(to);
        } else {
            drop(knob.spring(to, Spring::new(ms(SLIDE_TO)).damping_ratio(SPRING_DAMPING)));
        }
    });
    knob
}

pub const GLYPH: f32 = 15.;

pub fn glyph_row(glyph: &'static str, name: impl Into<String>) -> View {
    view()
        .flex_row()
        .items_center()
        .gap(px(10.))
        .px_3()
        .min_h(px(metrics().switch_row))
        .child(view().text_color(Theme::muted).child(icons::icon(glyph, GLYPH)))
        .child(label(name.into()).flex_1())
}

/// A small heading over a list, such as the sidebar's, in sentence case.
pub fn small_label(name: &str) -> Text {
    typeset(name.to_owned(), type_scale::LABEL).text_color(Theme::faint)
}

pub fn keys_of(shortcut: &str) -> Vec<String> {
    let (body, plus) = match shortcut.strip_suffix("++") {
        Some(rest) => (rest, true),
        None => (shortcut, false),
    };
    body.split('+').filter(|k| !k.is_empty()).map(str::to_owned).chain(plus.then(|| "+".to_owned())).collect()
}

pub fn key_caps(shortcut: &str) -> View {
    let caps: Vec<AnyElement> = keys_of(shortcut)
        .into_iter()
        .map(|key| cap().bg(Theme::control).raised().child(typeset(key, type_scale::LABEL).text_color(Theme::muted)).into_element())
        .collect();
    view().flex_row().items_center().gap(px(3.)).accessibility_elements_hidden(true).children(caps)
}

pub fn key_cap_on(key: &str, color: Rgba) -> View {
    cap().accessibility_elements_hidden(true).bg(faded(color, 0.18)).child(typeset(key.to_owned(), type_scale::LABEL).text_color(faded(color, 0.85)))
}

pub fn return_hint() -> Option<View> {
    (density() == Density::Desktop).then(|| key_cap_on("\u{21a9}", Theme::on_fill(Secure::accent())))
}

fn cap() -> View {
    view().min_w(px(18.)).h(px(18.)).px(px(4.)).items_center().justify_center().rounded(px(4.))
}

pub fn hint_label(key: &str, does: &str) -> String {
    format!("{}: {does}", keys_of(key).join(" "))
}

pub fn key_hint(key: &str, does: &str) -> View {
    view()
        .accessible(true)
        .label(hint_label(key, does))
        .flex_row()
        .items_center()
        .gap(px(5.))
        .child(key_caps(key))
        .child(text(does.to_owned()).text_size(px(TEXT_SMALL)).text_color(Theme::faint))
}

pub fn tip(name: &str, side: Placement) -> nsh_base::TooltipElement {
    let bubble = view().px_2().py_1().rounded(px(Theme::radius_small())).surface();
    nsh_base::tooltip().placement(side).child(bubble.child(text(name.to_owned()).text_size(px(TEXT_SMALL)).text_color(Theme::text)))
}

pub fn site_tile(icon: Option<String>, host: &str, size: f32) -> View {
    let tile = view().w(px(size)).h(px(size)).flex_none().rounded(px(size * 0.28)).overflow_hidden().items_center().justify_center();
    if let Some(icon) = icon {
        return tile.child(image(icon).w(px(size)).h(px(size)));
    }
    let letter = host.trim_start_matches("www.").chars().find(|c| c.is_alphanumeric()).map(|c| c.to_uppercase().to_string()).unwrap_or_default();
    if letter.is_empty() {
        return tile.bg(Theme::control());
    }
    let fill = Theme::monogram(host);
    tile.bg(fill).child(text(letter).text_size(px((size * 0.62).round())).font_weight(FontWeight::BOLD).text_color(Theme::on_fill(fill)))
}

pub const START_MARK: f32 = 40.;
const PIN_TILE: f32 = 40.;
const QUICK_CELL: f32 = 72.;

/// A pinned tab under the start card: its name, its site, its icon and what opens it.
pub type Pin = (String, String, Option<String>, Box<dyn Fn()>);

/// The pinned tabs as big tiles under the start card (`browser_core::sidebar::start_pins`);
/// nothing without one.
pub fn start_pins(pins: Vec<Pin>) -> Option<View> {
    let tiles: Vec<AnyElement> = pins
        .into_iter()
        .map(|(name, host, icon, press)| {
            pressable(name.clone(), press)
                .flex_1()
                .min_w(px(0.))
                .items_center()
                .gap(px(7.))
                .px_1()
                .pt(px(10.))
                .pb(px(8.))
                .rounded(px(Theme::radius_group()))
                .child(view().rounded(px(PIN_TILE * 0.28)).raised().child(site_tile(icon, &host, PIN_TILE)))
                .child(typeset(name, type_scale::DETAIL).text_color(Theme::muted).number_of_lines(1_u32))
                .into_element()
        })
        .collect();
    (!tiles.is_empty()).then(|| view().w_full().flex_row().gap(px(10.)).children(tiles))
}

pub type QuickTile = (String, String, Option<String>, Rc<dyn Fn(bool)>, Option<Rc<dyn Fn()>>);

pub fn quick_links(frame: impl Fn(View) -> View + 'static, read: impl Fn() -> Option<(Vec<QuickTile>, Option<Rc<dyn Fn()>>)> + 'static) -> AnyElement {
    let (hovered, focused) = (signal(false), signal(false));
    let cell = |name: String, tile: View| {
        view()
            .accessible(true)
            .role(AccessibilityRole::Button)
            .label(name.clone())
            .focusable(true)
            .focus_visible(|s| s.ring(px(2.)).ring_color(Theme::accent_text()))
            .smooth()
            .hover(|s| s.bg(Theme::hover()))
            .active(|s| pressed(s.bg(Theme::pressed())))
            .w(px(QUICK_CELL))
            .items_center()
            .gap(px(7.))
            .px_1()
            .pt(px(10.))
            .pb(px(8.))
            .rounded(px(Theme::radius_group()))
            .child(tile)
            .child(typeset(name, type_scale::DETAIL).text_color(Theme::muted).number_of_lines(1_u32))
    };
    dynamic(move || {
        let (tiles, add) = read()?;
        if tiles.is_empty() {
            return None;
        }
        let mut cells: Vec<AnyElement> = tiles
            .into_iter()
            .map(|(name, host, icon, open, menu)| {
                let tile = view().rounded(px(PIN_TILE * 0.28)).raised().child(site_tile(icon, &host, PIN_TILE));
                let middle = open.clone();
                let cell = cell(name, tile).on_press(move |e: &PressEvent| open(e.modifiers.ctrl || e.modifiers.cmd)).on_mouse_up(move |e: &MouseEvent| {
                    if e.button == Some(MouseButton::Middle) {
                        middle(true);
                    }
                });
                match menu {
                    Some(menu) => {
                        let context = menu.clone();
                        cell.on_long_press(move || menu()).on_context_menu(move |_: &ContextMenuEvent| context()).into_element()
                    }
                    None => cell.into_element(),
                }
            })
            .collect();
        cells.extend(add.map(|add| {
            let shown = move || hovered.get() || focused.get();
            let tile = view()
                .w(px(PIN_TILE))
                .h(px(PIN_TILE))
                .items_center()
                .justify_center()
                .rounded(px(PIN_TILE * 0.28))
                .raised()
                .text_color(Theme::muted)
                .child(icons::icon(icons::PLUS, 18.));
            cell(browser_core::quick_links::ADD.to_owned(), tile)
                .on_press(move |_: &PressEvent| add())
                .on_focus(move || focused.set(true))
                .on_blur(move || focused.set(false))
                .opacity(move || if shown() { 1_f32 } else { 0_f32 })
                .translate_y(move || px(if shown() { 0. } else { crate::motion::RISE }))
                .transition()
                .duration(|| transition_ms(POP))
                .ease_out()
                .into_element()
        }));
        Some(
            frame(view())
                .flex_row()
                .flex_wrap()
                .justify_center()
                .gap(px(10.))
                .on_mouse_enter(move |_: &MouseEvent| hovered.set(true))
                .on_mouse_leave(move |_: &MouseEvent| hovered.set(false))
                .children(cells),
        )
    })
}

pub fn section(name: impl IntoReactive<SharedString>) -> Text {
    let header = typeset(name, type_scale::SECTION).text_color(Theme::muted);
    match density() {
        Density::Touch => header.pt_3(),
        Density::Desktop => header.pt_5().pb_2(),
    }
}

/// A settings section's heading with one short line on what it holds.
pub fn section_with(name: impl Into<String>, description: impl Into<String>) -> View {
    let description: String = description.into();
    view().gap(px(2.)).child(section(name.into())).when(!description.is_empty(), |v| v.child(hint(description)))
}

/// `control` inside a group with its short explanation right under it.
/// A row of a group with a note under its control, and the group's line under both.
pub fn described(control: impl IntoElement, note: impl IntoReactive<SharedString>) -> View {
    view().relative().child(control).child(view().px_3().pb_2().child(hint(note))).child(crate::grouped::rule())
}

pub fn described_more(control: impl IntoElement, note: impl Into<SharedString>, more: impl Into<SharedString>) -> View {
    view().relative().child(control).child(view().px_3().pb_2().child(note_more(note, more))).child(crate::grouped::rule())
}

pub fn note_more(note: impl Into<SharedString>, more: impl Into<SharedString>) -> View {
    let open = signal(false);
    let more: SharedString = more.into();
    let mark = pressable(move || Some(SharedString::from(if open.get() { "Show Less" } else { "Show More" })), move || open.update(|o| *o = !*o))
        .w(px(18.))
        .h(px(18.))
        .flex_none()
        .items_center()
        .justify_center()
        .rounded_full()
        .text_color(move || if open.get() { Theme::accent_text() } else { Theme::faint() })
        .child(icons::icon(icons::INFO, 13.));
    let line = view().flex_row().items_center().gap_1().child(hint(note.into()).flex_shrink(1.)).child(mark);
    view().gap_1().child(line).child(dynamic(move || open.get().then(|| hint(more.clone()))))
}

/// A compact icon button for a row's action; `name` is what assistive technology and the
/// tooltip say.
pub fn code_block(code: String, copy: &str) -> View {
    let copied = code.clone();
    view()
        .flex_row()
        .gap_1()
        .p_2()
        .rounded(px(Theme::radius_small()))
        .bg(Theme::raised())
        .child(text(code).font_family("monospace").text_size(px(TEXT_SMALL)).text_color(Theme::text()).selectable(true).flex_1().min_w(px(0.)))
        .child(row_action(icons::COPY, copy, move || drop(set_clipboard_text(copied.clone()))))
}

pub fn row_action(glyph: &str, name: impl Into<String>, press: impl Fn() + 'static) -> ButtonElement {
    let name: String = name.into();
    let icon = view().size_full().items_center().justify_center().child(icons::icon(glyph, icon_size()));
    let mut button = icon_button(icon, name.clone(), press);
    if density() == Density::Desktop {
        button = button.tooltip(tip(&name, Placement::Top));
    }
    button.flex_none()
}

/// The button that opens a list's editor for a new entry.
pub fn add_button(name: impl Into<String>, press: impl Fn() + 'static) -> ButtonElement {
    icon_pill(icons::PLUS, name, press)
}

/// The card an "Add …" or edit button reveals: its title, then the fields given to it.
pub fn editor(title: impl Into<String>) -> View {
    group().p_3().gap_2().child(label(title.into()).font_weight(FontWeight::SEMIBOLD))
}

/// Save and Cancel under an editor.
pub fn editor_actions(save: impl Fn() + 'static, cancel: impl Fn() + 'static) -> View {
    view().flex_row().justify_end().gap_2().child(pill("Cancel", cancel)).child(accent_pill("Save", save))
}

/// What a list shows while it has no rows: an icon, one line and the action that fills it.
pub fn empty(glyph: &str, line: impl IntoReactive<SharedString>, action: Option<ButtonElement>) -> View {
    view()
        .items_center()
        .gap_2()
        .px_4()
        .py_5()
        .child(view().text_color(Theme::faint).child(icons::icon(glyph, 22.)))
        .child(label(line).text_color(Theme::muted).text_center())
        .children(action)
}

pub use crate::confirm::{confirm, secure_confirm};

pub fn empty_state(content: impl IntoReactive<SharedString>) -> Text {
    label(content).text_color(Theme::muted).text_center().px_4().py_6()
}

/// Small muted text under a control: what it does or why it cannot.
pub fn hint(content: impl IntoReactive<SharedString>) -> Text {
    typeset(content, type_scale::DETAIL).text_color(Theme::muted)
}

pub fn field(name: &'static str, value: impl Fn() -> String + 'static, set: impl Fn(&str) + 'static) -> Input {
    input()
        .value(value)
        .on_change(move |v: &str| set(v))
        .label(name)
        .placeholder(name)
        .placeholder_color(Theme::faint)
        .w_full()
        .px(px(8.))
        .py(px(6.))
        .rounded(px(Theme::radius_row()))
        .sunken()
        .text_color(Theme::text())
}

pub fn signal_field(name: &'static str, value: Signal<String>) -> Input {
    field(name, move || value.get(), move |v| value.set(v.to_owned()))
}

/// A row of a pane's list: its title and a line of detail; the actions it is given wrap under
/// the title where the width is too narrow for both.
pub fn list_row(ix: usize, title: impl Into<String>, detail: impl Into<String>) -> View {
    row_frame(ix).child(row_text(title.into(), detail.into()).flex_1().min_w(px(120.)))
}

/// A `list_row` whose title and detail open it when pressed.
pub fn open_row(ix: usize, title: impl Into<String>, detail: impl Into<String>, name: impl Into<String>, open: impl Fn() + 'static) -> View {
    row_frame(ix).pl_1().child(
        pressable(name.into(), open).flex_1().min_w(px(120.)).px_2().py_1().rounded(px(Theme::radius_row())).child(row_text(title.into(), detail.into())),
    )
}

fn row_frame(ix: usize) -> View {
    view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_1()
        .px_3()
        .py_1()
        .min_h(px(metrics().switch_row))
        .relative()
        .when(ix > 0, |v| v.child(crate::grouped::rule_above()))
}

pub fn row_text(title: String, detail: String) -> View {
    view()
        .py_1()
        .child(typeset(title, type_scale::ROW).text_color(Theme::text).number_of_lines(1_u32))
        .when(!detail.is_empty(), |v| v.child(hint(detail).number_of_lines(1_u32)))
}

/// Rows that share one raised card, without an outline; it clips, so the `grouped::rule` under
/// its last row does not show.
pub fn group() -> View {
    view().flex_col().rounded(px(Theme::radius_group())).bg(Theme::panel_row).raised().overflow_hidden()
}

pub fn glyph_tile(source: &str, size: f32, fill: impl Fn() -> Rgba + 'static, color: impl Fn() -> Rgba + 'static) -> View {
    view()
        .w(px(size))
        .h(px(size))
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px((size * 0.27).round()))
        .bg(fill)
        .text_color(color)
        .child(crate::icons::icon(source, (size * 0.55).round()))
}

pub fn surface(radius: f32) -> View {
    view().rounded(px(radius)).surface()
}

pub fn card() -> View {
    surface(Theme::radius_panel()).flex_col()
}

/// A toast as a pill: its tone's icon on a dot, ready for the message, its action and `toast_close`.
pub fn toast(tone: Tone) -> View {
    let (glyph, color) = match tone {
        Tone::Info => (crate::icons::INFO, Theme::muted()),
        Tone::Undo => (crate::icons::UNDO_2, Theme::accent_text()),
        Tone::Success => (crate::icons::CIRCLE_CHECK, Theme::success()),
        Tone::Warning => (crate::icons::TRIANGLE_ALERT, Theme::warning()),
    };
    let dot = view().w(px(24.)).h(px(24.)).flex_none().items_center().justify_center().rounded_full().bg(faded(color, 0.16)).text_color(color);
    view()
        .flex_row()
        .items_center()
        .gap(px(10.))
        .min_h(px(44.))
        .pl(px(9.))
        .pr(px(6.))
        .py_1()
        .rounded(px(Theme::radius_control(44.)))
        .surface()
        .child(dot.child(crate::icons::icon(glyph, 13.)))
}

/// A toast's action: a raised chip, so it reads as the one thing to press.
pub fn toast_action(name: impl Into<String>, press: impl Fn() + 'static) -> ButtonElement {
    let name: String = name.into();
    let m = metrics();
    pressable(name.clone(), press)
        .flex_none()
        .items_center()
        .justify_center()
        .min_h(px(m.pill_height.min(32.)))
        .px(px(11.))
        .rounded(px(Theme::radius_control(m.pill_height.min(32.))))
        .bg(Theme::control)
        .raised()
        .child(label(name).font_weight(FontWeight::MEDIUM).text_color(Theme::accent_text))
}

/// A toast's close button, ringed by the time `clock` has left; a toast without one gets the bare ring.
pub fn toast_close(clock: impl Fn() -> Option<browser_core::toast::Countdown> + 'static, press: impl Fn() + 'static) -> ButtonElement {
    let clock = computed(clock);
    let now = signal(std::time::Instant::now());
    crate::motion::paced(std::time::Duration::from_millis(50), move || {
        if clock.with_untracked(|c| c.is_some_and(|c| c.running())) {
            now.set(std::time::Instant::now());
        }
    });
    let ring = |share: f32| crate::icons::picture(&crate::sidebar::ring_markup(share), 26., 26.);
    pressable("Dismiss", press)
        .flex_none()
        .w(px(metrics().target))
        .h(px(metrics().target))
        .items_center()
        .justify_center()
        .rounded_full()
        .child(view().absolute().inset_0().items_center().justify_center().text_color(Theme::hairline).child(ring(1.)))
        .child(dynamic(move || {
            let share = clock.get()?.share(now.get());
            Some(view().absolute().inset_0().items_center().justify_center().text_color(Theme::accent_text).child(ring(share)))
        }))
        .child(view().text_color(Theme::muted).child(crate::icons::icon(crate::icons::CLOSE, 11.)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_choices_that_do_not_fit_go_in_a_menu() {
        let engines = || browser_core::command::ENGINES.iter().map(|e| e.name).collect::<Vec<_>>();
        let sleep = browser_core::settings::sleep_after_options();
        assert!(in_menu(Density::Touch, engines().into_iter()));
        assert!(!in_menu(Density::Touch, sleep.clone().into_iter()));
        assert!(in_menu(Density::Desktop, sleep.into_iter()));
        assert!(!in_menu(Density::Desktop, ["Next", "Previous"].into_iter()));
    }

    #[test]
    fn touch_controls_reach_the_minimum_target_and_desktop_keeps_the_macos_sizes() {
        assert_eq!(density(), Density::Touch);
        assert_eq!((metrics().target, metrics().pill_height, metrics().switch_row, metrics().text), (44., 44., 44., TEXT + TOUCH_STEP));
        set_density(Density::Desktop);
        assert_eq!((metrics().target, metrics().pill_height, metrics().segment_height, metrics().text), (28., 26., 22., TEXT));
        set_density(Density::Touch);
    }

    #[test]
    fn shortcuts_split_into_key_caps() {
        assert_eq!(keys_of("Ctrl+Shift+Y"), ["Ctrl", "Shift", "Y"]);
        assert_eq!(keys_of("Ctrl++"), ["Ctrl", "+"]);
        assert_eq!(keys_of("F5"), ["F5"]);
        assert!(keys_of("").is_empty());
    }

    #[test]
    fn a_key_hint_speaks_the_key_and_what_it_does() {
        assert_eq!(hint_label("Enter", "Open"), "Enter: Open");
        assert_eq!(hint_label("Ctrl+Shift+Y", "Downloads"), "Ctrl Shift Y: Downloads");
    }
}
