// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use futures::channel::oneshot;
use gpui::prelude::FluentBuilder;
use gpui::{
    App, AppContext, Context, EventEmitter, FocusHandle, Focusable, FontWeight, InteractiveElement, IntoElement, KeyDownEvent, KeyUpEvent, ParentElement,
    PromptButton, PromptHandle, PromptLevel, PromptResponse, Render, RenderablePromptHandle, SharedString, StatefulInteractiveElement, Styled, Window, div,
    hsla, px,
};
use ui::controls::{button, glow, key_cap_on, tinted_tile};
use ui::icon::Icon;
use ui::motion::{FADE, animate, popover_motion, reduced};
use ui::theme::{Elevation, TEXT, TEXT_TITLE, Theme};

/// Asks in the window itself, in the app's theme. Only for windows without a web view, which
/// would cover it. An AppKit sheet stays behind when its window closes under it, as Settings and
/// the Library do with their browser window, and later shows as a stray window.
pub(crate) fn ask(level: PromptLevel, message: &str, detail: Option<&str>, answers: &[&str], window: &mut Window, cx: &mut App) -> oneshot::Receiver<usize> {
    cx.set_prompt_builder(build);
    let answer = window.prompt(level, message, detail, answers, cx);
    cx.reset_prompt_builder();
    answer
}

fn build(
    level: PromptLevel,
    message: &str,
    detail: Option<&str>,
    answers: &[PromptButton],
    handle: PromptHandle,
    window: &mut Window,
    cx: &mut App,
) -> RenderablePromptHandle {
    let dialog = cx.new(|cx| Dialog {
        level,
        message: message.to_owned().into(),
        detail: detail.map(|d| d.to_owned().into()),
        answers: answers
            .iter()
            .map(|a| (if matches!(a, PromptButton::Ok(_)) { "OK".into() } else { a.label().clone() }, matches!(a, PromptButton::Cancel(_))))
            .collect(),
        focus: cx.focus_handle(),
    });
    handle.with_view(dialog, window, cx)
}

struct Dialog {
    level: PromptLevel,
    message: SharedString,
    detail: Option<SharedString>,
    answers: Vec<(SharedString, bool)>,
    focus: FocusHandle,
}

impl EventEmitter<PromptResponse> for Dialog {}

impl Focusable for Dialog {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Dialog {
    /// GPUI drops the answered prompt without redrawing the window.
    fn answer(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        cx.emit(PromptResponse(ix));
        window.refresh();
    }
}

impl Render for Dialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        Theme::without_liquid(|| self.modal(cx))
    }
}

impl Dialog {
    fn modal(&mut self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let cancel = self.answers.iter().position(|(_, cancel)| *cancel);
        let buttons = self.answers.iter().enumerate().rev().map(|(ix, (label, is_cancel))| {
            let main = ix == 0 && !is_cancel;
            button(("dialog-answer", ix), label.clone(), main)
                .when(main, |b| b.shadow(glow(Theme::accent())).child(key_cap_on("\u{21a9}", Theme::on_fill(Theme::accent()))))
                .on_click(cx.listener(move |this, _, window, cx| this.answer(ix, window, cx)))
        });
        let tile = match self.level {
            PromptLevel::Info => tinted_tile(Icon::Info, 32., Theme::accent_text()),
            PromptLevel::Warning | PromptLevel::Critical => tinted_tile(Icon::TriangleAlert, 32., Theme::warning()),
        };
        let card = ui::controls::raised_surface(Theme::radius_card(), Elevation::Modal.offset_blur())
            .w(px(380.))
            .max_w_full()
            .p_5()
            .flex()
            .flex_col()
            .gap_2()
            .text_size(px(TEXT))
            .text_color(Theme::text())
            .child(
                div().flex().items_start().gap_3().child(tile).child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .pt_1()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(div().text_size(px(TEXT_TITLE)).font_weight(FontWeight::SEMIBOLD).child(self.message.clone()))
                        .children(self.detail.clone().map(|d| div().text_color(Theme::muted()).child(d))),
                ),
            )
            .child(div().pt_3().flex().flex_wrap().justify_end().gap_2().children(buttons));
        let reduce = reduced();
        let scrim = div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
                    this.answer(cancel.unwrap_or(0), window, cx);
                    cx.stop_propagation();
                }
            }))
            // On release: answering on the press hands focus back to the button that asked, whose
            // click GPUI fires on that same Enter's release and so asks again. A focused answer
            // button takes its own Enter.
            .on_key_up(cx.listener(|this, event: &KeyUpEvent, window, cx| {
                if event.keystroke.key == "enter" && !event.keystroke.modifiers.modified() && this.focus.is_focused(window) {
                    this.answer(0, window, cx);
                    cx.stop_propagation();
                }
            }))
            .occlude()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .p_4()
            .child(popover_motion(card.relative(), "dialog", false, reduce));
        if reduce {
            return scrim.bg(hsla(0., 0., 0., 0.3)).into_any_element();
        }
        animate(scrim, "dialog-scrim", FADE, false, |el, t| el.bg(hsla(0., 0., 0., 0.3 * t)))
    }
}
