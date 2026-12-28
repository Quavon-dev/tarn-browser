// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Filter-list bundles from GitHub Releases (S20) on iOS and Android, through `shield::update` as
//! on Linux. A thread of its own reads, downloads and prepares them and asks the shell's thread for
//! everything the shell owns.

use std::path::PathBuf;
use std::pin::pin;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::task::{Context, Waker};
use std::time::Duration;

use browser_core::github::Fetch;
use browser_core::site::Sets;
use shield::bundle::{BundleError, FILTER_BUNDLE_URL, VerifiedBundle};
use shield::cache::{self, State, Stored};
use shield::groups::{GROUPS, Inputs, public_key};
use shield::matcher::Matcher;
use shield::update::{self, Steps, Update, configured, now};

use crate::clock::Change;
use crate::data::Platform;
use crate::device::{Device, Transport};
use crate::filters::SetsChange;
use crate::shell::Shell;

const CLOSED: &str = "Tarn is closing";

/// Tells the shell's thread to call `Shell::run_jobs`; called on any thread.
pub type Wake = Arc<dyn Fn() + Send + Sync>;
type Job<D> = Box<dyn FnOnce(&mut Shell<D>) -> Change + Send>;

pub(crate) struct Lists<D: Platform> {
    matcher: Option<Matcher>,
    jobs: Receiver<Job<D>>,
    link: Link<D>,
    /// Dropped with the shell, which ends the thread.
    running: Option<Sender<()>>,
}

impl<D: Platform> Lists<D> {
    pub(crate) fn new() -> Self {
        let (sender, jobs) = channel();
        Lists { matcher: None, jobs, link: Link { jobs: sender, wake: Arc::new(|| {}) }, running: None }
    }

    pub(crate) fn link(&self) -> Link<D> {
        self.link.clone()
    }
}

pub(crate) struct Link<D: Platform> {
    jobs: Sender<Job<D>>,
    wake: Wake,
}

impl<D: Platform> Clone for Link<D> {
    fn clone(&self) -> Self {
        Link { jobs: self.jobs.clone(), wake: self.wake.clone() }
    }
}

impl<D: Platform> Link<D> {
    pub(crate) fn post(&self, job: impl FnOnce(&mut Shell<D>) -> Change + Send + 'static) {
        if self.jobs.send(Box::new(job)).is_ok() {
            (self.wake)();
        }
    }

    /// Waits for the shell's answer; `None` once the shell is gone.
    fn ask<T: Send + 'static>(&self, change: Change, question: impl FnOnce(&mut Shell<D>) -> T + Send + 'static) -> Option<T> {
        let (sender, answer) = channel();
        self.post(move |s| {
            sender.send(question(s)).ok();
            change
        });
        answer.recv().ok()
    }
}

#[derive(Default)]
struct Staged {
    matcher: Option<Matcher>,
    compiled: Vec<(&'static str, Stored)>,
}

struct Worker<D: Platform> {
    link: Link<D>,
    closed: Receiver<()>,
}

impl<D: Platform> update::Steps for Worker<D> {
    type Staged = Staged;

    fn updates(&self) -> bool {
        self.link.ask(Change::Nothing, |s| s.clock.active && s.filters.updates).unwrap_or(false)
    }

    fn installed(&self) -> bool {
        self.link.ask(Change::Nothing, |s| s.filters.installed.is_some()).unwrap_or(true)
    }

    async fn blocking<T: Send + 'static>(&self, work: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
        work()
    }

    async fn download(&self, last: Option<u64>) -> Result<Option<Update>, String> {
        let net = Transport::<D::Device>::default();
        update::download(|url, max| net.get(url, max).map_err(|e| e.describe()), FILTER_BUNDLE_URL, &public_key(), last, now())
    }

    async fn prepare(&self, bundle: Arc<VerifiedBundle>, state: &State) -> (Staged, Result<(), String>) {
        let inputs = Inputs::new(&bundle);
        if !D::Device::RULE_LISTS {
            let matcher = Matcher::new(&Inputs::refs(&inputs.ads), &Inputs::refs(&inputs.trackers), &Inputs::refs(&inputs.annoyances));
            return (Staged { matcher: Some(matcher), compiled: Vec::new() }, Ok(()));
        }
        let mut staged = Staged::default();
        let mut first_error = None;
        for group in GROUPS {
            let key = inputs.key(group);
            let kept = state.compiled.get(group).filter(|k| k.fingerprint == key).map(|k| k.chunks);
            let result = match kept.filter(|&chunks| D::Device::look_up_lists(group, &key, chunks).is_ok()) {
                Some(chunks) => Ok(chunks),
                None => {
                    let chunks = inputs.convert(group);
                    let count = chunks.len();
                    D::Device::compile_lists(group, &key, chunks).map(|()| count)
                }
            };
            match result {
                Ok(chunks) => staged.compiled.push((group, Stored { fingerprint: key, chunks })),
                Err(e) => drop(first_error.get_or_insert(e)),
            }
        }
        (staged, first_error.map_or(Ok(()), Err))
    }

    fn commit(&self, staged: Staged, state: &mut State) {
        state.compiled.extend(staged.compiled.into_iter().map(|(group, compiled)| (group.to_owned(), compiled)));
        self.link.ask(Change::Nothing, |s| {
            if let Some(matcher) = staged.matcher {
                s.lists.matcher = Some(matcher);
            }
            D::Device::commit_lists();
        });
    }

    fn discard(&self) {
        self.link.ask(Change::Nothing, |_| D::Device::discard_lists());
    }

    async fn install(&self, bundle: Arc<VerifiedBundle>) -> Result<(), String> {
        let read = |s: &mut Shell<D>| (s.set_categories(), s.set_switches());
        let (mut wanted, mut switches) = self.link.ask(Change::Nothing, read).ok_or(CLOSED)?;
        loop {
            let sets = Sets::from_bundle(&bundle, &wanted);
            self.link.ask(Change::Nothing, |s| D::Device::install_sets(sets, &s.set_categories())).ok_or(CLOSED)?;
            D::Device::sets_live()?;
            let decoded = wanted.clone();
            let more = self.link.ask(Change::Nothing, move |s| s.sets_to_decode(&decoded, switches).map(|more| (more, s.set_switches())));
            match more.ok_or(CLOSED)? {
                Some((more, now)) => (wanted, switches) = (more, now),
                None => break,
            }
        }
        let installed = self.link.ask(Change::Data, move |s| {
            s.filters_switched();
            s.filters.installed(&bundle);
            *s.core.youtube_script.borrow_mut() = shield::youtube::script(&shield::youtube::config(&bundle));
            if shield::revocations::of(&bundle).is_some_and(|list| browser_core::theme_library::merge_revocations(&s.core.disk, &list)) {
                s.apply_theme();
            }
        });
        installed.ok_or_else(|| CLOSED.to_owned())
    }

    fn checked(&self, result: Result<(), String>) {
        self.link.ask(Change::Data, |s| s.filters.checked(result));
    }

    /// Never ready again once the shell is gone, where `run` stops.
    async fn tick(&self) {
        if self.closed.recv_timeout(Duration::from_secs(update::TICK_SECS)) != Err(RecvTimeoutError::Timeout) {
            std::future::pending::<()>().await;
        }
    }
}

/// Runs `Worker`'s steps, which block their thread and never wait for a waker: one that is pending ends the run.
fn run<T>(steps: impl Future<Output = T>) -> Option<T> {
    match pin!(steps).poll(&mut Context::from_waker(Waker::noop())) {
        std::task::Poll::Ready(done) => Some(done),
        std::task::Poll::Pending => None,
    }
}

async fn keep_lists<D: Platform>(worker: Worker<D>, dir: PathBuf) {
    let mut state = cache::load_state(&dir);
    let loaded = update::load(&worker, &dir, &mut state).await;
    cache::save_state(&dir, &state).ok();
    let error = loaded.err().filter(|_| state.version.is_some());
    worker.link.ask(Change::Data, |s| s.filters_loaded(error));
    update::keep_checking(&worker, &dir, &mut state).await;
}

/// Loads what the process that keeps `dir` installed, and again once that is newer; writes nothing there.
async fn follow_lists<D: Platform>(worker: Worker<D>, dir: PathBuf) {
    let mut state = cache::load_state(&dir);
    loop {
        let mut loaded = update::load(&worker, &dir, &mut state).await;
        if loaded.is_err() {
            // The other process may have been replacing the bundle.
            loaded = update::load(&worker, &dir, &mut state).await;
        }
        let error = loaded.err().filter(|_| state.version.is_some());
        worker.link.ask(Change::Data, |s| s.filters_loaded(error));
        while cache::load_state(&dir).version <= state.version {
            worker.tick().await;
        }
    }
}

impl<D: Platform> Shell<D> {
    /// Loads the installed filter lists and keeps them up to date until the shell is gone.
    pub fn start_filters(&mut self, wake: Wake) {
        self.lists.link.wake = wake;
        if !configured() {
            return;
        }
        let (running, closed) = channel();
        self.lists.running = Some(running);
        let (worker, dir) = (Worker { link: self.lists.link.clone(), closed }, self.filters_dir.clone());
        if let Err(e) = std::thread::Builder::new()
            .name("filter lists".into())
            .spawn(move || if D::private_process() { run(follow_lists(worker, dir)) } else { run(keep_lists(worker, dir)) })
        {
            self.filters_loaded(Some(e.to_string()));
        }
    }

    /// Carries out what the shell's threads asked for since the last call.
    pub fn run_jobs(&mut self) -> Change {
        let mut change = Change::Nothing;
        while let Ok(job) = self.lists.jobs.try_recv() {
            change = change.max(job(self));
        }
        change
    }

    /// Runs `work` on a thread of its own; `run_jobs` then takes in what it leaves to do here.
    pub(crate) fn off_thread<J: FnOnce(&mut Shell<D>) + Send + 'static>(&self, work: impl FnOnce() -> J + Send + 'static) {
        self.background(move || {
            let job = work();
            move |s: &mut Shell<D>| {
                job(s);
                Change::Screen
            }
        });
    }

    /// `off_thread` for work whose end says what it changed.
    pub(crate) fn background<J: FnOnce(&mut Shell<D>) -> Change + Send + 'static>(&self, work: impl FnOnce() -> J + Send + 'static) {
        let link = self.lists.link.clone();
        std::thread::spawn(move || link.post(work()));
    }

    /// Android's matcher keeps only the switched-on groups; iOS views follow their `lists` prop.
    pub fn filters_switched(&self) {
        let on = |key| self.filter_switch(key);
        let (ads, trackers, annoyances) = (on("block_ads"), on("block_trackers"), on("block_annoyances"));
        D::Device::install_matcher(self.lists.matcher.as_ref().map(|m| m.only(ads, trackers, annoyances)));
    }

    /// A domain-set switch changed: what is off goes at once; what is on is read from the cache and
    /// installed for the categories still on when the read ends.
    pub fn sets_switched(&mut self, change: SetsChange) {
        D::Device::install_sets(Sets::default(), &change.keep);
        if !change.read || !configured() {
            return;
        }
        let (dir, link) = (self.filters_dir.clone(), self.lists.link.clone());
        let read = move || {
            let read = || cache::read(&dir, &public_key()).map(|b| (b.version, Sets::from_bundle(&b, &change.keep)));
            let read = read().or_else(|_| read());
            link.post(move |s| match read {
                Ok((version, sets)) => {
                    if let Some(keep) = s.cached_sets_keep(version) {
                        D::Device::install_sets(sets, &keep);
                    }
                    Change::Nothing
                }
                Err(BundleError::Missing(_)) => Change::Nothing,
                Err(e) => {
                    s.sets_unread(&update::describe(&e));
                    Change::Data
                }
            });
        };
        if let Err(e) = std::thread::Builder::new().name("domain sets".into()).spawn(read) {
            self.sets_unread(&e.to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use shield::Category;
    use shield::bundle::{Kind, VerifiedList};

    use super::*;
    use crate::data::Memory;
    use crate::device::lists::{KEPT, MATCHER};

    fn bundle() -> Arc<VerifiedBundle> {
        let list =
            |name: &str, category: &str, kind, data: &[u8]| VerifiedList { name: name.into(), category: category.into(), kind, count: 1, data: data.to_vec() };
        let lists = vec![list("ads.txt", "ads", Kind::Filters, b"||ads.test^\n"), list("trackers.txt", "trackers", Kind::Filters, b"||track.test^\n")];
        Arc::new(VerifiedBundle { version: now(), created: "2026-11-30T06:00:00Z".into(), lists })
    }

    /// A shell, its worker, and what the worker's wakes reach.
    fn open(dir: &std::path::Path) -> (Shell<Memory>, Worker<Memory>, Receiver<()>) {
        let mut shell = Shell::<Memory>::open(dir);
        let (woken, wakes) = channel();
        shell.lists.link.wake = Arc::new(move || woken.send(()).unwrap_or_default());
        let (running, closed) = channel();
        shell.lists.running = Some(running);
        let worker = Worker { link: shell.lists.link.clone(), closed };
        (shell, worker, wakes)
    }

    #[test]
    fn a_bundle_goes_live_on_the_shells_thread_for_what_is_switched_on() {
        let dir = tempfile::tempdir().unwrap();
        let (mut shell, worker, wakes) = open(dir.path());
        assert!(shell.set_filter_switch("block_trackers", false));
        let thread = std::thread::spawn(move || {
            run(async {
                let mut state = State::default();
                let (staged, prepared) = worker.prepare(bundle(), &state).await;
                prepared.unwrap();
                worker.commit(staged, &mut state);
                worker.install(bundle()).await
            })
        });
        let mut change = Change::Nothing;
        while wakes.recv().is_ok() {
            change = change.max(shell.run_jobs());
            if shell.filters.installed.is_some() {
                break;
            }
        }
        assert_eq!(thread.join().unwrap(), Some(Ok(())));
        assert_eq!(change, Change::Data);
        assert_eq!(shell.filters.installed.as_deref(), Some("2026-11-30T06:00:00Z"));
        let blocks = |url: &str| MATCHER.with_borrow(|m| m.as_ref().unwrap().blocks(url, "https://page.test/", "script"));
        assert!(blocks("https://ads.test/a.js"));
        assert!(!blocks("https://track.test/a.js"), "a group switched off stays out");
        assert!(shell.set_filter_switch("block_trackers", true));
        shell.filters_switched();
        assert!(blocks("https://track.test/a.js"), "the loaded lists cover a group switched on later");
        assert!(KEPT.with_borrow(|s| s.last().unwrap().contains(&Category::Malware)));
    }

    #[test]
    fn the_thread_ends_with_its_shell() {
        let dir = tempfile::tempdir().unwrap();
        let (shell, worker, _wakes) = open(dir.path());
        let filters = dir.path().join("filters");
        let thread = std::thread::spawn(move || run(keep_lists(worker, filters)));
        drop(shell);
        assert_eq!(thread.join().unwrap(), None);
    }

    #[test]
    fn updates_wait_for_the_front_and_the_switch() {
        let dir = tempfile::tempdir().unwrap();
        let (mut shell, worker, wakes) = open(dir.path());
        let (asks, asked) = channel::<()>();
        let (answers, answered) = channel();
        let thread = std::thread::spawn(move || {
            while asked.recv().is_ok() {
                answers.send(worker.updates()).unwrap()
            }
        });
        let updates = |shell: &mut Shell<Memory>| {
            asks.send(()).unwrap();
            wakes.recv().unwrap();
            assert_eq!(shell.run_jobs(), Change::Nothing, "a question redraws nothing");
            answered.recv().unwrap()
        };
        assert!(!updates(&mut shell), "not before Tarn is in front");
        shell.tick(std::time::Instant::now(), true, false);
        assert!(updates(&mut shell));
        shell.set_filter_updates(false);
        assert!(!updates(&mut shell));
        drop(asks);
        thread.join().unwrap();
    }

    #[test]
    fn switching_a_domain_set_off_drops_it_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let (mut shell, ..) = open(dir.path());
        let change = shell.toggle_set_switch("block_malware").unwrap();
        KEPT.take();
        shell.sets_switched(change);
        assert!(!KEPT.with_borrow(|s| s[0].contains(&Category::Malware)));
    }
}
