// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use browser_core::toast::Tone;
use nsh_core::prelude::*;
use tarn_nsh_shared::controls::{group, list_row, pill, row_action, section_with};
use tarn_nsh_shared::icons as glyphs;
use tarn_nsh_shared::question::{self, CertActions};

use super::{Screen, Ui, framed, phone, small};
use crate::theme::{Paint, Secure, Theme};

const NOT_SECURE: &str = "Not secure — you trusted this site's certificate";

fn device(ui: Ui) -> &'static str {
    if ui.wide() { "device" } else { "phone" }
}

fn done(ui: Ui, act: impl FnOnce(&mut super::AppShell)) {
    ui.act_on_screen(|s| {
        act(s);
        Vec::new()
    })
}

/// A warning in place of the web view, drawn by the shell; nothing of the site loaded.
fn page<T: Clone + PartialEq + 'static>(
    ui: Ui,
    id: &'static str,
    shown: impl Fn(&super::AppShell) -> Option<T> + 'static,
    rows: impl Fn(T) -> Vec<AnyElement> + 'static,
) -> impl IntoElement {
    let shown = computed(move || ui.read(|s| shown(s)));
    dynamic(move || {
        let browsing = ui.screen.get() == Screen::Browse && !ui.editing.get();
        let shown = shown.get().filter(|_| browsing)?;
        let _redraw_on_theme_change = Theme::tokens();
        let card = untracked(|| phone::question(ui, true, rows(shown))).test_id(id);
        let ground = view().absolute().inset_0().z_index(2);
        let ground = if phone::on(ui) { ground } else { ground.paint(Theme::backdrop()) };
        let room = phone::placed(ui, card).min_h(move || px(ui.area.get().size.height.0));
        Some(ground.child(scroll().flex_1().child(room)))
    })
}

/// The certificate error page.
pub fn error_page(ui: Ui) -> impl IntoElement {
    let shown = |s: &super::AppShell| {
        let key = s.model.active?;
        Some((s.pages.get(&key)?.cert.clone()?, s.cert_may_continue(key)))
    };
    page(ui, "cert-error", shown, move |(page, may_continue)| {
        let copy = move |fingerprint: String| {
            drop(set_clipboard_text(fingerprint));
            tarn_nsh_shared::haptics::play(browser_core::haptics::Event::Copied);
            done(ui, |s| s.toast_as(Tone::Success, "SHA-256 copied".into()));
        };
        let actions = CertActions {
            go: move |step| done(ui, |s| s.set_cert_step(step)),
            back: move || ui.act_on_screen(|s| s.leave_cert_page()),
            copy,
            trust: Some(Box::new(move || trust(ui))),
        };
        question::certificate(&page, may_continue, device(ui), actions)
    })
}

/// The page for a plain-HTTP load the site's Shield level kept from showing; no way to the
/// insecure address.
pub fn https_page(ui: Ui) -> impl IntoElement {
    page(
        ui,
        "https-required",
        |s| s.pages.get(&s.model.active?)?.https.clone(),
        move |page| question::https(&page, move || ui.act_on_screen(|s| s.leave_cert_page()), move || ui.act_on_screen(|s| s.try_https())),
    )
}

/// The warning page a listed site's load shows.
pub fn warning_page(ui: Ui) -> impl IntoElement {
    page(
        ui,
        "site-warning",
        |s| s.pages.get(&s.model.active?)?.blocked.clone(),
        move |(url, category)| {
            question::blocked(&url, category, device(ui), move || ui.act_on_screen(|s| s.dismiss_error()), move || done(ui, |s| s.visit_anyway()))
        },
    )
}

/// "Trust Certificate": the device's owner confirms, then this exact certificate is kept for the
/// site in this profile and the page loads.
fn trust(ui: Ui) {
    let mut asked = None;
    ui.act_on_screen(|s| {
        asked = s.begin_cert_trust();
        Vec::new()
    });
    let Some((key, cert)) = asked else { return };
    let reason = cert.error.owner_reason();
    ui.root.run(|| {
        drop(spawn(async move {
            let confirmed = crate::platform::confirm_owner(reason).await;
            ui.act(|s| {
                s.end_cert_trust(key, &cert, confirmed);
                Vec::new()
            });
        }))
    });
}

/// Whether the active page shows as not secure for a certificate the user trusted.
pub fn excepted(ui: Ui) -> impl Fn() -> bool + Copy + 'static {
    move || ui.read(|s| s.active_cert_excepted())
}

/// Whether the address marks its page as not secure.
pub fn warned(ui: Ui) -> impl Fn() -> bool + Copy + 'static {
    move || ui.read(|s| s.page_not_secure())
}

/// The site popover's line for a page under a certificate exception, with Remove.
pub fn trusted(ui: Ui) -> impl IntoElement {
    let excepted = excepted(ui);
    dynamic(move || {
        excepted().then(|| {
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .test_id("cert-trusted")
                .child(view().text_color(Secure::warning).child(glyphs::icon(glyphs::TRIANGLE_ALERT, 14.)))
                .child(small(NOT_SECURE).flex_1().number_of_lines(0).text_color(Secure::warning))
                .child(pill("Remove", move || {
                    ui.act(|s| {
                        s.remove_active_cert_exception();
                        Vec::new()
                    })
                }))
        })
    })
}

/// Settings › Protection › Sites: every certificate the profile trusts, each with Remove.
pub fn settings(ui: Ui) -> impl IntoElement {
    dynamic(move || {
        let list = ui.read_data(|s| s.cert_exceptions());
        (!list.is_empty()).then(|| {
            let rows: Vec<AnyElement> = list
                .into_iter()
                .enumerate()
                .map(|(ix, e)| {
                    let site = browser_core::text::bounded_title(&if e.port == 443 { e.host.clone() } else { format!("{}:{}", e.host, e.port) });
                    let short = format!("SHA-256 {}…", e.fingerprint.get(..16).unwrap_or(&e.fingerprint).to_ascii_uppercase());
                    let remove = move || {
                        ui.act(|s| {
                            s.remove_cert_exception(&e.host, e.port);
                            Vec::new()
                        })
                    };
                    list_row(ix, site.clone(), short).child(row_action(glyphs::TRASH, format!("Remove the certificate of {site}"), remove)).into_element()
                })
                .collect();
            view()
                .gap_2()
                .child(section_with(
                    "Trusted Certificates",
                    "Certificates you trusted on a certificate error page. These sites show as not secure; one you remove shows the error page again.",
                ))
                .child(framed(group().child(rows)))
        })
    })
}
