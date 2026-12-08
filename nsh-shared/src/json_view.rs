// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The JSON viewer drawn by the shell over a JSON document (`devkit::json_view`); the page gets no
//! bridge to it.

use std::rc::Rc;

use devkit::json_view::{Kind, MAX_ROWS, Tree};
use nsh_core::prelude::*;

use crate::controls::{accent_pill, label, pill, pressable};
use crate::icons;
use crate::theme::{TEXT_SMALL, Theme};

const ROW: f32 = 24.;

fn value_color(kind: Kind) -> Rgba {
    match kind {
        Kind::String => Theme::success(),
        Kind::Number | Kind::Bool => Theme::warning(),
        Kind::Null | Kind::Array | Kind::Object => Theme::muted(),
    }
}

fn rows(tree: &Tree, mono: &'static str, toggle: Rc<dyn Fn(Vec<usize>)>) -> View {
    let rows: Vec<AnyElement> = tree
        .rows
        .iter()
        .map(|row| {
            let chevron = view()
                .w(px(12.))
                .flex_none()
                .children(row.expandable().then(|| icons::icon(if row.open { icons::CHEVRON_DOWN } else { icons::CHEVRON_RIGHT }, 10.)));
            let name = (!row.label.is_empty()).then(|| text(format!("{}:", row.label)).text_color(Theme::accent_text()));
            let value = text(row.value.clone()).text_color(value_color(row.kind)).truncate();
            let line =
                view().flex_row().items_center().gap_1().h(px(ROW)).pl(px(12. + row.depth as f32 * 16.)).pr_3().child(chevron).children(name).child(value);
            if row.expandable() {
                let (path, toggle) = (row.path.clone(), toggle.clone());
                pressable(if row.open { "Collapse" } else { "Expand" }, move || toggle(path.clone())).flex_row().child(line.flex_1()).into_element()
            } else {
                line.into_element()
            }
        })
        .collect();
    let more = tree.truncated().then(|| text(format!("Only the first {MAX_ROWS} rows are shown.")).text_color(Theme::muted()).px_3());
    view().flex_col().py_2().font_family(mono).text_size(px(TEXT_SMALL)).children(rows).children(more)
}

/// The viewer: a header with the Tree and Raw modes over the tree or the formatted text.
pub fn viewer(tree: &Tree, mono: &'static str, toggle: impl Fn(Vec<usize>) + 'static, set_raw: impl Fn(bool) + Copy + 'static) -> View {
    let mode = |name: &'static str, raw: bool| {
        let press = move || set_raw(raw);
        if tree.raw == raw { accent_pill(name, press) } else { pill(name, press) }
    };
    let header = view()
        .flex_row()
        .items_center()
        .gap_2()
        .h(px(44.))
        .px_3()
        .border_b_1()
        .border_color(Theme::hairline())
        .text_color(Theme::muted())
        .child(icons::icon(icons::CODE, 14.))
        .child(label("JSON"))
        .child(view().flex_1())
        .child(mode("Tree", false))
        .child(mode("Raw", true));
    let body = if tree.raw {
        view().p_3().child(text(tree.pretty.clone()).font_family(mono).text_size(px(TEXT_SMALL)).text_color(Theme::text()).selectable(true))
    } else {
        rows(tree, mono, Rc::new(toggle))
    };
    view().flex_col().flex_1().bg(Theme::page()).child(header).child(scroll().flex_1().child(body))
}
