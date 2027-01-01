// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! When the bundled Chromium is too old to run. Times are
//! milliseconds since the Unix epoch, as `crate::now`.

use crate::{Core, WebsiteData, now};

const DAY: i64 = 86_400_000;
const LOCK: &str = include_str!("../../../packaging/cef.lock");

/// Debug builds, and bundles built with `TARN_LOCAL_CHROMIUM` set, have no update feed to vouch
/// for Chromium: each launch counts as a verified check, so only the 28-day age limit (and seven
/// days within one session) closes it. A release build (`TARN_RELEASE_BUILD`) refuses to compile with it.
pub const LOCAL_BUILD: bool = cfg!(debug_assertions) || LOCAL_CHROMIUM;
const LOCAL_CHROMIUM: bool = matches!(option_env!("TARN_LOCAL_CHROMIUM"), Some(v) if v.len() == 1 && v.as_bytes()[0] == b'1');
const _: () =
    assert!(!LOCAL_CHROMIUM || !matches!(option_env!("TARN_RELEASE_BUILD"), Some(v) if !v.is_empty()), "TARN_LOCAL_CHROMIUM is for local bundles only");

/// The setting that keeps the latest time seen, so turning the clock back after Chromium closed
/// does not open it again.
pub const CLOCK: &str = "chromium_clock";

/// The setting that keeps the time of the last check that verified the signed feed, so a launch
/// without network still has it.
pub const FEED_VERIFIED: &str = "update_feed_verified";

/// The setting that keeps when a critical update was found and the version then running, so a
/// relaunch that installed nothing does not restart its two days.
pub const CRITICAL_FOUND: &str = "update_critical_found";

/// The setting that keeps the version the last verified check found nothing newer than.
pub const NEWEST: &str = "update_newest";

/// The setting that keeps when the user last chose to go on with an outdated Chromium (S45).
pub const CONTINUED: &str = "chromium_continued";

/// What a shell says when it offers that, asks a second time and while it holds.
pub const OFFER: &str = "Tarn has no newer version yet. An up-to-date browser is safer until it does.";
pub const CONFIRM_TITLE: &str = "Continue with an outdated browser?";
pub const CONFIRM: &str =
    "This Chromium has known security holes, and a website could use one to take over this computer. Another browser that is up to date is safer.";
pub const CONFIRM_TERMS: &str = "Pages open for 24 hours, then Tarn asks again. Private spaces, burner tabs, agents and Lockdown sites stay closed.";
pub const HOLDS: &str = "This browser is outdated and has known security holes.";
pub const STAYS_CLOSED: &str = "While Tarn's Chromium is outdated, private spaces, burner tabs, agents and Lockdown sites stay closed.";

/// What the updater knows; Sparkle on macOS and `platform::updater` on Windows fill it in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Updates {
    pub checks_on: bool,
    /// The last check that verified the signed feed.
    pub feed_verified_at: Option<i64>,
    /// Since when a critical update waits for a relaunch.
    pub critical_waiting_since: Option<i64>,
    /// The last check that verified the signed feed found no newer version.
    pub newest: bool,
}

impl Updates {
    /// Until the updater reports, local builds (`LOCAL_BUILD`) count as checked at `now`; release builds start
    /// from the stored times with checks off until the switch is read. A verified time after `now`
    /// (a clock turned back) is dropped; a critical update found after `now` waits from `now`.
    pub fn at_launch(now: i64, verified: Option<i64>, critical: Option<i64>, newest: bool) -> Self {
        Self::launch(LOCAL_BUILD, now, verified, critical, newest)
    }

    fn launch(development: bool, now: i64, verified: Option<i64>, critical: Option<i64>, newest: bool) -> Self {
        if development {
            return Updates { checks_on: true, feed_verified_at: Some(now), critical_waiting_since: None, newest: true };
        }
        Updates { checks_on: false, feed_verified_at: verified.filter(|&at| at <= now), critical_waiting_since: critical.map(|at| at.min(now)), newest }
    }
}

pub use crate::VERSION;

pub fn critical_value(at: i64, version: &str) -> String {
    format!("{at} {version}")
}

/// When the critical update in `value` was found, unless a version other than `version` stored it,
/// which means the update was installed.
pub fn stored_critical(value: &str, version: &str) -> Option<i64> {
    let (at, stored) = value.split_once(' ')?;
    at.parse().ok().filter(|_| stored == version)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    Outdated,
    CriticalUpdateWaiting,
    ChecksOff,
    FeedUnverified,
    FeedNeverVerified,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Staleness {
    Current,
    /// Two weeks past its release; still available.
    Ageing,
    Unavailable(Reason),
}

impl Staleness {
    pub fn message(self) -> &'static str {
        match self {
            Staleness::Current => "",
            Staleness::Ageing => "Tarn's Chromium is more than two weeks old. Chromium tabs close at four weeks unless an update brings a newer one.",
            Staleness::Unavailable(Reason::Outdated) => {
                "Chromium tabs are closed: Tarn's Chromium is four weeks old. They open again once an update brings a newer one."
            }
            Staleness::Unavailable(Reason::CriticalUpdateWaiting) => "Chromium tabs are closed until Tarn relaunches to install a security update.",
            Staleness::Unavailable(Reason::ChecksOff) => "Chromium tabs are closed because automatic update checks are off.",
            Staleness::Unavailable(Reason::FeedUnverified) => "Chromium tabs are closed: Tarn could not verify an update check for seven days.",
            Staleness::Unavailable(Reason::FeedNeverVerified) => "Chromium tabs are closed until Tarn verifies an update check.",
        }
    }
}

/// The time to judge by: never earlier than the latest time seen, and within a session never
/// earlier than the last judged time plus the real time elapsed since (`anchor`: that judged time
/// and the milliseconds a monotonic clock counted since), so setting the clock back gains nothing.
pub fn advance(latest_seen: Option<i64>, wall: i64, anchor: Option<(i64, i64)>) -> i64 {
    let moved = anchor.map(|(judged, elapsed)| judged.saturating_add(elapsed));
    latest_seen.into_iter().chain(moved).fold(wall, i64::max)
}

/// The first time at which Chromium is unavailable, unless the updater reports again.
pub fn closes_at(released_at: i64, updates: Updates) -> i64 {
    if !updates.checks_on {
        return i64::MIN;
    }
    let feed = updates.feed_verified_at.map_or(i64::MIN, |at| at.saturating_add(7 * DAY));
    let critical = updates.critical_waiting_since.map_or(i64::MAX, |since| since.saturating_add(2 * DAY));
    (released_at + 28 * DAY).min(feed).min(critical)
}

pub fn assess(now: i64, released_at: i64, updates: Updates) -> Staleness {
    if now < closes_at(released_at, updates) {
        return if now - released_at >= 14 * DAY { Staleness::Ageing } else { Staleness::Current };
    }
    Staleness::Unavailable(if !updates.checks_on {
        Reason::ChecksOff
    } else if updates.critical_waiting_since.is_some_and(|since| now - since >= 2 * DAY) {
        Reason::CriticalUpdateWaiting
    } else if now - released_at >= 28 * DAY {
        Reason::Outdated
    } else if updates.feed_verified_at.is_none() {
        Reason::FeedNeverVerified
    } else {
        Reason::FeedUnverified
    })
}

/// Until when the user may go on with a Chromium that only its age closed: 14 days past the limit,
/// or sooner once no check was verified for seven days. `None` where they may not (S45).
pub fn may_continue(now: i64, released_at: i64, updates: Updates) -> Option<i64> {
    let allowed = updates.checks_on && updates.newest && updates.critical_waiting_since.is_none() && now >= released_at + 28 * DAY;
    let last = updates.feed_verified_at.filter(|_| allowed)?.saturating_add(7 * DAY).min(released_at + 42 * DAY);
    (now < last).then_some(last)
}

/// Until when the user's choice made at `chosen` still holds: 24 hours, within `may_continue`.
pub fn continues_until(now: i64, released_at: i64, updates: Updates, chosen: Option<i64>) -> Option<i64> {
    let until = may_continue(now, released_at, updates)?.min(chosen.filter(|&at| at <= now)?.saturating_add(DAY));
    (now < until).then_some(until)
}

/// Whether an outdated Chromium may show this page at all: never in a private space, a burner tab,
/// a tab an agent controls or at Lockdown.
pub fn continues_in(private: bool, agent: bool, level: shield::ShieldLevel) -> bool {
    !private && !agent && level != shield::ShieldLevel::Lockdown
}

/// `release_date` of `packaging/cef.lock`, the date this build's Chromium was released.
pub fn released_at() -> i64 {
    LOCK.lines().find_map(|l| l.strip_prefix("release_date=")).and_then(parse_date).expect("packaging/cef.lock has a valid release_date")
}

/// `YYYY-MM-DD` as midnight UTC, by Howard Hinnant's days-from-civil.
fn parse_date(date: &str) -> Option<i64> {
    let mut parts = date.trim().splitn(3, '-').map(str::parse::<i64>);
    let (y, m, d) = (parts.next()?.ok()?, parts.next()?.ok()?, parts.next()?.ok()?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some((era * 146_097 + doe - 719_468) * DAY)
}

impl<D: WebsiteData> Core<D> {
    /// Judges Chromium's age by the latest time this store has seen and keeps the result.
    pub fn check_chromium(&self) -> Staleness {
        let now = self.judged_now();
        let seen = self.disk.setting(CLOCK).ok().flatten().and_then(|v| v.parse::<i64>().ok());
        if seen.is_none_or(|seen| now - seen >= 60_000) {
            self.disk.set_setting(CLOCK, &now.to_string()).ok();
        }
        let (released, updates) = (self.chromium_released.get(), self.updates.get());
        let result = assess(now, released, updates);
        self.chromium_staleness.set(result);
        self.chromium_continues.set(continues_until(now, released, updates, self.chromium_chosen.get()));
        result
    }

    pub fn may_continue_chromium(&self) -> bool {
        may_continue(self.judged_now(), self.chromium_released.get(), self.updates.get()).is_some()
    }

    /// The user confirmed that they go on with an outdated Chromium, or ended it.
    pub fn continue_chromium(&self, on: bool) {
        let chosen = (on && self.may_continue_chromium()).then(|| self.judged_now());
        self.chromium_chosen.set(chosen);
        self.disk.set_setting(CONTINUED, &chosen.map_or_else(String::new, |at| at.to_string())).ok();
        self.check_chromium();
    }

    /// The time Chromium's age is judged by; see `advance`.
    pub fn judged_now(&self) -> i64 {
        let seen = self.disk.setting(CLOCK).ok().flatten().and_then(|v| v.parse().ok());
        let anchor = self.judged.get().map(|(at, instant)| (at, i64::try_from(instant.elapsed().as_millis()).unwrap_or(i64::MAX)));
        let now = advance(seen, now(), anchor);
        self.judged.set(Some((now, std::time::Instant::now())));
        now
    }

    /// A check verified the signed feed; `newest` where it found no newer version.
    pub fn feed_verified(&self, at: i64, newest: bool) {
        self.updates.set(Updates { feed_verified_at: Some(at), newest, ..self.updates.get() });
        self.disk.set_setting(NEWEST, if newest { VERSION } else { "" }).ok();
        self.disk.set_setting(FEED_VERIFIED, &at.to_string()).ok();
    }

    /// A critical update waits from the first report until Tarn runs another version.
    pub fn critical_found(&self, at: i64) {
        let updates = self.updates.get();
        if updates.critical_waiting_since.is_none() {
            self.updates.set(Updates { critical_waiting_since: Some(at), ..updates });
            self.disk.set_setting(CRITICAL_FOUND, &critical_value(at, VERSION)).ok();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TestCore;

    const RELEASED: i64 = 1_000 * DAY;
    const CHECKED: Updates = Updates { checks_on: true, feed_verified_at: Some(RELEASED), critical_waiting_since: None, newest: true };

    fn day(n: i64) -> i64 {
        RELEASED + n * DAY
    }

    #[test]
    fn dates_parse_to_utc_midnight() {
        assert_eq!(parse_date("1970-01-01"), Some(0));
        assert_eq!(parse_date("2026-11-07"), Some(1_794_009_600_000));
        assert_eq!(parse_date("2024-03-01"), Some(1_709_251_200_000));
        assert_eq!(parse_date("2026-13-01"), None);
        assert_eq!(parse_date("soon"), None);
        assert!(released_at() > 0);
    }

    #[test]
    fn the_clock_never_runs_backwards() {
        assert_eq!(advance(None, 5, None), 5);
        assert_eq!(advance(Some(9), 5, None), 9);
        assert_eq!(advance(Some(3), 5, None), 5);
        assert_eq!(advance(Some(900), 100, Some((900, 50))), 950, "a clock set back keeps counting real time");
        assert_eq!(advance(Some(900), 2000, Some((900, 50))), 2000);
    }

    #[test]
    fn age_warns_from_day_fourteen_and_closes_at_day_twenty_eight() {
        let updates = |at| Updates { feed_verified_at: Some(at), ..CHECKED };
        assert_eq!(assess(day(13), RELEASED, updates(day(13))), Staleness::Current);
        assert_eq!(assess(day(14), RELEASED, updates(day(14))), Staleness::Ageing);
        assert_eq!(assess(day(27), RELEASED, updates(day(27))), Staleness::Ageing);
        assert_eq!(assess(day(28), RELEASED, updates(day(28))), Staleness::Unavailable(Reason::Outdated));
    }

    #[test]
    fn a_critical_update_waits_two_days_for_a_relaunch() {
        let waiting = Updates { critical_waiting_since: Some(day(1)), ..CHECKED };
        assert_eq!(assess(day(3) - 1, RELEASED, waiting), Staleness::Current);
        assert_eq!(assess(day(3), RELEASED, waiting), Staleness::Unavailable(Reason::CriticalUpdateWaiting));
    }

    #[test]
    fn closes_at_is_the_earliest_limit() {
        assert_eq!(closes_at(RELEASED, CHECKED), day(7));
        assert_eq!(closes_at(RELEASED, Updates { feed_verified_at: Some(day(25)), ..CHECKED }), day(28));
        assert_eq!(closes_at(RELEASED, Updates { critical_waiting_since: Some(day(1)), ..CHECKED }), day(3));
        assert_eq!(closes_at(RELEASED, Updates { checks_on: false, ..CHECKED }), i64::MIN);
        assert_eq!(closes_at(RELEASED, Updates { feed_verified_at: None, ..CHECKED }), i64::MIN);
    }

    #[test]
    fn checks_off_closes_at_once() {
        assert_eq!(assess(day(0), RELEASED, Updates { checks_on: false, ..CHECKED }), Staleness::Unavailable(Reason::ChecksOff));
    }

    #[test]
    fn the_feed_must_verify_every_seven_days() {
        assert_eq!(assess(day(7) - 1, RELEASED, CHECKED), Staleness::Current);
        assert_eq!(assess(day(7), RELEASED, CHECKED), Staleness::Unavailable(Reason::FeedUnverified));
        let never = Updates { feed_verified_at: None, ..CHECKED };
        assert_eq!(assess(day(0), RELEASED, never), Staleness::Unavailable(Reason::FeedNeverVerified));
    }

    #[test]
    fn release_builds_fail_closed_until_the_updater_reports() {
        let launch = Updates::at_launch(day(0), None, None, false);
        let expected = if LOCAL_BUILD { Staleness::Current } else { Staleness::Unavailable(Reason::ChecksOff) };
        assert_eq!(assess(day(0), RELEASED, launch), expected);
    }

    #[test]
    fn a_stored_check_counts_after_a_relaunch_but_never_from_the_future() {
        let development = Updates::launch(true, day(3), Some(day(1)), Some(day(1)), false);
        assert_eq!((development.feed_verified_at, development.critical_waiting_since), (Some(day(3)), None));
        let launch = |stored| Updates { checks_on: true, ..Updates::launch(false, day(3), stored, None, false) };
        assert!(!Updates::launch(false, day(3), None, None, true).checks_on);
        assert_eq!(launch(Some(day(1))).feed_verified_at, Some(day(1)));
        assert_eq!(launch(Some(day(3))).feed_verified_at, Some(day(3)));
        assert_eq!(launch(Some(day(90))).feed_verified_at, None);
        assert_eq!(assess(day(8) - 1, RELEASED, launch(Some(day(1)))), Staleness::Current);
        assert_eq!(assess(day(8), RELEASED, launch(Some(day(1)))), Staleness::Unavailable(Reason::FeedUnverified));
    }

    #[test]
    fn a_found_critical_update_keeps_waiting_until_the_version_changes() {
        let value = critical_value(day(1), "1.2.3");
        assert_eq!(stored_critical(&value, "1.2.3"), Some(day(1)));
        assert_eq!(stored_critical(&value, "1.2.4"), None);
        assert_eq!(stored_critical("soon 1.2.3", "1.2.3"), None);
        assert_eq!(stored_critical("", "1.2.3"), None);
        let relaunched = Updates { checks_on: true, ..Updates::launch(false, day(2), Some(day(2)), stored_critical(&value, "1.2.3"), false) };
        assert_eq!(assess(day(3), RELEASED, relaunched), Staleness::Unavailable(Reason::CriticalUpdateWaiting));
        assert_eq!(Updates::launch(false, day(2), None, Some(day(9)), false).critical_waiting_since, Some(day(2)));
    }

    #[test]
    fn a_clock_turned_back_keeps_the_latest_time_seen() {
        use super::{CLOCK, Reason, Staleness, Updates};
        let dir = tempfile::tempdir().unwrap();
        let core = TestCore::open(dir.path(), true);
        core.updates.set(Updates { checks_on: true, feed_verified_at: Some(i64::MAX / 2), critical_waiting_since: None, newest: true });
        let later = (now() + 400 * 86_400_000).to_string();
        core.disk.set_setting(CLOCK, &later).unwrap();
        assert_eq!(core.check_chromium(), Staleness::Unavailable(Reason::Outdated));
        assert_eq!(core.chromium_staleness.get(), Staleness::Unavailable(Reason::Outdated));
        assert_eq!(core.disk.setting(CLOCK).unwrap(), Some(later));
    }

    #[test]
    fn updater_reports_reach_the_gate_and_the_verified_time_is_kept() {
        use super::{CRITICAL_FOUND, FEED_VERIFIED, critical_value};
        let dir = tempfile::tempdir().unwrap();
        let core = TestCore::open(dir.path(), true);
        core.feed_verified(1_234, true);
        assert_eq!(core.updates.get().feed_verified_at, Some(1_234));
        assert_eq!(core.disk.setting(FEED_VERIFIED).unwrap().as_deref(), Some("1234"));
        core.critical_found(5);
        core.critical_found(9);
        assert_eq!(core.updates.get().critical_waiting_since, Some(5));
        assert_eq!(core.disk.setting(CRITICAL_FOUND).unwrap(), Some(critical_value(5, VERSION)));
        drop(core);
        let reopened = TestCore::open(dir.path(), true).updates.get();
        let release = !LOCAL_BUILD;
        assert_eq!(reopened.feed_verified_at.map(|at| at == 1_234), Some(release));
        assert_eq!(reopened.critical_waiting_since, release.then_some(5));
        assert!(reopened.newest);
        TestCore::open(dir.path(), true).feed_verified(1_234, false);
        assert_eq!(TestCore::open(dir.path(), true).updates.get().newest, LOCAL_BUILD, "a newer version found stays found");
    }

    #[test]
    fn only_age_may_be_gone_past_and_only_while_nothing_newer_is_known() {
        let fresh = |n| Updates { feed_verified_at: Some(day(n)), ..CHECKED };
        let may = |n, updates| may_continue(day(n), RELEASED, updates);
        assert_eq!(may(27, fresh(27)), None, "not needed yet");
        assert_eq!(may(28, fresh(28)), Some(day(35)));
        assert_eq!(may(41, fresh(41)), Some(day(42)));
        assert_eq!(may(42, fresh(42)), None, "it ends for good 14 days after the limit");
        assert_eq!(may(35, fresh(28)), None, "no check verified for seven days");
        assert_eq!(may(30, Updates { feed_verified_at: None, ..CHECKED }), None);
        assert_eq!(may(30, Updates { newest: false, ..fresh(30) }), None);
        assert_eq!(may(30, Updates { checks_on: false, ..fresh(30) }), None);
        assert_eq!(may(30, Updates { critical_waiting_since: Some(day(30)), ..fresh(30) }), None, "at once, not after two days");
    }

    #[test]
    fn going_on_lasts_a_day_and_never_past_what_allows_it() {
        let fresh = |n| Updates { feed_verified_at: Some(day(n)), ..CHECKED };
        let until = |now, updates, chosen| continues_until(now, RELEASED, updates, chosen);
        assert_eq!(until(day(30), fresh(30), None), None, "off until the user chooses it");
        assert_eq!(until(day(30), fresh(30), Some(day(30))), Some(day(31)));
        assert_eq!(until(day(31) - 1, fresh(30), Some(day(30))), Some(day(31)));
        assert_eq!(until(day(31), fresh(31), Some(day(30))), None, "then it is asked again");
        assert_eq!(until(day(30), fresh(30), Some(day(31))), None, "a choice from the future is none");
        assert_eq!(until(day(41) + 1, fresh(41), Some(day(41) + 1)), Some(day(42)));
        assert_eq!(until(day(30), Updates { newest: false, ..fresh(30) }, Some(day(30))), None);
        assert_eq!(until(day(35) - 1, fresh(28), Some(day(35) - 1)), Some(day(35)));
    }

    #[test]
    fn private_agent_and_lockdown_pages_stay_closed() {
        use shield::ShieldLevel::{Lockdown, Standard, Strict};
        assert!(continues_in(false, false, Standard) && continues_in(false, false, Strict));
        assert!(!continues_in(true, false, Standard) && !continues_in(false, true, Standard) && !continues_in(false, false, Lockdown));
    }

    #[test]
    fn the_users_choice_is_kept_and_ends_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let open = |n: i64| {
            let core = TestCore::open(dir.path(), true);
            core.chromium_released.set(now() - n * DAY);
            core.updates.set(Updates { feed_verified_at: Some(now()), ..CHECKED });
            core.check_chromium();
            core
        };
        let core = open(27);
        core.continue_chromium(true);
        assert_eq!(core.chromium_continues.get(), None, "there is nothing to go past yet");
        let core = open(28);
        assert!(core.may_continue_chromium() && core.chromium_continues.get().is_none());
        core.continue_chromium(true);
        assert!(core.chromium_continues.get().is_some());
        assert_eq!(core.chromium_staleness.get(), Staleness::Unavailable(Reason::Outdated), "the verdict stays");
        let core = open(28);
        assert!(core.chromium_continues.get().is_some(), "after a relaunch too");
        core.feed_verified(core.judged_now(), false);
        core.check_chromium();
        assert_eq!(core.chromium_continues.get(), None, "a newer version ends it");
        core.feed_verified(core.judged_now(), true);
        core.continue_chromium(false);
        assert_eq!((core.chromium_continues.get(), open(28).chromium_continues.get()), (None, None));
        let core = open(42);
        core.continue_chromium(true);
        assert_eq!(core.chromium_continues.get(), None, "never again past the last day");
    }
}
