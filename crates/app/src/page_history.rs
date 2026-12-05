// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

use browser_core::page_history::{HOLD, List};
use engine::menu::Item;
use gpui::{Bounds, Context, Div, InteractiveElement, MouseButton, ParentElement, Pixels, Stateful, StatefulInteractiveElement, Window, actions, px};
use url::Url;

use crate::browser::{Browser, Cmd, TabKey};

actions!(tarn, [ShowBackHistory, ShowForwardHistory]);

/// Back's and Forward's bounds as last painted, so a list opened from the keyboard drops from its
/// button, and the press that may become a hold.
#[derive(Default)]
pub(crate) struct Press {
    at: [Rc<Cell<Bounds<Pixels>>>; 2],
    down: Option<Instant>,
    held: bool,
}

/// Back (`true`) or Forward: a click steps, a hold or a right-click lists that side's pages.
pub(crate) fn button(b: &Browser, button: Stateful<Div>, back: bool, cx: &mut Context<Browser>) -> Stateful<Div> {
    let side = usize::from(!back);
    button
        .child(crate::address::measure(b.history_press.at[side].clone()))
        .on_mouse_down(MouseButton::Left, cx.listener(move |b, _, w, cx| b.hold_history(back, w, cx)))
        .on_mouse_up(MouseButton::Left, cx.listener(|b, _, _, _| b.history_press.down = None))
        .on_mouse_up_out(MouseButton::Left, cx.listener(|b, _, _, _| b.history_press.down = None))
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |b, _, w, cx| {
                b.history_menu(back, w, cx);
            }),
        )
        .on_click(cx.listener(move |b, event: &gpui::ClickEvent, _, _| {
            if !std::mem::take(&mut b.history_press.held) || event.is_keyboard() {
                if back { b.back() } else { b.forward() }
            }
        }))
}

impl Browser {
    fn hold_history(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let started = Instant::now();
        self.history_press.down = Some(started);
        self.history_press.held = false;
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(HOLD).await;
            this.update_in(cx, |b, window, cx| {
                if b.history_press.down == Some(started) {
                    b.history_press.down = None;
                    b.history_press.held = b.history_menu(back, window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// The active tab's back (`true`) or forward pages as a menu from its button, read from the
    /// web view now and not kept; picking one goes there as Back does.
    /// Whether it showed one: a restored tab on Windows can step back past every page listed.
    pub(crate) fn history_menu(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let (Some(key), Some(view)) = (self.model.active, self.active_view()) else { return false };
        let list = List::one(&view.history_list(back), back);
        let entries = if back { list.back } else { list.forward };
        if entries.is_empty() {
            return false;
        }
        let items = entries
            .into_iter()
            .map(|e| Item::action(e.menu_title(), Cmd::GoToHistory(key, e.offset, e.url.clone())).image(self.site_image(e.url.as_str())))
            .collect();
        self.menu_at = Some(self.history_press.at[usize::from(!back)].get()).filter(|b| b.size.width > px(0.));
        self.show_menu(items, window, cx);
        true
    }

    pub(crate) fn go_to_history(&mut self, key: TabKey, offset: i32, url: &Url) {
        if let Some(view) = self.views.get(&key).filter(|_| self.model.active == Some(key)) {
            view.go_to_history(offset, url);
        }
    }
}
