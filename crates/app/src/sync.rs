// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use ai::secrets::{Keyring, SERVICE, Secrets};
use browser_core::sync::{self, FsDir, SyncKey};
use gpui::{App, AppContext, AsyncApp, Global, actions};
use store::{Id, Store};

actions!(tarn, [SyncSettings, SyncNow]);

#[derive(Default)]
pub(crate) struct State {
    key: Option<Arc<SyncKey>>,
    pub(crate) running: bool,
    pub(crate) error: Option<String>,
    last_run: Option<Instant>,
    seen: (u64, i64),
    stamping: bool,
}

impl Global for State {}

/// Loads the key when sync is on, then syncs soon after the folder or the profile changes, and every minute.
pub(crate) fn start(cx: &mut App) {
    cx.set_global(State::default());
    let core = crate::shared::core(cx);
    if let (Some(_), Ok(account)) = (sync::config(&core.disk), sync::key_account(&core.disk)) {
        cx.spawn(async move |cx| {
            let key = cx.background_spawn(async move { Keyring.get(SERVICE, &account).ok().flatten().and_then(|hex| SyncKey::import(&hex).ok()) }).await;
            cx.update(|cx| match key {
                Some(key) => {
                    cx.global_mut::<State>().key = Some(Arc::new(key));
                    run(cx);
                }
                None => cx.global_mut::<State>().error = Some("The sync key is missing from this computer. Turn sync off and join again.".into()),
            })
            .ok();
        })
        .detach();
    }
    cx.spawn(async move |cx: &mut AsyncApp| {
        loop {
            cx.background_executor().timer(sync::CHECK_EVERY).await;
            if cx.update(tick).is_err() {
                break;
            }
        }
    })
    .detach();
}

fn tick(cx: &mut App) {
    forget_stale_key(cx);
    let disk = &crate::shared::core(cx).disk;
    let Some(config) = sync::config(disk) else { return };
    let state = cx.global::<State>();
    if state.running || state.stamping || state.key.is_none() {
        return;
    }
    let revision = disk.sync_revision().unwrap_or_default();
    cx.global_mut::<State>().stamping = true;
    cx.spawn(async move |cx| {
        let stamp = cx.background_spawn(async move { FsDir(PathBuf::from(config.folder)).stamp() }).await;
        cx.update(|cx| {
            let state = cx.global_mut::<State>();
            state.stamping = false;
            if sync::due(state.last_run, state.seen, (stamp, revision)) {
                run(cx);
            }
        })
        .ok();
    })
    .detach();
}

/// One sync round on a connection of its own, off the UI thread; windows reload what it applied.
/// The folder as the round found it and the profile as it sent it count as seen, so a change made
/// while it ran brings another.
pub(crate) fn run(cx: &mut App) {
    let core = crate::shared::core(cx);
    let (Some(config), Some(key)) = (sync::config(&core.disk), cx.global::<State>().key.clone()) else { return };
    let state = cx.global_mut::<State>();
    if state.running {
        return;
    }
    state.running = true;
    let revision = core.disk.sync_revision().unwrap_or_default();
    let data = crate::browser::data_dir();
    cx.spawn(async move |cx| {
        let (stamp, report) = cx
            .background_spawn(async move {
                let dir = FsDir(PathBuf::from(config.folder));
                let stamp = dir.stamp();
                (stamp, Store::open(&data).map_err(|e| e.to_string()).and_then(|store| sync::run(&store, &dir, &key).map_err(|e| e.to_string())))
            })
            .await;
        let seen = (stamp, report.as_ref().map_or(revision, |r| r.revision));
        cx.update(|cx| finished(report, seen, cx)).ok();
    })
    .detach();
    refresh_settings(cx);
}

fn finished(report: Result<sync::Report, String>, seen: (u64, i64), cx: &mut App) {
    let state = cx.global_mut::<State>();
    state.running = false;
    state.last_run = Some(Instant::now());
    state.seen = seen;
    state.error = match &report {
        Ok(r) if r.refused > 0 => Some(format!("{} sync file(s) could not be opened or were older than before, and were left out.", r.refused)),
        Ok(_) => None,
        Err(e) => Some(e.clone()),
    };
    let core = crate::shared::core(cx);
    let report = report.unwrap_or_default();
    if report.changed {
        crate::shared::each(cx, |b, window, cx| b.sync_shared(window, cx));
        crate::profiles::settle_stores(cx);
    }
    if let Some(config) = sync::config(&core.disk).filter(|_| report.levels) {
        core.refresh_levels(config.profile);
        core.apply_extensions(false, config.profile);
        crate::tarn_ext::level_changed(&core, config.profile, cx);
        let mut first = true;
        crate::shared::each(cx, |b, window, cx| {
            if std::mem::take(&mut first) {
                b.restart_profile_views(false, config.profile, None, false, window, cx);
            }
        });
    }
    refresh_settings(cx);
}

fn refresh_settings(cx: &mut App) {
    crate::shared::each(cx, |_, _, cx| cx.notify());
}

/// Derives the key (new set or joining one), keeps it in the secret store, turns sync on for
/// `profile` and reports an error to show, all off the UI thread.
pub(crate) fn turn_on(profile: Id, folder: PathBuf, passphrase: String, join: bool, cx: &mut App, done: impl FnOnce(Option<String>, &mut App) + 'static) {
    let data = crate::browser::data_dir();
    cx.global_mut::<State>().running = true;
    cx.spawn(async move |cx| {
        let outcome = cx
            .background_spawn(async move {
                std::fs::create_dir_all(&folder).map_err(|e| format!("The folder could not be created: {e}"))?;
                let store = Store::open(&data).map_err(|e| e.to_string())?;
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
            .await;
        cx.update(|cx| {
            let error = match outcome {
                Ok((key, seen, report)) => {
                    cx.global_mut::<State>().key = Some(Arc::new(key));
                    finished(Ok(report), seen, cx);
                    None
                }
                Err(e) => {
                    cx.global_mut::<State>().running = false;
                    Some(e)
                }
            };
            done(error, cx);
        })
        .ok();
    })
    .detach();
}

/// Deletes the key once sync went off without Turn Off, as when its profile is deleted or reset.
pub(crate) fn forget_stale_key(cx: &mut App) {
    let holds = cx.try_global::<State>().is_some_and(|s| s.key.is_some());
    if let Some(account) = sync::stale_key(&crate::shared::core(cx).disk, holds) {
        let error = Keyring.delete(SERVICE, &account).err().map(|e| format!("The key could not be deleted: {e}"));
        let state = cx.global_mut::<State>();
        *state = State { error, stamping: state.stamping, ..State::default() };
        refresh_settings(cx);
    }
}

/// Turns sync off: the profile's data stays, the key is deleted from the secret store.
pub(crate) fn turn_off(cx: &mut App) -> Option<String> {
    let core = crate::shared::core(cx);
    let account = sync::key_account(&core.disk);
    let error = sync::disable(&core.disk)
        .and(account)
        .map_err(|e| e.to_string())
        .and_then(|account| Keyring.delete(SERVICE, &account).map_err(|e| format!("The key could not be deleted: {e}")));
    let state = cx.global_mut::<State>();
    *state = State { stamping: state.stamping, ..State::default() };
    refresh_settings(cx);
    error.err()
}
