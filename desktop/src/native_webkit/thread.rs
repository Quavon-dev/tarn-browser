// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The thread GTK and WebKit's views live on. The shell calls them by number and hears them in
//! `take`, on its own thread.

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::os::unix::net::UnixStream;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use gtk4::prelude::*;
use gtk4::{gdk, glib};
use tarn_page_display::Display;
use tarn_webkit::serde_json::{Value, json};
use tarn_webkit::{TarnWebView, ext};
use url::Url;

pub enum Heard {
    /// What a view said, by its number.
    View { view: u64, name: String, data: Value },
    /// How a download stands, with the page that started it.
    Download(String, Value),
    /// A frame that waits for which extension scripts may run in it.
    Frame(Box<ext::Frame>),
    /// What an extension's own page says, by the number of its view.
    Own(u64, Own),
    /// What a job answered `ask`.
    Answer(u64, Box<dyn Any + Send>),
}

pub enum Own {
    Message(String),
    /// The width and height its document asks for as a popup.
    Size(f64, f64),
    Link(Url),
    /// It could not open, closed itself or lost its process.
    Gone,
}

#[derive(Clone, Default)]
struct Inbox(Arc<Mutex<Vec<Heard>>>);

impl Inbox {
    fn lock(&self) -> MutexGuard<'_, Vec<Heard>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn put(&self, heard: Heard) {
        self.lock().push(heard);
        wake();
    }
}

struct Thread {
    display: Display,
    inbox: Inbox,
}

static THREAD: OnceLock<Thread> = OnceLock::new();
static WAKER: OnceLock<rune::Waker> = OnceLock::new();

struct Placed {
    window: gtk4::Window,
    view: TarnWebView,
}

type Done = Box<dyn FnOnce(Box<dyn Any + Send>)>;

thread_local! {
    static VIEWS: RefCell<HashMap<u64, Placed>> = RefCell::default();
    static OWN: RefCell<HashMap<u64, gtk4::Window>> = RefCell::default();
    static ASKED: RefCell<HashMap<u64, Done>> = RefCell::default();
    static NEXT: Cell<u64> = const { Cell::new(0) };
}

pub fn wake() {
    if let Some(wake) = WAKER.get() {
        wake();
    }
}

/// Has the shell woken for what its pages say and draw, also for what they did before.
pub fn wake_with(waker: rune::Waker) {
    WAKER.set(waker).ok();
    wake();
}

/// The title of the view's window, by which the display knows its page.
pub fn page(view: u64) -> String {
    format!("page-{view}")
}

/// Starts the display on `socket`, which `tarn_page_display::private_socket` made, and GTK as its client. `false` when either does not start.
pub fn start(socket: UnixStream) -> bool {
    let Ok(display) = Display::start(socket, Arc::new(wake)) else { return false };
    let inbox = Inbox::default();
    let (tell, ready) = std::sync::mpsc::channel();
    let (downloads, frames) = (inbox.clone(), inbox.clone());
    let started = std::thread::Builder::new().name("gtk".into()).spawn(move || {
        gdk::set_allowed_backends("wayland");
        // Its name for screen readers.
        glib::set_prgname(Some("Tarn"));
        let up = gtk4::init().is_ok();
        if up {
            tarn_webkit::host::set_spawn(|future| {
                glib::MainContext::default().spawn_local(future);
            });
            tarn_webkit::session::listen(move |tab, data| downloads.put(Heard::Download(tab, data)));
            ext::listen(move |event| {
                frames.put(match event {
                    ext::Event::Frame(frame) => Heard::Frame(frame),
                    ext::Event::PageMessage { page, json } => Heard::Own(page, Own::Message(json)),
                    ext::Event::PageLink { page, url } => Heard::Own(page, Own::Link(url)),
                    ext::Event::PageAsks { page, name, data } => Heard::View { view: page, name: name.to_owned(), data },
                    ext::Event::PageFailed { page } => Heard::Own(page, Own::Gone),
                    ext::Event::ScriptDone { .. } => return false,
                });
                true
            });
        }
        tell.send(up).ok();
        if up {
            glib::MainLoop::new(None, false).run();
        }
    });
    started.is_ok() && ready.recv().unwrap_or(false) && THREAD.set(Thread { display, inbox }).is_ok()
}

pub fn display() -> Option<&'static Display> {
    THREAD.get().map(|t| &t.display)
}

/// What the views said since the last call; answers go to who asked.
pub fn take() -> Vec<Heard> {
    let mut heard = THREAD.get().map(|t| std::mem::take(&mut *t.inbox.lock())).unwrap_or_default();
    for answer in heard.extract_if(.., |heard| matches!(heard, Heard::Answer(..))) {
        if let Heard::Answer(id, answer) = answer
            && let Some(done) = ASKED.with_borrow_mut(|asked| asked.remove(&id))
        {
            done(answer);
        }
    }
    heard
}

/// Runs `job` on GTK's thread, after every job sent before it.
pub fn run(job: impl FnOnce() + Send + 'static) {
    if THREAD.get().is_some() {
        glib::MainContext::default().invoke(job);
    }
}

/// Whether the system saved power when this was last asked, and asks GTK's thread for the next time.
pub fn saving_power() -> bool {
    static SAVING: AtomicBool = AtomicBool::new(false);
    run(|| SAVING.store(tarn_webkit::power::saving(), Ordering::Relaxed));
    SAVING.load(Ordering::Relaxed)
}

/// Waits until GTK's thread has done every job sent so far, for at most a fifth of a second.
pub fn settle() {
    let (tell, done) = std::sync::mpsc::channel();
    run(move || {
        let _ = tell.send(());
    });
    done.recv_timeout(std::time::Duration::from_millis(200)).ok();
}

/// Answers `ask` once: with what `send` gets, or with the fallback when it is dropped.
pub struct Reply<T: Send + 'static> {
    id: u64,
    answer: Option<T>,
    inbox: Inbox,
}

impl<T: Send + 'static> Reply<T> {
    pub fn send(mut self, answer: T) {
        self.answer = Some(answer);
    }
}

impl<T: Send + 'static> Drop for Reply<T> {
    fn drop(&mut self) {
        if let Some(answer) = self.answer.take() {
            self.inbox.put(Heard::Answer(self.id, Box::new(answer)));
        }
    }
}

/// Runs `job` on GTK's thread and `done` with its answer back on this one.
pub fn ask<T: Send + 'static>(fallback: T, job: impl FnOnce(Reply<T>) + Send + 'static, done: impl FnOnce(T) + 'static) {
    let Some(Thread { inbox, .. }) = THREAD.get() else { return done(fallback) };
    let id = NEXT.get();
    NEXT.set(id + 1);
    let taken = move |answer: Box<dyn Any + Send>| drop(answer.downcast().map(|answer| done(*answer)));
    ASKED.with_borrow_mut(|asked| asked.insert(id, Box::new(taken)));
    let reply = Reply { id, answer: Some(fallback), inbox: inbox.clone() };
    run(move || job(reply));
}

/// Tells the shell where the accessibility bus finds what view `id` shows, once WebKit is done with
/// the step of the load it is in: a load may move the page to another process.
fn tell_accessible(id: u64, inbox: &Inbox) {
    let inbox = inbox.clone();
    glib::idle_add_local_once(move || {
        let page = VIEWS.with_borrow(|views| views.get(&id).map(|placed| placed.view.widget().upcast()));
        let address = page.and_then(|page| socket(&page)).unwrap_or_default();
        inbox.put(Heard::View { view: id, name: "accessible".into(), data: json!({ "address": address }) });
    });
}

/// The bus name and path of the web process's tree, which GTK holds as a `GtkAtSpiSocket` in WebKit's view.
fn socket(at: &gtk4::Accessible) -> Option<String> {
    if at.type_().name() == "GtkAtSpiSocket" {
        let named = |name| at.find_property(name).and_then(|_| at.property_value(name).get::<Option<String>>().ok()?);
        return page_tree(named("bus-name")?, &named("object-path")?);
    }
    std::iter::successors(at.first_accessible_child(), |child| child.next_accessible_sibling()).find_map(|child| socket(&child))
}

/// The address of a page's tree, which WebKit keeps under a path of its own.
fn page_tree(bus_name: String, path: &str) -> Option<String> {
    (!bus_name.contains('/') && path.starts_with("/org/a11y/webkit/accessible/")).then(|| bus_name + path)
}

/// Builds view `id` in a window of its own.
pub fn open(id: u64) {
    let Some(Thread { inbox, .. }) = THREAD.get() else { return };
    let inbox = inbox.clone();
    run(move || {
        let said = inbox.clone();
        let view = TarnWebView::new(Rc::new(move |name, data| {
            if matches!(name, "started" | "committed" | "finished") {
                tell_accessible(id, &said);
            }
            said.put(Heard::View { view: id, name: name.to_owned(), data });
        }));
        let window = gtk4::Window::builder().title(page(id)).decorated(false).child(&view.widget()).build();
        let keys = gtk4::EventControllerKey::new();
        keys.connect_key_pressed(move |_, key, _, held| {
            let held = |m: gdk::ModifierType| held.contains(m);
            use gdk::ModifierType as M;
            let mods = json!([held(M::SHIFT_MASK), held(M::CONTROL_MASK), held(M::ALT_MASK), held(M::SUPER_MASK)]);
            let data = json!({ "key": key.name().map(String::from), "text": key.to_unicode().map(String::from), "mods": mods });
            inbox.put(Heard::View { view: id, name: "keyLeft".into(), data });
            glib::Propagation::Proceed
        });
        window.add_controller(keys);
        window.present();
        VIEWS.with_borrow_mut(|views| views.insert(id, Placed { window, view }));
    });
}

/// Makes view `id` from `spec`: an extension's own page, which has no window until `show_own`.
pub fn open_own(id: u64, spec: ext::PageSpec) {
    let Some(Thread { inbox, .. }) = THREAD.get() else { return };
    let inbox = inbox.clone();
    run(move || ext::on_size(id, move |width, height| inbox.put(Heard::Own(id, Own::Size(width, height)))));
    ext::open_page(id, spec);
}

/// Puts an extension's own page in a window for the display.
pub fn show_own(id: u64) {
    let Some(Thread { inbox, .. }) = THREAD.get() else { return };
    let inbox = inbox.clone();
    run(move || {
        let held = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        ext::show_page(id, &held);
        let Some(web) = held.first_child() else { return };
        web.connect_cursor_notify(move |web| {
            let data = json!({ "name": web.cursor().and_then(|c| c.name()).map(String::from) });
            inbox.put(Heard::View { view: id, name: "cursor".into(), data });
        });
        let window = gtk4::Window::builder().title(page(id)).decorated(false).child(&held).build();
        window.present();
        web.grab_focus();
        OWN.with_borrow_mut(|own| own.insert(id, window));
    });
}

pub fn close_own(id: u64) {
    ext::close_page(id);
    run(move || OWN.with_borrow_mut(|own| own.remove(&id)).iter().for_each(gtk4::Window::destroy));
}

fn on_view(id: u64, job: impl FnOnce(&mut TarnWebView) + Send + 'static) {
    run(move || VIEWS.with_borrow_mut(|views| views.get_mut(&id).map(|placed| job(&mut placed.view)).unwrap_or_default()));
}

pub fn set_prop(id: u64, name: &'static str, value: Value) {
    on_view(id, move |view| view.set_prop(name, Some(&value)));
}

pub fn command(id: u64, name: &'static str, args: Value) {
    on_view(id, move |view| view.command(name, &args));
}

pub fn close(id: u64) {
    run(move || {
        let Some(Placed { window, view }) = VIEWS.with_borrow_mut(|views| views.remove(&id)) else { return };
        drop(view);
        window.destroy();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_tree_under_webkits_own_path_is_a_pages() {
        let tree = |path| page_tree("org.webkit.app-1".into(), path);
        assert_eq!(tree("/org/a11y/webkit/accessible/3").as_deref(), Some("org.webkit.app-1/org/a11y/webkit/accessible/3"));
        for path in
            ["", "/", "/org/a11y/webkit/accessible", "/org/a11y/webkit/accessibles/3", "/org/a11y/atspi/accessible/0/5", "/org/a11y/atspi/accessible/root"]
        {
            assert_eq!(tree(path), None, "{path:?}");
        }
        assert_eq!(page_tree(":1.7/page".into(), "/org/a11y/webkit/accessible/3"), None);
    }
}
