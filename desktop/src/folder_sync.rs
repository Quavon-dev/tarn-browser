// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Sync through a folder the user picks (`browser_core::sync`, threat model S19): one profile, off
//! until turned on. Tarn connects to nobody; rounds read and write files on a thread of their own.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::Instant;

use ai::secrets::{SERVICE, Secrets};
use browser_core::sync::{self, FsDir, Report, SyncKey};
use browser_core::text::bounded_title;
use rune::{El, FileDialogOptions, TextEdit, Tx, row, text, text_input};
use store::{Id, Store};

use crate::design::{Palette, radius, size, space, text as type_};
use crate::library::view::pill;
use crate::menus::{Entry, Item, open};
use crate::own::Keyring;
use crate::settings::{group, setting_row, value_row};
use crate::state::State;

type Seen = (u64, i64);

enum Answer {
    Key(Option<SyncKey>),
    Stamp(u64),
    Ran(Result<Report, String>, Seen),
    On(Result<(SyncKey, Seen, Report), String>),
}

#[derive(Default)]
pub struct Sync {
    key: Option<Arc<SyncKey>>,
    running: bool,
    stamping: bool,
    error: Option<String>,
    last: Option<Instant>,
    checked: Option<Instant>,
    seen: Seen,
    answers: Vec<Receiver<Answer>>,
    folder: Option<PathBuf>,
    passphrase: TextEdit,
    confirmation: TextEdit,
}

fn data_dir() -> PathBuf {
    crate::own::data_dir().unwrap_or_else(std::env::temp_dir)
}

/// Makes the key, keeps it in the system's secret store and joins or starts the set.
fn turn_on(profile: Id, folder: PathBuf, passphrase: &str, join: bool) -> Result<(SyncKey, Seen, Report), String> {
    let shown = |e: sync::Error| e.to_string();
    std::fs::create_dir_all(&folder).map_err(|e| format!("The folder could not be created: {e}"))?;
    let store = Store::open(&data_dir()).map_err(|e| e.to_string())?;
    let dir = FsDir(folder.clone());
    let account = sync::key_account(&store).map_err(shown)?;
    let key = if join { sync::join_key(&store, &dir, passphrase) } else { sync::new_key(passphrase) }.map_err(shown)?;
    Keyring.set(SERVICE, &account, &key.export()).map_err(|e| format!("The key could not be stored: {e}"))?;
    match sync::enable(&store, &dir, profile, &folder.to_string_lossy(), &key) {
        Ok(report) => Ok((key, (dir.stamp(), report.revision), report)),
        Err(e) => {
            Keyring.delete(SERVICE, &account).ok();
            sync::disable(&store).ok();
            Err(e.to_string())
        }
    }
}

impl State {
    fn sync_work(&mut self, work: impl FnOnce() -> Answer + Send + 'static) {
        let (send, answer) = channel();
        let wake = self.engine.waker.clone();
        self.folder_sync.answers.push(answer);
        std::thread::spawn(move || {
            send.send(work()).ok();
            if let Some(wake) = wake {
                wake();
            }
        });
    }

    /// Loads the key at launch when sync is on.
    pub fn start_sync(&mut self) {
        if let (Some(_), Ok(account)) = (sync::config(&self.core.disk), sync::key_account(&self.core.disk)) {
            self.sync_work(move || Answer::Key(Keyring.get(SERVICE, &account).ok().flatten().and_then(|hex| SyncKey::import(&hex).ok())));
        }
    }

    pub fn sync_now(&mut self) {
        let (Some(config), Some(key)) = (sync::config(&self.core.disk), self.folder_sync.key.clone()) else {
            return self.open_settings(crate::state::Section::Sync);
        };
        if std::mem::replace(&mut self.folder_sync.running, true) {
            return;
        }
        let before = self.core.disk.sync_revision().unwrap_or_default();
        self.sync_work(move || {
            let dir = FsDir(PathBuf::from(config.folder));
            let stamp = dir.stamp();
            let report = Store::open(&data_dir()).map_err(|e| e.to_string()).and_then(|store| sync::run(&store, &dir, &key).map_err(|e| e.to_string()));
            let revision = report.as_ref().map_or(before, |r| r.revision);
            Answer::Ran(report, (stamp, revision))
        });
    }

    /// Runs a round soon after the folder or the profile changed, and takes what the threads found.
    pub fn poll_sync(&mut self) -> bool {
        let mut answers = Vec::new();
        self.folder_sync.answers.retain(|a| match a.try_recv() {
            Ok(answer) => {
                answers.push(answer);
                false
            }
            Err(e) => e == std::sync::mpsc::TryRecvError::Empty,
        });
        let any = answers.iter().any(|a| !matches!(a, Answer::Stamp(_)));
        answers.into_iter().for_each(|a| self.sync_answer(a));
        if self.folder_sync.checked.is_none_or(|at| at.elapsed() >= sync::CHECK_EVERY) {
            self.folder_sync.checked = Some(Instant::now());
            self.forget_stale_key();
            let state = &self.folder_sync;
            if let Some(config) = sync::config(&self.core.disk).filter(|_| !state.running && !state.stamping && state.key.is_some()) {
                self.folder_sync.stamping = true;
                self.sync_work(move || Answer::Stamp(FsDir(PathBuf::from(config.folder)).stamp()));
            }
        }
        any
    }

    fn sync_answer(&mut self, answer: Answer) {
        match answer {
            Answer::Key(Some(key)) => {
                self.folder_sync.key = Some(Arc::new(key));
                self.sync_now();
            }
            Answer::Key(None) => self.folder_sync.error = Some("The sync key is missing from this computer. Turn sync off and join again.".into()),
            Answer::Stamp(stamp) => {
                self.folder_sync.stamping = false;
                let revision = self.core.disk.sync_revision().unwrap_or_default();
                if sync::config(&self.core.disk).is_some() && sync::due(self.folder_sync.last, self.folder_sync.seen, (stamp, revision)) {
                    self.sync_now();
                }
            }
            Answer::Ran(report, seen) => self.synced(report, seen),
            Answer::On(Ok((key, seen, report))) => {
                self.folder_sync.key = Some(Arc::new(key));
                self.synced(Ok(report), seen);
            }
            Answer::On(Err(e)) => (self.folder_sync.running, self.folder_sync.error) = (false, Some(e)),
        }
    }

    fn synced(&mut self, report: Result<Report, String>, seen: Seen) {
        let state = &mut self.folder_sync;
        (state.running, state.last, state.seen) = (false, Some(Instant::now()), seen);
        state.error = match &report {
            Ok(r) if r.refused > 0 => Some(format!("{} sync file(s) could not be opened or were older than before, and were left out.", r.refused)),
            Ok(_) => None,
            Err(e) => Some(e.clone()),
        };
        let report = report.unwrap_or_default();
        if report.changed {
            self.each_window(|s| {
                s.model.reload_spaces(&s.core);
                s.model.reload_space(&s.core);
                s.sync();
            });
            self.settle_stores();
        }
        if let Some(config) = sync::config(&self.core.disk).filter(|_| report.levels) {
            self.core.refresh_levels(config.profile);
            crate::web::resync_shield(&self.core);
            self.drop_pages_of((false, config.profile));
        }
    }

    fn turn_sync_on(&mut self, profile: Id, join: bool) {
        let state = &mut self.folder_sync;
        if state.running {
            return;
        }
        let Some(folder) = state.folder.clone() else {
            state.error = Some("Choose a folder first.".into());
            return;
        };
        let passphrase = state.passphrase.text.clone();
        let problem = if join {
            passphrase.is_empty().then_some("Type the sync set's passphrase.")
        } else {
            sync::passphrase_problem(&passphrase, &state.confirmation.text)
        };
        if let Some(problem) = problem {
            state.error = Some(problem.to_owned());
            return;
        }
        (state.passphrase, state.confirmation) = (TextEdit::new(""), TextEdit::new(""));
        (state.running, state.error) = (true, None);
        self.sync_work(move || Answer::On(turn_on(profile, folder, &passphrase, join)));
    }

    fn turn_sync_off(&mut self) {
        let account = sync::key_account(&self.core.disk);
        let off = sync::disable(&self.core.disk)
            .and(account)
            .map_err(|e| e.to_string())
            .and_then(|account| Keyring.delete(SERVICE, &account).map_err(|e| format!("The key could not be deleted: {e}")));
        self.folder_sync = Sync { error: off.err(), ..Sync::default() };
    }

    /// Deletes the key once sync went off by itself, as when its profile is deleted.
    fn forget_stale_key(&mut self) {
        if let Some(account) = sync::stale_key(&self.core.disk, self.folder_sync.key.is_some()) {
            let error = Keyring.delete(SERVICE, &account).err().map(|e| format!("The key could not be deleted: {e}"));
            self.folder_sync = Sync { error, ..Sync::default() };
        }
    }
}

const OFF: &str = "Everything synced so far stays on this computer, and the key is deleted from it. Other devices keep syncing with each other.";

fn ask_off(s: &mut State, tx: &mut Tx) {
    let entries = vec![
        Entry::Header("Turn off sync?".into()),
        crate::menus::more::words(OFF.into()),
        Entry::Item(Item::new("off", "Turn Off").destructive()),
        Entry::Item(Item::new("cancel", "Cancel")),
    ];
    open(s, tx, "sync-off", rune::Side::Bottom, rune::Align::End, 300.0, entries, |s, picked, _| {
        if picked == "off" {
            s.turn_sync_off();
        }
    });
}

/// Settings › Sync, for the profile of the space in front.
pub fn settings(s: &State, p: &Palette) -> Vec<El> {
    let state = &s.folder_sync;
    let note = |words: &str, ink| text(words.to_owned()).font(type_::LABEL.lh(17.0)).color(ink).wrap().px(space::S2);
    let wrong = state.error.as_ref().map(|e| note(e, p.danger).role("status"));
    let about = [("how sync works", sync::ABOUT), ("what never syncs", sync::NEVER)].map(|(about, words)| crate::settings::note(about, words, p));
    if let Some(config) = sync::config(&s.core.disk) {
        let name = s.core.disk.profile(config.profile).map(|p| bounded_title(&p.name)).unwrap_or_default();
        let status = if state.running { "Syncing…".to_owned() } else { sync::status_line(&s.core.disk, browser_core::now()) };
        let ways =
            row().gap(space::S3).child(pill("sync-now", "Sync Now", true, p, |s, _| s.sync_now())).child(pill("sync-off", "Turn Off…", true, p, ask_off));
        let folder = text(config.folder).font(type_::LABEL).color(p.ink_faint).truncate().max_w(320.0);
        let rows = vec![
            value_row("Profile", "", text(name).font(type_::BODY).color(p.ink_faint), p),
            value_row("Folder", "", folder, p),
            setting_row("This device", &status, ways, p),
        ];
        return std::iter::once(group(rows, p)).chain(wrong).chain(about).collect();
    }
    let Some((_, profile)) = s.model.profile().filter(|(private, _)| !private) else {
        return vec![note("A private space does not sync. Open Settings from a space of the profile to sync.", p.ink_muted)];
    };
    let name = s.core.disk.profile(profile).map(|p| bounded_title(&p.name)).unwrap_or_default();
    let field = |edit: &TextEdit, key: &'static str, label: &'static str, of: fn(&mut State) -> &mut TextEdit| {
        let input = text_input(edit, type_::BODY.lh(18.0))
            .key(key)
            .label(label)
            .single_line()
            .secure()
            .grow(1.0)
            .min_w(0.0)
            .color(p.ink)
            .caret_color(p.accent)
            .placeholder(label, p.ink_faint)
            .on_edit(of);
        row().w(260.0).h(size::BUTTON).px(space::S4).radius(radius::CONTROL).fill(p.hover).center_y().child(input)
    };
    let home = std::env::home_dir().unwrap_or_default();
    let mut folders = row().gap(space::S3);
    for (i, (name, path)) in sync::suggested_folders(&home).into_iter().enumerate() {
        let on = state.folder.as_ref() == Some(&path);
        folders = folders.child(pill(format!("sync-folder-{i}"), name, on, p, move |s, _| s.folder_sync.folder = Some(path.clone())));
    }
    folders = folders.child(pill("sync-folder", "Choose…", true, p, |_, tx| {
        tx.open_folder(FileDialogOptions { title: "Sync Here".into(), ..Default::default() }, |s: &mut State, picked, _| {
            if let Some(path) = s.picked_file(picked) {
                s.folder_sync.folder = Some(path);
            }
        });
    }));
    let folder = state.folder.as_ref().map_or_else(|| "No folder chosen".to_owned(), |f| f.display().to_string());
    let start = row().gap(space::S3).child(pill("sync-join", "Join", true, p, move |s, _| s.turn_sync_on(profile, true))).child(pill(
        "sync-new",
        "Start New",
        true,
        p,
        move |s, _| s.turn_sync_on(profile, false),
    ));
    let rows = vec![
        setting_row("Folder", &folder, folders, p),
        setting_row("Passphrase", "", field(&state.passphrase, "sync-passphrase", "Passphrase", |s| &mut s.folder_sync.passphrase), p),
        setting_row("Again, for a new set", "", field(&state.confirmation, "sync-confirmation", "Passphrase again", |s| &mut s.folder_sync.confirmation), p),
        setting_row(
            if state.running { "Making the key…" } else { "Start a new sync set, or join one" },
            "Join a set another device made in this folder with its passphrase. Each device needs a moment to make the key.",
            start,
            p,
        ),
    ];
    let title = text(format!("Sync {name}")).font(type_::STRONG).color(p.ink).px(space::S2);
    [title, group(rows, p)].into_iter().chain(wrong).chain(about).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::tests::fresh;

    #[test]
    fn sync_stays_off_until_a_folder_and_a_long_passphrase_are_given() {
        let mut s = fresh();
        let profile = s.model.profile().unwrap().1;
        assert!(sync::config(&s.core.disk).is_none());
        s.turn_sync_on(profile, false);
        assert_eq!(s.folder_sync.error.as_deref(), Some("Choose a folder first."));
        s.folder_sync.folder = Some(std::env::temp_dir());
        s.folder_sync.passphrase = TextEdit::new("short");
        s.turn_sync_on(profile, false);
        assert!(s.folder_sync.error.as_deref().is_some_and(|e| e.contains("12 characters")));
        assert!(!s.folder_sync.running && s.folder_sync.answers.is_empty(), "nothing was started");
        assert!(!s.poll_sync() && sync::config(&s.core.disk).is_none());
    }
}
