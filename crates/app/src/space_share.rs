// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::{Path, PathBuf};

use browser_core::space_share::{self, Shared};
use gpui::{Context, PathPromptOptions, PromptLevel, Window, actions};
use store::Id;

use crate::browser::Browser;

actions!(spaces, [ShareSpace, ImportSpace]);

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
        let dir = std::env::home_dir().map(|h| h.join("Downloads")).unwrap_or_default();
        let path = cx.prompt_for_new_path(&dir, Some(&space_share::file_name(&space.space.name)));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = path.await else { return };
            let said = match std::fs::write(&path, json) {
                Ok(()) => "Space saved. Whoever opens the file in Tarn can add it, and a newer file updates it.",
                Err(_) => "The space could not be saved.",
            };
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
        let existing = space_share::existing(&self.core.disk, profile, &shared);
        let (message, detail) = shared.question(&name, existing.as_ref().map(|e| e.1.as_str()));
        let existing = existing.map(|e| e.0);
        let answers: &[&str] = if existing.is_some() { &[space_share::UPDATE, space_share::ADD, "Cancel"] } else { &[space_share::ADD, "Cancel"] };
        let answer = window.prompt(PromptLevel::Info, &message, Some(&detail), answers, cx);
        cx.spawn_in(window, async move |this, cx| {
            let update = match (answer.await, existing) {
                (Ok(0), Some(id)) => Some(id),
                (Ok(0), None) | (Ok(1), Some(_)) => None,
                _ => return,
            };
            this.update_in(cx, |b, window, cx| b.add_shared_space(profile, &shared, update, window, cx)).ok();
        })
        .detach();
    }

    fn add_shared_space(&mut self, profile: Id, shared: &Shared, update: Option<Id>, window: &mut Window, cx: &mut Context<Self>) {
        let id = match self.core.import_space(profile, shared, update) {
            Ok(id) => id,
            Err(e) => return self.show_toast(e, None, cx),
        };
        self.reload_spaces();
        if let Some(ix) = self.model.spaces.iter().position(|s| !s.private && s.space.id == id).filter(|ix| *ix != self.model.space_ix) {
            self.switch_space(ix, window, cx);
        }
        Self::sync_other_windows(cx);
        cx.notify();
    }
}
