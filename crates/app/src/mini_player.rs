// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The sidebar's mini-player for media playing in a tab that is not on screen.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

use browser_core::media::{Control, POLL};
use browser_core::page_ops::{MediaState, MeetChat};
use engine::page_scripts::PipMode;
use futures::StreamExt;
use futures::channel::mpsc;
use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, AppContext, Context, Entity, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Subscription,
    Task, Window, div, px,
};
use ui::controls::{field, icon_button, surface, tab_stop, tooltip};
use ui::icon::{ICON, Icon, icon};
use ui::motion::{GROW, pop_in, transition};
use ui::text::OneLine;
use ui::text_input::{TextInput, TextInputEvent};
use ui::theme::{TEXT_SMALL, Theme};

use crate::browser::{Browser, TabKey};

/// The card's height with its margin below.
const HEIGHT: f32 = 40.;

/// The media last shown, kept while the card eases out after it ends.
#[derive(Default)]
struct Ending {
    last: Option<(TabKey, MediaState)>,
    since: Option<Instant>,
}

impl Ending {
    /// The media to draw now, and since when it has been easing out once `shown` is gone. A private
    /// tab's, or any with `reduce`, goes at once.
    fn next(&mut self, shown: Option<(TabKey, &MediaState)>, now: Instant, reduce: bool) -> Option<(TabKey, MediaState, Option<Instant>)> {
        if let Some((key, state)) = shown {
            *self = Ending { last: Some((key, state.clone())), since: None };
            return Some((key, state.clone(), None));
        }
        let (key, state) = self.last.clone()?;
        let since = *self.since.get_or_insert(now);
        if reduce || key.private || now - since >= GROW {
            *self = Ending::default();
            return None;
        }
        Some((key, state, Some(since)))
    }
}

#[derive(Default)]
pub struct MiniPlayer {
    pub(crate) player: browser_core::media::Player,
    auto_pip: browser_core::media::AutoPip,
    poll: Option<Task<()>>,
    /// A Chromium tab whose video came back from Picture in Picture, to show on the next frame.
    returned: Option<TabKey>,
    ending: RefCell<Ending>,
    /// The chat of a Meet call whose tab the card shows (S37), and the field to answer it.
    chat: Option<(TabKey, MeetChat)>,
    chat_input: Option<(TabKey, Entity<TextInput>, Subscription)>,
    /// The latest read or send asked of the chat; an older answer is dropped.
    chat_asked: u64,
}

/// The chat lines the card shows under a Meet call.
const CHAT_SHOWN: usize = 3;

impl Browser {
    /// Asks `key`'s page for its media once and shows the answer.
    pub(crate) fn ask_media(&mut self, key: TabKey, cx: &mut Context<Self>) {
        let Some(view) = self.views.get(&key) else { return };
        let (weak, (tx, mut rx)) = (Rc::downgrade(view), mpsc::unbounded());
        view.media_state(move |raw| drop(tx.unbounded_send(raw)));
        cx.spawn(async move |this, cx| {
            let Some(raw) = rx.next().await else { return };
            this.update(cx, |b, cx| {
                if b.same_view(key, &weak) {
                    let state = MediaState::parse(&raw);
                    let back = b.mini_player.auto_pip.returned(key, state.as_ref());
                    // WebKit sends `PictureInPictureReturn` instead.
                    if back && b.views.get(&key).is_some_and(|v| v.is_chromium()) && b.mini_player.auto_pip.may_show(Instant::now()) {
                        b.mini_player.returned = Some(key);
                        cx.notify();
                    }
                    if b.mini_player.player.answer(key, state) {
                        cx.notify();
                    }
                    if b.mini_player.player.tab() == Some(key) {
                        b.ask_meet(key, cx);
                    } else {
                        b.mini_player.chat.take_if(|(k, _)| *k == key);
                    }
                    b.poll_media(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// The view of `key` when it shows a Meet call Tarn's Meet script may read (S37).
    fn meet_view(&self, key: TabKey) -> Option<&Rc<engine::WebView>> {
        let view = self.views.get(&key)?;
        let url = view.url()?.to_string();
        browser_core::page_ops::meet_chat_allowed(&url, key.private, self.level_for_tab(key, &url)).then_some(view)
    }

    /// Asks `key`'s Meet call for its chat once the card shows its media; any other page has none.
    fn ask_meet(&mut self, key: TabKey, cx: &mut Context<Self>) {
        let Some(view) = self.meet_view(key) else {
            if self.mini_player.chat.take_if(|(k, _)| *k == key).is_some() {
                cx.notify();
            }
            return;
        };
        let (weak, (tx, rx)) = (Rc::downgrade(view), mpsc::unbounded());
        view.meet_chat(move |raw| drop(tx.unbounded_send(raw)));
        self.await_meet(key, weak, rx, cx);
    }

    /// Shows the chat a read or a send of `key`'s view answers, while the view is still the tab's.
    fn await_meet(&mut self, key: TabKey, weak: std::rc::Weak<engine::WebView>, mut rx: mpsc::UnboundedReceiver<String>, cx: &mut Context<Self>) {
        self.mini_player.chat_asked += 1;
        let asked = self.mini_player.chat_asked;
        cx.spawn(async move |this, cx| {
            let Some(raw) = rx.next().await else { return };
            this.update(cx, |b, cx| {
                if b.same_view(key, &weak) && b.mini_player.chat_asked == asked {
                    b.meet_answered(key, &raw, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Keeps `key`'s chat, with a field of its own: a line typed for one call never goes to another.
    fn meet_answered(&mut self, key: TabKey, raw: &str, cx: &mut Context<Self>) {
        self.mini_player.chat = MeetChat::parse(raw).map(|chat| (key, chat));
        if self.mini_player.chat.is_some() && self.mini_player.chat_input.as_ref().is_none_or(|(k, ..)| *k != key) {
            let input = cx.new(|cx| TextInput::new("Message the call", cx).tab_stop());
            let sub = cx.subscribe(&input, move |b, _, event: &TextInputEvent, cx| {
                if matches!(event, TextInputEvent::Submit) {
                    b.send_meet(key, cx);
                }
            });
            self.mini_player.chat_input = Some((key, input, sub));
        }
        cx.notify();
    }

    /// Sends the line the user typed under the card to `key`'s Meet call.
    fn send_meet(&mut self, key: TabKey, cx: &mut Context<Self>) {
        let Some(input) = self.mini_player.chat_input.as_ref().filter(|(k, ..)| *k == key).map(|(_, input, _)| input.clone()) else { return };
        let Some(line) = browser_core::page_ops::meet_line(input.read(cx).text()) else { return };
        let Some(view) = self.meet_view(key) else { return };
        let (weak, (tx, rx)) = (Rc::downgrade(view), mpsc::unbounded());
        view.meet_send(&line, move |raw| drop(tx.unbounded_send(raw)));
        input.update(cx, |input, cx| input.set_text("", cx));
        self.await_meet(key, weak, rx, cx);
    }

    /// The tabs to ask again after `POLL`; a WebKit tab only while it is the player's, since the
    /// engine itself tells when its video returns.
    fn media_due(&self) -> Vec<TabKey> {
        let player = &self.mini_player.player;
        let chromium = |k: &TabKey| self.views.get(k).is_some_and(|v| v.is_chromium());
        self.mini_player.auto_pip.due(player).into_iter().filter(|k| player.polls() && player.tab() == Some(*k) || chromium(k)).collect()
    }

    /// One timer while a tab is due; none otherwise.
    fn poll_media(&mut self, cx: &mut Context<Self>) {
        if self.mini_player.poll.is_some() || self.media_due().is_empty() {
            return;
        }
        self.mini_player.poll = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(POLL).await;
            this.update(cx, |b, cx| {
                b.mini_player.poll = None;
                for key in b.media_due() {
                    b.ask_media(key, cx);
                }
            })
            .ok();
        }));
    }

    /// Drops `key` from the mini-player once its view is gone; a video Tarn moved into Picture in
    /// Picture comes back out, since the tab closes or shows in another window.
    pub(crate) fn forget_media(&mut self, key: TabKey) {
        self.mini_player.player.forget(key);
        self.mini_player.chat.take_if(|(k, _)| *k == key);
        self.mini_player.chat_input.take_if(|(k, ..)| *k == key);
        if self.mini_player.auto_pip.take(key) {
            self.exit_pip(key);
        }
    }

    /// The tabs on screen: the active tab, or every pane of its split, and a tab still fading out.
    fn screen_tabs(&self) -> Vec<TabKey> {
        let active = self.model.active;
        let mut tabs = active.and_then(|k| self.splits.of(k)).map_or_else(|| active.into_iter().collect(), |s| s.panes().to_vec());
        let fading = self.page_fade.as_ref().and_then(|(view, _)| self.views.iter().find(|(_, v)| Rc::ptr_eq(v, view)));
        tabs.extend(fading.map(|(k, _)| *k).filter(|k| !tabs.contains(k)));
        tabs
    }

    /// Shows the tab whose video came back from Picture in Picture, without raising Tarn.
    pub(crate) fn show_returned_media(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(key) = self.mini_player.returned.take() {
            cx.defer_in(window, move |b, window, cx| b.open_media_tab(key, window, cx));
        }
    }

    /// Shows the tab whose Picture in Picture window's button the user pressed, with Tarn in front.
    pub(crate) fn show_media_tab(&mut self, key: TabKey, window: &mut Window, cx: &mut Context<Self>) {
        window.activate_window();
        self.open_media_tab(key, window, cx);
    }

    /// Called on every render, after whatever changed the tabs on screen: a playing video of a tab
    /// that left moves into Picture in Picture, and one Tarn moved there comes back with its tab.
    /// A tab that left is asked for its media only here, since while it fades out it counts as on screen.
    pub(crate) fn settle_screen(&mut self, cx: &mut Context<Self>) {
        let (left, back) = self.mini_player.auto_pip.screen(self.screen_tabs());
        for key in left {
            self.ask_media(key, cx);
            self.leave_for_pip(key, cx);
        }
        for key in back {
            self.exit_pip(key);
        }
    }

    /// Asks the engine first whether the page plays (on WebKit its own playback state), so a page
    /// that plays nothing gets no script, and with it no gesture, when its tab leaves the screen.
    fn leave_for_pip(&mut self, key: TabKey, cx: &mut Context<Self>) {
        let Some(view) = self.views.get(&key).filter(|v| self.may_pip(key, v)) else { return };
        let (weak, (tx, mut rx)) = (Rc::downgrade(view), mpsc::unbounded());
        view.media_playing(move |playing| drop(tx.unbounded_send(playing)));
        cx.spawn(async move |this, cx| {
            if rx.next().await != Some(true) {
                return;
            }
            this.update(cx, |b, cx| {
                let Some(view) = weak.upgrade().filter(|v| b.same_view(key, &weak) && !b.screen_tabs().contains(&key) && b.may_pip(key, v)) else { return };
                let (tx, mut rx) = mpsc::unbounded();
                view.picture_in_picture(PipMode::Enter, move |result| drop(tx.unbounded_send(result)));
                cx.spawn(async move |this, cx| {
                    let Some(result) = rx.next().await else { return };
                    this.update(cx, |b, cx| {
                        if !b.same_view(key, &weak) {
                            // The view moved to another window or was replaced meanwhile.
                            if let Some(view) = weak.upgrade().filter(|_| result == "pip") {
                                view.picture_in_picture(PipMode::Exit, |_| {});
                            }
                        } else if b.mini_player.auto_pip.answered(key, &result, b.screen_tabs().contains(&key)) {
                            b.exit_pip(key);
                        }
                        b.poll_media(cx);
                    })
                    .ok();
                })
                .detach();
            })
            .ok();
        })
        .detach();
    }

    /// The switch is on, the tab is not muted in Tarn, and no script of Tarn's may run under Lockdown.
    fn may_pip(&self, key: TabKey, view: &engine::WebView) -> bool {
        let url = view.url().map(|u| u.to_string()).unwrap_or_default();
        self.pref(crate::prefs::Pref::AutoPictureInPicture) && !view.is_muted() && self.level_for_tab(key, &url) != shield::ShieldLevel::Lockdown
    }

    fn exit_pip(&self, key: TabKey) {
        if let Some(view) = self.views.get(&key) {
            view.picture_in_picture(PipMode::Exit, |_| {});
        }
    }

    fn press_media(&mut self, control: Control, cx: &mut Context<Self>) {
        let Some((key, state)) = self.mini_player.player.shown(&[]) else { return };
        let Some(view) = self.views.get(&key) else { return };
        view.media_command(control.command(state.playing));
        self.mini_player.player.pressed(control);
        self.ask_media(key, cx);
        cx.notify();
    }

    fn open_media_tab(&mut self, key: TabKey, window: &mut Window, cx: &mut Context<Self>) {
        let space = self.store(key.private).tab(key.id).ok().map(|t| t.space_id);
        let ix = self.model.spaces.iter().position(|s| s.private == key.private && Some(s.space.id) == space);
        if let Some(ix) = ix.filter(|ix| *ix != self.model.space_ix) {
            self.switch_space(ix, window, cx);
        }
        self.switch_to(key, window, cx);
    }
}

pub(crate) fn render(b: &Browser, cx: &mut Context<Browser>) -> Option<AnyElement> {
    let visible: Vec<TabKey> = b.model.active.into_iter().chain(b.mini_player.player.tab().filter(|k| b.in_split(*k))).collect();
    let now = Instant::now();
    let reduce = ui::motion::reduced();
    let (key, state, ending) = b.mini_player.ending.borrow_mut().next(b.mini_player.player.shown(&visible), now, reduce)?;
    if ending == Some(now) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(GROW).await;
            this.update(cx, |_, cx| cx.notify()).ok();
        })
        .detach();
    }
    let live = ending.is_none();
    let playing = state.playing;
    let title = SharedString::from(ui::text::bounded_title(&state.title));
    let buttons = Control::ALL.into_iter().enumerate().map(|(ix, control)| {
        let glyph = Icon::named(control.glyph(playing)).unwrap_or(Icon::Info);
        tab_stop(icon_button(("media-control", ix), glyph, true))
            .tooltip(tooltip(control.label(playing), None))
            .when(live, |d| d.on_click(cx.listener(move |b, _, _, cx| b.press_media(control, cx))))
    });
    let open = tab_stop(div().id("media-title"))
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .gap_1p5()
        .cursor_pointer()
        .child(match b.tab_url(key) {
            Some(url) => crate::sidebar::tab_site_icon(b, key, &url, ICON),
            None => icon(Icon::Music, ICON, Theme::muted()).into_any_element(),
        })
        .child(div().flex_1().min_w_0().text_size(px(TEXT_SMALL)).one_line(title.clone()))
        .tooltip(tooltip(title, None))
        .when(live, |d| d.on_click(cx.listener(move |b, _, window, cx| b.open_media_tab(key, window, cx))));
    let row = div().flex().items_center().gap_1().child(open).children(buttons);
    let chat = b.mini_player.chat.as_ref().filter(|(k, _)| live && *k == key).zip(b.mini_player.chat_input.as_ref().filter(|(k, ..)| *k == key)).map(
        |((_, chat), (_, input, _))| {
            let lines = chat.lines.iter().skip(chat.lines.len().saturating_sub(CHAT_SHOWN)).map(|(who, said)| {
                let line = if who.is_empty() { said.clone() } else { format!("{who}: {said}") };
                div().text_size(px(TEXT_SMALL)).text_color(Theme::muted()).one_line(SharedString::from(line))
            });
            div().pr_1p5().pb_1().flex().flex_col().gap_0p5().children(lines).child(field(false).px_1p5().py_0p5().child(input.clone()))
        },
    );
    let card = surface(Theme::radius_panel()).mx_2().mb_1p5().pl_2().pr_0p5().py_0p5().flex().flex_col().child(row).children(chat);
    let card = pop_in(card, ("mini-player", key.id as u64), reduce);
    let card = transition("mini-player-height", live as u8 as f32, GROW, div().child(card), |d, t| {
        if t < 1. { d.overflow_hidden().max_h(px(HEIGHT * t)).opacity(t) } else { d }
    });
    Some(card.into_any_element())
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    fn media(title: &str) -> MediaState {
        MediaState { playing: true, title: title.to_owned(), duration: None, position: None, audible: true, pip: false, back: true }
    }

    #[test]
    fn ended_media_stays_while_the_card_eases_out() {
        let (mut ending, key, start) = (Ending::default(), TabKey { private: false, id: 1 }, Instant::now());
        assert_eq!(ending.next(None, start, false), None);
        assert_eq!(ending.next(Some((key, &media("Song"))), start, false), Some((key, media("Song"), None)));
        let gone = start + Duration::from_millis(5);
        assert_eq!(ending.next(None, gone, false), Some((key, media("Song"), Some(gone))));
        assert_eq!(ending.next(None, gone + GROW / 2, false), Some((key, media("Song"), Some(gone))));
        assert_eq!(ending.next(None, gone + GROW, false), None);
        assert_eq!(ending.next(None, gone + GROW * 2, false), None);
    }

    #[test]
    fn private_or_reduced_media_goes_at_once() {
        let now = Instant::now();
        for (key, reduce) in [(TabKey { private: true, id: 1 }, false), (TabKey { private: false, id: 1 }, true)] {
            let mut ending = Ending::default();
            ending.next(Some((key, &media("Song"))), now, reduce);
            assert_eq!(ending.next(None, now, reduce), None);
            assert!(ending.last.is_none());
        }
    }
}
