// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Filter-list bundles from GitHub Releases (threat model S20), as Tarn loads them: the cached
//! bundle verified again at launch, an update check once a day while the user allows it, every group compiled for WebKit
//! and matched for Chromium. Downloads and conversion run on a worker thread, which has WebKit's
//! lists compiled in a process of its own; `poll` attaches them on the main thread.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::time::Duration;

use crate::native::FilterLists;
use shield::bundle::{FILTER_BUNDLE_URL, VerifiedBundle};
use shield::cache;
use shield::groups::{GROUPS, Inputs, YOUTUBE_GROUP, hex, pausable, public_key};
use shield::keeper::{Answer, Keeper, Step};
use shield::matcher::Matcher;
use shield::update::{Status, Update};
use shield::{lists, rules, youtube};
use ureq::tls::{RootCerts, TlsConfig};

use crate::state::{Core, State};

/// A rule-list group under the key WebKit keeps it by: how many lists it has there, and their
/// source where they were converted now. Pages do not wait for lists WebKit keeps refusing.
struct Group {
    name: &'static str,
    key: String,
    count: usize,
    chunks: Option<Vec<String>>,
    refused: bool,
}

/// A bundle ready to attach.
pub struct Prepared {
    groups: Vec<Group>,
    sets: browser_core::Sets,
    youtube: youtube::Config,
    withdrawn: Option<shield::revocations::Revocations>,
}

pub enum Msg {
    Ready(Box<Prepared>),
    /// Chromium's matcher of the same bundle, on its own so WebKit's pages do not wait for it.
    Matcher(Box<Matcher>),
    /// There is no cached bundle that can be used.
    Missing,
    Status(Status),
    /// Each group with the key of the lists WebKit is to keep.
    Keep(Vec<(&'static str, String)>),
}

/// WebKit's loads of this start, held by each group until it has its answer.
pub type Holds = Rc<RefCell<BTreeMap<&'static str, engine::FilterHold>>>;

pub fn hold_all() -> BTreeMap<&'static str, engine::FilterHold> {
    let hold = engine::hold_for_filter_lists();
    GROUPS.into_iter().chain([YOUTUBE_GROUP]).map(|group| (group, hold.clone())).collect()
}

/// What the shell tells the worker.
enum Tell {
    /// The daily update switch.
    Updates(bool),
    /// A category was switched on: read its domain set from the cached bundle again.
    Reload,
    /// What WebKit said of the group's lists under this key.
    Answer(&'static str, String, Answer),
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
fn prepare(bundle: &VerifiedBundle, state: &cache::State) -> (Prepared, Inputs) {
    let inputs = Inputs::new(bundle);
    let categories = browser_core::site::SET_SWITCHES.map(|(c, ..)| c);
    let groups = GROUPS
        .into_iter()
        .map(|name| {
            let key = inputs.key(name);
            if let Some(kept) = state.compiled.get(name).filter(|kept| kept.fingerprint == key) {
                return Group { name, key, count: kept.chunks, chunks: None, refused: false };
            }
            let chunks = inputs.convert(name);
            let refused = state.given_up(name, &key);
            #[cfg(target_os = "macos")]
            if !refused {
                engine::compile_apart(name, &key, &chunks);
            }
            Group { name, key, count: chunks.len(), chunks: Some(chunks), refused }
        })
        .collect();
    let sets = browser_core::Sets::from_bundle(bundle, &categories);
    (Prepared { groups, sets, youtube: youtube::config(bundle), withdrawn: shield::revocations::of(bundle) }, inputs)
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
            let ready = |(prepared, inputs): (Prepared, Inputs)| send(Msg::Ready(Box::new(prepared))) && send(Msg::Matcher(matcher(&inputs)));
            let mut keeper = Keeper::new(dir, public_key(), updates);
            loop {
                let went = keeper.turn(shield::update::now(), download, prepare, |step| match step {
                    Step::Ready(bundle) => ready(bundle),
                    Step::Missing => send(Msg::Missing),
                    Step::Keep(keys) => send(Msg::Keep(keys)),
                });
                if !went || !send(Msg::Status(keeper.status.clone())) {
                    return;
                }
                match told.recv_timeout(Duration::from_secs(shield::update::TICK_SECS)) {
                    Ok(first) => {
                        for tell in std::iter::once(first).chain(told.try_iter()) {
                            match tell {
                                Tell::Updates(on) => keeper.status.updates = on,
                                Tell::Reload => keeper.reload(),
                                Tell::Answer(group, key, answer) => keeper.answered(group, key, answer),
                            }
                        }
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
        })
        .ok();
    Worker { messages, tell, status: Status { updates, ..Status::default() } }
}

/// A newer bundle than the installed one, verified by `shield::update::download`.
fn download(state: &cache::State, installed: bool) -> Result<Option<Update>, String> {
    let agent = agent();
    shield::update::download(|url, max| get(&agent, url, max), FILTER_BUNDLE_URL, &public_key(), shield::update::floor(state, installed), shield::update::now())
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
        rt.stores().for_each(|data| apply_to(core, data));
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
                if let Some(withdrawn) = &prepared.withdrawn {
                    s.note_withdrawn(withdrawn);
                }
                install(s, *prepared);
            }
            Msg::Matcher(matcher) => {
                *s.core.matcher.borrow_mut() = *matcher;
                engine::release_filter_matcher();
                crate::web::resync_shield(&s.core);
            }
            Msg::Missing => release(s),
            Msg::Keep(keys) => keys.iter().for_each(|(group, key)| FilterLists::keep_only(group, key)),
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
    s.filter_holds.borrow_mut().retain(|group, _| *group == YOUTUBE_GROUP);
    engine::release_filter_matcher();
}

/// Attaches a prepared bundle: WebKit's rule lists (found again when they were compiled before,
/// else compiled here), the domain sets and the YouTube script.
fn install(s: &State, prepared: Prepared) {
    let core = &s.core;
    core.sets.borrow_mut().install(prepared.sets, &categories(core));
    *core.youtube_script.borrow_mut() = youtube::script(&prepared.youtube);
    crate::web::resync_shield(core);
    for group in prepared.groups {
        let (asked, core) = (ask(s, &group), core.clone());
        attach(group, FilterLists::look_up, FilterLists::compile_beside, move |name, lists| set_group(&core, name, lists), asked);
    }
}

fn ask(s: &State, group: &Group) -> Asked {
    let tell = s.filters.as_ref().map(|w| w.tell.clone());
    Asked::new(&s.filter_holds, group, move |told| tell.is_some_and(|t| t.send(told).is_ok()))
}

/// A question to WebKit about a group. Its answer lets go of the group's hold, unless the lists are
/// lost, as the worker hands them over again; so does WebKit dropping it unanswered.
struct Asked {
    holds: Holds,
    held: Option<engine::FilterHold>,
    group: &'static str,
    key: String,
    send: Option<Box<dyn FnOnce(Tell) -> bool>>,
}

impl Asked {
    fn new(holds: &Holds, group: &Group, send: impl FnOnce(Tell) -> bool + 'static) -> Asked {
        let mut held = holds.borrow().get(group.name).cloned();
        if group.refused {
            held = None;
            let kept = holds.borrow_mut().remove(group.name);
            drop(kept);
        }
        Asked { holds: holds.clone(), held, group: group.name, key: group.key.clone(), send: Some(Box::new(send)) }
    }

    fn answer(&mut self, answer: Answer) {
        let Some(send) = self.send.take() else { return };
        let lost = matches!(answer, Answer::Lost);
        if !(send(Tell::Answer(self.group, std::mem::take(&mut self.key), answer)) && lost) {
            let kept = self.holds.borrow_mut().remove(self.group);
            drop(kept);
        }
        self.held = None;
    }
}

impl Drop for Asked {
    fn drop(&mut self) {
        self.answer(Answer::Dropped);
    }
}

/// Tarn's own YouTube rules, which need no bundle.
pub fn install_builtin(s: &State) {
    let json = rules::youtube_rules();
    let key = hex(lists::fingerprint(&[&json]));
    let group = Group { name: YOUTUBE_GROUP, key, count: 1, chunks: Some(vec![json]), refused: false };
    let (asked, core) = (ask(s, &group), s.core.clone());
    attach(group, FilterLists::look_up, FilterLists::compile, move |name, lists| set_group(&core, name, lists), asked);
}

type Made<L> = Box<dyn FnOnce(Result<L, String>)>;

/// Looks the group's lists up, else compiles them where there is a source. Pages use them, by
/// `set`, before the answer.
fn attach<L: 'static>(
    group: Group,
    look_up: impl FnOnce(&str, &str, usize, Made<L>),
    compile: impl FnOnce(&str, &str, Vec<String>, Made<L>) + 'static,
    set: impl FnOnce(&'static str, L) + 'static,
    mut asked: Asked,
) {
    let Group { name, key, count, chunks, .. } = group;
    let k = key.clone();
    let settle = move |lists: Result<L, String>, mut asked: Asked| {
        asked.answer(match lists {
            Ok(lists) => {
                set(name, lists);
                Answer::Attached(count)
            }
            Err(e) => Answer::Refused(e),
        });
    };
    let found = move |found: Result<L, String>| match (found, chunks) {
        (Ok(lists), _) => settle(Ok(lists), asked),
        (Err(_), None) => asked.answer(Answer::Lost),
        (Err(_), Some(chunks)) => compile(name, &k, chunks, Box::new(move |made| settle(made, asked))),
    };
    look_up(name, &key, count, Box::new(found));
}

fn set_group(core: &Core, group: &'static str, lists: FilterLists) {
    core.rule_lists.borrow_mut().insert(group, lists);
    for rt in core.profiles.borrow().values() {
        rt.stores().for_each(|data| apply_group(core, data, group));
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

#[cfg(test)]
mod tests {
    use super::*;

    fn group(name: &'static str, chunks: Option<Vec<String>>) -> Group {
        Group { name, key: format!("{name}-key"), count: 1, chunks, refused: false }
    }

    #[test]
    fn pages_wait_for_the_answer_of_every_group() {
        let holds: Holds = Rc::new(RefCell::new(hold_all()));
        let ask = || GROUPS.map(|name| Asked::new(&holds, &group(name, None), |_| true));
        Asked::new(&holds, &group(YOUTUBE_GROUP, None), |_| true).answer(Answer::Attached(1));
        let (mut first, mut second) = (ask(), ask());
        first.iter_mut().for_each(|asked| asked.answer(if asked.group == "ads" { Answer::Attached(1) } else { Answer::Lost }));
        second.iter_mut().for_each(|asked| asked.answer(if asked.group == "malware" { Answer::Lost } else { Answer::Attached(1) }));
        assert!(engine::filter_lists_held(), "one group has no answer yet");
        Asked::new(&holds, &group("malware", None), |_| true).answer(Answer::Refused("bad".into()));
        assert!(!engine::filter_lists_held(), "a refused group holds no page for ever");
        engine::release_filter_matcher();
    }

    #[test]
    fn a_question_webkit_drops_unanswered_lets_the_pages_go_and_is_reported() {
        let holds: Holds = Rc::new(RefCell::new(hold_all()));
        let (tell, told) = channel();
        for name in GROUPS.into_iter().chain([YOUTUBE_GROUP]) {
            assert!(engine::filter_lists_held());
            let tell = tell.clone();
            let asked = Asked::new(&holds, &group(name, Some(Vec::new())), move |t| tell.send(t).is_ok());
            attach(group(name, Some(Vec::new())), |_, _, _, made: Made<()>| drop(made), |_, _, _, _| {}, |_, ()| {}, asked);
        }
        assert!(!engine::filter_lists_held());
        assert_eq!(told.try_iter().filter(|t| matches!(t, Tell::Answer(_, _, Answer::Dropped))).count(), GROUPS.len() + 1);
        engine::release_filter_matcher();
    }

    #[test]
    fn pages_use_a_groups_lists_before_its_answer() {
        let holds: Holds = Rc::new(RefCell::new(hold_all()));
        let steps = Rc::new(RefCell::new(Vec::new()));
        let compiling: Rc<RefCell<Option<Made<()>>>> = Rc::default();
        let (set, answered, made) = (steps.clone(), steps.clone(), compiling.clone());
        let asked = Asked::new(&holds, &group("ads", Some(Vec::new())), move |t| {
            answered.borrow_mut().push(format!("{:?}", matches!(t, Tell::Answer("ads", _, Answer::Attached(1)))));
            true
        });
        let look_up = |_: &str, _: &str, _: usize, found: Made<()>| found(Err("not there".into()));
        let compile = move |_: &str, _: &str, _: Vec<String>, done: Made<()>| *made.borrow_mut() = Some(done);
        attach(group("ads", Some(Vec::new())), look_up, compile, move |name, ()| set.borrow_mut().push(format!("set {name}")), asked);
        assert!(steps.borrow().is_empty() && holds.borrow().contains_key("ads"), "it still compiles");
        let done = compiling.take().unwrap();
        done(Ok(()));
        assert_eq!(*steps.borrow(), ["set ads", "true"]);
        assert!(!holds.borrow().contains_key("ads"));
        holds.borrow_mut().clear();
        engine::release_filter_matcher();
    }

    #[test]
    fn a_bundle_handed_over_has_an_answer_for_each_group() {
        let mut s = crate::state::tests::fresh();
        *s.filter_holds.borrow_mut() = hold_all();
        let (tell, told) = channel();
        s.filters = Some(Worker { messages: channel().1, tell, status: Status::default() });
        let prepared = |chunks: Option<Vec<String>>| Prepared {
            groups: GROUPS.map(|name| group(name, chunks.clone())).into(),
            sets: Default::default(),
            youtube: Default::default(),
            withdrawn: None,
        };
        install_builtin(&s);
        assert!(told.try_iter().any(|t| matches!(t, Tell::Answer(YOUTUBE_GROUP, ..))), "Settings hears of the YouTube rules too");
        let answers = || told.try_iter().filter_map(|t| if let Tell::Answer(_, _, answer) = t { Some(answer) } else { None }).collect::<Vec<_>>();
        install(&s, prepared(None));
        // Tests run off the main thread, where WebKit's store has nothing and compiles nothing.
        let first = answers();
        assert_eq!(first.len(), GROUPS.len());
        if first.iter().all(|a| matches!(a, Answer::Lost)) {
            assert!(engine::filter_lists_held(), "lost lists come again");
        }
        install(&s, prepared(Some(vec!["[]".into()])));
        assert_eq!(answers().len(), GROUPS.len());
        assert!(!engine::filter_lists_held());
        engine::release_filter_matcher();
    }

    #[test]
    fn missing_lists_are_said_once_over_no_message_or_question() {
        let mut s = crate::state::tests::fresh();
        let mut status = Status::default();
        status.settled("trackers", Err("refused".into()));
        s.filters = Some(Worker { messages: channel().1, tell: channel().0, status });
        s.begin_setup();
        s.toast = None;
        s.warn_of_missing_lists();
        assert!(s.setup_shown().is_some() && s.toast.is_none());
        s.setup = None;
        s.show_toast("Copied");
        s.warn_of_missing_lists();
        assert_eq!(s.toast.take().unwrap().text, "Copied");
        s.demo_prompt(engine::PromptKind::Camera);
        s.toast = None;
        s.warn_of_missing_lists();
        assert!(s.tab_safety().unwrap().asks() && s.toast.is_none());
        s.new_tab("https://b.test/");
        s.warn_of_missing_lists();
        let shown = s.toast.take().unwrap();
        assert!(shown.warns() && shown.text.contains("tracker list"));
        s.warn_of_missing_lists();
        assert!(s.toast.is_none());
    }

    #[test]
    fn pages_do_not_wait_for_a_group_refused_again_and_again() {
        let refused: Vec<_> = GROUPS.map(|name| (name.to_owned(), Inputs::new(&bundle()).key(name))).into();
        let mut state = cache::State::default();
        state.refused.extend(refused[..2].iter().zip([2, 1]).map(|((name, key), starts)| (name.clone(), cache::Refused { fingerprint: key.clone(), starts })));
        let (prepared, _) = prepare(&bundle(), &state);
        assert_eq!(prepared.groups.iter().filter(|g| g.refused).map(|g| g.name).collect::<Vec<_>>(), [GROUPS[0]]);
        assert!(prepared.groups.iter().all(|g| g.chunks.is_some()), "it is tried again beside the pages");

        let holds: Holds = Rc::new(RefCell::new(hold_all()));
        let mut asked: Vec<_> = prepared.groups.iter().map(|g| Asked::new(&holds, g, |_| true)).collect();
        Asked::new(&holds, &group(YOUTUBE_GROUP, None), |_| true).answer(Answer::Attached(1));
        assert!(engine::filter_lists_held());
        asked[1..].iter_mut().for_each(|asked| asked.answer(Answer::Attached(1)));
        assert!(!engine::filter_lists_held(), "only the refused group has no answer");
        engine::release_filter_matcher();
    }

    fn bundle() -> VerifiedBundle {
        VerifiedBundle { version: 1, created: String::new(), lists: Vec::new() }
    }
}
