// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use browser_core::cert_error::{CertDetails, CertError, CertPage, Problem};
use browser_core::https_page::HttpsPage;
use browser_core::shield_card::date;
use browser_core::site::{warning_heading, warning_reason, warning_source};
use nsh_core::prelude::*;
use shield::Category;
use tarn_nsh_shared::controls::{lit_secure_surface, secure_button, secure_ghost, warning_band, warning_head};

use super::{Ui, act};
use crate::browser::Browser;
use crate::icons;
use crate::theme::{Secure, TEXT, TEXT_SMALL, Theme};

/// The warning page, drawn by the shell in place of the web view; nothing of the site is loaded.
pub(super) fn page(ui: Ui) -> AnyElement {
    when(
        move || ui.snap.with(|s| s.blocked.is_some()) && ui.panel.get() == super::Panel::None && !ui.editing.get(),
        move || {
            let Some(blocked) = ui.snap.with(|s| s.blocked.clone()) else { return view().into_element() };
            let origin = url::Url::parse(&blocked.url).map(|u| browser_core::text::bounded_origin(&u.origin().ascii_serialization())).unwrap_or_default();
            let malware = blocked.category == Category::Malware;
            let color = if malware { Secure::danger() } else { Secure::warning() };
            let mut buttons = warning_band(true).child(secure_button("Go Back", move || act(ui, Browser::leave_blocked), true)).child(view().flex_1());
            if malware {
                buttons = buttons.child(secure_button("Visit Anyway", move || act(ui, Browser::visit_anyway), false));
            }
            let body = view()
                .p_6()
                .flex_col()
                .gap_3()
                .child(warning_head(icons::SHIELD, color, warning_heading(blocked.category).to_owned(), origin))
                .child(text(warning_reason(blocked.category, "computer")).text_color(Secure::muted()))
                .child(text(warning_source(blocked.category)).text_size(px(TEXT_SMALL)).text_color(Secure::faint()));
            let card = lit_secure_surface(Theme::radius_card(), (18., 48.)).w(px(520.)).flex_col().text_size(px(TEXT)).child(body).child(buttons);
            view().flex_col().flex_1().items_center().pt(px(96.)).px_4().child(card).into_element()
        },
    )
    .into_element()
}

/// The certificate error page, drawn by the shell in place of the web view; nothing of the site
/// loaded. Linux offers no way through (`docs/nsh-plan.md`, "Certificate exceptions").
pub(super) fn cert_page(ui: Ui) -> AnyElement {
    when(
        move || ui.snap.with(|s| s.cert.is_some()) && ui.panel.get() == super::Panel::None && !ui.editing.get(),
        move || {
            let Some(CertPage { error: cert, viewer, .. }) = ui.snap.with(|s| s.cert.clone()) else { return view().into_element() };
            let color = if cert.problem == Problem::Revoked { Secure::danger() } else { Secure::warning() };
            let actions = warning_band(true)
                .child(secure_button("Go Back", move || act(ui, Browser::leave_blocked), true))
                .child(view().flex_1())
                .child(secure_button(if viewer { "Hide Certificate" } else { "Show Certificate" }, move || act(ui, Browser::toggle_cert_viewer), false));
            let body = view()
                .p_6()
                .flex_col()
                .gap_3()
                .child(warning_head(icons::TRIANGLE_ALERT, color, cert.heading().to_owned(), cert.site()))
                .child(text(cert.reason("computer")).text_color(Secure::muted()))
                .children((cert.problem != Problem::Revoked).then(|| text(CertError::WARNING).text_size(px(TEXT_SMALL)).text_color(Secure::faint())))
                .children(viewer.then(|| cert_viewer(&cert)));
            let card = lit_secure_surface(Theme::radius_card(), (18., 48.)).w(px(560.)).flex_col().text_size(px(TEXT)).child(body).child(actions);
            scroll().flex_1().child(view().flex_col().items_center().pt(px(72.)).pb_6().px_4().child(card)).into_element()
        },
    )
    .into_element()
}

/// The page for a plain-HTTP load the site's Shield level kept from showing; no way to the
/// insecure address.
pub(super) fn https_page(ui: Ui) -> AnyElement {
    when(
        move || ui.snap.with(|s| s.https.is_some()) && ui.panel.get() == super::Panel::None && !ui.editing.get(),
        move || {
            let Some(page) = ui.snap.with(|s| s.https.clone()) else { return view().into_element() };
            let actions = warning_band(true)
                .child(secure_button(HttpsPage::GO_BACK, move || act(ui, Browser::leave_blocked), true))
                .child(view().flex_1())
                .child(secure_button(HttpsPage::TRY_HTTPS, move || act(ui, Browser::try_https), false));
            let body = view()
                .p_6()
                .flex_col()
                .gap_3()
                .child(warning_head(icons::SHIELD, Secure::warning(), HttpsPage::HEADING.to_owned(), page.site()))
                .child(text(page.reason()).text_color(Secure::muted()))
                .children(page.detail().map(|d| text(d).text_size(px(TEXT_SMALL)).text_color(Secure::faint())))
                .child(text(HttpsPage::SETTINGS_HINT).text_size(px(TEXT_SMALL)).text_color(Secure::faint()));
            let card = lit_secure_surface(Theme::radius_card(), (18., 48.)).w(px(520.)).flex_col().text_size(px(TEXT)).child(body).child(actions);
            view().flex_col().flex_1().items_center().pt(px(96.)).px_4().child(card).into_element()
        },
    )
    .into_element()
}

/// The server's certificates, leaf first.
fn cert_viewer(cert: &CertError) -> View {
    let row = |name: &'static str, value: String| {
        view().flex_row().gap_3().child(text(name).w(px(88.)).flex_shrink_0().text_color(Secure::faint())).child(text(value).flex_1().min_w(px(0.)))
    };
    let list = cert.details();
    let heading = match list.len() {
        0 => "The site sent no certificate Tarn could read.".to_owned(),
        1 => "Certificate".to_owned(),
        n => format!("Certificate chain ({n})"),
    };
    let entries = list.into_iter().enumerate().map(|(ix, d): (usize, CertDetails)| {
        let fingerprint = d.fingerprint.clone();
        view()
            .flex_col()
            .gap_1()
            .pt_3()
            .when(ix > 0, |v| v.border_t_1().border_color(Secure::hairline()))
            .text_size(px(TEXT_SMALL))
            .child(text(d.subject).text_size(px(TEXT)).font_weight(FontWeight::SEMIBOLD).truncate())
            .children(d.organization.map(|o| row("Organization", o)))
            .child(row("Issued by", d.issuer))
            .child(row("Valid", format!("{} to {}", date(d.not_before), date(d.not_after))))
            .children((!d.names.is_empty()).then(|| row("Names", d.names.join(", "))))
            .child(row("SHA-256", d.fingerprint))
            .child(view().flex_row().pt_1().child(secure_ghost("Copy SHA-256", move || drop(set_clipboard_text(fingerprint.clone())))))
    });
    view()
        .flex_col()
        .gap_3()
        .p_3()
        .rounded(px(Theme::radius_card() / 2.))
        .bg(Secure::control())
        .child(text(heading).font_weight(FontWeight::SEMIBOLD))
        .children(entries)
}
