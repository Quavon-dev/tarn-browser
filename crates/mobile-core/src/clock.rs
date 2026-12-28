// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::{Duration, Instant};

use browser_core::settings::Pressure;
use browser_core::tabs::TabKey;
use engine::lifecycle::{PING_EVERY, release_memory};

use crate::data::Platform;
use crate::device::Device;
use crate::shell::{Effect, Shell};

const MINUTE: Duration = Duration::from_secs(60);
/// How early a shell's timer may fire and still count as on time.
const SLACK: Duration = Duration::from_millis(500);
/// How long the pages of a store nothing uses any more have to let go of it.
const RETIRE_DELAY: Duration = Duration::from_secs(3);

/// What a shell has to draw again.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Change {
    #[default]
    Nothing,
    /// Only the colours, on the way from one space to the next.
    Colors,
    /// The assistant's answer grew.
    Chat,
    /// What is on screen, but none of the profile's stored data.
    Screen,
    Data,
}

pub(crate) struct Clock {
    pub(crate) active: bool,
    pinged: Option<Instant>,
    scheduled: Option<Instant>,
    slept: Option<Instant>,
    live: usize,
    was_active: bool,
    /// The stores to delete, since when, and whether the device was asked to.
    deleting: Vec<(String, Instant, bool)>,
}

impl Clock {
    pub(crate) fn new() -> Clock {
        Clock { active: false, pinged: None, scheduled: None, slept: None, live: 0, was_active: true, deleting: Vec::new() }
    }
}

fn due(last: Option<Instant>, every: Duration, now: Instant) -> bool {
    last.is_none_or(|last| now + SLACK >= last + every)
}

/// What a shell shows over the page when the user goes back.
#[derive(Clone, Copy, Debug, Default)]
pub struct Open {
    /// The page is still in view, with its questions.
    pub page: bool,
    pub field: bool,
    pub intro: bool,
    pub setup: bool,
    /// Any screen but the page.
    pub screen: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Back {
    /// A question waits for its answer; nothing moves.
    Stay,
    CloseField,
    EndIntro,
    CloseSetup,
    CloseScreen,
    PageBack,
    /// The system takes over and leaves Tarn.
    Leave,
}

impl<D: Platform> Shell<D> {
    /// Runs one action and what follows every action.
    pub fn step(&mut self, action: impl FnOnce(&mut Self) -> Vec<Effect>) -> Vec<Effect> {
        let before: Option<TabKey> = self.model.active;
        let mut effects = action(self);
        self.model.seen();
        self.keep_space_stills();
        effects.extend(self.settle_media(before));
        effects.extend(self.settle_pip());
        effects.extend(self.take_effects());
        effects
    }

    /// The work that comes round with time. A shell calls it at launch, when Tarn comes to the
    /// front or leaves it (`active`), every `PING_EVERY` while in front and every minute otherwise.
    /// `browsing` is false while a screen or the address field is open, when no schedule may switch
    /// the space.
    pub fn tick(&mut self, now: Instant, active: bool, browsing: bool) -> (Vec<Effect>, Change) {
        let mut effects = Vec::new();
        let mut change = Change::Nothing;
        let came_to_front = active && !self.clock.active;
        if active != self.clock.active {
            self.clock.active = active;
            self.clock.pinged = Some(now);
            if active {
                self.note_input(now);
            } else {
                effects.extend(self.ping_page(now, false));
            }
        } else if active && due(self.clock.pinged, PING_EVERY, now) {
            self.clock.pinged = Some(now);
            effects.extend(self.ping_page(now, true));
        }
        if active {
            change = self.sync_tick(came_to_front);
            let links = D::Device::take_links();
            if !links.is_empty() {
                self.open_app_links(links, now);
                change = change.max(Change::Screen);
            }
        }
        self.delete_retired(now);
        if self.settle_ring(now) {
            change = change.max(Change::Screen);
        }
        if due(self.clock.scheduled, MINUTE, now) {
            self.clock.scheduled = Some(now);
            if browsing {
                if let Ok((weekday, hour)) = self.core.disk.local_time() {
                    self.follow_schedule(weekday, hour, browser_core::now());
                }
                change = Change::Data;
            }
        }
        if due(Some(*self.clock.slept.get_or_insert(now)), MINUTE, now) {
            self.clock.slept = Some(now);
            if self.sleep_idle_tabs(now, Pressure::Normal) {
                change = change.max(Change::Screen);
            }
            let live = self.model.lifecycle.live().count();
            effects.extend(self.drop_back_forward_caches(now));
            let fewer = live < std::mem::replace(&mut self.clock.live, live);
            if release_memory(fewer, std::mem::replace(&mut self.clock.was_active, active), active) {
                D::Device::release_free();
            }
        }
        (effects, change)
    }

    /// Deletes the stores no space or profile uses any more; each stays listed until it is gone, so a
    /// later launch retries.
    fn delete_retired(&mut self, now: Instant) {
        self.clock.deleting.extend(self.retired.drain(..).map(|uuid| (uuid, now, false)));
        self.clock.deleting.retain_mut(|(uuid, since, asked)| {
            if !*asked {
                if now >= *since + RETIRE_DELAY {
                    D::Device::delete_store(uuid);
                    *asked = true;
                }
                return true;
            }
            let answer = D::Device::store_deleted(uuid);
            if answer == Some(true) {
                browser_core::profiles::set_retired(&self.core.disk, uuid, false);
            }
            answer.is_none()
        });
    }

    /// Takes the system's memory pressure and whether it saves power.
    pub fn device_state(&mut self, now: Instant, pressure: Pressure, saving_power: bool) -> Change {
        self.saving_power = saving_power;
        if pressure > Pressure::Normal && self.sleep_idle_tabs(now, pressure) { Change::Screen } else { Change::Nothing }
    }

    /// What the system's back does, topmost first.
    pub fn back(&self, open: Open) -> Back {
        if open.page && (self.active_prompt().is_some() || self.external.is_some()) {
            Back::Stay
        } else if open.field {
            Back::CloseField
        } else if open.intro {
            Back::EndIntro
        } else if open.setup {
            Back::CloseSetup
        } else if open.screen {
            Back::CloseScreen
        } else if self.active_page().is_some_and(|p| p.back) {
            Back::PageBack
        } else {
            Back::Leave
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::data::Memory;
    use crate::device::{DELETED_STORES, FREED, LINKS};

    fn open() -> (tempfile::TempDir, Shell<Memory>) {
        let dir = tempfile::tempdir().unwrap();
        let shell = Shell::open(dir.path());
        (dir, shell)
    }

    fn page(shell: &mut Shell<Memory>, url: &str) -> TabKey {
        let key = shell.new_tab(Some(url)).unwrap();
        shell.event(key, "committed", &json!({ "url": url, "title": "", "canGoBack": false, "canGoForward": false }), 1);
        shell.event(key, "finished", &json!({ "url": url, "title": "", "canGoBack": false, "canGoForward": false }), 1);
        key
    }

    fn pings(effects: &[Effect]) -> usize {
        effects.iter().filter(|e| matches!(e, Effect::Command(_, "ping", _))).count()
    }

    #[test]
    fn the_page_is_pinged_every_two_seconds_in_front_and_forgotten_behind() {
        let (_dir, mut shell) = open();
        let key = page(&mut shell, "https://a.test/");
        let start = Instant::now();
        assert_eq!(pings(&shell.tick(start, true, true).0), 0, "coming to the front only starts the clock");
        assert_eq!(pings(&shell.tick(start + Duration::from_secs(1), true, true).0), 0);
        assert_eq!(pings(&shell.tick(start + PING_EVERY - Duration::from_millis(1), true, true).0), 1, "a timer a moment early is on time");
        assert!(shell.hung(start + PING_EVERY + engine::lifecycle::HANG_AFTER));
        assert_eq!(pings(&shell.tick(start + PING_EVERY * 2, false, true).0), 0);
        assert!(!shell.hung(start + PING_EVERY * 20), "an app behind forgets the unanswered ping");
        assert_eq!(pings(&shell.tick(start + PING_EVERY * 20, false, true).0), 0);
        shell.event(key, "pong", &json!({ "seq": 0 }), 2);
        let later = start + PING_EVERY * 100;
        shell.tick(later, true, true);
        assert_eq!(pings(&shell.tick(later + PING_EVERY, true, true).0), 1, "coming back counts as input");
    }

    #[test]
    fn a_retired_store_goes_once_its_pages_let_go_and_stays_listed_until_then() {
        let (_dir, mut shell) = open();
        let listed = |shell: &Shell<Memory>| browser_core::profiles::retired_stores(&shell.core.disk);
        let start = Instant::now();
        let answer = |answer| DELETED_STORES.with_borrow_mut(|d| d.1 = answer);
        for (gone, left) in [(false, 1), (true, 0)] {
            browser_core::profiles::set_retired(&shell.core.disk, "a", true);
            shell.retired.push("a".into());
            DELETED_STORES.set((Vec::new(), None));
            shell.tick(start, true, true);
            assert!(DELETED_STORES.with_borrow(|d| d.0.is_empty()), "its pages have to let go first");
            for later in [3, 4] {
                shell.tick(start + Duration::from_secs(later), true, true);
            }
            assert_eq!(DELETED_STORES.with_borrow(|d| d.0.clone()), ["a"], "asked for once");
            assert_eq!(listed(&shell), ["a"]);
            answer(Some(gone));
            shell.tick(start + Duration::from_secs(5), true, true);
            assert_eq!(listed(&shell).len(), left, "a refused one is left to the next launch");
        }
    }

    #[test]
    fn links_from_other_apps_open_only_in_front() {
        let (_dir, mut shell) = open();
        let start = Instant::now();
        LINKS.set(vec!["https://link.test/".into()]);
        shell.tick(start, false, true);
        assert_eq!(LINKS.with_borrow(Vec::len), 1, "a link waits while Tarn is behind");
        let (_, change) = shell.tick(start, true, false);
        assert_eq!(change, Change::Screen);
        assert!(LINKS.with_borrow(Vec::is_empty));
        assert_eq!(shell.active_url(), "https://link.test/");
        assert_eq!(shell.tick(start, true, false).1, Change::Nothing, "it opens once");
    }

    #[test]
    fn a_schedule_switches_the_space_only_while_the_page_is_in_front() {
        let (_dir, mut shell) = open();
        let mut draft = shell.space_draft(None);
        draft.name = "Work".into();
        assert!(shell.save_space(&draft));
        let work = shell.model.space_ix;
        let mut draft = shell.space_draft(Some(work));
        draft.schedule = store::Schedule { days: 0b111_1111, start: 0, end: 0 };
        assert!(shell.save_space(&draft));
        shell.switch_space(0);
        let start = Instant::now();
        assert_eq!(shell.tick(start, true, false).1, Change::Nothing);
        assert_eq!(shell.model.space_ix, 0, "an open screen keeps the space");
        shell.tick(start + Duration::from_secs(30), true, true);
        assert_eq!(shell.model.space_ix, 0, "the next look is a minute later");
        assert_eq!(shell.tick(start + MINUTE, true, true).1, Change::Data);
        assert_eq!(shell.model.space_ix, work);
    }

    #[test]
    fn idle_tabs_sleep_with_time_or_pressure_and_their_memory_goes_back() {
        let (_dir, mut shell) = open();
        let idle = page(&mut shell, "https://idle.test/");
        page(&mut shell, "https://front.test/");
        let lives = |s: &Shell<Memory>| s.model.lifecycle.live().any(|k| k == idle);
        let start = Instant::now();
        FREED.set(0);
        assert_eq!(shell.tick(start, true, false).1, Change::Nothing);
        shell.tick(start + MINUTE, true, false);
        assert!(lives(&shell));
        assert_eq!(FREED.get(), 0);
        let day = start + MINUTE * 60 * 24;
        assert_eq!(shell.device_state(day, Pressure::Normal, true), Change::Nothing);
        assert!(shell.saving_power && lives(&shell), "without pressure only the clock puts tabs to sleep");
        assert_eq!(shell.tick(day, true, false).1, Change::Screen);
        assert!(!lives(&shell));
        assert_eq!(FREED.get(), 1);

        shell.activate(idle);
        let front = shell.model.tabs.iter().find(|t| t.url.contains("front")).map(|t| t.id).unwrap();
        assert!(shell.model.lifecycle.live().any(|k| k.id == front));
        assert_eq!(shell.device_state(day, Pressure::Critical, false), Change::Screen);
        assert!(!shell.model.lifecycle.live().any(|k| k.id == front), "pressure does not wait for the clock");
        shell.tick(day + MINUTE, true, false);
        let freed = FREED.get();
        shell.tick(day + MINUTE * 2, false, false);
        assert_eq!(FREED.get(), freed + 1, "leaving the front gives memory back too");
    }

    #[test]
    fn every_action_marks_the_tab_seen_and_carries_what_waits() {
        let (_dir, mut shell) = open();
        let key = page(&mut shell, "https://a.test/");
        shell.ext.queued.push(Effect::Open("https://waits.test/".into()));
        let effects = shell.step(|_| vec![Effect::Command(key, "reload", serde_json::Value::Null)]);
        assert_eq!(effects, [Effect::Command(key, "reload", serde_json::Value::Null), Effect::Open("https://waits.test/".into())]);
        assert!(!shell.model.unread(key) && shell.ext.queued.is_empty());
    }

    #[test]
    fn back_closes_what_is_on_top_first() {
        let (_dir, mut shell) = open();
        let key = page(&mut shell, "https://a.test/");
        let all = Open { page: false, field: true, intro: true, setup: true, screen: true };
        assert_eq!(shell.back(all), Back::CloseField);
        assert_eq!(shell.back(Open { field: false, ..all }), Back::EndIntro);
        assert_eq!(shell.back(Open { field: false, intro: false, ..all }), Back::CloseSetup);
        assert_eq!(shell.back(Open { screen: true, ..Open::default() }), Back::CloseScreen);
        let front = Open { page: true, ..Open::default() };
        assert_eq!(shell.back(front), Back::Leave);
        shell.pages.get_mut(&key).unwrap().back = true;
        assert_eq!(shell.back(front), Back::PageBack);
        shell.external = Some((key, "tel:1".into()));
        assert_eq!(shell.back(front), Back::Stay, "a question is not skipped by going back");
        assert_eq!(shell.back(Open { page: true, screen: true, ..front }), Back::Stay);
        assert_eq!(shell.back(Open { page: false, screen: true, ..front }), Back::CloseScreen);
    }
}
