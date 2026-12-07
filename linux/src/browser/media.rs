// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use browser_core::media::Control;
use browser_core::page_ops::{MediaState, MeetChat};
use browser_core::tabs::TabKey;
use serde_json::json;

use super::{Browser, Request};

impl Browser {
    pub(super) fn ask_media(&mut self, key: TabKey) {
        self.requests.retain(|_, r| *r != Request::Media(key));
        self.ask(key, Request::Media(key), "readMedia", json!({}));
        self.requests.retain(|_, r| *r != Request::Meet(key));
        if self.meet_allowed(key) {
            self.ask(key, Request::Meet(key), "readMeet", json!({}));
        } else if self.meet.as_ref().is_some_and(|(k, _)| *k == key) {
            self.meet = None;
        }
    }

    /// The tab shows a Meet call Tarn's Meet script may read (S37).
    fn meet_allowed(&self, key: TabKey) -> bool {
        let url = self.model.tab(key).map(|t| t.url.clone()).unwrap_or_default();
        browser_core::page_ops::meet_chat_allowed(&url, key.private, self.level_for(key, &url))
    }

    pub(super) fn meet_answered(&mut self, key: TabKey, text: &str) {
        self.meet = MeetChat::parse(text).map(|chat| (key, chat));
    }

    /// The Meet chat under the mini-player, with the tab it shows.
    pub fn meet_chat(&self) -> Option<(TabKey, Vec<(String, String)>)> {
        let shown = self.mini_player()?.0;
        self.meet.as_ref().filter(|(k, _)| *k == shown).map(|(key, chat)| (*key, chat.lines.clone()))
    }

    /// Sends a line the user typed under the mini-player to `key`'s Meet call, which answers its chat.
    pub fn send_meet(&mut self, key: TabKey, text: &str) {
        let Some(line) = browser_core::page_ops::meet_line(text).filter(|_| self.meet_allowed(key)) else { return };
        self.requests.retain(|_, r| *r != Request::Meet(key));
        self.ask(key, Request::Meet(key), "sendMeet", json!({ "text": line }));
    }

    pub(super) fn media_answered(&mut self, key: TabKey, text: &str) {
        self.player.answer(key, MediaState::parse(text));
    }

    /// The tabs on screen, whose pages show their own media controls.
    pub fn visible_tabs(&self) -> Vec<TabKey> {
        self.shown_split().map_or_else(|| self.model.active.into_iter().collect(), |s| s.panes().to_vec())
    }

    /// The mini-player's tab, its title and whether it plays.
    pub fn mini_player(&self) -> Option<(TabKey, String, bool)> {
        let (key, state) = self.player.shown(&self.visible_tabs())?;
        let title = if state.title.is_empty() { self.model.tab(key).map(|t| t.title.clone()).unwrap_or_default() } else { state.title.clone() };
        Some((key, title, state.playing))
    }

    /// After every action: asks the tab the user left, and lets go of a tab that closed or slept.
    pub fn settle_media(&mut self, before: Option<TabKey>) {
        if let Some(left) = before.filter(|k| self.model.active != Some(*k) && self.model.lifecycle.live().any(|l| l == *k)) {
            self.ask_media(left);
        }
        if let Some(key) = self.player.tab().filter(|k| !self.model.lifecycle.live().any(|l| l == *k)) {
            self.player.forget(key);
            self.meet.take_if(|(k, _)| *k == key);
        }
    }

    pub fn poll_media(&mut self) {
        if let Some(key) = self.player.tab().filter(|_| self.player.polls()) {
            self.ask_media(key);
        }
    }

    pub fn press_media(&mut self, control: Control) {
        let Some((key, playing)) = self.player.shown(&[]).map(|(k, s)| (k, s.playing)) else { return };
        self.outbox.push((key, "media", control.args(playing)));
        self.player.pressed(control);
        self.ask_media(key);
    }
}
