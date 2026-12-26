// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What is dragged over an offscreen page: something of the page itself, which stays inside it, or
//! files dropped on it. Chromium leaves both to the shell for a page it draws offscreen.

use super::*;

/// A page that takes longer to say what it does with what was let go over it gets nothing.
const ANSWER: Duration = Duration::from_secs(2);

#[derive(Default)]
pub(super) struct Drag {
    held: RefCell<Option<Held>>,
    /// Files the page got, and whether they went back to the shell since Chromium would open one.
    given: RefCell<(Vec<PathBuf>, bool)>,
    /// The pointer's shape without a drag.
    cursor: Cell<Cursor>,
}

struct Held {
    data: DragData,
    allowed: DragOperationsMask,
    /// None for something of the page.
    files: Vec<PathBuf>,
    inside: bool,
    /// How many steps the page has yet to answer, and what it would do as it said last.
    asked: u32,
    takes: DragOperationsMask,
    /// Where and when it was let go; the page's next answer decides.
    let_go: Option<(MouseEvent, Instant)>,
}

/// What the pointer carries: its picture and the point of it that is under the pointer.
#[derive(Debug)]
pub struct Carried {
    pub picture: PageFrame,
    pub hotspot: (f32, f32),
}

/// Chromium ends itself over a name that the system's language settings cannot read.
#[cfg(target_os = "linux")]
fn readable(file: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    unsafe extern "C" {
        fn mbstowcs(to: *mut u32, from: *const std::ffi::c_char, most: usize) -> usize;
    }
    // SAFETY: `name` ends in a null byte, and without a place to write to nothing is written.
    std::ffi::CString::new(file.as_os_str().as_bytes()).is_ok_and(|name| unsafe { mbstowcs(std::ptr::null_mut(), name.as_ptr(), 0) } != usize::MAX)
}

#[cfg(not(target_os = "linux"))]
fn readable(_file: &Path) -> bool {
    true
}

fn picture(data: &DragData, scale: f32) -> Option<Carried> {
    let (mut width, mut height) = (0, 0);
    let bitmap =
        data.image()?.as_bitmap(scale, ColorType::RGBA_8888, AlphaType::POSTMULTIPLIED, Some(&mut width), Some(&mut height)).filter(|b| b.size() > 0)?;
    let mut rgba = vec![0; bitmap.size()];
    bitmap.data(Some(&mut rgba), 0);
    let (width, height) = (u32::try_from(width).ok()?, u32::try_from(height).ok()?);
    let at = data.image_hotspot();
    (rgba.len() == width as usize * height as usize * 4).then_some(Carried { picture: PageFrame { width, height, rgba }, hotspot: (at.x as f32, at.y as f32) })
}

impl PageState {
    fn host(&self) -> Option<BrowserHost> {
        self.browser.borrow().as_ref()?.host()
    }

    pub(super) fn show_cursor(&self, cursor: Cursor) {
        self.drag.cursor.set(cursor);
        if self.drag.held.borrow().is_none() {
            self.send(OsrEvent::Cursor(cursor));
        }
    }

    /// The page starts to drag something of its own; false when nothing holds it.
    pub(super) fn drag_starts(&self, data: &DragData, allowed: DragOperationsMask, scale: f32, pressed: bool) -> bool {
        let Some(own) = ImplDragData::clone(data).filter(|_| pressed && self.drag.held.borrow().is_none()) else { return false };
        own.reset_file_contents();
        own.clear_filenames();
        *self.drag.held.borrow_mut() =
            Some(Held { data: own, allowed, files: Vec::new(), inside: false, asked: 0, takes: DragOperationsMask::default(), let_go: None });
        self.send(OsrEvent::Carries(picture(data, scale).map(Box::new)));
        true
    }

    /// The pointer moved; true while it drags something.
    pub(super) fn drag_moves(&self, x: f32, y: f32, mods: Mods, (width, height): (i32, i32)) -> bool {
        let Some(host) = self.host() else { return false };
        if self.drag.held.borrow().as_ref().and_then(|held| held.let_go.as_ref()).is_some_and(|(_, at)| at.elapsed() > ANSWER) {
            self.drag.held.borrow_mut().iter_mut().for_each(|held| held.takes = DragOperationsMask::default());
            self.drag_ends();
        }
        let inside = (0. ..width as f32).contains(&x) && (0. ..height as f32).contains(&y);
        let (mut data, allowed, was_inside) = match self.drag.held.borrow_mut().as_mut() {
            None => return false,
            Some(held) if held.let_go.is_some() => return true,
            Some(held) => {
                if !inside {
                    held.takes = DragOperationsMask::default();
                }
                let was_inside = std::mem::replace(&mut held.inside, inside);
                held.asked += u32::from(inside) + u32::from(inside && !was_inside);
                (held.data.to_owned(), held.allowed, was_inside)
            }
        };
        let event = MouseEvent { x: x as i32, y: y as i32, modifiers: mods.flags() | LEFT_HELD };
        if inside {
            if !was_inside {
                host.drag_target_drag_enter(Some(&mut data), Some(&event), allowed);
            }
            host.drag_target_drag_over(Some(&event), allowed);
        } else if was_inside {
            host.drag_target_drag_leave();
            self.send(OsrEvent::Cursor(Cursor::NotAllowed));
        }
        true
    }

    /// The button went up; true if it let go of something.
    pub(super) fn drag_let_go(&self, x: f32, y: f32, mods: Mods, size: (i32, i32)) -> bool {
        if !self.drag_moves(x, y, mods, size) {
            return false;
        }
        let waits = self.drag.held.borrow_mut().as_mut().filter(|held| held.inside).map(|held| {
            held.let_go.get_or_insert((MouseEvent { x: x as i32, y: y as i32, modifiers: mods.flags() }, Instant::now()));
        });
        if waits.is_none() {
            self.drag_ends();
        }
        true
    }

    /// The page says what it would do with what is over it.
    pub(super) fn drag_answered(&self, takes: DragOperationsMask) {
        let let_go = match self.drag.held.borrow_mut().as_mut() {
            None => return,
            Some(held) => {
                held.takes = takes;
                held.asked = held.asked.saturating_sub(1);
                held.let_go.is_some() && held.asked == 0
            }
        };
        if let_go {
            self.drag_ends();
        } else {
            self.send(OsrEvent::Cursor(if takes == DragOperationsMask::default() { Cursor::NotAllowed } else { Cursor::Grabbing }));
        }
    }

    /// Gives the page what was let go over it if it takes it, and ends the drag; true if there was one.
    pub(super) fn drag_ends(&self) -> bool {
        let Some(held) = self.drag.held.take() else { return false };
        let Some(host) = self.host() else { return true };
        let at = held.let_go.map(|(at, _)| at).filter(|_| held.takes != DragOperationsMask::default());
        let own = held.files.is_empty();
        self.drag.given.replace((held.files, false));
        match &at {
            Some(at) => host.drag_target_drop(Some(at)),
            None if held.inside => host.drag_target_drag_leave(),
            None => {}
        }
        if own {
            let (x, y) = at.as_ref().map_or((0, 0), |at| (at.x, at.y));
            host.drag_source_ended_at(x, y, if at.is_some() { held.takes } else { DragOperationsMask::default() });
            host.drag_source_system_drag_ended();
            self.send(OsrEvent::Carries(None));
        }
        self.send(OsrEvent::Cursor(self.drag.cursor.get()));
        true
    }

    /// Chromium opens a dropped file the page did not take: the shell gets the files instead.
    pub(super) fn dropped_past(&self, url: &Url) -> bool {
        let mut given = self.drag.given.borrow_mut();
        let ours = url.scheme() == "file" && url.to_file_path().is_ok_and(|path| given.0.contains(&path));
        if ours && !std::mem::replace(&mut given.1, true) {
            self.send(OsrEvent::FilesLeft(given.0.clone()));
        }
        ours
    }
}

impl OsrView {
    /// Files the user dropped at a place of the page; those it leaves alone come back as `FilesLeft`.
    pub fn drop_files(&self, files: &[PathBuf], x: f32, y: f32, mods: Mods) {
        self.page.drag_ends();
        if !files.iter().all(|file| readable(file)) {
            return self.page.send(OsrEvent::FilesLeft(files.to_vec()));
        }
        let Some(data) = drag_data_create().filter(|_| !files.is_empty()) else { return };
        for file in files {
            let name = file.file_name().unwrap_or_default().to_string_lossy();
            data.add_file(Some(&CefString::from(&*file.to_string_lossy())), Some(&CefString::from(&*name)));
        }
        let allowed = sys::cef_drag_operations_mask_t::DRAG_OPERATION_COPY.into();
        *self.page.drag.held.borrow_mut() =
            Some(Held { data, allowed, files: files.to_vec(), inside: false, asked: 0, takes: DragOperationsMask::default(), let_go: None });
        self.page.drag_let_go(x, y, mods, (self.shape.width.get(), self.shape.height.get()));
    }
}
