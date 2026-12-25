// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::motion::Smooth;
use nsh_base::{ButtonElement, button};
use nsh_core::element::StyleRefinement;
use nsh_core::prelude::*;

use crate::controls::{icon_button, target_size, tip};
use crate::icons;
use crate::theme::{PROFILE_COLORS, TEXT, TEXT_SMALL, TOOLBAR_HEIGHT, Theme};

pub const WIDTH: f32 = 256.;
pub const MARGIN: f32 = 6.;
pub const HEADER_HEIGHT: f32 = TOOLBAR_HEIGHT - MARGIN;
pub const HEADER_INSET: f32 = TILE_GAP + 4.;
pub const TILE_GAP: f32 = 8.;
/// The room between pinned sites, tighter than the sidebar's margins.
pub const TILE_SPACING: f32 = 5.;
pub const ROW_INSET: f32 = 10.;
pub const INDENT: f32 = 16.;
pub const CLOSE_WIDTH: f32 = 28.;
pub const CLOSE_GAP: f32 = 10.;
pub const INNER_PAD: f32 = 3.;
pub const BUTTON: f32 = 28.;
pub const GLYPH: f32 = 16.;
pub const STATE_GLYPH: f32 = 13.;
pub const TILE_ICON: f32 = 22.;
pub const FOOTER_HEIGHT: f32 = 36.;
pub const MENU_WIDTH: f32 = 230.;
pub const MENU_ROW: f32 = 24.;

/// A pinned tile's fill: raised while it is the active tab, sunken otherwise.
pub fn tile_depth(s: StyleRefinement, active: bool) -> StyleRefinement {
    if active { s.bg(Theme::lifted()).shadow(Theme::raise()) } else { s.bg(Theme::well()).shadow(Theme::sink()) }
}

pub fn tile_grid(width: f32) -> (usize, f32) {
    browser_core::tabs::tile_grid(width - 2. - 2. * TILE_GAP, TILE_SPACING)
}

pub fn chosen_icon(stored: &str, size: f32) -> Option<AnyElement> {
    Some(match browser_core::icon::parse(stored)? {
        browser_core::icon::Icon::Symbol(name) => icons::icon(icons::named(name)?, size).into_element(),
        browser_core::icon::Icon::Emoji(emoji) => text(emoji.to_owned()).text_size(px(size)).line_height(px(size + 2.)).into_element(),
    })
}

pub fn group_avatar(name: &str, icon: &str, fill: Rgba, size: f32) -> View {
    let initial = || text(name.trim().chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default()).font_weight(FontWeight::BOLD).into_element();
    view()
        .w(px(size))
        .h(px(size))
        .flex_none()
        .rounded_full()
        .items_center()
        .justify_center()
        .bg(fill)
        .text_size(px(if size > 20. { TEXT_SMALL } else { 10. }))
        .text_color(Theme::on_fill(fill))
        .child(chosen_icon(icon, 12.).unwrap_or_else(initial))
}

pub fn group_color(color: &str, id: i64) -> Rgba {
    let fixed = PROFILE_COLORS[id.unsigned_abs() as usize % PROFILE_COLORS.len()];
    rgb(PROFILE_COLORS.iter().find(|(n, _)| *n == color).unwrap_or(&fixed).1)
}

pub fn glyph_button(glyph: &'static str, name: &str, side: Placement, press: impl Fn() + 'static) -> ButtonElement {
    let face = view().size_full().items_center().justify_center().child(icons::icon(glyph, GLYPH));
    icon_button(face, name.to_owned(), press).tooltip(tip(name, side)).flex_none()
}

pub fn new_tab_mark() -> View {
    view()
        .w(px(GLYPH))
        .h(px(GLYPH))
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(Theme::radius_small()))
        .bg(Theme::accent)
        .text_color(Theme::accent_label)
        .child(icons::icon(icons::PLUS, 11.))
}

pub fn ring_markup(share: f32) -> String {
    let share = share.clamp(0.02, 0.999);
    let angle = std::f32::consts::TAU * share - std::f32::consts::FRAC_PI_2;
    let (x, y, large) = (12. + 10. * angle.cos(), 12. + 10. * angle.sin(), u8::from(share > 0.5));
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.25"><path d="M12 2A10 10 0 {large} 1 {x:.2} {y:.2}"/></svg>"#
    )
}

pub fn progress_ring(share: f32) -> Svg {
    icons::picture(&ring_markup(share), GLYPH, GLYPH)
}

pub fn divider() -> View {
    view().h(px(1.)).mx_2().my(px(6.)).bg(Theme::hairline)
}

/// The rows of a menu Tarn draws itself, built by `build`: they rise in one after another as it
/// opens, and one highlight glides between them under the pointer.
pub fn menu_list<E: IntoElement>(build: impl FnOnce() -> E) -> View {
    let list = MenuList { ring: crate::motion::Ring::default(), count: stored(0) };
    provide_context(Some(list));
    let rows = build();
    provide_context(None::<MenuList>);
    view().relative().on_mouse_leave(move |_: &MouseEvent| list.ring.hide()).child(list.ring.layer(Theme::hover, Theme::radius_small())).child(rows)
}

#[derive(Clone, Copy)]
struct MenuList {
    ring: crate::motion::Ring,
    count: Stored<usize>,
}

/// `row` as one of a `menu_list`'s, lit by its highlight; outside one it lights itself.
fn in_menu(row: ButtonElement, live: bool) -> View {
    let Some(list) = use_context::<Option<MenuList>>().flatten() else {
        let row = if live { row.smooth().hover(|s| s.bg(Theme::hover())) } else { row };
        return view().flex_col().child(row.flex_grow(1.));
    };
    let ix = list.count.with(|c| std::mem::replace(c, *c + 1));
    let item = ix as u64;
    let frame = stored(None::<[f32; 4]>);
    cleanup(move || list.ring.gone(item));
    view()
        .flex_col()
        .bind_motion(&crate::motion::stagger_in(ix))
        .on_layout(move |b: &Bounds<Points>| {
            let rect = [b.origin.x.0, b.origin.y.0, b.size.width.0, b.size.height.0];
            if frame.with(|f| f.replace(rect)) != Some(rect) {
                list.ring.moved(item, rect);
            }
        })
        .on_mouse_enter(move |_: &MouseEvent| match frame.with(|f| *f) {
            Some(rect) if live => list.ring.to(item, rect),
            _ => list.ring.hide(),
        })
        .on_mouse_leave(move |_: &MouseEvent| list.ring.leave(item))
        .child(row.flex_grow(1.))
}

pub fn menu_item(name: impl Into<String>, enabled: bool, press: impl Fn() + 'static) -> View {
    let name: String = name.into();
    let item = button()
        .accessibility_label(name.clone())
        .disabled(!enabled)
        .flex_row()
        .items_center()
        .min_h(px(MENU_ROW))
        .px_2()
        .rounded(px(Theme::radius_small()))
        .text_color(if enabled { Theme::text } else { Theme::faint })
        .child(text(name).text_size(px(TEXT)).flex_1().truncate());
    in_menu(if enabled { item.on_press(press) } else { item }, enabled)
}

pub fn menu_check(name: impl Into<String>, checked: bool, press: impl Fn() + 'static) -> View {
    let name: String = name.into();
    let row = button()
        .accessibility_label(name.clone())
        .selected(checked)
        .on_press(press)
        .flex_row()
        .items_center()
        .gap_1()
        .min_h(px(MENU_ROW))
        .px_1()
        .rounded(px(Theme::radius_small()))
        .text_color(Theme::text)
        .child(view().w(px(14.)).items_center().children(checked.then(|| icons::icon(icons::CHECK, 12.))))
        .child(text(name).text_size(px(TEXT)).flex_1().truncate());
    in_menu(row, true)
}

pub fn menu_heading(name: impl Into<String>) -> View {
    view().h(px(MENU_ROW)).px_2().justify_center().child(crate::controls::small_label(&name.into()))
}

pub fn menu_separator() -> View {
    view().h(px(1.)).mx_2().my_1().bg(Theme::hairline)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sidebar_keeps_the_mac_metrics() {
        let mac = include_str!("../../crates/app/src/sidebar.rs");
        for line in [
            "pub const SIDEBAR_WIDTH: f32 = 256.;",
            "pub const SIDEBAR_MARGIN: f32 = 6.;",
            "pub(crate) const TILE_GAP: f32 = 8.;",
            "const TILE_SPACING: f32 = 5.;",
            "const CLOSE_WIDTH: f32 = 28.;",
            "const CLOSE_GAP: f32 = 10.;",
            "const INNER_PAD: f32 = 3.;",
        ] {
            assert!(mac.contains(line), "{line}");
        }
        assert_eq!((WIDTH, MARGIN, HEADER_HEIGHT, TILE_GAP, TILE_SPACING, CLOSE_WIDTH, CLOSE_GAP), (256., 6., 40., 8., 5., 28., 10.));
    }

    #[test]
    fn tiles_are_four_squares_a_row_at_the_default_width() {
        assert_eq!(tile_grid(WIDTH), (4, 55.));
        assert_eq!(tile_grid(420.).0, 7);
    }

    #[test]
    fn the_ring_runs_clockwise_from_the_top_over_the_icon_circle() {
        assert!(ring_markup(0.25).contains(r#"d="M12 2A10 10 0 0 1 22.00 12.00""#));
        assert!(ring_markup(0.75).contains(r#"d="M12 2A10 10 0 1 1 2.00 12.00""#));
        assert!(ring_markup(0.).contains("0 0 1 "), "an empty ring still shows a sliver");
    }

    #[test]
    fn a_group_takes_its_pick_or_a_colour_fixed_by_its_id() {
        let (name, hex) = PROFILE_COLORS[2];
        assert_eq!(group_color(name, 0), rgb(hex));
        assert_eq!(group_color("", 1), rgb(PROFILE_COLORS[1].1));
        assert_eq!(group_color("nope", -9), rgb(PROFILE_COLORS[9 % PROFILE_COLORS.len()].1));
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SpaceDot {
    pub ix: usize,
    pub name: String,
    pub color: String,
    pub private: bool,
    pub current: bool,
}

/// Beside the name of a space that keeps its own sign-ins.
pub fn separate_mark() -> View {
    view().text_color(Theme::muted()).accessible(true).label(browser_core::space_card::SEPARATE_MARK).child(icons::icon(icons::KEY_ROUND, 12.))
}

/// The spaces as dots beside the space switcher, the current one a pill; `more` spaces left out
/// show as "+N", which opens the space menu like the switcher.
pub fn space_dots(dots: Vec<SpaceDot>, more: usize, pick: impl Fn(usize) + Clone + 'static, open: impl Fn() + 'static) -> View {
    let dot = move |d: SpaceDot| {
        let color = if d.current || d.private { Theme::space_mark(&d.color, d.private) } else { Theme::faint() };
        let name = browser_core::sidebar::space_dot_label(&d.name, d.current);
        let pick = pick.clone();
        let ix = d.ix;
        view().tooltip(tip(&name, Placement::Top)).child(
            crate::controls::pressable(name.clone(), move || pick(ix))
                .w(px(target_size()))
                .h(px(target_size()))
                .items_center()
                .justify_center()
                .rounded(px(Theme::radius_small()))
                .child(view().w(px(if d.current { 16. } else { 6. })).h(px(6.)).rounded(px(3.)).bg(color)),
        )
    };
    let more = (more > 0).then(|| {
        crate::controls::pressable(browser_core::sidebar::more_spaces_label(more), open)
            .min_w(px(target_size()))
            .h(px(target_size()))
            .px_1()
            .items_center()
            .justify_center()
            .rounded(px(Theme::radius_small()))
            .child(text(format!("+{more}")).text_size(px(TEXT_SMALL)).text_color(Theme::faint))
    });
    view().flex_row().flex_none().items_center().children(dots.into_iter().map(dot)).children(more)
}
