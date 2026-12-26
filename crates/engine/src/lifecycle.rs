// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Decides which tabs keep a live web view. The active tab and the most recently used ones stay
//! live up to `max_live`; the rest are hibernated to their saved interaction state.

use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::Hash;
use std::path::Path;
use std::time::{Duration, Instant};

/// How long an awake background tab must have gone unused before it counts as heavy.
pub const HEAVY_IDLE: Duration = Duration::from_secs(60);

/// How many tabs beyond the limit `activate_sparing` keeps live; a page can claim typed input, so
/// the number it can hold awake is bounded.
pub const MAX_SPARED: usize = 4;

pub struct Lifecycle<T> {
    max_live: usize,
    /// Each live tab with the number it got when it became live.
    live: VecDeque<(T, u64)>,
    next: u64,
}

impl<T: Copy + Eq + Hash> Lifecycle<T> {
    pub fn new(max_live: usize) -> Self {
        Lifecycle { max_live: max_live.max(1), live: VecDeque::new(), next: 0 }
    }

    /// Marks `tab` active and returns the tabs that must be hibernated now.
    pub fn activate(&mut self, tab: T) -> Vec<T> {
        self.activate_sparing(tab, |_| false)
    }

    /// As `activate`, but a tab beyond the limit that `spare` names stays live, least recent, with its
    /// number: the `MAX_SPARED` most recent of them, the rest are evicted.
    pub fn activate_sparing(&mut self, tab: T, spare: impl Fn(T) -> bool) -> Vec<T> {
        let born = self.born(tab).unwrap_or_else(|| self.take_number());
        self.live.retain(|(t, _)| *t != tab);
        self.live.push_front((tab, born));
        let (spared, mut evicted): (Vec<_>, Vec<_>) = self.live.split_off(self.max_live.min(self.live.len())).into_iter().partition(|(t, _)| spare(*t));
        self.live.extend(spared.iter().take(MAX_SPARED).copied());
        evicted.extend(spared.into_iter().skip(MAX_SPARED));
        evicted.into_iter().map(|(t, _)| t).collect()
    }

    /// Activates the panes `others` shown beside `tab`, then `tab`: the live ones first, so waking
    /// a sleeping pane cannot evict one that is still live and renumber its view.
    pub fn activate_with(&mut self, others: &[T], tab: T) -> Vec<T> {
        self.activate_with_sparing(others, tab, |_| false)
    }

    /// As `activate_with`, sparing the tabs `spare` names as `activate_sparing` does.
    pub fn activate_with_sparing(&mut self, others: &[T], tab: T, spare: impl Fn(T) -> bool) -> Vec<T> {
        let (live, asleep): (Vec<T>, Vec<T>) = others.iter().copied().chain([tab]).partition(|t| self.born(*t).is_some());
        live.into_iter().chain(asleep).chain([tab]).flat_map(|t| self.activate_sparing(t, &spare)).collect()
    }

    /// Puts back, as the least recently used, a tab whose hibernation was put off; the next
    /// activation evicts it again.
    pub fn keep(&mut self, tab: T) {
        if self.born(tab).is_none() {
            let born = self.take_number();
            self.live.push_back((tab, born));
        }
    }

    /// Changes how many tabs stay live and returns the least recently used ones beyond it that must
    /// sleep; tabs that stay live, `awake` ones beyond the limit too, keep their numbers.
    pub fn set_max_live(&mut self, max_live: usize, awake: impl Fn(T) -> bool) -> Vec<T> {
        self.max_live = max_live.max(1);
        let mut evicted = Vec::new();
        let mut kept = 0;
        self.live.retain(|(t, _)| {
            kept += 1;
            let stays = kept <= self.max_live || awake(*t);
            if !stays {
                evicted.push(*t);
            }
            stays
        });
        evicted
    }

    /// `set_max_live`, where besides the `awake` tabs at most `MAX_SPARED` `spare` ones stay beyond it.
    pub fn set_max_live_sparing(&mut self, max_live: usize, awake: impl Fn(T) -> bool, spare: impl Fn(T) -> bool) -> Vec<T> {
        let spared = std::cell::Cell::new(0);
        self.set_max_live(max_live, |t| awake(t) || (spare(t) && spared.replace(spared.get() + 1) < MAX_SPARED))
    }

    pub fn remove(&mut self, tab: T) {
        self.live.retain(|(t, _)| *t != tab);
    }

    pub fn live(&self) -> impl Iterator<Item = T> + '_ {
        self.live.iter().map(|(t, _)| *t)
    }

    /// A number `tab` keeps while it stays live and that no later wake repeats, so a shell keying
    /// its web views by it never hands a closed tab's view to a new tab that reuses the tab's id.
    pub fn born(&self, tab: T) -> Option<u64> {
        self.live.iter().find(|(t, _)| *t == tab).map(|(_, born)| *born)
    }

    fn take_number(&mut self) -> u64 {
        self.next += 1;
        self.next
    }
}

/// The `n` awake background tabs most worth sleeping, given as (tab, measured memory in bytes or 0,
/// playing media, time since last active): the most memory first, then playing tabs, then the
/// longest unused, so unmeasured tabs fall back to those guesses; a tab used within `HEAVY_IDLE`
/// and not playing is never heavy.
pub fn heaviest<T>(awake: impl IntoIterator<Item = (T, u64, bool, Duration)>, n: usize) -> Vec<T> {
    let mut ranked: Vec<_> = awake.into_iter().filter(|(_, _, playing, idle)| *playing || *idle >= HEAVY_IDLE).collect();
    ranked.sort_by_key(|(_, memory, playing, idle)| std::cmp::Reverse((*memory, *playing, *idle)));
    ranked.into_iter().take(n).map(|(t, ..)| t).collect()
}

/// How long an awake background tab must have gone unused before the memory budget may sleep it.
pub const BUDGET_IDLE: Duration = Duration::from_secs(10 * 60);

/// How much measured memory the awake background tabs may hold before the heaviest sleep.
pub const BACKGROUND_BUDGET: u64 = 1 << 30;

/// How long a pinned tab must have gone unused before the memory budget may sleep it.
pub const PINNED_IDLE: Duration = Duration::from_secs(30 * 60);

/// The idle time `over_budget` should see: a pinned tab counts as just used until `PINNED_IDLE`.
pub fn budget_idle(idle: Duration, pinned: bool) -> Duration {
    if pinned && idle < PINNED_IDLE { Duration::ZERO } else { idle }
}

/// The awake background tabs, given as for `heaviest`, that must sleep, the most memory first, so
/// the rest fit `budget`; a tab playing media or used within `BUDGET_IDLE` stays awake.
pub fn over_budget<T>(awake: impl IntoIterator<Item = (T, u64, bool, Duration)>, budget: u64) -> Vec<T> {
    let awake: Vec<_> = awake.into_iter().collect();
    let mut total: u64 = awake.iter().map(|(_, memory, ..)| memory).sum();
    let mut ranked: Vec<_> = awake.into_iter().filter(|(_, _, playing, idle)| !playing && *idle >= BUDGET_IDLE).collect();
    ranked.sort_by_key(|(_, memory, ..)| std::cmp::Reverse(*memory));
    let mut sleep = Vec::new();
    for (tab, memory, ..) in ranked {
        if total <= budget {
            break;
        }
        total -= memory;
        sleep.push(tab);
    }
    sleep
}

/// How long a page off screen may load before that no longer keeps it awake: one that loads for
/// ever would never sleep.
pub const LOADS_WITHIN: Duration = Duration::from_secs(60);

/// An awake page that is not on screen.
pub struct Background<T> {
    pub tab: T,
    pub memory: u64,
    /// It plays or records, holds typed text or is in use by an agent.
    pub used: bool,
    pub loading: bool,
    /// Since it was last on screen or `used`.
    pub idle: Duration,
    pub pinned: bool,
}

/// The pages to put to sleep now: those off screen for `max_idle`, never a pinned one, and the
/// heaviest of the rest beyond `budget`. Without `max_idle` tabs never sleep.
pub fn due_to_sleep<T>(pages: impl IntoIterator<Item = Background<T>>, max_idle: Option<Duration>, budget: u64) -> Vec<T> {
    let Some(max_idle) = max_idle else { return Vec::new() };
    let (mut due, mut rest) = (Vec::new(), Vec::new());
    for page in pages {
        let used = page.used || page.loading && page.idle < LOADS_WITHIN;
        if !page.pinned && !used && page.idle >= max_idle {
            due.push(page.tab);
        } else {
            rest.push((page.tab, page.memory, used, budget_idle(page.idle, page.pinned)));
        }
    }
    due.extend(over_budget(rest, budget));
    due
}

/// Whether a page plays any media, muted media included, or uses the camera or microphone, as it
/// last answered. Until its first answer it counts as doing so, but one that never answers does not
/// stay awake for ever.
#[derive(Clone, Copy, Debug, Default)]
pub struct MediaUse {
    used: Option<bool>,
    asked: Option<Instant>,
}

impl MediaUse {
    /// Whether to ask the page now: not while it still has time for an earlier question.
    pub fn ask(&mut self, now: Instant) -> bool {
        let ask = self.asked.is_none() || self.silent(now);
        self.asked.get_or_insert(now);
        ask
    }

    fn silent(&self, now: Instant) -> bool {
        self.asked.is_some_and(|at| now.saturating_duration_since(at) >= HANG_AFTER)
    }

    pub fn answered(&mut self, used: bool) {
        *self = MediaUse { used: Some(used), asked: None };
    }

    /// Whether the page may still answer, so that what it said last may no longer hold.
    pub fn open(&self, now: Instant) -> bool {
        self.asked.is_some() && !self.silent(now)
    }

    pub fn holds(&self, now: Instant) -> bool {
        !self.silent(now) && self.used.unwrap_or(self.asked.is_some())
    }
}

/// How long a tab stays off screen before it drops the processes kept for its earlier pages.
pub const BACK_FORWARD_IDLE: Duration = Duration::from_secs(60);

/// Which live tabs drop their back/forward cache: each once per stay off screen, after `BACK_FORWARD_IDLE`.
pub struct BackForwardTrim<T> {
    shown: HashMap<T, Instant>,
    dropped: HashSet<T>,
}

impl<T> Default for BackForwardTrim<T> {
    fn default() -> Self {
        BackForwardTrim { shown: HashMap::new(), dropped: HashSet::new() }
    }
}

impl<T: Copy + Eq + Hash> BackForwardTrim<T> {
    /// Records that `tab` is on screen now, as a shell does for the tabs it is about to leave.
    pub fn shown(&mut self, tab: T, now: Instant) {
        self.shown.insert(tab, now);
        self.dropped.remove(&tab);
    }

    /// `live` gives each live tab and whether it is on screen; tabs not among them are forgotten.
    pub fn due(&mut self, live: impl IntoIterator<Item = (T, bool)>, now: Instant) -> Vec<T> {
        let live: HashMap<T, bool> = live.into_iter().collect();
        self.shown.retain(|t, _| live.contains_key(t));
        self.dropped.retain(|t| live.contains_key(t));
        let mut due = Vec::new();
        for (tab, on_screen) in live {
            let shown = self.shown.entry(tab).or_insert(now);
            if on_screen {
                *shown = now;
                self.dropped.remove(&tab);
            } else if now.saturating_duration_since(*shown) >= BACK_FORWARD_IDLE && self.dropped.insert(tab) {
                due.push(tab);
            }
        }
        due
    }
}

/// How long a page process may take to wind down once its view is gone.
pub const STUCK_WAIT: Duration = Duration::from_secs(10);

/// Whether a page process whose view went `wait` ago used at least four fifths of one core since:
/// stuck in a loop rather than winding down. A process whose count went back is another process.
pub fn stuck(cpu_before_ns: u64, cpu_after_ns: u64, wait: Duration) -> bool {
    cpu_after_ns.checked_sub(cpu_before_ns).is_some_and(|used| u128::from(used) * 5 >= wait.as_nanos() * 4)
}

/// Whether a page process that outlived its closed tab is still spinning and may be killed: `stuck`
/// since the tab went, the same process (not a reused id), one that shows pages (`web_content`, or
/// the shell's own Chromium renderer), and no view left that could be using it.
pub fn should_end(cpu_before_ns: u64, cpu_after_ns: u64, waited: Duration, same_start: bool, page_process: bool, in_use: bool) -> bool {
    !in_use && same_start && page_process && stuck(cpu_before_ns, cpu_after_ns, waited)
}

/// Whether `executable` is WebKit's process for pages.
pub fn web_content(executable: &Path) -> bool {
    executable.file_name().is_some_and(|name| name == "com.apple.WebKit.WebContent")
}

pub fn release_memory(closed: bool, was_active: bool, active: bool) -> bool {
    closed || (was_active && !active)
}

/// How long the shown page may leave a ping unanswered before the shell offers Wait or Reload.
pub const HANG_AFTER: Duration = Duration::from_secs(8);
/// How often the shell pings the shown page with `page_scripts::PING`, which the page's own busy
/// main thread holds back.
pub const PING_EVERY: Duration = Duration::from_secs(2);
/// A new ping goes out only while the user used the computer within this time, so an idle Tarn
/// leaves the shown page alone; a ping already sent still counts towards `HANG_AFTER`.
pub const PING_WHILE_USED: Duration = Duration::from_secs(30);
/// How often the shell looks again while no ping is wanted, so an idle Tarn wakes rarely.
pub const PING_CHECK_WHILE_IDLE: Duration = Duration::from_secs(10);

/// When to look again: `PING_EVERY` while a ping awaits its answer, or while the user uses the
/// computer and Tarn is in front.
pub fn next_ping_check(input_idle: Duration, active: bool, awaiting: bool) -> Duration {
    if awaiting || active && input_idle < PING_WHILE_USED { PING_EVERY } else { PING_CHECK_WHILE_IDLE }
}

/// The hung-page card's words, beside its Wait and Reload buttons.
pub const HANG_NOTE: &str = "This page is not responding. Wait for it, or reload it and lose what you typed in it.";

/// Whether the prompt kinds a tab has waiting include its own alert, confirm or prompt, which hold
/// its script until answered, so its silence is no hang. A permission or sign-in prompt leaves the
/// script running.
pub fn waits_on_dialog<'a>(kinds: impl IntoIterator<Item = &'a str>) -> bool {
    kinds.into_iter().any(|kind| matches!(kind, "alert" | "confirm" | "text"))
}

/// Whether the page a window shows has stopped answering. The shell offers a ping to the shown tab
/// every `PING_EVERY`, reports each answer, and shows the hung-page card while `hung` names a tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hang<T> {
    tab: Option<T>,
    since: Option<Instant>,
    waited: Option<Instant>,
}

impl<T> Default for Hang<T> {
    fn default() -> Self {
        Hang { tab: None, since: None, waited: None }
    }
}

impl<T: Copy + Eq> Hang<T> {
    /// Whether to ping `tab` now: true unless a ping to it is still unanswered. Another tab starts afresh.
    pub fn ping(&mut self, tab: T, now: Instant) -> bool {
        if self.tab != Some(tab) {
            *self = Hang { tab: Some(tab), ..Hang::default() };
        }
        let send = self.since.is_none();
        self.since.get_or_insert(now);
        send
    }

    /// As `ping`, but no new ping while the user has not used the computer for `PING_WHILE_USED`
    /// (`input_idle` since the last input the platform counts: on macOS a key press, click, drag or scroll,
    /// on Windows any input including pointer motion); one already sent still counts.
    pub fn ping_while_used(&mut self, tab: T, now: Instant, input_idle: Duration) -> bool {
        input_idle < PING_WHILE_USED && self.ping(tab, now)
    }

    /// Any answer from `tab` shows it is alive.
    pub fn answered(&mut self, tab: T) {
        if self.tab == Some(tab) {
            *self = Hang { tab: Some(tab), ..Hang::default() };
        }
    }

    /// Whether a ping is sent and not answered yet.
    pub fn awaiting(&self) -> bool {
        self.since.is_some()
    }

    /// The tab whose page has not answered for `HANG_AFTER`, counted from the last Wait.
    pub fn hung(&self, now: Instant) -> Option<T> {
        let since = self.since?;
        let from = self.waited.map_or(since, |w| w.max(since));
        (now.saturating_duration_since(from) >= HANG_AFTER).then_some(self.tab).flatten()
    }

    pub fn hung_on(&self, active: Option<T>, now: Instant) -> bool {
        active.is_some() && self.hung(now) == active
    }

    /// Wait: the card goes until the page has stayed silent for another `HANG_AFTER`.
    pub fn wait(&mut self, now: Instant) {
        self.waited = Some(now);
    }

    /// A reload, a new view or a closed tab: nothing is outstanding.
    pub fn forget(&mut self) {
        *self = Hang::default();
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_process_is_stuck_when_it_kept_most_of_a_core_busy() {
        use super::{STUCK_WAIT, stuck};
        let ns = |s: f64| (s * 1e9) as u64;
        assert!(stuck(ns(5.), ns(5. + 8.), STUCK_WAIT));
        assert!(stuck(0, ns(20.), STUCK_WAIT), "several threads may use more than one core");
        assert!(!stuck(ns(5.), ns(5. + 7.9), STUCK_WAIT));
        assert!(!stuck(ns(5.), ns(5.), STUCK_WAIT), "an idle process winds down");
        assert!(!stuck(ns(5.), ns(1.), STUCK_WAIT), "a count that went back belongs to another process");
    }

    #[test]
    fn only_a_spinning_unused_page_process_is_ended() {
        use super::{STUCK_WAIT, should_end, web_content};
        let (busy, idle, wait) = (10_000_000_000, 100_000_000, STUCK_WAIT);
        assert!(should_end(0, busy, wait, true, true, false));
        assert!(!should_end(0, idle, wait, true, true, false));
        assert!(!should_end(0, busy, wait, true, true, true));
        assert!(!should_end(0, busy, wait, false, true, false));
        assert!(!should_end(busy, 0, wait, true, true, false));
        assert!(!should_end(0, busy, wait, true, false, false));
        assert!(!should_end(0, busy, wait * 2, true, true, false), "a late check measures the time it really waited");
        let page = |path: &str| web_content(std::path::Path::new(path));
        assert!(page("/S/WebKit.framework/XPCServices/com.apple.WebKit.WebContent.xpc/Contents/MacOS/com.apple.WebKit.WebContent"));
        assert!(!page("/usr/bin/yes") && !page("/S/com.apple.WebKit.WebContent.CaptivePortal"));
        assert!(!page("/tmp/x.app/Contents/Frameworks/tarn Helper (Renderer).app/Contents/MacOS/tarn Helper (Renderer)"));
    }

    #[test]
    fn an_idle_tarn_checks_for_hangs_rarely() {
        use super::{PING_CHECK_WHILE_IDLE, PING_EVERY, PING_WHILE_USED, next_ping_check};
        assert_eq!(next_ping_check(std::time::Duration::ZERO, true, false), PING_EVERY);
        assert_eq!(next_ping_check(std::time::Duration::ZERO, false, false), PING_CHECK_WHILE_IDLE);
        assert_eq!(next_ping_check(PING_WHILE_USED, true, false), PING_CHECK_WHILE_IDLE);
        assert_eq!(next_ping_check(PING_WHILE_USED, false, true), PING_EVERY, "an unanswered ping is followed up on time");
    }

    #[test]
    fn pings_go_out_only_while_the_computer_is_in_use() {
        use super::{HANG_AFTER, Hang, PING_WHILE_USED};
        use std::time::{Duration, Instant};
        let t0 = Instant::now();
        let mut hang = Hang::default();
        assert!(!hang.ping_while_used(1, t0, PING_WHILE_USED), "an idle computer sends none");
        assert_eq!(hang.hung(t0 + HANG_AFTER), None, "and starts no countdown");
        assert!(hang.ping_while_used(1, t0, PING_WHILE_USED - Duration::from_millis(1)));
        assert!(!hang.ping_while_used(1, t0, PING_WHILE_USED), "the user leaving does not cancel the ping sent");
        assert_eq!(hang.hung(t0 + HANG_AFTER), Some(1));
    }

    #[test]
    fn a_page_that_stops_answering_is_hung_until_it_answers_or_the_user_waits() {
        use super::{HANG_AFTER, Hang};
        use std::time::{Duration, Instant};
        let t0 = Instant::now();
        let at = |d: Duration| t0 + d;
        let mut hang = Hang::default();
        assert!(hang.ping(1, t0));
        assert!(!hang.ping(1, at(PING)), "one ping at a time");
        assert_eq!(hang.hung(at(HANG_AFTER - PING)), None);
        assert_eq!(hang.hung(at(HANG_AFTER)), Some(1));
        hang.answered(2);
        assert_eq!(hang.hung(at(HANG_AFTER)), Some(1), "another tab's answer says nothing");
        hang.wait(at(HANG_AFTER));
        assert_eq!(hang.hung(at(HANG_AFTER * 2 - PING)), None, "Wait hides the card");
        assert_eq!(hang.hung(at(HANG_AFTER * 2)), Some(1), "and it comes back while the page stays silent");
        assert!(hang.hung_on(Some(1), at(HANG_AFTER * 2)) && !hang.hung_on(Some(2), at(HANG_AFTER * 2)) && !hang.hung_on(None, at(HANG_AFTER * 2)));
        hang.answered(1);
        assert_eq!(hang.hung(at(HANG_AFTER * 3)), None);
        assert!(hang.ping(1, at(HANG_AFTER * 3)));
        assert!(hang.ping(2, at(HANG_AFTER * 3)), "switching tabs starts afresh");
        assert_eq!(hang.hung(at(HANG_AFTER * 4 - PING)), None);
        hang.forget();
        assert_eq!(hang.hung(at(HANG_AFTER * 9)), None);
    }

    #[test]
    fn only_the_page_s_own_dialog_holds_its_script() {
        use super::waits_on_dialog;
        assert!(waits_on_dialog(["alert"]) && waits_on_dialog(["confirm"]) && waits_on_dialog(["text"]));
        assert!(waits_on_dialog(["location", "confirm"]), "a dialog queued behind a permission prompt still holds the script");
        assert!(!waits_on_dialog(["location", "camera", "credentials", "certificate"]), "permission and sign-in prompts do not");
        assert!(!waits_on_dialog([]));
    }

    const PING: std::time::Duration = super::PING_EVERY;

    #[test]
    fn waking_a_pane_keeps_the_live_panes_numbers() {
        let mut life = Lifecycle::new(3);
        for tab in [1, 2] {
            life.activate(tab);
        }
        life.activate(5);
        life.activate(6);
        let born = life.born(5);
        assert!(life.born(1).is_none() && born.is_some(), "1 sleeps, 5 is the oldest live tab");
        life.activate_with(&[1], 5);
        assert_eq!(life.born(5), born, "waking 1 does not evict 5");
        assert!(life.born(1).is_some());
        assert_eq!(life.live().next(), Some(5), "the focused pane comes first");
    }

    use super::*;

    #[test]
    fn memory_ranks_first_then_playing_then_the_longest_unused() {
        let min = |m: u64| Duration::from_secs(60 * m);
        let awake =
            [(1, 0, false, min(5)), (2, 0, true, Duration::ZERO), (3, 0, false, min(30)), (4, 0, false, Duration::from_secs(10)), (5, 0, false, min(2))];
        assert_eq!(heaviest(awake, 3), [2, 3, 1]);
        assert_eq!(heaviest(awake, 10), [2, 3, 1, 5], "a tab used seconds ago is never heavy");
        assert!(heaviest(awake, 0).is_empty());
        let measured = [(1, 100, false, min(5)), (2, 0, true, Duration::ZERO), (3, 500, false, min(2)), (4, 900, false, Duration::from_secs(10))];
        assert_eq!(heaviest(measured, 2), [3, 1]);
    }

    #[test]
    fn a_page_that_loads_for_ever_sleeps_and_one_in_use_or_pinned_does_not() {
        use super::{Background, due_to_sleep};
        let min = |m: u64| Duration::from_secs(60 * m);
        let page = |tab, idle| Background { tab, memory: 1, used: false, loading: false, idle, pinned: false };
        let pages = || {
            [
                page(1, min(90)),
                Background { loading: true, ..page(2, min(90)) },
                Background { used: true, ..page(3, min(90)) },
                Background { pinned: true, ..page(4, min(90)) },
                Background { loading: true, ..page(5, Duration::from_secs(5)) },
            ]
        };
        assert_eq!(due_to_sleep(pages(), Some(min(60)), 9), [1, 2]);
        assert_eq!(due_to_sleep(pages(), Some(Duration::ZERO), 9), [1, 2], "a load just begun goes on also while memory is short");
        assert_eq!(due_to_sleep(pages(), Some(min(120)), 0), [1, 2, 4], "over the budget");
        assert!(due_to_sleep(pages(), None, 0).is_empty(), "tabs never sleep");
    }

    #[test]
    fn a_page_counts_as_using_media_until_it_says_no_or_stops_answering() {
        use super::{HANG_AFTER, MediaUse};
        let t0 = Instant::now();
        let mut media = MediaUse::default();
        assert!(!media.holds(t0) && media.ask(t0) && !media.ask(t0), "one question at a time");
        assert!(media.holds(t0), "it has not said anything yet");
        media.answered(false);
        assert!(!media.holds(t0));
        media.answered(true);
        assert!(!media.open(t0) && media.holds(t0) && media.ask(t0));
        assert!(media.open(t0) && !media.open(t0 + HANG_AFTER));
        assert!(!media.holds(t0 + HANG_AFTER), "a page that hangs is let go");
        assert!(media.ask(t0 + HANG_AFTER), "and asked again, for the next page there");
        media.answered(true);
        assert!(media.holds(t0 + HANG_AFTER));
    }

    #[test]
    fn the_heaviest_idle_tabs_sleep_until_the_rest_fit_the_budget() {
        let (idle, fresh) = (BUDGET_IDLE, Duration::from_secs(5 * 60));
        let awake = [(1, 300, false, idle), (2, 900, false, idle), (3, 500, true, idle), (4, 800, false, fresh), (5, 400, false, idle)];
        assert_eq!(over_budget(awake, 2_000), [2], "2900 minus 900 fits");
        assert_eq!(over_budget(awake, 1_600), [2, 5]);
        assert_eq!(over_budget(awake, 0), [2, 5, 1], "playing and recently used tabs stay awake");
        assert!(over_budget(awake, 2_900).is_empty());
    }

    #[test]
    fn a_tab_drops_its_back_forward_cache_once_per_stay_off_screen() {
        let (mut trim, t0) = (BackForwardTrim::default(), Instant::now());
        let at = |s: u64| t0 + Duration::from_secs(s);
        assert!(trim.due([(1, true), (2, false)], t0).is_empty());
        assert!(trim.due([(1, true), (2, false)], at(59)).is_empty(), "not before a minute");
        assert_eq!(trim.due([(1, false), (2, false)], at(60)), [2], "1 was on screen until the last look");
        assert!(trim.due([(1, false), (2, false)], at(90)).is_empty(), "once per stay");
        assert_eq!(trim.due([(1, false), (2, false)], at(120)), [1]);
        trim.due([(1, false), (2, true)], at(130));
        assert_eq!(trim.due([(1, false), (2, false)], at(190)), [2], "shown again, it drops again");
        assert!(trim.due([(1, false)], at(200)).is_empty());
        assert!(trim.due([(1, false), (2, false)], at(260)).is_empty(), "a tab that slept and woke starts afresh");
        assert_eq!(trim.due([(1, false), (2, false)], at(320)), [2]);
        trim.shown(1, at(330));
        assert!(trim.due([(1, false), (2, false)], at(380)).is_empty(), "left between two looks, it waits a full minute");
        assert_eq!(trim.due([(1, false), (2, false)], at(390)), [1]);
    }

    #[test]
    fn a_pinned_tab_waits_longer_for_the_budget() {
        let minutes = |m: u64| Duration::from_secs(60 * m);
        assert_eq!(budget_idle(minutes(5), false), minutes(5));
        assert_eq!(budget_idle(minutes(29), true), Duration::ZERO);
        assert_eq!(budget_idle(PINNED_IDLE, true), PINNED_IDLE);
        let awake = [(1, 900, false, budget_idle(minutes(29), true)), (2, 300, false, budget_idle(minutes(31), true))];
        assert_eq!(over_budget(awake, 500), [2]);
    }

    #[test]
    fn fifty_tabs_stay_within_budget() {
        let mut lc = Lifecycle::new(4);
        let mut hibernated = Vec::new();
        for id in 0..50 {
            hibernated.extend(lc.activate(id));
            assert!(lc.live().count() <= 4);
        }
        assert_eq!(hibernated.len(), 46);
        assert_eq!(lc.live().collect::<Vec<_>>(), [49, 48, 47, 46]);
    }

    #[test]
    fn a_lower_limit_sleeps_the_least_recent_and_keeps_numbers() {
        let mut lc = Lifecycle::new(6);
        for id in [1, 2, 3, 4] {
            lc.activate(id);
        }
        let numbers = [4, 3, 1].map(|t| lc.born(t));
        assert_eq!(lc.set_max_live(2, |t| t == 1), [2]);
        assert_eq!([4, 3, 1].map(|t| lc.born(t)), numbers, "live and awake tabs keep their numbers");
        assert!(lc.set_max_live(10, |_| false).is_empty());
        lc.activate(5);
        lc.activate(6);
        assert_eq!(lc.live().collect::<Vec<_>>(), [6, 5, 4, 3, 1]);
    }

    #[test]
    fn reactivating_moves_to_front_without_eviction() {
        let mut lc = Lifecycle::new(3);
        for id in [1, 2, 3] {
            lc.activate(id);
        }
        assert!(lc.activate(1).is_empty());
        assert_eq!(lc.activate(4), [2]);
        lc.remove(4);
        assert_eq!(lc.live().collect::<Vec<_>>(), [1, 3]);
    }

    #[test]
    fn a_tab_live_again_after_removal_gets_a_new_number() {
        let mut lc = Lifecycle::new(3);
        lc.activate(1);
        let first = lc.born(1);
        lc.activate(2);
        lc.activate(1);
        assert_eq!(lc.born(1), first, "staying live keeps the number");
        lc.remove(1);
        assert_eq!(lc.born(1), None);
        lc.activate(1);
        assert!(lc.born(1).is_some() && lc.born(1) != first, "a reused id is a new view");
        lc.keep(3);
        assert!(lc.born(3).is_some_and(|n| Some(n) != lc.born(1)));
    }

    #[test]
    fn a_spared_tab_beyond_the_limit_stays_live_with_its_number() {
        let mut lc = Lifecycle::new(2);
        lc.activate(1);
        lc.activate(2);
        let born = lc.born(1);
        assert!(lc.activate_sparing(3, |t| t == 1).is_empty());
        assert_eq!(lc.live().collect::<Vec<_>>(), [3, 2, 1]);
        assert_eq!(lc.born(1), born);
        assert_eq!(lc.activate_sparing(4, |t| t == 1), [2]);
        assert_eq!(lc.live().collect::<Vec<_>>(), [4, 3, 1]);
    }

    #[test]
    fn no_more_than_the_spare_cap_stay_live_beyond_the_limit() {
        let mut lc = Lifecycle::new(1);
        let tabs: Vec<u32> = (1..=MAX_SPARED as u32 + 3).collect();
        for tab in &tabs {
            lc.activate_sparing(*tab, |_| true);
        }
        let last = *tabs.last().unwrap();
        assert_eq!(lc.live().count(), 1 + MAX_SPARED);
        assert_eq!(lc.activate_sparing(last + 1, |_| true).len(), 1, "the cap holds on every activation");
        assert_eq!(lc.live().count(), 1 + MAX_SPARED);
    }

    #[test]
    fn lowering_the_limit_spares_no_more_than_the_cap() {
        let mut lc = Lifecycle::new(20);
        for tab in 1..=10u32 {
            lc.activate(tab);
        }
        let evicted = lc.set_max_live_sparing(1, |t| t == 1, |_| true);
        assert_eq!(evicted.len(), 10 - 2 - MAX_SPARED);
        assert!(lc.live().any(|t| t == 1), "an awake tab stays outside the cap");
        assert_eq!(lc.live().count(), 2 + MAX_SPARED);
    }

    #[test]
    fn the_spare_cap_holds_when_a_split_is_activated() {
        let mut lc = Lifecycle::new(1);
        let tabs: Vec<u32> = (1..=MAX_SPARED as u32 + 3).collect();
        for tab in &tabs {
            lc.activate_with_sparing(&[], *tab, |_| true);
        }
        let last = tabs.len() as u32;
        assert_eq!(lc.live().count(), 1 + MAX_SPARED);
        lc.activate_with_sparing(&[last + 1], last + 2, |_| true);
        assert_eq!(lc.live().count(), 1 + MAX_SPARED);
    }

    #[test]
    fn a_kept_tab_is_evicted_again_on_the_next_activation() {
        let mut lc = Lifecycle::new(2);
        lc.activate(1);
        lc.activate(2);
        assert_eq!(lc.activate(3), [1]);
        lc.keep(1);
        lc.keep(1);
        assert_eq!(lc.live().collect::<Vec<_>>(), [3, 2, 1]);
        assert_eq!(lc.activate(2), [1]);
    }

    #[test]
    fn memory_is_released_after_closing_tabs_and_once_on_leaving_the_front() {
        assert!(super::release_memory(true, true, true));
        assert!(super::release_memory(false, true, false));
        assert!(!super::release_memory(false, false, false), "once per stay in the background");
        assert!(!super::release_memory(false, true, true));
    }
}
