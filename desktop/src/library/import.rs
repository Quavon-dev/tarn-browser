// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Import from another browser: read on a worker thread, where macOS may show its keychain
//! question, then written here a batch per frame. Bookmark files come in and go out here too.

use std::cell::Cell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use browser_core::bookmark_html;
use browser_core::import::{self as data, Kinds, PendingHistory, Read, Report};
use import::{Bookmark, Parsed, Source};
use rune::{FileDialogOptions, Pixels, Tx, Waker};
use store::Id;

use crate::state::{State, now};

/// The engine answers every cookie write; a store closed meanwhile may never do so.
const TIMEOUT: Duration = Duration::from_secs(120);

/// How often the reading thread and the engine are asked whether they are done.
const ANSWER_CHECK: Duration = Duration::from_millis(50);

const NO_FILE_DIALOG: &str = "Your system offers no file dialog, so bookmarks cannot go to or come from a file.";

const REFUSED_SINCE: &str = "Nothing was imported: this profile can no longer take imported data.";

#[derive(Default)]
pub struct Import {
    /// The browsers found on this device.
    pub sources: Vec<Source>,
    /// The icons of their apps, read from this device only.
    pub icons: HashMap<import::Browser, Pixels>,
    drawing: Option<Receiver<HashMap<import::Browser, Pixels>>>,
    /// The one picked on the Import page.
    pub picked: usize,
    job: Option<Job>,
    /// The bookmark file being read, and the profile it goes into.
    file: Option<(Id, Receiver<import::Result<Parsed<Bookmark>>>)>,
    /// How the last import went, shown above the list.
    pub note: Option<String>,
}

struct Job {
    name: &'static str,
    browser: import::Browser,
    profile: Id,
    stage: Stage,
}

enum Stage {
    Reading(Receiver<Box<Read>>),
    History(PendingHistory, Box<Read>),
    Cookies(Rc<Cell<Option<Report>>>, Instant),
}

impl Import {
    pub fn find(&mut self) {
        self.sources = std::env::home_dir().map(|h| import::detect::sources(&h)).unwrap_or_default();
    }

    /// Reads the icons of the browsers found, off the main thread as each is drawn in many sizes.
    pub fn draw_icons(&mut self, wake: Option<Waker>) {
        let (send, answer) = channel();
        let browsers: Vec<_> = self.sources.iter().map(|s| s.browser).collect();
        std::thread::spawn(move || {
            let icon = |browser: import::Browser| {
                let (w, h, rgba) = rune::image::png_rgba_bytes(&crate::native::app_icon_png(&[browser.mac_bundle()], 256)?)?;
                Some((browser, Pixels::from_rgba(w, h, rgba)))
            };
            send.send(browsers.into_iter().filter_map(icon).collect()).ok();
            if let Some(wake) = wake {
                wake();
            }
        });
        self.drawing = Some(answer);
    }

    /// True once the icons are there.
    pub fn poll_icons(&mut self) -> bool {
        let Some(icons) = self.drawing.as_ref().and_then(|d| d.try_recv().ok()) else { return false };
        (self.icons, self.drawing) = (icons, None);
        true
    }

    /// When the running import takes its next step; nothing else wakes the window for it.
    pub fn due(&self) -> Option<Duration> {
        let job = self.job.as_ref().map(|j| if matches!(j.stage, Stage::History(..)) { data::BATCH_PAUSE } else { ANSWER_CHECK });
        job.or(self.file.as_ref().map(|_| ANSWER_CHECK))
    }

    /// What is being imported from.
    pub fn running(&self) -> Option<&'static str> {
        self.job.as_ref().map(|j| j.name).or(self.file.as_ref().map(|_| "a bookmark file"))
    }
}

#[cfg(test)]
impl Import {
    pub fn pretend(&mut self, runs: bool) {
        let stage = Stage::Cookies(Rc::default(), Instant::now() + Duration::from_secs(600));
        self.job = runs.then_some(Job { name: "Firefox", browser: import::Browser::Firefox, profile: 1, stage });
    }
}

impl State {
    /// What the shown profile cannot take an import for, if anything.
    pub fn import_refused(&self) -> Option<&'static str> {
        let refused = self.model.profile().is_none_or(|(private, id)| self.core.import_target(private, id).is_err());
        refused.then_some("Private and Lockdown profiles keep website data in memory only. Switch to a space of a normal profile to import into it.")
    }

    /// Imports from a source: everything it has, or its history and bookmarks only.
    pub fn start_import(&mut self, ix: usize, everything: bool) {
        let (Some(source), Some((private, profile))) = (self.library.import.sources.get(ix).cloned(), self.model.profile()) else { return };
        if self.library.import.running().is_some() || self.import_refused().is_some() || !self.engine.open_profile(&self.core, private, profile) {
            return;
        }
        let kinds = Kinds::chosen(&source, everything);
        let (browser, name) = (source.browser, source.browser.name());
        let (tx, rx) = channel();
        std::thread::spawn(move || tx.send(Box::new(data::read(&source, kinds))));
        self.library.import.note = None;
        self.library.import.job = Some(Job { name, browser, profile, stage: Stage::Reading(rx) });
    }

    /// Asks for a bookmark file to add to the shown profile.
    pub fn pick_bookmark_file(&mut self, tx: &mut Tx) {
        if self.library.import.running().is_some() {
            return;
        }
        if let Some(why) = self.import_refused() {
            return self.show_toast(why);
        }
        let Some(profile) = self.saved_profile() else { return };
        let filters = vec![("Bookmarks".to_owned(), bookmark_html::EXTENSIONS.map(str::to_owned).into())];
        tx.open_file(FileDialogOptions { title: "Import Bookmarks".into(), filters, ..Default::default() }, move |s: &mut State, picked, _| match picked {
            Ok(Some(path)) => s.read_bookmark_file(profile, path),
            Ok(None) => {}
            Err(_) => s.show_toast(NO_FILE_DIALOG),
        });
    }

    fn read_bookmark_file(&mut self, profile: Id, path: PathBuf) {
        if self.library.import.running().is_some() {
            return;
        }
        let (tx, rx) = channel();
        std::thread::spawn(move || tx.send(bookmark_html::read(&path)));
        self.library.import.note = None;
        self.library.import.file = Some((profile, rx));
    }

    /// Adds what was read from a bookmark file; true once that is done.
    fn poll_bookmark_file(&mut self) -> bool {
        let Some((profile, rx)) = &self.library.import.file else { return false };
        let read = match rx.try_recv() {
            Ok(read) => read,
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => Err(import::Error::Format("bookmarks")),
        };
        let added = match read {
            Ok(parsed) => self.core.import_bookmark_file(*profile, &parsed),
            Err(e) => Ok(Err(e)),
        };
        self.library.import.file = None;
        let note = added.map_or_else(|_| REFUSED_SINCE.to_owned(), |added| bookmark_html::summary(&added));
        self.show_toast(note.clone());
        self.library.import.note = Some(note);
        true
    }

    /// Saves every bookmark of the profile as one bookmark file where the user says.
    pub fn export_bookmarks(&mut self, tx: &mut Tx) {
        if self.saved_profile().is_none() {
            return self.show_toast("A private space's bookmarks are never kept");
        }
        let marks = self.bookmarks();
        if marks.is_empty() {
            return self.show_toast(bookmark_html::NONE_TO_EXPORT);
        }
        let options = FileDialogOptions { title: "Export Bookmarks".into(), file_name: Some(bookmark_html::EXPORT_NAME.into()), ..Default::default() };
        tx.save_file(options, move |s: &mut State, picked, _| {
            let path = match picked {
                Ok(Some(path)) => path,
                Ok(None) => return,
                Err(_) => return s.show_toast(NO_FILE_DIALOG),
            };
            match bookmark_html::write(&path, &bookmark_html::html(&marks)) {
                Ok(()) => s.offer("Bookmarks exported", "Show", move |_, _| crate::native::reveal_in_finder(&path)),
                Err(e) => s.show_toast(format!("The bookmarks could not be saved: {e}")),
            }
        });
    }

    fn write_import(&mut self, job: &Job, mut read: Box<Read>) -> Result<Stage, data::Refused> {
        // On the Mac Chromium keeps its own jar; the profile's is written by `Core::import`.
        if cfg!(target_os = "macos")
            && let Some(seat) = crate::web::seat(&self.core, (false, job.profile))
            && let Some(Ok(cookies)) = &mut read.cookies
        {
            engine::osr::import_cookies(&seat, cookies.items.iter().cloned().map(|mut c| data::engine_cookie(&mut c)).collect(), now() / 1000, |_, _| {});
        }
        let report = Rc::new(Cell::new(None));
        let done = report.clone();
        self.core.import(job.profile, job.browser, *read, move |r| done.set(Some(r)))?;
        Ok(Stage::Cookies(report, Instant::now()))
    }
}

/// Takes the running import one step on; true when the shelf shows something new.
pub fn poll(s: &mut State) -> bool {
    let Some(mut job) = s.library.import.job.take() else { return s.poll_bookmark_file() };
    let next = match std::mem::replace(&mut job.stage, Stage::Cookies(Rc::default(), Instant::now())) {
        Stage::Reading(rx) => match rx.try_recv() {
            Ok(mut read) => match PendingHistory::take(&mut read, &s.core.disk, job.profile) {
                Some(pending) => Ok(Stage::History(pending, read)),
                None => s.write_import(&job, read).map_err(|_| (None, None)),
            },
            Err(TryRecvError::Empty) => Ok(Stage::Reading(rx)),
            Err(TryRecvError::Disconnected) => Err((Some(data::summary(job.name, None)), Some(Report::default()))),
        },
        Stage::History(mut pending, mut read) => {
            if s.core.import_history_batch(job.profile, &mut pending) {
                Ok(Stage::History(pending, read))
            } else {
                pending.finish(&mut read);
                s.write_import(&job, read).map_err(|_| (None, None))
            }
        }
        Stage::Cookies(report, since) => match report.take() {
            Some(r) => Err((Some(data::summary(job.name, Some(&r))), Some(r))),
            None if since.elapsed() > TIMEOUT => Err((Some(data::summary(job.name, None)), Some(Report::default()))),
            None => Ok(Stage::Cookies(report, since)),
        },
    };
    match next {
        Ok(stage) => {
            job.stage = stage;
            s.library.import.job = Some(job);
            false
        }
        Err((note, report)) => {
            s.setup_imported(report.as_ref());
            let note = note.unwrap_or_else(|| REFUSED_SINCE.into());
            s.show_toast(format!("Import from {} finished", job.name));
            s.library.import.note = Some(note);
            // Imported spaces and their tabs show at once.
            s.model.reload_spaces(&s.core);
            s.model.reload_space(&s.core);
            s.sync();
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::tests::fresh;

    #[test]
    fn a_bookmark_file_is_read_beside_the_window_and_says_what_came_in() {
        let mut s = fresh();
        let profile = s.model.profile().unwrap().1;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("b.html");
        std::fs::write(&path, "<DL><DT><A HREF=https://a.test/>A</A><DT><A HREF=about:blank>No</A></DL>").unwrap();
        let read = |s: &mut State| {
            s.read_bookmark_file(profile, path.clone());
            assert_eq!((s.library.import.running(), s.library.import.due()), (Some("a bookmark file"), Some(ANSWER_CHECK)));
            let since = Instant::now();
            while !poll(s) {
                assert!(since.elapsed() < Duration::from_secs(20));
                std::thread::sleep(Duration::from_millis(2));
            }
            assert_eq!((s.library.import.running(), s.library.import.due()), (None, None));
            s.library.import.note.clone().unwrap()
        };
        assert_eq!(read(&mut s), "1 bookmark imported, 1 skipped");
        assert_eq!(s.bookmarks().iter().map(|b| b.title.as_str()).collect::<Vec<_>>(), ["Imported from Bookmark File", "A"]);
        assert_eq!(read(&mut s), "0 bookmarks imported, 2 skipped");
        s.core.disk.set_profile_shield_level(profile, shield::ShieldLevel::Lockdown).unwrap();
        assert_eq!(read(&mut s), REFUSED_SINCE, "it went to Lockdown while the picker was open");
        assert_eq!(s.bookmarks().len(), 2);
    }

    #[test]
    fn an_import_wakes_the_window_for_its_next_step_until_it_is_done() {
        let mut s = fresh();
        assert_eq!(s.library.import.due(), None);
        let profile = s.model.profile().unwrap().1;
        let visits = (0..2500).map(|i| import::Visit { url: format!("https://a.test/{i}"), title: String::new(), visited_at: now() - i }).collect();
        let mut read = Box::new(Read { history: Some(Ok(import::Parsed { items: visits, skipped: 0 })), ..Read::default() });
        let pending = PendingHistory::take(&mut read, &s.core.disk, profile).unwrap();
        s.library.import.job = Some(Job { name: "Firefox", browser: import::Browser::Firefox, profile, stage: Stage::History(pending, read) });
        assert_eq!(s.library.import.due(), Some(data::BATCH_PAUSE));
        poll(&mut s);
        assert_eq!(s.library.import.due(), Some(data::BATCH_PAUSE), "a second part is left");
        for _ in 0..3 {
            poll(&mut s);
        }
        assert_eq!(s.library.import.due(), None);
    }
}
