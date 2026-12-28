// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::RefCell;
use std::rc::Rc;

/// What views wait for before they load: a profile's built-in rule list (it starts waiting), or
/// its extensions' network rules while they load (it starts ready and is held).
#[derive(Clone, Default)]
pub(crate) struct LoadGate(Rc<RefCell<State>>);

type Job = Box<dyn FnOnce(Result<(), &str>)>;

enum State {
    Waiting(Vec<Job>),
    Ready,
    Failed(String),
}

impl Default for State {
    fn default() -> Self {
        State::Waiting(Vec::new())
    }
}

impl LoadGate {
    pub(crate) fn ready() -> Self {
        LoadGate(Rc::new(RefCell::new(State::Ready)))
    }

    /// Runs `job` once the gate opens, at once if it is open; with the error if it failed.
    pub(crate) fn then(&self, job: impl FnOnce(Result<(), &str>) + 'static) {
        let failed = match &mut *self.0.borrow_mut() {
            State::Waiting(jobs) => {
                jobs.push(Box::new(job));
                return;
            }
            State::Ready => None,
            State::Failed(error) => Some(error.clone()),
        };
        job(failed.as_deref().map_or(Ok(()), Err));
    }

    /// Makes an open gate wait again until the next `settle`; a failed one stays failed.
    pub(crate) fn hold(&self) {
        let mut state = self.0.borrow_mut();
        if matches!(*state, State::Ready) {
            *state = State::Waiting(Vec::new());
        }
    }

    pub(crate) fn waiting(&self) -> bool {
        matches!(*self.0.borrow(), State::Waiting(_))
    }

    pub(crate) fn settle(&self, result: Result<(), String>) {
        let state = match result {
            Ok(()) => State::Ready,
            Err(error) => State::Failed(error),
        };
        let previous = std::mem::replace(&mut *self.0.borrow_mut(), state);
        if let State::Waiting(jobs) = previous {
            for job in jobs {
                self.then(job);
            }
        }
    }
}

thread_local! {
    static FILTER_LISTS: LoadGate = LoadGate::ready();
    static FILTER_MATCHER: LoadGate = LoadGate::ready();
}

/// What WebKit views also wait for: the filter lists while they attach at start.
#[cfg(any(target_os = "macos", test))]
pub(crate) fn filter_lists() -> LoadGate {
    FILTER_LISTS.with(LoadGate::clone)
}

/// What Chromium views also wait for: the matcher built from the same lists.
pub(crate) fn filter_matcher() -> LoadGate {
    FILTER_MATCHER.with(LoadGate::clone)
}

/// Keeps WebKit's loads waiting for the filter lists; they go on once the last clone is dropped,
/// so a list that fails or is never answered for cannot hold them for ever.
#[derive(Clone)]
pub struct FilterHold {
    _held: Rc<Held>,
}

struct Held;

impl Drop for Held {
    fn drop(&mut self) {
        if let Ok(gate) = FILTER_LISTS.try_with(LoadGate::clone) {
            gate.settle(Ok(()));
        }
    }
}

/// Holds the loads of every web view until the returned hold is dropped (WebKit) and until
/// `release_filter_matcher` (Chromium), so the first pages of a start are not loaded without the
/// filter lists the user has.
#[must_use = "WebKit's loads go on when it is dropped"]
pub fn hold_for_filter_lists() -> FilterHold {
    FILTER_LISTS.with(LoadGate::hold);
    FILTER_MATCHER.with(LoadGate::hold);
    FilterHold { _held: Rc::new(Held) }
}

/// Whether WebKit's pages still wait for the filter lists.
pub fn filter_lists_held() -> bool {
    FILTER_LISTS.with(LoadGate::waiting)
}

/// Whether Chromium's pages still wait for the matcher.
pub fn filter_matcher_held() -> bool {
    filter_matcher().waiting()
}

pub fn release_filter_matcher() {
    FILTER_MATCHER.with(|gate| gate.settle(Ok(())));
}

#[cfg(test)]
mod tests {
    use super::LoadGate;

    #[test]
    fn loads_wait_for_the_gate_and_fail_closed() {
        let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let record = |gate: &LoadGate, name: &'static str| {
            let seen = seen.clone();
            gate.then(move |r| seen.borrow_mut().push((name, r.map_err(str::to_owned))));
        };
        let ready = LoadGate::default();
        record(&ready, "early");
        assert!(seen.borrow().is_empty());
        ready.settle(Ok(()));
        record(&ready, "late");
        let failed = LoadGate::default();
        record(&failed, "held");
        failed.settle(Err("bad".into()));
        failed.hold();
        record(&failed, "after");
        let err = Err("bad".to_owned());
        assert_eq!(*seen.borrow(), [("early", Ok(())), ("late", Ok(())), ("held", err.clone()), ("after", err)]);
    }

    #[test]
    fn loads_wait_while_the_filter_lists_are_held() {
        let seen = std::rc::Rc::new(std::cell::Cell::new(0));
        let count = seen.clone();
        super::filter_lists().then(move |_| count.set(count.get() + 1));
        assert_eq!(seen.get(), 1, "open until held");
        let hold = super::hold_for_filter_lists();
        assert!(super::filter_matcher_held());
        let count = seen.clone();
        super::filter_lists().then(move |_| count.set(count.get() + 1));
        let another = hold.clone();
        drop(hold);
        assert_eq!(seen.get(), 1, "one list is still missing");
        drop(another);
        assert_eq!(seen.get(), 2);
        assert!(super::filter_matcher_held(), "the matcher is released on its own");
        super::release_filter_matcher();
        assert!(!super::filter_matcher_held());
    }

    #[test]
    fn a_held_gate_waits_until_it_is_settled_again() {
        let seen = std::rc::Rc::new(std::cell::Cell::new(0));
        let gate = LoadGate::ready();
        gate.hold();
        let count = seen.clone();
        gate.then(move |r| count.set(count.get() + usize::from(r.is_ok())));
        assert_eq!(seen.get(), 0);
        gate.settle(Ok(()));
        assert_eq!(seen.get(), 1);
        gate.hold();
        gate.settle(Ok(()));
        assert_eq!(seen.get(), 1, "a job runs once");
    }
}
