// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use store::{Id, Store};

use crate::prefs::FEATURE_HINTS;
use crate::{Core, WebsiteData};

const DAY: i64 = 86_400_000;
/// How often one hint shows at most.
pub const MAX_SHOWS: i64 = 3;
/// No hint shows in a profile's first day.
pub const FIRST_DAY: i64 = DAY;
/// The least time between two hints of a profile.
pub const QUIET: i64 = 2 * DAY;

/// What Settings says under its switch for hints, on every client.
pub const NOTE: &str = "After a command runs from the command bar, a notice may name its keyboard shortcut: at most three times each, two days apart, never in a profile's first day or a private space. In the Gestures layout, a tip by the bar shows each swipe once.";

/// Page loads before the tip for the deck of tabs.
pub const LOADS: u32 = 3;
/// The least time between a gesture tip and the profile's previous tip.
pub const SPACED: i64 = 10 * 60_000;

/// A swipe of the Gestures layout, taught once by a tip by the bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gesture {
    Switch,
    Overview,
}

impl Gesture {
    pub const ALL: [Gesture; 2] = [Gesture::Switch, Gesture::Overview];

    pub fn text(self) -> &'static str {
        match self {
            Gesture::Switch => "Swipe the address to go back or forward, the bar's ends to switch tabs",
            Gesture::Overview => "Swipe up on the bar to see all tabs",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Gesture::Switch => "gesture.switch",
            Gesture::Overview => "gesture.overview",
        }
    }

    fn fits(self, at: Moment) -> bool {
        match self {
            Gesture::Switch => at.tabs >= 2,
            Gesture::Overview => at.loads >= LOADS,
        }
    }
}

/// What the user is doing: tabs open and pages loaded since launch.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Moment {
    pub tabs: usize,
    pub loads: u32,
}

/// Whether a gesture tip may show: once each, never while the user is `typing`, and `SPACED` after
/// the profile's last tip, so two never meet.
pub fn gesture_allows(last: Option<i64>, shown: i64, now: i64, typing: bool) -> bool {
    !typing && shown == 0 && last.is_none_or(|last| now - last >= SPACED)
}

/// The toast that names a command's shortcut after it ran from the command bar.
pub fn text(command: &str, keys: &str) -> String {
    format!("{command} also runs with {keys}")
}

/// Whether a hint may show, from a profile's counters: `since` when it was created, `last` when any
/// of its hints last showed and `shown` how often this one did.
pub fn allows(since: i64, last: Option<i64>, shown: i64, now: i64, typing: bool) -> bool {
    !typing && shown < MAX_SHOWS && now - since >= FIRST_DAY && last.is_none_or(|last| now - last >= QUIET)
}

/// Feature hints of one on-disk profile, counted in its `feature_hints` rows, which go with the
/// profile; a private space shows none.
pub struct Throttle<'a> {
    pub store: &'a Store,
    pub profile: Id,
}

impl Throttle<'_> {
    /// Whether the hint for `command` shows now, counting it when it does; never while the user is
    /// `typing` or once Settings turns hints off.
    pub fn offer(&self, command: &str, now: i64, typing: bool) -> bool {
        if !FEATURE_HINTS.on(self.store) {
            return false;
        }
        let Ok((since, last, shown)) = self.store.hint_counts(self.profile, command) else { return false };
        allows(since, last, shown, now, typing) && self.store.count_hint(self.profile, command, now).is_ok()
    }

    /// The toast naming `keys` after `command` ran from the command bar, when `offer`
    /// lets one show; none for a command without keys.
    pub fn hint(&self, command: &str, keys: &str, now: i64, typing: bool) -> Option<String> {
        (!keys.is_empty() && self.offer(command, now, typing)).then(|| text(command, keys))
    }

    /// Whether `gesture`'s tip has yet to show, with hints on in Settings.
    pub fn untaught(&self, gesture: Gesture) -> bool {
        FEATURE_HINTS.on(self.store) && self.store.hint_counts(self.profile, gesture.key()).is_ok_and(|(_, _, shown)| shown == 0)
    }

    /// The gesture tip that fits `at` and may show now, counted as shown.
    pub fn gesture(&self, at: Moment, now: i64, typing: bool) -> Option<Gesture> {
        if !FEATURE_HINTS.on(self.store) {
            return None;
        }
        Gesture::ALL.into_iter().filter(|g| g.fits(at)).find(|g| {
            self.store.hint_counts(self.profile, g.key()).is_ok_and(|(_, last, shown)| gesture_allows(last, shown, now, typing))
                && self.store.count_hint(self.profile, g.key(), now).is_ok()
        })
    }

    /// The user made `gesture` on their own, so its tip is no longer needed; recorded as shown at
    /// time zero, so it keeps no other tip waiting.
    pub fn learned(&self, gesture: Gesture) {
        if self.untaught(gesture) {
            self.store.count_hint(self.profile, gesture.key(), 0).ok();
        }
    }
}

impl<D: WebsiteData> Core<D> {
    /// `Throttle::hint` for `profile` (private, id); none in a private space or without a profile.
    pub fn feature_hint(&self, profile: Option<(bool, Id)>, command: &str, keys: &str, now: i64, typing: bool) -> Option<String> {
        let Some((false, profile)) = profile else { return None };
        Throttle { store: &self.disk, profile }.hint(command, keys, now, typing)
    }

    /// `Throttle::gesture` for `profile`; none in a private space or without a profile.
    pub fn gesture_hint(&self, profile: Option<(bool, Id)>, at: Moment, now: i64, typing: bool) -> Option<Gesture> {
        let Some((false, profile)) = profile else { return None };
        Throttle { store: &self.disk, profile }.gesture(at, now, typing)
    }

    /// `Throttle::untaught` for `profile`; false in a private space or without a profile.
    pub fn gesture_untaught(&self, profile: Option<(bool, Id)>, gesture: Gesture) -> bool {
        profile.is_some_and(|(private, profile)| !private && Throttle { store: &self.disk, profile }.untaught(gesture))
    }

    /// `Throttle::learned` for `profile`; nothing in a private space.
    pub fn gesture_learned(&self, profile: Option<(bool, Id)>, gesture: Gesture) {
        if let Some((false, profile)) = profile {
            Throttle { store: &self.disk, profile }.learned(gesture);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 100 * DAY;

    #[test]
    fn a_hint_waits_a_day_shows_three_times_and_two_days_apart() {
        assert!(!allows(NOW, None, 0, NOW + DAY - 1, false), "not on day one");
        assert!(allows(NOW, None, 0, NOW + DAY, false));
        assert!(!allows(NOW, None, 0, NOW + DAY, true), "never while typing");
        assert!(!allows(0, Some(NOW - QUIET + 1), 0, NOW, false), "two days apart");
        assert!(allows(0, Some(NOW - QUIET), 2, NOW, false));
        assert!(!allows(0, None, MAX_SHOWS, NOW, false), "three times at most");
    }

    #[test]
    fn the_throttle_counts_per_profile_and_follows_the_switch() {
        let store = Store::open_in_memory().unwrap();
        let p = store.create_profile("P", "u", false).unwrap().id;
        let q = store.create_profile("Q", "v", false).unwrap().id;
        let born = store.hint_counts(p, "").unwrap().0;
        let hints = Throttle { store: &store, profile: p };
        assert!(!hints.offer("Copy Link", born, false), "not on day one");
        let mut at = born + DAY;
        for _ in 0..MAX_SHOWS {
            assert!(!hints.offer("Copy Link", at, true));
            assert!(hints.offer("Copy Link", at, false));
            assert!(!hints.offer("Reader", at + 1, false), "two days apart across hints");
            at += QUIET;
        }
        assert!(!hints.offer("Copy Link", at, false));
        assert!(hints.offer("Reader", at, false));
        let other = Throttle { store: &store, profile: q };
        assert!(other.offer("Copy Link", at, false), "counters are per profile");
        FEATURE_HINTS.set(&store, false);
        assert!(!other.offer("Reader", at + 10 * DAY, false), "one switch turns hints off");
    }

    #[test]
    fn each_gesture_tip_waits_for_its_moment_and_shows_once_and_apart() {
        let store = Store::open_in_memory().unwrap();
        let p = store.create_profile("P", "u", false).unwrap().id;
        let born = store.hint_counts(p, "").unwrap().0;
        let hints = Throttle { store: &store, profile: p };
        let one_tab = Moment { tabs: 1, loads: 0 };
        assert_eq!(hints.gesture(one_tab, born, false), None, "nothing to teach yet");
        let two_tabs = Moment { tabs: 2, ..one_tab };
        assert_eq!(hints.gesture(two_tabs, born, true), None, "never while typing");
        assert_eq!(hints.gesture(two_tabs, born, false), Some(Gesture::Switch), "from the first day");
        let everything = Moment { tabs: 2, loads: LOADS };
        assert_eq!(hints.gesture(everything, born + SPACED - 1, false), None, "two tips never meet");
        assert_eq!(hints.gesture(everything, born + SPACED, false), Some(Gesture::Overview), "the switch tip showed once");
        assert_eq!(hints.gesture(everything, born + 10 * SPACED, false), None, "every tip showed");
        let q = store.create_profile("Q", "v", false).unwrap().id;
        let other = Throttle { store: &store, profile: q };
        assert!(other.untaught(Gesture::Overview), "per profile");
        other.learned(Gesture::Overview);
        assert!(!other.untaught(Gesture::Overview), "doing the swipe counts as shown");
        assert!(other.untaught(Gesture::Switch));
        FEATURE_HINTS.set(&store, false);
        assert!(!other.untaught(Gesture::Switch));
        assert_eq!(other.gesture(everything, born, false), None, "one switch turns them off");
    }

    #[test]
    fn doing_a_swipe_on_your_own_keeps_no_other_tip_waiting() {
        let store = Store::open_in_memory().unwrap();
        let p = store.create_profile("P", "u", false).unwrap().id;
        let born = store.hint_counts(p, "").unwrap().0;
        let hints = Throttle { store: &store, profile: p };
        let at = born + DAY;
        hints.learned(Gesture::Switch);
        assert!(!hints.untaught(Gesture::Switch));
        assert_eq!(hints.gesture(Moment { tabs: 2, loads: LOADS }, at, false), Some(Gesture::Overview), "the other gesture tip");
        assert!(!hints.offer("Reader", at + 1, false), "a tip that showed still spaces the next");
        let q = store.create_profile("Q", "v", false).unwrap().id;
        let other = Throttle { store: &store, profile: q };
        other.learned(Gesture::Overview);
        assert!(other.offer("Reader", at + DAY, false), "a shortcut hint");
    }

    #[test]
    fn a_few_loads_bring_the_deck_tip() {
        assert!(!Gesture::Overview.fits(Moment { loads: LOADS - 1, ..Moment::default() }));
        assert!(Gesture::Overview.fits(Moment { loads: LOADS, ..Moment::default() }));
        assert!(gesture_allows(None, 0, 0, false));
        assert!(!gesture_allows(None, 1, 0, false));
    }

    #[test]
    fn a_private_space_or_no_profile_gets_no_hint() {
        let dir = tempfile::tempdir().unwrap();
        let core = crate::TestCore::open(dir.path(), false);
        let p = core.disk.profiles().unwrap().remove(0).id;
        let later = core.disk.hint_counts(p, "").unwrap().0 + DAY;
        assert_eq!(core.feature_hint(Some((true, p)), "Reader", "R", later, false), None);
        assert_eq!(core.feature_hint(None, "Reader", "R", later, false), None);
        assert_eq!(core.feature_hint(Some((false, p)), "Reader", "", later, false), None, "no keys, no hint");
        assert_eq!(core.feature_hint(Some((false, p)), "Reader", "R", later, false).as_deref(), Some("Reader also runs with R"));
        let tabs = Moment { tabs: 2, ..Moment::default() };
        assert_eq!(core.gesture_hint(Some((true, p)), tabs, later, false), None);
        assert!(!core.gesture_untaught(Some((true, p)), Gesture::Switch));
        core.gesture_learned(Some((true, p)), Gesture::Switch);
        assert!(core.gesture_untaught(Some((false, p)), Gesture::Switch), "a private space records nothing");
        assert_eq!(core.gesture_hint(None, tabs, later, false), None);
    }
}
