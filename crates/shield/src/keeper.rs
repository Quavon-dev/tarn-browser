// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a shell's worker keeps of the filter bundles while its engine compiles them (threat model
//! S20). A newer bundle waits on disk beside the installed one until every group is compiled, so a
//! quit in between downloads nothing again; with nothing installed it counts at once.

use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::bundle::VerifiedBundle;
use crate::cache::{self, Refused, State, Stored};
use crate::groups::{GROUPS, YOUTUBE_GROUP};
use crate::update::{Status, Update, due, floor};

/// What the engine said of a group it was handed.
#[derive(Debug)]
pub enum Answer {
    /// Its pages use the group's lists, this many.
    Attached(usize),
    Refused(String),
    /// It no longer has the lists `State::compiled` names; they were handed over without a source.
    Lost,
    /// The request went away unanswered, as at a quit.
    Dropped,
}

/// What the shell is to do next.
pub enum Step<R> {
    Ready(R),
    /// There is no usable bundle: pages load with the built-in rules.
    Missing,
    /// Each group with the key of the lists the engine is to keep.
    Keep(Vec<(&'static str, String)>),
}

/// A newer bundle whose groups still compile.
struct Pending {
    update: Update,
    compiled: BTreeMap<String, Stored>,
    refused: BTreeMap<String, Refused>,
    /// The engine refused a group the installed bundle has.
    worse: bool,
    dropped: bool,
}

pub struct Keeper {
    dir: PathBuf,
    public_key: [u8; 32],
    pub state: State,
    /// `State::refused` as the last run left it.
    before: BTreeMap<String, Refused>,
    pub status: Status,
    pending: Option<Pending>,
    /// Groups handed over that have no answer yet.
    waiting: usize,
    /// The bundle is to be handed over again.
    again: bool,
    /// A bundle an earlier run left waiting has not been looked for.
    resume: bool,
    tidy: bool,
}

impl Keeper {
    pub fn new(dir: PathBuf, public_key: [u8; 32], updates: bool) -> Keeper {
        let state = cache::load_state(&dir);
        let mut status = Status { updates, ..Status::default() };
        status.awaits([YOUTUBE_GROUP]);
        Keeper { dir, public_key, before: state.refused.clone(), state, status, pending: None, waiting: 0, again: true, resume: true, tidy: false }
    }

    /// Hands over the bundle in use once more.
    pub fn reload(&mut self) {
        self.again = true;
    }

    /// One round of the worker: the bundle in use, then a newer one, then what is no longer needed.
    /// False once `tell` is.
    pub fn turn<R>(
        &mut self,
        now: u64,
        download: impl FnOnce(&State, bool) -> Result<Option<Update>, String>,
        prepare: impl Fn(&VerifiedBundle, &State) -> R,
        mut tell: impl FnMut(Step<R>) -> bool,
    ) -> bool {
        if let Some(bundle) = self.read(now, &prepare)
            && !tell(bundle.map_or(Step::Missing, Step::Ready))
        {
            return false;
        }
        if let Some(bundle) = self.next(now, download, &prepare)
            && !tell(Step::Ready(bundle))
        {
            return false;
        }
        self.tidy().is_none_or(|keys| tell(Step::Keep(keys)))
    }

    /// Hands the bundle to `prepare` if that is due: the newer one that still compiles, else the
    /// installed one, verified again. `Some(None)` if there is none.
    fn read<R>(&mut self, now: u64, prepare: impl FnOnce(&VerifiedBundle, &State) -> R) -> Option<Option<R>> {
        if !std::mem::take(&mut self.again) {
            return None;
        }
        if let Some(pending) = &self.pending {
            self.waiting += GROUPS.len();
            self.status.awaits(GROUPS);
            return Some(Some(prepare(&pending.update.bundle, &self.state)));
        }
        let read = || cache::read(&self.dir, &self.public_key).ok();
        let Some(bundle) = read().or_else(|| {
            cache::read_waiting(&self.dir, &self.public_key, floor(&self.state, false), now).ok()?;
            cache::promote(&self.dir).ok()?;
            read()
        }) else {
            return Some(None);
        };
        self.state.version = self.state.version.max(Some(bundle.version));
        self.status.installed(&bundle);
        self.waiting += GROUPS.len();
        self.status.awaits(GROUPS);
        Some(Some(prepare(&bundle, &self.state)))
    }

    /// Hands over a newer bundle once every group has its answer: the one an earlier run left
    /// waiting, else a download when the daily check is due.
    fn next<R>(
        &mut self,
        now: u64,
        download: impl FnOnce(&State, bool) -> Result<Option<Update>, String>,
        prepare: impl FnOnce(&VerifiedBundle, &State) -> R,
    ) -> Option<R> {
        if self.public_key == [0; 32] || self.waiting > 0 || self.again || self.pending.is_some() {
            return None;
        }
        let installed = self.status.installed.is_some();
        let left = std::mem::take(&mut self.resume).then(|| cache::read_waiting(&self.dir, &self.public_key, floor(&self.state, installed), now));
        let (update, written) = if let Some(Ok(update)) = left {
            (update, Ok(()))
        } else {
            if !due(self.status.updates, &self.state, now) {
                return None;
            }
            // Without any lists a quit while they arrive asks again at the next start.
            if installed {
                self.state.checked = now;
                self.save();
            }
            let got = download(&self.state, installed);
            self.state.checked = now;
            self.save();
            match got {
                Ok(Some(update)) => {
                    let written = cache::write_waiting(&self.dir, &update);
                    (update, written)
                }
                other => {
                    self.status.checked(other.map(|_| ()));
                    return None;
                }
            }
        };
        if installed {
            if let Err(e) = written {
                self.status.error = Some(e.to_string());
                return None;
            }
        } else {
            self.status.error = written.and_then(|()| cache::promote(&self.dir)).err().map(|e| e.to_string());
            self.state.version = Some(update.bundle.version);
            self.status.installed(&update.bundle);
            self.save();
        }
        self.waiting += GROUPS.len();
        self.status.awaits(GROUPS);
        let ready = prepare(&update.bundle, &self.state);
        self.pending = installed.then(|| Pending { update, compiled: BTreeMap::new(), refused: BTreeMap::new(), worse: false, dropped: false });
        Some(ready)
    }

    /// A group is noted as compiled only here, once the engine has its lists.
    pub fn answered(&mut self, group: &str, key: String, answer: Answer) {
        match &answer {
            Answer::Attached(_) => self.status.settled(group, Ok(())),
            Answer::Refused(e) => self.status.settled(group, Err(e.clone())),
            Answer::Dropped => self.status.settled(group, Err("no answer from the engine".into())),
            Answer::Lost => {}
        }
        if group == YOUTUBE_GROUP {
            return;
        }
        self.waiting = self.waiting.saturating_sub(1);
        match (answer, &mut self.pending) {
            (Answer::Lost, _) => {
                self.state.compiled.remove(group);
                self.again = true;
            }
            (Answer::Attached(chunks), Some(pending)) => drop(pending.compiled.insert(group.to_owned(), Stored { fingerprint: key, chunks })),
            (Answer::Attached(chunks), None) => {
                self.state.refused.remove(group);
                self.state.compiled.insert(group.to_owned(), Stored { fingerprint: key, chunks });
                self.save();
            }
            (Answer::Refused(_), pending) => {
                let starts = 1 + self.before.get(group).filter(|r| r.fingerprint == key).map_or(0, |r| r.starts);
                let refused = Refused { fingerprint: key, starts };
                if let Some(pending) = pending {
                    pending.worse |= self.state.compiled.contains_key(group);
                    pending.refused.insert(group.to_owned(), refused);
                } else {
                    self.state.refused.insert(group.to_owned(), refused);
                    self.save();
                }
            }
            (Answer::Dropped, pending) => {
                if let Some(pending) = pending {
                    pending.dropped = true;
                }
            }
        }
        if self.waiting == 0 && !self.again {
            self.settle();
        }
    }

    fn settle(&mut self) {
        let Some(Pending { update, compiled, refused, worse, dropped }) = self.pending.take() else {
            self.tidy = true;
            return;
        };
        self.tidy = !dropped;
        if dropped {
            return;
        }
        if worse {
            cache::drop_waiting(&self.dir);
            return;
        }
        let stored = cache::promote(&self.dir).map_err(|e| e.to_string());
        if stored.is_ok() {
            self.state.version = Some(update.bundle.version);
            self.state.compiled.extend(compiled);
            self.state.refused = refused;
            self.status.installed(&update.bundle);
            self.save();
        }
        self.status.checked(stored);
    }

    /// Each group with the key of the lists to keep, once lists of other bundles are not needed.
    fn tidy(&mut self) -> Option<Vec<(&'static str, String)>> {
        (self.pending.is_none() && std::mem::take(&mut self.tidy))
            .then(|| GROUPS.into_iter().filter_map(|group| Some((group, self.state.compiled.get(group)?.fingerprint.clone()))).collect())
    }

    fn save(&self) {
        cache::save_state(&self.dir, &self.state).ok();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bundle::{FORMAT, Kind, ListEntry, Manifest, VerifiedList, sha256_hex};
    use crate::groups::Inputs;
    use ed25519_dalek::{Signer, SigningKey};
    use std::path::Path;

    const NOW: u64 = 100 * 86_400;
    const DAY: u64 = 86_400;

    fn signer() -> SigningKey {
        SigningKey::from_bytes(&[5; 32])
    }

    fn update(version: u64) -> Update {
        let data = format!("||ads{version}.example^\n").into_bytes();
        let list = VerifiedList { name: "ads.txt".into(), category: "ads".into(), kind: Kind::Filters, count: 1, data: data.clone() };
        let entry =
            ListEntry { name: "ads.txt".into(), sha256: sha256_hex(&data), size: data.len() as u64, category: "ads".into(), kind: Kind::Filters, count: 1 };
        let manifest = serde_json::to_vec(&Manifest { format: FORMAT, version, created: format!("bundle {version}"), lists: vec![entry] }).unwrap();
        let signature = signer().sign(&manifest).to_bytes().to_vec();
        Update { manifest, signature, bundle: VerifiedBundle { version, created: format!("bundle {version}"), lists: vec![list] } }
    }

    fn start(dir: &Path) -> Keeper {
        Keeper::new(dir.to_owned(), signer().verifying_key().to_bytes(), true)
    }

    type Handed = Vec<(&'static str, String, bool)>;

    /// The bundle's version, and each group with its key and whether it comes with a source.
    fn prepare(bundle: &VerifiedBundle, state: &State) -> (u64, Handed) {
        let inputs = Inputs::new(bundle);
        let groups = GROUPS.map(|group| {
            let key = inputs.key(group);
            let kept = state.compiled.get(group).is_some_and(|s| s.fingerprint == key);
            (group, key, !kept)
        });
        (bundle.version, groups.into())
    }

    fn quiet(_: &State, _: bool) -> Result<Option<Update>, String> {
        panic!("nothing is asked for")
    }

    fn attach(k: &mut Keeper, groups: &[(&'static str, String, bool)]) {
        groups.iter().for_each(|(group, key, _)| k.answered(group, key.clone(), Answer::Attached(1)));
    }

    /// A folder with version `NOW - DAY` installed and compiled, checked a day ago.
    fn installed(dir: &Path) -> Keeper {
        let mut k = start(dir);
        assert!(k.read(NOW, prepare).unwrap().is_none());
        let (_, groups) = k.next(NOW - DAY, |_, _| Ok(Some(update(NOW - DAY))), prepare).unwrap();
        attach(&mut k, &groups);
        start(dir)
    }

    #[test]
    fn a_first_bundle_counts_at_once_and_a_quit_asks_for_nothing_again() {
        let dir = tempfile::tempdir().unwrap();
        let mut k = start(dir.path());
        assert!(k.read(NOW, prepare).unwrap().is_none());
        let (_, groups) = k.next(NOW, |_, installed| Ok((!installed).then(|| update(NOW))), prepare).unwrap();
        attach(&mut k, &groups[..2]);
        let mut k = start(dir.path());
        let (version, again) = k.read(NOW, prepare).unwrap().unwrap();
        assert_eq!(version, NOW);
        assert_eq!(again.iter().map(|g| g.2).collect::<Vec<_>>(), [false, false, true, true, true], "only what is compiled is noted");
        attach(&mut k, &again);
        assert!(k.next(NOW + 1, quiet, prepare).is_none());
    }

    #[test]
    fn a_refused_group_leaves_the_others_and_is_known_at_the_next_start() {
        let dir = tempfile::tempdir().unwrap();
        let mut k = start(dir.path());
        k.read(NOW, prepare);
        let (_, groups) = k.next(NOW, |_, _| Ok(Some(update(NOW))), prepare).unwrap();
        attach(&mut k, &groups[1..]);
        k.answered("ads", groups[0].1.clone(), Answer::Refused("bad".into()));
        assert_eq!(k.status.missing_rules().count(), 0, "the YouTube rules have no answer yet");
        k.answered(YOUTUBE_GROUP, String::new(), Answer::Attached(1));
        assert_eq!(k.status.missing_rules().collect::<Vec<_>>(), ["ads"]);
        let mut k = start(dir.path());
        assert!(!k.state.given_up("ads", &groups[0].1), "it may have been a full disk");
        let (_, again) = k.read(NOW, prepare).unwrap().unwrap();
        assert_eq!(again.iter().filter(|g| g.2).map(|g| g.0).collect::<Vec<_>>(), ["ads"]);
        attach(&mut k, &again);
        k.answered(YOUTUBE_GROUP, String::new(), Answer::Dropped);
        assert_eq!(k.status.missing_rules().collect::<Vec<_>>(), [YOUTUBE_GROUP]);
        assert!(k.state.refused.is_empty() && cache::load_state(dir.path()).refused.is_empty());
    }

    #[test]
    fn no_check_runs_while_a_group_has_no_answer() {
        let dir = tempfile::tempdir().unwrap();
        let mut k = installed(dir.path());
        let (_, groups) = k.read(NOW, prepare).unwrap().unwrap();
        assert!(groups.iter().all(|g| !g.2));
        attach(&mut k, &groups[1..]);
        assert!(k.next(NOW, quiet, prepare).is_none());
        k.answered("ads", groups[0].1.clone(), Answer::Lost);
        assert!(k.next(NOW, quiet, prepare).is_none());
        let (_, again) = k.read(NOW, prepare).unwrap().unwrap();
        assert_eq!(again.iter().filter(|g| g.2).map(|g| g.0).collect::<Vec<_>>(), ["ads"]);
        assert!(k.next(NOW, quiet, prepare).is_none());
        attach(&mut k, &again);
        assert_eq!(k.next(NOW, |_, _| Ok(Some(update(NOW))), prepare).unwrap().0, NOW);
    }

    #[test]
    fn a_newer_bundle_replaces_the_installed_one_only_when_complete_and_is_resumed_from_disk() {
        let dir = tempfile::tempdir().unwrap();
        let mut k = installed(dir.path());
        let (_, old) = k.read(NOW, prepare).unwrap().unwrap();
        attach(&mut k, &old);
        assert_eq!(k.tidy().unwrap()[0], ("ads", old[0].1.clone()));
        let (_, new) = k.next(NOW, |_, _| Ok(Some(update(NOW))), prepare).unwrap();
        attach(&mut k, &new[..4]);
        assert!(k.tidy().is_none(), "the installed bundle still needs its lists");

        let mut k = start(dir.path());
        let (version, groups) = k.read(NOW, prepare).unwrap().unwrap();
        assert_eq!(version, NOW - DAY);
        assert!(groups.iter().all(|g| !g.2), "its lists are all there");
        attach(&mut k, &groups);
        let (version, new) = k.next(NOW + 1, quiet, prepare).unwrap();
        assert_eq!((version, k.status.version), (NOW, Some(NOW - DAY)));
        assert!(k.tidy().is_none(), "nor does what the newer one already has go");
        attach(&mut k, &new);
        assert_eq!((k.status.version, k.tidy().unwrap()[0].1.as_str()), (Some(NOW), new[0].1.as_str()));

        let mut k = start(dir.path());
        assert_eq!(k.read(NOW, prepare).unwrap().unwrap().0, NOW);
        attach(&mut k, &new);
        assert!(k.next(NOW + 2, quiet, prepare).is_none(), "nothing is left waiting");
    }

    #[test]
    fn a_newer_bundle_with_a_refused_group_is_given_up_and_one_cut_off_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let mut k = installed(dir.path());
        let (_, old) = k.read(NOW, prepare).unwrap().unwrap();
        attach(&mut k, &old);
        let (_, new) = k.next(NOW, |_, _| Ok(Some(update(NOW))), prepare).unwrap();
        attach(&mut k, &new[1..]);
        k.answered("ads", new[0].1.clone(), Answer::Dropped);
        assert!(k.next(NOW + 1, quiet, prepare).is_none(), "not again in this run");

        let mut k = start(dir.path());
        k.read(NOW, prepare);
        attach(&mut k, &old);
        let (_, new) = k.next(NOW + 1, quiet, prepare).unwrap();
        attach(&mut k, &new[1..]);
        k.answered("ads", new[0].1.clone(), Answer::Refused("bad".into()));
        assert_eq!((k.status.version, k.status.error.as_deref()), (Some(NOW - DAY), Some("ads: bad")));
        assert_eq!(k.tidy().unwrap()[0].1, old[0].1);

        let mut k = start(dir.path());
        let (version, groups) = k.read(NOW, prepare).unwrap().unwrap();
        assert!(version == NOW - DAY && groups.iter().all(|g| !g.2));
        attach(&mut k, &groups);
        assert!(k.next(NOW + 2, quiet, prepare).is_none(), "neither tried nor asked for before the next check");
    }

    #[test]
    fn a_waiting_bundle_passes_the_checks_of_a_download() {
        let dir = tempfile::tempdir().unwrap();
        let key = signer().verifying_key().to_bytes();
        let read = |last, now| cache::read_waiting(dir.path(), &key, last, now);
        cache::write_waiting(dir.path(), &update(NOW)).unwrap();
        assert_eq!(read(Some(NOW - 1), NOW).unwrap().bundle.version, NOW);
        assert!(read(Some(NOW), NOW).is_err(), "not newer than the installed one");
        assert!(read(None, NOW + cache::MAX_AGE_SECS + 1).is_err(), "too old");
        assert!(cache::read_waiting(dir.path(), &[7; 32], None, NOW).is_err(), "another key");
        std::fs::write(dir.path().join("bundle.next/ads.txt"), b"||ads1.example^\n").unwrap();
        assert!(read(None, NOW).is_err(), "changed on disk");
    }

    /// Hands `groups` back attached, but for "ads", which is refused.
    fn refuse_ads(k: &mut Keeper, groups: &Handed) {
        attach(k, &groups[1..]);
        k.answered("ads", groups[0].1.clone(), Answer::Refused("bad".into()));
    }

    #[test]
    fn pages_stop_waiting_for_a_group_refused_at_two_starts_in_a_row() {
        let dir = tempfile::tempdir().unwrap();
        let mut k = start(dir.path());
        k.read(NOW, prepare);
        let (_, groups) = k.next(NOW, |_, _| Ok(Some(update(NOW))), prepare).unwrap();
        refuse_ads(&mut k, &groups);
        k.reload();
        let (_, groups) = k.read(NOW, prepare).unwrap().unwrap();
        refuse_ads(&mut k, &groups);
        for (starts, given_up) in [(1, false), (2, true)] {
            let mut k = start(dir.path());
            assert_eq!((k.state.refused["ads"].starts, k.state.given_up("ads", &groups[0].1)), (starts, given_up));
            assert!(!k.state.given_up("ads", "other rules"));
            k.read(NOW, prepare);
            refuse_ads(&mut k, &groups);
        }
        let mut k = start(dir.path());
        k.read(NOW, prepare);
        attach(&mut k, &groups);
        assert!(!start(dir.path()).state.given_up("ads", &groups[0].1), "it works again");
    }

    #[test]
    fn a_group_the_installed_bundle_lacks_too_holds_no_newer_one_back() {
        let dir = tempfile::tempdir().unwrap();
        let mut k = start(dir.path());
        k.read(NOW, prepare);
        let (_, groups) = k.next(NOW - DAY, |_, _| Ok(Some(update(NOW - DAY))), prepare).unwrap();
        refuse_ads(&mut k, &groups);
        let mut k = start(dir.path());
        let (_, groups) = k.read(NOW, prepare).unwrap().unwrap();
        refuse_ads(&mut k, &groups);
        let (_, new) = k.next(NOW, |_, _| Ok(Some(update(NOW))), prepare).unwrap();
        refuse_ads(&mut k, &new);
        assert_eq!(k.status.version, Some(NOW));
        let mut k = start(dir.path());
        let (version, again) = k.read(NOW, prepare).unwrap().unwrap();
        assert_eq!((version, k.state.refused["ads"].starts), (NOW, 1));
        assert_eq!(again.iter().filter(|g| g.2).map(|g| g.0).collect::<Vec<_>>(), ["ads"]);
    }

    #[test]
    fn a_waiting_bundle_is_not_written_again_and_serves_where_the_installed_one_is_gone() {
        let dir = tempfile::tempdir().unwrap();
        let groups = installed(dir.path()).read(NOW, prepare).unwrap().unwrap().1;
        cache::write_waiting(dir.path(), &update(NOW)).unwrap();
        std::fs::write(dir.path().join("bundle.new"), b"in the way").unwrap();
        let mut k = start(dir.path());
        k.read(NOW, prepare);
        attach(&mut k, &groups);
        assert_eq!(k.next(NOW, quiet, prepare).unwrap().0, NOW, "it is complete on disk");
        std::fs::remove_dir_all(dir.path().join("bundle")).unwrap();
        assert_eq!(start(dir.path()).read(NOW, prepare).unwrap().unwrap().0, NOW);
    }

    #[test]
    fn a_check_cut_off_by_a_quit_counts_once_there_are_lists() {
        let dir = tempfile::tempdir().unwrap();
        let checked = || cache::load_state(dir.path()).checked;
        let mut k = start(dir.path());
        k.read(NOW, prepare);
        let first = |_: &State, _: bool| {
            assert_eq!(checked(), 0);
            Ok(Some(update(NOW - DAY)))
        };
        let (_, groups) = k.next(NOW - DAY, first, prepare).unwrap();
        attach(&mut k, &groups);
        let again = |_: &State, _: bool| {
            assert_eq!(checked(), NOW);
            Ok(None)
        };
        assert!(k.next(NOW, again, prepare).is_none());
    }

    #[test]
    fn answers_under_way_are_always_of_the_bundle_in_hand() {
        let dir = tempfile::tempdir().unwrap();
        let mut k = installed(dir.path());
        let (_, old) = k.read(NOW, prepare).unwrap().unwrap();
        k.reload();
        assert_eq!(k.read(NOW, prepare).unwrap().unwrap().1, old);
        attach(&mut k, &old);
        assert!(k.next(NOW, quiet, prepare).is_none() && k.tidy().is_none(), "one answer of each is missing");
        attach(&mut k, &old);
        let (_, new) = k.next(NOW, |_, _| Ok(Some(update(NOW))), prepare).unwrap();
        k.answered("ads", new[0].1.clone(), Answer::Lost);
        let (version, again) = k.read(NOW, prepare).unwrap().unwrap();
        assert_eq!((version, &again[1..]), (NOW, &new[1..]));
        attach(&mut k, &new[1..]);
        assert_eq!(k.status.version, Some(NOW - DAY), "the second answers are missing");
        attach(&mut k, &again);
        assert_eq!(k.status.version, Some(NOW));
    }

    #[test]
    fn a_turn_hands_over_the_waiting_bundle_before_it_clears_away() {
        let dir = tempfile::tempdir().unwrap();
        let turn = |k: &mut Keeper| {
            let mut told = Vec::new();
            assert!(k.turn(NOW, quiet, prepare, |step| {
                told.push(step);
                true
            }));
            told
        };
        let mut k = installed(dir.path());
        k.status.updates = false;
        cache::write_waiting(dir.path(), &update(NOW)).unwrap();
        let [Step::Ready((version, old))] = &turn(&mut k)[..] else { panic!("the installed bundle alone") };
        assert_eq!(*version, NOW - DAY);
        attach(&mut k, old);
        let [Step::Ready((version, new))] = &turn(&mut k)[..] else { panic!("the waiting one, and nothing is cleared") };
        assert_eq!(*version, NOW);
        attach(&mut k, new);
        let [Step::Keep(keys)] = &turn(&mut k)[..] else { panic!("now the older lists go") };
        assert_eq!(keys[0], ("ads", new[0].1.clone()));
        assert!(turn(&mut k).is_empty());

        let empty = tempfile::tempdir().unwrap();
        let mut k = Keeper::new(empty.path().to_owned(), signer().verifying_key().to_bytes(), false);
        assert!(matches!(turn(&mut k)[..], [Step::Missing]));
        k.reload();
        assert!(!k.turn(NOW, quiet, prepare, |_| false));
    }
}
