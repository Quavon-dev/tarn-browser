// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::RefCell;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use ai::Secrets;
use ai::secrets::SERVICE;
use browser_core::sync::{self, SyncKey};
use nsh_core::prelude::*;
use store::{Id, Store};
use tarn_nsh_shared::controls::{empty, group, list_row, row_text, signal_field};
use tarn_nsh_shared::icons as glyphs;

use super::{Ui, accent_pill, caption, framed, pill};
use crate::data::{Data, Platform};
use crate::platform::{ASSISTANT, folders};
use crate::theme::Theme;

const MISSING_KEY: &str = "The sync key is missing from this device. Turn sync off and join again.";

#[derive(Default)]
struct State {
    started: bool,
    key: Option<Arc<SyncKey>>,
    /// The synced folder's name, for the pane.
    name: Option<String>,
    running: bool,
    /// Start New or Join is making the key and turning sync on.
    enabling: bool,
    error: Option<String>,
    /// A folder picked in the pane but not synced yet, whose grant goes when the pane closes.
    picked: Option<String>,
    /// Sync panes on screen.
    panes: usize,
    last_run: Option<Instant>,
    seen: i64,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with_borrow_mut(f)
}

/// Keeps `grant` as the pane's pick in place of the one before, whose grant is given up; with no
/// pane open, `grant` itself is given up.
fn keep_pick(grant: String) {
    let dropped = with(move |s| if s.panes == 0 { Some(grant) } else { s.picked.replace(grant.clone()).filter(|g| *g != grant) });
    if let Some(dropped) = dropped {
        folders::release(&dropped);
    }
}

/// Whether `grant` is the folder the pane picked and has not synced yet.
pub(super) fn picked(grant: &str) -> bool {
    with(|s| s.picked.as_deref() == Some(grant))
}

/// Turn Off and Choose Folder wait while Start New or Join runs; Start New and Join also wait
/// for a round still running.
fn wait(message: Signal<Option<String>>, rounds: bool) -> bool {
    let busy = with(|s| s.enabling || (rounds && s.running));
    if busy {
        message.set(Some("Sync is running. Try again once it ends.".into()));
    }
    busy
}

fn detached(task: impl Future<Output = ()> + 'static) {
    Owner::detached().run(|| drop(spawn(task)));
}

/// Once per run: loads the key when sync is on, then syncs. A private space's process never syncs.
pub fn start(ui: Ui) {
    if Data::private_process() || with(|s| std::mem::replace(&mut s.started, true)) {
        return;
    }
    let Some((config, account)) = untracked(|| ui.read_data(|s| Some((sync::config(&s.core.disk)?, sync::key_account(&s.core.disk).ok()?)))) else {
        return;
    };
    detached(async move {
        let loaded = blocking(move || {
            let key = ASSISTANT.secrets.get(SERVICE, &account).ok().flatten().and_then(|hex| SyncKey::import(&hex).ok());
            (key, folders::Dir::new(&config.folder).and_then(|d| d.name()).ok())
        })
        .await;
        let (key, name) = loaded.unwrap_or((None, None));
        with(|s| {
            s.name = name;
            match key {
                Some(key) => s.key = Some(Arc::new(key)),
                None => s.error = Some(MISSING_KEY.into()),
            }
        });
        ui.synced.update(|n| *n += 1);
        run(ui);
    });
}

/// Deletes the key once sync went off without Turn Off, as when its profile is deleted or reset.
fn forget_stale_key(ui: Ui) {
    let holds = with(|s| s.key.is_some());
    let Some(account) = ui.read_data(|s| sync::stale_key(&s.core.disk, holds)) else { return };
    let error = ASSISTANT.secrets.delete(SERVICE, &account).err().map(|e| format!("The key could not be deleted: {e}"));
    with(|s| *s = State { started: s.started, panes: s.panes, picked: s.picked.take(), error, ..State::default() });
    ui.synced.update(|n| *n += 1);
}

/// One sync round on a store connection of its own, off the UI thread.
pub fn run(ui: Ui) {
    let Some(config) = ui.read_data(|s| sync::config(&s.core.disk)) else {
        forget_stale_key(ui);
        return;
    };
    let Some(key) = with(|s| (!s.running).then(|| s.key.clone()).flatten()) else { return };
    let before = ui.read_data(|s| s.core.disk.sync_revision().unwrap_or_default());
    with(|s| s.running = true);
    ui.synced.update(|n| *n += 1);
    detached(async move {
        let folder = config.folder.clone();
        let report = blocking(move || {
            let store = Store::open(&super::shell_dir()).map_err(|e| e.to_string())?;
            let dir = folders::Dir::new(&folder).map_err(|e| sync::Error::Io(e).to_string())?;
            sync::run(&store, &dir, &key).map_err(|e| e.to_string())
        })
        .await
        .unwrap_or_else(|e| Err(e.to_string()));
        let seen = report.as_ref().map_or(before, |r| r.revision);
        finished(ui, config, report, seen);
    });
}

pub fn tick(ui: Ui) {
    let Some((last_run, seen)) = with(|s| (s.key.is_some() && !s.running).then_some((s.last_run, s.seen))) else { return };
    let Ok(revision) = ui.read_data(|s| s.core.disk.sync_revision()) else { return };
    if sync::due(last_run, (0, seen), (0, revision)) {
        run(ui);
    }
}

/// A round that ended: what it applied reaches the shell, and its outcome shows unless sync was
/// turned off or moved while it ran.
fn finished(ui: Ui, round: sync::Config, report: Result<sync::Report, String>, seen: i64) {
    let current = ui.read_data(|s| sync::config(&s.core.disk)).as_ref() == Some(&round);
    with(|s| {
        s.running = false;
        s.last_run = Some(Instant::now());
        s.seen = seen;
        if !current {
            return;
        }
        s.error = match &report {
            Ok(r) if r.refused > 0 => Some(format!("{} sync file(s) could not be opened or were older than before, and were left out.", r.refused)),
            Ok(_) => None,
            Err(e) => Some(e.clone()),
        };
    });
    let report = report.unwrap_or_default();
    let levels = report.levels.then_some(round.profile);
    if report.changed || levels.is_some() {
        ui.act(|s| {
            s.synced(report.changed, levels);
            Vec::new()
        });
    }
    ui.synced.update(|n| *n += 1);
}

/// Makes a new set's key from `passphrase`, or the key of the set already in `folder`, keeps it in
/// `secrets` and turns sync on for `profile`. Runs Argon2id: call it off the UI thread.
fn enable(dir: &Path, secrets: &dyn Secrets, profile: Id, folder: &str, passphrase: &str, join: bool) -> Result<(SyncKey, String, sync::Report), String> {
    let store = Store::open(dir).map_err(|e| e.to_string())?;
    let synced = folders::Dir::new(folder).map_err(|e| sync::Error::Io(e).to_string())?;
    let name = synced.name().unwrap_or_default();
    let account = sync::key_account(&store).map_err(|e| e.to_string())?;
    let key = if join { sync::join_key(&store, &synced, passphrase) } else { sync::new_key(passphrase) }.map_err(|e| e.to_string())?;
    secrets.set(SERVICE, &account, &key.export()).map_err(|e| format!("The key could not be stored: {e}"))?;
    match sync::enable(&store, &synced, profile, folder, &key) {
        Ok(report) => Ok((key, name, report)),
        Err(e) => {
            secrets.delete(SERVICE, &account).ok();
            sync::disable(&store).ok();
            Err(e.to_string())
        }
    }
}

/// Turns sync off: local data stays, the key is deleted and the folder's grant given up.
fn disable(store: &Store, secrets: &dyn Secrets) -> Result<(), String> {
    let config = sync::config(store);
    let account = sync::key_account(store).map_err(|e| e.to_string())?;
    sync::disable(store).map_err(|e| e.to_string())?;
    if let Some(config) = config {
        folders::release(&config.folder);
    }
    secrets.delete(SERVICE, &account).map_err(|e| format!("The key could not be deleted: {e}"))
}

fn turn_on(ui: Ui, profile: Id, folder: Signal<Option<(String, String)>>, passphrase: String, join: bool, message: Signal<Option<String>>) {
    let Some((grant, _)) = folder.get_untracked() else { return };
    with(|s| {
        s.running = true;
        s.enabling = true;
        s.picked = None;
    });
    ui.synced.update(|n| *n += 1);
    detached(async move {
        let kept = grant.clone();
        let outcome =
            blocking(move || enable(&super::shell_dir(), ASSISTANT.secrets, profile, &kept, &passphrase, join)).await.unwrap_or_else(|e| Err(e.to_string()));
        match outcome {
            Ok((key, name, report)) => {
                folder.set(None);
                with(|s| {
                    s.enabling = false;
                    s.key = Some(Arc::new(key));
                    s.name = Some(name);
                });
                let seen = report.revision;
                finished(ui, sync::Config { profile, folder: grant }, Ok(report), seen);
            }
            Err(e) => {
                with(|s| {
                    s.running = false;
                    s.enabling = false;
                });
                keep_pick(grant);
                message.set(Some(e));
                ui.synced.update(|n| *n += 1);
            }
        }
    });
}

fn turn_off(ui: Ui) -> Option<String> {
    let outcome = ui.read_data(|s| disable(&s.core.disk, ASSISTANT.secrets));
    with(|s| {
        *s = State { started: true, running: s.running, picked: s.picked.take(), panes: s.panes, ..State::default() };
    });
    ui.synced.update(|n| *n += 1);
    outcome.err()
}

pub fn pane(ui: Ui) -> View {
    let folder: Signal<Option<(String, String)>> = signal(None);
    let passphrase = signal(String::new());
    let confirmation = signal(String::new());
    let message: Signal<Option<String>> = signal(None);
    let choose = move || {
        if wait(message, false) {
            return;
        }
        detached(async move {
            let Some(grant) = crate::platform::pick_folder().await else { return };
            let named = grant.clone();
            let name = blocking(move || folders::Dir::new(&named).and_then(|d| d.name())).await.unwrap_or_else(|e| Err(std::io::Error::other(e.to_string())));
            match name {
                Ok(name) => {
                    message.set(None);
                    folder.set(Some((grant.clone(), name)));
                    keep_pick(grant);
                }
                Err(e) => {
                    folders::release(&grant);
                    message.set(Some(sync::Error::Io(e).to_string()));
                }
            }
        })
    };
    with(|s| s.panes += 1);
    cleanup(|| {
        let dropped = with(|s| {
            s.panes -= 1;
            if s.panes == 0 { s.picked.take() } else { None }
        });
        if let Some(grant) = dropped {
            folders::release(&grant);
        }
    });
    let body = dynamic(move || {
        ui.synced.get();
        if Data::private_process() {
            return framed(group().child(empty(glyphs::LOCK, "A private space does not sync.", None))).into_element();
        }
        let (config, status, profile) = ui.read_data(|s| {
            let profile = s.model.current_space().filter(|s| !s.private).and_then(|space| s.core.disk.profile(space.space.profile_id).ok());
            (sync::config(&s.core.disk), sync::status_line(&s.core.disk, browser_core::now()), profile)
        });
        let (busy, error, name) = with(|s| (s.running, s.error.clone(), s.name.clone()));
        let problem = message.get().or(error);
        if let Some(config) = config {
            let profile_name = ui.read_data(|s| s.core.disk.profile(config.profile).map(|p| p.name).unwrap_or_default());
            return view()
                .gap_2()
                .child(framed(group().child(list_row(0, format!("Syncing {profile_name}"), name.unwrap_or_default())).child(list_row(
                    1,
                    if busy { "Syncing…".to_owned() } else { status },
                    "",
                ))))
                .child(
                    view()
                        .flex_row()
                        .justify_end()
                        .gap_2()
                        .child(pill("Turn Off", move || {
                            if !wait(message, false) {
                                message.set(turn_off(ui));
                            }
                        }))
                        .child(tarn_nsh_shared::progress::progress_pill(
                            "sync-now",
                            ["Sync Now", "Syncing", "Synced"],
                            true,
                            || with(|s| s.running),
                            || with(|s| s.error.is_none()),
                            move || run(ui),
                        )),
                )
                .child(problem.map(|p| caption(p).number_of_lines(0).text_color(Theme::accent_text)))
                .into_element();
        }
        let Some(profile) = profile.filter(|p| !p.is_private) else {
            return framed(group().child(empty(glyphs::LOCK, "A private space does not sync.", None))).into_element();
        };
        let start = move |join: bool| {
            if wait(message, true) {
                return;
            }
            if folder.get_untracked().is_none() {
                return message.set(Some("Choose a folder first.".into()));
            }
            let (pass, again) = (passphrase.get_untracked(), confirmation.get_untracked());
            let problem = if join { pass.is_empty().then_some("Type the sync set's passphrase.") } else { sync::passphrase_problem(&pass, &again) };
            if let Some(problem) = problem {
                return message.set(Some(problem.into()));
            }
            passphrase.set(String::new());
            confirmation.set(String::new());
            message.set(None);
            turn_on(ui, profile.id, folder, pass, join, message);
        };
        let shown = folder.get().map_or_else(|| "No folder chosen".to_owned(), |(_, name)| name);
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

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Mutex;

    use ai::AiError;

    use super::*;

    #[derive(Default)]
    struct Kept(Mutex<HashMap<String, String>>);

    impl Secrets for Kept {
        fn get(&self, _: &str, account: &str) -> Result<Option<String>, AiError> {
            Ok(self.0.lock().unwrap().get(account).cloned())
        }

        fn set(&self, _: &str, account: &str, secret: &str) -> Result<(), AiError> {
            self.0.lock().unwrap().insert(account.into(), secret.into());
            Ok(())
        }

        fn delete(&self, _: &str, account: &str) -> Result<(), AiError> {
            self.0.lock().unwrap().remove(account);
            Ok(())
        }
    }

    fn profile(dir: &Path) -> Id {
        let store = Store::open(dir).unwrap();
        store.create_first_profile("Personal", &uuid::Uuid::new_v4().to_string(), "Home", &browser_core::onboarding::FRESH).unwrap();
        store.profiles().unwrap()[0].id
    }

    #[test]
    fn two_devices_join_one_set_and_turning_off_deletes_the_key() {
        let (a, b, shared) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let folder = shared.path().to_string_lossy().into_owned();
        let (keys_a, keys_b) = (Kept::default(), Kept::default());
        let (pa, pb) = (profile(a.path()), profile(b.path()));
        assert!(enable(a.path(), &keys_a, pa, &folder, "correct horse battery", true).err().is_some_and(|e| e.contains("no sync files")));
        enable(a.path(), &keys_a, pa, &folder, "correct horse battery", false).unwrap();
        assert_eq!(keys_a.0.lock().unwrap().len(), 1);
        assert!(enable(b.path(), &keys_b, pb, &folder, "wrong horse battery", true).is_err());
        assert!(keys_b.0.lock().unwrap().is_empty(), "a refused join keeps no key");
        assert!(sync::config(&Store::open(b.path()).unwrap()).is_none());
        let (key, _, _) = enable(b.path(), &keys_b, pb, &folder, "correct horse battery", true).unwrap();
        let store_b = Store::open(b.path()).unwrap();
        assert_eq!(sync::config(&store_b).map(|c| c.folder), Some(folder.clone()));
        assert!(sync::run(&store_b, &folders::Dir::new(&folder).unwrap(), &key).is_ok());
        disable(&store_b, &keys_b).unwrap();
        assert!(sync::config(&store_b).is_none());
        assert!(keys_b.0.lock().unwrap().is_empty());
    }
}
