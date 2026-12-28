// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the engine needs of the shell it runs in.

use std::pin::Pin;
use std::sync::OnceLock;

use futures_channel::oneshot;

/// Runs a future on the shell's own thread for as long as it needs, whatever view started it.
pub type Spawn = fn(Pin<Box<dyn Future<Output = ()>>>);

static SPAWN: OnceLock<Spawn> = OnceLock::new();

/// Set once, before the first view or extension; until then nothing started here runs.
pub fn set_spawn(spawn: Spawn) {
    SPAWN.set(spawn).ok();
}

pub(crate) fn detached(future: impl Future<Output = ()> + 'static) {
    if let Some(spawn) = SPAWN.get() {
        spawn(Box::pin(future));
    }
}

pub(crate) fn blocking<R: Send + 'static>(f: impl FnOnce() -> R + Send + 'static) -> oneshot::Receiver<R> {
    let (reply, answer) = oneshot::channel();
    std::thread::spawn(move || reply.send(f()).ok());
    answer
}

pub(crate) fn on_gtk_thread<R: Send + 'static>(f: impl FnOnce() -> R + Send + 'static) -> oneshot::Receiver<R> {
    let (reply, answer) = oneshot::channel();
    webkit6::glib::MainContext::default().invoke(move || {
        reply.send(f()).ok();
    });
    answer
}
