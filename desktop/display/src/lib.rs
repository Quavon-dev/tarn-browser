// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A Wayland display inside Tarn, for Tarn's own GTK only. GTK puts one window per page on it;
//! Tarn takes the finished pictures and sends input back. The display has no name and no listening
//! socket: its one client holds the other end of a socket pair made before GTK starts.
#![cfg(target_os = "linux")]

mod drag;
mod keymap;
mod place;
mod protocol;
mod server;
mod socket;

use std::collections::HashMap;
use std::io::Write;
use std::os::unix::net::UnixStream;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

pub use keymap::Key;
pub use socket::private_socket;

/// Called from the display's thread whenever there is something new to take.
pub type Wake = Arc<dyn Fn() + Send + Sync>;
/// Reads what the system clipboard holds in one format, on a thread of its own.
pub type Read = Arc<dyn Fn(&str) -> Option<Vec<u8>> + Send + Sync>;

/// The most one clipboard entry may hold.
const MAX_CLIP: u64 = 64 << 20;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub meta: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
    Middle,
    Back,
    Forward,
}

/// A finished picture: straight-alpha RGBA in device pixels, placed in the page's own points.
pub struct Picture {
    /// Numbers the page itself and each menu over it, in the order they are drawn.
    pub layer: u32,
    pub menu: bool,
    pub at: (i32, i32),
    pub size: (f32, f32),
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[derive(Default)]
pub struct Fresh {
    pub pictures: Vec<Picture>,
    pub gone: Vec<u32>,
}

/// Data by its format.
type Formats = Vec<(String, Vec<u8>)>;

#[derive(Default)]
struct Shown {
    pictures: HashMap<(String, u32), Picture>,
    gone: Vec<(String, u32)>,
    caret: Option<(String, [i32; 4])>,
    clip: Option<Formats>,
    /// What a page drags, by format, from when it was looked at until it is let go.
    dragged: Option<(String, Formats)>,
    carried: Option<(String, Option<Picture>)>,
    refused: Option<String>,
}

enum Cmd {
    Size { page: String, size: (i32, i32), scale: f64 },
    Took(String),
    Move { page: String, x: f64, y: f64 },
    Leave,
    Button(Button, bool),
    LetGo(String),
    Wheel { dx: f64, dy: f64, precise: bool, ended: bool },
    Focus(Option<String>),
    Mods(Mods),
    Key(Key, Mods, bool),
    Compose(String, Option<(usize, usize)>),
    Commit(String),
    Offer(Vec<String>, Read),
    Looked(u64, Formats),
    Drop { page: String, at: (f64, f64), formats: Vec<String>, read: Read },
    EndDrag,
}

/// The shell's end. Pages go by the title of their GTK window.
#[derive(Clone)]
pub struct Display {
    cmds: Sender<Cmd>,
    bell: Arc<UnixStream>,
    shown: Arc<Mutex<Shown>>,
}

fn lock(shown: &Mutex<Shown>) -> MutexGuard<'_, Shown> {
    shown.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Display {
    /// Serves the one client at the other end of `client`, on a thread of its own, until the last
    /// handle is gone.
    pub fn start(client: UnixStream, wake: Wake) -> std::io::Result<Display> {
        let (rings, bell) = UnixStream::pair()?;
        rings.set_nonblocking(true)?;
        let (cmds, asked) = channel();
        let shown = Arc::new(Mutex::new(Shown::default()));
        let bell = Arc::new(bell);
        let (own, ring) = (cmds.clone(), Arc::downgrade(&bell));
        let tell = Arc::new(move |cmd| {
            own.send(cmd).ok();
            if let Some(bell) = ring.upgrade() {
                (&*bell).write_all(&[1]).ok();
            }
        });
        let mut server = server::Server::new(client, shown.clone(), wake, tell)?;
        std::thread::Builder::new().name("page display".into()).spawn(move || server.run(&asked, rings))?;
        Ok(Display { cmds, bell, shown })
    }

    fn send(&self, cmd: Cmd) {
        self.cmds.send(cmd).ok();
        (&*self.bell).write_all(&[1]).ok();
    }

    /// The page's size in points and its device pixels per point.
    pub fn size(&self, page: &str, size: (i32, i32), scale: f64) {
        self.send(Cmd::Size { page: page.to_owned(), size, scale });
    }

    /// What changed in a page's pictures since the last call. The page draws its next picture only
    /// after this, so a page nobody shows costs nothing.
    pub fn take(&self, page: &str) -> Fresh {
        let mut fresh = Fresh::default();
        {
            let mut shown = lock(&self.shown);
            let Shown { pictures, gone, .. } = &mut *shown;
            fresh.gone.extend(gone.extract_if(.., |(p, _)| p == page).map(|(_, layer)| layer));
            fresh.pictures.extend(pictures.extract_if(|(p, _), _| p == page).map(|(_, picture)| picture));
        }
        fresh.pictures.sort_by_key(|p| p.layer);
        if fresh.pictures.iter().any(|p| !p.menu) {
            self.send(Cmd::Took(page.to_owned()));
        }
        fresh
    }

    pub fn pointer(&self, page: &str, x: f64, y: f64) {
        self.send(Cmd::Move { page: page.to_owned(), x, y });
    }

    pub fn pointer_left(&self) {
        self.send(Cmd::Leave);
    }

    pub fn button(&self, button: Button, down: bool) {
        self.send(Cmd::Button(button, down));
    }

    /// The page went out of the user's reach, perhaps with a button still down in it.
    pub fn let_go(&self, page: &str) {
        self.send(Cmd::LetGo(page.to_owned()));
    }

    /// Points to move the content by. `ended`: the fingers left the trackpad.
    pub fn wheel(&self, dx: f64, dy: f64, precise: bool, ended: bool) {
        self.send(Cmd::Wheel { dx, dy, precise, ended });
    }

    /// The page that has the keyboard, if one has it. Menus of every other page close.
    pub fn focus(&self, page: Option<&str>) {
        self.send(Cmd::Focus(page.map(str::to_owned)));
    }

    /// The modifiers held now, for clicks and the wheel.
    pub fn mods(&self, mods: Mods) {
        self.send(Cmd::Mods(mods));
    }

    pub fn key(&self, key: Key, mods: Mods, down: bool) {
        self.send(Cmd::Key(key, mods, down));
    }

    /// Text an input method is still composing, with the marked part in bytes.
    pub fn compose(&self, text: &str, marked: Option<(usize, usize)>) {
        self.send(Cmd::Compose(text.to_owned(), marked));
    }

    pub fn commit(&self, text: &str) {
        self.send(Cmd::Commit(text.to_owned()));
    }

    /// The caret of the field that takes text, in the points of its page; `None` where no field does.
    pub fn caret(&self) -> Option<(String, [i32; 4])> {
        lock(&self.shown).caret.clone()
    }

    /// What the system clipboard holds now. Nothing is read before a page pastes it.
    pub fn offer(&self, formats: Vec<String>, read: Read) {
        self.send(Cmd::Offer(formats, read));
    }

    /// The picture the pointer carries over a page, `at` from the pointer, if that changed since the
    /// last call; `None` in it once nothing is carried.
    pub fn carried(&self, page: &str) -> Option<Option<Picture>> {
        lock(&self.shown).carried.take_if(|(p, _)| p == page).map(|(_, picture)| picture)
    }

    /// Takes what the page drags out of it, by format: the page's own drag ends.
    pub fn drag_out(&self, page: &str) -> Option<Formats> {
        let (_, data) = lock(&self.shown).dragged.take_if(|(p, _)| p == page)?;
        self.send(Cmd::EndDrag);
        Some(data)
    }

    /// Lets something go over a page. `refused` says once whether the page did not take it.
    pub fn drop_on(&self, page: &str, at: (f64, f64), formats: Vec<String>, read: Read) {
        self.send(Cmd::Drop { page: page.to_owned(), at, formats, read });
    }

    pub fn refused(&self, page: &str) -> bool {
        lock(&self.shown).refused.take_if(|p| p == page).is_some()
    }

    /// What a page copied since the last call, by format.
    pub fn copied(&self) -> Option<Formats> {
        lock(&self.shown).clip.take()
    }
}
