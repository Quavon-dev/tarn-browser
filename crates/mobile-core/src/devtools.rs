// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::rc::Rc;

use browser_core::tabs::TabKey;
use devkit::json_view::{MAX_BYTES, Tree};
use devkit::responsive::{PRESETS, Preset};
use serde_json::{Value, json};
use shield::ShieldLevel;

use crate::data::Platform;
use crate::scripts::Script;
use crate::shell::{Effect, Shell};

impl<D: Platform> Shell<D> {
    fn dev_tab(&self, key: TabKey) -> bool {
        self.developer()
            || self.model.profile_of(&self.core, key).is_some_and(|id| self.core.profiles.borrow().get(&(key.private, id)).is_some_and(|rt| rt.profile.is_dev))
    }

    /// A finished load with the developer tools on asks the page whether it is a JSON document; never at Lockdown.
    pub(crate) fn read_json(&mut self, key: TabKey) -> Vec<Effect> {
        let url = self.tab_url(key);
        if !self.dev_tab(key) || self.model.level_for(&self.core, key, &url) == ShieldLevel::Lockdown {
            return Vec::new();
        }
        self.ask(key, Script::Json, "readJson", json!({ "maxBytes": MAX_BYTES }))
    }

    /// Whether `data` answers this tab's JSON read for the page it still shows.
    pub fn json_answer(&mut self, key: TabKey, data: &Value) -> bool {
        self.answer_for(key, data, Script::Json).is_some()
    }

    pub fn show_json(&mut self, key: TabKey, data: &Value, tree: Tree) {
        let url = data.get("url").and_then(Value::as_str).unwrap_or_default();
        if self.tab_url(key) == url {
            self.json_changes += 1;
            self.json_pages.insert(key, (url.to_owned(), Rc::new(tree)));
        }
    }

    /// The active tab's JSON tree while it shows the document it was read from.
    pub fn active_json(&self) -> Option<Rc<Tree>> {
        let key = self.model.active?;
        let (url, tree) = self.json_pages.get(&key)?;
        (self.tab_url(key) == *url && self.source.as_ref().is_none_or(|(k, _)| *k != key)).then(|| tree.clone())
    }

    pub fn set_json_raw(&mut self, raw: bool) {
        self.change_json(|tree| tree.raw = raw);
    }

    pub fn toggle_json_node(&mut self, path: &[usize]) {
        self.change_json(|tree| tree.toggle(path));
    }

    fn change_json(&mut self, change: impl FnOnce(&mut Tree)) {
        if let Some((_, tree)) = self.model.active.and_then(|k| self.json_pages.get_mut(&k)) {
            self.json_changes += 1;
            change(Rc::make_mut(tree));
        }
    }

    pub(crate) fn forget_devtools(&mut self, key: TabKey) {
        self.json_pages.remove(&key);
    }

    pub fn cycle_responsive(&mut self) {
        self.responsive = devkit::responsive::next(self.responsive);
    }

    /// The size the active tab is drawn at, while the developer tools are on for it and it is not in a split.
    pub fn responsive_preset(&self) -> Option<Preset> {
        self.responsive.filter(|_| self.offers_responsive()).and_then(|i| PRESETS.get(i)).copied()
    }

    pub fn offers_responsive(&self) -> bool {
        self.model.active.is_some_and(|key| self.dev_tab(key) && !self.splits.contains(key))
    }

    pub fn open_local_server(&mut self, port: u16) {
        self.new_tab(Some(&format!("http://localhost:{port}/")));
    }
}
