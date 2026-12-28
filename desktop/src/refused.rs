// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What Tarn shows in place of its browser window when it may not open its data.

use rune::{AppSpec, Cx, El, Tx, col, row, spacer, text};

use crate::design::{palette, radius, size, space, text as type_};

pub fn show(why: &'static str) {
    eprintln!("tarn: {why}");
    // The next start is a new one, not this window's.
    rune::release_instance();
    AppSpec::without_init("Tarn", (460.0, 220.0), view).with_state(why).run();
}

fn view(why: &&'static str, cx: &mut Cx<&'static str>) -> El {
    let p = palette(cx.system_dark());
    cx.press_on_return();
    let quit = row()
        .key("quit")
        .role("button")
        .label("Quit Tarn")
        .focusable(true)
        .h(size::BUTTON)
        .px(space::S5)
        .radius(radius::CONTROL)
        .center_y()
        .fill(p.press)
        .on_press(|_: &mut &'static str, tx: &mut Tx| tx.quit())
        .child(text("Quit Tarn").font(type_::STRONG).color(p.ink));
    col()
        .fill(p.backdrop)
        .grow(1.0)
        .px(space::S6)
        .py(space::S6)
        .gap(space::S3)
        .child(text("Tarn cannot open its data").font(type_::HEADER).color(p.ink))
        .child(text(*why).font(type_::BODY).color(p.ink_muted).wrap())
        .child(spacer())
        .child(row().child(spacer()).child(quit))
}
