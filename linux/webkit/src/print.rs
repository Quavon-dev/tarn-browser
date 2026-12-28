// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Printing through the desktop's print portal, whose dialog stands in the user's own session.
//! GTK's would open on the display a shell draws its pages from, where nobody sees it.

use std::os::fd::OwnedFd;
use std::path::Path;
use std::time::Duration;

use futures_util::StreamExt;
use gio::prelude::*;
use glib::{Variant, VariantDict};

use super::*;

/// How long the dialog may stand; without an answer until then it counts as cancelled.
const DIALOG: Duration = Duration::from_secs(600);
const PORTAL: &str = "org.freedesktop.portal.Desktop";
const OBJECT: &str = "/org/freedesktop/portal/desktop";
pub(super) const UNAVAILABLE: &str = "Your system offers no print dialog. Save the page as a PDF and print that.";
const FAILED: &str = "This page could not be printed.";
const MOVED: &str = "The page changed before it was printed. Print it again.";

enum Ended {
    Printed,
    Cancelled,
    Failed(&'static str),
}

/// Prints the page of `operation`; `by_page` when its own script asked.
pub(super) fn run(state: &Rc<State>, web: &WebView, operation: PrintOperation, by_page: bool) {
    if by_page {
        let asks = web.is_mapped() && !state.print_refused.get() && !state.printing.get() && state.page.borrow().is_some();
        let own = state.agent_sites.borrow().is_none() && state.auth_redirect.borrow().is_none();
        if !asks || !own || !may_prompt(state) {
            return;
        }
    }
    state.printing.set(true);
    let (weak, title, commit) = (Rc::downgrade(state), web.title().unwrap_or_default().to_string(), state.commits.get());
    glib::MainContext::default().spawn_local(async move {
        let same = || weak.upgrade().is_some_and(|s| s.commits.get() == commit);
        let ended = print(&operation, &title, &same).await;
        let Some(state) = weak.upgrade() else { return };
        if same() {
            state.printing.set(false);
            state.print_refused.set(!matches!(ended, Ended::Printed));
        }
        if let Ended::Failed(why) = ended {
            state.emit("notice", json!({ "message": why }));
        }
    });
}

/// `same` says whether the view still shows the page that was to be printed.
async fn print(operation: &PrintOperation, title: &str, same: impl Fn() -> bool) -> Ended {
    let Some(file) = scratch::Page::new() else { return Ended::Failed(FAILED) };
    let Ok(bus) = gio::bus_get_future(gio::BusType::Session).await else { return Ended::Failed(UNAVAILABLE) };
    let none = VariantDict::new(None).end();
    let chosen =
        match request(&bus, "PreparePrint", None, |options| Variant::tuple_from_iter([&"".to_variant(), &title.to_variant(), &none, &none, &options.end()]))
            .await
        {
            Ok(Some(chosen)) => chosen,
            Ok(None) => return Ended::Cancelled,
            Err(_) => return Ended::Failed(UNAVAILABLE),
        };
    let pick = |key: &str| chosen.lookup_value(key, Some(glib::VariantTy::VARDICT));
    let settings = pick("settings").map_or_else(gtk::PrintSettings::new, |s| gtk::PrintSettings::from_gvariant(&s));
    // The printer does these itself with the same settings, so the page is drawn once and plain.
    settings.set_n_copies(1);
    settings.set_collate(false);
    settings.set_reverse(false);
    settings.set_number_up(1);
    settings.set_page_set(gtk::PageSet::All);
    if let Some(setup) = pick("page-setup") {
        operation.set_page_setup(&gtk::PageSetup::from_gvariant(&setup));
    }
    if !same() {
        return Ended::Failed(MOVED);
    }
    let Some(page) = drawn(operation, &settings, file).await else { return Ended::Failed(FAILED) };
    if !same() {
        return Ended::Failed(MOVED);
    }
    let token = chosen.lookup_value("token", Some(glib::VariantTy::UINT32));
    let files = gio::UnixFDList::from_array([page]);
    let sent = request(&bus, "Print", Some(&files), |options| {
        if let Some(token) = token {
            options.insert_value("token", &token);
        }
        Variant::tuple_from_iter([&"".to_variant(), &title.to_variant(), &glib::variant::Handle(0).to_variant(), &options.end()])
    });
    match sent.await {
        Ok(Some(_)) => Ended::Printed,
        Ok(None) => Ended::Cancelled,
        Err(_) => Ended::Failed(FAILED),
    }
}

/// The page as a PDF in a file without a name, which only its descriptor keeps.
async fn drawn(operation: &PrintOperation, settings: &gtk::PrintSettings, file: scratch::Page) -> Option<OwnedFd> {
    to_file(settings, file.path());
    operation.set_print_settings(settings);
    let (done, printed) = futures_channel::oneshot::channel();
    let done = Rc::new(Cell::new(Some(done)));
    let failed = done.clone();
    operation.connect_failed(move |_, _| drop(failed.take()));
    operation.connect_finished(move |_| {
        if let Some(done) = done.take() {
            let _ = done.send(());
        }
    });
    operation.print();
    printed.await.ok()?;
    std::fs::File::open(file.path()).ok().map(Into::into)
}

/// Has a print operation write a PDF to `path`.
pub(super) fn to_file(settings: &gtk::PrintSettings, path: &Path) {
    settings.set_printer(&glib::dgettext(Some("gtk40"), "Print to File"));
    settings.set(gtk::PRINT_SETTINGS_OUTPUT_FILE_FORMAT, Some("pdf"));
    settings.set(gtk::PRINT_SETTINGS_OUTPUT_URI, Some(&gio::File::for_path(path).uri()));
}

/// Asks the print portal and waits for its answer: `None` once the user cancelled or `DIALOG` is over.
async fn request(
    bus: &gio::DBusConnection,
    method: &str,
    files: Option<&gio::UnixFDList>,
    call: impl FnOnce(&VariantDict) -> Variant,
) -> Result<Option<VariantDict>, glib::Error> {
    let token = format!("tarn{}", uuid::Uuid::new_v4().simple());
    let name = bus.unique_name().unwrap_or_default().trim_start_matches(':').replace('.', "_");
    let path = format!("{OBJECT}/request/{name}/{token}");
    let mut answers = bus.receive_signal_parameters::<(u32, VariantDict)>(
        Some(PORTAL),
        Some("org.freedesktop.portal.Request"),
        Some("Response"),
        Some(&path),
        None,
        gio::DBusSignalFlags::NONE,
    );
    let options = VariantDict::new(None);
    options.insert("handle_token", token);
    options.insert("modal", true);
    bus.call_with_unix_fd_list_future(
        Some(PORTAL),
        OBJECT,
        "org.freedesktop.portal.Print",
        method,
        Some(&call(&options)),
        None,
        gio::DBusCallFlags::NONE,
        -1,
        files,
    )
    .await?;
    Ok(match glib::future_with_timeout(DIALOG, answers.next()).await {
        Ok(Some(Ok((0, chosen)))) => Some(chosen),
        Ok(_) => None,
        Err(_) => {
            let close = bus.call_future(Some(PORTAL), &path, "org.freedesktop.portal.Request", "Close", None, None, gio::DBusCallFlags::NONE, -1);
            close.await.ok();
            None
        }
    })
}
