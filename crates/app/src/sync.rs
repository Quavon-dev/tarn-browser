use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ai::secrets::{Keyring, SERVICE, Secrets};
use browser_core::sync::{self, FsDir, KEY_ACCOUNT, SyncKey};
use gpui::{App, AppContext, AsyncApp, Global, actions};
use store::{Id, Store};

actions!(tarn, [SyncSettings, SyncNow]);

/// How often Tarn looks at the folder, and how soon after a local change it writes.
const EVERY: Duration = Duration::from_secs(60);
const AFTER_CHANGE: Duration = Duration::from_secs(10);

#[derive(Default)]
pub(crate) struct State {
    key: Option<Arc<SyncKey>>,
    pub(crate) running: bool,
    pub(crate) error: Option<String>,
    last_run: Option<Instant>,
    changes_seen: u64,
}

impl Global for State {}

/// Loads the key when sync is on, then syncs every minute and soon after local changes.
pub(crate) fn start(cx: &mut App) {
    cx.set_global(State::default());
    if sync::config(&crate::shared::core(cx).disk).is_some() {
        cx.spawn(async move |cx| {
            let key = cx.background_spawn(async { Keyring.get(SERVICE, KEY_ACCOUNT).ok().flatten().and_then(|hex| SyncKey::import(&hex).ok()) }).await;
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
            cx.background_executor().timer(AFTER_CHANGE).await;
            if cx.update(tick).is_err() {
                break;
            }
        }
    })
    .detach();
}

fn tick(cx: &mut App) {
    let changes = crate::shared::core(cx).disk.changes();
    let state = cx.global::<State>();
    let due = state.last_run.is_none_or(|at| at.elapsed() >= EVERY);
    if due || changes != state.changes_seen {
        run(cx);
    }
}

/// One sync round on a connection of its own, off the UI thread; windows reload what it applied.
pub(crate) fn run(cx: &mut App) {
    let core = crate::shared::core(cx);
    let (Some(config), Some(key)) = (sync::config(&core.disk), cx.global::<State>().key.clone()) else { return };
    let state = cx.global_mut::<State>();
    if state.running {
        return;
    }
    state.running = true;
    state.changes_seen = core.disk.changes();
    let data = crate::browser::data_dir();
    cx.spawn(async move |cx| {
        let report = cx
            .background_spawn(async move {
                let store = Store::open(&data).map_err(|e| e.to_string())?;
                sync::run(&store, &FsDir(PathBuf::from(config.folder)), &key).map_err(|e| e.to_string())
            })
            .await;
        cx.update(|cx| finished(report, cx)).ok();
    })
    .detach();
    refresh_settings(cx);
}

fn finished(report: Result<sync::Report, String>, cx: &mut App) {
    let state = cx.global_mut::<State>();
    state.running = false;
    state.last_run = Some(Instant::now());
    state.error = match &report {
        Ok(r) if r.refused > 0 => Some(format!("{} sync file(s) could not be opened or were older than before, and were left out.", r.refused)),
        Ok(_) => None,
        Err(e) => Some(e.clone()),
    };
    if report.is_ok_and(|r| r.changed) {
        crate::shared::each(cx, |b, _, cx| {
            b.reload_spaces();
            b.bookmarks_of = None;
            b.reload_space();
            cx.notify();
        });
    }
    let changes = crate::shared::core(cx).disk.changes();
    cx.global_mut::<State>().changes_seen = changes;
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
                let key = if join { sync::join_key(&store, &dir, &passphrase) } else { sync::new_key(&passphrase) }.map_err(|e| e.to_string())?;
                Keyring.set(SERVICE, KEY_ACCOUNT, &key.export()).map_err(|e| format!("The key could not be stored: {e}"))?;
                match sync::enable(&store, &dir, profile, &folder.to_string_lossy(), &key) {
                    Ok(report) => Ok((key, report)),
                    Err(e) => {
                        Keyring.delete(SERVICE, KEY_ACCOUNT).ok();
                        sync::disable(&store).ok();
                        Err(e.to_string())
                    }
                }
            })
            .await;
        cx.update(|cx| {
            let error = match outcome {
                Ok((key, report)) => {
                    cx.global_mut::<State>().key = Some(Arc::new(key));
                    finished(Ok(report), cx);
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

/// Turns sync off: the profile's data stays, the key is deleted from the secret store.
pub(crate) fn turn_off(cx: &mut App) -> Option<String> {
    let core = crate::shared::core(cx);
    let error = sync::disable(&core.disk)
        .err()
        .map(|e| e.to_string())
        .or_else(|| Keyring.delete(SERVICE, KEY_ACCOUNT).err().map(|e| format!("The key could not be deleted: {e}")));
    *cx.global_mut::<State>() = State::default();
    refresh_settings(cx);
    error
}
