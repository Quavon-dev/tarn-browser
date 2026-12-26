// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The card every question and warning of Tarn's is drawn on.

use browser_core::cert_error::{CertDetails, CertError, CertPage, Problem, Step};
use browser_core::extensions::install::access_title;
use browser_core::https_page::HttpsPage;
use browser_core::prompts::{self, Prompt, stable};
use browser_core::shield_card::date;
use browser_core::site::{warning_heading, warning_reason, warning_source};
use browser_core::text::{bounded_message, bounded_origin, bounded_title, bounded_url};
use nsh_base::{ButtonElement, Input, button, input};
use nsh_core::prelude::*;
use nsh_core::time::now;
use shield::Category;

use crate::controls::{Density, density, return_hint, secure_button, secure_ghost, tab_stop, tinted_tile};
use crate::icons;
use crate::theme::{SYSTEM_FONT, Secure, secure_lit, secure_raise};

pub const WIDTH: f32 = 356.;

fn sized(desktop: f32, touch: f32) -> f32 {
    if density() == Density::Touch { touch } else { desktop }
}

pub fn radius() -> f32 {
    sized(22., 32.)
}

fn line(content: impl Into<SharedString>, size: f32, color: Rgba) -> Text {
    text(content.into()).text_size(px(size)).line_height(px((size * 1.42).round())).font_family(SYSTEM_FONT).text_color(color)
}

fn head(glyph: &str, color: Rgba, title: impl Into<SharedString>, site: impl Into<SharedString>) -> AnyElement {
    let title = line(title, sized(16., 20.), Secure::text()).line_height(px(sized(20., 25.))).font_weight(FontWeight::SEMIBOLD);
    view()
        .flex_row()
        .items_center()
        .gap(px(14.))
        .child(tinted_tile(glyph, sized(46., 56.), color))
        .child(view().flex_1().min_w_0().gap(px(2.)).child(title).child(line(site, sized(13., 15.), Secure::muted())))
        .into_element()
}

fn words(content: impl Into<SharedString>) -> Text {
    line(content, sized(13., 16.), Secure::muted())
}

/// The page's own words: long ones scroll, so the origin and the answers stay in view.
fn message(content: String) -> AnyElement {
    scroll().max_h(px(sized(220., 200.))).child(words(content)).into_element()
}

fn note(content: impl Into<SharedString>) -> Text {
    line(content, sized(11.5, 13.5), Secure::muted())
}

fn answer(name: &str, press: impl Fn() + 'static, main: bool) -> ButtonElement {
    let height = sized(36., 50.);
    secure_button(name, press, main).shadow(Vec::new()).h(px(height)).px(px(10.)).rounded(px(height / 2.))
}

fn answers<const N: usize>(buttons: [ButtonElement; N]) -> AnyElement {
    view().flex_row().gap(px(8.)).children(buttons.map(|b| b.flex_1().min_w_0())).into_element()
}

/// "This Time | Always", on the fixed palette.
fn lasts(always: Signal<bool>) -> AnyElement {
    let half = |name: &'static str, on: bool| {
        tab_stop(button().accessibility_label(name).selected(move || always.get() == on).on_press(move || always.set(on)))
            .flex_1()
            .h(px(sized(28., 42.)))
            .items_center()
            .justify_center()
            .rounded(px(sized(8., 11.)))
            .bg(move || if always.get() == on { Secure::surface().alpha(1.) } else { Secure::surface().alpha(0.) })
            .style_when(move || always.get() == on, |s| s.shadow(secure_raise()))
            .child(line(name, sized(12., 15.5), Secure::text()).font_weight(FontWeight::MEDIUM))
    };
    let track = view().flex_row().p(px(3.)).rounded(px(sized(11., 14.))).bg(Secure::control());
    track.child(half("This Time", false)).child(half("Always", true)).into_element()
}

fn field(value: Signal<String>, name: &'static str) -> Input {
    input()
        .value(move || value.get())
        .on_change(move |v: &str| value.set(v.to_owned()))
        .placeholder(name)
        .placeholder_color(Secure::faint)
        .label(name)
        .test_id(name)
        .h(px(sized(32., 50.)))
        .px(px(sized(10., 14.)))
        .rounded(px(sized(10., 14.)))
        .bg(Secure::control())
        .border_1()
        .border_color(Secure::hairline)
        .focus(|s| s.border_color(Secure::accent()))
        .text_size(px(sized(13., 17.)))
        .text_color(Secure::text)
        .auto_capitalize(AutoCapitalize::None)
}

/// The opaque card; `rows_in` puts the same rows on a surface the client brings.
pub fn card(rows: Vec<AnyElement>) -> View {
    rows_in(view().rounded(px(radius())).bg(Secure::surface()).shadow(secure_lit((6., 24.))), rows)
}

pub fn rows_in(shape: View, rows: Vec<AnyElement>) -> View {
    let rows = view().p(px(sized(18., 20.))).gap(px(sized(14., 16.))).children(rows);
    shape
        .flex_col()
        .flex_shrink(1.)
        .min_h(px(0.))
        .text_color(Secure::text())
        .font_family(SYSTEM_FONT)
        .role(AccessibilityRole::Alert)
        .child(scroll().flex_shrink(1.).min_h(px(0.)).keyboard_taps(KeyboardTaps::Handled).child(rows))
}

/// What is typed into a question's fields, and how long its answer holds.
#[derive(Clone, Copy)]
pub struct Answers {
    text: Signal<String>,
    user: Signal<String>,
    password: Signal<String>,
    always: Signal<bool>,
}

#[derive(Default)]
pub struct Reply {
    pub accept: bool,
    pub remember: bool,
    pub text: String,
    pub user: String,
    pub password: String,
}

impl Default for Answers {
    fn default() -> Self {
        Answers { text: signal(String::new()), user: signal(String::new()), password: signal(String::new()), always: signal(false) }
    }
}

impl Answers {
    /// Empty for the next question, or with the answer its page suggests.
    pub fn start(self, prompt: Option<&Prompt>) {
        drop(self.take(false));
        self.text.set(prompt.and_then(|p| p.default.clone()).unwrap_or_default());
    }

    pub fn take(self, accept: bool) -> Reply {
        let taken = |s: Signal<String>| {
            let typed = s.get_untracked();
            s.set(String::new());
            typed
        };
        let remember = self.always.get_untracked();
        self.always.set(false);
        Reply { accept, remember, text: taken(self.text), user: taken(self.user), password: taken(self.password) }
    }
}

/// A page's question. An answer that lets the site do more waits out the click guard, so what made
/// the card appear cannot time a click to land on it.
pub fn prompt(
    prompt: &Prompt,
    typed: Answers,
    remembers: bool,
    reply: impl Fn(Reply) + Copy + 'static,
    silence: Option<impl Fn() + 'static>,
) -> Vec<AnyElement> {
    let (kind, since) = (prompt.kind.as_str(), now());
    let guarded = prompt.is_permission() || matches!(kind, "resend form" | "extension");
    let press = move |accept: bool| {
        move || {
            if !guarded || !(accept || typed.always.get_untracked()) || stable(since, now()) {
                reply(typed.take(accept));
            }
        }
    };
    let glyph = match kind {
        "alert" | "confirm" | "text" => icons::INFO,
        _ => icons::glyph(browser_core::glyphs::glyph(kind)),
    };
    let color = if kind == "resend form" { Secure::warning() } else { Secure::accent_text() };
    let said = prompt.message.as_deref().map(bounded_message).filter(|m| !m.is_empty());
    let (title, detail) = match kind {
        "extension" => {
            let (name, badge) = (said.unwrap_or_default(), prompt.realm.clone().unwrap_or_default());
            (access_title(&name, &badge), Some(words("\u{201C}This Time\u{201D} lasts an hour or until you close this tab.").into_element()))
        }
        _ => (prompts::title(kind).to_owned(), said.map(message).or_else(|| prompts::meaning(kind).map(|m| words(m).into_element()))),
    };
    let mut rows = vec![head(glyph, color, title, prompts::asker(&prompt.origin, prompt.top_origin.as_deref()))];
    if kind == "credentials" {
        rows.extend(
            prompt
                .realm
                .as_deref()
                .map(bounded_title)
                .filter(|r| !r.is_empty())
                .map(|r| words(format!("The site calls this \u{201C}{r}\u{201D}.")).into_element()),
        );
        let warning = "This connection is not secure: the password would be sent unencrypted.";
        rows.extend(prompt.insecure.then(|| words(warning).text_color(Secure::warning()).into_element()));
    }
    rows.extend(detail);
    match kind {
        "text" => {
            rows.push(field(typed.text, "Answer").on_submit(move |_: &str| press(true)()).into_element());
        }
        "credentials" => {
            let password = field(typed.password, "Password").masked(true).on_submit(move |_: &str| press(true)());
            rows.push(view().gap(px(8.)).child(field(typed.user, "User name")).child(password).into_element());
        }
        _ if remembers => rows.push(lasts(typed.always)),
        _ => {}
    }
    let hint = || prompts::return_answers(kind).then(return_hint).flatten();
    let cancel = |main: bool| answer("Cancel", press(false), main);
    rows.push(match kind {
        "alert" => answers([answer("OK", press(true), true).child(hint())]),
        "credentials" => answers([cancel(false), answer("Sign In", press(true), true)]),
        "resend form" => answers([answer("Send Again", press(true), false), cancel(true)]),
        _ if guarded => answers([answer("Don\u{2019}t Allow", press(false), false), answer("Allow", press(true), true)]),
        _ => answers([cancel(false), answer("OK", press(true), true).child(hint())]),
    });
    rows.extend(silence.filter(|_| kind != "resend form").map(|silence| {
        let aside = tab_stop(button().accessibility_label("Block requests from this page").on_press(silence));
        aside.items_center().hover(|s| s.opacity(0.7)).child(note("Block requests from this page")).into_element()
    }));
    rows
}

/// A page, or the address field (no `origin`), asks to open another app. Open waits out the click guard.
pub fn external(origin: Option<&str>, url: &str, reply: impl Fn(bool) + Clone + 'static) -> Vec<AnyElement> {
    let (cancel, since) = (reply.clone(), now());
    let open = move || {
        if stable(since, now()) {
            reply(true);
        }
    };
    vec![
        head(icons::glyph(browser_core::glyphs::glyph("external")), Secure::accent_text(), prompts::title("external"), prompts::app_asker(origin)),
        words(bounded_url(url)).into_element(),
        answers([answer("Cancel", move || cancel(false), false), answer("Open", open, true)]),
    ]
}

/// A listed site's load; `computer` names the device in the reason.
pub fn blocked(url: &str, category: Category, computer: &str, back: impl Fn() + 'static, visit: impl Fn() + 'static) -> Vec<AnyElement> {
    let origin = url::Url::parse(url).map(|u| bounded_origin(&u.origin().ascii_serialization())).unwrap_or_default();
    let malware = category == Category::Malware;
    let color = if malware { Secure::danger() } else { Secure::warning() };
    let back = answer("Go Back", back, true);
    vec![
        head(icons::TRIANGLE_ALERT, color, warning_heading(category), origin),
        words(warning_reason(category, computer)).into_element(),
        note(warning_source(category)).into_element(),
        if malware { answers([answer("Visit Anyway", visit, false), back]) } else { answers([back]) },
    ]
}

/// A plain-HTTP load the site's Shield level kept from showing; no way to the insecure address.
pub fn https(page: &HttpsPage, back: impl Fn() + 'static, secure: impl Fn() + 'static) -> Vec<AnyElement> {
    let mut rows = vec![head(icons::SHIELD, Secure::warning(), HttpsPage::HEADING, page.site()), words(page.reason()).into_element()];
    rows.extend(page.detail().map(|d| note(d).into_element()));
    rows.push(note(HttpsPage::SETTINGS_HINT).into_element());
    rows.push(answers([answer(HttpsPage::GO_BACK, back, false), answer(HttpsPage::TRY_HTTPS, secure, true)]));
    rows
}

/// What the buttons of a certificate error do; `trust` is `None` where the client has no way through.
pub struct CertActions<G, B, C> {
    pub go: G,
    pub back: B,
    pub copy: C,
    pub trust: Option<Box<dyn Fn()>>,
}

pub fn certificate<G: Fn(Step) + Copy + 'static, B: Fn() + 'static, C: Fn(String) + Copy + 'static>(
    page: &CertPage,
    may_continue: bool,
    computer: &str,
    actions: CertActions<G, B, C>,
) -> Vec<AnyElement> {
    let (cert, go) = (&page.error, actions.go);
    let trust = actions.trust.filter(|_| may_continue);
    let step = page.shown(trust.is_some());
    let color = if cert.problem == Problem::Revoked { Secure::danger() } else { Secure::warning() };
    if let Some(trust) = trust.filter(|_| step == Step::Confirm) {
        return vec![
            head(icons::KEY_ROUND, color, format!("Trust the certificate of {}?", cert.site()), "In this profile only"),
            words(cert.confirm_message()).into_element(),
            note("Tarn then asks for your device passcode, Face ID or fingerprint.").into_element(),
            answers([answer("Trust Certificate", trust, false), answer("Cancel", move || go(Step::Details), true)]),
        ];
    }
    let open = step == Step::Details;
    let (details, next) = if open { ("Hide Details", Step::Summary) } else { ("Details", Step::Details) };
    let mut rows = vec![head(icons::TRIANGLE_ALERT, color, cert.heading(), cert.site()), words(cert.reason(computer)).into_element()];
    rows.extend((cert.problem != Problem::Revoked).then(|| words(CertError::WARNING).into_element()));
    rows.push(answers([answer(details, move || go(next), false), answer("Go Back", actions.back, true)]));
    if open {
        rows.push(chain(cert, actions.copy));
        rows.extend(may_continue.then(|| answer(&cert.continue_label(), move || go(Step::Confirm), false).into_element()));
    }
    rows
}

/// The server's certificates, leaf first.
fn chain(cert: &CertError, copy: impl Fn(String) + Copy + 'static) -> AnyElement {
    let list = cert.details();
    let title = match list.len() {
        0 => "The site sent no certificate Tarn could read.".to_owned(),
        1 => "Certificate".to_owned(),
        n => format!("Certificate chain ({n})"),
    };
    let row = |name: &'static str, value: String| {
        view().flex_row().gap_3().child(note(name).w(px(84.)).flex_none()).child(note(value).flex_1().min_w_0().text_color(Secure::text()))
    };
    let entries = list.into_iter().enumerate().map(|(ix, d): (usize, CertDetails)| {
        let fingerprint = d.fingerprint.clone();
        view()
            .gap_1()
            .when(ix > 0, |v| v.pt_3().border_t_1().border_color(Secure::hairline()))
            .child(words(d.subject).font_weight(FontWeight::SEMIBOLD).text_color(Secure::text()).number_of_lines(2))
            .children(d.organization.map(|o| row("Organization", o)))
            .child(row("Issued by", d.issuer))
            .child(row("Valid", format!("{} to {}", date(d.not_before), date(d.not_after))))
            .children((!d.names.is_empty()).then(|| row("Names", d.names.join(", "))))
            .child(row("SHA-256", d.fingerprint))
            .child(view().flex_row().child(secure_ghost("Copy SHA-256", move || copy(fingerprint.clone())).ml(px(-12.))))
    });
    let heading = words(title).font_weight(FontWeight::SEMIBOLD).text_color(Secure::text());
    view().gap_3().p(px(14.)).rounded(px(16.)).bg(Secure::control()).child(heading).children(entries.collect::<Vec<_>>()).into_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_peeks_answers_leave_the_tabs_prompt_alone() {
        let runtime = nsh_core::element::Runtime::default();
        let _entered = runtime.enter();
        let (tab, peek) = (Answers::default(), Answers::default());
        tab.user.set("me".to_owned());
        peek.text.set("peeked".to_owned());
        peek.always.set(true);
        let reply = peek.take(true);
        assert_eq!((reply.text.as_str(), reply.accept, reply.remember), ("peeked", true, true));
        assert!(!peek.take(true).remember, "the next question starts with This Time");
        assert_eq!(tab.take(true).user, "me", "answering the peek keeps what the tab's prompt has typed");
    }
}
