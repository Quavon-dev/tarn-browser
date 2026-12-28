// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use browser_core::gesture::{self as moves, Across, Axis, Step, Swipe};
use browser_core::haptics::Event;
use browser_core::hints::Gesture;
use browser_core::tabs::TabKey;
use nsh_core::prelude::*;
use nsh_core::{AccessibilityActionDef, TouchEvent, TouchPhase};
use serde_json::Value;
use tarn_nsh_shared::haptics::play;
use tarn_nsh_shared::icons as glyphs;
use tarn_nsh_shared::motion as m;
use tarn_nsh_shared::motion::Grows;

use super::super::{Screen, Ui, above_keyboard, bars, phone, small};
use super::{FOLLOW, PressStyle, Swiping, held, hint, light, page_shown, round, settle, spring};
use crate::theme::{ICON, Secure, TEXT_SMALL, TEXT_TITLE, TOUCH_TARGET, Theme, themed};

const ROW: f32 = 58.;
const PLUS_WIDTH: f32 = 112.;
const PAGE_PILL_MAX: f32 = 440.;
const INNER: f32 = 36.;
const INNER_GLYPH: f32 = 16.;
const HANDLE: f32 = 26.;
const EDGE: (f32, f32) = (5., 4.);
const BADGE: f32 = 18.;
const SQUARE_RADIUS: f32 = 14.;
const BADGE_TEXT: f32 = 11.;
const SWAP_OUT: Duration = Duration::from_millis(120);
const FADE: Duration = Duration::from_millis(160);

pub(in crate::ui) fn bottom(ui: Ui) -> impl IntoElement {
    #[derive(Clone, Copy, PartialEq)]
    enum Mode {
        Typing,
        Handle,
        Full,
    }
    let typed = m::Rise::new(move || ui.editing.get(), true);
    let mode = computed(move || {
        if typed.visible() {
            Mode::Typing
        } else if ui.collapsed.get() && page_shown(ui) && !phone::over_page(ui) {
            Mode::Handle
        } else {
            Mode::Full
        }
    });
    let scene = computed(move || moves::Scene {
        tab: ui.read(|s| s.model.active),
        loading: ui.read(|s| s.active_page().is_some_and(|p| p.loading)),
        typing: ui.editing.get(),
        covered: ui.screen.get() != Screen::Browse,
    });
    effect(move || {
        let scene = scene.get();
        if FOLLOW.with(|f| f.borrow_mut().seen(scene)) && ui.collapsed.get_untracked() {
            tuck(ui, false);
        }
    });
    dynamic(move || match (m::reduced(), mode.get()).1 {
        Mode::Typing if phone::on(ui) => view().h(px(phone::BAR)).into_element(),
        Mode::Typing => typing(ui, typed).into_element(),
        Mode::Handle => handle(ui).into_element(),
        Mode::Full => full(ui).into_element(),
    })
}

fn typing(ui: Ui, typed: m::Rise) -> View {
    view()
        .px_2()
        .pt_2()
        .style_with(above_keyboard)
        .bg(Theme::surface)
        .border_t_1()
        .border_color(Theme::hairline)
        .rises(typed)
        .child(view().flex_row().items_center().gap_1().child(view().flex_1().child(bars::address_pill(ui))).child(bars::cancel_button(ui)))
}

#[derive(Default)]
struct Origin {
    pill: Cell<bool>,
    on_page: Cell<bool>,
}

fn sideways(ui: Ui, row: View, slide: AnimatedValue, origin: Rc<Origin>) -> View {
    let width = Rc::new(Cell::new(0.));
    let laid = width.clone();
    let (fade, turns) = (animated_value(1.), Rc::new(Cell::new(0)));
    let (live, pin) = (animated_value(1.), animated_value(0.));
    let (started, picked) = (origin.clone(), origin.clone());
    row.on_layout(move |b: &Bounds<Points>| laid.set(b.size.width.0))
        .on_touch(move |e: &TouchEvent| {
            if e.phase == TouchPhase::Start {
                started.on_page.set(started.pill.replace(false));
            }
        })
        .claim_touches(TouchClaim::on_pan(PanActivation::horizontal(px(moves::SLOP), px(moves::SLOP))))
        .pan_values(Some(&slide), None)
        .on_pan_start(move |_: &PanEvent| {
            if picked.on_page.get() {
                ui.page_slide.stay();
                ui.swiping.set(None);
            } else {
                turns.set(turns.get() + 1);
                follow(ui, Swiping { slide, fade, live, pin, previous: None, next: None, turn: turns.get() });
            }
        })
        .on_pan_end(move |e: &PanEvent| {
            let across = (!e.cancelled).then(|| moves::across(origin.on_page.get(), (e.translation.x.0, e.velocity_x), width.get(), history(ui)));
            match across.flatten() {
                Some(Across::Switch(swipe)) => switch(ui, swipe, slide, width.get()),
                Some(Across::Step(step)) => {
                    settle(slide);
                    hint::done(ui, Gesture::Switch);
                    go(ui, step);
                }
                None => spring_back(ui, slide),
            }
        })
}

fn follow(ui: Ui, swiping: Swiping) {
    let (active, previous, next) = ui.read(|s| {
        let (order, active) = (s.model.visible_tab_order(), s.model.active);
        (active, moves::neighbour(&order, active, Swipe::Previous), moves::neighbour(&order, active, Swipe::Next))
    });
    swiping.fade.set(1.);
    swiping.live.set(1.);
    swiping.pin.set(0.);
    if page_shown(ui) && !m::reduced() && active.is_some_and(|key| ui.pane(key).is_none()) {
        ui.page_slide.lead(previous.is_some(), next.is_some());
    }
    ui.swiping.set(Some(Swiping { previous, next, ..swiping }));
}

fn followed(ui: Ui, turn: u64) {
    if ui.swiping.get_untracked().is_some_and(|s| s.turn == turn) {
        ui.page_slide.stay();
        ui.swiping.set(None);
    }
}

fn spring_back(ui: Ui, slide: AnimatedValue) {
    let Some(turn) = ui.swiping.get_untracked().map(|s| s.turn) else { return settle(slide) };
    spawn(async move {
        slide.spring(0., spring()).await;
        followed(ui, turn);
    });
}

fn history(ui: Ui) -> (bool, bool) {
    ui.read(|s| s.active_page().map_or((false, false), |p| (p.back, p.forward)))
}

fn go(ui: Ui, step: Step) {
    let (back, forward) = history(ui);
    let command = match step {
        Step::Back if back => "back",
        Step::Forward if forward => "forward",
        _ => return,
    };
    light();
    ui.act_on_screen(|s| s.active_command(command, Value::Null));
}

fn upright(ui: Ui, bar: View, rise: AnimatedValue, collapsed: bool) -> View {
    let top = -2. * moves::MAX_LIFT;
    let bar = if m::reduced() { bar } else { bar.bind_translate_y(&rise.interpolate(&[top, 0.], &[moves::lift(top), 0.])) };
    bar.claim_touches(TouchClaim::on_pan(PanActivation::vertical(px(moves::SLOP), px(moves::SLOP)))).pan_values(None, Some(&rise)).on_pan_end(
        move |e: &PanEvent| {
            settle(rise);
            if e.cancelled {
                return;
            }
            let overview = super::overview(ui);
            match moves::released(Axis::Upright, (e.translation.x.0, e.translation.y.0), (e.velocity_x, e.velocity_y), 0., collapsed) {
                Some(Swipe::Collapse) if overview => back_to_page(ui),
                Some(_) if overview => {}
                Some(Swipe::Overview) => {
                    hint::done(ui, Gesture::Overview);
                    play(Event::Overview);
                    ui.show(Screen::Tabs);
                }
                Some(Swipe::Collapse) => fold(ui, true),
                Some(Swipe::Restore) => fold(ui, false),
                _ => {}
            }
        },
    )
}

fn switch(ui: Ui, swipe: Swipe, slide: AnimatedValue, width: f32) {
    let Some(key) = ui.read(|s| moves::neighbour(&s.model.visible_tab_order(), s.model.active, swipe)) else { return spring_back(ui, slide) };
    hint::done(ui, Gesture::Switch);
    play(Event::Snap);
    let following = ui.swiping.get_untracked();
    let reduced = m::reduced();
    let away = if swipe == Swipe::Next { -width } else { width };
    spawn(async move {
        if reduced {
            slide.set(0.);
        } else {
            slide.timing(away, m::ms(SWAP_OUT), Easing::EaseIn).await;
        }
        ui.page_slide.stay();
        if let Some(s) = following {
            s.pin.set(if reduced { 0. } else { away });
            s.live.set(0.);
        }
        ui.act(|s| {
            s.activate(key);
            Vec::new()
        });
        if !reduced {
            slide.set(-away * 0.6);
            settle(slide);
        }
        if let Some(s) = following {
            s.fade.timing(0., m::ms(FADE), Easing::EaseOut).await;
            followed(ui, s.turn);
        }
    });
}

fn back_to_page(ui: Ui) {
    light();
    ui.show(Screen::Browse);
}

fn fold(ui: Ui, collapse: bool) {
    light();
    FOLLOW.with(|f| f.borrow_mut().folded());
    tuck(ui, collapse);
}

fn tuck(ui: Ui, collapse: bool) {
    m::animate_next(m::SLIDE);
    ui.collapsed.set(collapse);
}

pub(in crate::ui) fn scrolled(ui: Ui, key: TabKey, y: f32, end: bool) {
    let shrinks = || !untracked(|| phone::on(ui)) || ui.read_data(|s| s.switch_on(browser_core::prefs::SHRINK_BAR));
    if !ui.gesture.get_untracked() || ui.read(|s| s.model.active != Some(key)) || !shrinks() {
        return;
    }
    if let Some(collapse) = FOLLOW.with(|f| f.borrow_mut().scrolled(y, end, ui.collapsed.get_untracked())) {
        tuck(ui, collapse);
    }
}

fn full(ui: Ui) -> View {
    hint::watch(ui);
    let phone = phone::on(ui);
    let (slide, rise) = (ui.page_slide.slide, animated_value(0.));
    cleanup(move || {
        ui.page_slide.stay();
        slide.set(0.);
        ui.swiping.set(None);
    });
    let origin = Rc::new(Origin::default());
    let touched = origin.clone();
    let overview = computed(move || super::overview(ui));
    let page = computed(move || page_shown(ui) && !overview.get());
    let near = computed(move || {
        ui.read(|s| {
            let at = |swipe| moves::neighbour(&s.model.visible_tab_order(), s.model.active, swipe).is_some();
            (at(Swipe::Previous), at(Swipe::Next))
        })
    });
    let reach = 1000.;
    let sliding = move || {
        let touched = touched.clone();
        dynamic(move || {
            let (previous, next) = near.get();
            let pill = view().flex_1().items_center();
            let pill = if m::reduced() {
                pill
            } else {
                pill.bind_translate_x(&slide.interpolate(&[-reach, 0., reach], &[moves::follow(-reach, next), 0., moves::follow(reach, previous)]))
                    .bind_opacity(&slide.interpolate(&[-320., 0., 320.], &[0.35, 1., 0.35]))
            };
            let touched = touched.clone();
            pill.child(themed(move || if phone { floating(ui, page, touched.clone()) } else { centre(ui, page, touched.clone()) }))
        })
    };
    let row = if phone {
        let whole = move || !phone::settings_shown(ui);
        let left_handed = move || ui.read_data(|s| s.switch_on(browser_core::prefs::LEFT_HANDED));
        view()
            .flex_row()
            .items_center()
            .style_when(left_handed, |s| s.flex_row_reverse())
            .h(px(phone::KNOB))
            .mt(px(10.))
            .mb(px(phone::BAR - 10. - phone::KNOB))
            .px_4()
            .gap(px(10.))
            .child(when(whole, move || phone::tabs_button(ui)))
            .child(when(whole, move || view().flex_1().child(sliding())).otherwise(|| view().flex_1()))
            .child(phone::end_button(ui))
    } else {
        view()
            .flex_row()
            .items_center()
            .h(px(ROW))
            .px_4()
            .gap_3()
            .child(themed(move || if overview.get() { done(ui).into_element() } else { stack(ui).into_element() }))
            .child(sliding())
            .child(themed(move || menu_button(ui)))
    };
    let bar = view()
        .test_id("gesture-bar")
        .relative()
        .on_touch(move |_: &nsh_core::TouchEvent| ui.hint.set(None))
        .style_when(!phone, |s| s.pb_safe_area())
        .bg(move || match (page.get(), overview.get()) {
            _ if phone => Theme::clear(),
            (true, _) if super::super::page_beneath(ui) => Theme::clear(),
            (true, _) => Theme::surface(),
            (false, true) => Theme::surface().opacity(0.),
            (false, false) => Theme::surface().opacity(0.55),
        })
        .style_when(!phone, |s| s.border_t_1())
        .border_color(move || if page.get() && !super::super::page_beneath(ui) { Theme::hairline() } else { Theme::hairline().opacity(0.) })
        .child(when(move || phone && page.get() && !overview.get() && phone::plus_bar(ui), move || view().items_center().child(phone::capsule(ui, 2., true))))
        .child(sideways(ui, row, slide, origin).pan_enabled(move || !overview.get()))
        .child(hint::callout(ui));
    let bar = if m::reduced() { bar.bind_motion(&m::fade_in()) } else { bar };
    upright(ui, bar, rise, false)
}

fn handle(ui: Ui) -> View {
    if phone::on(ui) {
        let bar = held("Show Toolbar").on_press(move || fold(ui, false)).items_center().bind_motion(&m::fade_in()).child(phone::capsule(
            ui,
            phone::CAPSULE_BOTTOM,
            false,
        ));
        return upright(ui, bar, animated_value(0.), true);
    }
    let host = bars::resting(ui);
    let beneath = move || super::super::page_beneath(ui);
    let capsule = view().rounded(px(HANDLE / 2.));
    let capsule = if untracked(beneath) {
        tarn_nsh_shared::glass::secure(capsule.bg(Secure::chip), || HANDLE / 2., Secure::chip).child(over_page(ui, HANDLE / 2., Secure::chip))
    } else {
        capsule
    };
    let bar = held("Show Toolbar")
        .on_press(move || fold(ui, false))
        .min_h(px(TOUCH_TARGET))
        .justify_center()
        .pb_safe_area()
        .bg(move || if beneath() { Theme::clear() } else { Theme::surface() })
        .border_t_1()
        .border_color(move || if beneath() { Theme::clear() } else { Theme::hairline() })
        .bind_motion(&m::fade_in())
        .items_center()
        .child(
            capsule.h(px(HANDLE)).px(px(HANDLE / 2.)).items_center().justify_center().child(
                small(host)
                    .number_of_lines(1)
                    .text_color(move || if host().starts_with("Not Secure") { Secure::warning() } else { Secure::muted() })
                    .font_family(crate::theme::SYSTEM_FONT),
            ),
        );
    upright(ui, bar, animated_value(0.), true)
}

fn stack(ui: Ui) -> impl IntoElement {
    let count = computed(move || ui.read(|s| s.tab_count()));
    let shown = computed(move || {
        let (private, active) = ui.read(|s| (s.model.private(), s.model.active));
        (count.get(), private, active.filter(|_| page_shown(ui)).and_then(|key| super::still(ui, key)))
    });
    let radius = Theme::radius_tile().min(SQUARE_RADIUS);
    let button = held(move || SharedString::from(format!("Tabs {}", count.get()))).w(px(TOUCH_TARGET)).h(px(TOUCH_TARGET)).rounded(px(radius)).smooth_press();
    behind(button, radius)
        .child(over_page(ui, radius, Theme::surface))
        .on_press(move || {
            play(Event::Overview);
            ui.toggle(Screen::Tabs);
        })
        .child(dynamic(move || {
            let (count, private, still) = shown.get();
            thumb(count, private, still, radius)
        }))
}

fn done(ui: Ui) -> impl IntoElement {
    glassy(round("Back to Page").bg(Theme::control()).border_1().border_color(Theme::hairline()))
        .on_press(move || back_to_page(ui))
        .child(view().text_color(Theme::text()).child(glyphs::icon(glyphs::CHEVRON_DOWN, ICON)))
}

fn glassy(button: View) -> View {
    behind(button, Theme::radius_control(TOUCH_TARGET))
}

fn over_page(ui: Ui, radius: f32, color: impl Fn() -> Rgba + 'static) -> View {
    tarn_nsh_shared::glass::veil(radius, color, move || page_shown(ui) && super::super::page_beneath(ui))
}

fn behind(button: View, radius: f32) -> View {
    tarn_nsh_shared::glass::behind(button, radius, Theme::surface, || false)
}

fn thumb(count: usize, private: bool, still: Option<Arc<str>>, radius: f32) -> View {
    let number = |size: f32, color: Rgba| text(count.to_string()).text_size(px(size)).font_weight(FontWeight::BOLD).text_color(color);
    let shot = view().absolute().inset_0().rounded(px(radius)).overflow_hidden().border_1().border_color(Theme::hairline()).shadow(Theme::elevation(1., 4.));
    let shot = match &still {
        Some(png) => shot.bg(Theme::page()).child(image(SharedString::from(png.clone())).w_full().h_full().object_top()),
        None if private => shot.bg(Theme::control()).items_center().justify_center().child(number(TEXT_SMALL, Theme::muted())),
        None => shot
            .bg(if Theme::liquid().is_some() { Theme::clear() } else { Theme::surface() })
            .items_center()
            .justify_center()
            .child(number(TEXT_SMALL, Theme::text())),
    };
    let mut stack = view().w(px(TOUCH_TARGET)).h(px(TOUCH_TARGET)).relative().pointer_events(PointerEvents::None);
    if count > 1 {
        stack = stack.child(
            view()
                .absolute()
                .top(px(EDGE.1))
                .bottom(px(EDGE.1))
                .left(px(-EDGE.0))
                .right(px(EDGE.0))
                .rounded(px((radius - 2.).max(0.)))
                .bg(Theme::raised())
                .border_1()
                .border_color(Theme::muted().opacity(0.6)),
        );
    }
    stack = stack.child(shot);
    if still.is_some() {
        stack = stack.child(
            view()
                .absolute()
                .right(px(-6.))
                .bottom(px(-5.))
                .min_w(px(BADGE))
                .h(px(BADGE))
                .px(px(4.))
                .rounded(px(BADGE / 2.))
                .items_center()
                .justify_center()
                .bg(Theme::text())
                .border_2()
                .border_color(Theme::surface())
                .child(number(BADGE_TEXT, Theme::surface())),
        );
    }
    stack
}

fn menu_button(ui: Ui) -> impl IntoElement {
    glassy(round("Menu").bg(Theme::control()).border_1().border_color(Theme::hairline()))
        .on_press(move || {
            light();
            ui.toggle(Screen::Menu);
        })
        .element_ref(&ui.popovers.menu)
        .on_long_press(move || bars::hold_menu(ui))
        .child(over_page(ui, Theme::radius_control(TOUCH_TARGET), Theme::surface))
        .child(view().text_color(Theme::text()).child(glyphs::icon(glyphs::ELLIPSIS, ICON)))
}

fn centre(ui: Ui, page: Memo<bool>, origin: Rc<Origin>) -> AnyElement {
    dynamic(move || if page.get() { page_pill(ui, origin.clone()).into_element() } else { plus_pill(ui).into_element() })
}

fn new_tab(ui: Ui) {
    light();
    if untracked(|| phone::on(ui)) && ui.read(|s| s.new_tab_reuses() || s.switch_on(browser_core::prefs::NEW_TAB_START_PAGE)) {
        if !ui.read(|s| s.new_tab_reuses()) {
            ui.act(|s| {
                s.new_tab(None);
                Vec::new()
            });
        }
        return ui.show(Screen::Browse);
    }
    bars::open_new_tab(ui);
}

fn new_burner(ui: Ui) {
    if ui.read(|s| s.in_burner() || <crate::data::Data as crate::data::Platform>::private_process()) {
        return;
    }
    play(Event::LongPress);
    ui.act(|s| {
        s.open_burner();
        Vec::new()
    });
    ui.show(Screen::Browse);
}

fn plus_pill(ui: Ui) -> impl IntoElement {
    held("New Tab")
        .w(px(PLUS_WIDTH))
        .h(px(TOUCH_TARGET))
        .items_center()
        .justify_center()
        .rounded(px(Theme::radius_control(TOUCH_TARGET)))
        .bg(move || if Theme::liquid().is_some() { Theme::clear() } else { Theme::control() })
        .border_1()
        .border_color(move || match (bars::mode_name(ui).is_some(), Theme::liquid().is_some()) {
            (true, _) => Secure::warning(),
            (false, true) => Theme::clear(),
            (false, false) => Theme::hairline(),
        })
        .child(tarn_nsh_shared::glass::backdrop(Theme::radius_control(TOUCH_TARGET), Theme::surface))
        .smooth_press()
        .bind_motion(&m::pop_in())
        .on_press(move || new_tab(ui))
        .on_long_press(move || new_burner(ui))
        .child(view().text_color(Theme::text()).child(glyphs::icon(glyphs::PLUS, ICON)))
}

fn inner(name: impl IntoReactive<SharedString>, press: impl Fn() + 'static) -> View {
    held(name)
        .w(px(INNER))
        .h(px(INNER))
        .hit_slop(Edges::all(px((TOUCH_TARGET - INNER) / 2.)))
        .items_center()
        .justify_center()
        .rounded_full()
        .smooth_press()
        .on_press(press)
}

fn page_pill(ui: Ui, origin: Rc<Origin>) -> impl IntoElement {
    let warned = super::super::cert::warned(ui);
    let host = bars::resting(ui);
    let loading = move || ui.read(|s| s.active_page().is_some_and(|p| p.loading));
    let address = held(move || SharedString::from(format!("Address: {}", host())))
        .flex_1()
        .min_w_0()
        .h_full()
        .justify_center()
        .rounded_full()
        .smooth_press()
        .on_press(move || {
            light();
            ui.edit_address();
        })
        .on_long_press(move || super::super::page_history::ask(ui, None))
        .accessibility_actions(
            [("back", "Back"), ("forward", "Forward")]
                .map(|(name, label)| AccessibilityActionDef { name: name.into(), label: Some(label.into()) })
                .into_iter()
                .chain(super::super::page_history::actions())
                .collect::<Vec<_>>(),
        )
        .on_accessibility_action(move |action: &str| match action {
            "back" => go(ui, Step::Back),
            "forward" => go(ui, Step::Forward),
            other => super::super::page_history::act_on(ui, other),
        })
        .child(
            view().flex_row().items_center().justify_center().gap_1().min_w_0().child(bars::private_label(ui)).child(
                text(host)
                    .min_w_0()
                    .flex_shrink(1.)
                    .text_center()
                    .number_of_lines(1)
                    .text_size(px(TEXT_TITLE))
                    .text_color(move || if warned() { Secure::warning() } else { Secure::text() })
                    .opacity(move || if loading() { 0.6_f32 } else { 1. }),
            ),
        );
    view()
        .on_touch(move |e: &TouchEvent| {
            if e.phase == TouchPhase::Start {
                origin.pill.set(true);
            }
        })
        .flex_row()
        .items_center()
        .w_full()
        .max_w(px(PAGE_PILL_MAX))
        .h(px(TOUCH_TARGET))
        .px(px((TOUCH_TARGET - INNER) / 2.))
        .rounded_full()
        .bg(Secure::chip)
        .border_1()
        .border_color(move || if bars::mode_name(ui).is_some() { Secure::warning() } else { Secure::hairline() })
        .font_family(crate::theme::SYSTEM_FONT)
        .map(|v| tarn_nsh_shared::glass::secure(v, || TOUCH_TARGET / 2., Secure::chip))
        .child(over_page(ui, TOUCH_TARGET / 2., Secure::chip))
        .bind_motion(&m::pop_in())
        .child(
            inner(
                move || bars::shield_look(ui).2,
                move || {
                    light();
                    ui.show(Screen::Shield);
                },
            )
            .child(dynamic(move || {
                let (glyph, tint, _) = bars::shield_look(ui);
                view().text_color(tint).child(glyphs::icon(glyph, INNER_GLYPH))
            })),
        )
        .child(address)
        .child(inner("New Tab", move || new_tab(ui)).child(view().text_color(Secure::text()).child(glyphs::icon(glyphs::PLUS, INNER_GLYPH))))
}

fn floating(ui: Ui, page: Memo<bool>, origin: Rc<Origin>) -> AnyElement {
    dynamic(move || {
        Some(if super::overview(ui) || page.get() && phone::plus_bar(ui) {
            phone::wide_pill("New tab", Some(glyphs::PLUS), move || new_tab(ui)).on_long_press(move || new_burner(ui)).into_element()
        } else if page.get() {
            floating_pill(ui, origin.clone()).into_element()
        } else {
            phone::wide_pill("Search or address", None, move || ui.edit_address()).into_element()
        })
    })
    .into_element()
}

fn floating_pill(ui: Ui, origin: Rc<Origin>) -> View {
    let (resting, look) = (bars::resting(ui), computed(move || bars::shield_look(ui)));
    let address = held(move || SharedString::from(format!("Address: {}", resting())))
        .flex_1()
        .min_w_0()
        .h_full()
        .justify_center()
        .smooth_press()
        .on_press(move || {
            light();
            ui.edit_address();
        })
        .on_long_press(move || super::super::page_history::ask(ui, None))
        .accessibility_actions(
            [("back", "Back"), ("forward", "Forward")]
                .map(|(name, label)| AccessibilityActionDef { name: name.into(), label: Some(label.into()) })
                .into_iter()
                .chain(super::super::page_history::actions())
                .collect::<Vec<_>>(),
        )
        .on_accessibility_action(move |action: &str| match action {
            "back" => go(ui, Step::Back),
            "forward" => go(ui, Step::Forward),
            other => super::super::page_history::act_on(ui, other),
        })
        .child(phone::host(ui));
    let pill = view()
        .on_touch(move |e: &TouchEvent| {
            if e.phase == TouchPhase::Start {
                origin.pill.set(true);
            }
        })
        .flex_row()
        .items_center()
        .w_full()
        .h(px(phone::KNOB))
        .px(px(4.))
        .rounded(px(phone::KNOB / 2.))
        .bg(Secure::chip);
    tarn_nsh_shared::glass::secure(pill, || phone::KNOB / 2., Secure::chip)
        .child(phone::pill_veil(ui))
        .child(
            inner(
                move || look.get().2,
                move || {
                    light();
                    ui.show(Screen::Shield);
                },
            )
            .child(dynamic(move || {
                let (glyph, tint, _) = look.get();
                Some(view().text_color(tint).child(glyphs::icon(glyph, 17.)))
            })),
        )
        .child(address)
        .child(phone::loading_line(ui, phone::KNOB / 2.))
        .child(
            inner("New Tab", move || new_tab(ui))
                .on_long_press(move || new_burner(ui))
                .child(view().opacity(0.8).text_color(Secure::text).child(glyphs::icon(glyphs::PLUS, 17.))),
        )
}
