// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use browser_core::assistant::commands::SUMMARIZE;
use nsh_base::button;
use nsh_core::prelude::*;
use serde_json::json;
use tarn_nsh_shared::icons as glyphs;

use super::{Secure, TOUCH_TARGET, Theme, Ui, caption, label, page_props, pulled};
use crate::theme::{ICON, TEXT_TITLE};

/// A peeked link in a sheet over the page: its site and title, Summarise where it is offered (S39),
/// Open in Tab and Close, and the page in a view of the opener's profile.
pub(super) fn sheet(ui: Ui) -> impl IntoElement {
    let props = computed(move || ui.read(|s| s.peek_view()));
    when(move || props.with(Option::is_some), move || peek(ui, props))
}

fn peek(ui: Ui, props: Memo<Option<crate::shell::ViewProps>>) -> impl IntoElement {
    let handle = element_ref();
    let page = signal(props.get_untracked().expect("built once the peek shows"));
    effect(move || {
        if let Some(next) = props.get() {
            page.set(next);
        }
    });
    let heading = computed(move || ui.read(|s| s.peek_heading()).unwrap_or_default());
    let summary = computed(move || ui.read(|s| s.peek_summary_offered()));
    let summarise = move || {
        let mut read = None;
        ui.act(|s| {
            read = s.summarise_peek();
            Vec::new()
        });
        if let Some((name, args)) = read {
            handle.command(name, args);
        }
    };
    let close = move || {
        ui.act_on_screen(|s| {
            s.close_link_peek();
            Vec::new()
        })
    };
    let view_ = page_props(native("tarn.webview"), ui, move || page.get())
        .element_ref(&handle)
        .prop("active", || json!(true))
        .on_native_event(move |e: &NativeEvent| {
            pulled(&e.name);
            let mut commands = Vec::new();
            let moves = matches!(&*e.name, "popup" | "blocked" | "certificate_error" | "crashed");
            ui.run(
                |s| {
                    commands = s.peek_event(&e.name, &e.data);
                    Vec::new()
                },
                moves,
            );
            for (name, args) in commands {
                handle.command(name, args);
            }
        })
        .flex_1();
    view()
        .test_id("link-peek")
        .absolute()
        .inset_0()
        .z_index(4)
        .justify_end()
        .items_center()
        .child(button().accessibility_label("Close Peek").absolute().inset_0().bg(rgba(0x0000_0066)).on_press(close))
        .child(
            view()
                .w_full()
                .h(relative(0.9))
                .rounded_tl(px(Theme::radius_card()))
                .rounded_tr(px(Theme::radius_card()))
                .overflow_hidden()
                .bg(Theme::surface)
                .border_1()
                .border_color(Theme::surface_edge)
                .shadow(Theme::elevation(-4., 24.))
                .pb_safe_area()
                .child(view().items_center().pt_2().child(view().w(px(36.)).h(px(5.)).rounded_full().bg(Theme::faint)))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .pl_4()
                        .pr_2()
                        .min_h(px(TOUCH_TARGET))
                        .child(
                            view()
                                .flex_1()
                                .child(label(move || heading.get().0).font_weight(FontWeight::SEMIBOLD).number_of_lines(1).text_color(Secure::text))
                                .child(caption(move || browser_core::text::bounded_title(&heading.get().1)).number_of_lines(1)),
                        )
                        .child(when(
                            move || summary.get(),
                            move || {
                                button()
                                    .accessibility_label(SUMMARIZE)
                                    .h(px(TOUCH_TARGET))
                                    .px_3()
                                    .justify_center()
                                    .on_press(summarise)
                                    .child(text(SUMMARIZE).text_size(px(TEXT_TITLE)).text_color(Theme::accent_text))
                            },
                        ))
                        .child(
                            button()
                                .accessibility_label("Open in Tab")
                                .h(px(TOUCH_TARGET))
                                .px_3()
                                .justify_center()
                                .on_press(move || {
                                    ui.act(|s| {
                                        s.peek_to_tab();
                                        Vec::new()
                                    })
                                })
                                .child(text("Open in Tab").text_size(px(TEXT_TITLE)).text_color(Theme::accent_text)),
                        )
                        .child(tarn_nsh_shared::controls::icon_button(view().child(glyphs::icon(glyphs::CLOSE, ICON)), "Close", close)),
                )
                .child(view_),
        )
}
