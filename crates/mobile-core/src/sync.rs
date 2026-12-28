// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Sync through a folder the user picks (threat model S19): its key, its rounds and the folder
//! picked in Settings. The key stays in the platform's secret store and in memory; no shell sees it.

use std::io;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use ai::Secrets;
use ai::secrets::SERVICE;
use browser_core::sync::{self, Config, Report, SyncDir, SyncKey};
use store::{Id, Store};

use crate::clock::Change;
use crate::data::Platform;
use crate::device::Device;
use crate::shell::Shell;

const MISSING_KEY: &str = "The sync key is missing from this device. Turn sync off and join again.";
const BUSY: &str = "Sync is running. Try again once it ends.";

#[derive(Default)]
pub struct Syncing {
    pub running: bool,
    /// Start New or Join is making the key and turning sync on.
    enabling: bool,
    /// The synced folder's name.
    pub name: Option<String>,
    pub error: Option<String>,
    key: Option<Arc<SyncKey>>,
    /// The folder picked in Settings but not synced yet and its name; its grant goes with the page.
    picked: Option<(String, String)>,
    /// How many places show the settings of sync.
    panes: usize,
    last_run: Option<Instant>,
    seen: i64,
}

impl Syncing {
    pub fn picked(&self) -> Option<&str> {
        self.picked.as_ref().map(|(_, name)| name.as_str())
    }
}

fn unreachable(e: io::Error) -> String {
    sync::Error::Io(e).to_string()
}

impl<D: Platform> Shell<D> {
    /// Once at launch: loads the key when sync is on, then syncs. A private space's process never syncs.
    pub fn start_sync(&mut self) {
        if D::private_process() {
            return;
        }
        let Some((config, account)) = sync::config(&self.core.disk).and_then(|c| Some((c, sync::key_account(&self.core.disk).ok()?))) else { return };
        self.background(move || {
            let key = D::Device::secrets().get(SERVICE, &account).ok().flatten().and_then(|hex| SyncKey::import(&hex).ok());
            let name = D::Device::open_folder(&config.folder).and_then(|folder| D::Device::folder_name(&folder)).ok();
            move |s: &mut Shell<D>| {
                s.sync.name = name;
                match key {
                    Some(key) => s.sync.key = Some(Arc::new(key)),
                    None => s.sync.error = Some(MISSING_KEY.into()),
                }
                s.sync_now().max(Change::Screen)
            }
        });
    }

    /// One sync round on a store connection and a thread of its own.
    pub fn sync_now(&mut self) -> Change {
        let Some(config) = sync::config(&self.core.disk) else { return self.forget_sync_key() };
        if self.sync.running {
            return Change::Nothing;
        }
        let Some(key) = self.sync.key.clone() else { return Change::Nothing };
        let before = self.core.disk.sync_revision().unwrap_or_default();
        let dir = self.dir.clone();
        self.sync.running = true;
        self.background(move || {
            let round = || {
                let store = Store::open(&dir).map_err(|e| e.to_string())?;
                let folder = D::Device::open_folder(&config.folder).map_err(unreachable)?;
                sync::run(&store, &folder, &key).map_err(|e| e.to_string())
            };
            let report = round();
            let seen = report.as_ref().map_or(before, |r| r.revision);
            move |s: &mut Shell<D>| s.sync_round_ended(&config, report, seen)
        });
        Change::Screen
    }

    /// Syncs on coming to the front, then whenever a round is due.
    pub(crate) fn sync_tick(&mut self, came_to_front: bool) -> Change {
        if came_to_front {
            return self.sync_now();
        }
        if self.sync.key.is_none() || self.sync.running {
            return Change::Nothing;
        }
        let Ok(revision) = self.core.disk.sync_revision() else { return Change::Nothing };
        if sync::due(self.sync.last_run, (0, self.sync.seen), (0, revision)) { self.sync_now() } else { Change::Nothing }
    }

    /// Deletes the key once sync went off without Turn Off, as when its profile is deleted or reset.
    fn forget_sync_key(&mut self) -> Change {
        let Some(account) = sync::stale_key(&self.core.disk, self.sync.key.is_some()) else { return Change::Nothing };
        self.reset_sync();
        self.sync.error = delete_key(D::Device::secrets(), &account).err();
        Change::Screen
    }

    fn reset_sync(&mut self) {
        let Syncing { running, picked, panes, .. } = std::mem::take(&mut self.sync);
        self.sync = Syncing { running, picked, panes, ..Syncing::default() };
    }

    /// What a round applied reaches the shell, and its outcome shows unless sync was turned off or
    /// moved while it ran.
    fn sync_round_ended(&mut self, round: &Config, report: Result<Report, String>, seen: i64) -> Change {
        self.sync.running = false;
        self.sync.last_run = Some(Instant::now());
        self.sync.seen = seen;
        if sync::config(&self.core.disk).as_ref() == Some(round) {
            self.sync.error = match &report {
                Ok(r) if r.refused > 0 => Some(format!("{} sync file(s) could not be opened or were older than before, and were left out.", r.refused)),
                Ok(_) => None,
                Err(e) => Some(e.clone()),
            };
        }
        let report = report.unwrap_or_default();
        if !report.changed && !report.levels {
            return Change::Screen;
        }
        self.synced(report.changed, report.levels.then_some(round.profile));
        Change::Data
    }

    /// The settings of sync are on screen, or no longer; a folder picked and not used goes with the last of them.
    pub fn show_sync(&mut self, shown: bool) {
        self.sync.panes = if shown { self.sync.panes + 1 } else { self.sync.panes.saturating_sub(1) };
        if self.sync.panes == 0
            && let Some((grant, _)) = self.sync.picked.take()
        {
            D::Device::release_folder(&grant);
        }
    }

    /// Whether another folder may be picked now, or why not.
    pub fn may_pick_sync_folder(&self) -> Result<(), String> {
        if self.sync.enabling { Err(BUSY.into()) } else { Ok(()) }
    }

    /// Keeps the folder the user picked, in place of the one before, whose grant is given up.
    pub fn pick_sync_folder(&mut self, grant: String) -> Result<(), String> {
        let named = D::Device::open_folder(&grant).and_then(|folder| D::Device::folder_name(&folder)).map_err(unreachable);
        let named = self.may_pick_sync_folder().and(named);
        match named {
            Ok(name) => {
                self.keep_picked(grant, name);
                Ok(())
            }
            Err(why) => {
                self.release_folder(&grant);
                Err(why)
            }
        }
    }

    fn keep_picked(&mut self, grant: String, name: String) {
        let dropped = if self.sync.panes == 0 { Some(grant) } else { self.sync.picked.replace((grant.clone(), name)).map(|p| p.0).filter(|g| *g != grant) };
        if let Some(dropped) = dropped {
            self.release_folder(&dropped);
        }
    }

    /// Gives up the grant to a folder, unless sync uses or is about to use it.
    pub fn release_folder(&self, grant: &str) {
        let picked = self.sync.picked.as_ref().is_some_and(|(g, _)| g == grant);
        if !picked && !self.sync.enabling && !sync::config(&self.core.disk).is_some_and(|c| c.folder == grant) {
            D::Device::release_folder(grant);
        }
    }

    /// Starts a new set in the picked folder, or joins (`join`) the one another device made there,
    /// for the profile shown. The passphrase is used for the key and kept nowhere.
    pub fn turn_sync_on(&mut self, passphrase: String, again: &str, join: bool) -> Result<(), String> {
        if self.sync.enabling || self.sync.running {
            return Err(BUSY.into());
        }
        let profile = self.sync_profile().ok_or("A private space does not sync.")?;
        if self.sync.picked.is_none() {
            return Err("Choose a folder first.".into());
        }
        let problem = if join { passphrase.is_empty().then_some("Type the sync set's passphrase.") } else { sync::passphrase_problem(&passphrase, again) };
        if let Some(problem) = problem {
            return Err(problem.into());
        }
        let Some((grant, name)) = self.sync.picked.take() else { return Ok(()) };
        (self.sync.running, self.sync.enabling, self.sync.error) = (true, true, None);
        let dir = self.dir.clone();
        self.background(move || {
            let work = || {
                let folder = D::Device::open_folder(&grant).map_err(unreachable)?;
                enable(&dir, D::Device::secrets(), &folder, profile, &grant, &passphrase, join)
            };
            let outcome = work();
            move |s: &mut Shell<D>| {
                (s.sync.running, s.sync.enabling) = (false, false);
                match outcome {
                    Ok((key, report)) => {
                        s.sync.key = Some(Arc::new(key));
                        s.sync.name = Some(name);
                        let seen = report.revision;
                        s.sync_round_ended(&Config { profile, folder: grant }, Ok(report), seen).max(Change::Data)
                    }
                    Err(why) => {
                        s.sync.error = Some(why);
                        s.keep_picked(grant, name);
                        Change::Screen
                    }
                }
            }
        });
        Ok(())
    }

    /// What syncs; nothing until turning sync on has ended.
    pub fn syncing(&self) -> Option<Config> {
        sync::config(&self.core.disk).filter(|_| !self.sync.enabling)
    }

    /// The profile whose spaces would sync: the one shown, unless it is private.
    pub fn sync_profile(&self) -> Option<Id> {
        if D::private_process() {
            return None;
        }
        let space = self.model.current_space().filter(|s| !s.private)?;
        self.core.disk.profile(space.space.profile_id).ok().filter(|p| !p.is_private).map(|p| p.id)
    }

    /// Turns sync off: local data stays, the key is deleted and the folder's grant given up.
    pub fn turn_sync_off(&mut self) -> Result<(), String> {
        if self.sync.enabling {
            return Err(BUSY.into());
        }
        let folder = sync::config(&self.core.disk).map(|c| c.folder);
        let outcome = disable(&self.core.disk, D::Device::secrets());
        self.reset_sync();
        if let Some(folder) = folder {
            self.release_folder(&folder);
        }
        outcome
    }
}

fn delete_key(secrets: &dyn Secrets, account: &str) -> Result<(), String> {
    secrets.delete(SERVICE, account).map_err(|e| format!("The key could not be deleted: {e}"))
}

/// Makes a new set's key from `passphrase`, or the key of the set already in `folder`, keeps it in
/// `secrets` and turns sync on for `profile`. Runs Argon2id: never on the shell's thread.
fn enable(
    dir: &Path,
    secrets: &dyn Secrets,
    folder: &dyn SyncDir,
    profile: Id,
    grant: &str,
    passphrase: &str,
    join: bool,
) -> Result<(SyncKey, Report), String> {
    let store = Store::open(dir).map_err(|e| e.to_string())?;
    let account = sync::key_account(&store).map_err(|e| e.to_string())?;
    let key = if join { sync::join_key(&store, folder, passphrase) } else { sync::new_key(passphrase) }.map_err(|e| e.to_string())?;
    secrets.set(SERVICE, &account, &key.export()).map_err(|e| format!("The key could not be stored: {e}"))?;
    match sync::enable(&store, folder, profile, grant, &key) {
        Ok(report) => Ok((key, report)),
        Err(e) => {
            secrets.delete(SERVICE, &account).ok();
            sync::disable(&store).ok();
            Err(e.to_string())
        }
    }
}

fn disable(store: &Store, secrets: &dyn Secrets) -> Result<(), String> {
    let account = sync::key_account(store).map_err(|e| e.to_string())?;
    sync::disable(store).map_err(|e| e.to_string())?;
    delete_key(secrets, &account)
}

#[cfg(test)]
mod tests {
    use browser_core::sync::FsDir;

    use super::*;
    use crate::device::Kept;

    fn profile(dir: &Path) -> Id {
        let store = Store::open(dir).unwrap();
        store.create_first_profile("Personal", &uuid::Uuid::new_v4().to_string(), "Home", &browser_core::onboarding::FRESH).unwrap();
        store.profiles().unwrap()[0].id
    }

    #[test]
    fn two_devices_join_one_set_and_turning_off_deletes_the_key() {
        let (a, b, shared) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (folder, grant) = (FsDir(shared.path().into()), shared.path().to_string_lossy().into_owned());
        let (keys_a, keys_b) = (Kept::default(), Kept::default());
        let (pa, pb) = (profile(a.path()), profile(b.path()));
        let turn_on = |dir: &Path, keys: &Kept, profile, passphrase, join| enable(dir, keys, &folder, profile, &grant, passphrase, join);
        assert!(turn_on(a.path(), &keys_a, pa, "correct horse battery", true).err().is_some_and(|e| e.contains("no sync files")));
        turn_on(a.path(), &keys_a, pa, "correct horse battery", false).unwrap();
        assert_eq!(keys_a.0.lock().unwrap().len(), 1);
        assert!(turn_on(b.path(), &keys_b, pb, "wrong horse battery", true).is_err());
        assert!(keys_b.0.lock().unwrap().is_empty(), "a refused join keeps no key");
        assert!(sync::config(&Store::open(b.path()).unwrap()).is_none());
        let (key, _) = turn_on(b.path(), &keys_b, pb, "correct horse battery", true).unwrap();
        let store_b = Store::open(b.path()).unwrap();
        assert_eq!(sync::config(&store_b).map(|c| c.folder), Some(grant.clone()));
        assert!(sync::run(&store_b, &folder, &key).is_ok());
        disable(&store_b, &keys_b).unwrap();
        assert!(sync::config(&store_b).is_none());
        assert!(keys_b.0.lock().unwrap().is_empty());
    }
}
