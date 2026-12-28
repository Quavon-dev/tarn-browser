// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Import from another browser: read on a worker thread, where macOS may show its keychain
//! question, then written here a batch per frame.

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use browser_core::import::{self as data, Kinds, PendingHistory, Read, Report};
use import::Source;
use rune::{Pixels, Waker};
use store::Id;

use crate::state::{State, now};

/// The engine answers every cookie write; a store closed meanwhile may never do so.
const TIMEOUT: Duration = Duration::from_secs(120);

/// How often the reading thread and the engine are asked whether they are done.
const ANSWER_CHECK: Duration = Duration::from_millis(50);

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
        self.job.as_ref().map(|j| if matches!(j.stage, Stage::History(..)) { data::BATCH_PAUSE } else { ANSWER_CHECK })
    }

    /// The browser being imported from.
    pub fn running(&self) -> Option<&'static str> {
        self.job.as_ref().map(|j| j.name)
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
        if self.library.import.job.is_some() || self.import_refused().is_some() || !self.engine.open_profile(&self.core, private, profile) {
            return;
        }
        let kinds = Kinds::chosen(&source, everything);
        let (browser, name) = (source.browser, source.browser.name());
        let (tx, rx) = channel();
        std::thread::spawn(move || tx.send(Box::new(data::read(&source, kinds))));
        self.library.import.note = None;
        self.library.import.job = Some(Job { name, browser, profile, stage: Stage::Reading(rx) });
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
    let Some(mut job) = s.library.import.job.take() else { return false };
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
            let note = note.unwrap_or_else(|| "Nothing was imported: this profile can no longer take imported data.".into());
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
