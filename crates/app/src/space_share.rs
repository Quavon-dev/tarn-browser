// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::{Path, PathBuf};

use browser_core::space_share::{self, Shared};
use gpui::{Context, PathPromptOptions, PromptLevel, Window, actions};
use store::Id;

use crate::browser::Browser;

actions!(spaces, [ShareSpace, ShareAllSpaces, ImportSpace]);

impl Browser {
    /// Saves the space at `ix` as a `.tarnspace` file where the person picks; nothing leaves this
    /// computer unless they pass the file on.
    pub fn share_space(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.in_main(window, cx, move |b, window, cx| b.share_space(ix, window, cx)) {
            return;
        }
        let Some(space) = self.model.spaces.get(ix) else { return };
        let json = match space_share::export(self.store(space.private), space) {
            Ok(json) => json,
            Err(e) => return self.show_toast(e, None, cx),
        };
        let name = space_share::file_name(&space.space.name);
        self.save_space_file(json, &name, "Space saved. Whoever opens the file in Tarn can add it, and a newer file updates it.", cx);
    }

    /// Saves every space of the current profile that can be shared as one `.tarnspace` file.
    pub fn share_all_spaces(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.in_main(window, cx, |b, window, cx| b.share_all_spaces(window, cx)) {
            return;
        }
        let Some((profile, name)) = space_share::target(&self.model, &self.core.disk) else {
            return self.show_toast("Switch to a space of the profile to share its spaces.", None, cx);
        };
        let json = match space_share::export_all(&self.core.disk, &self.model.spaces, profile) {
            Ok(json) => json,
            Err(e) => return self.show_toast(e, None, cx),
        };
        self.save_space_file(
            json,
            &space_share::file_name_all(&name),
            "Spaces saved. Whoever opens the file in Tarn can add them, and a newer file updates them.",
            cx,
        );
    }

    fn save_space_file(&mut self, json: String, name: &str, saved: &'static str, cx: &mut Context<Self>) {
        let dir = engine::downloads::default_folder().unwrap_or_default();
        let path = cx.prompt_for_new_path(&dir, Some(name));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = path.await else { return };
            let said = if std::fs::write(&path, json).is_ok() { saved } else { "The file could not be saved." };
            this.update(cx, |b, cx| b.show_toast(said, None, cx)).ok();
        })
        .detach();
    }

    pub fn import_space(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.in_main(window, cx, |b, window, cx| b.import_space(window, cx)) {
            return;
        }
        let paths = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some("Import".into()) });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            this.update_in(cx, |b, window, cx| b.open_space_file(&path, window, cx)).ok();
        })
        .detach();
    }

    pub(crate) fn open_space_files(&mut self, paths: &[PathBuf], window: &mut Window, cx: &mut Context<Self>) {
        match space_share::single(paths) {
            Ok(Some(path)) => self.open_space_file(path, window, cx),
            Ok(None) => {}
            Err(notice) => self.show_toast(notice, None, cx),
        }
    }

    /// Asks before adding the space file at `path` to the current space's profile, or before
    /// updating the space an earlier import of it made.
    pub(crate) fn open_space_file(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let shared = match space_share::read_file(path) {
            Ok(shared) => shared,
            Err(e) => return self.show_toast(e, None, cx),
        };
        let Some((profile, name)) = space_share::target(&self.model, &self.core.disk) else {
            return self.show_toast("Switch to a space of the profile to add it to.", None, cx);
        };
        let plan = space_share::plan(&self.core.disk, profile, &name, &shared);
        let answers: &[&str] = if plan.updates { &[plan.update, plan.add, "Cancel"] } else { &[plan.add, "Cancel"] };
        let answer = window.prompt(PromptLevel::Info, &plan.title, Some(&plan.detail), answers, cx);
        let updates = plan.updates;
        cx.spawn_in(window, async move |this, cx| {
            let update = match (answer.await, updates) {
                (Ok(0), true) => true,
                (Ok(0), false) | (Ok(1), true) => false,
                _ => return,
            };
            this.update_in(cx, |b, window, cx| b.add_shared_spaces(profile, &shared, update, window, cx)).ok();
        })
        .detach();
    }

    fn add_shared_spaces(&mut self, profile: Id, shared: &[Shared], update: bool, window: &mut Window, cx: &mut Context<Self>) {
        let result = self.core.import_spaces(profile, shared, update);
        self.reload_spaces();
        let ids = match result {
            Ok(ids) => ids,
            Err((_, notice)) => {
                Self::sync_other_windows(cx);
                return self.show_toast(notice, None, cx);
            }
        };
        let Some(&id) = ids.first() else { return };
        if let Some(ix) = self.model.spaces.iter().position(|s| !s.private && s.space.id == id).filter(|ix| *ix != self.model.space_ix) {
            self.switch_space(ix, window, cx);
        }
        Self::sync_other_windows(cx);
        cx.notify();
    }
}
