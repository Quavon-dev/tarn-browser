// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use browser_core::media::Control;
use browser_core::page_ops::MediaState;
use browser_core::tabs::TabKey;
use serde_json::{Value, json};

use crate::data::Platform;
use crate::scripts::Script;
use crate::shell::{Effect, Shell};

impl<D: Platform> Shell<D> {
    fn ask_media(&mut self, key: TabKey) -> Vec<Effect> {
        self.ask(key, Script::Media, "readMedia", json!({}))
    }

    pub(crate) fn media_answered(&mut self, key: TabKey, data: &Value) {
        if self.answer_for(key, data, Script::Media).is_some() {
            let state = MediaState::parse(data.get("text").and_then(Value::as_str).unwrap_or_default());
            if self.auto_pip.returned(key, state.as_ref()) {
                self.activate(key);
            }
            self.player.answer(key, state);
        }
    }

    /// After every action: a playing video of a tab that left the screen floats in Picture in
    /// Picture, and one Tarn floated comes back into its page with its tab.
    pub fn settle_pip(&mut self) -> Vec<Effect> {
        if !crate::platform::PICTURE_IN_PICTURE {
            return Vec::new();
        }
        let (left, back) = self.auto_pip.screen(self.visible_tabs());
        let on = self.switch_on(browser_core::prefs::AUTO_PICTURE_IN_PICTURE);
        let live: Vec<TabKey> = self.model.lifecycle.live().collect();
        let mut effects: Vec<Effect> = back.into_iter().map(|k| Effect::Command(k, "pictureInPicture", json!({ "mode": "exit" }))).collect();
        for key in left.into_iter().filter(|k| on && live.contains(k)) {
            effects.extend(self.ask(key, Script::Pip, "pictureInPicture", json!({ "mode": "enter" })));
        }
        effects
    }

    pub(crate) fn pip_answered(&mut self, key: TabKey, data: &Value) -> Vec<Effect> {
        if self.answer_for(key, data, Script::Pip).is_none() {
            return Vec::new();
        }
        let result = data.get("text").and_then(Value::as_str).unwrap_or_default();
        match self.auto_pip.answered(key, result, self.visible_tabs().contains(&key)) {
            true => vec![Effect::Command(key, "pictureInPicture", json!({ "mode": "exit" }))],
            false => Vec::new(),
        }
    }

    /// The tabs on screen, whose pages show their own media controls.
    pub fn visible_tabs(&self) -> Vec<TabKey> {
        match self.shown_split().filter(|_| self.wide) {
            Some(split) => split.panes().to_vec(),
            None => self.model.active.into_iter().collect(),
        }
    }

    /// The mini-player's tab, its title and whether it plays.
    pub fn mini_player(&self) -> Option<(TabKey, String, bool)> {
        let (key, state) = self.player.shown(&self.visible_tabs())?;
        let title = if state.title.is_empty() { self.tab_title(key) } else { state.title.clone() };
        Some((key, title, state.playing))
    }

    /// After every action: asks the tab the user left, and lets go of a tab that closed or slept.
    pub fn settle_media(&mut self, before: Option<TabKey>) -> Vec<Effect> {
        if let Some(key) = self.player.tab().filter(|k| !self.model.lifecycle.live().any(|l| l == *k)) {
            self.player.forget(key);
        }
        match before.filter(|k| self.model.active != Some(*k) && self.model.lifecycle.live().any(|l| l == *k)) {
            Some(left) => self.ask_media(left),
            None => Vec::new(),
        }
    }

    pub fn poll_media(&mut self) -> Vec<Effect> {
        match self.player.tab().filter(|_| self.player.polls()) {
            Some(key) => self.ask_media(key),
            None => Vec::new(),
        }
    }

    pub fn press_media(&mut self, control: Control) -> Vec<Effect> {
        let Some((key, playing)) = self.player.shown(&[]).map(|(k, s)| (k, s.playing)) else { return Vec::new() };
        self.player.pressed(control);
        let mut effects = vec![Effect::Command(key, "media", control.args(playing))];
        effects.extend(self.ask_media(key));
        effects
    }
}
