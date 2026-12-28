// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The display with the one client it is made for: GTK, in a process of its own here, since only a
//! new process can be given the connection.
#![cfg(target_os = "linux")]

use std::io::{BufRead, BufReader};
use std::os::unix::net::UnixStream;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gtk::prelude::*;
use tarn_page_display::{Button, Display, Key, Mods, Picture};

const PLAIN: Mods = Mods { shift: false, ctrl: false, alt: false, meta: false };
const CTRL: Mods = Mods { ctrl: true, ..PLAIN };

struct Gtk {
    child: Child,
    said: Receiver<String>,
    display: Display,
}

impl Drop for Gtk {
    fn drop(&mut self) {
        self.child.kill().ok();
        self.child.wait().ok();
    }
}

impl Gtk {
    fn start() -> Gtk {
        let (ours, theirs) = UnixStream::pair().unwrap();
        assert!(ours.local_addr().unwrap().is_unnamed() && theirs.local_addr().unwrap().is_unnamed(), "nobody can look the socket up");
        let display = Display::start(ours, Arc::new(|| {})).unwrap();
        display.size("one", (400, 300), 1.);
        display.size("two", (200, 100), 1.5);
        display.size("three", (400, 100), 1.);
        display.size("four", (200, 100), 1.);
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "client", "--ignored", "--nocapture", "--test-threads=1"])
            .env("WAYLAND_SOCKET", "0")
            .env("GTK_A11Y", "none")
            .stdin(std::os::fd::OwnedFd::from(theirs))
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let (tell, said) = channel();
        let out = BufReader::new(child.stdout.take().unwrap());
        std::thread::spawn(move || out.lines().map_while(Result::ok).for_each(|line| drop(tell.send(line))));
        Gtk { child, said, display }
    }

    fn says(&self, wanted: &str) {
        let end = Instant::now() + Duration::from_secs(20);
        let mut heard = Vec::new();
        while let Ok(line) = self.said.recv_timeout(end.saturating_duration_since(Instant::now())) {
            if line == wanted {
                return;
            }
            heard.push(line);
        }
        panic!("the client never said {wanted:?}, but {heard:?}");
    }

    fn picture(&self, page: &str, wanted: impl Fn(&Picture) -> bool) -> Picture {
        until(|| self.display.take(page).pictures.into_iter().find(&wanted))
    }

    fn click(&self, page: &str, x: f64, y: f64) {
        self.display.pointer(page, x, y);
        self.display.button(Button::Left, true);
        self.display.button(Button::Left, false);
    }

    fn press(&self, key: Key, mods: Mods) {
        self.display.key(key, mods, true);
        self.display.key(key, mods, false);
        self.display.mods(PLAIN);
    }
}

fn until<T>(mut found: impl FnMut() -> Option<T>) -> T {
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        if let Some(it) = found() {
            return it;
        }
        assert!(Instant::now() < end, "it never came");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
#[ignore = "GTK's side of the other tests, which start it themselves"]
fn client() {
    // The test runner has begun a line of its own.
    println!();
    gtk::gdk::set_allowed_backends("wayland");
    gtk::init().unwrap();
    let window = |title: &str, child: &gtk::Widget| {
        let window = gtk::Window::builder().title(title).decorated(false).child(child).build();
        window.connect_is_active_notify(|w| println!("{} active {}", w.title().unwrap(), w.is_active()));
        window.present();
        window
    };
    let entry = gtk::Entry::new();
    entry.connect_changed(|e| println!("text {}", e.text()));
    let _one = window("one", entry.upcast_ref());
    let row = gtk::Box::builder().homogeneous(true).build();
    let button = gtk::Button::with_label("Press");
    button.connect_clicked(|_| println!("pressed"));
    row.append(&button);
    let popover = gtk::Popover::builder().child(&gtk::Label::new(Some("Menu"))).build();
    popover.connect_closed(|_| println!("closed"));
    row.append(&gtk::MenuButton::builder().label("Open").popover(&popover).build());
    let two = window("two", row.upcast_ref());
    let keys = gtk::EventControllerKey::new();
    keys.connect_key_pressed(|_, key, _, _| {
        println!("key {}", key.name().unwrap_or_default());
        if key == gtk::gdk::Key::z {
            std::thread::sleep(Duration::from_secs(2));
        }
        gtk::glib::Propagation::Proceed
    });
    two.add_controller(keys);
    let _three = window("three", drags().upcast_ref());
    let row = gtk::Box::builder().homogeneous(true).build();
    let closes = gtk::Label::new(Some("closes"));
    row.append(&closes);
    let slow = gtk::Label::new(Some("slow"));
    let source = gtk::DragSource::new();
    source.connect_prepare(|_, _, _| {
        println!("asked");
        std::thread::sleep(Duration::from_millis(400));
        Some(gtk::gdk::ContentProvider::for_value(&"late".to_value()))
    });
    source.connect_drag_end(|_, _, _| println!("ends slow"));
    slow.add_controller(source);
    row.append(&slow);
    let four = window("four", row.upcast_ref());
    let press = gtk::GestureClick::new();
    press.connect_pressed(move |_, _, _, _| four.destroy());
    closes.add_controller(press);
    gtk::glib::MainLoop::new(None, false).run();
}

/// From the left: a link and a file of the user's to drag, and a place that takes text and one that takes files.
fn drags() -> gtk::Box {
    use gtk::gdk::{ContentProvider, DragAction, FileList};
    let row = gtk::Box::builder().homogeneous(true).build();
    for (name, links) in [("link", "https://a.test/\r\n"), ("file", "file:///a.txt\r\n")] {
        let label = gtk::Label::new(Some(name));
        let source = gtk::DragSource::new();
        let links = gtk::glib::Bytes::from_static(links.as_bytes());
        source.set_content(Some(&ContentProvider::new_union(&[
            ContentProvider::for_bytes("text/uri-list", &links),
            ContentProvider::for_value(&"carried".to_value()),
        ])));
        source.connect_drag_begin(move |_, _| println!("begins {name}"));
        source.connect_drag_end(move |_, _, _| println!("ends {name}"));
        label.add_controller(source);
        row.append(&label);
    }
    for (name, kind) in [("text", gtk::glib::Type::STRING), ("files", FileList::static_type())] {
        let label = gtk::Label::new(Some(name));
        let target = gtk::DropTarget::new(kind, DragAction::COPY);
        target.connect_drop(move |_, value, _, _| {
            let files =
                value.get::<FileList>().map(|f| f.files().iter().filter_map(|f| f.path()).map(|p| p.display().to_string()).collect::<Vec<_>>().join(" "));
            println!("dropped {name} {}", files.unwrap_or_else(|_| value.get().unwrap_or_default()));
            true
        });
        label.add_controller(target);
        row.append(&label);
    }
    row
}

#[test]
fn each_page_has_its_own_size_and_sharpness() {
    let gtk = Gtk::start();
    let one = gtk.picture("one", |p| p.width == 400);
    assert_eq!((one.height, one.size, one.at, one.menu), (300, (400., 300.), (0, 0), false));
    let two = gtk.picture("two", |p| p.width == 300);
    assert_eq!((two.height, two.size), (150, (200., 100.)));
    assert_eq!(two.rgba.len(), 300 * 150 * 4);
    gtk.display.size("one", (640, 200), 2.);
    let one = gtk.picture("one", |p| p.width == 1280);
    assert_eq!((one.height, one.size), (400, (640., 200.)));
}

#[test]
fn keys_and_composed_text_go_to_the_page_with_the_keyboard() {
    let gtk = Gtk::start();
    gtk.picture("one", |_| true);
    gtk.display.focus(Some("one"));
    gtk.says("one active true");
    let (page, [_, _, _, height]) = until(|| gtk.display.caret());
    assert!(page == "one" && height > 0);
    for c in ['a', 'ö', '?', 'Ö'] {
        gtk.press(Key::Char(c), PLAIN);
    }
    gtk.says("text aö?Ö");
    gtk.display.compose("か", Some((3, 3)));
    gtk.display.commit("火");
    gtk.says("text aö?Ö火");
    gtk.picture("two", |_| true);
    gtk.display.focus(Some("two"));
    gtk.says("two active true");
    assert_eq!(gtk.display.caret(), None);
    gtk.press(Key::F(5), PLAIN);
    gtk.says("key F5");
}

#[test]
fn a_click_reaches_its_page_and_a_click_beside_a_menu_only_closes_it() {
    let gtk = Gtk::start();
    gtk.picture("two", |p| p.width == 300);
    gtk.display.focus(Some("two"));
    gtk.click("two", 50., 50.);
    gtk.says("pressed");
    gtk.click("two", 150., 50.);
    let menu = gtk.picture("two", |p| p.menu);
    assert!(menu.rgba.as_chunks::<4>().0.iter().any(|px| px[3] == 0), "its corners stay clear");
    gtk.click("two", 5., 5.);
    gtk.says("closed");
    until(|| gtk.display.take("two").gone.contains(&menu.layer).then_some(()));
    gtk.click("two", 150., 50.);
    gtk.picture("two", |p| p.menu);
    gtk.display.focus(None);
    gtk.says("closed");
    gtk.click("two", 50., 50.);
    gtk.says("pressed");
}

#[test]
fn a_page_that_goes_with_a_button_down_leaves_the_pointer_to_the_others() {
    let gtk = Gtk::start();
    gtk.picture("two", |p| p.width == 300);
    let four = gtk.picture("four", |p| p.width == 200);
    gtk.display.pointer("four", 50., 50.);
    gtk.display.button(Button::Left, true);
    until(|| gtk.display.take("four").gone.contains(&four.layer).then_some(()));
    for _ in 0..2 {
        gtk.click("two", 50., 50.);
        gtk.says("pressed");
    }
}

#[test]
fn a_page_out_of_reach_lets_go_of_the_button_without_a_click() {
    let gtk = Gtk::start();
    gtk.picture("two", |p| p.width == 300);
    gtk.display.pointer("two", 50., 50.);
    gtk.display.button(Button::Left, true);
    gtk.display.let_go("two");
    gtk.display.focus(Some("one"));
    gtk.says("one active true");
    gtk.display.button(Button::Left, false);
    gtk.click("two", 50., 50.);
    gtk.says("pressed");
    assert!(gtk.said.recv_timeout(Duration::from_millis(300)).is_err(), "only the click counts");
}

#[test]
fn a_drag_that_begins_after_its_press_ended_is_no_other_pages() {
    let gtk = Gtk::start();
    gtk.picture("two", |p| p.width == 300);
    gtk.picture("four", |p| p.width == 200);
    gtk.display.pointer("four", 120., 50.);
    gtk.display.button(Button::Left, true);
    until(|| {
        [130., 160.].iter().for_each(|x| gtk.display.pointer("four", *x, 50.));
        gtk.said.try_iter().any(|line| line == "asked").then_some(())
    });
    gtk.display.button(Button::Left, false);
    gtk.display.pointer("two", 50., 50.);
    gtk.display.button(Button::Left, true);
    gtk.says("ends slow");
    assert!(["two", "four"].iter().all(|page| gtk.display.drag_out(page).is_none()));
    gtk.display.button(Button::Left, false);
    gtk.says("pressed");
}

#[test]
fn pages_outlast_what_gtk_does_not_read_while_it_stands_still() {
    let gtk = Gtk::start();
    gtk.picture("two", |p| p.width == 300);
    gtk.display.focus(Some("two"));
    gtk.says("two active true");
    gtk.press(Key::Char('z'), PLAIN);
    gtk.says("key z");
    for x in 0..20_000 {
        gtk.display.pointer("two", f64::from(x % 100), 50.);
    }
    gtk.click("two", 50., 50.);
    gtk.says("pressed");
}

#[test]
fn the_clipboard_goes_both_ways_and_is_read_only_for_a_paste() {
    let gtk = Gtk::start();
    gtk.picture("one", |_| true);
    let asked = Arc::new(Mutex::new(Vec::new()));
    let note = asked.clone();
    let formats = vec!["text/plain;charset=utf-8".to_owned()];
    gtk.display.offer(
        formats.clone(),
        Arc::new(move |format| {
            note.lock().unwrap().push(format.to_owned());
            Some("from outside".into())
        }),
    );
    gtk.display.focus(Some("one"));
    until(|| gtk.display.caret());
    gtk.press(Key::Char('x'), PLAIN);
    gtk.says("text x");
    assert!(asked.lock().unwrap().is_empty(), "nothing was read before a paste");
    gtk.press(Key::Char('v'), CTRL);
    gtk.says("text xfrom outside");
    assert_eq!(*asked.lock().unwrap(), formats);
    gtk.press(Key::Char('a'), CTRL);
    gtk.press(Key::Char('c'), CTRL);
    let copied = until(|| gtk.display.copied());
    assert_eq!(copied, [("text/plain;charset=utf-8".to_owned(), b"xfrom outside".to_vec())]);
}

/// Moves over page three as a shell does, which takes each picture: GTK tells a page of a move with its next one.
fn moves(gtk: &Gtk, to: impl IntoIterator<Item = f64>) {
    for x in to {
        gtk.display.pointer("three", x, 50.);
        for _ in 0..5 {
            std::thread::sleep(Duration::from_millis(20));
            gtk.display.take("three");
        }
    }
}

/// Holds the button at `x` of page three and moves until the drag of `name` begins.
fn drags_from(gtk: &Gtk, x: f64, name: &str) {
    gtk.display.pointer("three", x, 50.);
    gtk.display.button(Button::Left, true);
    let begins = format!("begins {name}");
    until(|| {
        moves(gtk, [20., 40.].map(|by| x + by));
        gtk.said.try_iter().any(|line| line == begins).then_some(())
    });
}

#[test]
fn what_a_page_drags_is_carried_and_dropped_in_it() {
    let gtk = Gtk::start();
    gtk.picture("three", |p| p.width == 400);
    drags_from(&gtk, 20., "link");
    until(|| gtk.display.carried("three").flatten());
    moves(&gtk, [150., 240., 250.]);
    gtk.display.button(Button::Left, false);
    gtk.says("dropped text carried");
    gtk.says("ends link");
    until(|| gtk.display.carried("three").filter(Option::is_none));
    assert_eq!(gtk.display.drag_out("three"), None, "nothing is left to take out");
    gtk.display.focus(Some("two"));
    gtk.click("two", 50., 50.);
    gtk.says("pressed");
}

#[test]
fn a_drag_goes_out_with_its_link_and_a_file_never_moves_at_all() {
    let gtk = Gtk::start();
    gtk.picture("three", |p| p.width == 400);
    drags_from(&gtk, 20., "link");
    let out = until(|| gtk.display.drag_out("three"));
    assert_eq!(out.iter().find(|(f, _)| f == "text/uri-list").map(|(_, d)| d.as_slice()), Some(b"https://a.test/\r\n".as_slice()));
    gtk.says("ends link");
    drags_from(&gtk, 120., "file");
    gtk.says("ends file");
    assert_eq!(gtk.display.drag_out("three"), None);
}

#[test]
fn files_let_go_over_a_page_reach_it_where_it_takes_them() {
    let gtk = Gtk::start();
    gtk.picture("three", |p| p.width == 400);
    let drops = |x: f64| gtk.display.drop_on("three", (x, 50.), vec!["text/uri-list".into()], Arc::new(|_| Some(b"file:///tmp/a%20b".to_vec())));
    drops(350.);
    gtk.display.pointer("three", 20., 50.);
    gtk.says("dropped files /tmp/a b");
    assert!(!gtk.display.refused("three"));
    drops(20.);
    until(|| gtk.display.refused("three").then_some(()));
}
