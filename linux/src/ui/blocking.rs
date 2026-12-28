// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use nsh_core::prelude::*;
use tarn_nsh_shared::question::{self, CertActions};

use super::{Ui, act, beside_address};
use crate::browser::Browser;
use crate::snapshot::Snapshot;

fn warning<T: Clone + PartialEq + 'static>(
    ui: Ui,
    shown: impl Fn(&Snapshot) -> Option<T> + 'static,
    rows: impl Fn(T) -> Vec<AnyElement> + 'static,
) -> AnyElement {
    let shown = computed(move || ui.snap.with(|s| shown(s)));
    dynamic(move || {
        let shown = shown.get().filter(|_| ui.panel.get() == super::Panel::None && !ui.editing.get())?;
        Some(scroll().flex_1().child(beside_address(ui, question::card(rows(shown))).p_2()))
    })
}

fn back(ui: Ui) {
    act(ui, Browser::leave_blocked);
}

/// The warning page, drawn by the shell in place of the web view; nothing of the site is loaded.
pub(super) fn page(ui: Ui) -> AnyElement {
    warning(ui, |s| s.blocked.clone(), move |b| question::blocked(&b.url, b.category, "computer", move || back(ui), move || act(ui, Browser::visit_anyway)))
}

/// The certificate error page, drawn by the shell in place of the web view; nothing of the site
/// loaded. Linux offers no way through (`docs/nsh-plan.md`, "Certificate exceptions").
pub(super) fn cert_page(ui: Ui) -> AnyElement {
    warning(
        ui,
        |s| s.cert.clone(),
        move |page| {
            let go = move |step| act(ui, |b| b.set_cert_step(step));
            question::certificate(&page, false, "computer", CertActions { go, back: move || back(ui), copy: |sha| drop(set_clipboard_text(sha)), trust: None })
        },
    )
}

/// The page for a plain-HTTP load the site's Shield level kept from showing; no way to the
/// insecure address.
pub(super) fn https_page(ui: Ui) -> AnyElement {
    warning(ui, |s| s.https.clone(), move |page| question::https(&page, move || back(ui), move || act(ui, Browser::try_https)))
}
