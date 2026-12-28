// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::future::poll_fn;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Poll, Waker};

use nsh_core::prelude::*;

use super::Ui;

#[derive(Default)]
struct Bell {
    rung: AtomicBool,
    waiting: Mutex<Option<Waker>>,
}

impl Bell {
    fn waiting(&self) -> std::sync::MutexGuard<'_, Option<Waker>> {
        self.waiting.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn ring(&self) {
        self.rung.store(true, Ordering::SeqCst);
        if let Some(waker) = self.waiting().take() {
            waker.wake();
        }
    }

    async fn rung(&self) {
        poll_fn(|cx| {
            *self.waiting() = Some(cx.waker().clone());
            if self.rung.swap(false, Ordering::SeqCst) { Poll::Ready(()) } else { Poll::Pending }
        })
        .await;
    }
}

/// Keeps the filter lists up to date (`mobile_core::lists`), whose thread asks for its turn on this one.
pub(super) fn start(ui: Ui) {
    let bell = Arc::new(Bell::default());
    let ring = bell.clone();
    ui.run_quietly(|s| {
        s.start_filters(Arc::new(move || ring.ring()));
        Vec::new()
    });
    Owner::detached().run(|| {
        drop(spawn(async move {
            loop {
                bell.rung().await;
                ui.run_for(|s| (Vec::new(), s.run_jobs()));
            }
        }));
    });
}
