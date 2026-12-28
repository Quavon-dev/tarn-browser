// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::motion::Smooth;
use nsh_base::ButtonElement;
use nsh_core::element::IntoProp;
use nsh_core::prelude::*;

use crate::controls::{glass_icon_button, pressable, site_tile, tip, typeset};
use crate::icons;
use crate::motion::{fading, popping, popping_up};
use crate::theme::{Paint, SYSTEM_FONT, Secure, TEXT, TEXT_SMALL, Theme};
use browser_core::type_scale;

pub const FIELD: f32 = 30.;
pub const CHIP_INSET: f32 = 3.;
pub const CHIP: f32 = FIELD - 2. - 2. * CHIP_INSET;
pub const CHIP_GLYPH: f32 = 14.;
pub const ADDRESS_WIDTH: f32 = 560.;
pub const ADDRESS_MIN: f32 = 200.;
pub const TOOL_GAP: f32 = 2.;
pub const PALETTE_WIDTH: f32 = 640.;
pub const PALETTE_ROW: f32 = 40.;
pub const PALETTE_DIM: u32 = 0x0000_0059;
const INPUT_ROW: f32 = 52.;
const FOOTER: f32 = 36.;
const ROW_GLYPH: f32 = 28.;
const QUIET_GLYPH: f32 = 15.;
const ROW_PAD: f32 = 6.;
const DETAIL_WIDTH: f32 = 260.;
const EXTENSION: f32 = 26.;
const EXTENSION_GLYPH: f32 = 16.;
const SEARCH_SLOT: f32 = 28.;
const TOOL_GLYPH: f32 = 16.;

pub fn chip_radius() -> f32 {
    Theme::radius_row() - 1. - CHIP_INSET
}

pub fn small(content: impl IntoReactive<SharedString>) -> Text {
    text(content).text_size(px(TEXT_SMALL)).text_color(Theme::muted)
}

pub fn tool_button(glyph: &str, name: &str, side: Placement, press: impl Fn() + 'static) -> ButtonElement {
    let shown = view().size_full().items_center().justify_center().child(icons::icon(glyph, TOOL_GLYPH));
    glass_icon_button(shown, name.to_owned(), press).tooltip(tip(name, side))
}

/// `tool_button` that also answers a long press and a secondary click.
pub fn hold_tool_button(glyph: &str, name: &str, side: Placement, press: impl Fn() + 'static, hold: (&'static str, impl Fn() + Clone + 'static)) -> View {
    let shown = view().size_full().items_center().justify_center().child(icons::icon(glyph, TOOL_GLYPH));
    crate::controls::hold_icon_button(shown, name.to_owned(), true, press, hold).tooltip(tip(name, side))
}

pub fn tools() -> View {
    view().flex_row().items_center().gap(px(TOOL_GAP))
}

pub fn capsule(open: impl Fn() -> bool + Copy + 'static) -> View {
    view()
        .flex_row()
        .flex_1()
        .max_w(px(ADDRESS_WIDTH))
        .items_center()
        .px(px(CHIP_INSET))
        .h(px(FIELD))
        .rounded(px(Theme::radius_row()))
        .bg(move || if open() { Secure::pressed() } else { Secure::chip() })
        .shadow(crate::theme::secure_sink())
        .font_family(SYSTEM_FONT)
        .text_color(Secure::faint)
        .map(|v| crate::glass::secure(v, Theme::radius_row, move || if open() { Secure::pressed() } else { Secure::chip() }))
}

pub fn address_text(name: &'static str, host: impl Fn() -> (String, bool) + Copy + 'static, press: impl Fn() + 'static) -> ButtonElement {
    pressable(name, press).flex_1().min_w(px(0.)).h_full().flex_row().items_center().justify_center().px_2().child(dynamic(move || {
        let (host, insecure) = host();
        if host.is_empty() {
            return text("Search or enter address").text_size(px(TEXT)).text_color(Secure::faint()).number_of_lines(1).into_element();
        }
        let line = |t: String| text(t).text_size(px(TEXT)).number_of_lines(1);
        view()
            .flex_row()
            .min_w(px(0.))
            .children(insecure.then(|| line("Not Secure — ".to_owned()).flex_none().text_color(Secure::warning())))
            .child(line(host).min_w(px(0.)).flex_shrink(1.).text_overflow(nsh_core::EllipsizeMode::Head).text_color(if insecure {
                Secure::warning()
            } else {
                Secure::text()
            }))
            .into_element()
    }))
}

pub fn search_slot() -> View {
    view().w(px(SEARCH_SLOT)).items_center().child(icons::icon(icons::SEARCH, CHIP_GLYPH))
}

pub fn shield_chip(
    name: impl Fn() -> SharedString + 'static,
    raised: impl Fn() -> Option<String> + Copy + 'static,
    count: impl Fn() -> Option<String> + Copy + 'static,
    press: impl Fn() + 'static,
) -> ButtonElement {
    let color = move || if raised().is_some() { Secure::shield_raised() } else { Secure::muted() };
    nsh_base::button()
        .accessibility_label(name)
        .on_press(press)
        .flex_row()
        .items_center()
        .gap_1()
        .flex_none()
        .h(px(CHIP))
        .px(px(6.))
        .rounded(px(chip_radius()))
        .bg(Secure::control)
        .smooth()
        .hover(|s| s.bg(Secure::hover()))
        .active(|s| crate::motion::pressed(s.bg(Secure::pressed())))
        .text_color(color)
        .child(dynamic(move || popping(view().child(icons::icon(if raised().is_some() { icons::SHIELD_CHECK } else { icons::SHIELD }, CHIP_GLYPH)))))
        .child(dynamic(move || raised().map(|level| small(level).text_color(color()).font_family(SYSTEM_FONT).font_weight(FontWeight::MEDIUM))))
        .child(dynamic(move || count().map(|n| small(n).text_color(color()).font_family(SYSTEM_FONT))))
}

pub fn chip_button(glyph: &str, name: &str, on: impl Fn() -> bool + 'static, press: impl Fn() + 'static) -> ButtonElement {
    nsh_base::button()
        .accessibility_label(name.to_owned())
        .on_press(press)
        .tooltip(tip(name, Placement::Bottom))
        .h(px(CHIP))
        .px(px(6.))
        .items_center()
        .justify_center()
        .rounded(px(chip_radius()))
        .smooth()
        .hover(|s| s.bg(Secure::hover()))
        .active(|s| crate::motion::pressed(s.bg(Secure::pressed())))
        .text_color(move || if on() { Theme::accent() } else { Secure::muted() })
        .child(view().h_full().justify_center().child(icons::icon(glyph, CHIP_GLYPH)))
}

pub fn badge_color(color: Option<[u8; 4]>) -> Rgba {
    color.map_or_else(Theme::accent, |[r, g, b, a]| Rgba { r: f32::from(r) / 255., g: f32::from(g) / 255., b: f32::from(b) / 255., a: f32::from(a) / 255. })
}

pub fn extension_button(name: String, icon: Option<String>, badge: Option<(String, Rgba)>, press: impl Fn() + 'static) -> ButtonElement {
    let letter = name.chars().next().map(|c| c.to_lowercase().to_string()).unwrap_or_default();
    let badge = badge.map(|(text_, fill)| {
        view()
            .absolute()
            .bottom(px(-2.))
            .right(px(-4.))
            .px(px(3.))
            .rounded(px(4.))
            .bg(fill)
            .child(text(text_).text_size(px(9.)).text_color(Theme::on_fill(fill)))
    });
    pressable(name.clone(), press)
        .tooltip(tip(&name, Placement::Bottom))
        .relative()
        .w(px(EXTENSION))
        .h(px(EXTENSION))
        .items_center()
        .justify_center()
        .rounded(px(Theme::radius_small()))
        .child(crate::glass::backdrop(Theme::radius_small(), Theme::surface))
        .child(view().size_full().items_center().justify_center().child(match icon {
            Some(path) => image(path).w(px(EXTENSION_GLYPH)).h(px(EXTENSION_GLYPH)).into_element(),
            None => site_tile(None, &letter, EXTENSION_GLYPH).into_element(),
        }))
        .children(badge)
}

pub fn picked_fill(picked: bool) -> Rgba {
    if picked { Theme::selected() } else { rgba(0) }
}

pub fn row<M>(name: impl IntoProp<Option<SharedString>, M>, press: impl Fn() + 'static) -> ButtonElement {
    pressable(name, press).flex_row().items_center().gap_3().mx(px(ROW_PAD)).h(px(PALETTE_ROW)).px(px(ROW_PAD)).rounded(px(Theme::radius_row()))
}

/// A row's icon on its own, without a box behind it.
pub fn row_glyph(glyph: &str, picked: impl Fn() -> bool + 'static) -> View {
    view().w(px(ROW_GLYPH)).items_center().text_color(move || if picked() { Theme::text() } else { Theme::faint() }).child(icons::icon(glyph, QUIET_GLYPH))
}

/// A row's shortcut as one grey label, written the way the keyboard shows it.
pub fn row_keys(keys: &str, picked: impl Fn() -> bool + 'static) -> Text {
    typeset(keys.to_owned(), type_scale::DETAIL).text_color(move || if picked() { Theme::muted() } else { Theme::faint() }).accessibility_elements_hidden(true)
}

/// What the keys do, said once under the list (`browser_core::palette::footer_hints`), while
/// the on-screen keyboard is hidden. The command bar shows on Linux and in the Mac layout,
/// which only tablets offer; there, with the field focused, the on-screen keyboard is hidden
/// only while a hardware keyboard is in use.
pub fn palette_footer(on_actions: impl Fn() -> bool + Copy + 'static) -> AnyElement {
    when(
        || keyboard_height().0 == 0.,
        move || {
            dynamic(move || {
                crate::grouped::hint_row(browser_core::palette::footer_hints(on_actions())).px_4().h(px(FOOTER)).border_t_1().border_color(Theme::hairline)
            })
        },
    )
    .into_element()
}

pub fn row_site(icon: Option<String>, host: &str) -> View {
    view().w(px(ROW_GLYPH)).items_center().child(site_tile(icon, host, 20.))
}

pub fn row_section(name: &str) -> View {
    view().px(px(12.)).pt_2().pb_1().child(crate::controls::small_label(name))
}

pub fn row_detail(content: impl IntoReactive<SharedString>) -> Text {
    small(content).max_w(px(DETAIL_WIDTH)).number_of_lines(1)
}

pub fn row_address(host: String, rest: String) -> View {
    view()
        .flex_row()
        .max_w(px(DETAIL_WIDTH))
        .min_w(px(0.))
        .child(small(host).min_w(px(0.)).flex_shrink(1.).number_of_lines(1).text_overflow(nsh_core::EllipsizeMode::Head))
        .child(small(rest).min_w(px(0.)).flex_shrink(100.).number_of_lines(1))
}

pub fn row_name(content: impl IntoReactive<SharedString>, color: Rgba) -> Text {
    text(content).text_size(px(TEXT)).text_color(color).flex_1().number_of_lines(1)
}

pub fn rows() -> View {
    view().flex_col().gap(px(TOOL_GAP)).py(px(ROW_PAD))
}

fn commands_badge() -> View {
    view()
        .flex_row()
        .items_center()
        .gap_1()
        .h(px(22.))
        .px_2()
        .rounded(px(Theme::radius_control(22.)))
        .bg(Theme::accent_soft)
        .text_color(Theme::space_label)
        .child(icons::icon(icons::COMMAND, 11.))
        .child(small("Commands").text_color(Theme::space_label))
}

pub fn palette(
    field: impl IntoElement,
    (listing, on_actions): (impl Fn() -> bool + 'static, impl Fn() -> bool + Copy + 'static),
    list: impl IntoElement,
    close: impl Fn() + 'static,
) -> View {
    let head = view()
        .flex_row()
        .items_center()
        .gap_3()
        .px_4()
        .h(px(INPUT_ROW))
        .border_b_1()
        .border_color(Theme::hairline)
        .text_color(Theme::muted)
        .child(icons::icon(icons::SEARCH, TOOL_GLYPH))
        .child(field)
        .child(when(listing, commands_badge));
    let card = view()
        .flex_col()
        .w(px(PALETTE_WIDTH))
        .max_w(relative(1.))
        .rounded(px(Theme::radius_card()))
        .lifted((18., 48.))
        .overflow_hidden()
        .child(head)
        .child(scroll().flex_shrink(1.).keyboard_taps(KeyboardTaps::Handled).child(list))
        .child(palette_footer(on_actions));
    let dim = nsh_base::button().accessibility_label("Close").on_press(close).absolute().inset_0().bg(rgba(PALETTE_DIM));
    view()
        .absolute()
        .inset_0()
        .flex_col()
        .items_center()
        .px_4()
        .child(fading(dim))
        .child(view().flex_grow(1.))
        .child(if crate::motion::from_origin() { crate::motion::Grow::from_press().bind(card) } else { popping_up(card) })
        .child(view().flex_grow(6.))
}

#[cfg(test)]
mod tests {
    /// The address field's glass is tinted with its `Secure` fill and takes no theme outline
    /// (threat model S29), as the Mac's `ui::glass::secure` does.
    #[test]
    fn the_address_field_takes_the_secure_glass() {
        let body = |source: &str, name: &str| {
            let source = source.replace("\r\n", "\n");
            let start = source.find(name).unwrap_or_else(|| panic!("{name} not found"));
            source[start..start + source[start..].find("\n}\n").unwrap()].to_owned()
        };
        let capsule = body(include_str!("toolbar.rs"), "pub fn capsule(");
        assert!(capsule.contains("glass::secure(") && !capsule.contains("glass::behind("), "the capsule takes the secure glass");
        let secure = body(include_str!("glass.rs"), "pub fn secure<");
        assert!(
            secure.ends_with("true, false)))") && !secure.contains("border_color(") && !secure.contains("Theme::ring"),
            "the secure glass keeps the field's edge"
        );
    }

    #[test]
    fn security_ui_takes_no_glass() {
        let sources = [
            (include_str!("toolbar.rs"), ["pub fn capsule(", "pub fn address_text(", "pub fn shield_chip("].as_slice()),
            (
                include_str!("controls.rs"),
                [
                    "pub fn secure_button(",
                    "pub fn secure_icon_pill(",
                    "pub fn lit_secure_surface(",
                    "pub fn tinted_tile(",
                    "pub fn glowing_tile(",
                    "pub fn key_cap_on(",
                    "pub fn return_hint(",
                    "pub fn stopped_chip(",
                ]
                .as_slice(),
            ),
            (
                include_str!("question.rs"),
                [
                    "fn line(",
                    "fn head(",
                    "fn words(",
                    "fn message(",
                    "fn note(",
                    "fn answer(",
                    "fn answers<",
                    "fn lasts(",
                    "fn field(",
                    "pub fn card(",
                    "pub fn rows_in(",
                    "pub fn prompt(",
                    "pub fn external(",
                    "pub fn blocked(",
                    "pub fn https(",
                    "pub fn certificate<",
                    "fn chain(",
                ]
                .as_slice(),
            ),
            (include_str!("request.rs"), ["pub fn request_mark(", "pub fn pointing_card(", "fn tail_view("].as_slice()),
            (include_str!("confirm.rs"), ["fn secure_card(", "fn head("].as_slice()),
        ];
        for (source, functions) in sources {
            let source = source.replace("\r\n", "\n");
            for name in functions {
                let start = source.find(name).unwrap_or_else(|| panic!("{name} not found"));
                let body = &source[start..start + source[start..].find("\n}\n").unwrap()];
                let themables = if *name == "pub fn capsule(" { ["sunken("].as_slice() } else { ["glass", "liquid", "sunken("].as_slice() };
                for themable in themables {
                    assert!(!body.contains(themable), "{name} uses {themable}; give it an opaque Secure fill");
                }
                for call in body.split("Theme::").skip(1) {
                    assert!(["radius_", "on_fill("].iter().any(|a| call.starts_with(a)), "{name} calls Theme::{}", &call[..call.len().min(24)]);
                }
            }
        }
    }
}
