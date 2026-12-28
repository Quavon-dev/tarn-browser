// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use browser_core::media::Control;
use browser_core::page_ops::{MediaState, MeetChat};
use browser_core::tabs::TabKey;
use browser_core::text::bounded_title;
use serde_json::{Value, json};

use crate::data::Platform;
use crate::scripts::Script;
use crate::session::tab_name;
use crate::shell::{Effect, Shell};

const CONTROLS: [(&str, Control); 3] = [("back", Control::Back), ("playPause", Control::PlayPause), ("forward", Control::Forward)];

/// How many of a call's last lines show.
const CHAT_SHOWN: usize = 3;

pub(crate) fn control(name: &str) -> Option<Control> {
    CONTROLS.into_iter().find(|(known, _)| *known == name).map(|(_, control)| control)
}

/// What plays in a tab off screen, the way back to it and its controls.
pub(crate) fn part<D: Platform>(s: &Shell<D>) -> Value {
    let Some((key, title, playing)) = s.mini_player() else { return json!({ "shown": false }) };
    let acts =
        CONTROLS.map(|(name, control)| json!({ "label": control.label(playing), "glyph": control.glyph(playing), "call": { "do": "media", "act": name } }));
    json!({
        "shown": true, "title": bounded_title(&title), "label": format!("Show {}", bounded_title(&title)), "icon": crate::state::icon(s, &s.tab_url(key)), "private": key.private,
        "call": { "do": "activate", "tab": tab_name(key) }, "acts": acts,
        "chat": s.meet_chat().map(|(key, lines)| {
            let line = |(who, said): &(String, String)| if who.is_empty() { said.clone() } else { format!("{who}: {said}") };
            json!({
                "lines": lines.iter().skip(lines.len().saturating_sub(CHAT_SHOWN)).map(line).collect::<Vec<_>>(),
                "hint": "Message the call", "call": { "do": "media", "act": "say", "tab": tab_name(key) },
            })
        }),
    })
}

impl<D: Platform> Shell<D> {
    fn ask_media(&mut self, key: TabKey) -> Vec<Effect> {
        let mut effects = self.ask(key, Script::Media, "readMedia", json!({}));
        if self.meet_allowed(key) {
            effects.extend(self.ask(key, Script::Meet, "readMeet", json!({})));
        } else {
            self.meet.take_if(|(k, _)| *k == key);
        }
        effects
    }

    /// The tab shows a Meet call Tarn's Meet script may read (S37).
    fn meet_allowed(&self, key: TabKey) -> bool {
        let url = self.tab_url(key);
        crate::device::MEET_CHAT && browser_core::page_ops::meet_chat_allowed(&url, key.private, self.model.level_for(&self.core, key, &url))
    }

    pub(crate) fn meet_answered(&mut self, key: TabKey, data: &Value) {
        if self.answer_for(key, data, Script::Meet).is_some() {
            self.meet = MeetChat::parse(data.get("text").and_then(Value::as_str).unwrap_or_default()).map(|chat| (key, chat));
        }
    }

    /// The Meet chat under the mini-player, with the tab it shows.
    pub fn meet_chat(&self) -> Option<(TabKey, Vec<(String, String)>)> {
        let shown = self.mini_player()?.0;
        self.meet.as_ref().filter(|(k, _)| *k == shown).map(|(key, chat)| (*key, chat.lines.clone()))
    }

    /// Sends a line the user typed under the mini-player to `key`'s Meet call, which answers its chat.
    pub fn send_meet(&mut self, key: TabKey, text: &str) -> Vec<Effect> {
        match browser_core::page_ops::meet_line(text).filter(|_| self.meet_allowed(key)) {
            Some(line) => self.ask(key, Script::Meet, "sendMeet", json!({ "text": line })),
            None => Vec::new(),
        }
    }

    pub(crate) fn media_answered(&mut self, key: TabKey, data: &Value) -> Vec<Effect> {
        if self.answer_for(key, data, Script::Media).is_none() {
            return Vec::new();
        }
        let state = MediaState::parse(data.get("text").and_then(Value::as_str).unwrap_or_default());
        let playing = state.as_ref().is_some_and(|s| s.playing);
        match playing {
            true => self.audible.insert(key),
            false => self.audible.remove(&key),
        };
        if crate::device::PICTURE_IN_PICTURE && self.auto_pip.returned(key, state.as_ref()) && self.auto_pip.may_show(std::time::Instant::now()) {
            self.activate(key);
        }
        self.player.answer(key, state);
        match self.pip_paused.remove(&key) && playing && !self.visible_tabs().contains(&key) {
            true => self.float_beside_paused(key),
            false => Vec::new(),
        }
    }

    fn float_beside_paused(&mut self, key: TabKey) -> Vec<Effect> {
        match self.switch_on(browser_core::prefs::AUTO_PICTURE_IN_PICTURE) {
            true => self.ask(key, Script::Pip, "pictureInPicture", json!({ "mode": "enter", "playing": true })),
            false => Vec::new(),
        }
    }

    /// A new document committed in `key`: what the last one said of its media says nothing of it.
    pub(crate) fn forget_page_media(&mut self, key: TabKey) {
        self.audible.remove(&key);
        self.pip_paused.remove(&key);
        self.scripts.retain(|_, (k, script)| *k != key || !matches!(script, Script::Media | Script::Meet | Script::Pip));
    }

    /// After every action: a playing video of a tab that left the screen floats in Picture in
    /// Picture, and one Tarn floated comes back into its page with its tab.
    pub fn settle_pip(&mut self) -> Vec<Effect> {
        if !crate::device::PICTURE_IN_PICTURE {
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
        let visible = self.visible_tabs().contains(&key);
        // WebKit calls the whole page paused once one of its elements is, even while another plays.
        if result == "paused" && !visible {
            if self.audible.contains(&key) {
                return self.float_beside_paused(key);
            }
            if self.scripts.values().any(|asked| *asked == (key, Script::Media)) {
                self.pip_paused.insert(key);
            }
        }
        match self.auto_pip.answered(key, result, visible) {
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
            self.meet.take_if(|(k, _)| *k == key);
        }
        let live: Vec<TabKey> = self.model.lifecycle.live().collect();
        self.audible.retain(|k| live.contains(k));
        self.pip_paused.retain(|k| live.contains(k));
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
