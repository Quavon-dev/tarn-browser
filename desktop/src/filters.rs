//! Filter-list bundles from GitHub Releases (threat model S20), as Tarn loads them: the cached
//! bundle verified again at launch, an update check once a day while the user allows it, every group compiled for WebKit
//! and matched for Chromium. Downloads and conversion run on a worker thread; WebKit compiles on
//! the main thread, where `poll` hands each prepared bundle over.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;

use engine::FilterLists;
use shield::bundle::{FILTER_BUNDLE_URL, VerifiedBundle};
use shield::cache;
use shield::groups::{GROUPS, Inputs, YOUTUBE_GROUP, hex, pausable, public_key};
use shield::update::Status;
use shield::{lists, rules, youtube};
use ureq::tls::{RootCerts, TlsConfig};

use crate::state::Core;

/// A bundle ready to attach: each group's key and converted chunks, the domain sets, the YouTube
/// configuration and Chromium's matcher.
pub struct Prepared {
    groups: Vec<(&'static str, String, Vec<String>)>,
    sets: browser_core::Sets,
    youtube: youtube::Config,
    matcher: shield::matcher::Matcher,
}

pub enum Msg {
    Ready(Box<Prepared>),
    Status(Status),
}

/// What the shell tells the worker.
enum Tell {
    /// The daily update switch.
    Updates(bool),
    /// A category was switched on: read its domain set from the cached bundle again.
    Reload,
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

fn prepare(bundle: &VerifiedBundle) -> Prepared {
    let inputs = Inputs::new(bundle);
    let categories = browser_core::site::SET_SWITCHES.map(|(c, ..)| c);
    let groups = GROUPS.iter().map(|g| (*g, inputs.key(g), inputs.convert(g))).collect();
    let matcher = shield::matcher::Matcher::new(&Inputs::refs(&inputs.ads), &Inputs::refs(&inputs.trackers), &Inputs::refs(&inputs.annoyances));
    Prepared { groups, sets: browser_core::Sets::from_bundle(bundle, &categories), youtube: youtube::config(bundle), matcher }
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
                if std::mem::take(&mut read)
                    && shield::update::configured()
                    && let Ok(bundle) = cache::read(&dir, &public_key())
                {
                    state.version = state.version.max(Some(bundle.version));
                    status.installed(&bundle);
                    if !send(Msg::Ready(Box::new(prepare(&bundle)))) {
                        return;
                    }
                }
                if shield::update::configured() && shield::update::due(status.updates, &state, shield::update::now()) {
                    state.checked = shield::update::now();
                    let result = update(&dir, &mut state, &mut status);
                    status.checked(result.as_ref().map(|_| ()).map_err(Clone::clone));
                    if let Ok(Some(prepared)) = result
                        && !send(Msg::Ready(Box::new(prepared)))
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
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
        })
        .ok();
    Worker { messages, tell, status: Status { updates, ..Status::default() } }
}

/// Downloads a newer bundle, verified by `shield::update::download`, and caches it.
fn update(dir: &Path, state: &mut cache::State, status: &mut Status) -> Result<Option<Prepared>, String> {
    let last = shield::update::floor(state, status.installed.is_some());
    let agent = agent();
    let fetched = shield::update::download(|url, max| get(&agent, url, max), FILTER_BUNDLE_URL, &public_key(), last, shield::update::now())?;
    let Some(shield::update::Update { manifest, signature, bundle }) = fetched else { return Ok(None) };
    let prepared = prepare(&bundle);
    cache::write(dir, &manifest, &signature, &bundle).map_err(|e| e.to_string())?;
    state.version = Some(bundle.version);
    status.installed(&bundle);
    Ok(Some(prepared))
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

/// Attaches a prepared bundle: WebKit's rule lists (found again when an earlier run compiled them,
/// else compiled), the domain sets, the YouTube script and Chromium's matcher.
pub fn install(core: &std::rc::Rc<Core>, prepared: Prepared, synced: impl Fn(&Core) + 'static) {
    core.sets.borrow_mut().install(prepared.sets, &categories(core));
    *core.youtube_script.borrow_mut() = youtube::script(&prepared.youtube);
    *core.matcher.borrow_mut() = prepared.matcher;
    synced(core);
    for (group, key, chunks) in prepared.groups {
        attach(core.clone(), group, key, chunks);
    }
}

/// Tarn's own YouTube rules, which need no bundle.
pub fn install_builtin(core: &std::rc::Rc<Core>) {
    let json = rules::youtube_rules();
    let key = hex(lists::fingerprint(&[&json]));
    attach(core.clone(), YOUTUBE_GROUP, key, vec![json]);
}

fn attach(core: std::rc::Rc<Core>, group: &'static str, key: String, chunks: Vec<String>) {
    let count = chunks.len();
    let k = key.clone();
    let core2 = core.clone();
    FilterLists::look_up(group, &key, count, move |found| match found {
        Ok(lists) => set_group(&core, group, lists),
        Err(_) => FilterLists::compile(group, &k, chunks, move |compiled| {
            if let Ok(lists) = compiled {
                set_group(&core2, group, lists);
            }
        }),
    });
}

fn set_group(core: &Core, group: &'static str, lists: FilterLists) {
    core.rule_lists.borrow_mut().insert(group, lists);
    for rt in core.profiles.borrow().values() {
        apply_group(core, &rt.data, group);
    }
}

fn apply_group(core: &Core, data: &engine::DataStore, group: &str) {
    let lists = core.rule_lists.borrow();
    data.set_rule_lists(group, lists.get(group).filter(|_| browser_core::site::group_on(&core.disk, group)), pausable(group));
}

/// Gives a profile the attached lists, the YouTube script and WebKit's fraudulent-website check,
/// each as its switch says.
pub fn apply_to(core: &Core, data: &engine::DataStore) {
    let on = |key| browser_core::site::blocks(&core.disk, key);
    for group in GROUPS.into_iter().chain([YOUTUBE_GROUP]) {
        apply_group(core, data, group);
    }
    data.set_page_script(on(shield::groups::YOUTUBE_SETTING).then_some(core.youtube_script.borrow().as_str()));
    data.set_safe_browsing(on("block_malware"));
}
