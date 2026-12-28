// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What is dragged over a page: something of the page itself, or what the shell lets go over it.

use std::io::{PipeReader, Read as _, Write as _};
use std::os::fd::{AsFd, OwnedFd};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use wayland_server::Resource;
use wayland_server::backend::ObjectId;
use wayland_server::protocol::wl_data_device_manager::DndAction;
use wayland_server::protocol::{wl_data_offer::WlDataOffer, wl_data_source::WlDataSource, wl_surface::WlSurface};

use crate::server::{Core, Role};
use crate::{Cmd, MAX_CLIP, Picture, Read, lock};

/// A page that takes longer to say whether it takes what was let go over it gets nothing.
const ANSWER: Duration = Duration::from_secs(2);
/// A page may repeat its last answer before it read what is over it now, so its answer counts only once it answered this many moves after its last read.
const TURNS: u8 = 3;
const TURN: Duration = Duration::from_millis(40);
/// A page that draws nothing may answer no move; it then counts as answered.
const UNANSWERED: Duration = Duration::from_millis(300);
/// All that a page copies or drags has to be there after this long.
const READ: Duration = Duration::from_secs(10);
const LINKS: &str = "text/uri-list";
/// What of a page's drag another app may get, once the pointer leaves the page.
const LEAVES: [&str; 3] = [LINKS, "text/plain;charset=utf-8", "image/png"];

/// What a page says of a copy or a drag of its own.
#[derive(Default)]
pub struct Offered {
    pub formats: Vec<String>,
    pub actions: Option<DndAction>,
}

/// How many reads still run, and when the last one began or ended.
type Reads = Arc<Mutex<(usize, Instant)>>;

/// Where an offer's bytes come from.
pub struct Given {
    read: Option<Read>,
    source: Option<WlDataSource>,
    reads: Reads,
}

impl Given {
    pub fn clip(read: Read) -> Given {
        Given { read: Some(read), source: None, reads: no_reads() }
    }

    pub fn send(&self, format: String, to: OwnedFd) {
        if let Some(source) = &self.source {
            return source.send(format, to.as_fd());
        }
        let Some(read) = self.read.clone() else { return };
        let reads = self.reads.clone();
        let count = |reads: &Reads, now: fn(usize) -> usize| {
            let mut reads = reads.lock().unwrap_or_else(PoisonError::into_inner);
            *reads = (now(reads.0), Instant::now());
        };
        count(&reads, |n| n + 1);
        std::thread::spawn(move || {
            if let Some(data) = read(&format) {
                std::fs::File::from(to).write_all(&data).ok();
            }
            count(&reads, |n| n - 1);
        });
    }

    pub fn finished(&self) {
        if let Some(source) = &self.source {
            source.dnd_finished();
        }
    }
}

/// What a page writes of each format; one that is too much or not whole within `within` is left out.
fn read_all(pipes: Vec<(String, PipeReader)>, within: Duration) -> Vec<(String, Vec<u8>)> {
    let end = Instant::now() + within;
    let whole = |mut from: PipeReader| {
        let (mut data, mut part) = (Vec::new(), vec![0; 1 << 16]);
        while data.len() as u64 <= MAX_CLIP {
            let left = end.checked_duration_since(Instant::now())?;
            let left = Timespec { tv_sec: left.as_secs() as _, tv_nsec: left.subsec_nanos() as _ };
            if rustix::io::retry_on_intr(|| poll(&mut [PollFd::new(&from, PollFlags::IN)], Some(&left))).ok()? == 0 {
                return None;
            }
            match from.read(&mut part).ok()? {
                0 => return Some(data),
                read => data.extend_from_slice(&part[..read]),
            }
        }
        None
    };
    pipes.into_iter().filter_map(|(format, from)| Some((format, whole(from)?))).collect()
}

/// Has `source` write those of `wanted` that are among `formats`, and hands them to `then` on a thread.
pub fn read_from(source: &WlDataSource, wanted: &[&str], formats: &[String], then: impl FnOnce(Vec<(String, Vec<u8>)>) + Send + 'static) {
    let pipes = wanted
        .iter()
        .filter(|format| formats.iter().any(|f| f == *format))
        .filter_map(|format| {
            let (from, to) = std::io::pipe().ok()?;
            source.send((*format).to_owned(), to.as_fd());
            Some(((*format).to_owned(), from))
        })
        .collect();
    std::thread::spawn(move || then(read_all(pipes, READ)));
}

fn no_reads() -> Reads {
    Arc::new(Mutex::new((0, Instant::now())))
}

/// Tells a page that its drag ended. One that only hears "cancelled" never tells its own scripts.
fn over_for(source: &WlDataSource, as_what: DndAction) {
    source.action(as_what);
    source.dnd_drop_performed();
    source.dnd_finished();
}

pub struct Drag {
    page: String,
    /// `None` for what the shell lets go over the page.
    source: Option<WlDataSource>,
    read: Option<Read>,
    formats: Vec<String>,
    actions: DndAction,
    icon: Option<ObjectId>,
    /// Nothing is offered to the page before its own drag was looked at.
    looked: bool,
    over: Option<ObjectId>,
    offer: Option<WlDataOffer>,
    accepted: bool,
    action: DndAction,
    let_go: Option<Instant>,
    /// Where it was let go; the pointer may be elsewhere before the page answers.
    place: Option<(String, f64, f64)>,
    reads: Reads,
    turns: u8,
    turned: Instant,
    asked: Option<Instant>,
}

impl Drag {
    pub fn page(&self) -> &str {
        &self.page
    }
}

fn offered(source: &WlDataSource) -> (Vec<String>, DndAction) {
    let offered = source.data::<Mutex<Offered>>().map(|o| o.lock().unwrap_or_else(PoisonError::into_inner));
    offered.map(|o| (o.formats.clone(), o.actions.unwrap_or(DndAction::Copy))).unwrap_or((Vec::new(), DndAction::Copy))
}

/// Whether a list of addresses names a file.
fn names_files(links: &[u8]) -> bool {
    links.split(|b| matches!(b, b'\n' | b'\r')).any(|line| line.trim_ascii_start().get(..5).is_some_and(|scheme| scheme.eq_ignore_ascii_case(b"file:")))
}

impl Core {
    /// The page of `origin` begins to drag something of its own, by the press `serial`. One that
    /// says so after the button went up there drags nothing.
    pub fn drag_starts(&mut self, source: WlDataSource, origin: &WlSurface, icon: Option<WlSurface>, serial: u32) {
        let held = self.drag.is_none() && self.held.iter().any(|(_, press)| *press == serial);
        let page = self.surfs.get(&origin.id()).map(|s| s.page.clone()).filter(|page| held && self.pressed.as_ref() == Some(page));
        let Some(page) = page else { return over_for(&source, DndAction::None) };
        self.point_nowhere();
        let (formats, actions) = offered(&source);
        let icon = icon.map(|i| i.id());
        if let Some(s) = icon.as_ref().and_then(|id| self.surfs.get_mut(id)) {
            (s.role, s.page) = (Role::Icon, page.clone());
        }
        self.drags += 1;
        let (this, tell) = (self.drags, self.tell.clone());
        read_from(&source, &LEAVES, &formats, move |held| tell(Cmd::Looked(this, held)));
        self.drag = Some(Drag {
            page,
            source: Some(source),
            read: None,
            formats,
            actions,
            icon,
            looked: false,
            over: None,
            offer: None,
            accepted: false,
            action: DndAction::None,
            let_go: None,
            place: None,
            reads: no_reads(),
            turns: 0,
            turned: Instant::now(),
            asked: None,
        });
    }

    pub fn drag_looked(&mut self, drag: u64, held: Vec<(String, Vec<u8>)>) {
        let Some(own) = self.drag.as_mut().filter(|d| d.source.is_some() && self.drags == drag) else { return };
        if held.iter().any(|(format, data)| format == LINKS && names_files(data)) {
            return self.drag_ends(false);
        }
        own.looked = true;
        lock(&self.shown).dragged = Some((own.page.clone(), held));
        self.drag_moves();
        self.wake();
    }

    /// The shell let something go over a page.
    pub fn drops(&mut self, page: String, (x, y): (f64, f64), formats: Vec<String>, read: Read) {
        self.drag_ends(false);
        self.point_nowhere();
        self.at = Some((page.clone(), x, y));
        let place = self.at.clone();
        self.drag = Some(Drag {
            page,
            source: None,
            read: Some(read),
            formats,
            actions: DndAction::Copy,
            icon: None,
            looked: true,
            over: None,
            offer: None,
            accepted: false,
            action: DndAction::None,
            let_go: None,
            place,
            reads: no_reads(),
            turns: 0,
            turned: Instant::now(),
            asked: None,
        });
        self.drag_moves();
        self.drag_moves();
        if let Some(drag) = &mut self.drag {
            drag.let_go = Some(Instant::now());
        }
    }

    /// The pointer moved with something it drags; false when it drags nothing.
    pub fn drag_moves(&mut self) -> bool {
        let Some(drag) = self.drag.as_ref() else { return false };
        if drag.looked && drag.let_go.is_none() {
            self.drag_shows();
        }
        true
    }

    fn drag_shows(&mut self) {
        let Some(drag) = self.drag.as_ref() else { return };
        let inside = self.at.as_ref().is_some_and(|(page, x, y)| {
            let (w, h) = self.pages.get(page).map_or((0, 0), |p| p.size);
            *page == drag.page && *x >= 0. && *y >= 0. && *x < f64::from(w) && *y < f64::from(h)
        });
        let over = self.under().filter(|_| inside);
        let (now, serial) = (self.now(), self.next());
        let Some(device) = self.devices.first().cloned() else { return };
        let at = over.as_ref().and_then(|id| self.surfs.get(id)).zip(self.at.as_ref());
        let at = at.map(|(s, (_, x, y))| (s.res.clone(), x - f64::from(s.at.0), y - f64::from(s.at.1)));
        let Some(drag) = self.drag.as_mut() else { return };
        if over == drag.over {
            if let Some((_, x, y)) = at {
                device.motion(now, x, y);
            }
            return;
        }
        if drag.over.take().is_some() {
            device.leave();
        }
        (drag.offer, drag.accepted, drag.action) = (None, false, DndAction::None);
        let Some(((res, x, y), client)) = at.zip(device.client()) else { return };
        let given = Given { read: drag.read.clone(), source: drag.source.clone(), reads: drag.reads.clone() };
        let Ok(offer) = client.create_resource::<WlDataOffer, Given, Core>(&self.handle, device.version(), given) else { return };
        device.data_offer(&offer);
        drag.formats.iter().for_each(|format| offer.offer(format.clone()));
        offer.source_actions(drag.actions);
        device.enter(serial, &res, x, y, Some(&offer));
        (drag.over, drag.offer) = (over, Some(offer));
    }

    fn offers(&mut self, offer: &WlDataOffer) -> Option<&mut Drag> {
        self.drag.as_mut().filter(|d| d.offer.as_ref() == Some(offer))
    }

    /// The page says whether it takes what is over it, and as what.
    pub fn drag_accepted(&mut self, offer: &WlDataOffer, format: Option<String>) {
        let Some(drag) = self.offers(offer) else { return };
        drag.accepted = format.is_some();
        if let Some(source) = &drag.source {
            source.target(format);
        }
    }

    pub fn drag_acts(&mut self, offer: &WlDataOffer, wanted: DndAction, best: DndAction) {
        let Some(drag) = self.offers(offer) else { return };
        let both = drag.actions & wanted;
        drag.action = [best, DndAction::Copy, DndAction::Move].into_iter().find(|a| !a.is_empty() && both.contains(*a)).unwrap_or(DndAction::None);
        offer.action(drag.action);
        if let Some(source) = &drag.source {
            source.action(drag.action);
        }
        if drag.asked.take().is_some() {
            (drag.turns, drag.turned) = (drag.turns.saturating_add(1), Instant::now());
        }
    }

    /// The button went up; false when the pointer dragged nothing.
    pub fn drag_let_go(&mut self) -> bool {
        let Some(drag) = &self.drag else { return false };
        self.held.clear();
        self.drag_ends(drag.accepted && !drag.action.is_empty());
        true
    }

    /// How long until the page's answer to what was let go over it is looked at again.
    pub fn drag_waits(&self) -> Option<Duration> {
        self.drag.as_ref()?.let_go.map(|_| TURN)
    }

    pub fn drag_expires(&mut self) {
        let Some((drag, at)) = self.drag.as_mut().and_then(|d| d.let_go.map(|at| (d, at))) else { return };
        if at.elapsed() >= ANSWER {
            return self.drag_ends(false);
        }
        let (running, last) = *drag.reads.lock().unwrap_or_else(PoisonError::into_inner);
        if last > drag.turned {
            (drag.turns, drag.turned, drag.asked) = (0, last, None);
        }
        if drag.asked.is_some_and(|at| at.elapsed() >= UNANSWERED) {
            (drag.turns, drag.turned, drag.asked) = (drag.turns.saturating_add(1), Instant::now(), None);
        }
        if running > 0 || drag.asked.is_some() || drag.turned.elapsed() < TURN {
            return;
        }
        if drag.turns >= TURNS && drag.accepted && !drag.action.is_empty() {
            return self.drag_ends(true);
        }
        drag.asked = Some(Instant::now());
        let place = drag.place.clone();
        let pointer = std::mem::replace(&mut self.at, place);
        self.drag_shows();
        self.at = pointer;
    }

    /// Ends the drag, over the page that takes it or with nothing.
    pub fn drag_ends(&mut self, taken: bool) {
        let Some(drag) = self.drag.take() else { return };
        if let Some(device) = self.devices.first().filter(|_| drag.over.is_some()) {
            if taken { device.drop() } else { device.leave() }
        }
        match &drag.source {
            Some(source) if taken => source.dnd_drop_performed(),
            Some(source) => over_for(source, DndAction::None),
            None => {}
        }
        if let Some(s) = drag.icon.and_then(|id| self.surfs.get_mut(&id)) {
            s.role = Role::None;
        }
        {
            let mut shown = lock(&self.shown);
            shown.dragged = None;
            shown.carried = Some((drag.page.clone(), None));
            if drag.source.is_none() && !taken {
                shown.refused = Some(drag.page);
            }
        }
        self.held.clear();
        self.aim();
        self.wake();
    }

    pub fn drag_picture(&self, page: String, picture: Picture) {
        lock(&self.shown).carried = Some((page, Some(picture)));
        self.wake();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_that_names_a_file_is_found_however_it_is_written() {
        assert!(names_files(b"https://a.test/\r\nFILE:///a.txt") && names_files(b"# note\n  file:/a.txt"));
        assert!(!names_files(b"https://a.test/file:///a.txt\r\n") && !names_files(b""));
    }

    #[test]
    fn a_page_that_never_ends_what_it_writes_is_not_waited_for() {
        let pipe = |format: &str| {
            let (from, to) = std::io::pipe().unwrap();
            ((format.to_owned(), from), to)
        };
        let ((whole, mut written), (stuck, open)) = (pipe("whole"), pipe("stuck"));
        written.write_all(b"all of it").unwrap();
        drop(written);
        let began = Instant::now();
        assert_eq!(read_all(vec![whole, stuck], Duration::from_millis(100)), [("whole".to_owned(), b"all of it".to_vec())]);
        assert!(began.elapsed() < Duration::from_secs(5));
        drop(open);
    }
}
