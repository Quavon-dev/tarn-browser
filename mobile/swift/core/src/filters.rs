// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Filter-list bundles (threat model S20), as the desktop clients load them: the cached bundle
//! verified again at launch, an update check once a day while the switch is on, every group
//! converted to WebKit content rules. Downloads and conversion run on a worker thread; the
//! request itself goes through the app's own URL session (`ffi::fetch`), verified here before
//! anything in it is used.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use shield::bundle::{FILTER_BUNDLE_URL, VerifiedBundle};
use shield::cache;
use shield::groups::{GROUPS, Inputs, YOUTUBE_GROUP, hex, public_key};
use shield::{lists, rules, youtube};

/// Rule-list groups and whether pausing a site turns them off.
pub const PAUSABLE: [(&str, bool); 6] =
    [("ads", true), ("cosmetic", true), ("trackers", true), ("annoyances", true), ("malware", false), (YOUTUBE_GROUP, true)];

/// One group's content rules: its fingerprint and its JSON chunks, each compiled on its own.
/// A group WebKit compiled before (`cache::State::compiled`) is not converted again at launch:
/// it has its chunk count and no chunks until the app asks for them.
#[derive(Clone, Debug)]
pub struct Group {
    pub name: &'static str,
    pub key: String,
    pub count: usize,
    pub chunks: Vec<String>,
}

impl Group {
    fn new(name: &'static str, key: String, chunks: Vec<String>) -> Group {
        Group { name, key, count: chunks.len(), chunks }
    }

    /// The identifiers the app compiles and caches the chunks under; a new bundle gets new ones.
    pub fn ids(&self) -> impl Iterator<Item = (String, Option<&String>)> {
        (0..self.count).map(|i| (format!("tarn-{}-{}-{i}", self.name, self.key), self.chunks.get(i)))
    }
}

pub struct Prepared {
    pub groups: Vec<Group>,
    /// The bundle's inputs, to convert a group whose compiled lists WebKit no longer has.
    pub inputs: Inputs,
    pub sets: browser_core::Sets,
    pub youtube: String,
    pub version: u64,
}

pub enum Msg {
    Ready(Box<Prepared>),
    /// The cached bundle, if any, was read: pages may load now.
    Cached,
    Failed(String),
}

/// Tarn's own YouTube rules, which need no bundle.
pub fn builtin_youtube() -> Group {
    let json = rules::youtube_rules();
    Group::new(YOUTUBE_GROUP, hex(lists::fingerprint(&[&json])), vec![json])
}

/// Converts `group` of `inputs` (a group name from `GROUPS`).
pub fn convert(inputs: &Inputs, group: &'static str) -> Group {
    Group::new(group, inputs.key(group), inputs.convert(group))
}

/// The bundle's groups, converting only those `state` does not name as compiled, which it then
/// does.
pub(crate) fn prepare(bundle: &VerifiedBundle, state: &mut cache::State) -> Prepared {
    let inputs = Inputs::new(bundle);
    let categories = browser_core::site::set_categories(|_| None);
    let groups = GROUPS
        .iter()
        .map(|g| {
            let key = inputs.key(g);
            match state.compiled.get(*g) {
                Some(s) if s.fingerprint == key && s.chunks > 0 => Group { name: g, key, count: s.chunks, chunks: Vec::new() },
                _ => {
                    let group = convert(&inputs, g);
                    state.compiled.insert((*g).to_owned(), cache::Stored { fingerprint: group.key.clone(), chunks: group.count });
                    group
                }
            }
        })
        .collect();
    let sets = browser_core::Sets::from_bundle(bundle, &categories);
    Prepared { groups, inputs, sets, youtube: youtube::script(&youtube::config(bundle)), version: bundle.version }
}

pub type Fetch = Box<dyn Fn(&str, u64) -> Result<Vec<u8>, String> + Send>;

/// Starts the worker: the cached bundle first, then an update whenever one is due and
/// `updates` (the filter-update switch) is on.
pub fn start(dir: PathBuf, updates: bool, fetch: Fetch, wake: impl Fn() + Send + 'static) -> Receiver<Msg> {
    let (tx, rx) = channel();
    std::thread::Builder::new()
        .name("tarn-filters".into())
        .spawn(move || {
            let send = |m: Msg| {
                let ok = tx.send(m).is_ok();
                wake();
                ok
            };
            let mut state = cache::load_state(&dir);
            let mut installed = false;
            if shield::update::configured()
                && let Ok(bundle) = cache::read(&dir, &public_key())
            {
                state.version = state.version.max(Some(bundle.version));
                installed = true;
                let prepared = prepare(&bundle, &mut state);
                cache::save_state(&dir, &state).ok();
                if !send(Msg::Ready(Box::new(prepared))) {
                    return;
                }
            }
            if !send(Msg::Cached) {
                return;
            }
            loop {
                if shield::update::configured() && shield::update::due(updates, &state, shield::update::now()) {
                    state.checked = shield::update::now();
                    match update(&dir, &mut state, installed, &fetch) {
                        Ok(Some(prepared)) => {
                            installed = true;
                            if !send(Msg::Ready(Box::new(prepared))) {
                                return;
                            }
                        }
                        Ok(None) => {}
                        Err(e) => drop(send(Msg::Failed(e))),
                    }
                    cache::save_state(&dir, &state).ok();
                }
                std::thread::sleep(Duration::from_secs(shield::update::TICK_SECS));
            }
        })
        .ok();
    rx
}

/// Downloads a newer bundle, verified by `shield::update::download`, and caches it.
fn update(dir: &Path, state: &mut cache::State, installed: bool, fetch: &Fetch) -> Result<Option<Prepared>, String> {
    let last = shield::update::floor(state, installed);
    let fetched = shield::update::download(|url, max| fetch(url, max), FILTER_BUNDLE_URL, &public_key(), last, shield::update::now())?;
    let Some(shield::update::Update { manifest, signature, bundle }) = fetched else { return Ok(None) };
    state.compiled.clear();
    let prepared = prepare(&bundle, state);
    cache::write(dir, &manifest, &signature, &bundle).map_err(|e| e.to_string())?;
    state.version = Some(bundle.version);
    Ok(Some(prepared))
}
