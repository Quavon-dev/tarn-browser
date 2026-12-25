// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use ai::secrets::{Keyring, SERVICE, Secrets};
use browser_core::sync::{self, FsDir, SyncKey};
use nsh_core::file_dialog::OpenDialog;
use nsh_core::prelude::*;
use store::{Id, Store};
use tarn_nsh_shared::controls::{empty, hint, list_row, row_text, section_with, signal_field};

use super::{Ui, WINDOWS, act, read};
use crate::controls::{accent_pill, group, pill};
use crate::icons;
use crate::theme::Theme;

#[derive(Default)]
struct State {
    key: Option<Arc<SyncKey>>,
    running: bool,
    error: Option<String>,
    last_run: Option<Instant>,
    seen: (u64, i64),
    stamping: bool,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
    static STARTED: Cell<bool> = const { Cell::new(false) };
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with_borrow_mut(f)
}

/// Once per run: loads the key when sync is on, then syncs soon after the folder or the profile changes, and every minute.
pub fn start(ui: Ui) {
    if STARTED.replace(true) {
        return;
    }
    if let Some(Some(account)) = read(ui, |b| sync::config(&b.core.disk).and_then(|_| sync::key_account(&b.core.disk).ok())) {
        Owner::detached().run(|| {
            drop(spawn(async move {
                let key = blocking(move || Keyring.get(SERVICE, &account).ok().flatten().and_then(|hex| SyncKey::import(&hex).ok())).await.ok().flatten();
                match key {
                    Some(key) => {
                        with(|s| s.key = Some(Arc::new(key)));
                        run(ui, || {});
                    }
                    None => with(|s| s.error = Some("The sync key is missing from this computer. Turn sync off and join again.".into())),
                }
            }))
        });
    }
    drop(set_interval(sync::CHECK_EVERY, || {
        let Some(ui) = WINDOWS.with_borrow(|w| w.first().copied()) else { return };
        forget_stale_key(ui);
        let Some(Some((config, revision))) = read(ui, |b| sync::config(&b.core.disk).map(|c| (c, b.core.disk.sync_revision().unwrap_or_default()))) else {
            return;
        };
        if with(|s| s.running || s.key.is_none() || std::mem::replace(&mut s.stamping, true)) {
            return;
        }
        Owner::detached().run(|| {
            drop(spawn(async move {
                let stamp = blocking(move || FsDir(PathBuf::from(config.folder)).stamp()).await;
                with(|s| s.stamping = false);
                let Ok(stamp) = stamp else { return };
                if with(|s| sync::due(s.last_run, s.seen, (stamp, revision))) {
                    run(ui, || {});
                }
            }))
        });
    }));
}

/// One sync round on a connection of its own, off the UI thread; every window reloads what it applied.
/// The folder as the round found it and the profile as it sent it count as seen, so a change made
/// while it ran brings another.
pub fn run(ui: Ui, done: impl FnOnce() + 'static) {
    let Some(Some(config)) = read(ui, |b| sync::config(&b.core.disk)) else { return };
    let Some(key) = with(|s| (!s.running).then(|| s.key.clone()).flatten()) else { return };
    with(|s| s.running = true);
    let revision = read(ui, |b| b.core.disk.sync_revision().ok()).flatten().unwrap_or_default();
    Owner::detached().run(|| {
        drop(spawn(async move {
            let (stamp, report) = blocking(move || {
                let dir = FsDir(PathBuf::from(config.folder));
                let stamp = dir.stamp();
                (stamp, Store::open(&crate::data::root()).map_err(|e| e.to_string()).and_then(|store| sync::run(&store, &dir, &key).map_err(|e| e.to_string())))
            })
            .await
            .unwrap_or_else(|e| (0, Err(e.to_string())));
            let seen = (stamp, report.as_ref().map_or(revision, |r| r.revision));
            finished(ui, report, seen);
            done();
        }))
    });
}

fn finished(ui: Ui, report: Result<sync::Report, String>, seen: (u64, i64)) {
    with(|s| {
        s.running = false;
        s.last_run = Some(Instant::now());
        s.seen = seen;
        s.error = match &report {
            Ok(r) if r.refused > 0 => Some(format!("{} sync file(s) could not be opened or were older than before, and were left out.", r.refused)),
            Ok(_) => None,
            Err(e) => Some(e.clone()),
        };
    });
    let report = report.unwrap_or_default();
    let levels = read(ui, |b| sync::config(&b.core.disk)).flatten().filter(|_| report.levels);
    if let Some(config) = &levels {
        let profile = config.profile;
        act(ui, move |b| b.core.refresh_levels(profile));
        crate::extensions::levels_changed(profile);
    }
    let profile = levels.map(|c| c.profile);
    if report.changed || profile.is_some() {
        for window in WINDOWS.with_borrow(Vec::clone) {
            act(window, move |b| {
                b.sync_shared();
                b.settle_stores();
                if let Some(id) = profile {
                    b.reload_profile_pages(false, id);
                }
            });
        }
    }
}

fn turn_on(ui: Ui, profile: Id, folder: PathBuf, passphrase: String, join: bool, message: Signal<Option<String>>, rev: Signal<u64>) {
    with(|s| s.running = true);
    Owner::detached().run(|| {
        drop(spawn(async move {
            let outcome = blocking(move || {
                std::fs::create_dir_all(&folder).map_err(|e| format!("The folder could not be created: {e}"))?;
                let store = Store::open(&crate::data::root()).map_err(|e| e.to_string())?;
                let dir = FsDir(folder.clone());
                let account = sync::key_account(&store).map_err(|e| e.to_string())?;
                let key = if join { sync::join_key(&store, &dir, &passphrase) } else { sync::new_key(&passphrase) }.map_err(|e| e.to_string())?;
                Keyring.set(SERVICE, &account, &key.export()).map_err(|e| format!("The key could not be stored: {e}"))?;
                match sync::enable(&store, &dir, profile, &folder.to_string_lossy(), &key) {
                    Ok(report) => Ok((key, (dir.stamp(), report.revision), report)),
                    Err(e) => {
                        Keyring.delete(SERVICE, &account).ok();
                        sync::disable(&store).ok();
                        Err(e.to_string())
                    }
                }
            })
            .await
            .unwrap_or_else(|e| Err(e.to_string()));
            match outcome {
                Ok((key, seen, report)) => {
                    with(|s| s.key = Some(Arc::new(key)));
                    finished(ui, Ok(report), seen);
                }
                Err(e) => {
                    with(|s| s.running = false);
                    message.set(Some(e));
                }
            }
            rev.update(|r| *r += 1);
        }))
    });
}

/// Deletes the key once sync went off without Turn Off, as when its profile is deleted or reset.
pub fn forget_stale_key(ui: Ui) {
    let holds = with(|s| s.key.is_some());
    if let Some(Some(account)) = read(ui, |b| sync::stale_key(&b.core.disk, holds)) {
        let error = Keyring.delete(SERVICE, &account).err().map(|e| format!("The key could not be deleted: {e}"));
        with(|s| *s = State { error, stamping: s.stamping, ..State::default() });
    }
}

fn turn_off(ui: Ui) -> Option<String> {
    let account = read(ui, |b| {
        let account = sync::key_account(&b.core.disk);
        sync::disable(&b.core.disk).and(account).map_err(|e| e.to_string())
    })
    .unwrap_or_else(|| Err("The browser window is closed.".into()));
    with(|s| *s = State { stamping: s.stamping, ..State::default() });
    account.and_then(|account| Keyring.delete(SERVICE, &account).map_err(|e| format!("The key could not be deleted: {e}"))).err()
}

pub fn pane(ui: Ui) -> View {
    let rev = signal(0u64);
    let folder: Signal<Option<PathBuf>> = signal(None);
    let passphrase = signal(String::new());
    let confirmation = signal(String::new());
    let message: Signal<Option<String>> = signal(None);
    let bump = move || rev.update(|r| *r += 1);
    let choose = move || {
        Owner::detached().run(|| {
            drop(spawn(async move {
                match pick_paths(OpenDialog::folders().button_label("Sync Here")).await {
                    Ok(paths) => folder.set(paths.and_then(|p| p.into_iter().next())),
                    Err(_) => message.set(Some("The folder dialog could not open.".into())),
                }
            }))
        })
    };
    let body = dynamic(move || {
        rev.get();
        let (config, status, profile) = read(ui, |b| {
            let profile = b.model.current_space().filter(|s| !s.private).map(|s| s.space.profile_id).and_then(|id| b.core.disk.profile(id).ok());
            (sync::config(&b.core.disk), sync::status_line(&b.core.disk, browser_core::now()), profile)
        })?;
        let (busy, error) = with(|s| (s.running, s.error.clone()));
        let problem = message.get().or(error);
        if let Some(config) = config {
            let name = read(ui, |b| b.core.disk.profile(config.profile).map(|p| p.name).unwrap_or_default()).unwrap_or_default();
            let off = move || {
                message.set(turn_off(ui));
                bump();
            };
            return Some(
                view()
                    .gap_2()
                    .child(group().child(list_row(0, format!("Syncing {name}"), config.folder)).child(list_row(
                        1,
                        if busy { "Syncing…".to_owned() } else { status },
                        "",
                    )))
                    .child(view().flex_row().justify_end().gap_2().child(pill("Turn Off", off)).child(tarn_nsh_shared::progress::progress_pill(
                        "sync-now",
                        ["Sync Now", "Syncing", "Synced"],
                        true,
                        || with(|s| s.running),
                        || with(|s| s.error.is_none()),
                        move || run(ui, bump),
                    ))),
            )
            .map(|v| v.when_some(problem, |v, p| v.child(hint(p).text_color(Theme::accent_text))));
        }
        let Some(profile) = profile.filter(|p| !p.is_private) else {
            return Some(view().child(group().child(empty(icons::LOCK, "A private space does not sync.", None))));
        };
        let start = move |join: bool| {
            if with(|s| s.running) {
                return;
            }
            let Some(path) = folder.get_untracked() else { return message.set(Some("Choose a folder first.".into())) };
            let (pass, again) = (passphrase.get_untracked(), confirmation.get_untracked());
            let problem = if join { pass.is_empty().then_some("Type the sync set's passphrase.") } else { sync::passphrase_problem(&pass, &again) };
            if let Some(problem) = problem {
                return message.set(Some(problem.into()));
            }
            passphrase.set(String::new());
            confirmation.set(String::new());
            message.set(None);
            turn_on(ui, profile.id, path, pass, join, message, rev);
            bump();
        };
        let home = std::env::home_dir().unwrap_or_default();
        let suggestions = sync::suggested_folders(&home).into_iter().map(|(name, path)| pill(name, move || folder.set(Some(path.clone()))));
        let shown = folder.get().map_or_else(|| "No folder chosen".to_owned(), |p| p.display().to_string());
        Some(
            view()
                .gap_2()
                .child(
                    group()
                        .p_3()
                        .gap_2()
                        .child(row_text(format!("Sync {}", profile.name), shown))
                        .child(view().flex_row().flex_wrap().gap_2().children(suggestions).child(pill("Choose Folder…", choose)))
                        .child(signal_field("Passphrase", passphrase).masked(true).auto_correct(false))
                        .child(signal_field("Passphrase again, for a new sync set", confirmation).masked(true).auto_correct(false))
                        .child(hint(if busy { "Making the key…" } else { "Join a set another device made in this folder with its passphrase." }))
                        .child(
                            view()
                                .flex_row()
                                .justify_end()
                                .gap_2()
                                .child(pill("Join", move || start(true)))
                                .child(accent_pill("Start New", move || start(false))),
                        ),
                )
                .when_some(problem, |v, p| v.child(hint(p).text_color(Theme::accent_text))),
        )
    });
    view().gap_2().child(section_with("Sync", "")).child(body).child(hint(sync::ABOUT)).child(hint(sync::NEVER))
}
