// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use browser_core::media::Control;
use browser_core::tabs::TabKey;
use nsh_base::input;
use nsh_core::platform::Lifecycle;
use nsh_core::prelude::*;

use crate::controls::{icon_button, icon_size, label, pressable, target_size};
use crate::icons;
use crate::motion::{GROW, layout, popping_up, reduced};
use crate::theme::Theme;

/// The mini-player of `media`: a title, whether it plays and whether its tab is private; it shows
/// while `here` holds. Pressing the title shows its tab, the buttons send `Control`s. When the
/// media ends, or its tab closes or comes on screen, it closes up over `GROW`, still showing what played and taking no
/// presses; a private tab's, one under Reduce Motion and one merely hidden go at once.
pub fn mini_player(
    media: impl Fn() -> Option<(String, bool, bool)> + Copy + 'static,
    here: impl Fn() -> bool + Copy + 'static,
    open: impl Fn() + Copy + 'static,
    press: impl Fn(Control) + Copy + 'static,
) -> AnyElement {
    let shown = computed(move || here().then(media).flatten());
    let wrap = element_ref();
    let kept = signal(shown.get_untracked());
    let closing = signal(false);
    let going: Stored<Option<Spawned<()>>> = stored(None);
    effect(move || {
        let now = shown.get();
        untracked(|| {
            if let Some(task) = going.replace(None) {
                task.cancel();
            }
            let eases = kept.with_untracked(|last| eases_out(now.is_some(), media().is_some(), last.as_ref().map(|m| m.2), reduced()));
            closing.set(eases);
            if eases {
                wrap.animate_layout(layout(GROW));
                going.replace(Some(set_timeout(GROW, move || kept.set(None))));
            } else {
                kept.set(now);
            }
        })
    });
    let title = move || kept.with(|m| m.as_ref().map(|m| browser_core::text::bounded_title(&m.0)).unwrap_or_default());
    let playing = move || kept.with(|m| m.as_ref().is_some_and(|m| m.1));
    let on = computed(move || kept.with(Option::is_some));
    when(
        move || on.get(),
        move || {
            let buttons: Vec<AnyElement> = Control::ALL
                .into_iter()
                .map(|control| {
                    dynamic(move || {
                        let playing = playing();
                        Some(icon_button(icons::icon(icons::glyph(control.glyph(playing)), icon_size()), control.label(playing), move || press(control)))
                    })
                    .into_element()
                })
                .collect();
            let card = popping_up(
                view()
                    .flex_row()
                    .items_center()
                    .gap_1()
                    .p_1()
                    .rounded(px(Theme::radius_panel()))
                    .bg(Theme::panel())
                    .border_1()
                    .border_color(Theme::surface_edge())
                    .child(
                        pressable(move || Some(SharedString::from(title())), open)
                            .flex_1()
                            .min_w(px(0.))
                            .px_2()
                            .py_1()
                            .rounded(px(Theme::radius_row()))
                            .child(label(title).number_of_lines(1_u32)),
                    )
                    .children(buttons),
            );
            view()
                .element_ref(&wrap)
                .overflow_hidden()
                .h(move || if closing.get() { Length::Definite(px(0.).into()) } else { Length::Auto })
                .opacity(move || if closing.get() { 0_f32 } else { 1. })
                .transition_opacity()
                .pointer_events(move || if closing.get() { PointerEvents::None } else { PointerEvents::Auto })
                .child(card)
        },
    )
    .into_element()
}

/// The chat lines shown under a Meet call.
const CHAT_SHOWN: usize = 3;

/// The chat of the Meet call the mini-player shows (S37): its tab and latest lines as (sender,
/// text), and a field whose line `send` gets, with that tab, when the user submits it; another
/// call starts with an empty field. Nothing while `chat` is `None`.
pub fn meet_chat(chat: impl Fn() -> Option<(TabKey, Vec<(String, String)>)> + Copy + 'static, send: impl Fn(TabKey, String) + Copy + 'static) -> AnyElement {
    let draft = signal(String::new());
    let call = computed(move || chat().map(|c| c.0));
    effect(move || {
        call.get();
        untracked(|| draft.set(String::new()));
    });
    let submit = move || {
        if let Some(key) = call.get_untracked() {
            send(key, draft.get_untracked());
            draft.set(String::new());
        }
    };
    when(
        move || call.get().is_some(),
        move || {
            let shown = dynamic(move || {
                let lines = chat()?.1;
                let rows: Vec<AnyElement> = lines
                    .iter()
                    .skip(lines.len().saturating_sub(CHAT_SHOWN))
                    .map(|(who, said)| {
                        let line = if who.is_empty() { said.clone() } else { format!("{who}: {said}") };
                        label(line).number_of_lines(1_u32).text_color(Theme::muted).into_element()
                    })
                    .collect();
                Some(view().gap_1().children(rows))
            });
            let field = input()
                .value(move || draft.get())
                .on_change(move |v: &str| draft.set(v.to_owned()))
                .on_submit(move |_: &str| submit())
                .placeholder("Message the call")
                .placeholder_color(Theme::faint)
                .label("Message the call")
                .h(px(target_size()))
                .px(px(8.))
                .rounded(px(Theme::radius_row()))
                .bg(Theme::raised())
                .border_1()
                .border_color(Theme::hairline())
                .text_color(Theme::text());
            view().gap_1().px_2().pt_1().child(shown).child(field)
        },
    )
    .into_element()
}

/// Whether the player closes up rather than going at once: it is no longer `shown` because there
/// is no `media` for it any more (it ended, its tab closed or came on screen), not because it is
/// merely hidden, in a tab that is not private, without Reduce Motion.
fn eases_out(shown: bool, media: bool, private: Option<bool>, reduced: bool) -> bool {
    !shown && !media && private == Some(false) && !reduced
}

/// Runs `tick` every `period` while `running` holds and the app is active, with no timer otherwise.
pub fn every(period: Duration, running: impl Fn() -> bool + 'static, tick: impl Fn() + Clone + 'static) {
    let timer: Rc<RefCell<Option<Spawned<()>>>> = Rc::default();
    effect(move || {
        if let Some(old) = timer.borrow_mut().take() {
            old.cancel();
        }
        if lifecycle() == Lifecycle::Active && running() {
            let tick = tick.clone();
            *timer.borrow_mut() = Some(untracked(|| set_interval(period, tick)));
        }
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn ended_media_closes_up_except_a_private_tab_or_under_reduce_motion() {
        assert!(super::eases_out(false, false, Some(false), false));
        assert!(!super::eases_out(false, false, Some(true), false), "nothing of a private tab stays on screen");
        assert!(!super::eases_out(false, false, Some(false), true));
        assert!(!super::eases_out(false, true, Some(false), false), "media still playing but hidden goes at once");
        assert!(!super::eases_out(true, true, Some(false), false), "a player that shows is not closing");
        assert!(!super::eases_out(false, false, None, false), "nothing was shown");
    }
}
