// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;
use std::io::Read as _;
use std::os::fd::AsFd;
use std::os::unix::fs::FileExt;
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use wayland_protocols::wp::fractional_scale::v1::server::wp_fractional_scale_v1::WpFractionalScaleV1;
use wayland_protocols::wp::text_input::zv3::server::zwp_text_input_v3::ZwpTextInputV3;
use wayland_protocols::xdg::shell::server::{xdg_popup::XdgPopup, xdg_surface::XdgSurface, xdg_toplevel, xdg_wm_base::XdgWmBase};
use wayland_server::backend::{ClientData, ClientId, DisconnectReason, ObjectId};
use wayland_server::protocol::{
    wl_buffer::WlBuffer, wl_callback::WlCallback, wl_data_device::WlDataDevice, wl_data_offer::WlDataOffer, wl_data_source::WlDataSource, wl_keyboard,
    wl_pointer, wl_surface::WlSurface,
};
use wayland_server::{Display, DisplayHandle, Resource};

use crate::drag::{Drag, Given, Offered, read_from};
use crate::keymap::{Key, Keymap};
use crate::place::Place;
use crate::{Button, Cmd, Mods, Picture, Read, Shown, Wake, lock};

/// How soon what GTK had no room for is sent again.
const BEHIND: Duration = Duration::from_millis(10);
/// What may wait for GTK while it stands still; the connection, and every page with it, ends beyond that.
const WAITING: usize = 4 << 20;
/// A page draws at most 60 pictures a second, as WebKitGTK's own output says.
const TICK: Duration = Duration::from_micros(16_667);
/// The formats a page's copy leaves for the system clipboard.
const COPIED: [&str; 3] = ["text/plain;charset=utf-8", "text/html", "image/png"];

struct Gtk;
impl ClientData for Gtk {
    fn disconnected(&self, _: ClientId, reason: DisconnectReason) {
        eprintln!("tarn: the pages' display lost GTK, which ends Tarn: {reason:?}");
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Role {
    #[default]
    None,
    Page,
    Menu,
    /// What the pointer carries while a page drags.
    Icon,
}

/// Parts of a surface that take the pointer, added and removed in order; all of it where unset.
pub type Region = Vec<(bool, [i32; 4])>;

pub struct Surf {
    pub res: WlSurface,
    pub attached: Option<Option<WlBuffer>>,
    pub waiting: Vec<WlCallback>,
    pub region: Option<Region>,
    pub buffer_scale: i32,
    pub viewport: Option<(i32, i32)>,
    pub fractional: Option<WpFractionalScaleV1>,
    pub role: Role,
    pub page: String,
    pub layer: u32,
    pub xdg: Option<XdgSurface>,
    pub top: Option<xdg_toplevel::XdgToplevel>,
    pub popup: Option<XdgPopup>,
    pub parent: Option<ObjectId>,
    pub place: Place,
    pub grabs: bool,
    /// Left and top of the drawn surface in the page.
    pub at: (i32, i32),
    /// How far its own offsets moved it: away from the pointer for a dragged picture.
    pub moved: (i32, i32),
    /// The window inside the surface, without its shadow.
    pub geometry: Option<(i32, i32, i32, i32)>,
    pub size: (i32, i32),
    pub configured: bool,
}

impl Surf {
    pub fn new(res: WlSurface) -> Surf {
        Surf {
            res,
            attached: None,
            waiting: Vec::new(),
            region: None,
            buffer_scale: 1,
            viewport: None,
            fractional: None,
            role: Role::None,
            page: String::new(),
            layer: 0,
            xdg: None,
            top: None,
            popup: None,
            parent: None,
            place: Place::default(),
            grabs: false,
            at: (0, 0),
            moved: (0, 0),
            geometry: None,
            size: (0, 0),
            configured: false,
        }
    }

    /// Where the window inside the surface begins, in the page.
    pub fn origin(&self) -> (i32, i32) {
        let (x, y, ..) = self.geometry.unwrap_or_default();
        (self.at.0 + x, self.at.1 + y)
    }

    fn takes(&self, x: f64, y: f64) -> bool {
        let (x, y) = (x - f64::from(self.at.0), y - f64::from(self.at.1));
        let within = |[l, t, w, h]: [i32; 4]| x >= f64::from(l) && y >= f64::from(t) && x < f64::from(l) + f64::from(w) && y < f64::from(t) + f64::from(h);
        within([0, 0, self.size.0, self.size.1])
            && self.region.as_ref().is_none_or(|parts| parts.iter().rev().find(|(_, part)| within(*part)).is_some_and(|(added, _)| *added))
    }
}

pub struct Page {
    pub size: (i32, i32),
    pub scale: f64,
    pub top: Option<ObjectId>,
    pub full: bool,
    due: Vec<WlCallback>,
    took: bool,
    drawn: Instant,
}

impl Default for Page {
    fn default() -> Page {
        Page { size: (800, 600), scale: 1., top: None, full: false, due: Vec::new(), took: true, drawn: Instant::now() }
    }
}

pub struct Buffer {
    pub pool: Arc<Mutex<std::fs::File>>,
    pub offset: u64,
    pub w: usize,
    pub h: usize,
    pub stride: usize,
    pub opaque: bool,
}

impl Buffer {
    /// The picture as straight-alpha RGBA.
    fn picture(&self) -> Option<Vec<u8>> {
        let row = self.w * 4;
        let mut rgba = vec![0; row * self.h];
        {
            let file = self.pool.lock().unwrap_or_else(PoisonError::into_inner);
            if self.stride == row {
                file.read_exact_at(&mut rgba, self.offset).ok()?;
            } else {
                for (y, out) in rgba.chunks_exact_mut(row).enumerate() {
                    file.read_exact_at(out, self.offset + (y * self.stride) as u64).ok()?;
                }
            }
        }
        for px in rgba.as_chunks_mut::<4>().0 {
            px.swap(0, 2);
            if self.opaque {
                px[3] = 255;
            } else if !matches!(px[3], 0 | 255) {
                let a = u32::from(px[3]);
                for c in &mut px[..3] {
                    *c = (u32::from(*c) * 255 / a).min(255) as u8;
                }
            }
        }
        Some(rgba)
    }
}

pub struct Input {
    pub res: ZwpTextInputV3,
    pub serial: u32,
    pub on: bool,
    pub caret: [i32; 4],
}

pub struct Core {
    pub surfs: HashMap<ObjectId, Surf>,
    /// What is drawn, lowest first.
    stack: Vec<ObjectId>,
    pub pages: HashMap<String, Page>,
    pub pointers: Vec<wl_pointer::WlPointer>,
    pub keyboards: Vec<wl_keyboard::WlKeyboard>,
    pub inputs: Vec<Input>,
    pub devices: Vec<WlDataDevice>,
    pub handle: DisplayHandle,
    keymap: Keymap,
    mods: u32,
    began: Instant,
    serial: u32,
    over: Option<ObjectId>,
    pub at: Option<(String, f64, f64)>,
    /// The buttons that are down, each with the serial of its press, and the page the first went down in.
    pub held: Vec<(u32, u32)>,
    pub pressed: Option<String>,
    pub drag: Option<Drag>,
    /// How many drags there were, to tell a late answer.
    pub drags: u64,
    pub tell: Arc<dyn Fn(Cmd) + Send + Sync>,
    /// The press that closed a menu, whose release the page does not get either.
    eaten: bool,
    focus: Option<String>,
    pub keys: Option<ObjectId>,
    pub shell: Option<XdgWmBase>,
    /// The ping GTK has yet to answer since the keyboard moved. Until then what it says about text is
    /// still about the page before.
    pub moving: Option<u32>,
    offer: Option<(Vec<String>, Read)>,
    source: Option<WlDataSource>,
    copies: Arc<AtomicU64>,
    pub shown: Arc<Mutex<Shown>>,
    wake: Wake,
}

pub struct Server {
    display: Display<Core>,
    client: ClientId,
    core: Core,
}

impl Server {
    pub fn new(client: UnixStream, shown: Arc<Mutex<Shown>>, wake: Wake, tell: Arc<dyn Fn(Cmd) + Send + Sync>) -> std::io::Result<Server> {
        let display = Display::<Core>::new().map_err(std::io::Error::other)?;
        let mut handle = display.handle();
        crate::protocol::globals(&handle);
        handle.set_default_max_buffer_size(WAITING);
        let client = handle.insert_client(client, Arc::new(Gtk))?.id();
        let core = Core {
            surfs: HashMap::new(),
            stack: Vec::new(),
            pages: HashMap::new(),
            pointers: Vec::new(),
            keyboards: Vec::new(),
            inputs: Vec::new(),
            devices: Vec::new(),
            handle,
            keymap: Keymap::default(),
            mods: 0,
            began: Instant::now(),
            serial: 0,
            over: None,
            at: None,
            held: Vec::new(),
            pressed: None,
            drag: None,
            drags: 0,
            tell,
            eaten: false,
            focus: None,
            keys: None,
            shell: None,
            moving: None,
            offer: None,
            source: None,
            copies: Arc::default(),
            shown,
            wake,
        };
        Ok(Server { display, client, core })
    }

    pub fn run(&mut self, asked: &Receiver<Cmd>, mut rings: UnixStream) {
        loop {
            let behind = self.display.backend().flush(Some(self.client.clone())).is_err_and(|e| e.kind() == std::io::ErrorKind::WouldBlock);
            let wait = self
                .core
                .next_picture()
                .into_iter()
                .chain(self.core.drag_waits())
                .chain(behind.then_some(BEHIND))
                .min()
                .map(|d| Timespec { tv_sec: d.as_secs() as _, tv_nsec: d.subsec_nanos() as _ });
            {
                let client = self.display.backend().poll_fd();
                let mut both = [PollFd::from_borrowed_fd(client, PollFlags::IN), PollFd::from_borrowed_fd(rings.as_fd(), PollFlags::IN)];
                poll(&mut both, wait.as_ref()).ok();
            }
            let mut rung = [0; 256];
            loop {
                match rings.read(&mut rung) {
                    Ok(0) => return,
                    Ok(_) => {}
                    Err(_) => break,
                }
            }
            for cmd in asked.try_iter() {
                self.core.obey(cmd);
            }
            self.display.dispatch_clients(&mut self.core).ok();
            self.core.ask_for_pictures();
            self.core.drag_expires();
        }
    }
}

impl Core {
    pub fn now(&self) -> u32 {
        self.began.elapsed().as_millis() as u32
    }

    pub fn next(&mut self) -> u32 {
        self.serial += 1;
        self.serial
    }

    pub fn wake(&self) {
        (self.wake)();
    }

    pub fn set_caret(&self, caret: Option<(String, [i32; 4])>) {
        lock(&self.shown).caret = caret;
        self.wake();
    }

    fn next_picture(&self) -> Option<Duration> {
        self.pages.values().filter(|p| p.took && !p.due.is_empty()).map(|p| TICK.saturating_sub(p.drawn.elapsed())).min()
    }

    fn ask_for_pictures(&mut self) {
        let now = self.now();
        for page in self.pages.values_mut().filter(|p| p.took && !p.due.is_empty() && p.drawn.elapsed() >= TICK) {
            page.drawn = Instant::now();
            page.due.drain(..).for_each(|callback| callback.done(now));
        }
    }

    fn page_top(&self, page: &str) -> Option<ObjectId> {
        self.pages.get(page)?.top.clone().filter(|id| self.stack.contains(id))
    }

    /// The menu over a page that has taken its input, if one is open.
    fn menu(&self, page: &str) -> Option<ObjectId> {
        self.stack.iter().rev().find(|id| self.surfs.get(id).is_some_and(|s| s.role == Role::Menu && s.grabs && s.page == page)).cloned()
    }

    pub fn under(&self) -> Option<ObjectId> {
        let (page, x, y) = self.at.as_ref()?;
        let menu = |id: &&ObjectId| self.surfs.get(id).is_some_and(|s| s.role == Role::Menu && s.page == *page && s.takes(*x, *y));
        self.stack.iter().rev().find(menu).cloned().or_else(|| self.page_top(page))
    }

    fn obey(&mut self, cmd: Cmd) {
        let now = self.now();
        match cmd {
            Cmd::Size { page, size, scale } => {
                let size = (size.0.clamp(1, 16_384), size.1.clamp(1, 16_384));
                let p = self.pages.entry(page.clone()).or_default();
                let (resized, rescaled) = (p.size != size, p.scale != scale);
                (p.size, p.scale) = (size, scale);
                if rescaled {
                    self.surfs.values().filter(|s| s.page == page).for_each(|s| tell_scale(s, scale));
                }
                if let Some(top) = self.pages[&page].top.clone().filter(|_| resized) {
                    self.configure(&top);
                }
            }
            Cmd::Took(page) => {
                if let Some(p) = self.pages.get_mut(&page) {
                    p.took = true;
                }
            }
            Cmd::Move { page, x, y } => {
                self.at = Some((page, x, y));
                if self.drag_moves() {
                    return;
                }
                if self.held.is_empty() {
                    self.aim();
                }
                let Some(s) = self.over.as_ref().and_then(|id| self.surfs.get(id)) else { return };
                for p in &self.pointers {
                    p.motion(now, x - f64::from(s.at.0), y - f64::from(s.at.1));
                    p.frame();
                }
            }
            Cmd::Leave => {
                self.at = None;
                if self.drag_moves() {
                    return;
                }
                if self.held.is_empty() {
                    self.aim();
                }
            }
            Cmd::LetGo(page) => self.let_go(&page),
            Cmd::Button(button, down) => {
                if self.drag.is_none() {
                    self.button(button, down);
                } else if button == Button::Left && !down {
                    self.drag_let_go();
                }
            }
            Cmd::Wheel { dx, dy, precise, ended } => {
                for p in &self.pointers {
                    p.axis_source(if precise { wl_pointer::AxisSource::Finger } else { wl_pointer::AxisSource::Continuous });
                    for (axis, d) in [(wl_pointer::Axis::HorizontalScroll, dx), (wl_pointer::Axis::VerticalScroll, dy)] {
                        if ended {
                            p.axis_stop(now, axis);
                        } else if d != 0. {
                            p.axis(now, axis, -d);
                        }
                    }
                    p.frame();
                }
            }
            Cmd::Focus(page) => {
                if self.focus == page {
                    return;
                }
                let old = std::mem::replace(&mut self.focus, page);
                self.close_menus(self.focus.clone().as_deref());
                for page in [old, self.focus.clone()].into_iter().flatten() {
                    if let Some(top) = self.page_top(&page) {
                        self.configure(&top);
                    }
                }
                self.focus_keys();
            }
            Cmd::Mods(mods) => self.set_mods(mask(mods)),
            Cmd::Key(Key::Escape, _, true) if self.drag.is_some() => self.drag_ends(false),
            Cmd::Key(key, mods, down) => {
                let Some((code, shift, grew)) = self.keymap.code(key) else { return };
                if grew {
                    self.keyboards.iter().for_each(|k| self.send_keymap(k));
                }
                self.set_mods(if down { mask(mods) | u32::from(shift) } else { self.mods });
                let serial = self.next();
                let state = if down { wl_keyboard::KeyState::Pressed } else { wl_keyboard::KeyState::Released };
                self.keyboards.iter().for_each(|k| k.key(serial, now, code, state));
                if !down {
                    self.set_mods(mask(mods));
                }
            }
            Cmd::Compose(text, marked) => {
                let (from, to) = marked.map_or((-1, -1), |(a, b)| (a as i32, b as i32));
                for input in self.inputs.iter().filter(|i| i.on) {
                    input.res.preedit_string((!text.is_empty()).then(|| text.clone()), from, to);
                    input.res.done(input.serial);
                }
            }
            Cmd::Commit(text) => {
                for input in self.inputs.iter().filter(|i| i.on) {
                    input.res.preedit_string(None, 0, 0);
                    input.res.commit_string(Some(text.clone()));
                    input.res.done(input.serial);
                }
            }
            Cmd::Looked(drag, held) => self.drag_looked(drag, held),
            Cmd::Drop { page, at, formats, read } => self.drops(page, at, formats, read),
            Cmd::EndDrag => self.drag_ends(false),
            Cmd::Offer(formats, read) => {
                self.offer = Some((formats, read));
                if let Some(source) = self.source.take() {
                    source.cancelled();
                }
                self.devices.iter().for_each(|device| self.send_offer(device));
            }
        }
    }

    fn button(&mut self, button: Button, down: bool) {
        let now = self.now();
        let over = self.under();
        if down && self.held.is_empty() {
            let page = self.at.as_ref().map(|(page, ..)| page.clone());
            (self.pressed, self.eaten) = (page.clone(), false);
            self.close_menus(page.as_deref());
            let outside = over.as_ref().and_then(|id| self.surfs.get(id)).is_none_or(|s| s.role != Role::Menu);
            if outside && page.as_deref().is_some_and(|p| self.menu(p).is_some()) {
                self.close_menus(None);
                self.eaten = true;
                return;
            }
        }
        if !down && std::mem::take(&mut self.eaten) {
            return;
        }
        let code = match button {
            Button::Left => 0x110,
            Button::Right => 0x111,
            Button::Middle => 0x112,
            Button::Back => 0x113,
            Button::Forward => 0x114,
        };
        if self.held.iter().any(|(held, _)| *held == code) == down {
            return;
        }
        let serial = self.next();
        if down {
            self.held.push((code, serial))
        } else {
            self.held.retain(|(held, _)| *held != code)
        }
        let state = if down { wl_pointer::ButtonState::Pressed } else { wl_pointer::ButtonState::Released };
        for p in &self.pointers {
            p.button(serial, now, code, state);
            p.frame();
        }
        if self.held.is_empty() {
            self.aim();
        }
    }

    /// A page the user still holds a button in is out of reach: it hears a release beside
    /// everything, and what it drags ends.
    fn let_go(&mut self, page: &str) {
        if self.drag.as_ref().is_some_and(|d| d.page() == page) {
            self.drag_ends(false);
        }
        if self.pressed.take_if(|pressed| pressed == page).is_none() {
            return;
        }
        self.eaten = false;
        let now = self.now();
        for (code, _) in std::mem::take(&mut self.held) {
            let serial = self.next();
            for p in &self.pointers {
                p.motion(now, -1., -1.);
                p.button(serial, now, code, wl_pointer::ButtonState::Released);
                p.frame();
            }
        }
        self.aim();
    }

    fn set_mods(&mut self, mods: u32) {
        if self.mods != mods {
            self.mods = mods;
            let serial = self.next();
            self.keyboards.iter().for_each(|k| k.modifiers(serial, mods, 0, 0, 0));
        }
    }

    pub fn send_keymap(&self, keyboard: &wl_keyboard::WlKeyboard) {
        if let Ok((file, size)) = self.keymap.file() {
            keyboard.keymap(wl_keyboard::KeymapFormat::XkbV1, file.as_fd(), size);
        }
    }

    /// Closes the menus that took their page's input, on every page but `keep`.
    fn close_menus(&mut self, keep: Option<&str>) {
        let open: Vec<ObjectId> = self
            .stack
            .iter()
            .rev()
            .filter(|id| self.surfs.get(id).is_some_and(|s| s.role == Role::Menu && s.grabs && Some(s.page.as_str()) != keep))
            .cloned()
            .collect();
        for id in open {
            if let Some(popup) = self.surfs.get(&id).and_then(|s| s.popup.as_ref()) {
                popup.popup_done();
            }
            self.hide(&id);
        }
    }

    /// The surface under the pointer gets it.
    pub fn aim(&mut self) {
        if self.drag.is_none() {
            self.point(self.under());
        }
    }

    /// The pointer belongs to a drag.
    pub fn point_nowhere(&mut self) {
        self.point(None);
    }

    fn point(&mut self, to: Option<ObjectId>) {
        if to == self.over {
            return;
        }
        let serial = self.next();
        if let Some(s) = self.over.take().and_then(|id| self.surfs.get(&id)) {
            for p in &self.pointers {
                p.leave(serial, &s.res);
                p.frame();
            }
        }
        if let Some((s, (_, x, y))) = to.as_ref().and_then(|id| self.surfs.get(id)).zip(self.at.as_ref()) {
            for p in &self.pointers {
                p.enter(serial, &s.res, x - f64::from(s.at.0), y - f64::from(s.at.1));
                p.frame();
            }
        }
        self.over = to;
    }

    pub fn focus_keys(&mut self) {
        let to = self.focus.clone().and_then(|page| self.menu(&page).or_else(|| self.page_top(&page)));
        if to == self.keys {
            return;
        }
        let serial = self.next();
        if let Some(s) = self.keys.take().and_then(|id| self.surfs.get(&id)) {
            if self.moving.take().is_none() {
                self.inputs.iter().for_each(|i| i.res.leave(&s.res));
            }
            self.keyboards.iter().for_each(|k| k.leave(serial, &s.res));
        }
        self.inputs.iter_mut().for_each(|i| i.on = false);
        self.set_caret(None);
        if let Some(s) = to.as_ref().and_then(|id| self.surfs.get(id)) {
            for k in &self.keyboards {
                k.enter(serial, &s.res, Vec::new());
                k.modifiers(serial, self.mods, 0, 0, 0);
            }
            self.moving = Some(serial);
            self.shell.iter().for_each(|shell| shell.ping(serial));
        }
        self.keys = to;
    }

    /// Text goes to the page with the keyboard once GTK has left the one before.
    pub fn answered(&mut self, ping: u32) {
        if self.moving.take_if(|p| *p == ping).is_some()
            && let Some(s) = self.keys.as_ref().and_then(|id| self.surfs.get(id))
        {
            self.inputs.iter().for_each(|i| i.res.enter(&s.res));
        }
    }

    /// The page text goes to.
    pub fn field(&self) -> Option<&Surf> {
        self.keys.as_ref().filter(|_| self.moving.is_none()).and_then(|id| self.surfs.get(id))
    }

    pub fn configure(&mut self, id: &ObjectId) {
        let serial = self.next();
        let Some(s) = self.surfs.get_mut(id) else { return };
        s.configured = true;
        let s = &self.surfs[id];
        if let Some(top) = &s.top {
            let page = self.pages.get(&s.page);
            let (w, h) = page.map_or((800, 600), |p| p.size);
            let mut states = vec![if page.is_some_and(|p| p.full) { xdg_toplevel::State::Fullscreen } else { xdg_toplevel::State::Maximized }];
            if self.focus.as_ref() == Some(&s.page) {
                states.push(xdg_toplevel::State::Activated);
            }
            top.configure(w, h, states.into_iter().flat_map(|s| (s as u32).to_ne_bytes()).collect());
        }
        if let Some(popup) = &s.popup {
            let from = s.parent.as_ref().and_then(|p| self.surfs.get(p)).map_or((0, 0), Surf::origin);
            let at = s.origin();
            popup.configure(at.0 - from.0, at.1 - from.1, s.place.size.0, s.place.size.1);
        }
        if let Some(xdg) = &s.xdg {
            xdg.configure(serial);
        }
    }

    /// Puts a menu where it asks to be, inside its page.
    pub fn place(&mut self, id: &ObjectId, place: Place) {
        let Some(s) = self.surfs.get(id) else { return };
        let from = s.parent.as_ref().and_then(|p| self.surfs.get(p)).map_or((0, 0), Surf::origin);
        let (x, y) = place.within(from, self.pages.get(&s.page).map_or((800, 600), |p| p.size));
        let (gx, gy, ..) = s.geometry.unwrap_or_default();
        if let Some(s) = self.surfs.get_mut(id) {
            s.place = place;
            s.at = (x - gx, y - gy);
        }
    }

    pub fn name(&mut self, id: &ObjectId, title: String) {
        let Some(s) = self.surfs.get_mut(id) else { return };
        let old = std::mem::replace(&mut s.page, title.clone());
        if let Some(page) = self.pages.get_mut(&old).filter(|p| old != title && p.top.as_ref() == Some(id)) {
            page.top = None;
        }
        let page = self.pages.entry(title).or_default();
        page.top = Some(id.clone());
        tell_scale(&self.surfs[id], page.scale);
    }

    pub fn scale_of(&self, id: &ObjectId) {
        if let Some(s) = self.surfs.get(id) {
            tell_scale(s, self.pages.get(&s.page).map_or(1., |p| p.scale));
        }
    }

    pub fn hide(&mut self, id: &ObjectId) {
        let Some(s) = self.surfs.get_mut(id) else { return };
        s.configured = false;
        if !self.stack.contains(id) {
            return;
        }
        let was = (s.page.clone(), s.layer);
        let gone = (s.role == Role::Page).then(|| s.page.clone());
        self.stack.retain(|i| i != id);
        {
            let mut shown = lock(&self.shown);
            shown.pictures.remove(&was);
            shown.gone.push(was);
        }
        gone.iter().for_each(|page| self.let_go(page));
        self.focus_keys();
        self.aim();
        self.wake();
    }

    pub fn forget(&mut self, id: &ObjectId) {
        self.hide(id);
        self.surfs.remove(id);
        self.pages.retain(|_, p| p.top.as_ref() != Some(id));
    }

    pub fn commit(&mut self, id: &ObjectId) {
        let Some(s) = self.surfs.get_mut(id) else { return };
        let attached = s.attached.take();
        let waiting = std::mem::take(&mut s.waiting);
        if let Some(page) = self.pages.get_mut(&s.page) {
            page.due.extend(waiting);
        } else {
            let now = self.began.elapsed().as_millis() as u32;
            waiting.into_iter().for_each(|callback| callback.done(now));
        }
        if s.role != Role::None && !s.configured && attached.is_none() {
            return self.configure(id);
        }
        let Some(buffer) = attached else { return };
        let Some(buffer) = buffer else { return self.hide(id) };
        let Some(held) = buffer.data::<Buffer>() else { return };
        let picture = held.picture();
        let (w, h) = (held.w as i32, held.h as i32);
        buffer.release();
        let Some(rgba) = picture.filter(|p| !p.is_empty() && s.role != Role::None) else { return };
        s.size = s.viewport.unwrap_or((w / s.buffer_scale, h / s.buffer_scale));
        if s.role == Role::Icon {
            let picture = Picture { layer: 0, menu: false, at: s.moved, size: (s.size.0 as f32, s.size.1 as f32), width: w as u32, height: h as u32, rgba };
            let page = s.page.clone();
            return self.drag_picture(page, picture);
        }
        let new = !self.stack.contains(id);
        if new {
            self.serial += 1;
            s.layer = self.serial;
            self.stack.push(id.clone());
        }
        let menu = s.role == Role::Menu;
        let picture = Picture { layer: s.layer, menu, at: s.at, size: (s.size.0 as f32, s.size.1 as f32), width: w as u32, height: h as u32, rgba };
        let page = s.page.clone();
        if let Some(p) = self.pages.get_mut(&page).filter(|_| !menu) {
            p.took = false;
        }
        lock(&self.shown).pictures.insert((page, picture.layer), picture);
        if new {
            self.focus_keys();
        }
        if self.held.is_empty() {
            self.aim();
        }
        self.wake();
    }

    pub fn send_offer(&self, device: &WlDataDevice) {
        let Some((formats, read)) = &self.offer else { return };
        if formats.is_empty() {
            return device.selection(None);
        }
        let Some(client) = device.client() else { return };
        let Ok(offer) = client.create_resource::<WlDataOffer, Given, Core>(&self.handle, device.version(), Given::clip(read.clone())) else { return };
        device.data_offer(&offer);
        formats.iter().for_each(|format| offer.offer(format.clone()));
        device.selection(Some(&offer));
    }

    /// A page copied: what it offers is read at once, since the page may go before anyone pastes.
    pub fn copied(&mut self, source: Option<WlDataSource>) {
        let old = std::mem::replace(&mut self.source, source);
        if let Some(old) = old.filter(|old| Some(old) != self.source.as_ref()) {
            old.cancelled();
        }
        let Some(source) = &self.source else { return };
        let offered = source.data::<Mutex<Offered>>().map(|o| o.lock().unwrap_or_else(PoisonError::into_inner).formats.clone()).unwrap_or_default();
        let (copies, shown, wake) = (self.copies.clone(), self.shown.clone(), self.wake.clone());
        let this = copies.fetch_add(1, Ordering::SeqCst) + 1;
        read_from(source, &COPIED, &offered, move |clip| {
            if !clip.is_empty() && copies.load(Ordering::SeqCst) == this {
                lock(&shown).clip = Some(clip);
                wake();
            }
        });
    }
}

fn tell_scale(s: &Surf, scale: f64) {
    if let Some(fractional) = &s.fractional {
        fractional.preferred_scale((scale * 120.).round() as u32);
    }
}

fn mask(mods: Mods) -> u32 {
    u32::from(mods.shift) | u32::from(mods.ctrl) << 2 | u32::from(mods.alt) << 3 | u32::from(mods.meta) << 6
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    use super::*;

    #[test]
    fn what_a_client_had_no_room_for_reaches_it_without_another_event() {
        const ASKED: u32 = 20_000;
        let (mut client, own) = UnixStream::pair().unwrap();
        rustix::net::sockopt::set_socket_send_buffer_size(&own, 4096).unwrap();
        client.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        let (rings, _bell) = UnixStream::pair().unwrap();
        rings.set_nonblocking(true).unwrap();
        std::thread::spawn(move || {
            let (_cmds, asked) = std::sync::mpsc::channel();
            Server::new(own, Arc::default(), Arc::new(|| {}), Arc::new(|_| {})).unwrap().run(&asked, rings);
        });
        // `wl_display.sync` with ids of its own: each is answered with `done` and `delete_id`, 24 bytes together.
        let asks: Vec<u8> = (2..ASKED + 2).flat_map(|id| [1, 12 << 16, id]).flat_map(u32::to_ne_bytes).collect();
        client.write_all(&asks).unwrap();
        std::thread::sleep(Duration::from_millis(500));
        client.read_exact(&mut vec![0; ASKED as usize * 24]).unwrap();
    }
}
