// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use browser_core::sync;
use nsh_core::prelude::*;
use tarn_nsh_shared::controls::{empty, group, list_row, row_text, signal_field};
use tarn_nsh_shared::icons as glyphs;

use super::{Ui, accent_pill, caption, framed, pill};
use crate::theme::Theme;

fn act<T>(ui: Ui, f: impl FnOnce(&mut super::AppShell) -> T) -> T {
    let mut result = None;
    ui.act(|s| {
        result = Some(f(s));
        Vec::new()
    });
    result.expect("the shell runs what it is given")
}

pub fn run(ui: Ui) {
    act(ui, |s| s.sync_now());
}

pub fn pane(ui: Ui) -> View {
    let passphrase = signal(String::new());
    let confirmation = signal(String::new());
    let message: Signal<Option<String>> = signal(None);
    let choose = move || {
        if let Err(why) = ui.read(|s| s.may_pick_sync_folder()) {
            return message.set(Some(why));
        }
        Owner::detached().run(|| {
            drop(spawn(async move {
                let Some(grant) = crate::platform::pick_folder().await else { return };
                message.set(act(ui, |s| s.pick_sync_folder(grant)).err());
            }))
        });
    };
    act(ui, |s| s.show_sync(true));
    cleanup(move || act(ui, |s| s.show_sync(false)));
    let body = dynamic(move || {
        let (config, status, profile) = ui.read(|s| {
            let profile = s.sync_profile().and_then(|id| s.core.disk.profile(id).ok());
            (s.syncing(), sync::status_line(&s.core.disk, browser_core::now()), profile)
        });
        let (busy, error, name, picked) = ui.read(|s| (s.sync.running, s.sync.error.clone(), s.sync.name.clone(), s.sync.picked().map(str::to_owned)));
        let problem = message.get().or(error);
        if let Some(config) = config {
            let profile_name = ui.read(|s| s.core.disk.profile(config.profile).map(|p| p.name).unwrap_or_default());
            return view()
                .gap_2()
                .child(framed(group().child(list_row(0, format!("Syncing {profile_name}"), name.unwrap_or_default())).child(list_row(
                    1,
                    if busy { "Syncing…".to_owned() } else { status },
                    "",
                ))))
                .child(view().flex_row().justify_end().gap_2().child(pill("Turn Off", move || message.set(act(ui, |s| s.turn_sync_off()).err()))).child(
                    tarn_nsh_shared::progress::progress_pill(
                        "sync-now",
                        ["Sync Now", "Syncing", "Synced"],
                        true,
                        move || ui.read(|s| s.sync.running),
                        move || ui.read(|s| s.sync.error.is_none()),
                        move || run(ui),
                    ),
                ))
                .child(problem.map(|p| caption(p).number_of_lines(0).text_color(Theme::accent_text)))
                .into_element();
        }
        let Some(profile) = profile else {
            return framed(group().child(empty(glyphs::LOCK, "A private space does not sync.", None))).into_element();
        };
        let start = move |join: bool| {
            let (pass, again) = (passphrase.get_untracked(), confirmation.get_untracked());
            let started = act(ui, |s| s.turn_sync_on(pass, &again, join));
            if started.is_ok() {
                passphrase.set(String::new());
                confirmation.set(String::new());
            }
            message.set(started.err());
        };
        let shown = picked.unwrap_or_else(|| "No folder chosen".to_owned());
        view()
            .gap_2()
            .child(framed(
                group()
                    .p_3()
                    .gap_2()
                    .child(row_text(format!("Sync {}", profile.name), shown))
                    .child(view().flex_row().flex_wrap().gap_2().child(pill("Choose Folder…", choose)))
                    .child(signal_field("Passphrase", passphrase).masked(true).auto_correct(false))
                    .child(signal_field("Passphrase again, for a new sync set", confirmation).masked(true).auto_correct(false))
                    .child(
                        caption(if busy { "Making the key…" } else { "Join a set another device made in this folder with its passphrase." }).number_of_lines(0),
                    )
                    .child(
                        view().flex_row().justify_end().gap_2().child(pill("Join", move || start(true))).child(accent_pill("Start New", move || start(false))),
                    ),
            ))
            .child(problem.map(|p| caption(p).number_of_lines(0).text_color(Theme::accent_text)))
            .into_element()
    });
    view().gap_2().child(body).child(caption(sync::ABOUT).number_of_lines(0).px_1()).child(caption(sync::NEVER).number_of_lines(0).px_1())
}
