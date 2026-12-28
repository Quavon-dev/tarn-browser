// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What plays in a tab that is not on screen: a card in the sidebar with its controls and, for a
//! Meet call, its chat; and a video that goes into Picture in Picture when its tab is left.

use browser_core::media::{AutoPip, Control, Player};
use browser_core::page_ops::{MediaState, MeetChat, meet_chat_allowed, meet_line};
use browser_core::tabs::TabKey;
use engine::page_scripts::PipMode;
use rune::{Align, El, Side, TextEdit, Tx, col, row, text, text_input};

use crate::design::{Palette, radius, size, space, text as type_};
use crate::icons::glyph;
use crate::state::State;
use crate::tip::Tip;
use crate::tools::Answer;
use crate::views::{button, favicon, prose};
use crate::web::{Msg, on_view};

/// The chat lines the card shows under a call.
const CHAT_SHOWN: usize = 3;

#[derive(Default)]
pub struct Media {
    player: Player,
    pip: AutoPip,
    chat: Option<(TabKey, MeetChat)>,
    /// The line being typed, and the call it is for: it never goes to another.
    line: (Option<TabKey>, TextEdit),
}

impl State {
    /// Whether a page that plays nothing says so again, which changes nothing this shell draws.
    pub fn stays_silent(&self, key: TabKey, answer: &str) -> bool {
        let silent = MediaState::parse(answer).is_none_or(|m| !m.playing && !m.pip);
        silent && self.live.get(&key).is_none_or(|l| !l.playing) && self.tools.media.player.tab() != Some(key)
    }

    /// A page answered what it plays.
    pub fn heard_media(&mut self, key: TabKey, state: Option<MediaState>) {
        let playing = state.as_ref().is_some_and(|m| m.playing);
        if self.pages.contains_key(&key) && self.live_mut(key).playing != playing {
            self.live_mut(key).playing = playing;
            self.sync();
        }
        // WebKit says so itself (`video_returned`).
        let polled = self.pages.get(&key).is_none_or(|p| p.engine() == store::WebEngine::Chromium);
        if self.tools.media.pip.returned(key, state.as_ref()) && polled && self.tools.media.pip.may_show(std::time::Instant::now()) {
            self.video_returned(key);
        }
        self.tools.media.player.answer(key, state);
        if self.tools.media.player.tab() == Some(key) {
            self.ask_meet(key, None);
        }
    }

    /// The user brought a video back from Picture in Picture: its tab and window come forward.
    pub fn video_returned(&mut self, key: TabKey) {
        self.show_media(key);
        self.asked.push((self.at.clone(), std::sync::Arc::new(|s: &mut State, tx: &mut Tx| tx.focus_window(s.at.clone()))));
    }

    /// Reads the chat of a Meet call, after sending `line` when there is one (S37). Whether the
    /// page is one that can take it.
    fn ask_meet(&mut self, key: TabKey, line: Option<String>) -> bool {
        let url = self.pages.get(&key).and_then(|p| p.url());
        let allowed = url.is_some_and(|u| meet_chat_allowed(u.as_str(), key.private, self.stored_level(key, u.as_str())));
        let Some(page) = self.pages.get(&key).filter(|_| allowed) else {
            self.tools.media.chat.take_if(|(k, _)| *k == key);
            return false;
        };
        let send = self.engine.sink(key, Msg::Tool);
        let done = move |chat: String| send(Answer::Meet(chat));
        on_view!(page, v => match &line {
            Some(line) => v.meet_send(line, done),
            None => v.meet_chat(done),
        });
        true
    }

    pub fn heard_meet(&mut self, key: TabKey, raw: &str) {
        let m = &mut self.tools.media;
        m.chat = MeetChat::parse(raw).map(|chat| (key, chat));
        if m.chat.is_some() && m.line.0 != Some(key) {
            m.line = (Some(key), TextEdit::new(""));
        }
    }

    fn send_meet(&mut self) {
        let (Some(key), Some(line)) = (self.tools.media.line.0, meet_line(&self.tools.media.line.1.text)) else { return };
        if self.ask_meet(key, Some(line)) {
            self.tools.media.line.1 = TextEdit::new("");
        }
    }

    /// The media the card shows: none of a tab on screen, whose page has its controls, and a
    /// private tab's only in its own space.
    fn playing_elsewhere(&self) -> Option<(TabKey, &MediaState)> {
        self.tools.media.player.shown(&self.on_screen()).filter(|(k, _)| !k.private || self.model.private())
    }

    pub fn press_media(&mut self, control: Control) {
        let Some((key, playing)) = self.tools.media.player.shown(&[]).filter(|(k, _)| !k.private || self.model.private()).map(|(k, m)| (k, m.playing)) else {
            return self.show_toast("Nothing is playing");
        };
        if let Some(page) = self.pages.get(&key) {
            on_view!(page, v => v.media_command(control.command(playing)));
            self.tools.media.player.pressed(control);
        }
    }

    /// The tab whose sound or video the controls act on; a private one only from a private space.
    pub fn playing_tab(&self) -> Option<TabKey> {
        self.tools.media.player.tab().filter(|k| !k.private || self.model.private())
    }

    /// Shows the tab that plays, in its space.
    pub fn show_playing(&mut self) {
        match self.playing_tab() {
            Some(key) => self.show_media(key),
            None => self.show_toast("Nothing is playing"),
        }
    }

    fn show_media(&mut self, key: TabKey) {
        let space = self.core.store(key.private).tab(key.id).ok().map(|t| t.space_id);
        if let Some(ix) = self.model.spaces.iter().position(|s| s.private == key.private && Some(s.space.id) == space) {
            self.switch_space(ix);
            self.select_key(key);
        }
    }

    pub fn forget_media(&mut self, key: TabKey) {
        let m = &mut self.tools.media;
        m.player.forget(key);
        m.pip.take(key);
        m.chat.take_if(|(k, _)| *k == key);
    }

    /// Moves the playing video of a tab that left the screen into Picture in Picture, and one that
    /// was moved there back out with its tab.
    pub fn poll_media(&mut self) {
        let (left, back) = self.tools.media.pip.screen(self.on_screen());
        let on = browser_core::prefs::AUTO_PICTURE_IN_PICTURE.on(&self.core.disk);
        for key in left.into_iter().filter(|_| on) {
            let Some(url) = self.model.tab(key).map(|t| t.url.clone()) else { continue };
            let Some(page) = self.pages.get(&key).filter(|p| !p.is_muted()) else { continue };
            if self.live.get(&key).is_some_and(|l| l.playing) && !self.locked_down(key, &url) {
                let send = self.engine.sink(key, Msg::Tool);
                page.enter_pip(move |answer| send(Answer::LeftForPip(answer)));
            }
        }
        for key in back {
            self.leave_pip(key);
        }
    }

    pub fn left_for_pip(&mut self, key: TabKey, answer: &str) {
        let visible = self.on_screen().contains(&key);
        if self.tools.media.pip.answered(key, answer, visible) {
            self.leave_pip(key);
        }
    }

    fn leave_pip(&self, key: TabKey) {
        if let Some(page) = self.pages.get(&key) {
            on_view!(page, v => v.picture_in_picture(PipMode::Exit, |_| {}));
        }
    }

    /// A call in another tab, for the `--snap` scene.
    pub fn demo_media(&mut self) {
        self.demo_tabs();
        let Some(key) = self.model.ephemeral_keys().first().copied() else { return };
        self.tools.media.player.answer(
            key,
            Some(MediaState { playing: true, title: "Weekly call".into(), duration: None, position: None, audible: true, pip: false, back: true }),
        );
        self.heard_meet(key, r#"[["Ana","The build is green"],["Ben","Shipping it after lunch"]]"#);
    }
}

pub fn card(s: &State, p: &Palette, dark: bool) -> Option<El> {
    let (key, state) = s.playing_elsewhere()?;
    let title = browser_core::text::bounded_title(&state.title);
    let lead = s.tab(key).map_or_else(|| glyph("music", 14.0, p.ink_muted), |t| favicon(t, size::FAVICON, p, dark));
    let open = row()
        .key("media-open")
        .role("button")
        .label(format!("Show {title}"))
        .tip(&title, None)
        .description("")
        .focusable(true)
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h(size::BUTTON)
        .px(space::S3)
        .gap(space::S3)
        .radius(radius::CONTROL)
        .center_y()
        .hover_fill(p.hover)
        .on_press(move |s: &mut State, tx: &mut Tx| {
            s.show_media(key);
            tx.instant();
        })
        .child(lead)
        .child(text(title).font(type_::LABEL).color(p.ink).truncate().shrink().min_w(0.0));
    let controls = Control::ALL.map(|c| {
        button(format!("media-{c:?}"), c.glyph(state.playing), c.label(state.playing), p)
            .size(size::BUTTON - 4.0, size::BUTTON - 4.0)
            .on_press(move |s: &mut State| s.press_media(c))
    });
    let mut card = col()
        .key("media-card")
        .label("Playing in another tab")
        .mx(space::S4)
        .mb(space::S2)
        .padding(space::S2)
        .gap(space::S2)
        .radius(radius::row())
        .fill(p.tile)
        .transition(crate::menus::pop(Side::Top, Align::Center))
        .child(row().gap(space::S1).center_y().child(open).children(controls));
    if let Some((_, chat)) = s.tools.media.chat.as_ref().filter(|(k, _)| *k == key) {
        let lines = chat.lines.iter().skip(chat.lines.len().saturating_sub(CHAT_SHOWN)).map(|(who, said)| {
            let line = if who.is_empty() { said.clone() } else { format!("{who}: {said}") };
            text(line).font(type_::LABEL).color(p.ink_muted).truncate().px(space::S3)
        });
        let field = prose(s, text_input(&s.tools.media.line.1, type_::LABEL.lh(16.0)))
            .key("meet-field")
            .label("Message the call")
            .single_line()
            .grow(1.0)
            .min_w(0.0)
            .color(p.ink)
            .caret_color(p.accent)
            .placeholder("Message the call", p.ink_faint)
            .on_edit(|s: &mut State| &mut s.tools.media.line.1)
            .on_submit(|s: &mut State, _: &mut Tx| s.send_meet());
        card = card.children(lines).child(row().h(size::BUTTON).px(space::S3).radius(radius::CONTROL).fill(p.hover).center_y().child(field));
    }
    Some(card)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::tests::fresh;

    #[test]
    fn a_private_tabs_media_shows_only_in_its_own_space() {
        let mut s = fresh();
        s.private_space();
        s.new_tab("https://a.test/");
        let playing = s.model.active.unwrap();
        s.new_tab("https://b.test/");
        let state = MediaState { playing: true, title: "Song".into(), duration: None, position: None, audible: true, pip: false, back: true };
        s.tools.media.player.answer(playing, Some(state));
        assert_eq!(s.playing_elsewhere().map(|(k, _)| k), Some(playing));
        s.switch_space(0);
        assert!(!s.model.private() && s.playing_elsewhere().is_none());
    }

    #[test]
    fn a_video_back_from_picture_in_picture_brings_its_tab_and_window_forward() {
        let mut s = fresh();
        s.new_tab("https://a.test/");
        let key = s.model.active.unwrap();
        s.new_tab("https://b.test/");
        let state = |pip| Some(MediaState { playing: true, title: "Film".into(), duration: None, position: None, audible: true, pip, back: true });
        s.heard_media(key, state(true));
        assert!(s.model.active != Some(key) && s.asked.is_empty());
        s.heard_media(key, state(false));
        assert_eq!((s.model.active, s.asked.len()), (Some(key), 1));
    }

    #[test]
    fn a_webkit_page_brings_its_tab_forward_only_when_the_engine_says_so() {
        let mut s = fresh();
        s.new_tab("https://a.test/");
        let key = s.model.active.unwrap();
        s.pages.insert(key, crate::web::tests_page());
        s.new_tab("https://b.test/");
        let state = |pip| Some(MediaState { playing: true, title: "Film".into(), duration: None, position: None, audible: true, pip, back: true });
        s.heard_media(key, state(true));
        s.heard_media(key, state(false));
        assert!(s.model.active != Some(key) && s.asked.is_empty());
        crate::web::kit_event(&mut s, key, engine::Event::PictureInPictureReturn);
        assert_eq!((s.model.active, s.asked.len()), (Some(key), 1));
    }

    #[test]
    fn only_an_answer_that_changes_something_counts_as_news() {
        let mut s = fresh();
        s.new_tab("https://a.test/");
        let key = s.model.active.unwrap();
        s.pages.insert(key, crate::web::tests_page());
        let [silent, plays] = [false, true].map(|on| format!(r#"{{"playing":{on},"title":"Song","duration":null,"position":null,"pip":false}}"#));
        assert!(s.stays_silent(key, &silent) && s.stays_silent(key, "") && !s.stays_silent(key, &plays));
        s.heard_media(key, MediaState::parse(&plays));
        assert!(!s.stays_silent(key, &silent), "it stopped, which the tab shows");
        assert!(!s.stays_silent(key, &silent.replace(r#""pip":false"#, r#""pip":true"#)));
    }

    #[test]
    fn a_line_typed_for_one_call_never_goes_to_another() {
        let mut s = fresh();
        let (a, b) = (TabKey { private: false, id: 1 }, TabKey { private: false, id: 2 });
        s.heard_meet(a, "[]");
        s.tools.media.line.1 = TextEdit::new("only for a");
        s.heard_meet(a, r#"[["Ana","hi"]]"#);
        assert_eq!(&*s.tools.media.line.1.text, "only for a");
        s.send_meet();
        assert_eq!(&*s.tools.media.line.1.text, "only for a", "a page that cannot take it leaves it in the field");
        s.heard_meet(b, "[]");
        assert_eq!(&*s.tools.media.line.1.text, "");
    }
}
