// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Import Space… on Linux and mobile: pick or open a `.tarnspace` file, ask, then let the shell import it.

use browser_core::space_share::{self, Shared};
use nsh_core::picker::FilePickRequest;
use nsh_core::prelude::*;
use store::{Id, Store};

pub trait Host: Copy + 'static {
    /// `browser_core::space_share::target` for the window that asks.
    fn target(self) -> Option<(Id, String)>;
    fn with_store<R>(self, f: impl FnOnce(&Store) -> R) -> R;
    /// Runs `Core::import_space` and shows the space it returns, or says why it failed.
    fn import(self, profile: Id, shared: Shared, update: Option<Id>);
    fn say(self, text: &str);
    /// Where the window shows its confirmations; the import asks there even from a detached task.
    fn confirmations(self) -> crate::confirm::Confirmations;
}

/// Lets the person pick a space file, then asks as `ask` does.
pub fn pick<H: Host>(host: H) {
    Owner::detached().run(|| {
        drop(spawn(async move {
            let request = FilePickRequest::new(false, 1);
            // Android has no type for `.tarnspace` files, so its picker would grey them out; iOS picks any file alike.
            #[cfg(target_os = "linux")]
            let request = request.filter(nsh_core::file_dialog::FileFilter::new("Tarn Space", [space_share::EXTENSION]));
            let Some(file) = pick_files(request).await.into_iter().next() else { return };
            ask(host, space_share::read(file.data.bytes())).await;
        }))
    });
}

/// Asks as `ask` does about the space file at `path`, which another app handed Tarn.
pub fn open<H: Host>(host: H, path: &std::path::Path) {
    let read = space_share::read_file(path);
    Owner::detached().run(|| drop(spawn(ask(host, read))));
}

/// Shows what `read` holds and asks before adding it as a new space, or before updating the
/// space an earlier import of the same file made.
pub async fn ask<H: Host>(host: H, read: Result<Shared, &'static str>) {
    let shared = match read {
        Ok(shared) => shared,
        Err(e) => return host.say(e),
    };
    let Some((profile, name)) = host.target() else { return host.say("Switch to a space of the profile to add it to.") };
    let existing = host.with_store(|s| space_share::existing(s, profile, &shared));
    let (title, detail) = shared.question(&name, existing.as_ref().map(|e| e.1.as_str()));
    let existing = existing.map(|e| e.0);
    let mut dialog = nsh_base::alert_dialog().title(title).description(detail).cancel("cancel", "Cancel").close_on_escape(true);
    if existing.is_some() {
        dialog = dialog.action("update", space_share::UPDATE);
    }
    crate::confirm::ask_in(Some(host.confirmations()), dialog.action("add", space_share::ADD), true, move |answer| match answer.as_deref() {
        Some("update") => host.import(profile, shared, existing),
        Some("add") => host.import(profile, shared, None),
        _ => {}
    });
}
