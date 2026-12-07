// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use browser_core::capture::{NO_PICKER, area_args, element_area};
use browser_core::easel::PendingClip;
use browser_core::tabs::TabKey;
use browser_core::toast::Tone;
use engine::view_policy::SnapshotArea;
use serde_json::{Value, json};
use shield::ShieldLevel;
use store::Id;
use url::Url;

use crate::data::Platform;
use crate::shell::{Effect, Shell};

/// A `screenshot` asked of a tab, recorded in `profile` once saved.
#[derive(Clone, Debug, PartialEq)]
pub struct Shot {
    pub key: TabKey,
    pub profile: (bool, Id),
    pub url: String,
    pub started: i64,
}

fn text(data: &Value, field: &str) -> String {
    data.get(field).and_then(Value::as_str).unwrap_or_default().to_owned()
}

impl<D: Platform> Shell<D> {
    pub fn take_screenshot(&mut self) -> Vec<Effect> {
        self.model.active.map(|key| self.screenshot(key, json!({}))).unwrap_or_default()
    }

    pub fn capture_full_page(&mut self) -> Vec<Effect> {
        self.model.active.map(|key| self.screenshot(key, area_args(SnapshotArea::FullPage))).unwrap_or_default()
    }

    /// Saves, and outside a private space copies, `area` of `key`'s page (`page_ops::snapshot_area`'s shape; empty for the visible page).
    pub fn screenshot(&mut self, key: TabKey, mut area: Value) -> Vec<Effect> {
        area["copy"] = json!(browser_core::capture::copies(key.private));
        self.save_page(key, "screenshot", "png", area)
    }

    /// Saves the active page as a PDF in Downloads.
    pub fn save_pdf(&mut self) -> Vec<Effect> {
        match self.model.active.filter(|_| self.offers_capture()) {
            Some(key) => self.save_page(key, "pdf", "pdf", json!({})),
            None => Vec::new(),
        }
    }

    pub fn print(&self) -> Vec<Effect> {
        match self.model.active.filter(|_| self.offers_capture()) {
            Some(key) => vec![Effect::Command(key, "print", json!({ "title": self.page_title(key) }))],
            None => Vec::new(),
        }
    }

    fn save_page(&mut self, key: TabKey, command: &'static str, extension: &str, mut args: Value) -> Vec<Effect> {
        let Some(profile) = self.model.profile() else { return Vec::new() };
        let url = self.tab_url(key);
        args["name"] = json!(browser_core::text::capture_name(&self.page_title(key), Url::parse(&url).ok().as_ref(), extension));
        let seq = self.next_seq();
        args["seq"] = json!(seq);
        self.shots.insert(seq, Shot { key, profile, url, started: browser_core::now() });
        vec![Effect::Command(key, command, args)]
    }

    /// Asks the active tab for a still of its visible page, `page` CSS pixels, to clip to the
    /// latest easel of the tab's profile; never in a private space, a burner tab or at Lockdown.
    pub fn clip_to_easel(&mut self, page: (f64, f64)) -> Vec<Effect> {
        let Some(key) = self.model.active else { return Vec::new() };
        let seq = self.next_seq();
        let (profile, url, level) = self.clip_page(key);
        match PendingClip::ask(key, seq, profile, url.as_deref(), level) {
            Ok(clip) => {
                self.clip = Some(clip);
                vec![Effect::Command(key, "snapshotRect", json!({ "seq": seq, "x": 0, "y": 0, "width": page.0, "height": page.1 }))]
            }
            Err(message) => {
                self.toast_as(Tone::Info, message.to_owned());
                Vec::new()
            }
        }
    }

    /// Takes `key`'s `snapshotRect` answer when it is the clip's; false when it answers something else.
    pub fn clip_shown(&mut self, key: TabKey, data: &Value) -> bool {
        let Some(clip) = self.clip.take_if(|c| c.answers(key, data["seq"].as_u64())) else { return false };
        let (profile, url, level) = self.clip_page(key);
        match clip.finish(&self.core.disk, profile, url.as_deref(), level, data["png"].as_str()) {
            Ok(title) => self.toast_as(Tone::Success, format!("Clipped to {title}")),
            Err(message) => self.toast_as(Tone::Info, message),
        }
        true
    }

    fn clip_page(&self, key: TabKey) -> (Option<Id>, Option<String>, ShieldLevel) {
        let url = Some(self.tab_url(key)).filter(|u| !u.is_empty());
        let level = url.as_deref().map_or(ShieldLevel::Lockdown, |u| self.model.level_for(&self.core, key, u));
        (self.model.profile_of(&self.core, key), url, level)
    }

    pub fn offers_capture(&self) -> bool {
        self.model.active.is_some() && !self.active_url().is_empty()
    }

    /// Capture Element on the active tab, whose visible page is `page` CSS pixels.
    pub fn capture_element(&mut self, page: (f64, f64)) -> Vec<Effect> {
        let Some(key) = self.model.active else { return Vec::new() };
        let url = Url::parse(&self.tab_url(key)).ok();
        if self.model.profile().is_some_and(|(private, id)| self.core.level(private, id, url.as_ref()) == Some(ShieldLevel::Lockdown)) {
            self.notice = Some(NO_PICKER.into());
            return Vec::new();
        }
        let mut effects = self.cancel_pick();
        let seq = self.next_seq();
        self.capturing = Some((key, seq, page));
        effects.push(Effect::Command(key, "pick", json!({ "seq": seq, "rect": true })));
        effects
    }

    pub(crate) fn capture_picked(&mut self, key: TabKey, data: &Value) -> Vec<Effect> {
        let Some((_, _, page)) = self.capturing.filter(|(k, seq, _)| *k == key && data.get("seq").and_then(Value::as_u64) == Some(*seq)) else {
            return Vec::new();
        };
        self.capturing = None;
        let rect = text(data, "rect");
        let shown = self.pages.get(&key).and_then(|p| p.committed.clone());
        if rect.is_empty() || shown.as_deref() != Some(text(data, "url").as_str()) {
            return Vec::new();
        }
        match element_area(&rect, page) {
            Some(area) => self.screenshot(key, area_args(area)),
            None => {
                self.notice = Some(browser_core::capture::OFF_SCREEN.into());
                Vec::new()
            }
        }
    }

    pub(crate) fn saved_event(&mut self, key: TabKey, data: &Value, done: &str) {
        let Some(seq) = data.get("seq").and_then(Value::as_u64).filter(|s| self.shots.get(s).is_some_and(|shot| shot.key == key)) else { return };
        let Some(shot) = self.shots.remove(&seq) else { return };
        let path = text(data, "path");
        if path.is_empty() {
            self.notice = Some(format!("Download failed: {}", browser_core::text::bounded_title(&text(data, "message"))));
            return;
        }
        let (private, profile) = shot.profile;
        if self.core.keeps_record_since(private, profile, shot.started) {
            self.core.store(private).add_download(profile, &shot.url, &path, "finished", browser_core::now()).ok();
        }
        self.toast_as(Tone::Success, done.into());
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::data::Memory;
    use crate::shell::{Effect, Shell};

    fn asked(effects: &[Effect]) -> Option<u64> {
        effects.iter().find_map(|e| match e {
            Effect::Command(_, "snapshotRect", args) => args["seq"].as_u64(),
            _ => None,
        })
    }

    #[test]
    fn clip_to_easel_keeps_the_visible_page_in_the_profiles_latest_easel_but_never_a_burner_tab() {
        let dir = tempfile::tempdir().unwrap();
        let mut shell = Shell::<Memory>::open(dir.path());
        let key = shell.new_tab(Some("https://site.test/")).unwrap();
        let profile = shell.profile_id().unwrap();
        let seq = asked(&shell.clip_to_easel((390., 700.))).unwrap();
        let png = format!(
            "data:image/png;base64,{}",
            engine::agent_scripts::base64(&engine::favicon::png_from_premultiplied(800, 600, vec![255; 800 * 600 * 4]).unwrap())
        );
        assert!(!shell.clip_shown(key, &json!({ "seq": seq + 1, "png": png })), "another still is not the clip");
        assert!(shell.clip_shown(key, &json!({ "seq": seq, "png": png })));
        let easel = shell.core.disk.easels(profile).unwrap()[0].id;
        assert_eq!(shell.core.disk.easel_items(profile, easel).unwrap().len(), 1);
        assert!(!shell.clip_shown(key, &json!({ "seq": seq, "png": png })), "a clip is kept once");

        shell.open_burner();
        shell.new_tab(Some("https://site.test/"));
        assert_eq!(asked(&shell.clip_to_easel((390., 700.))), None, "a burner tab is never clipped");
    }
}
