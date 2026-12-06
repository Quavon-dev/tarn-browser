// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::time::Duration;

use browser_core::import::{self as data, Kinds, Report, Source};
use browser_core::text::bounded_title;
use futures_channel::oneshot;
use futures_util::future::{Either, select};
use nsh_core::prelude::*;

use super::panels::{heading, popover};
use super::tools::note;
use super::{Panel, Ui, act, core, read, show};
use crate::controls::{accent_pill, label, pill, small, title};
use crate::theme::Theme;

const IMPORT_TIMEOUT: Duration = Duration::from_secs(120);
const THIS_DEVICE: &str = "this computer";

thread_local! {
    static IMPORTING: Cell<bool> = const { Cell::new(false) };
    static ASKING: Cell<bool> = const { Cell::new(false) };
}

struct Importing;

impl Drop for Importing {
    fn drop(&mut self) {
        IMPORTING.with(|i| i.set(false));
    }
}

#[derive(Clone, Default, PartialEq)]
pub enum Step {
    #[default]
    Sources,
    Confirm(usize),
    Refused,
    Running(&'static str),
    Done(&'static str, String),
}

#[derive(Clone, Default, PartialEq)]
pub struct State {
    pub sources: Vec<Source>,
    pub step: Step,
}

pub fn open(ui: Ui) {
    load(ui);
    if ui.panel.get_untracked() != Panel::Import {
        show(ui, Panel::Import);
    }
}

fn target(ui: Ui) -> Option<(bool, store::Id)> {
    read(ui, |b| b.model.current_space().map(|s| (s.private, s.space.profile_id))).flatten()
}

fn choose(ui: Ui, ix: usize) {
    ui.import.update(|s| s.step = if can_import(ui) { Step::Confirm(ix) } else { Step::Refused });
}

fn start(ui: Ui, source: Source, everything: bool) {
    let Some((false, profile_id)) = target(ui) else { return ui.import.update(|s| s.step = Step::Refused) };
    if IMPORTING.with(|i| i.replace(true)) {
        return ui.import.update(|s| s.step = Step::Done(source.browser.name(), "An import is already running.".into()));
    }
    let browser = source.browser;
    ui.import.update(|s| s.step = Step::Running(browser.name()));
    import(ui, profile_id, source, everything, move |report| {
        let summary = match report {
            Ok(report) => data::summary(browser.name(), report.as_ref()),
            Err(_) => REFUSED.into(),
        };
        ui.import.update(|s| s.step = Step::Done(browser.name(), summary));
    });
}

const REFUSED: &str = "Nothing was imported: this profile can no longer take imported data.";

/// Imports what Tarn can read from `source` into the current space's profile, cookies only with
/// `everything`, as setup's Continue does; `done` gets the report, `None` when it did not finish in
/// time, or the refusal as text. False when another import runs or the space cannot take one.
pub fn import_all(ui: Ui, source: Source, everything: bool, done: impl FnOnce(Result<Option<Report>, String>) + 'static) -> bool {
    let Some((false, profile_id)) = target(ui) else { return false };
    if IMPORTING.with(|i| i.replace(true)) {
        return false;
    }
    import(ui, profile_id, source, everything, move |report| done(report.map_err(|_| REFUSED.to_owned())));
    true
}

pub fn can_import(ui: Ui) -> bool {
    target(ui).is_some_and(|(private, id)| core().import_target(private, id).is_ok())
}

pub enum Answer {
    Import(Source, bool),
    Cancelled,
    /// The space changed while Tarn was asking.
    Moved,
}

pub fn ask_import(ui: Ui, source: Source, then: impl FnOnce(Answer) + 'static) {
    if ASKING.with(|a| a.replace(true)) {
        return;
    }
    let asked = target(ui);
    let profile = asked.and_then(|(_, id)| core().disk.profile(id).ok()).map(|p| p.name).unwrap_or_default();
    let data::Confirm { message, detail, cookies } = data::confirm(&source, &profile, THIS_DEVICE);
    let options = nsh_base::alert_dialog().title(message).description(detail).cancel("cancel", "Cancel").close_on_escape(true);
    let options = if cookies { options.action("all", "Import All").action("some", "History and Bookmarks Only") } else { options.action("all", "Import") };
    tarn_nsh_shared::confirm::ask_in(Some(ui.confirmations), options, false, move |answer| {
        ASKING.with(|a| a.set(false));
        let everything = match answer.as_deref() {
            Some("all") => true,
            Some("some") => false,
            _ => return then(Answer::Cancelled),
        };
        then(if target(ui) == asked { Answer::Import(source, everything) } else { Answer::Moved });
    });
}

fn import(ui: Ui, profile_id: store::Id, source: Source, everything: bool, done: impl FnOnce(Result<Option<Report>, data::Refused>) + 'static) {
    let running = Importing;
    let browser = source.browser;
    let kinds = Kinds::chosen(&source, everything);
    ui.root.run(|| {
        drop(spawn(async move {
            let mut read = blocking(move || data::read(&source, kinds)).await.unwrap_or_default();
            if let Some(mut pending) = data::PendingHistory::take(&mut read, &core().disk, profile_id) {
                while core().import_history_batch(profile_id, &mut pending) {
                    timer(data::BATCH_PAUSE).await;
                }
                pending.finish(&mut read);
            }
            let (tx, rx) = oneshot::channel::<Report>();
            let report = match core().import(profile_id, browser, read, move |r| drop(tx.send(r))) {
                Ok(()) => Ok(match select(rx, Box::pin(timer(IMPORT_TIMEOUT))).await {
                    Either::Left((report, _)) => report.ok(),
                    Either::Right(_) => None,
                }),
                Err(refused) => Err(refused),
            };
            drop(running);
            ui.history.set(Default::default());
            done(report);
            act(ui, |b| b.sync_shared());
        }))
    });
}

fn confirm_rows(ui: Ui, source: &Source) -> View {
    let profile = target(ui).and_then(|(_, id)| core().disk.profile(id).ok()).map(|p| p.name).unwrap_or_default();
    let data::Confirm { message, detail, cookies } = data::confirm(source, &profile, THIS_DEVICE);
    let (all, some) = (source.clone(), source.clone());
    let buttons = view().flex_row().flex_wrap().gap_2();
    let buttons = if cookies {
        buttons
            .child(accent_pill("Import All", move || start(ui, all.clone(), true)))
            .child(pill("History and Bookmarks Only", move || start(ui, some.clone(), false)))
    } else {
        buttons.child(accent_pill("Import", move || start(ui, all.clone(), true)))
    };
    view()
        .flex_col()
        .gap_2()
        .child(label(message))
        .child(note(detail))
        .child(buttons.child(pill("Cancel", move || ui.import.update(|s| s.step = Step::Sources))))
}

fn source_rows(ui: Ui, sources: &[Source]) -> View {
    if sources.is_empty() {
        return view().child(note("No supported browser found"));
    }
    view().flex_col().gap(px(1.)).children(sources.iter().enumerate().map(|(ix, s)| {
        crate::controls::row(Some(SharedString::from(format!("{} {}", s.browser.name(), bounded_title(&s.label)))), move || choose(ui, ix))
            .h(px(40.))
            .child(view().flex_col().flex_1().min_w(px(0.)).child(label(s.browser.name().to_owned())).child(small(bounded_title(&s.label)).truncate()))
            .into_element()
    }))
}

/// Loads the browsers found on this computer, for the import rows.
fn load(ui: Ui) {
    let sources = std::env::home_dir().map(|home| data::sources(&home)).unwrap_or_default();
    ui.import.set(State { sources, step: Step::Sources });
}

pub fn panel(ui: Ui) -> AnyElement {
    popover().child(heading(ui, title("Import browser data"))).child(body(ui)).into_element()
}

pub fn body(ui: Ui) -> View {
    let State { sources, step } = ui.import.get();
    match &step {
        Step::Sources => source_rows(ui, &sources),
        Step::Confirm(ix) => match sources.get(*ix) {
            Some(source) => confirm_rows(ui, source),
            None => source_rows(ui, &sources),
        },
        Step::Refused => view()
            .flex_col()
            .gap_2()
            .child(label("Switch to a space of a normal profile to import into it."))
            .child(note("Private and Lockdown profiles keep website data in memory only, so imported sign-ins would not last."))
            .child(view().flex_row().child(pill("OK", move || ui.import.update(|s| s.step = Step::Sources)))),
        Step::Running(name) => view().child(note(format!("Importing from {name}\u{2026}"))),
        Step::Done(name, summary) => view()
            .flex_col()
            .gap_2()
            .child(label(format!("Import from {name}")))
            .children(summary.lines().map(|l| small(l.to_owned()).text_color(Theme::text()).into_element()))
            .child(view().flex_row().child(pill("Done", move || ui.import.update(|s| s.step = Step::Sources)))),
    }
}
