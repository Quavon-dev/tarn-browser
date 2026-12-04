// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Grouped surfaces on Linux, iOS and Android: rows on one raised card split by faint inset lines,
//! options picked in such a card, key hints along the bottom of a list, a quiet band for a card's
//! buttons, and the step bar, glow and main button of setup.

use nsh_base::{ButtonElement, Input};
use nsh_core::prelude::*;

use crate::controls::{accent_pill, hint, key_hint, label, pressable};
use crate::motion::Smooth;
use crate::theme::{Paint, Theme, layer};
use nsh_core::element::BoxShadow;

pub const RULE_INSET: f32 = 12.;
const DOT: f32 = 16.;
const RING: f32 = 1.5;
const RADIO_FILL: f32 = 5.;
const HALO: (f32, f32) = (3., 0.2);
const OPTION_RADIUS: f32 = 12.;
const OPTION_PAD: (f32, f32) = (12., 14.);
const OPTION_GAP: f32 = 11.;
const WASH: (f32, f32) = (0.12, 0.04);
const STEP_HEIGHT: f32 = 4.;
const DONE: f32 = 0.55;
const TRACK: f32 = 0.12;
const BAND: f32 = 0.035;
const BAND_PAD: f32 = 14.;
const GLOW: f32 = 0.45;
const STAGE_TINT: f32 = 0.03;
const STAGE_GLOW: f32 = 0.14;
const STAGE_FADE: f32 = 0.6;
/// The box whose corner-reaching radial gradient draws CSS's `120% 80% at 50% 30%` ellipse:
/// its corners lie √2 out along each radius, so it is 1.7 by 1.13 of the stage, centred there.
const STAGE_LIGHT: ([f32; 2], [f32; 2]) = ([-0.35, -0.266], [1.7, 1.132]);
const GLOW_RINGS: [(f32, f32); 3] = [(1., 0.04), (0.72, 0.05), (0.46, 0.07)];
const TILE_WASH: (f32, f32) = (0.16, 0.05);
const RING_WIDTH: f32 = 1.5;
const TICK: f32 = 16.;
const TICK_INSET: f32 = 6.;
const SWATCH_RING: (f32, f32) = (2., 4.);
const SUMMARY_GAP: f32 = 10.;
const SUMMARY_PAD: f32 = 9.;
const SUMMARY_ROW: f32 = 40.;

fn line(inset: f32) -> View {
    view().absolute().left(px(inset)).right_0().h(px(1.)).bg(Theme::separator).pointer_events(PointerEvents::None)
}

/// The faint line under a row of a group, inset from its leading edge. It hangs just below its
/// row, so the group, which clips, hides the one under its last row. The row needs `relative`.
pub fn rule() -> View {
    line(RULE_INSET).bottom(px(-1.))
}

/// The same line over a row that follows another.
pub fn rule_above() -> View {
    line(RULE_INSET).top_0()
}

/// How an option shows it is chosen: a radio dot where one of the group is picked, or what
/// `browser_core::onboarding::ON_OFF` picks where each row is on or off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Radio,
    OnOff,
}

fn switched(mark: Mark) -> bool {
    mark == Mark::OnOff && browser_core::onboarding::ON_OFF == browser_core::onboarding::OnOff::Switch
}

/// The card that holds a step's options: one raised group, its rows without gaps.
pub fn option_group() -> View {
    view().flex_col().rounded(px(OPTION_RADIUS)).bg(Theme::panel_row).raised().overflow_hidden()
}

/// A row of an `option_group`: its mark on the left, then `lead` (a logo), its name and a note
/// under it (or none); a switch goes on the right instead. The chosen row rests on an accent wash
/// that fades to the right, unless a switch shows its state; the line between rows starts past
/// the mark.
pub fn option_row(
    name: String,
    note: String,
    lead: Option<AnyElement>,
    (mark, chosen): (Mark, impl Fn() -> bool + Copy + 'static),
    pick: impl Fn() + 'static,
) -> ButtonElement {
    let wash = view()
        .absolute()
        .inset_0()
        .bg_linear(deg(90.))
        .gradient_from(move || tint(Theme::accent(), WASH.0))
        .gradient_to(move || tint(Theme::accent(), WASH.1))
        .opacity(move || f32::from(u8::from(chosen() && !switched(mark))))
        .pointer_events(PointerEvents::None);
    let switch = switched(mark).then(|| crate::controls::switch_track(chosen, || 0.).mt(px(1.)));
    let marker = (!switched(mark)).then(|| marker(mark, chosen).mt(px(1.)));
    pressable(name.clone(), pick)
        .selected(chosen)
        .relative()
        .flex_row()
        .items_start()
        .gap(px(OPTION_GAP))
        .px(px(OPTION_PAD.1))
        .py(px(OPTION_PAD.0))
        .child(wash)
        .children(marker)
        .children(lead)
        .child(view().flex_1().min_w(px(0.)).child(label(name)).when(!note.is_empty(), |v| v.child(hint(note))))
        .children(switch)
        .child(line(OPTION_PAD.1 + DOT + OPTION_GAP).bottom(px(-1.)))
}

fn marker(mark: Mark, chosen: impl Fn() -> bool + Copy + 'static) -> View {
    let frame = view().w(px(DOT)).h(px(DOT)).flex_none().items_center().justify_center().smooth();
    let ring = move || layer(Theme::faint(), 0., 0., RING, true);
    let halo = move || layer(tint(Theme::accent(), HALO.1), 0., 0., HALO.0, false);
    match mark {
        Mark::Radio => frame
            .rounded_full()
            .style_with(move |s| s.shadow(if chosen() { vec![layer(Theme::accent(), 0., 0., RADIO_FILL, true), halo()] } else { vec![ring()] })),
        Mark::OnOff => frame
            .rounded(px(DOT / 4.))
            .bg(move || if chosen() { Theme::accent() } else { Theme::clear() })
            .style_with(move |s| s.shadow(if chosen() { vec![halo()] } else { vec![ring()] }))
            .child(view().text_color(Theme::on_accent).opacity(move || f32::from(u8::from(chosen()))).child(crate::icons::icon(crate::icons::CHECK, DOT - 5.))),
    }
}

/// A tile to pick, raised off the surface; the chosen one rests on the accent's wash inside an
/// accent ring with a soft glow, and a small check sits in its corner.
pub fn tile(button: ButtonElement, chosen: impl Fn() -> bool + Copy + 'static) -> ButtonElement {
    let wash = view()
        .absolute()
        .inset_0()
        .bg_linear(deg(180.))
        .gradient_from(move || tint(Theme::accent(), TILE_WASH.0))
        .gradient_to(move || tint(Theme::accent(), TILE_WASH.1))
        .opacity(move || f32::from(u8::from(chosen())))
        .pointer_events(PointerEvents::None);
    let check = view()
        .absolute()
        .top(px(TICK_INSET))
        .right(px(TICK_INSET))
        .w(px(TICK))
        .h(px(TICK))
        .rounded_full()
        .items_center()
        .justify_center()
        .bg(Theme::accent)
        .text_color(Theme::on_accent)
        .opacity(move || f32::from(u8::from(chosen())))
        .child(crate::icons::icon(crate::icons::CHECK, TICK - 6.));
    button
        .relative()
        .rounded(px(OPTION_RADIUS))
        .overflow_hidden()
        .bg(Theme::panel_row)
        .style_with(move |s| {
            s.shadow(if chosen() {
                vec![
                    layer(Theme::lit(), 1., 0., 0., true),
                    layer(Theme::accent(), 0., 0., RING_WIDTH, false),
                    layer(tint(Theme::accent(), 0.5), 4., 12., -4., false),
                ]
            } else {
                Theme::raise()
            })
        })
        .child(wash)
        .child(check)
}

/// The ring of the chosen colour swatch: a sliver of `gap`, then the accent.
pub fn swatch_ring(chosen: bool, gap: Rgba) -> Vec<BoxShadow> {
    if chosen {
        vec![layer(gap, 0., 0., SWATCH_RING.0, false), layer(Theme::accent(), 0., 0., SWATCH_RING.1, false)]
    } else {
        vec![layer(Theme::lit(), 1., 0., 0., true), layer(Theme::ring(), 0., 0., 0.5, false), layer(rgba(0x0000_0026), 1., 2., 0., false)]
    }
}

/// A slider's track, sunk into the surface, holding `fill`; its height is `SLIDER_TRACK`.
pub fn slider_track(fill: impl IntoElement) -> View {
    let well = view()
        .absolute()
        .inset_0()
        .rounded_full()
        .pointer_events(PointerEvents::None)
        .style_with(|s| s.shadow([vec![layer(Theme::ring(), 0., 0., 0.5, true)], Theme::sink()].concat()));
    view().relative().h(px(SLIDER_TRACK)).rounded_full().overflow_hidden().child(fill).child(well)
}

/// A slider's knob: raised and white, whatever the track shows.
pub fn slider_knob() -> View {
    view().w(px(SLIDER_KNOB)).h(px(SLIDER_KNOB)).rounded_full().bg(rgba(0xffff_ffff)).shadow(vec![
        layer(rgba(0x0000_0033), 0., 0., 0.5, false),
        layer(rgba(0x0000_0059), 1., 3., 0., false),
        layer(rgba(0x0000_000f), -1., 0., 0., true),
    ])
}

pub const SLIDER_TRACK: f32 = 22.;
pub const SLIDER_KNOB: f32 = 20.;

/// A row of the summary: a check, what was set and the value chosen.
pub fn summary_row(what: String, value: String, first: bool) -> View {
    view()
        .flex_row()
        .items_center()
        .gap(px(SUMMARY_GAP))
        .px(px(OPTION_PAD.1))
        .py(px(SUMMARY_PAD))
        .min_h(px(SUMMARY_ROW))
        .relative()
        .when(!first, |v| v.child(view().absolute().top_0().left_0().right_0().h(px(1.)).bg(Theme::separator)))
        .child(view().text_color(Theme::accent_text).child(crate::icons::icon(crate::icons::CHECK, 14.)))
        .child(crate::controls::hint(what).flex_1())
        .child(label(value).font_weight(FontWeight::MEDIUM).number_of_lines(1_u32).max_w(relative(0.6)))
}

/// The keys of `hints` and what each does, said once along the bottom of a list.
pub fn hint_row(hints: &[(&str, &str)]) -> View {
    view().flex_row().items_center().justify_end().gap_4().children(hints.iter().map(|(key, does)| key_hint(key, does).into_element()).collect::<Vec<_>>())
}

/// How much a list's page holds, said quietly at the end of its row.
pub fn quiet_count(count: String) -> Text {
    crate::controls::typeset(count, browser_core::type_scale::DETAIL).text_color(Theme::faint).flex_none()
}

/// A search field sunk into the surface it sits on.
pub fn well(field: Input) -> Input {
    field.sunken().border_color(Theme::clear())
}

/// A row the keyboard moves through: the one it is on stands raised.
pub fn raised_when_focused(row: ButtonElement) -> ButtonElement {
    row.focus_visible(|s| s.bg(Theme::lifted()).shadow(Theme::raise()))
}

/// A quiet band across the bottom of a column for its buttons, edge to edge.
pub fn band() -> View {
    view().flex_row().items_center().gap_2().py(px(BAND_PAD)).bg(move || tint(Theme::text(), BAND))
}

/// One segment per step: the steps done in a lighter accent, the current one in the accent and
/// the ones to come on a faint track.
pub fn step_bar(count: usize, at: usize) -> View {
    view().w_full().flex_row().gap(px(STEP_HEIGHT)).accessible(true).label(format!("Step {} of {count}", at + 1)).children(
        (0..count)
            .map(|ix| {
                let fill = move || match ix.cmp(&at) {
                    std::cmp::Ordering::Less => tint(Theme::accent(), DONE),
                    std::cmp::Ordering::Equal => Theme::accent(),
                    std::cmp::Ordering::Greater => tint(Theme::text(), TRACK),
                };
                view().flex_1().h(px(STEP_HEIGHT)).rounded(px(STEP_HEIGHT / 2.)).bg(fill).into_element()
            })
            .collect::<Vec<_>>(),
    )
}

/// A soft light of the accent centred behind what follows it: rings, faintest outside.
pub fn accent_glow(size: f32) -> View {
    let ring =
        |share: f32, a: f32| view().w(px(size * share)).h(px(size * share)).rounded_full().items_center().justify_center().bg(move || tint(Theme::accent(), a));
    let [(outer, a), (middle, b), (inner, c)] = GLOW_RINGS;
    view()
        .absolute()
        .inset_0()
        .items_center()
        .justify_center()
        .pointer_events(PointerEvents::None)
        .child(ring(outer, a).child(ring(middle, b).child(ring(inner, c))))
}

/// The fill of setup's preview stage, a faint tint, and the light over it: the accent glowing
/// from a little above its middle and gone by three fifths of the way out. The stage needs
/// `relative` and clips.
pub fn stage_fill() -> Rgba {
    tint(Theme::text(), STAGE_TINT)
}

pub fn stage_light() -> View {
    let ([left, top], [width, height]) = STAGE_LIGHT;
    view()
        .absolute()
        .left(relative(left))
        .top(relative(top))
        .w(relative(width))
        .h(relative(height))
        .bg_radial()
        .gradient_from(move || tint(Theme::accent(), STAGE_GLOW))
        .gradient_to(Theme::clear)
        .gradient_to_position(Percentage(STAGE_FADE))
        .pointer_events(PointerEvents::None)
}

/// The preview card floating over the stage: a light top edge, a thin ring and a large soft shadow.
pub fn floating() -> Vec<BoxShadow> {
    let (drop, blur) = if Theme::is_light() { (rgba(0x1428_4638), 44.) } else { (rgba(0x0000_008c), 48.) };
    vec![
        layer(Theme::lit(), 1., 0., 0., true),
        layer(Theme::ring(), 0., 0., 1., false),
        layer(rgba(0x0000_002e), 2., 6., 0., false),
        layer(drop, 22., blur, -10., false),
    ]
}

/// A step's main button: the accent pill with a sheen down from its top, a light inner top edge
/// and a glow of the accent under it.
pub fn glow_pill(name: impl Into<String>, press: impl Fn() + 'static) -> ButtonElement {
    let sheen = view()
        .absolute()
        .inset_0()
        .rounded_full()
        .bg_linear(deg(180.))
        .gradient_from(rgba(0xffff_ff24))
        .gradient_to(rgba(0xffff_ff00))
        .pointer_events(PointerEvents::None);
    accent_pill(name, press).relative().child(sheen).style_with(|s| {
        s.shadow(vec![
            layer(rgba(0xffff_ff38), 1., 0., 0., true),
            layer(rgba(0x0000_0040), 0., 0., 0.5, false),
            layer(rgba(0x0000_004d), 1., 2., 0., false),
            layer(tint(Theme::accent(), GLOW), 4., 12., -2., false),
        ])
    })
}

/// A button beside the main one, such as Back: raised off the band.
pub fn raised_button(button: ButtonElement) -> ButtonElement {
    button.bg(Theme::raised).raised()
}

fn tint(colour: Rgba, a: f32) -> Rgba {
    Rgba { a, ..colour }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glow_rings_shrink_and_brighten_inwards() {
        assert!(GLOW_RINGS.windows(2).all(|w| w[1].0 < w[0].0 && w[1].1 > w[0].1));
    }

    #[test]
    fn the_stage_light_box_reaches_the_ellipse_of_the_design() {
        let ([left, top], [width, height]) = STAGE_LIGHT;
        let close = |a: f32, b: f32| (a - b).abs() < 0.01;
        assert!(close(left + width / 2., 0.5) && close(top + height / 2., 0.3), "centred at 50% 30%");
        assert!(close(width / 2. * std::f32::consts::SQRT_2, 1.2) && close(height / 2. * std::f32::consts::SQRT_2, 0.8), "radii 120% and 80%");
    }
}
