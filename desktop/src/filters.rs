//! Filter-list bundles from GitHub Releases (threat model S20), as Tarn loads them: the cached
//! bundle verified again at launch, an update check once a day while the user allows it, every group compiled for WebKit
//! and matched for Chromium. Downloads and conversion run on a worker thread; WebKit compiles on
//! the main thread, where `poll` hands each prepared bundle over.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::time::Duration;

use crate::native::FilterLists;
use shield::bundle::{FILTER_BUNDLE_URL, VerifiedBundle};
use shield::cache;
use shield::groups::{GROUPS, Inputs, YOUTUBE_GROUP, hex, pausable, public_key};
use shield::matcher::Matcher;
use shield::update::Status;
use shield::{lists, rules, youtube};
use ureq::tls::{RootCerts, TlsConfig};

use crate::state::{Core, State};

/// A rule-list group under the key WebKit keeps it by: how many lists it has there, and their
/// source where they were converted now.
struct Group {
    name: &'static str,
    key: String,
    count: usize,
    chunks: Option<Vec<String>>,
}

/// A bundle ready to attach.
pub struct Prepared {
    groups: Vec<Group>,
    sets: browser_core::Sets,
    youtube: youtube::Config,
}

pub enum Msg {
    Ready(Box<Prepared>),
    /// Chromium's matcher of the same bundle, on its own so WebKit's pages do not wait for it.
    Matcher(Box<Matcher>),
    /// There is no cached bundle that can be used.
    Missing,
    Status(Status),
}

/// WebKit's loads of this start, held until every rule list is attached or has failed.
pub type Hold = Rc<RefCell<Option<engine::FilterHold>>>;

/// What the shell tells the worker.
enum Tell {
    /// The daily update switch.
    Updates(bool),
    /// A category was switched on: read its domain set from the cached bundle again.
    Reload,
    /// WebKit no longer has the lists it kept for this group: convert them again.
    Lost(&'static str),
}

/// The filter-list worker, and what it last said about the installed lists.
pub struct Worker {
    pub messages: Receiver<Msg>,
    tell: Sender<Tell>,
    pub status: Status,
}

impl Worker {
    pub fn set_updates(&self, on: bool) {
        self.tell.send(Tell::Updates(on)).ok();
    }

    pub fn reload(&self) {
        self.tell.send(Tell::Reload).ok();
    }
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .https_only(true)
        .max_redirects(3)
        .proxy(None)
        .tls_config(
            TlsConfig::builder()
                .root_certs(RootCerts::PlatformVerifier)
                .unversioned_rustls_crypto_provider(Arc::new(rustls::crypto::ring::default_provider()))
                .build(),
        )
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_global(Some(Duration::from_secs(120)))
        .build()
        .into()
}

fn get(agent: &ureq::Agent, url: &str, max: u64) -> Result<Vec<u8>, String> {
    let mut response = agent.get(url).call().map_err(|e| e.to_string())?;
    response.body_mut().with_config().limit(max).read_to_vec().map_err(|e| e.to_string())
}

/// Converts the groups WebKit does not have yet, by what `state` says it compiled.
fn prepare(bundle: &VerifiedBundle, state: &mut cache::State) -> (Prepared, Inputs) {
    let inputs = Inputs::new(bundle);
    let categories = browser_core::site::SET_SWITCHES.map(|(c, ..)| c);
    let groups = GROUPS
        .into_iter()
        .map(|name| {
            let key = inputs.key(name);
            if let Some(kept) = state.compiled.get(name).filter(|kept| kept.fingerprint == key) {
                return Group { name, key, count: kept.chunks, chunks: None };
            }
            let chunks = inputs.convert(name);
            state.compiled.insert(name.into(), cache::Stored { fingerprint: key.clone(), chunks: chunks.len() });
            Group { name, key, count: chunks.len(), chunks: Some(chunks) }
        })
        .collect();
    (Prepared { groups, sets: browser_core::Sets::from_bundle(bundle, &categories), youtube: youtube::config(bundle) }, inputs)
}

fn matcher(inputs: &Inputs) -> Box<Matcher> {
    Box::new(Matcher::new(&Inputs::refs(&inputs.ads), &Inputs::refs(&inputs.trackers), &Inputs::refs(&inputs.annoyances)))
}

/// Starts the worker: the cached bundle first, then an update whenever one is due and `updates`,
/// the user's switch, allows it.
pub fn start(dir: PathBuf, updates: bool, wake: impl Fn() + Send + 'static) -> Worker {
    let (tx, messages) = channel();
    let (tell, told) = channel();
    std::thread::Builder::new()
        .name("tarn-filters".into())
        .spawn(move || {
            let send = |m: Msg| {
                let ok = tx.send(m).is_ok();
                wake();
                ok
            };
            let mut state = cache::load_state(&dir);
            let mut status = Status { updates, ..Status::default() };
            let mut read = true;
            loop {
                if std::mem::take(&mut read) {
                    let cached = shield::update::configured().then(|| cache::read(&dir, &public_key()));
                    let sent = if let Some(Ok(bundle)) = cached {
                        state.version = state.version.max(Some(bundle.version));
                        status.installed(&bundle);
                        let (prepared, inputs) = prepare(&bundle, &mut state);
                        cache::save_state(&dir, &state).ok();
                        send(Msg::Ready(Box::new(prepared))) && send(Msg::Matcher(matcher(&inputs)))
                    } else {
                        send(Msg::Missing)
                    };
                    if !sent {
                        return;
                    }
                }
                if shield::update::configured() && shield::update::due(status.updates, &state, shield::update::now()) {
                    state.checked = shield::update::now();
                    let result = update(&dir, &mut state, &mut status);
                    status.checked(result.as_ref().map(|_| ()).map_err(Clone::clone));
                    if let Ok(Some((prepared, matcher))) = result
                        && !(send(Msg::Ready(Box::new(prepared))) && send(Msg::Matcher(matcher)))
                    {
                        return;
                    }
                    cache::save_state(&dir, &state).ok();
                }
                if !send(Msg::Status(status.clone())) {
                    return;
                }
                match told.recv_timeout(Duration::from_secs(shield::update::TICK_SECS)) {
                    Ok(Tell::Updates(on)) => status.updates = on,
                    Ok(Tell::Reload) => read = true,
                    Ok(Tell::Lost(group)) => {
                        state.compiled.remove(group);
                        read = true;
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
        })
        .ok();
    Worker { messages, tell, status: Status { updates, ..Status::default() } }
}

/// Downloads a newer bundle, verified by `shield::update::download`, and caches it.
fn update(dir: &Path, state: &mut cache::State, status: &mut Status) -> Result<Option<(Prepared, Box<Matcher>)>, String> {
    let last = shield::update::floor(state, status.installed.is_some());
    let agent = agent();
    let fetched = shield::update::download(|url, max| get(&agent, url, max), FILTER_BUNDLE_URL, &public_key(), last, shield::update::now())?;
    let Some(shield::update::Update { manifest, signature, bundle }) = fetched else { return Ok(None) };
    let (prepared, inputs) = prepare(&bundle, state);
    let matcher = matcher(&inputs);
    cache::write(dir, &manifest, &signature, &bundle).map_err(|e| e.to_string())?;
    state.version = Some(bundle.version);
    status.installed(&bundle);
    Ok(Some((prepared, matcher)))
}

/// The domain-set categories whose switch is on.
fn categories(core: &Core) -> Vec<shield::Category> {
    browser_core::site::set_categories(|key| core.disk.setting(key).ok().flatten())
}

/// After a blocking switch changed: the rule lists and Chromium's matcher follow at once, a domain
/// set switched off is dropped; one switched on comes with `Worker::reload`.
pub fn switched(core: &Core) {
    core.sets.borrow_mut().install(browser_core::Sets::default(), &categories(core));
    for rt in core.profiles.borrow().values() {
        apply_to(core, &rt.data);
    }
    crate::web::resync_shield(core);
}

/// Attaches what the worker prepared before the pages of this poll are opened; true if anything
/// changed. Without lists, pages load with the built-in rules alone.
pub fn poll(s: &mut State) -> bool {
    let Some(worker) = &s.filters else { return false };
    let mut msgs = Vec::new();
    let gone = loop {
        match worker.messages.try_recv() {
            Ok(msg) => msgs.push(msg),
            Err(e) => break e == TryRecvError::Disconnected,
        }
    };
    let changed = !msgs.is_empty();
    for msg in msgs {
        match msg {
            Msg::Ready(prepared) => {
                install(s, *prepared);
                // The same bundle names the themes withdrawn as unsafe.
                s.note_withdrawn();
            }
            Msg::Matcher(matcher) => {
                *s.core.matcher.borrow_mut() = *matcher;
                engine::release_filter_matcher();
                crate::web::resync_shield(&s.core);
            }
            Msg::Missing => release(s),
            Msg::Status(status) => {
                if let Some(w) = &mut s.filters {
                    w.status = status;
                }
            }
        }
    }
    if gone {
        release(s);
    }
    changed
}

fn release(s: &State) {
    s.filter_hold.take();
    engine::release_filter_matcher();
}

/// Attaches a prepared bundle: WebKit's rule lists (found again when an earlier run compiled them,
/// else compiled), the domain sets and the YouTube script.
fn install(s: &State, prepared: Prepared) {
    let core = &s.core;
    core.sets.borrow_mut().install(prepared.sets, &categories(core));
    *core.youtube_script.borrow_mut() = youtube::script(&prepared.youtube);
    crate::web::resync_shield(core);
    let hold = s.filter_hold.take();
    for group in prepared.groups {
        let (slot, tell) = (s.filter_hold.clone(), s.filters.as_ref().map(|w| w.tell.clone()));
        attach(core.clone(), group, hold.clone(), move |group, hold| {
            if tell.is_some_and(|t| t.send(Tell::Lost(group)).is_ok()) {
                *slot.borrow_mut() = hold;
            }
        });
    }
}

/// Tarn's own YouTube rules, which need no bundle.
pub fn install_builtin(s: &State) {
    let json = rules::youtube_rules();
    let key = hex(lists::fingerprint(&[&json]));
    let group = Group { name: YOUTUBE_GROUP, key, count: 1, chunks: Some(vec![json]) };
    attach(s.core.clone(), group, s.filter_hold.borrow().clone(), |_, _| {});
}

/// `lost` runs where WebKit has no such lists and there is no source to compile them from.
fn attach(core: Rc<Core>, group: Group, hold: Option<engine::FilterHold>, lost: impl FnOnce(&'static str, Option<engine::FilterHold>) + 'static) {
    let Group { name, key, count, chunks } = group;
    let k = key.clone();
    FilterLists::look_up(name, &key, count, move |found| match (found, chunks) {
        (Ok(lists), _) => set_group(&core, name, lists),
        (Err(_), None) => lost(name, hold),
        (Err(_), Some(chunks)) => FilterLists::compile(name, &k, chunks, move |compiled| {
            if let Ok(lists) = compiled {
                set_group(&core, name, lists);
            }
            drop(hold);
        }),
    });
}

fn set_group(core: &Core, group: &'static str, lists: FilterLists) {
    core.rule_lists.borrow_mut().insert(group, lists);
    for rt in core.profiles.borrow().values() {
        apply_group(core, &rt.data, group);
    }
    if group == YOUTUBE_GROUP {
        engine::startup::mark("youtube rules attached");
    } else if GROUPS.iter().all(|g| core.rule_lists.borrow().contains_key(g)) {
        engine::startup::mark("filter lists attached");
    }
}

fn apply_group(core: &Core, data: &crate::native::DataStore, group: &str) {
    let lists = core.rule_lists.borrow();
    data.set_rule_lists(group, lists.get(group).filter(|_| browser_core::site::group_on(&core.disk, group)), pausable(group));
}

/// Gives a profile the attached lists, the YouTube script and WebKit's fraudulent-website check,
/// each as its switch says.
pub fn apply_to(core: &Core, data: &crate::native::DataStore) {
    let on = |key| browser_core::site::blocks(&core.disk, key);
    for group in GROUPS.into_iter().chain([YOUTUBE_GROUP]) {
        apply_group(core, data, group);
    }
    data.set_page_script(on(shield::groups::YOUTUBE_SETTING).then_some(core.youtube_script.borrow().as_str()));
    data.set_safe_browsing(on("block_malware"));
}
