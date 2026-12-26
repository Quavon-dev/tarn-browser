// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What `runtime` and `view` give the shared modules on macOS and Windows, on Linux, where every
//! page is offscreen (`crate::osr`).

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use cef::*;

type Job = Box<dyn FnOnce()>;

wrap_task! {
    struct Later {
        job: Rc<Cell<Option<Job>>>,
    }

    impl Task {
        fn execute(&self) {
            if let Some(job) = self.job.take() {
                job();
            }
        }
    }
}

/// Runs `job` on Chromium's UI thread, the one that pumps it, after `delay`; call it there.
pub(crate) fn after(delay: Duration, job: impl FnOnce() + 'static) {
    assert_eq!(currently_on(ThreadId::UI), 1, "chromium::after called off the main thread");
    let delay = i64::try_from(delay.as_millis()).unwrap_or(i64::MAX);
    post_delayed_task(ThreadId::UI, Some(&mut Later::new(Rc::new(Cell::new(Some(Box::new(job)))))), delay);
}

pub(crate) fn offer_from_inspector(_id: u64, _target_url: Option<&CefString>, _user_gesture: i32) {}

wrap_task! {
    struct RefuseShellDownload {
        id: u64,
        first: String,
    }

    impl Task {
        fn execute(&self) {
            super::downloads::shell_begun(self.id, &self.first);
            crate::osr::shell_download_refused(self.id, &self.first);
        }
    }
}

/// From CEF's IO thread: the request filter refused a request of the shell download that started at `first`.
pub(crate) fn refuse_shell_download(id: u64, first: &str) {
    post_task(ThreadId::UI, Some(&mut RefuseShellDownload::new(id, first.to_owned())));
}
