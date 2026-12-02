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

    #[cfg(any(windows, feature = "chromium"))]
    pub(crate) fn waiting(&self) -> bool {
        matches!(*self.0.borrow(), State::Waiting(_))
    }

    pub(crate) fn settle(&self, result: Result<(), String>) {
        let state = match &result {
            Ok(()) => State::Ready,
            Err(error) => State::Failed(error.clone()),
        };
        let previous = std::mem::replace(&mut *self.0.borrow_mut(), state);
        if let State::Waiting(jobs) = previous {
            for job in jobs {
                job(result.as_ref().map(|_| ()).map_err(String::as_str));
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
#[cfg(any(windows, feature = "chromium"))]
pub(crate) fn filter_matcher() -> LoadGate {
    FILTER_MATCHER.with(LoadGate::clone)
}

/// Holds the loads of every web view until `release_filter_lists` (WebKit) and
/// `release_filter_matcher` (Chromium), so the first pages of a start are not loaded without the
/// filter lists the user has.
pub fn hold_for_filter_lists() {
    FILTER_LISTS.with(LoadGate::hold);
    FILTER_MATCHER.with(LoadGate::hold);
}

pub fn release_filter_lists() {
    FILTER_LISTS.with(|gate| gate.settle(Ok(())));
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
        super::hold_for_filter_lists();
        let count = seen.clone();
        super::filter_lists().then(move |_| count.set(count.get() + 1));
        assert_eq!(seen.get(), 1);
        super::release_filter_lists();
        assert_eq!(seen.get(), 2);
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
