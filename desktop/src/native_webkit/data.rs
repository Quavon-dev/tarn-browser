// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A profile's website data in WebKitGTK, and the downloads its pages start. Its choices reach the
//! pages by `follow`, so what the shell sets here only says that one of them changed.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::SystemTime;

use browser_core::WebsiteData;
use engine::cookies::Cookie;
use engine::{Event, Prompt, PromptKind};
use shield::ShieldLevel;
use tarn_webkit::data::{StoreKey, Wipe};
use tarn_webkit::serde_json::{Value, json};
use tarn_webkit::{ext, session};
use url::Url;

use super::{extensions, thread, view};

/// The properties that follow from a profile's choices (`rules::of`).
pub type Props = Vec<(&'static str, Value)>;
type Choices = Rc<RefCell<Option<Rc<dyn Fn() -> Option<Props>>>>>;
type Sink = Rc<dyn Fn(Event)>;
type Waiting<K, T> = RefCell<HashMap<K, Box<dyn FnOnce(T)>>>;

struct Transfer {
    name: String,
    store: StoreKey,
    sink: Sink,
    retry: Option<Url>,
    path: PathBuf,
    done: u64,
    total: Option<u64>,
    started: SystemTime,
}

thread_local! {
    static TRANSFERS: RefCell<HashMap<u64, Transfer>> = RefCell::default();
    static NEXT: Cell<u64> = const { Cell::new(1) };
    static CHANGED: Cell<bool> = const { Cell::new(false) };
    static ASKED: Waiting<u64, Result<u64, String>> = RefCell::default();
    static SAVING: Waiting<PathBuf, bool> = RefCell::default();
}

fn next() -> u64 {
    NEXT.replace(NEXT.get() + 1)
}

/// Pages learn their profile's choices again at the next `pump`.
pub fn changed() {
    CHANGED.set(true);
    thread::wake();
}

pub fn take_changed() -> bool {
    CHANGED.take()
}

/// The number a view's `download` goes by until its first report, which `done` hears.
pub fn asks(done: impl FnOnce(Result<u64, String>) + 'static) -> u64 {
    let request = next();
    ASKED.with_borrow_mut(|asked| asked.insert(request, Box::new(done)));
    request
}

/// Runs `done` once a page is written to `path`, or was not.
pub fn saves(path: PathBuf, done: impl FnOnce(bool) + 'static) {
    SAVING.with_borrow_mut(|saving| saving.insert(path, Box::new(done)));
}

/// Tells the shell what `data` says of a download page `tab` started.
pub fn report(tab: &str, data: &Value) {
    let text = |k: &str| data[k].as_str().unwrap_or_default().to_owned();
    let path = PathBuf::from(text("path"));
    let (name, state) = (text("id"), text("state"));
    let answer = data["request"].as_u64().and_then(|request| ASKED.with_borrow_mut(|asked| asked.remove(&request)));
    if state == "finished" || state == "failed" {
        let saved = SAVING.with_borrow_mut(|saving| saving.remove(&path));
        if let Some(done) = saved {
            return done(state == "finished");
        }
    }
    let page = view::of_page(tab);
    let known = TRANSFERS.with_borrow(|all| all.iter().find(|(_, t)| t.name == name).map(|(id, _)| *id));
    let id = match (known, &page) {
        (Some(id), _) => id,
        (None, Some(page)) if state == "started" => {
            let (id, retry) = (next(), data["retry"].as_str().and_then(|u| Url::parse(u).ok()));
            let started = SystemTime::now();
            let new = Transfer { name, store: page.store(), sink: page.downloads(), retry, path: PathBuf::new(), done: 0, total: None, started };
            TRANSFERS.with_borrow_mut(|all| all.insert(id, new));
            id
        }
        // The tab closed before the download had a place.
        (None, None) if state == "started" => return thread::run(move || session::cancel(&name)),
        (None, _) => {
            let message = text("message");
            if let Some(answer) = answer {
                answer(Err(message.clone()));
            }
            if let Some(page) = &page {
                page.say(Event::DownloadFailed { id: None, message });
                only_downloaded(data, page);
            }
            return;
        }
    };
    if let Some(answer) = answer {
        answer(Ok(id));
    }
    if state == "flagged" {
        return match &page {
            Some(page) => page.say(Event::Prompt(flagged(name_of(id), data))),
            None => cancel(id),
        };
    }
    let ended = matches!(&*state, "finished" | "failed");
    let event = TRANSFERS.with_borrow_mut(|all| {
        let t = all.get_mut(&id)?;
        if !path.as_os_str().is_empty() {
            t.path = path;
        }
        t.done = data["done"].as_u64().unwrap_or(t.done);
        t.total = data["total"].as_u64().or(t.total);
        // One that waits for the user's answer has no place yet.
        let placed = !t.path.as_os_str().is_empty();
        let event = match &*state {
            "finished" => Some(Event::DownloadFinished {
                id,
                url: data["url"].as_str().and_then(|u| Url::parse(u).ok()),
                path: t.path.clone(),
                started: t.started,
                quarantined: data["quarantined"].as_bool() == Some(true),
            }),
            "failed" if data["cancelled"].as_bool() == Some(true) => Some(Event::DownloadCancelled(id)),
            "failed" => Some(Event::DownloadFailed { id: Some(id), message: text("message") }),
            _ => placed.then(|| Event::DownloadProgress { id, retry: t.retry.clone(), path: t.path.clone(), done: t.done, total: t.total, paused: false }),
        };
        let sink = t.sink.clone();
        if ended {
            all.remove(&id);
        }
        Some((sink, event?))
    });
    if let Some((sink, event)) = event {
        sink(event);
    }
    if let Some(page) = &page {
        only_downloaded(data, page);
    }
}

fn only_downloaded(data: &Value, page: &view::WebView) {
    if data["only"].as_bool() == Some(true) {
        page.say(Event::OnlyDownloaded);
    }
}

fn name_of(id: u64) -> String {
    TRANSFERS.with_borrow(|all| all.get(&id).map(|t| t.name.clone())).unwrap_or_default()
}

fn flagged(id: String, data: &Value) -> Prompt {
    let text = |k: &str| data[k].as_str().unwrap_or_default().to_owned();
    let (origin, kind) = (text("origin"), PromptKind::MaliciousDownload { file: text("name") });
    let message = Url::parse(&origin).map(|from| engine::downloads::malware_warning(&from)).unwrap_or_default();
    let answer = move |given: Option<_>| {
        let keep = given.is_some();
        if !keep {
            TRANSFERS.with_borrow_mut(|all| all.retain(|_, t| t.name != id));
        }
        thread::run(move || session::keep(&id, keep));
    };
    Prompt::answered(origin, None, false, message, kind, Box::new(answer), Rc::default())
}

fn cancel(id: u64) {
    let name = name_of(id);
    thread::run(move || session::cancel(&name));
}

/// Rule lists by the name WebKit keeps them under; `linux/webkit` holds the bundle's itself, and an
/// extension's come with their id and source.
pub struct FilterLists(Option<(String, String)>);

impl FilterLists {
    pub fn look_up(name: &str, key: &str, count: usize, done: impl FnOnce(Result<FilterLists, String>) + 'static) {
        let (name, key) = (name.to_owned(), key.to_owned());
        let find = move |reply: thread::Reply<Result<(), String>>| {
            tarn_webkit::filters::when_groups_ready(Box::new(move || {
                if tarn_webkit::filters::is_ready(&name, &key, count) {
                    reply.send(Ok(()));
                }
            }));
        };
        thread::ask(Err("not compiled".to_owned()), find, move |found| done(found.map(|()| FilterLists(None))));
    }

    /// Only the lists of the bundle and an extension's: what the user hid goes to the pages as it is.
    pub fn compile(name: &str, key: &str, chunks: Vec<String>, done: impl FnOnce(Result<FilterLists, String>) + 'static) {
        use shield::groups::{GROUPS, Group, YOUTUBE_GROUP};
        let Some(name) = GROUPS.into_iter().chain([YOUTUBE_GROUP]).find(|group| *group == name) else {
            let (Some(install), Some(source)) = (name.strip_prefix(EXTENSION), chunks.into_iter().next()) else { return done(Ok(FilterLists(None))) };
            let id = format!("tarn-ext-{install}-{}", &key[..16.min(key.len())]);
            let list = (id.clone(), source.clone());
            let build = move |reply: thread::Reply<bool>| ext::compile_rules(id, source, move |built| reply.send(built));
            return thread::ask(false, build, move |built| done(if built { Ok(FilterLists(Some(list))) } else { Err("WebKit refused them".to_owned()) }));
        };
        let group = Group { name, key: key.to_owned(), chunks };
        let build = move |reply: thread::Reply<Result<(), String>>| {
            tarn_webkit::filters::stage(vec![group], move |staged| {
                if staged.is_ok() {
                    tarn_webkit::filters::commit();
                }
                reply.send(staged);
            });
        };
        thread::ask(Err("WebKit does not run".to_owned()), build, move |built| done(built.map(|()| FilterLists(None))));
    }

    /// `compile` puts these in place of the installed lists at once; a later start loads them without compiling them again.
    pub fn compile_beside(name: &str, key: &str, chunks: Vec<String>, done: impl FnOnce(Result<FilterLists, String>) + 'static) {
        Self::compile(name, key, chunks, done);
    }

    /// `filters::commit` removed the lists it replaced.
    pub fn keep_only(_: &str, _: &str) {}

    pub fn remove(_: &str) {}
}

#[cfg(test)]
impl FilterLists {
    pub fn of_extension(id: &str, source: &str) -> Self {
        FilterLists(Some((id.to_owned(), source.to_owned())))
    }
}

/// How many installs' scripts and rules the pages of `data` get.
#[cfg(test)]
pub fn extension_parts(data: &DataStore) -> (usize, usize) {
    (super::extend::count(&data.key), data.extension_rules.borrow().len())
}

/// What the shell calls an extension's rules by, before the install's id.
const EXTENSION: &str = "tarn-ext.";

pub struct DataStore {
    key: StoreKey,
    extension_rules: RefCell<BTreeMap<String, (String, String)>>,
    sink: Sink,
    choices: Choices,
    cert_exceptions: engine::cert::Exceptions,
}

macro_rules! chosen {
    ($($method:ident($($arg:ty),*);)*) => {
        impl DataStore {
            $(pub fn $method(&self $(, _: $arg)*) {
                changed();
            })*
        }
    };
}

chosen! {
    set_rule_lists(&str, Option<&FilterLists>, bool);
    set_site_styles(&[(String, String)]);
    set_site_scripts(&[(String, String)]);
    set_page_script(Option<&str>);
    set_safe_browsing(bool);
    set_sort_downloads(bool);
}

impl DataStore {
    fn new(key: StoreKey, sink: Sink) -> Self {
        DataStore { key, extension_rules: RefCell::default(), sink, choices: Choices::default(), cert_exceptions: Default::default() }
    }

    pub fn ephemeral(sink: Sink) -> Option<Self> {
        Some(DataStore::new(StoreKey::Ephemeral(next().to_string()), sink))
    }

    pub fn key(&self) -> &StoreKey {
        &self.key
    }

    pub fn sink(&self) -> Sink {
        self.sink.clone()
    }

    pub fn follow(&self, choices: impl Fn() -> Option<Props> + 'static) {
        *self.choices.borrow_mut() = Some(Rc::new(choices));
    }

    /// What the pages of this data are told of the profile's choices now; nothing until it follows one.
    pub fn choices(&self) -> impl Fn() -> Option<Props> + use<> {
        let choices = self.choices.clone();
        move || {
            let now = choices.borrow().clone();
            now.and_then(|choices| choices())
        }
    }

    pub fn wipe_persistent(uuid: &str) {
        Self::delete_persistent(uuid, |_| {});
    }

    pub fn delete_persistent(uuid: &str, done: impl FnOnce(bool) + 'static) {
        let root = tarn_webkit::data::root();
        let Some(folder) = tarn_webkit::data::store_dir(&root, uuid) else { return done(false) };
        let gone = move || folder.symlink_metadata().is_err();
        let key = StoreKey::Persistent(uuid.to_owned());
        // A download that still runs may write there again, so the next launch empties it once more.
        let done = move |gone: bool| done(gone && !TRANSFERS.with_borrow(|all| all.values().any(|t| t.store == key)));
        if thread::display().is_none() {
            tarn_webkit::data::wipe(&root, uuid);
            return done(gone());
        }
        let wipe = Wipe { key: StoreKey::Persistent(uuid.to_owned()), remove: Some(uuid.to_owned()) };
        thread::ask(false, move |reply| session::wipe_then(wipe, move || reply.send(gone())), done);
    }

    pub fn cert_exceptions(&self) -> engine::cert::Exceptions {
        self.cert_exceptions.clone()
    }

    pub fn set_extensions(&self, _: &[extensions::Enabled], _: &[String], _: ShieldLevel) {}

    pub fn set_extension_rule_lists(&self, name: &str, lists: Option<&FilterLists>) {
        let StoreKey::Persistent(store) = &self.key else { return };
        let mut rules = self.extension_rules.borrow_mut();
        match lists.and_then(|l| l.0.clone()) {
            Some(list) => rules.insert(name.to_owned(), list),
            None => rules.remove(name),
        };
        ext::set_rules(store.clone(), rules.values().cloned().collect());
    }

    pub fn open_extension_popup(&self, _: &extensions::Extension, _: Option<(f64, f64)>) {}
    pub fn open_extension_options(&self, _: &extensions::Extension) {}

    pub fn running_extensions(&self) -> Vec<String> {
        Vec::new()
    }

    pub fn remove_extension(&self, _: &str, done: impl FnOnce() + 'static) {
        done();
    }

    pub fn remove_extension_data(&self, done: impl FnOnce() + 'static) {
        done();
    }

    pub fn wipe_extensions(_: &str) {}

    /// WebKitGTK cannot pause a download.
    pub fn pause_download(&self, _: u64) {}
    pub fn resume_download(&self, _: u64) {}

    pub fn cancel_download(&self, id: u64) {
        if TRANSFERS.with_borrow(|all| all.get(&id).is_some_and(|t| t.store == self.key)) {
            cancel(id);
        }
    }

    pub fn quit_downloads(&self) {
        let mine: Vec<u64> = TRANSFERS.with_borrow(|all| all.iter().filter(|(_, t)| t.store == self.key).map(|(id, _)| *id).collect());
        mine.into_iter().for_each(cancel);
    }

    pub fn clear_cache(&self) {
        let key = self.key.clone();
        thread::run(move || session::clear_cache_of(&key));
    }

    pub fn remove_all_data(&self, done: impl FnOnce() + 'static) {
        let key = self.key.clone();
        thread::ask((), move |reply| session::clear_then(&key, move || reply.send(())), move |()| done());
    }

    pub fn clear_site_data(&self, host: &str, done: impl FnOnce(usize) + 'static) {
        let (key, host) = (self.key.clone(), host.to_owned());
        let clear = move |reply: thread::Reply<usize>| {
            session::acquire(&key);
            session::clear_site(&key, &host, move |records| reply.send(records));
        };
        thread::ask(0, clear, done);
    }

    pub fn set_cookie(&self, cookie: &Cookie, done: impl FnOnce(bool) + 'static) {
        let (key, cookie) = (self.key.clone(), cookie.clone());
        thread::ask(false, move |reply| session::set_cookie(&key, &cookie, move |written| reply.send(written)), done);
    }

    pub fn delete_cookie(&self, cookie: &Cookie, done: impl FnOnce() + 'static) {
        let (key, cookie) = (self.key.clone(), cookie.clone());
        thread::ask((), move |reply| session::delete_cookie(&key, &cookie, move || reply.send(())), move |()| done());
    }

    pub fn cookies(&self, done: impl FnOnce(Vec<Cookie>) + 'static) {
        let key = self.key.clone();
        thread::ask(Vec::new(), move |reply| session::cookies(&key, move |cookies| reply.send(cookies)), done);
    }
}

impl Drop for DataStore {
    fn drop(&mut self) {
        if !matches!(self.key, StoreKey::Persistent(_)) {
            self.quit_downloads();
            let key = self.key.clone();
            thread::run(move || session::release(&key));
        }
    }
}

impl WebsiteData for DataStore {
    type RuleLists = FilterLists;

    fn persistent(uuid: &str, _: &str, downloads: Sink) -> Option<Self> {
        Some(DataStore::new(StoreKey::Persistent(uuid.to_owned()), downloads))
    }

    fn ephemeral(downloads: Sink) -> Option<Self> {
        DataStore::ephemeral(downloads)
    }

    fn wipe_persistent(uuid: &str) {
        DataStore::wipe_persistent(uuid);
    }

    fn import_cookies(&self, cookies: Vec<Cookie>, now: i64, done: Box<dyn FnOnce(usize, usize)>) {
        let (key, total) = (self.key.clone(), cookies.len());
        let import = move |reply: thread::Reply<(usize, usize)>| {
            let counted = session::import_cookies(&key, cookies, now);
            gtk4::glib::MainContext::default().spawn_local(async move {
                if let Ok(counts) = counted.await {
                    reply.send(counts);
                }
            });
        };
        thread::ask((0, total), import, move |(written, refused)| done(written, refused));
    }
}

/// `request` for a view's `download` command.
pub fn download_args(url: &Url, name: Option<&str>, request: u64) -> Value {
    json!({ "url": url.as_str(), "name": name, "request": request })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_store_a_download_still_runs_in_is_not_told_gone() {
        let store = "still-downloading";
        let deleted = || {
            let told = Rc::new(Cell::new(None));
            let tell = told.clone();
            DataStore::delete_persistent(store, move |gone| tell.set(Some(gone)));
            told.get()
        };
        let sink: Sink = Rc::new(|_| {});
        let store_key = StoreKey::Persistent(store.into());
        let running =
            Transfer { name: "a".into(), store: store_key, sink, retry: None, path: PathBuf::new(), done: 0, total: None, started: SystemTime::now() };
        TRANSFERS.with_borrow_mut(|all| all.insert(1, running));
        assert_eq!(deleted(), Some(false), "the next launch empties it again");
        TRANSFERS.with_borrow_mut(HashMap::clear);
        assert_eq!(deleted(), Some(true));
    }
}
