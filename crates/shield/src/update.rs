// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::bundle::{self, BundleError, FILTER_BUNDLE_URL, Kind, MANIFEST, MAX_MANIFEST_BYTES, Manifest, SIGNATURE, VerifiedBundle};
use crate::cache::{self, State};
use crate::groups::{YOUTUBE_GROUP, public_key};

pub const SETTING: &str = "filter_updates";
pub const UPDATE_INTERVAL: u64 = 86_400;
/// Settings warns once the installed lists were signed longer ago than this.
pub const OUT_OF_DATE: u64 = 14 * 86_400;
pub const TICK_SECS: u64 = 600;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Status {
    pub updates: bool,
    /// `created` of the installed bundle.
    pub installed: Option<String>,
    /// `version` of the installed bundle, its signing time.
    pub version: Option<u64>,
    pub error: Option<String>,
    /// Rules or domains per category, as counted when the bundle was prepared.
    pub counts: BTreeMap<String, u64>,
    /// The rule-list groups pages go without, with the reason. One whose older lists stay in place
    /// is not missing.
    pub missing: BTreeMap<String, String>,
    pub working: BTreeSet<String>,
    /// Groups handed over whose lists still compile.
    pub waiting: BTreeSet<String>,
}

impl Status {
    pub fn out_of_date(&self) -> bool {
        self.version.is_some_and(|v| v.saturating_add(OUT_OF_DATE) < now())
    }

    pub fn installed(&mut self, bundle: &VerifiedBundle) {
        self.counts = counts(bundle);
        self.installed = Some(bundle.created.clone());
        self.version = Some(bundle.version);
    }

    pub fn checked(&mut self, result: Result<(), String>) {
        match result {
            Ok(()) if self.installed.is_some() => self.error = None,
            Ok(()) => {}
            Err(e) => self.error = Some(e),
        }
    }

    /// Holds back `missing_rules` until each of `groups` is `settled`.
    pub fn awaits<'a>(&mut self, groups: impl IntoIterator<Item = &'a str>) {
        self.waiting.extend(groups.into_iter().map(str::to_owned));
    }

    /// The one call for a client whose engine compiled the lists of `group`, or could not.
    pub fn settled(&mut self, group: &str, result: Result<(), String>) {
        self.waiting.remove(group);
        match result {
            Ok(()) => {
                self.missing.remove(group);
                self.working.insert(group.to_owned());
            }
            Err(e) if self.working.contains(group) => self.error = Some(format!("{group}: {e}")),
            Err(e) => drop(self.missing.insert(group.to_owned(), e)),
        }
    }

    /// The groups pages go without, once every group has its answer.
    pub fn missing_rules(&self) -> impl Iterator<Item = &str> {
        self.missing.keys().filter(|_| self.waiting.is_empty()).map(String::as_str)
    }

    /// The installed filter lists, their age and the last update error, in one line.
    pub fn summary(&self) -> String {
        if !configured() {
            return "Not set up in this build".to_owned();
        }
        let installed =
            self.installed.as_deref().map_or("No lists installed yet.".to_owned(), |c| format!("Lists from {} installed.", c.get(..10).unwrap_or(c)));
        let failed = self.error.as_ref().map(|e| format!(" Last update failed: {e}.")).unwrap_or_default();
        let stale = if self.out_of_date() { " Blocking lists are out of date." } else { "" };
        let missing: String = self.missing.iter().map(|(group, e)| format!(" {} could not be prepared: {e}.", list_name(group))).collect();
        format!("{installed}{stale}{missing}{failed}")
    }
}

fn list_name(group: &str) -> &'static str {
    match group {
        "ads" => "The ad list",
        "cosmetic" => "The list that hides ads",
        "trackers" => "The tracker list",
        "malware" => "The list of dangerous sites",
        YOUTUBE_GROUP => "The YouTube ad list",
        _ => "The cookie banner list",
    }
}

pub fn configured() -> bool {
    public_key() != [0; 32] && (FILTER_BUNDLE_URL.starts_with("https://") || cfg!(debug_assertions))
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

pub fn due(updates: bool, state: &State, now: u64) -> bool {
    updates && now.saturating_sub(state.checked) >= UPDATE_INTERVAL
}

/// With nothing installed the published copy of the floor version is accepted again, so a lost
/// cache can be repaired; older versions stay refused.
pub fn floor(state: &State, installed: bool) -> Option<u64> {
    if installed { state.version } else { state.version.map(|v| v.saturating_sub(1)) }
}

pub fn describe(e: &BundleError) -> String {
    match e {
        BundleError::NoPublicKey => "no signing key in this build".into(),
        BundleError::BadSignature => "signature check failed".into(),
        BundleError::Rollback { .. } => "offered lists are older than the installed ones".into(),
        BundleError::Stale(_) => "offered lists are out of date".into(),
        BundleError::Missing(name) => format!("{name} could not be downloaded"),
        other => format!("invalid bundle ({other:?})"),
    }
}

pub fn counts(bundle: &VerifiedBundle) -> BTreeMap<String, u64> {
    let mut counts = BTreeMap::new();
    for list in bundle.lists.iter().filter(|l| matches!(l.kind, Kind::Filters | Kind::Set)) {
        *counts.entry(list.category.clone()).or_default() += list.count;
    }
    counts
}

pub struct Update {
    pub manifest: Vec<u8>,
    pub signature: Vec<u8>,
    pub bundle: VerifiedBundle,
}

/// `Ok(None)` when the published bundle is the installed one. The unsigned manifest is read first
/// only to skip a download that would be refused; list files are fetched after the signature checks
/// out, all of them, so the download does not reveal which categories are switched on.
pub fn download(
    get: impl Fn(&str, u64) -> Result<Vec<u8>, String>,
    base: &str,
    public_key: &[u8; 32],
    last: Option<u64>,
    now: u64,
) -> Result<Option<Update>, String> {
    let manifest = get(&format!("{base}{MANIFEST}"), MAX_MANIFEST_BYTES as u64)?;
    if let Ok(unsigned) = serde_json::from_slice::<Manifest>(&manifest) {
        if Some(unsigned.version) == last {
            return Ok(None);
        }
        cache::check_age(unsigned.version, now).map_err(|e| describe(&e))?;
    }
    let signature = get(&format!("{base}{SIGNATURE}"), 64)?;
    let failure = RefCell::new(None);
    let fetch = |name: &str, size: u64| get(&format!("{base}{name}"), size.saturating_add(1)).map_err(|e| *failure.borrow_mut() = Some(e)).ok();
    let bundle = match bundle::verify(&manifest, &signature, &fetch, public_key, last) {
        Err(BundleError::Rollback { version, last }) if version == last => return Ok(None),
        Err(e @ BundleError::Missing(_)) => return Err(failure.take().unwrap_or_else(|| describe(&e))),
        result => result.map_err(|e| describe(&e))?,
    };
    cache::check_age(bundle.version, now).map_err(|e| describe(&e))?;
    Ok(Some(Update { manifest, signature, bundle }))
}

/// What a client does at each step of `load`, `check` and `keep_checking`. A client whose
/// `prepare` can stage lists makes them take effect only in `commit`; one that applies them in
/// `prepare` cannot take them back in `discard`.
pub trait Steps {
    type Staged;
    fn updates(&self) -> bool;
    fn installed(&self) -> bool;
    fn blocking<T: Send + 'static>(&self, work: impl FnOnce() -> Result<T, String> + Send + 'static) -> impl Future<Output = Result<T, String>>;
    fn download(&self, last: Option<u64>) -> impl Future<Output = Result<Option<Update>, String>>;
    /// Stages every group of `bundle` that prepares, and the first error.
    fn prepare(&self, bundle: Arc<VerifiedBundle>, state: &State) -> impl Future<Output = (Self::Staged, Result<(), String>)>;
    fn commit(&self, staged: Self::Staged, state: &mut State);
    fn discard(&self);
    fn install(&self, bundle: Arc<VerifiedBundle>) -> impl Future<Output = Result<(), String>>;
    fn checked(&self, result: Result<(), String>);
    fn tick(&self) -> impl Future<Output = ()>;
}

/// Installs the cached bundle, verified again; groups that fail to prepare are left out.
pub async fn load<S: Steps>(steps: &S, dir: &Path, state: &mut State) -> Result<(), String> {
    let read = dir.to_owned();
    let bundle = Arc::new(steps.blocking(move || cache::read(&read, &public_key()).map_err(|e| describe(&e))).await?);
    state.version = state.version.max(Some(bundle.version));
    let (staged, prepared) = steps.prepare(bundle.clone(), state).await;
    steps.commit(staged, state);
    state.created.clone_from(&bundle.created);
    steps.install(bundle).await?;
    prepared
}

/// Downloads a newer bundle; it takes effect only once every group prepared and the cache holds
/// it. A failure before then keeps the installed lists and the version floor; once they take
/// effect, the floor is their version.
pub async fn check<S: Steps>(steps: &S, dir: &Path, state: &mut State) -> Result<(), String> {
    let Some(Update { manifest, signature, bundle }) = steps.download(floor(state, steps.installed())).await? else { return Ok(()) };
    let bundle = Arc::new(bundle);
    let (staged, prepared) = steps.prepare(bundle.clone(), state).await;
    let written = match prepared {
        Ok(()) => {
            let (dir, written) = (dir.to_owned(), bundle.clone());
            steps.blocking(move || cache::write(&dir, &manifest, &signature, &written).map_err(|e| e.to_string())).await
        }
        Err(e) => Err(e),
    };
    if let Err(e) = written {
        drop(staged);
        steps.discard();
        return Err(e);
    }
    state.version = Some(bundle.version);
    steps.commit(staged, state);
    let created = bundle.created.clone();
    steps.install(bundle).await?;
    state.created = created;
    Ok(())
}

pub async fn keep_checking<S: Steps>(steps: &S, dir: &Path, state: &mut State) {
    loop {
        if due(steps.updates(), state, now()) {
            state.checked = now();
            let result = check(steps, dir, state).await;
            steps.checked(result);
            cache::save_state(dir, state).ok();
        }
        steps.tick().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bundle::{FORMAT, ListEntry, VerifiedList, sha256_hex};
    use ed25519_dalek::{Signer, SigningKey};

    const BASE: &str = "https://lists.test/";
    const NOW: u64 = 100 * 86_400;
    const ADS: &[u8] = b"||ads.example^\n";
    const ADULT: &[u8] = b"adult.example\n";

    fn signed(version: u64) -> (Vec<u8>, Vec<u8>, [u8; 32]) {
        let key = SigningKey::from_bytes(&[9; 32]);
        let entry = |name: &str, category: &str, kind, data: &[u8]| ListEntry {
            name: name.into(),
            sha256: sha256_hex(data),
            size: data.len() as u64,
            category: category.into(),
            kind,
            count: 1,
        };
        let manifest = serde_json::to_vec(&Manifest {
            format: FORMAT,
            version,
            created: "2026-11-17T00:00:00Z".into(),
            lists: vec![entry("ads.txt", "ads", Kind::Filters, ADS), entry("adult.txt", "adult", Kind::Domains, ADULT)],
        })
        .unwrap();
        let signature = key.sign(&manifest).to_bytes().to_vec();
        (manifest, signature, key.verifying_key().to_bytes())
    }

    struct Server {
        files: BTreeMap<String, Vec<u8>>,
        asked: RefCell<Vec<String>>,
    }

    impl Server {
        fn new(version: u64) -> (Server, [u8; 32]) {
            let (manifest, signature, key) = signed(version);
            let files = BTreeMap::from([
                (format!("{BASE}{MANIFEST}"), manifest),
                (format!("{BASE}{SIGNATURE}"), signature),
                (format!("{BASE}ads.txt"), ADS.to_vec()),
                (format!("{BASE}adult.txt"), ADULT.to_vec()),
            ]);
            (Server { files, asked: RefCell::default() }, key)
        }

        fn get(&self, url: &str, max: u64) -> Result<Vec<u8>, String> {
            self.asked.borrow_mut().push(url.trim_start_matches(BASE).to_owned());
            let data = self.files.get(url).cloned().ok_or_else(|| format!("{url} answered 404"))?;
            if data.len() as u64 > max { Err("too large".into()) } else { Ok(data) }
        }

        fn run(&self, key: &[u8; 32], last: Option<u64>) -> Result<Option<Update>, String> {
            download(|url, max| self.get(url, max), BASE, key, last, NOW)
        }

        fn asked(&self) -> Vec<String> {
            self.asked.borrow().clone()
        }
    }

    #[test]
    fn a_new_bundle_is_verified_and_every_list_is_fetched_after_the_signature() {
        let (server, key) = Server::new(NOW - 60);
        let update = server.run(&key, Some(NOW - 86_400)).unwrap().unwrap();
        assert_eq!(update.bundle.version, NOW - 60);
        assert_eq!(update.bundle.lists.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), ["ads.txt", "adult.txt"]);
        assert_eq!(server.asked(), [MANIFEST, SIGNATURE, "ads.txt", "adult.txt"]);
        assert_eq!(update.manifest, server.files[&format!("{BASE}{MANIFEST}")]);
    }

    #[test]
    fn the_installed_version_downloads_only_the_manifest() {
        let (server, key) = Server::new(NOW - 60);
        assert!(server.run(&key, Some(NOW - 60)).unwrap().is_none());
        assert_eq!(server.asked(), [MANIFEST]);
    }

    #[test]
    fn a_wrong_key_or_tampered_list_is_refused() {
        let (server, _) = Server::new(NOW - 60);
        assert_eq!(server.run(&SigningKey::from_bytes(&[3; 32]).verifying_key().to_bytes(), None).err().unwrap(), "signature check failed");
        assert_eq!(server.asked(), [MANIFEST, SIGNATURE]);
        let (mut server, key) = Server::new(NOW - 60);
        server.files.insert(format!("{BASE}ads.txt"), b"@@||ads.example^\n".to_vec());
        assert!(server.run(&key, None).is_err());
    }

    #[test]
    fn old_rolled_back_and_missing_bundles_are_refused() {
        let (server, key) = Server::new(NOW - cache::MAX_AGE_SECS - 1);
        assert_eq!(server.run(&key, None).err().unwrap(), "offered lists are out of date");
        assert_eq!(server.asked(), [MANIFEST]);
        let (server, key) = Server::new(NOW - 60);
        assert_eq!(server.run(&key, Some(NOW)).err().unwrap(), "offered lists are older than the installed ones");
        let (mut server, key) = Server::new(NOW - 60);
        server.files.remove(&format!("{BASE}adult.txt"));
        assert_eq!(server.run(&key, None).err().unwrap(), format!("{BASE}adult.txt answered 404"));
        let (server, _) = Server::new(NOW - 60);
        assert_eq!(server.run(&[0; 32], None).err().unwrap(), "no signing key in this build");
        assert_eq!(server.asked(), [MANIFEST, SIGNATURE]);
    }

    #[test]
    fn checks_are_due_once_a_day_while_switched_on() {
        let state = State { checked: NOW - UPDATE_INTERVAL, ..State::default() };
        assert!(due(true, &state, NOW));
        assert!(!due(false, &state, NOW));
        assert!(!due(true, &state, NOW - 1));
        assert!(due(true, &State::default(), NOW));
    }

    #[test]
    fn a_lost_cache_accepts_the_floor_version_again() {
        let state = State { version: Some(5), ..State::default() };
        assert_eq!(floor(&state, true), Some(5));
        assert_eq!(floor(&state, false), Some(4));
        assert_eq!(floor(&State::default(), false), None);
    }

    fn list(category: &str, kind: Kind) -> VerifiedList {
        VerifiedList { name: format!("{category}.x"), category: category.into(), kind, count: 2, data: Vec::new() }
    }

    #[test]
    fn counts_add_up_filters_and_sets_per_category() {
        let bundle = VerifiedBundle {
            version: 1,
            created: String::new(),
            lists: vec![
                list("ads", Kind::Filters),
                list("trackers", Kind::Filters),
                list("annoyances", Kind::Filters),
                list("malware", Kind::Domains),
                list("malware", Kind::Set),
                list("adult", Kind::Set),
                list("later", Kind::Set),
            ],
        };
        assert_eq!(
            counts(&bundle),
            BTreeMap::from([
                ("ads".into(), 2),
                ("adult".into(), 2),
                ("annoyances".into(), 2),
                ("later".into(), 2),
                ("malware".into(), 2),
                ("trackers".into(), 2)
            ])
        );
    }

    #[test]
    fn status_tracks_installs_errors_and_age() {
        let status = |age: u64| Status { version: Some(now() - age), ..Status::default() };
        assert!(!Status::default().out_of_date());
        assert!(!status(OUT_OF_DATE - 60).out_of_date());
        assert!(status(OUT_OF_DATE + 60).out_of_date());
        let mut s = Status::default();
        s.checked(Err("offline".into()));
        assert_eq!(s.error.as_deref(), Some("offline"));
        s.checked(Ok(()));
        assert_eq!(s.error.as_deref(), Some("offline"));
        s.installed(&VerifiedBundle { version: now(), created: "2026-11-17T08:00:00Z".into(), lists: vec![list("ads", Kind::Filters)] });
        s.checked(Ok(()));
        assert_eq!(s.error, None);
        assert_eq!(s.counts.get("ads"), Some(&2));
        if configured() {
            assert_eq!(s.summary(), "Lists from 2026-11-17 installed.");
            s.error = Some("offline".into());
            s.version = Some(now() - OUT_OF_DATE - 60);
            assert_eq!(s.summary(), "Lists from 2026-11-17 installed. Blocking lists are out of date. Last update failed: offline.");
        }
    }

    #[test]
    fn a_list_that_could_not_be_prepared_is_named_until_it_works() {
        let mut s = Status::default();
        s.installed(&VerifiedBundle { version: now(), created: "2026-11-17T08:00:00Z".into(), lists: vec![list("ads", Kind::Filters)] });
        s.awaits(["ads", "trackers"]);
        s.settled("trackers", Err("refused".into()));
        assert_eq!(s.missing_rules().count(), 0, "the ad list has no answer yet");
        s.settled("ads", Ok(()));
        assert_eq!(s.missing_rules().collect::<Vec<_>>(), ["trackers"]);
        s.checked(Ok(()));
        s.settled("ads", Err("refused".into()));
        assert_eq!(s.missing_rules().collect::<Vec<_>>(), ["trackers"], "the older ad list still works");
        assert_eq!(s.error.as_deref(), Some("ads: refused"));
        s.checked(Ok(()));
        if configured() {
            assert_eq!(s.summary(), "Lists from 2026-11-17 installed. The tracker list could not be prepared: refused.");
        }
        s.settled("trackers", Ok(()));
        assert_eq!(s.missing_rules().count(), 0);
        if configured() {
            assert_eq!(s.summary(), "Lists from 2026-11-17 installed.");
        }
    }

    struct Client {
        update: RefCell<Option<Update>>,
        fail: Option<&'static str>,
        log: RefCell<Vec<String>>,
    }

    impl Client {
        fn new(version: u64, fail: Option<&'static str>) -> Client {
            let lists = vec![list("ads", Kind::Filters)];
            let bundle = VerifiedBundle { version, created: "2026-11-30T00:00:00Z".into(), lists };
            Client { update: RefCell::new(Some(Update { manifest: b"{}".to_vec(), signature: vec![0; 64], bundle })), fail, log: RefCell::default() }
        }

        fn note(&self, step: &str) {
            self.log.borrow_mut().push(step.to_owned());
        }
    }

    impl Steps for Client {
        type Staged = u64;

        fn updates(&self) -> bool {
            true
        }

        fn installed(&self) -> bool {
            true
        }

        async fn blocking<T: Send + 'static>(&self, work: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
            work()
        }

        async fn download(&self, _: Option<u64>) -> Result<Option<Update>, String> {
            Ok(self.update.take())
        }

        async fn prepare(&self, bundle: Arc<VerifiedBundle>, _: &State) -> (u64, Result<(), String>) {
            self.note("prepare");
            (bundle.version, if self.fail == Some("prepare") { Err("ads: did not compile".into()) } else { Ok(()) })
        }

        fn commit(&self, staged: u64, _: &mut State) {
            self.note(&format!("commit {staged}"));
        }

        fn discard(&self) {
            self.note("discard");
        }

        async fn install(&self, bundle: Arc<VerifiedBundle>) -> Result<(), String> {
            self.note(&format!("install {}", bundle.version));
            if self.fail == Some("install") { Err("the main loop is gone".into()) } else { Ok(()) }
        }

        fn checked(&self, _: Result<(), String>) {}

        async fn tick(&self) {}
    }

    fn run<T>(future: impl Future<Output = T>) -> T {
        let mut future = std::pin::pin!(future);
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        loop {
            if let std::task::Poll::Ready(value) = future.as_mut().poll(&mut cx) {
                return value;
            }
        }
    }

    #[test]
    fn a_checked_bundle_takes_effect_only_after_it_is_cached() {
        let dir = tempfile::tempdir().unwrap();
        let client = Client::new(7, None);
        let mut state = State { version: Some(5), ..State::default() };
        run(check(&client, dir.path(), &mut state)).unwrap();
        assert_eq!(*client.log.borrow(), ["prepare", "commit 7", "install 7"]);
        assert_eq!((state.version, state.created.as_str()), (Some(7), "2026-11-30T00:00:00Z"));
        assert!(dir.path().join("bundle").join("ads.x").exists());
    }

    #[test]
    fn a_failed_prepare_or_cache_write_keeps_the_installed_lists_and_floor() {
        let dir = tempfile::tempdir().unwrap();
        let client = Client::new(7, Some("prepare"));
        let mut state = State { version: Some(5), ..State::default() };
        assert_eq!(run(check(&client, dir.path(), &mut state)).unwrap_err(), "ads: did not compile");
        assert_eq!(*client.log.borrow(), ["prepare", "discard"]);
        assert_eq!(state.version, Some(5));
        assert!(!dir.path().join("bundle").exists(), "nothing is cached");

        let blocked = dir.path().join("not a directory");
        std::fs::write(&blocked, b"").unwrap();
        let client = Client::new(7, None);
        assert!(run(check(&client, &blocked, &mut state)).is_err());
        assert_eq!(*client.log.borrow(), ["prepare", "discard"], "a bundle that was not cached never goes live");
        assert_eq!(state.version, Some(5));
    }

    #[test]
    fn a_failed_install_reports_the_error_and_raises_the_floor_to_the_committed_lists() {
        let dir = tempfile::tempdir().unwrap();
        let (live, older) = (NOW - 60, NOW - 120);
        let client = Client::new(live, Some("install"));
        let mut state = State { version: Some(NOW - 86_400), ..State::default() };
        assert_eq!(run(check(&client, dir.path(), &mut state)).unwrap_err(), "the main loop is gone");
        assert_eq!(*client.log.borrow(), ["prepare".to_owned(), format!("commit {live}"), format!("install {live}")]);
        assert_eq!((state.version, state.created.as_str()), (Some(live), ""));
        let (server, key) = Server::new(older);
        assert_eq!(server.run(&key, floor(&state, true)).err().unwrap(), "offered lists are older than the installed ones");
    }

    #[test]
    fn the_installed_bundle_or_a_missing_cache_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let client = Client::new(7, None);
        client.update.take();
        let mut state = State { version: Some(5), ..State::default() };
        run(check(&client, dir.path(), &mut state)).unwrap();
        assert!(run(load(&client, dir.path(), &mut state)).is_err());
        assert!(client.log.borrow().is_empty());
        assert_eq!(state.version, Some(5));
    }
}
