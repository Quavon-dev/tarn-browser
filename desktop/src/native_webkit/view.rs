// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A tab's WebKitGTK page as the shell holds it: calls go to GTK's thread, answers come back in
//! `pump`.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::rc::{Rc, Weak};

use browser_core::page_history;
use engine::osr::{Cursor, Key, Mods, PageFrame};
use engine::page_scripts::{MediaCommand, PageKeep, PipMode, kept, page_text_script};
use engine::tarn_ext::{Gate, PageEntries};
use engine::view_policy::{HistoryItem, SnapshotArea};
use engine::{Event, Features, Popup, agent_scripts};
use shield::ShieldLevel;
use tarn_page_display as screen;
use tarn_webkit::data::StoreKey;
use tarn_webkit::ext;
use tarn_webkit::serde_json::{Value, json};
use url::Url;

use super::data::{self, DataStore, Props};
use super::extend;
use super::thread::{self, Heard};
use crate::web::{Drawn, DrawnMenu, FilesAsk};

type Answer = Box<dyn FnOnce(&Value)>;
type Found = Box<dyn Fn(usize, Option<usize>)>;
/// What the page last said of itself.
#[derive(Default)]
struct Told {
    url: Option<Url>,
    title: String,
    loading: bool,
    playing: bool,
    process: Option<i32>,
    back: Vec<HistoryItem>,
    forward: Vec<HistoryItem>,
}

/// What a view is made for.
enum For {
    Page,
    /// A window a page opened, by its number on GTK's thread.
    Window(u64),
    /// An extension's own page (`own.rs`), which GTK's thread holds apart from the web's.
    Extension,
}

struct Inner {
    id: u64,
    extension: bool,
    told: RefCell<Told>,
    sent: RefCell<HashMap<&'static str, Value>>,
    asked: RefCell<HashMap<u64, Answer>>,
    seq: Cell<u64>,
    finding: RefCell<Option<Found>>,
    pressed: RefCell<Option<Rc<dyn Fn()>>>,
    zoom: Cell<f64>,
    scale: Cell<f64>,
    muted: Cell<bool>,
    focused: Cell<bool>,
    hidden: Cell<bool>,
    filtered: bool,
    cursor: Cell<Cursor>,
    /// Keys the page was given and left alone.
    left: RefCell<Vec<(i32, Mods)>>,
    /// The files let go over the page, and whether it left them to the shell.
    dropped: RefCell<Vec<PathBuf>>,
    files_left: Cell<bool>,
    notice: RefCell<Option<String>>,
    files: RefCell<Option<FilesAsk>>,
    /// What the page's menus show, by layer, and whether that changed since the shell took it.
    menus: RefCell<BTreeMap<u32, screen::Picture>>,
    menus_moved: Cell<bool>,
    accessible: RefCell<Option<String>>,
    composing: Cell<bool>,
    /// The site of the last pop-up refused that the user had clicked a link for.
    refused_link: RefCell<Option<Url>>,
    store: StoreKey,
    level: ShieldLevel,
    /// Which extension scripts may run in a frame; none run in a page without it.
    gate: RefCell<Option<Gate>>,
    /// The extensions' entries in the menu of the page at an address.
    entries: RefCell<Option<PageEntries>>,
    choices: Rc<dyn Fn() -> Option<Props>>,
    sink: Rc<dyn Fn(Event)>,
    downloads: Rc<dyn Fn(Event)>,
}

thread_local! {
    static VIEWS: RefCell<HashMap<u64, Weak<Inner>>> = RefCell::default();
    static NEXT: Cell<u64> = const { Cell::new(1) };
}

#[derive(Clone)]
pub struct WebView(Rc<Inner>);

/// A window WebKitGTK made for a page, by its number on GTK's thread until a tab takes it over.
struct Window {
    id: Option<u64>,
    opener: Rc<Inner>,
}

impl Drop for Window {
    fn drop(&mut self) {
        if let Some(id) = self.id {
            thread::run(move || tarn_webkit::drop_popup(id));
        }
    }
}

/// Hears clicks in the page for as long as it lives.
pub struct EventMonitor(Weak<Inner>);

impl Drop for EventMonitor {
    fn drop(&mut self) {
        if let Some(inner) = self.0.upgrade() {
            inner.pressed.take();
        }
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        VIEWS.with_borrow_mut(|views| views.remove(&self.id));
        if self.extension { thread::close_own(self.id) } else { thread::close(self.id) }
    }
}

fn text(data: &Value, name: &str) -> String {
    data[name].as_str().unwrap_or_default().to_owned()
}

fn png(data: &Value) -> Option<Vec<u8>> {
    data["png"].as_str()?.strip_prefix("data:image/png;base64,").map(gtk4::glib::base64_decode)
}

/// The key a page left alone, as the shell sent it.
fn left(data: &Value) -> Option<(i32, Mods)> {
    let key = match data["key"].as_str()? {
        "Return" | "KP_Enter" => Key::Enter,
        "BackSpace" => Key::Backspace,
        "Delete" => Key::Delete,
        "Tab" | "ISO_Left_Tab" => Key::Tab,
        "Escape" => Key::Escape,
        "Left" => Key::Left,
        "Right" => Key::Right,
        "Up" => Key::Up,
        "Down" => Key::Down,
        "Home" => Key::Home,
        "End" => Key::End,
        "Page_Up" => Key::PageUp,
        "Page_Down" => Key::PageDown,
        _ => Key::Shortcut(data["text"].as_str()?.chars().next()?),
    };
    let held = |n: usize| data["mods"][n].as_bool() == Some(true);
    Some((key.code(), Mods { shift: held(0), ctrl: held(1), alt: held(2), cmd: held(3) }))
}

fn cursor(name: &str) -> Cursor {
    match name {
        "pointer" => Cursor::Hand,
        "text" | "vertical-text" => Cursor::Text,
        "wait" => Cursor::Wait,
        "progress" => Cursor::Progress,
        "crosshair" | "cell" => Cursor::Crosshair,
        "move" | "all-scroll" => Cursor::Move,
        "not-allowed" | "no-drop" => Cursor::NotAllowed,
        "col-resize" | "ew-resize" | "e-resize" | "w-resize" => Cursor::ResizeColumn,
        "row-resize" | "ns-resize" | "n-resize" | "s-resize" => Cursor::ResizeRow,
        "grab" => Cursor::Grab,
        "grabbing" => Cursor::Grabbing,
        "help" => Cursor::Help,
        _ => Cursor::Pointer,
    }
}

impl Inner {
    fn command(&self, name: &'static str, args: Value) {
        if !self.extension {
            thread::command(self.id, name, args);
        }
    }

    fn set(&self, name: &'static str, value: Value) {
        if !self.extension && self.sent.borrow().get(name) != Some(&value) {
            self.sent.borrow_mut().insert(name, value.clone());
            thread::set_prop(self.id, name, value);
        }
    }

    fn gated(&self) -> bool {
        self.sent.borrow().get("agentSites").is_some_and(Value::is_array)
    }

    fn next(&self) -> u64 {
        self.seq.set(self.seq.get() + 1);
        self.seq.get()
    }

    fn ask(&self, name: &'static str, mut args: Value, done: impl FnOnce(&Value) + 'static) {
        let seq = self.next();
        args["seq"] = seq.into();
        self.asked.borrow_mut().insert(seq, Box::new(done));
        self.command(name, args);
    }

    fn refresh(&self) {
        (self.choices)().into_iter().flatten().for_each(|(name, value)| self.set(name, value));
    }

    fn read_history(&self) {
        for back in [true, false] {
            self.command(page_history::READ, json!({ "back": back }));
        }
    }

    fn files_ask(&self, data: &Value) -> FilesAsk {
        let (view, extension, id) = (self.id, self.extension, data["id"].clone());
        let types = data["types"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect();
        FilesAsk::new(data["multiple"].as_bool() == Some(true), types, move |files| {
            let files: Vec<_> = files.iter().filter_map(|f| f.to_str()).collect();
            let args = json!({ "id": id, "files": files });
            if extension { ext::answer_files(view, args) } else { thread::command(view, "files", args) }
        })
    }

    fn hear(self: &Rc<Self>, name: &str, data: &Value) {
        if let Some(done) = data["seq"].as_u64().and_then(|seq| self.asked.borrow_mut().remove(&seq)) {
            return done(data);
        }
        {
            let mut told = self.told.borrow_mut();
            match name {
                "started" => told.loading = true,
                "stopped" | "failed" | "certificate_error" | "crashed" => told.loading = false,
                "committed" | "finished" => {
                    told.url = data["url"].as_str().and_then(|u| Url::parse(u).ok());
                    told.title = text(data, "title");
                    told.loading = name == "committed";
                }
                "title" => told.title = text(data, "title"),
                "playing" => told.playing = data["playing"].as_bool() == Some(true),
                "process" => told.process = data["pid"].as_i64().and_then(|pid| pid.try_into().ok()),
                page_history::LIST => {
                    if let Some((back, items)) = page_history::parse(data) {
                        *(if back { &mut told.back } else { &mut told.forward }) = items;
                    }
                }
                _ => {}
            }
        }
        match name {
            "committed" | "finished" => {
                if name == "committed" {
                    *self.accessible.borrow_mut() = Some(String::new());
                }
                self.read_history();
            }
            "found" => {
                if let Some(found) = &*self.finding.borrow() {
                    found(data["matched"].as_u64().unwrap_or_default() as usize, None);
                }
            }
            "filesLeft" => self.files_left.set(true),
            "files" => {
                let ask = self.files_ask(data);
                // A page nobody sees gets none.
                *self.files.borrow_mut() = (self.extension || !self.hidden.get()).then_some(ask);
            }
            "notice" => *self.notice.borrow_mut() = Some(text(data, "message")),
            "keyLeft" => self.left.borrow_mut().extend(left(data)),
            "accessible" => *self.accessible.borrow_mut() = Some(text(data, "address")),
            "cursor" => self.cursor.set(cursor(data["name"].as_str().unwrap_or_default())),
            "searchSelection" => {
                let sink = self.sink.clone();
                self.ask("readSelection", json!({}), move |data| sink(Event::SearchSelection(text(data, "text"))));
            }
            "blocked" if data["popup"].as_bool() == Some(true) => {
                let link = data["reason"].as_str() == Some("local_network") && data["clicked"].as_bool() == Some(true);
                *self.refused_link.borrow_mut() = data["url"].as_str().filter(|_| link).and_then(|u| Url::parse(u).ok());
            }
            "popup" if data["view"].is_u64() => {
                let window = Window { id: data["view"].as_u64(), opener: self.clone() };
                // Dropped with the agent's session it was opened in.
                if data["agent"].as_bool() == Some(true) && !self.gated() {
                    return;
                }
                let url = data["url"].as_str().and_then(|u| Url::parse(u).ok());
                (self.sink)(Event::Popup(Popup { url, link: data["link"].as_bool() == Some(true), page: Box::new(window) }));
            }
            "pressed" => {
                let pressed = self.pressed.borrow().clone();
                pressed.iter().for_each(|pressed| pressed());
            }
            _ => {}
        }
        let (id, page) = (self.id, self.told.borrow().url.clone());
        if let Some(event) = super::event::typed(name, data, page.as_ref(), move |answer| thread::command(id, "answer", answer)) {
            (self.sink)(event);
        }
    }
}

fn view(id: u64) -> Option<Rc<Inner>> {
    VIEWS.with_borrow(|views| views.get(&id).and_then(Weak::upgrade))
}

/// The view of the page GTK's thread calls `tab`, while it is open.
pub fn of_page(tab: &str) -> Option<WebView> {
    view(tab.strip_prefix("page-")?.parse().ok()?).map(WebView)
}

/// Hands every view what its page said, and every page what its profile chose since.
pub fn pump() {
    for heard in thread::take() {
        match heard {
            Heard::View { view: id, name, data } => {
                if let Some(inner) = view(id) {
                    inner.hear(&name, &data);
                }
            }
            Heard::Download(tab, data) => data::report(&tab, &data),
            Heard::Frame(frame) => {
                let gate = of_page(&frame.tab).and_then(|page| page.0.gate.borrow().clone());
                ext::answer(frame.request, extend::allowed(gate, &frame));
            }
            Heard::Own(id, said) => super::own::hear(id, said),
            Heard::Answer(..) => {}
        }
    }
    if data::take_changed() {
        let open: Vec<Rc<Inner>> = VIEWS.with_borrow(|views| views.values().filter_map(Weak::upgrade).collect());
        open.iter().for_each(|inner| inner.refresh());
    }
    copy_out();
}

/// Puts what a page copied on the system's clipboard.
fn copy_out() {
    let Some(copied) = thread::display().and_then(screen::Display::copied) else { return };
    let offer = copied.into_iter().fold(rune::ClipboardOffer::new(), |offer, (format, bytes)| offer.mime(format, bytes));
    if let Err(why) = rune::clipboard::clipboard_write_formats(offer) {
        eprintln!("tarn: nothing was copied: {why:?}");
    }
}

/// Lets a page paste what the system's clipboard holds; it is read only once one does.
fn offer_clipboard(display: &screen::Display) {
    let formats = with_plain_text(rune::clipboard::clipboard_available_formats());
    display.offer(formats, std::sync::Arc::new(rune::clipboard::clipboard_read_format));
}

/// Older X11 programs name their text only `UTF8_STRING`, which GTK does not take from a Wayland display.
fn with_plain_text(mut formats: Vec<String>) -> Vec<String> {
    const TEXT: &str = "text/plain;charset=utf-8";
    if formats.iter().any(|f| f == "UTF8_STRING") && !formats.iter().any(|f| f == TEXT) {
        formats.push(TEXT.to_owned());
    }
    formats
}

const LINKS: &str = "text/uri-list";

/// What a page drags as another app may get it: a web address, a picture or text.
fn dragged(data: &[(String, Vec<u8>)]) -> rune::DragItem {
    let held = |format: &str| data.iter().find(|(f, _)| f == format).map(|(_, bytes)| bytes.as_slice());
    let words = |format: &str| held(format).map(|b| String::from_utf8_lossy(b).into_owned());
    let mut item = rune::DragItem::new();
    let link = words(LINKS).and_then(|list| list.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with('#')).and_then(|l| Url::parse(l).ok()));
    if let Some(link) = link.filter(|u| matches!(u.scheme(), "http" | "https" | "mailto" | "tel")) {
        item = item.url(link);
    }
    if let Some(png) = held("image/png") {
        item = item.png(png);
    }
    match words("text/plain;charset=utf-8") {
        Some(text) => item.text(text),
        None => item,
    }
}

fn screen_mods(mods: Mods) -> screen::Mods {
    screen::Mods { shift: mods.shift, ctrl: mods.ctrl, alt: mods.alt, meta: mods.cmd }
}

impl WebView {
    /// A page of `data` at `level`, which follows its profile's choices.
    pub fn new(data: &DataStore, level: ShieldLevel, features: Features, sink: Rc<dyn Fn(Event)>) -> Option<WebView> {
        thread::display()?;
        Self::made(data.key().clone(), Rc::new(data.choices()), data.sink(), level, features, sink, For::Page)
    }

    /// The view of an extension's own page of `store`, whose events come through `own::hear`.
    pub fn for_extension(store: StoreKey, level: ShieldLevel) -> Option<WebView> {
        thread::display()?;
        let features = Features { filtered: true, extensions: false };
        Self::made(store, Rc::new(|| None), Rc::new(|_| {}), level, features, Rc::new(|_| {}), For::Extension)
    }

    /// Takes over a window a page opened, with the store and rules of that page's view.
    pub fn adopt(popup: Popup, _: &super::Host, _: bool, sink: Rc<dyn Fn(Event)>) -> Option<WebView> {
        thread::display()?;
        let mut window = popup.page.downcast::<Window>().ok()?;
        let from = window.opener.clone();
        let features = Features { filtered: from.filtered, extensions: false };
        let window = window.id.take().map_or(For::Page, For::Window);
        Self::made(from.store.clone(), from.choices.clone(), from.downloads.clone(), from.level, features, sink, window)
    }

    fn made(
        store: StoreKey,
        choices: Rc<dyn Fn() -> Option<Props>>,
        downloads: Rc<dyn Fn(Event)>,
        level: ShieldLevel,
        features: Features,
        sink: Rc<dyn Fn(Event)>,
        made_for: For,
    ) -> Option<WebView> {
        let id = NEXT.get();
        NEXT.set(id + 1);
        let inner = Rc::new(Inner {
            id,
            extension: matches!(made_for, For::Extension),
            told: RefCell::default(),
            sent: RefCell::default(),
            asked: RefCell::default(),
            seq: Cell::new(0),
            finding: RefCell::default(),
            pressed: RefCell::default(),
            zoom: Cell::new(1.0),
            scale: Cell::new(1.0),
            muted: Cell::new(false),
            focused: Cell::new(false),
            hidden: Cell::new(true),
            filtered: features.filtered,
            cursor: Cell::default(),
            left: RefCell::default(),
            dropped: RefCell::default(),
            files_left: Cell::default(),
            notice: RefCell::default(),
            files: RefCell::default(),
            menus: RefCell::default(),
            menus_moved: Cell::new(false),
            accessible: RefCell::default(),
            composing: Cell::new(false),
            refused_link: RefCell::default(),
            level,
            gate: RefCell::default(),
            entries: RefCell::default(),
            store,
            choices,
            sink,
            downloads,
        });
        VIEWS.with_borrow_mut(|views| views.insert(id, Rc::downgrade(&inner)));
        if inner.extension {
            return Some(WebView(inner));
        }
        thread::open(id);
        if let For::Window(window) = made_for {
            inner.told.borrow_mut().loading = true;
            thread::run(move || tarn_webkit::take_popup(window, &thread::page(id)));
        }
        inner.set("tab", thread::page(id).into());
        inner.set("openers", true.into());
        inner.set("cards", true.into());
        inner.set("extensions", false.into());
        inner.set("profile", inner.store.prop().into());
        inner.set("level", level.as_str().into());
        inner.set("filtered", features.filtered.into());
        inner.refresh();
        Some(WebView(inner))
    }

    pub fn store(&self) -> StoreKey {
        self.0.store.clone()
    }

    pub fn gate_extensions(&self, gate: Gate) {
        *self.0.gate.borrow_mut() = Some(gate);
        self.0.set("extensions", true.into());
    }

    pub fn menu_entries(&self, entries: PageEntries) {
        *self.0.entries.borrow_mut() = Some(entries);
    }

    /// Hands the page its extensions' entries as they are now, before its menu opens.
    fn list_entries(&self) {
        if let (Some(entries), Some(url)) = (&*self.0.entries.borrow(), self.url()) {
            self.0.set("extensionMenu", entries(&url));
        }
    }

    pub fn id(&self) -> u64 {
        self.0.id
    }

    pub fn downloads(&self) -> Rc<dyn Fn(Event)> {
        self.0.downloads.clone()
    }

    pub fn say(&self, event: Event) {
        (self.0.sink)(event);
    }

    fn open(&self, url: &Url, link: Option<Option<&Url>>, file: bool) {
        self.0.refresh();
        self.0.told.borrow_mut().loading = true;
        let seq = self.0.next();
        let from = link.flatten().map(Url::as_str);
        self.0.set("load", json!({ "url": url.as_str(), "seq": seq, "link": link.is_some(), "from": from, "file": file }));
    }

    pub fn load(&self, url: &Url) {
        self.open(url, None, false);
    }

    pub fn load_file(&self, url: &Url) {
        self.open(url, None, true);
    }

    pub fn load_link(&self, url: &Url, from: Option<&Url>) {
        self.open(url, Some(from), false);
    }

    /// The user's word makes it a load of their own.
    pub fn load_anyway(&self, url: &Url, _: &engine::nav_policy::OpenedAnyway) {
        self.load(url);
    }

    pub fn load_apart(&self, url: &Url, _: Option<&[u8]>, _: Option<&engine::nav_policy::OpenedAnyway>) {
        self.load(url);
    }

    pub fn on_kept_back(&self, _: impl Fn(Url) + 'static) {}

    pub fn kept_back(&self, _: &Url) -> bool {
        false
    }

    pub fn cover(&self, covered: bool) {
        self.0.command("cover", json!({ "on": covered }));
    }

    /// Whether the pop-up just refused was a link into the local network the user clicked; says so once.
    pub fn take_refused_link(&self, url: &Url) -> bool {
        self.0.refused_link.take().as_ref() == Some(url)
    }

    pub fn opened_by(&self, opener: &WebView) {
        self.0.set("burstsOf", thread::page(opener.0.id).into());
    }

    /// Makes it a page nobody sees, which began as a link to `url`.
    pub fn hide(&self, url: &Url) {
        self.0.set("hidden", url.as_str().into());
    }

    /// Whether Shield's rules apply to the page it was made for.
    pub fn filtered(&self) -> bool {
        self.0.filtered
    }

    pub fn download(&self, url: &Url, name: Option<&str>, done: impl FnOnce(Result<u64, String>) + 'static) {
        self.0.command("download", data::download_args(url, name, data::asks(done)));
    }

    fn step(&self, name: &'static str) {
        self.0.refresh();
        self.0.command(name, json!({}));
    }

    pub fn back(&self) {
        self.step("back");
    }

    pub fn forward(&self) {
        self.step("forward");
    }

    pub fn reload(&self) {
        self.step("reload");
    }

    pub fn reload_from_origin(&self) {
        self.step("reloadFromOrigin");
    }

    pub fn stop(&self) {
        self.0.command("stop", json!({}));
    }

    pub fn history_list(&self, back: bool) -> Vec<HistoryItem> {
        let told = self.0.told.borrow();
        if back { told.back.clone() } else { told.forward.clone() }
    }

    pub fn go_to_history(&self, offset: i32, url: &Url) {
        self.0.refresh();
        self.0.command(page_history::GO, json!({ "offset": offset, "url": url.as_str() }));
    }

    pub fn url(&self) -> Option<Url> {
        self.0.told.borrow().url.clone()
    }

    pub fn committed_url(&self) -> Option<Url> {
        self.url()
    }

    pub fn title(&self) -> String {
        self.0.told.borrow().title.clone()
    }

    pub fn is_loading(&self) -> bool {
        self.0.told.borrow().loading
    }

    pub fn process_id(&self) -> Option<i32> {
        self.0.told.borrow().process
    }

    pub fn zoom(&self) -> f64 {
        self.0.zoom.get()
    }

    pub fn set_zoom(&self, zoom: f64) {
        self.0.zoom.set(engine::view_policy::zoom_factor(zoom));
        self.0.command("zoom", json!({ "factor": zoom }));
    }

    pub fn is_muted(&self) -> bool {
        self.0.muted.get()
    }

    pub fn set_muted(&self, muted: bool) {
        self.0.muted.set(muted);
        self.0.set("muted", muted.into());
    }

    /// `Drawn::set_hidden` says which pages show.
    pub fn set_visible(&self, _: bool) {}

    pub fn set_dark(&self, dark: bool) {
        thread::run(move || {
            if let Some(settings) = gtk4::Settings::default() {
                settings.set_gtk_application_prefer_dark_theme(dark);
            }
        });
    }

    pub fn set_search_menu(&self, label: Option<String>) {
        self.0.set("searchMenu", label.into());
    }

    pub fn set_page_entries(&self, on: bool) {
        self.0.set("pageEntries", on.into());
    }

    pub fn set_plain_menu(&self) {}
    pub fn set_frame(&self, _: f64, _: f64, _: f64, _: f64) {}
    pub fn set_frame_within(&self, _: f64, _: f64, _: f64, _: f64, _: (f64, f64)) {}
    /// WebKitGTK has no passkeys.
    pub fn set_passkeys(&self, _: bool) {}
    pub fn drop_back_forward_cache(&self) {}

    /// Only one engine shows pages here, so nothing moves to another.
    pub fn read_storage(&self, done: impl FnOnce(Option<engine::handover::Storage>)) {
        done(None);
    }

    pub fn hand_over(&self, _: engine::handover::Storage) {}

    pub fn interaction_state(&self) -> Option<Vec<u8>> {
        None
    }

    pub fn restore_interaction_state(&self, _: &[u8], url: Option<&Url>) {
        if let Some(url) = url {
            self.load(url);
        }
    }

    pub fn page_colour(&self) -> Option<u32> {
        None
    }

    pub fn page_scale(&self, done: impl Fn(f64)) {
        done(1.0);
    }

    pub fn translation_step(&self, _: &engine::translation::Step, done: impl Fn(String)) {
        done(String::new());
    }

    /// The page as a PDF, through a file only the user can read and that goes at once.
    pub fn pdf(&self, done: impl Fn(Option<Vec<u8>>) + 'static) {
        let Some(file) = tarn_webkit::scratch::Page::new() else { return done(None) };
        self.0.command("pdf", json!({ "path": file.path() }));
        data::saves(file.path().to_owned(), move |saved| {
            let pdf = std::fs::read(file.path()).ok().filter(|_| saved);
            drop(file);
            done(pdf);
        });
    }

    pub fn set_gestures(&self, on: bool) {
        self.0.set("gestures", on.into());
    }

    pub fn set_inspectable(&self, on: bool) {
        self.0.set("inspectable", on.into());
    }

    pub fn toggle_inspector(&self) {
        self.0.command("toggleInspector", json!({}));
    }

    pub fn set_assistant_menu(&self, commands: Option<Vec<String>>) {
        self.0.set("assistantMenu", commands.map_or(Value::Null, Value::from));
    }

    pub fn set_agent_gate(&self, gate: Option<agent_scripts::Gate>) {
        if gate.is_none() || !self.0.gated() {
            self.0.set("agentSites", if gate.is_some() { json!([]) } else { Value::Null });
        }
    }

    pub fn keep_openers(&self, on: bool) {
        self.0.set("openers", on.into());
    }

    pub fn set_agent_sites(&self, sites: Option<&HashSet<String>>) {
        let mut sites: Vec<&str> = sites.into_iter().flatten().map(String::as_str).collect();
        sites.sort_unstable();
        self.0.set("agentSites", sites.into());
    }

    /// The address at which an extension's sign-in ends, which its page never loads.
    pub fn set_auth_redirect(&self, redirect: Option<&str>) {
        self.0.set("authRedirect", redirect.into());
    }

    pub fn print(&self) {
        self.0.command("print", json!({ "portal": true }));
    }

    pub fn find(&self, text: &str, backwards: bool, found: impl Fn(usize, Option<usize>) + 'static) {
        *self.0.finding.borrow_mut() = Some(Box::new(found));
        self.0.command("find", json!({ "text": text, "backwards": backwards }));
    }

    pub fn clear_find(&self) {
        self.0.finding.take();
        self.0.command("clearFind", json!({}));
    }

    pub fn find_text(&self, query: &str, done: impl Fn(Vec<String>) + 'static) {
        let list = |data: &Value| data["snippets"].as_array().into_iter().flatten().filter_map(|s| s.as_str()).map(str::to_owned).collect();
        self.0.ask("findText", json!({ "query": query }), move |data| done(list(data)));
    }

    fn read(&self, name: &'static str, args: Value, done: impl Fn(String) + 'static) {
        self.0.ask(name, args, move |data| done(text(data, "text")));
    }

    fn read_from(&self, name: &'static str, args: Value, done: impl Fn(String, String) + 'static) {
        self.0.ask(name, args, move |data| done(text(data, "url"), text(data, "text")));
    }

    /// Reads only while the page still shows `origin`'s site.
    fn read_at(&self, origin: &Url, name: &'static str, args: Value, done: impl Fn(String) + 'static) {
        let origin = origin.origin();
        self.read_from(name, args, move |url, text| {
            let same = Url::parse(&url).is_ok_and(|u| u.origin() == origin);
            done(if same { text } else { String::new() });
        });
    }

    pub fn article(&self, origin: &Url, probe: bool, done: impl Fn(String) + 'static) {
        self.read_at(origin, "readArticle", json!({ "probe": probe }), done);
    }

    pub fn page_text(&self, origin: &Url, max_chars: usize, done: impl Fn(String, String) + 'static) {
        self.read_from("agent", json!({ "body": page_text_script(origin, max_chars) }), done);
    }

    pub fn page_source(&self, origin: &Url, max_chars: usize, done: impl Fn(String) + 'static) {
        self.read_at(origin, "readSource", json!({ "maxChars": max_chars }), done);
    }

    pub fn json_text(&self, origin: &Url, max_bytes: usize, done: impl Fn(String) + 'static) {
        self.read_at(origin, "readJson", json!({ "maxBytes": max_bytes }), done);
    }

    pub fn icon_links(&self, origin: &Url, done: impl Fn(String) + 'static) {
        self.read_at(origin, "readIconLinks", json!({}), done);
    }

    pub fn live_items(&self, _: &Url, done: impl Fn(String, String) + 'static) {
        self.read_from("readLiveItems", json!({}), done);
    }

    pub fn fetch_icon(&self, origin: &Url, urls: &[Url], _: usize, done: impl Fn(String) + 'static) {
        let urls: Vec<&str> = urls.iter().map(Url::as_str).collect();
        self.read("fetchIcon", json!({ "page": origin.as_str(), "urls": urls }), done);
    }

    pub fn selected_text(&self, done: impl Fn(String, String) + 'static) {
        self.read_from("readSelection", json!({}), done);
    }

    pub fn media_state(&self, done: impl Fn(String) + 'static) {
        self.read("readMedia", json!({}), done);
    }

    pub fn media_playing(&self, done: impl Fn(bool) + 'static) {
        done(self.0.told.borrow().playing);
    }

    pub fn media_command(&self, command: MediaCommand) {
        self.0.command(
            "media",
            match command {
                MediaCommand::Play => json!({ "action": "play" }),
                MediaCommand::Pause => json!({ "action": "pause" }),
                MediaCommand::SeekBy(by) => json!({ "action": "seekBy", "seconds": by }),
            },
        );
    }

    pub fn meet_chat(&self, done: impl Fn(String) + 'static) {
        self.read("readMeet", json!({}), done);
    }

    pub fn meet_send(&self, text: &str, done: impl Fn(String) + 'static) {
        self.read("sendMeet", json!({ "text": text }), done);
    }

    pub fn page_keep(&self, done: impl Fn(Option<PageKeep>) + 'static) {
        self.read("readKeep", json!({}), move |text| done(kept(&text)));
    }

    pub fn ping(&self, done: impl Fn() + 'static) {
        self.0.ask("ping", json!({}), move |_| done());
    }

    pub fn scroll_to(&self, (x, y): (f64, f64)) {
        self.0.command("scrollTo", json!({ "x": x, "y": y }));
    }

    pub fn insert_text(&self, text: &str, done: impl Fn(String) + 'static) {
        self.0.ask("insertText", json!({ "text": text }), move |data| {
            done(if data["inserted"].as_bool() == Some(true) { "1".to_owned() } else { String::new() });
        });
    }

    pub fn pick_element(&self, done: impl Fn(String) + 'static) {
        self.0.ask("pick", json!({}), move |data| done(text(data, "selector")));
    }

    pub fn pick_rect(&self, done: impl Fn(String) + 'static) {
        self.0.ask("pick", json!({ "rect": true }), move |data| done(text(data, "rect")));
    }

    pub fn stop_picking(&self) {
        self.0.command("pickCancel", json!({}));
    }

    pub fn agent(&self, source: &str, done: impl Fn(String) + 'static) {
        self.read("agent", json!({ "body": source }), done);
    }

    /// `width` points wide, or as wide as it is shown.
    pub fn snapshot_png(&self, width: Option<f64>, done: impl Fn(Option<Vec<u8>>) + 'static) {
        let width = width.map_or(i64::from(i32::MAX), |w| (w * self.0.scale.get()).round() as i64);
        self.0.ask("snapshot", json!({ "width": width }), move |data| done(png(data)));
    }

    pub fn snapshot_rect(&self, area: SnapshotArea, done: impl Fn(Option<Vec<u8>>) + 'static) {
        let area = match area {
            SnapshotArea::FullPage => json!({ "fullPage": true }),
            SnapshotArea::Rect { x, y, width, height } => json!({ "x": x, "y": y, "width": width, "height": height }),
        };
        self.0.ask("snapshotRect", area, move |data| done(png(data)));
    }

    pub fn focused(&self) -> bool {
        self.0.focused.get()
    }

    pub fn keys_adrift(&self) -> bool {
        false
    }

    pub fn focus(&self) {
        self.0.focused.set(true);
        self.0.command("focus", json!({}));
        if let Some(display) = thread::display() {
            offer_clipboard(display);
            display.focus(Some(&self.page()));
        }
    }

    pub fn unfocus(&self) {
        if self.0.focused.replace(false)
            && let Some(display) = thread::display()
        {
            display.focus(None);
        }
    }

    pub fn page(&self) -> String {
        thread::page(self.0.id)
    }

    /// Escape ends a page's full screen in WebKit itself, whichever page has the keyboard.
    pub fn exit_fullscreen(&self) {
        let Some(display) = thread::display() else { return };
        let had = VIEWS.with_borrow(|views| views.values().filter_map(Weak::upgrade).find(|v| v.focused.get()).map(|v| thread::page(v.id)));
        display.focus(Some(&self.page()));
        [true, false].into_iter().for_each(|down| display.key(screen::Key::Escape, screen::Mods::default(), down));
        display.focus(had.as_deref());
    }

    /// Undoes typing if a field of the page has the keyboard; false when none has.
    pub fn undo_typing(&self) -> bool {
        let typing = Drawn::typing(self);
        if typing {
            Drawn::edit(self, 'z');
        }
        typing
    }

    pub fn on_press(&self, pressed: impl Fn() + 'static) -> Option<EventMonitor> {
        *self.0.pressed.borrow_mut() = Some(Rc::new(pressed));
        Some(EventMonitor(Rc::downgrade(&self.0)))
    }

    /// Its answer names the gap: WebKitGTK has no Picture in Picture.
    pub fn picture_in_picture(&self, _: PipMode, done: impl Fn(String) + 'static) {
        done("refused".into());
    }
}

impl Drawn for WebView {
    fn take_frame(&self) -> Option<PageFrame> {
        let screen::Fresh { pictures, gone } = thread::display()?.take(&self.page());
        let mut frame = None;
        let mut menus = self.0.menus.borrow_mut();
        for layer in gone {
            self.0.menus_moved.set(menus.remove(&layer).is_some() || self.0.menus_moved.get());
        }
        for picture in pictures {
            if picture.menu {
                menus.insert(picture.layer, picture);
                self.0.menus_moved.set(true);
            } else {
                frame = Some(PageFrame { width: picture.width, height: picture.height, rgba: picture.rgba.into() });
            }
        }
        frame
    }

    fn carried(&self) -> Option<Option<crate::web::Carried>> {
        let shown = |p: screen::Picture| {
            let from = (-p.at.0 as f32, -p.at.1 as f32);
            (rune::Pixels::from_rgba(p.width, p.height, p.rgba), p.width as f32 / p.size.0.max(1.), from)
        };
        Some(thread::display()?.carried(&self.page())?.map(shown))
    }

    fn drag_out(&self) -> Option<rune::DragItem> {
        let data = thread::display()?.drag_out(&self.page())?;
        Some(dragged(&data)).filter(|item| !item.is_empty())
    }

    fn drop_files(&self, files: &[PathBuf], at: (f32, f32), _: Mods) -> bool {
        let Some(display) = thread::display() else { return false };
        let urls: Vec<String> = files.iter().filter_map(|f| Url::from_file_path(f).ok()).map(String::from).collect();
        self.0.dropped.replace(files.to_vec());
        self.0.command("dropped", json!({ "files": urls }));
        let list = urls.join("\r\n");
        display.drop_on(&self.page(), (at.0.into(), at.1.into()), vec![LINKS.into()], std::sync::Arc::new(move |_| Some(list.clone().into_bytes())));
        true
    }

    fn drop_text(&self, text: &str, at: (f32, f32)) {
        let Some(display) = thread::display() else { return };
        self.0.dropped.take();
        self.0.command("dropped", json!({}));
        let link = Url::parse(text.trim()).ok().filter(|u| matches!(u.scheme(), "http" | "https"));
        let formats = link.iter().map(|_| LINKS).chain(["text/plain;charset=utf-8", "text/plain"]).map(str::to_owned).collect();
        let text = text.to_owned();
        display.drop_on(&self.page(), (at.0.into(), at.1.into()), formats, std::sync::Arc::new(move |_| Some(text.clone().into_bytes())));
    }

    fn files_left(&self) -> Vec<PathBuf> {
        let refused = thread::display().is_some_and(|d| d.refused(&self.page()));
        if refused || self.0.files_left.take() { self.0.dropped.take() } else { Vec::new() }
    }

    fn notice(&self) -> Option<String> {
        self.0.notice.take()
    }

    fn files_asked(&self) -> Option<FilesAsk> {
        self.0.files.take()
    }

    fn take_accessible(&self) -> Option<String> {
        self.0.accessible.take()
    }

    fn take_menus(&self) -> Option<Vec<DrawnMenu>> {
        let picture = |p: &screen::Picture| rune::Pixels::from_rgba(p.width, p.height, p.rgba.clone());
        let menu = |p: &screen::Picture| DrawnMenu { at: (p.at.0 as f32, p.at.1 as f32), size: p.size, picture: picture(p) };
        self.0.menus_moved.take().then(|| self.0.menus.borrow().values().map(menu).collect())
    }

    fn resize(&self, width: f32, height: f32, scale: f32) {
        self.0.scale.set(scale.into());
        if let Some(display) = thread::display() {
            display.size(&self.page(), (width.round() as i32, height.round() as i32), scale.into());
        }
    }

    fn set_hidden(&self, hidden: bool) {
        if !self.0.hidden.replace(hidden)
            && hidden
            && let Some(display) = thread::display()
        {
            display.let_go(&self.page());
        }
        self.0.set("active", (!hidden).into());
    }

    fn mouse_move(&self, x: f32, y: f32, mods: Mods, leave: bool) {
        let Some(display) = thread::display() else { return };
        if leave {
            return display.pointer_left();
        }
        display.mods(screen_mods(mods));
        display.pointer(&self.page(), x.into(), y.into());
    }

    fn mouse_button(&self, x: f32, y: f32, button: engine::osr::Button, up: bool, _: u32, mods: Mods) {
        use engine::osr::Button;
        let Some(display) = thread::display() else { return };
        if !up && matches!(button, Button::Right) {
            offer_clipboard(display);
            self.list_entries();
        }
        self.mouse_move(x, y, mods, false);
        let button = match button {
            Button::Left => screen::Button::Left,
            Button::Middle => screen::Button::Middle,
            Button::Right => screen::Button::Right,
        };
        display.button(button, !up);
    }

    fn wheel(&self, w: &rune::WheelEvent) {
        self.mouse_move(w.x, w.y, crate::views::osr_mods(w.mods), false);
        if let Some(display) = thread::display() {
            display.wheel(w.dx.into(), w.dy.into(), w.precise, w.phase == rune::GesturePhase::Ended);
        }
    }

    fn key(&self, key: &Key, mods: Mods, repeat: bool) {
        use screen::Key as K;
        let Some(display) = thread::display() else { return };
        if matches!(key, Key::Enter) || matches!(key, Key::Text(t) if t == " ") {
            self.0.set("typing", (repeat || self.typing()).into());
        }
        let key = match key {
            Key::Text(text) => {
                let mut chars = text.chars();
                match (chars.next(), chars.next()) {
                    (Some(c), None) => K::Char(c),
                    _ => return display.commit(text),
                }
            }
            Key::Shortcut(c) => K::Char(*c),
            Key::Enter => K::Enter,
            Key::Backspace => K::Backspace,
            Key::Delete => K::Delete,
            Key::Tab => K::Tab,
            Key::Escape => K::Escape,
            Key::Left => K::Left,
            Key::Right => K::Right,
            Key::Up => K::Up,
            Key::Down => K::Down,
            Key::Home => K::Home,
            Key::End => K::End,
            Key::PageUp => K::PageUp,
            Key::PageDown => K::PageDown,
        };
        if mods.ctrl && matches!(key, K::Char('v' | 'V')) {
            offer_clipboard(display);
        }
        [true, false].into_iter().for_each(|down| display.key(key, screen_mods(mods), down));
    }

    fn set_focus(&self, on: bool) {
        if on { self.focus() } else { self.unfocus() }
    }

    fn typing(&self) -> bool {
        self.ime_caret().is_some()
    }

    fn compose(&self, text: &str, cursor: Option<(usize, usize)>) {
        self.0.composing.set(!text.is_empty());
        if let Some(display) = thread::display() {
            display.compose(text, cursor);
        }
    }

    fn composing(&self) -> bool {
        self.0.composing.get()
    }

    fn commit_text(&self, text: &str) {
        self.0.composing.set(false);
        if let Some(display) = thread::display() {
            display.commit(text);
        }
    }

    fn ime_caret(&self) -> Option<[f32; 4]> {
        let (page, at) = thread::display()?.caret()?;
        (page == self.page()).then(|| at.map(|n| n as f32))
    }

    fn edit(&self, command: char) {
        let name = match command {
            'c' => "Copy",
            'v' => "Paste",
            'V' => "PasteAsPlainText",
            'x' => "Cut",
            'a' => "SelectAll",
            'z' => "Undo",
            'Z' => "Redo",
            _ => return,
        };
        if matches!(command, 'v' | 'V')
            && let Some(display) = thread::display()
        {
            offer_clipboard(display);
        }
        if self.0.extension { ext::edit_page(self.0.id, name) } else { self.0.command("edit", json!({ "name": name })) }
    }

    fn cursor(&self) -> Option<Cursor> {
        Some(self.0.cursor.get())
    }

    fn keys_left(&self) -> Vec<(i32, Mods)> {
        self.0.left.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_from_an_older_program_is_offered_under_the_name_a_page_takes() {
        let offered = |formats: &[&str]| with_plain_text(formats.iter().map(|f| (*f).to_owned()).collect());
        assert_eq!(offered(&["TARGETS", "UTF8_STRING"]), ["TARGETS", "UTF8_STRING", "text/plain;charset=utf-8"]);
        assert_eq!(offered(&["UTF8_STRING", "text/plain;charset=utf-8"]), ["UTF8_STRING", "text/plain;charset=utf-8"]);
        assert_eq!(offered(&["image/png"]), ["image/png"]);
        assert!(offered(&[]).is_empty());
    }

    #[test]
    fn a_new_page_never_has_the_tree_of_the_one_before_and_the_same_tree_draws_nothing_anew() {
        let features = Features { filtered: false, extensions: false };
        let store = StoreKey::Ephemeral("tree".into());
        let view = WebView::made(store, Rc::new(|| None), Rc::new(|_| {}), ShieldLevel::Standard, features, Rc::new(|_| {}), For::Extension).unwrap();
        let mut s = crate::state::tests::fresh();
        s.new_tab("https://a.test/");
        let key = s.model.active.unwrap();
        let page = crate::web::tests_page();
        let crate::web::View::WebKit { view: held, .. } = &page.view else { panic!("not WebKit") };
        *held.borrow_mut() = Some(Rc::new(view.clone()));
        s.pages.insert(key, page);
        for _ in 0..3 {
            crate::web::poll(&mut s);
        }
        let tree = |at: &str| view.0.hear("accessible", &json!({ "address": at }));
        let commit = || view.0.hear("committed", &json!({ "url": "https://a.test/" }));
        tree(":1.7/one");
        assert!(crate::web::poll(&mut s) && s.pages[&key].accessible == ":1.7/one");
        tree(":1.7/one");
        assert!(!crate::web::poll(&mut s), "the same tree");
        commit();
        tree(":1.7/one");
        assert!(!crate::web::poll(&mut s), "a load that stays in its process");
        commit();
        assert!(crate::web::poll(&mut s) && s.pages[&key].accessible.is_empty(), "the new page has not told its own yet");
        tree(":1.7/two");
        assert!(crate::web::poll(&mut s) && s.pages[&key].accessible == ":1.7/two");
    }
}
