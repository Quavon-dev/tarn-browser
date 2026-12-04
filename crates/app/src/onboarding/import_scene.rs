// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::RefCell;
use std::sync::Arc;

use browser_core::motion::migrate::{self as scene, Frame, PAGES};
use browser_core::onboarding::Source;
use browser_core::onboarding::import_step::{self, Kind, PAGE_COLOURS};
use gpui::{Animation, AnimationExt, AnyElement, FontWeight, Image, ImageFormat, IntoElement, ParentElement, Styled, div, prelude::FluentBuilder, px, rgb};
use ui::controls::{Depth, lit_top};
use ui::icon::{Icon, icon};
use ui::theme::{TEXT, TEXT_SMALL, Theme};

use super::{alpha, floating, list};

/// The old window drawn for a browser in the light or dark.
type Drawn = ((Source, bool), Arc<Image>);

thread_local! {
    static OLD_WINDOW: RefCell<Option<Drawn>> = const { RefCell::new(None) };
}

/// What Tarn found and what import can bring, above the button that opens it.
pub(super) fn found(source: Source, logo: AnyElement, choose: impl IntoElement) -> AnyElement {
    let ok = div().size(px(20.)).ml_auto().rounded_full().flex().items_center().justify_center().bg(alpha(Theme::success(), 0.16)).child(icon(
        Icon::Check,
        12.,
        Theme::success(),
    ));
    let browser = div()
        .flex()
        .items_center()
        .gap_3()
        .px(px(14.))
        .py_3()
        .relative()
        .rounded(px(12.))
        .bg(Theme::panel_row())
        .raised(12.)
        .child(logo)
        .child(
            div()
                .flex()
                .flex_col()
                .child(div().font_weight(FontWeight::SEMIBOLD).text_color(Theme::text()).child(source.label()))
                .child(div().text_size(px(TEXT_SMALL)).text_color(Theme::muted()).child(import_step::found_on(ui::controls::THIS_DEVICE))),
        )
        .child(ok);
    let kinds = import_step::kinds(source);
    let rows = kinds.iter().enumerate().map(|(ix, kind)| {
        let glyph = match kind {
            Kind::Bookmarks => Icon::Star,
            Kind::History => Icon::History,
            Kind::SignIns => Icon::KeyRound,
        };
        let tile = div().size(px(24.)).flex_none().rounded(px(7.)).flex().items_center().justify_center().bg(alpha(Theme::accent(), 0.2)).child(icon(
            glyph,
            13.,
            Theme::accent_text(),
        ));
        div()
            .flex()
            .items_center()
            .gap(px(11.))
            .px(px(14.))
            .py_2()
            .min_h(px(38.))
            .relative()
            .when(ix > 0, |d| d.child(div().absolute().top_0().left_0().right_0().h(px(1.)).bg(Theme::separator())))
            .text_size(px(TEXT))
            .child(tile)
            .child(div().font_weight(FontWeight::SEMIBOLD).text_color(Theme::text()).child(kind.label()))
    });
    div().flex().flex_col().gap(px(14.)).child(browser).child(list().children(rows)).child(div().child(choose)).into_any_element()
}

/// The old browser's window behind Tarn's, its pages flying across on a loop; Reduce Motion
/// shows them landed. Only an illustration: nothing is read or imported here.
pub(super) fn stage(source: Source, icons: Vec<Option<Arc<Image>>>, reduce: bool) -> AnyElement {
    let [w, h] = scene::SCENE;
    let from = import_step::from(source);
    let told = import_step::came_over(&import_step::kinds(source));
    let base = div().relative().w(px(w)).h(px(h)).children(old_window(source)).children((0..PAGES).map(|ix| {
        let [x, y] = scene::lift_point(ix);
        let size = scene::ICON * scene::OLD_SCALE;
        page(&icons, ix, size).absolute().left(px(x - size / 2.)).top(px(y - size / 2.)).opacity(scene::OLD_OPACITY)
    }));
    if reduce {
        return base.children(moving(&icons, &from, &told, &scene::FINISHED)).into_any_element();
    }
    base.with_animation("setup-migrate", Animation::new(scene::LOOP).repeat(), move |d, t| {
        d.children(moving(&icons, &from, &told, &scene::frame(scene::LOOP.mul_f32(t), false)))
    })
    .into_any_element()
}

fn page(icons: &[Option<Arc<Image>>], ix: usize, size: f32) -> gpui::Div {
    let square = div().size(px(size)).flex_none().rounded(px(size / 3.)).overflow_hidden();
    match icons.get(ix).cloned().flatten() {
        Some(image) => square.child(gpui::img(image).size_full().rounded(px(size / 3.))),
        None => square.bg(rgb(PAGE_COLOURS[ix])),
    }
}

fn moving(icons: &[Option<Arc<Image>>], from: &str, told: &str, frame: &Frame) -> Vec<AnyElement> {
    let flights = frame.pages.iter().enumerate().filter_map(|(ix, p)| p.flight.map(|f| (ix, f))).map(|(ix, f)| {
        let size = scene::PAGE * f.scale;
        page(icons, ix, size).absolute().left(px(f.at[0] - size / 2.)).top(px(f.at[1] - size / 2.)).opacity(f.opacity).shadow(lifted()).into_any_element()
    });
    let pill = div()
        .absolute()
        .right(px(-6.))
        .bottom(px(-4. - (1. - frame.pill) * scene::PILL_RISE))
        .opacity(frame.pill)
        .flex()
        .items_center()
        .gap(px(7.))
        .pl(px(8.))
        .pr(px(11.))
        .py(px(7.))
        .rounded_full()
        .bg(Theme::raised())
        .raised(14.)
        .shadow(lifted())
        .text_size(px(11.5))
        .font_weight(FontWeight::MEDIUM)
        .text_color(Theme::text())
        .whitespace_nowrap()
        .child(div().size(px(16.)).rounded_full().flex().items_center().justify_center().bg(Theme::success()).child(icon(Icon::Check, 10., Theme::on_accent())))
        .child(told.to_owned());
    std::iter::once(new_window(icons, from, frame).into_any_element()).chain(flights).chain([pill.into_any_element()]).collect()
}

fn lifted() -> Vec<gpui::BoxShadow> {
    vec![gpui::BoxShadow { color: gpui::hsla(0., 0., 0., 0.45), offset: gpui::point(px(0.), px(4.)), blur_radius: px(10.), spread_radius: px(-2.) }]
}

fn dots() -> gpui::Div {
    div()
        .flex()
        .gap(px(4.))
        .px(px(7.))
        .h(px(scene::BAR))
        .items_center()
        .children((0..3).map(|_| div().size(px(5.)).rounded_full().bg(alpha(Theme::text(), 0.28))))
}

fn new_window(icons: &[Option<Arc<Image>>], from: &str, frame: &Frame) -> gpui::Div {
    let [x, y, w, h] = scene::NEW;
    let rows = frame.pages.iter().enumerate().map(|(ix, p)| {
        let [rx, ry, rw, rh] = scene::new_row(ix);
        div()
            .absolute()
            .left(px(rx - (1. - p.row) * scene::ROW_SHIFT))
            .top(px(ry))
            .w(px(rw))
            .h(px(rh))
            .opacity(p.row)
            .rounded(px(4.))
            .bg(alpha(Theme::accent(), scene::FLASH * p.flash))
            .flex()
            .items_center()
            .gap(px(4.))
            .pl(px(scene::icon_left(false)))
            .pr(px(3.))
            .child(page(icons, ix, scene::ICON))
            .child(div().flex_1().h(px(4.)).rounded_full().bg(alpha(Theme::text(), 0.35)))
    });
    let heading = div()
        .absolute()
        .left(px(scene::INSET))
        .top(px(scene::BAR + scene::INSET))
        .text_size(px(7.5))
        .line_height(px(9.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(Theme::faint())
        .child(from.to_owned());
    let sidebar = div().absolute().left_0().top(px(scene::BAR)).bottom_0().w(px(scene::NEW_SIDEBAR)).bg(alpha(Theme::accent(), 0.07));
    let content =
        div().absolute().left(px(scene::NEW_SIDEBAR)).right(px(scene::INSET)).top(px(scene::BAR + scene::INSET)).bottom(px(scene::INSET)).rounded(px(6.));
    div()
        .absolute()
        .left(px(x))
        .top(px(y))
        .w(px(w))
        .h(px(h))
        .rounded(px(10.))
        .bg(Theme::panel())
        .border_1()
        .border_color(Theme::ring())
        .shadow(floating())
        .overflow_hidden()
        .child(lit_top(9., Theme::lit()))
        .child(dots())
        .child(sidebar)
        .child(content.bg(alpha(Theme::text(), 0.06)))
        .child(heading)
        .children(rows)
}

/// The old window, tilted, as an image: GPUI turns only images and icons. Its rows' icons are
/// drawn over it, upright, where the tilt puts them.
fn old_window(source: Source) -> Option<AnyElement> {
    let light = Theme::is_light();
    let image = OLD_WINDOW.with(|cache| {
        let mut cache = cache.borrow_mut();
        if let Some((_, image)) = cache.as_ref().filter(|(key, _)| *key == (source, light)) {
            return Some(image.clone());
        }
        let image = Arc::new(Image::from_bytes(ImageFormat::Png, old_window_png(source, light)?));
        *cache = Some(((source, light), image.clone()));
        Some(image)
    })?;
    let [w, h] = scene::SCENE;
    Some(gpui::img(image).absolute().left_0().top_0().w(px(w)).h(px(h)).into_any_element())
}

fn hex(colour: u32) -> String {
    format!("#{colour:06x}")
}

fn old_window_png(source: Source, light: bool) -> Option<Vec<u8>> {
    const SCALE: f32 = 2.;
    let [w, h] = scene::SCENE;
    let [x, y, ww, wh] = scene::OLD;
    let (cx, cy) = (x + ww / 2., y + wh / 2.);
    let ink = if light { "#14284a" } else { "#ffffff" };
    let rows: String = (0..PAGES)
        .map(|ix| {
            let [rx, ry, rw, rh] = scene::old_row(ix);
            let left = rx + scene::ICON + 4.;
            format!(
                r##"<rect x="{}" y="{}" width="{}" height="4" rx="2" fill="#ffffff" fill-opacity="0.35"/>"##,
                x + left,
                y + ry + rh / 2. - 2.,
                rw - left + rx
            )
        })
        .collect();
    let dots: String = (0..3)
        .map(|ix| format!(r#"<circle cx="{}" cy="{}" r="2.5" fill="{ink}" fill-opacity="0.28"/>"#, x + 9.5 + ix as f32 * 9., y + scene::BAR / 2.))
        .collect();
    let doc = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}">
<defs><clipPath id="w"><rect x="{x}" y="{y}" width="{ww}" height="{wh}" rx="10"/></clipPath></defs>
<g transform="translate({cx} {cy}) rotate({tilt}) scale({scale}) translate({nx} {ny})" opacity="{opacity}">
<g clip-path="url(#w)">
<rect x="{x}" y="{y}" width="{ww}" height="{wh}" fill="{window}"/>
<rect x="{x}" y="{top}" width="{side}" height="{wh}" fill="{tint}" fill-opacity="{share}"/>
<rect x="{page}" y="{top}" width="{ww}" height="{wh}" fill="{ink}" fill-opacity="0.04"/>
</g>
<rect x="{x}" y="{y}" width="{ww}" height="{wh}" rx="10" fill="none" stroke="#000000" stroke-opacity="0.3" stroke-width="0.5"/>
{dots}{rows}
</g></svg>"##,
        tilt = scene::OLD_TILT,
        scale = scene::OLD_SCALE,
        nx = -cx,
        ny = -cy,
        opacity = scene::OLD_OPACITY,
        window = hex(import_step::old_window(source, light)),
        top = y + scene::BAR,
        side = scene::OLD_SIDEBAR,
        tint = hex(source.monogram().1),
        share = import_step::SIDEBAR_TINT,
        page = x + scene::OLD_SIDEBAR,
    );
    let tree = resvg::usvg::Tree::from_str(&doc, &resvg::usvg::Options::default()).ok()?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new((w * SCALE) as u32, (h * SCALE) as u32)?;
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(SCALE, SCALE), &mut pixmap.as_mut());
    pixmap.encode_png().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_old_window_renders_for_every_browser_that_can_import() {
        for source in Source::ALL.into_iter().filter(|s| !s.browsers().is_empty()) {
            for light in [false, true] {
                let png = old_window_png(source, light).expect("renders");
                assert!(png.starts_with(b"\x89PNG"), "{source:?}");
            }
        }
    }

    #[test]
    fn colours_become_svg_hex() {
        assert_eq!(hex(0x0a0b0c), "#0a0b0c");
    }
}
