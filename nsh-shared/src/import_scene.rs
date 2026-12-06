// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Setup's import step on the Native Shell clients: what Tarn found, and the old browser's pages
//! flying into Tarn's sidebar on a loop, as `browser_core::motion::migrate` times them.

use browser_core::motion::migrate::{self as scene, Frame, PAGES};
use browser_core::onboarding::Source;
use browser_core::onboarding::import_step::{self, Kind, PAGE_COLOURS};
use nsh_core::prelude::*;

use crate::controls::{hint, label};
use crate::grouped::{floating, option_group};
use crate::icons::{self, icon};
use crate::motion::{animates, reduced};
use crate::theme::{Paint, Theme, layer};

const SAMPLES: usize = 140;

/// What Tarn found on `device` and what import can bring, above `choose`, the button that opens it.
pub fn found(source: Source, logo: AnyElement, device: &str, choose: impl IntoElement) -> View {
    let ok = view()
        .w(px(20.))
        .h(px(20.))
        .flex_none()
        .rounded_full()
        .items_center()
        .justify_center()
        .bg(move || Rgba { a: 0.16, ..Theme::success() })
        .text_color(Theme::success)
        .child(icon(icons::CHECK, 12.));
    let browser = view()
        .flex_row()
        .items_center()
        .gap_3()
        .px(px(14.))
        .py(px(12.))
        .rounded(px(12.))
        .bg(Theme::panel_row)
        .raised()
        .child(logo)
        .child(view().flex_1().min_w(px(0.)).child(label(source.label()).font_weight(FontWeight::SEMIBOLD)).child(hint(import_step::found_on(device))))
        .child(ok);
    let rows = import_step::kinds(source).into_iter().enumerate().map(|(ix, kind)| {
        let glyph = match kind {
            Kind::Bookmarks => icons::STAR,
            Kind::History => icons::HISTORY,
            Kind::SignIns => icons::KEY_ROUND,
        };
        let tile = view()
            .w(px(24.))
            .h(px(24.))
            .flex_none()
            .rounded(px(7.))
            .items_center()
            .justify_center()
            .bg(move || Rgba { a: 0.2, ..Theme::accent() })
            .text_color(Theme::accent_text)
            .child(icon(glyph, 13.));
        view()
            .flex_row()
            .items_center()
            .gap(px(11.))
            .px(px(14.))
            .py(px(8.))
            .min_h(px(38.))
            .relative()
            .when(ix > 0, |v| v.child(view().absolute().top_0().left_0().right_0().h(px(1.)).bg(Theme::separator)))
            .child(tile)
            .child(label(kind.label()).font_weight(FontWeight::SEMIBOLD))
            .into_element()
    });
    view().flex_col().gap(px(14.)).child(browser).child(option_group().children(rows.collect::<Vec<_>>())).child(view().flex_row().child(choose))
}

/// The old browser's window, tilted behind Tarn's, its pages flying across on a loop; Reduce
/// Motion shows them landed. `icons` are the stored icons of the profile's first bookmarks, as
/// files. Only an illustration: nothing is read or imported here.
pub fn stage(source: Source, icons: Vec<Option<String>>) -> View {
    let [w, h] = scene::SCENE;
    let frames = scene::sampled(SAMPLES);
    let flights = (0..PAGES).map(|ix| flight(&icons, ix, &frames).into_element()).collect::<Vec<_>>();
    view()
        .relative()
        .w(px(w))
        .h(px(h))
        .child(old_window(source, &icons))
        .child(new_window(source, &icons, &frames))
        .children(flights)
        .child(pill(&import_step::came_over(&import_step::kinds(source)), &frames))
}

fn page(icons: &[Option<String>], ix: usize, size: f32) -> View {
    let square = view().w(px(size)).h(px(size)).flex_none().rounded(px(size / 3.)).overflow_hidden();
    match icons.get(ix).cloned().flatten() {
        Some(file) if file.ends_with(".svg") => square.child(svg(file).w(px(size)).h(px(size))),
        Some(file) => square.child(image(file).w(px(size)).h(px(size))),
        None => square.bg(rgb(PAGE_COLOURS[ix])),
    }
}

fn channel(frames: &[Frame], f: impl Fn(&Frame) -> f32) -> (Vec<f32>, f32) {
    (frames.iter().map(&f).collect(), f(&scene::FINISHED))
}

/// Plays `channels` over one loop, again and again while motion is allowed.
fn looped(element: View, channels: Vec<(MotionChannel, (Vec<f32>, f32))>) -> View {
    let m = motion();
    effect(move || {
        if animates(reduced(), lifecycle()) {
            let spec = channels.iter().fold(
                MotionSpec::new(KeyframeTiming::new(scene::LOOP.as_millis() as f32).easing(Easing::Linear).infinite()),
                |spec, (channel, (values, _))| spec.values(*channel, values.clone()),
            );
            drop(untracked(|| m.play(spec)));
        } else {
            untracked(|| {
                m.stop();
                for (channel, (_, finished)) in &channels {
                    m.value(*channel).set(*finished);
                }
            });
        }
    });
    element.bind_motion(&m)
}

/// Shown only while it moves: with Reduce Motion the scene rests at its end, where it is gone.
fn moving_only() -> impl Fn() -> f32 + 'static {
    || f32::from(u8::from(!reduced()))
}

fn bar_dots() -> View {
    view()
        .flex_row()
        .items_center()
        .gap(px(4.))
        .px(px(7.))
        .h(px(scene::BAR))
        .children((0..3).map(|_| view().w(px(5.)).h(px(5.)).rounded_full().bg(move || Rgba { a: 0.28, ..Theme::text() }).into_element()).collect::<Vec<_>>())
}

fn line(colour: impl Fn() -> Rgba + 'static) -> View {
    view().flex_1().h(px(4.)).rounded_full().bg(colour)
}

fn old_window(source: Source, icons: &[Option<String>]) -> View {
    let [x, y, w, h] = scene::OLD;
    let rows = (0..PAGES).map(|ix| {
        let [rx, ry, rw, rh] = scene::old_row(ix);
        view()
            .absolute()
            .left(px(rx))
            .top(px(ry))
            .w(px(rw))
            .h(px(rh))
            .flex_row()
            .items_center()
            .gap(px(4.))
            .child(page(icons, ix, scene::ICON))
            .child(line(|| rgba(0xffff_ff59)))
            .into_element()
    });
    let colour = source.monogram().1;
    view()
        .absolute()
        .left(px(x))
        .top(px(y))
        .w(px(w))
        .h(px(h))
        .rounded(px(10.))
        .overflow_hidden()
        .opacity(scene::OLD_OPACITY)
        .rotate(radians(scene::OLD_TILT.to_radians()))
        .scale(scene::OLD_SCALE)
        .bg(move || rgb(import_step::old_window(source, Theme::is_light())))
        .child(bar_dots())
        .child(view().absolute().left_0().top(px(scene::BAR)).bottom_0().w(px(scene::OLD_SIDEBAR)).bg(Rgba { a: import_step::SIDEBAR_TINT, ..rgb(colour) }))
        .child(view().absolute().left(px(scene::OLD_SIDEBAR)).right_0().top(px(scene::BAR)).bottom_0().bg(move || Rgba { a: 0.04, ..Theme::text() }))
        .children(rows.collect::<Vec<_>>())
}

fn new_window(source: Source, icons: &[Option<String>], frames: &[Frame]) -> View {
    let [x, y, w, h] = scene::NEW;
    let rows = (0..PAGES).map(|ix| {
        let [rx, ry, rw, rh] = scene::new_row(ix);
        let flash = view()
            .absolute()
            .inset_0()
            .rounded(px(4.))
            .bg(move || Rgba { a: scene::FLASH, ..Theme::accent() })
            .opacity(moving_only())
            .pointer_events(PointerEvents::None);
        let flash = looped(flash, vec![(MotionChannel::Opacity, channel(frames, |f| f.pages[ix].flash))]);
        let row = view()
            .absolute()
            .left(px(rx))
            .top(px(ry))
            .w(px(rw))
            .h(px(rh))
            .flex_row()
            .items_center()
            .gap(px(4.))
            .pl(px(scene::icon_left(false)))
            .pr(px(3.))
            .child(flash)
            .child(page(icons, ix, scene::ICON))
            .child(line(|| Rgba { a: 0.35, ..Theme::text() }));
        looped(
            row,
            vec![
                (MotionChannel::Opacity, channel(frames, |f| f.pages[ix].row)),
                (MotionChannel::TranslateX, channel(frames, |f| -(1. - f.pages[ix].row) * scene::ROW_SHIFT)),
            ],
        )
        .into_element()
    });
    let heading = view()
        .absolute()
        .left(px(scene::INSET))
        .top(px(scene::BAR + scene::INSET))
        .child(text(import_step::from(source)).text_size(px(7.5)).font_weight(FontWeight::SEMIBOLD).text_color(Theme::faint));
    view()
        .absolute()
        .left(px(x))
        .top(px(y))
        .w(px(w))
        .h(px(h))
        .rounded(px(10.))
        .overflow_hidden()
        .bg(Theme::panel)
        .style_with(|s| s.shadow(floating()))
        .child(bar_dots())
        .child(view().absolute().left_0().top(px(scene::BAR)).bottom_0().w(px(scene::NEW_SIDEBAR)).bg(move || Rgba { a: 0.07, ..Theme::accent() }))
        .child(
            view()
                .absolute()
                .left(px(scene::NEW_SIDEBAR))
                .right(px(scene::INSET))
                .top(px(scene::BAR + scene::INSET))
                .bottom(px(scene::INSET))
                .rounded(px(6.))
                .bg(move || Rgba { a: 0.06, ..Theme::text() }),
        )
        .child(heading)
        .children(rows.collect::<Vec<_>>())
}

fn flight(icons: &[Option<String>], ix: usize, frames: &[Frame]) -> View {
    let half = scene::PAGE / 2.;
    let at = |f: &Frame, axis: usize| f.pages[ix].flight.map_or(scene::lift_point(ix)[axis], |p| p.at[axis]) - half;
    let square = page(icons, ix, scene::PAGE).absolute().left_0().top_0().opacity(moving_only()).style_with(|s| s.shadow(lifted()));
    looped(
        square,
        vec![
            (MotionChannel::Opacity, channel(frames, |f| f.pages[ix].flight.map_or(0., |p| p.opacity))),
            (MotionChannel::TranslateX, channel(frames, |f| at(f, 0))),
            (MotionChannel::TranslateY, channel(frames, |f| at(f, 1))),
            (MotionChannel::Scale, channel(frames, |f| f.pages[ix].flight.map_or(1., |p| p.scale))),
        ],
    )
}

fn lifted() -> Vec<nsh_core::element::BoxShadow> {
    vec![layer(rgba(0x0000_0073), 4., 10., -2., false)]
}

fn pill(told: &str, frames: &[Frame]) -> View {
    let tick = view()
        .w(px(16.))
        .h(px(16.))
        .rounded_full()
        .items_center()
        .justify_center()
        .bg(Theme::success)
        .text_color(|| rgba(0xffff_ffff))
        .child(icon(icons::CHECK, 10.));
    let pill = view()
        .absolute()
        .right(px(-6.))
        .bottom(px(-4.))
        .flex_row()
        .items_center()
        .gap(px(7.))
        .pl(px(8.))
        .pr(px(11.))
        .py(px(7.))
        .rounded_full()
        .bg(Theme::raised)
        .raised()
        .child(tick)
        .child(text(told.to_owned()).text_size(px(11.5)).font_weight(FontWeight::MEDIUM).text_color(Theme::text));
    looped(
        pill,
        vec![(MotionChannel::Opacity, channel(frames, |f| f.pill)), (MotionChannel::TranslateY, channel(frames, |f| (1. - f.pill) * scene::PILL_RISE))],
    )
}
