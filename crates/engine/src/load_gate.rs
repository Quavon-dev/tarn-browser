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
