// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The screenshots the system saved, listed under the downloads and the snapshots while the user wants them there.

use std::sync::mpsc::{Receiver, TryRecvError, channel};

use browser_core::library::{ago, matches};
use browser_core::system_screenshots::{SHOW, Shot, folder, list};

use super::Row;
use crate::state::{State, now};

#[derive(Default)]
pub struct Shots {
    listed: Vec<Shot>,
    next: Option<Receiver<Vec<Shot>>>,
    /// Counts readings, so the shelf is built again after each.
    pub readings: usize,
}

impl Shots {
    fn put(&mut self, shots: Vec<Shot>) {
        self.listed = shots;
        self.next = None;
        self.readings += 1;
    }

    pub fn poll(&mut self) {
        match self.next.as_ref().map(Receiver::try_recv) {
            Some(Ok(shots)) => self.put(shots),
            Some(Err(TryRecvError::Disconnected)) => self.put(Vec::new()),
            Some(Err(TryRecvError::Empty)) | None => {}
        }
    }
}

impl State {
    /// Reads the folder again, off the main thread; while the switch is off nothing is read or kept.
    pub fn read_shots(&mut self) {
        if !SHOW.on(&self.core.disk) {
            return self.library.shots.put(Vec::new());
        }
        let (send, answer) = channel();
        let wake = self.engine.waker.clone();
        std::thread::spawn(move || {
            send.send(folder(crate::native::screenshot_location()).map(|dir| list(&dir)).unwrap_or_default()).ok();
            if let Some(wake) = wake {
                wake();
            }
        });
        self.library.shots.next = Some(answer);
    }

    /// The shots under their heading, the newest first; none in a private space.
    pub(super) fn shot_rows(&self, query: &str) -> Vec<Row> {
        let (store, at) = (&self.core.disk, now());
        let found = self.library.shots.listed.iter().filter(|s| !self.model.private() && matches(query, &s.name, ""));
        let rows: Vec<Row> = found.map(|s| Row::Shot(s.clone(), ago(store, s.modified_ms, at))).collect();
        if rows.is_empty() { rows } else { [Row::Heading("System screenshots")].into_iter().chain(rows).collect() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::Shelf;

    #[test]
    fn the_systems_screenshots_follow_the_downloads_only_while_the_switch_is_on() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = State::open(dir.path());
        s.demo_library();
        s.show_shelf(Shelf::Downloads);
        assert!(s.library.shots.next.is_none(), "off by default, so nothing is read");
        let names =
            |s: &State| s.library.rows.iter().filter_map(|r| if let Row::Shot(shot, _) = r { Some(shot.name.clone()) } else { None }).collect::<Vec<_>>();
        let shot = |name: &str| Shot { path: dir.path().join(name), name: name.into(), modified_ms: now() };
        s.library.shots.put(vec![shot("Screenshot 2.png"), shot("Screenshot 1.png")]);
        s.refresh_library();
        assert_eq!(names(&s), ["Screenshot 2.png", "Screenshot 1.png"]);
        let first = s.library.rows.iter().position(|r| matches!(r, Row::Heading("System screenshots"))).unwrap();
        assert!(matches!(s.library.rows[first - 1], Row::Download { .. }) && first + 3 == s.library.rows.len());
        s.library.query = rune::TextEdit::new("nothing like it");
        s.refresh_library();
        assert!(matches!(s.library.rows[..], [Row::Note(_)]), "no heading without a hit");
        s.library.query = rune::TextEdit::new("");
        s.library.shelf = Some(Shelf::Snapshots);
        s.refresh_library();
        assert_eq!(names(&s), ["Screenshot 2.png", "Screenshot 1.png"], "below the snapshots too");
        let mut rt = rune::Runtime::new(s, crate::views::view, (1280.0, 800.0), rune::Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert!(rt.presented("shots-film").is_some());
        for shelf in [Shelf::Snapshots, Shelf::Downloads] {
            rt.update(move |s, _| {
                s.set_switch(SHOW, false);
                s.show_shelf(shelf);
            });
            for _ in 0..30 {
                rt.frame(1.0 / 60.0);
            }
            assert!(names(&rt.state).is_empty(), "{shelf:?}");
            assert!(rt.presented("shots-film").is_none(), "nothing of them is left");
        }
    }
}
