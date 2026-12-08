// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use browser_core::space_share::{self, Shared};
use store::{Id, Store};

use super::{Screen, Ui};

#[derive(Clone, Copy)]
struct Spaces(Ui);

impl tarn_nsh_shared::space_share::Host for Spaces {
    fn target(self) -> Option<(Id, String)> {
        self.0.read(|s| space_share::target(&s.model, &s.core.disk))
    }
    fn with_store<R>(self, f: impl FnOnce(&Store) -> R) -> R {
        self.0.read(|s| f(&s.core.disk))
    }
    fn import(self, profile: Id, shared: Vec<Shared>, update: bool) {
        self.0.act(|s| {
            s.import_spaces(profile, &shared, update);
            Vec::new()
        });
        self.0.show(Screen::Browse);
    }
    fn say(self, text: &str) {
        self.0.act(|s| {
            s.notice = Some(text.to_owned());
            Vec::new()
        });
    }
    fn confirmations(self) -> tarn_nsh_shared::confirm::Confirmations {
        self.0.confirmations
    }
}

pub(in crate::ui) fn import(ui: Ui) {
    tarn_nsh_shared::space_share::pick(Spaces(ui));
}

/// Asks about each `.tarnspace` file Files or another app opens Tarn with, as Import Space… does.
pub(in crate::ui) fn opened(ui: Ui) {
    nsh_core::prelude::spawn(async move {
        loop {
            for path in nsh_core::prelude::next_open_files().await {
                tarn_nsh_shared::space_share::ask(Spaces(ui), crate::platform::read_space_file(&path)).await;
            }
        }
    });
}

/// Hands the space at `ix` to the share sheet as a `.tarnspace` file; private spaces are refused.
pub(in crate::ui) fn share(ui: Ui, ix: usize) {
    let file = ui.read(|s| {
        let space = s.model.spaces.get(ix)?;
        Some((space_share::export(s.core.store(space.private), space), space_share::file_name(&space.space.name)))
    });
    let Some((json, name)) = file else { return };
    share_file(ui, json, name);
}

/// Hands every space of the current profile that can be shared to the share sheet as one `.tarnspace` file.
pub(in crate::ui) fn share_all(ui: Ui) {
    let file = ui.read(|s| {
        let (profile, name) = space_share::target(&s.model, &s.core.disk)?;
        Some((space_share::export_all(&s.core.disk, &s.model.spaces, profile), space_share::file_name_all(&name)))
    });
    match file {
        Some((json, name)) => share_file(ui, json, name),
        None => tarn_nsh_shared::space_share::Host::say(Spaces(ui), "Switch to a space of the profile to share its spaces."),
    }
}

fn share_file(ui: Ui, json: Result<String, &'static str>, name: String) {
    let json = match json {
        Ok(json) => json,
        Err(e) => return tarn_nsh_shared::space_share::Host::say(Spaces(ui), e),
    };
    nsh_core::prelude::spawn(async move {
        let path = browser_core::shield_card::export_path(&name);
        if let Some(path) = path.ok().filter(|path| std::fs::write(path, &json).is_ok())
            && crate::platform::share_file(path).await
        {
            return;
        }
        tarn_nsh_shared::space_share::Host::say(Spaces(ui), "Tarn could not share the file.");
    });
}
