// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::Duration;

use nsh_base::alert_dialog;
use nsh_core::platform::{Idiom, Os};
use nsh_core::prelude::*;
use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;
use tarn_nsh_shared::confirm;
use tarn_nsh_shared::controls::{Density, pill, set_density};

#[component]
fn Asker() -> impl IntoElement {
    set_density(Density::Desktop);
    let at = confirm::confirmations();
    let asked = signal(0);
    let answers = signal(String::new());
    let ask = move |secure: bool| {
        asked.update(|n| *n += 1);
        let options = alert_dialog().title("Delete it?").cancel("cancel", "Keep It").action("confirm", "Delete It").close_on_escape(true);
        confirm::ask_in(Some(at), options, secure, move |id| answers.update(|a| *a = format!("{a} {}", id.as_deref().unwrap_or("closed"))));
    };
    view()
        .flex_1()
        .child(pill("Delete", move || ask(false)))
        .child(pill("Widen", move || ask(true)))
        .child(text(move || format!("asked {}, answered:{}", asked.get(), answers.get())))
        .child(confirm::layer(at))
}

fn start() -> Headless {
    let mut app = Headless::start(EngineConfig::new(Root::of::<Asker>())).unwrap();
    app.set_environment("pointer", |e| (e.os, e.idiom) = (Os::MacOs, Idiom::Desktop)).unwrap();
    app
}

fn open(app: &mut Headless, tabs: usize) {
    for _ in 0..tabs {
        app.press_key("tab").unwrap();
    }
    app.press_key("enter").unwrap();
    app.wait_for("Delete it?").unwrap();
    app.wait(Duration::from_millis(900)).unwrap();
}

#[test]
fn return_answers_a_confirmation_opened_from_the_keyboard() {
    let mut app = start();
    open(&mut app, 1);
    app.press_key("enter").unwrap();
    app.wait_for("asked 1, answered: confirm").unwrap();
    assert!(!app.screen().matches("Delete it?").unwrap(), "no second confirmation was queued");

    app.press_key("enter").unwrap();
    app.wait_for("Delete it?").unwrap();
    app.wait(Duration::from_millis(900)).unwrap();
    app.press("label:Keep It").unwrap();
    app.wait_for("asked 2, answered: confirm cancel").unwrap();
}

#[test]
fn return_on_a_focused_cancel_cancels() {
    let mut app = start();
    open(&mut app, 1);
    for _ in 0..3 {
        app.press_key("tab").unwrap();
    }
    app.press_key("enter").unwrap();
    app.wait_for("asked 1, answered: cancel").unwrap();
}

#[test]
fn return_from_behind_never_answers_a_secure_confirmation() {
    let mut app = start();
    open(&mut app, 2);
    app.press_key("enter").unwrap();
    app.wait_for("asked 2, answered:").unwrap();
    assert!(app.screen().matches("Delete it?").unwrap(), "the confirmation still asks");
}
