// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Draws what stands between a page and the user (`state::safety`): questions, notices, the pages
//! shown in place of a stopped load, and the site card under the lock. All of it is the shell's own
//! surface, opaque but for the site card and the slim notices, names the site it is about, and has a
//! way out.

use browser_core::cert_error::{CertError, CertPage, Problem, Step};
use browser_core::command::Connection;
use browser_core::https_page::HttpsPage;
use browser_core::permissions::DECISIONS;
use browser_core::shield_card::{site_level_line, stopped_chip};
use browser_core::site::{POPUP_RULES, popup_origin, site_host};
use browser_core::tabs::TabKey;
use browser_core::text::{bounded_site, bounded_title, bounded_url};
use engine::nav_policy::PopupRule;
use engine::{Prompt, PromptKind};
use rune::{Align, Cx, El, Key, KeyEvent, ScrollSpec, Side, Spring, SpringPair, Transition, Tx, col, el, row, spacer, text, text_input};
use shield::{Category, ShieldLevel};
use url::Url;

use crate::design::{Palette, motion, radius, size, space, text as type_};
use crate::icons::glyph;
use crate::keys::Command;
use crate::state::State;
use crate::state::safety::{Offer, Slim, Stopped, kind_name};
use crate::themes::SiteLook;
use crate::tip::{self, Tip};

const COMPUTER: &str = if cfg!(target_os = "macos") { "Mac" } else { "computer" };
const PROMPT_W: f32 = 440.0;
const EXTENSION_W: f32 = 500.0;
const NOTICE_W: f32 = 640.0;
const MAX_MESSAGE: usize = 600;
const STRONG: rune::TextStyle = rune::TextStyle::new(13.0, 600.0);
const CODE: rune::TextStyle = rune::TextStyle::new(12.0, 400.0).lh(18.0).family(rune::Family::Mono);
const TITLE: rune::TextStyle = rune::TextStyle::new(24.0, 600.0);
const HANGS: &str = "This page is not responding. Reloading loses what you typed in it.";

#[derive(Clone, Copy, PartialEq)]
pub enum Look {
    Main,
    Plain,
    Quiet,
    Danger,
}

/// A button; `waiting` fades one that takes no click yet (`State::guarded`).
pub fn action(key: &str, label: &str, look: Look, waiting: bool, p: &Palette, act: impl Fn(&mut State, &mut Tx) + 'static) -> El {
    let ink = match look {
        Look::Main => p.card,
        Look::Plain => p.ink,
        Look::Quiet => p.ink_muted,
        Look::Danger => p.danger,
    };
    let b = row()
        .key(key.to_owned())
        .role("button")
        .label(label.to_owned())
        .focusable(true)
        .h(size::BUTTON)
        .px(space::S5)
        .radius(radius::CONTROL)
        .center()
        .opacity(if waiting { 0.5 } else { 1.0 })
        .aria_disabled(waiting)
        .description_static(if waiting { browser_core::prompts::WAITS_NOTE } else { "" })
        .on_press(move |s: &mut State, tx: &mut Tx| {
            act(s, tx);
            tx.animated();
        })
        .child(text(label.to_owned()).font(type_::BODY).color(ink));
    match look {
        Look::Main => b.fill(p.ink),
        Look::Quiet => b.hover_fill(p.hover).press_fill(p.press),
        Look::Plain | Look::Danger => b.fill(p.hover).hover_fill(p.press),
    }
}

/// What floats over the page of the active tab, and what replaces it.
pub fn layers(s: &State) -> Vec<El> {
    let Some(t) = s.tab_safety() else { return Vec::new() };
    let p = &s.secure_palette();
    let mut out = Vec::new();
    if let Some(stopped) = &t.stopped {
        let top = stopped_head(stopped, p);
        let card = match stopped {
            Stopped::Listed { category, .. } => listed(top, *category, s.guarded(), p),
            Stopped::Https(page) => https(top, page, p),
            Stopped::Cert(page) => certificate(s, top, page, p),
        };
        out.push(stopped_ground(s, card).key("stopped-page").role("alertdialog").focusable(true).scroll(ScrollSpec::default()));
    }
    let mut stack = col()
        .key("page-asks")
        .pin(Some(0.0), Some(crate::views::below_buttons(s, space::S5, NOTICE_W)), Some(0.0), None)
        .items_center()
        .px(space::S5)
        .gap(space::S4);
    let asks = [
        s.page_hangs().then(|| hangs(s)),
        (t.notice.is_some() && !s.covered_by_page() && !s.says_refused()).then(|| notice(s)).flatten(),
        external(s),
        s.front_prompt().map(|q| prompt(s, q, p)),
    ];
    if asks.iter().any(Option::is_some) {
        // The last notice leaves with the stack, whose fade would show its glass without its blur.
        if Slim::ALL.into_iter().any(|slim| s.slim_shows(slim) && s.slim_stands(slim, rune::memo::layout(slim.key()))) {
            stack = stack.transition(Transition::none());
        }
        stack = stack.children(asks.into_iter().flatten());
        out.push(stack);
    }
    out
}

/// What a split's pane that is not in use says of its stopped page. The page itself, with its
/// buttons and their wait, is the pane in use's.
pub fn stopped_beside(s: &State, key: TabKey) -> Option<El> {
    let stopped = s.live.get(&key)?.safety.stopped.as_ref()?;
    Some(stopped_ground(s, stopped_head(stopped, &s.secure_palette())).key("stopped-beside").role("status"))
}

fn stopped_ground(s: &State, card: El) -> El {
    let above = s.size().map_or(96.0, |[_, h]| (h * 0.22).max(72.0));
    let card = card.w_full().max_w(520.0).px(space::S7).pt(above).pb(space::S7);
    col().absolute(0.0, 0.0).w_full().h_full().fill(s.secure_ground()).items_center().child(card)
}

fn stopped_head(stopped: &Stopped, p: &Palette) -> El {
    match stopped {
        Stopped::Listed { url, category } => {
            let colour = if *category == Category::Malware { p.danger } else { p.ink_muted };
            head("shield", colour, browser_core::site::warning_heading(*category), bounded_site(&url.origin().ascii_serialization()), p)
        }
        Stopped::Https(page) => head("lock", p.ink_muted, HttpsPage::HEADING, page.site(), p),
        Stopped::Cert(page) => head("triangle-alert", p.danger, page.error.heading(), page.error.site(), p),
    }
}

fn float(key: &str, p: &Palette) -> El {
    col()
        .key(key.to_owned())
        .w_full()
        .max_w(PROMPT_W)
        .radius(radius::float())
        .fill(p.float)
        .border(1.0, p.card_edge)
        .shadow(10.0, 32.0, p.shadow)
        .transition(crate::menus::pop(Side::Bottom, Align::Center))
}

/// A one-line message under the toolbar: its words, its choices and a cross that is its No.
fn bar(s: &State, slim: Slim, look: &SiteLook, icon: &'static str, message: String, choices: Vec<El>, close: El) -> El {
    let p = &look.p;
    if !look.glass {
        s.slim(slim).stands.set(None);
    }
    let stands = s.slim_stands(slim, rune::memo::layout(slim.key()));
    let pops = crate::menus::pop(Side::Bottom, Align::Center);
    // What leaves is drawn on as it was, and its glass would lose its blur on the way.
    let pops = if stands { Transition::asymmetric(pops, Transition::none()).springs(SpringPair::new(motion::POP_IN, Spring::NONE)) } else { pops };
    s.surface(col().key(slim.key()).w_full(), look, stands)
        .on_layout_tx(move |s: &mut State, rect, tx: &mut Tx| s.slim_moved(slim, rect, tx))
        .transition(pops)
        .max_w(NOTICE_W)
        .label(message.clone())
        .child(
            row()
                .min_h(44.0)
                .pl(space::S6)
                .pr(space::S4)
                .py(space::S3)
                .gap(space::S3)
                .center_y()
                .child(glyph(icon, 15.0, p.ink_muted))
                .child(text(message).font(type_::BODY).color(p.ink).wrap().grow(1.0).shrink().min_w(0.0))
                .children(choices)
                .child(close),
        )
}

fn cross(key: &str, label: &'static str, p: &Palette, act: fn(&mut State)) -> El {
    crate::views::button(key, "close", label, p).on_press(move |s: &mut State, tx: &mut Tx| {
        act(s);
        tx.animated();
    })
}

fn notice(s: &State) -> Option<El> {
    let n = s.tab_safety()?.notice.as_ref()?;
    let look = &s.slim_look(Slim::Popup);
    let waiting = s.guarded();
    let mut choices = Vec::new();
    if let Some(offer) = &n.offer {
        let label = match offer {
            Offer::Open(_) | Offer::Link(_) => "Open Anyway",
            Offer::Popup { .. } => "Open",
            Offer::WebKit(_) => "Open in WebKit",
            Offer::Translate(..) => "Translate",
            Offer::ShowOriginal => "Show Original",
            Offer::Filter => "Turn On",
        };
        if matches!(offer, Offer::Popup { origin: Some(_), .. }) {
            let always = action("notice-always", "Always Allow", Look::Quiet, waiting, &look.plate, |s, _| s.take_offer(true));
            choices.push(always.label("Always Allow for This Site").tip("Always allow pop-ups of this site", None));
        }
        choices.push(action("notice-open", label, Look::Plain, waiting, &look.button, |s, _| s.take_offer(false)));
    }
    let close = cross("notice-dismiss", "Dismiss", &look.plate, State::dismiss_notice);
    Some(bar(s, Slim::Popup, look, "shield", bounded_title(&n.text), choices, close).role("status"))
}

fn hangs(s: &State) -> El {
    let look = &s.slim_look(Slim::Hangs);
    let reload = action("hang-reload", "Reload", Look::Plain, s.guarded(), &look.button, |s, _| s.reload_hung());
    let wait = cross("hang-wait", "Wait", &look.plate, State::wait_for_page);
    bar(s, Slim::Hangs, look, "triangle-alert", HANGS.to_owned(), vec![reload], wait).role("status")
}

fn external(s: &State) -> Option<El> {
    let e = s.tab_safety()?.external.as_ref()?;
    let look = &s.slim_look(Slim::External);
    let url = bounded_url(e.url.as_str());
    let ask = match &e.origin {
        Some(origin) => format!("{} wants to open “{url}” in another app", bounded_site(origin)),
        None => format!("Open “{url}” in another app?"),
    };
    let open = action("external-open", "Open", Look::Plain, s.guarded(), &look.button, |s, _| s.resolve_external(true));
    let cancel = cross("external-cancel", "Cancel", &look.plate, |s| s.resolve_external(false));
    Some(bar(s, Slim::External, look, "external-link", ask, vec![open], cancel).role("alertdialog"))
}

/// The message a page wrote, without characters that could disguise it, bounded.
fn page_text(raw: &str) -> String {
    let mut out: String = raw.chars().filter(|c| *c == '\n' || (!c.is_control() && !store::is_invisible(*c))).take(MAX_MESSAGE).collect();
    if raw.chars().count() > MAX_MESSAGE {
        out.push('…');
    }
    out
}

fn field(edit: &rune::TextEdit, key: &'static str, label: &'static str, p: &Palette, of: fn(&mut State) -> &mut rune::TextEdit) -> El {
    let input = text_input(edit, type_::BODY.lh(18.0))
        .key(key)
        .label(label)
        .single_line()
        .grow(1.0)
        .min_w(0.0)
        .color(p.ink)
        .caret_color(p.accent)
        .placeholder(label, p.ink_faint)
        .on_edit(of)
        .on_input_key(|s: &mut State, ev: &KeyEvent, _: &mut Tx| {
            let escape = ev.key == Key::Escape;
            if escape {
                s.answer_prompt(false, false);
            }
            escape
        })
        .on_submit(move |s: &mut State, tx: &mut Tx| {
            if key == "prompt-user" {
                tx.focus("prompt-password", false);
            } else if !tx.key_repeat() {
                s.answer_prompt(true, false);
            }
        });
    let input = if key == "prompt-password" { input.secure() } else { input };
    row().h(32.0).px(space::S4).radius(radius::CONTROL).fill(p.hover).border(1.0, p.line).center_y().child(input)
}

/// A page's question. Esc says no; Return says yes only to an alert or a confirm, whose answer
/// gives the page nothing it could time a key press for.
fn prompt(s: &State, q: &Prompt, p: &Palette) -> El {
    let site = match &q.top_origin {
        Some(top) => format!("{} (embedded in {})", bounded_site(&q.origin), bounded_site(top)),
        None => bounded_site(&q.origin),
    };
    let kind = kind_name(&q.kind);
    let ask = match &q.kind {
        PromptKind::Alert | PromptKind::Confirm | PromptKind::Text { .. } => format!("{site} says"),
        PromptKind::Camera => format!("{site} wants to use your camera"),
        PromptKind::Microphone => format!("{site} wants to use your microphone"),
        PromptKind::CameraAndMicrophone => format!("{site} wants to use your camera and microphone"),
        PromptKind::Location => format!("{site} wants to know where you are"),
        PromptKind::Credentials { realm, .. } if realm.is_empty() => format!("{site} asks you to sign in"),
        PromptKind::Credentials { realm, .. } => format!("{site} asks you to sign in ({})", bounded_title(realm)),
        PromptKind::ClientCertificate { .. } => format!("{site} asks for a certificate to identify you"),
        PromptKind::ExtensionAccess { extension, .. } => format!("The extension “{}” wants to read and change {site}", bounded_title(extension)),
        PromptKind::MaliciousDownload { file } => format!("Keep “{}” from {site}?", bounded_title(file)),
        PromptKind::ResendForm => format!("Send your form to {site} again?"),
    };
    let wrong = matches!(q.kind, PromptKind::Credentials { failed: true, .. });
    let (detail, ink) = match q.message.is_empty() {
        true if wrong => (Some(browser_core::prompts::WRONG_SIGN_IN.to_owned()), p.danger),
        true => (browser_core::prompts::meaning(kind).map(str::to_owned), p.ink_muted),
        false => (Some(page_text(&q.message)), p.ink),
    };
    let icon = match &q.kind {
        PromptKind::Camera | PromptKind::CameraAndMicrophone => "camera",
        PromptKind::Microphone => "mic",
        PromptKind::Location => "map-pin",
        PromptKind::Credentials { .. } | PromptKind::ClientCertificate { .. } => "key-round",
        PromptKind::MaliciousDownload { .. } | PromptKind::ResendForm => "triangle-alert",
        _ => "globe",
    };
    let warns = matches!(q.kind, PromptKind::MaliciousDownload { .. } | PromptKind::ResendForm);
    let mut words = col().grow(1.0).shrink().min_w(0.0).gap(space::S2).child(text(ask.clone()).font(STRONG).color(p.ink).wrap());
    if let Some(detail) = detail {
        words = words.child(col().max_h(180.0).scroll(ScrollSpec::default()).child(text(detail).font(type_::BODY).color(ink).wrap()));
    }
    let mut card = float("prompt", p)
        .role("alertdialog")
        .label(ask)
        .max_w(if matches!(q.kind, PromptKind::ExtensionAccess { .. }) { EXTENSION_W } else { PROMPT_W })
        .focusable(true)
        .padding(space::S6)
        .gap(space::S5)
        .on_key(|s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
            let simple = s.front_prompt().is_some_and(|q| matches!(q.kind, PromptKind::Alert | PromptKind::Confirm));
            match ev.key {
                Key::Escape => s.answer_prompt(false, false),
                Key::Enter if simple && ev.mods == rune::Mods::default() && !tx.key_repeat() => s.answer_prompt(true, false),
                _ => return false,
            }
            tx.animated();
            true
        })
        .child(row().gap(space::S5).items_start().child(glyph(icon, 20.0, if warns { p.danger } else { p.accent })).child(words));
    match &q.kind {
        PromptKind::Text { .. } => card = card.child(field(&s.safety.text, "prompt-text", "Answer", p, |s| &mut s.safety.text)),
        PromptKind::Credentials { .. } => {
            if q.insecure {
                card = card.child(text("This connection is not secure: the password would be sent unencrypted.").font(type_::LABEL).color(p.danger).wrap());
            }
            card = card.child(field(&s.safety.user, "prompt-user", "Name", p, |s| &mut s.safety.user)).child(field(
                &s.safety.password,
                "prompt-password",
                "Password",
                p,
                |s| &mut s.safety.password,
            ));
        }
        PromptKind::ClientCertificate { names } => {
            let mut list = col().max_h(200.0).gap(space::S2).scroll(ScrollSpec::default());
            for (i, name) in names.iter().enumerate() {
                list = list
                    .child(action(&format!("certificate-{i}"), &bounded_title(name), Look::Plain, s.prompt_guarded(), p, move |s, _| s.choose_certificate(i)));
            }
            card = card.child(list);
        }
        _ => {}
    }
    card.child(prompt_buttons(s, q, p))
}

fn prompt_buttons(s: &State, q: &Prompt, p: &Palette) -> El {
    let waiting = s.prompt_guarded();
    let yes = |label: &str, look| action("prompt-yes", label, look, waiting, p, |s, _| s.answer_prompt(true, false));
    let no = |label: &str, look| action("prompt-no", label, look, false, p, |s, _| s.answer_prompt(false, false));
    let mut buttons = row().flex_wrap().justify_end().gap(space::S2).center_y();
    // A warning about one download or form says nothing about the page's other questions.
    if s.asks_again() && !matches!(q.kind, PromptKind::MaliciousDownload { .. } | PromptKind::ResendForm) {
        buttons = buttons.child(action("prompt-silence", "Stop Asking", Look::Quiet, false, p, |s, _| s.silence_page()));
    }
    buttons = buttons.child(spacer());
    match &q.kind {
        k if k.is_permission() => {
            if matches!(k, PromptKind::ExtensionAccess { .. }) {
                buttons = buttons.child(action("prompt-never", "Never", Look::Quiet, false, p, |s, _| s.answer_prompt(false, true)));
            }
            buttons = buttons.child(no("Deny", Look::Quiet));
            if s.may_remember() {
                buttons = buttons.child(action("prompt-always", "Always Allow", Look::Plain, waiting, p, |s, _| s.answer_prompt(true, true)));
            }
            buttons.child(yes("Allow Once", Look::Main))
        }
        PromptKind::Alert => buttons.child(yes("OK", Look::Main)),
        PromptKind::MaliciousDownload { .. } => buttons.child(yes("Keep Anyway", Look::Danger)).child(no("Cancel Download", Look::Main)),
        PromptKind::ResendForm => buttons.child(yes("Send Again", Look::Danger)).child(no("Cancel", Look::Main)),
        PromptKind::ClientCertificate { .. } => buttons.child(no("Cancel", Look::Plain)),
        PromptKind::Credentials { .. } => buttons.child(no("Cancel", Look::Quiet)).child(yes("Sign In", Look::Main)),
        _ => buttons.child(no("Cancel", Look::Quiet)).child(yes("OK", Look::Main)),
    }
}

pub fn head(icon: &'static str, colour: rune::Color, heading: &str, site: String, p: &Palette) -> El {
    col()
        .items_center()
        .gap(space::S3)
        .child(glyph(icon, 48.0, colour))
        .child(text(heading.to_owned()).font(TITLE).color(p.ink).wrap().align(Align::Center).mt(space::S5))
        .children((!site.is_empty()).then(|| text(site).font(STRONG).color(p.ink_muted).truncate()))
}

pub fn body(message: String, p: &Palette) -> El {
    text(message).font(type_::BODY.lh(19.0)).color(p.ink_muted).wrap()
}

pub fn small(message: impl Into<String>, p: &Palette) -> El {
    text(message.into()).font(type_::LABEL.lh(17.0)).color(p.ink_faint).wrap()
}

/// What the user can do about a warning, in the middle under its words.
fn ways(p: &Palette) -> El {
    row().pt(space::S4).gap(space::S3).center().child(go_back(p))
}

fn go_back(p: &Palette) -> El {
    action("stopped-back", "Go Back", Look::Main, false, p, |s, _| s.leave_stopped())
}

fn listed(top: El, category: Category, waiting: bool, p: &Palette) -> El {
    use browser_core::site::{warning_reason, warning_source};
    let mut actions = ways(p);
    if category == Category::Malware {
        actions = actions.child(action("stopped-visit", "Visit Anyway", Look::Quiet, waiting, p, |s, _| s.visit_anyway()));
    }
    col()
        .gap(space::S5)
        .child(top)
        .child(body(warning_reason(category, COMPUTER), p).align(Align::Center))
        .child(small(warning_source(category), p).align(Align::Center))
        .child(actions)
}

/// A level that opens sites only over HTTPS kept an insecure address from showing. There is no way
/// to the insecure address here; the site's Shield level is the user's to change.
fn https(top: El, page: &HttpsPage, p: &Palette) -> El {
    col()
        .gap(space::S5)
        .child(top)
        .child(body(page.reason(), p).align(Align::Center))
        .children(page.detail().map(|d| small(d, p).align(Align::Center)))
        .children(page.hint().map(|hint| small(hint, p).align(Align::Center)))
        .child(ways(p).child(action("stopped-https", HttpsPage::TRY_HTTPS, Look::Plain, false, p, |s, _| s.try_https())).child(action(
            "stopped-site",
            "Site Settings…",
            Look::Quiet,
            false,
            p,
            |s, _| s.safety.site_card = true,
        )))
}

/// The certificate error page (threat model S7): the way through sits under the details, never
/// beside Go Back, and asks a second time with the host's name.
fn certificate(s: &State, top: El, page: &CertPage, p: &Palette) -> El {
    let error = &page.error;
    let may = s.model.active.is_some_and(|key| s.cert_may_continue(key, error));
    let step = page.shown(may);
    let revoked = error.problem == Problem::Revoked;
    let mut card = col().gap(space::S5).child(top).child(body(error.reason(COMPUTER), p).align(Align::Center));
    if !revoked {
        card = card.child(small(CertError::WARNING, p).align(Align::Center));
    }
    if step == Step::Confirm {
        return card.child(
            col()
                .key("cert-confirm")
                .padding(space::S6)
                .gap(space::S4)
                .radius(radius::card())
                .border(1.0, p.danger)
                .child(text(format!("Trust the certificate of {}?", error.site())).font(STRONG).color(p.ink).wrap())
                .child(body(error.confirm_message(), p))
                .children(crate::native::ASKS_OWNER.then(|| {
                    small(if cfg!(windows) { "Tarn asks for Windows Hello or your password next." } else { "Tarn asks for Touch ID or your password next." }, p)
                }))
                .child(
                    row()
                        .gap(space::S4)
                        .center_y()
                        .child(action("cert-cancel", "Cancel", Look::Main, false, p, |s, _| s.cert_step(Step::Details)))
                        .child(spacer())
                        .child(action("cert-trust", "Trust Certificate", Look::Danger, s.guarded(), p, |s, _| s.trust_certificate())),
                ),
        );
    }
    let details = step == Step::Details;
    let next = if details { Step::Summary } else { Step::Details };
    let toggle = action("cert-details", if details { "Hide Details" } else { "Details" }, Look::Quiet, false, p, move |s, _| s.cert_step(next));
    card = card.child(ways(p).child(toggle));
    if details && may {
        card = card
            .child(el().h(1.0).w_full().fill(p.line))
            .child(body(
                "If you know this site and its certificate, such as a router, NAS or server on your own network, you can trust this exact certificate in this profile.".into(),
                p,
            ))
            .child(row().child(action("cert-continue", &error.continue_label(), Look::Quiet, false, p, |s, _| s.cert_step(Step::Confirm))));
    }
    if details {
        card = card.child(viewer(error, p));
    }
    card
}

/// The server's certificates, leaf first.
fn viewer(error: &CertError, p: &Palette) -> El {
    let date = browser_core::shield_card::date;
    let line = |label: &str, value: String| {
        row()
            .gap(space::S5)
            .items_start()
            .child(text(label.to_owned()).font(type_::LABEL).color(p.ink_faint).w(84.0))
            .child(text(value).font(type_::LABEL.lh(17.0)).color(p.ink).wrap_anywhere().grow(1.0).shrink().min_w(0.0))
    };
    let mut out = col().key("cert-viewer").padding(space::S6).gap(space::S5).radius(radius::card()).fill(p.hover);
    let list = error.details();
    if list.is_empty() {
        return out.child(small("The site sent no certificate Tarn could read.", p));
    }
    for (i, d) in list.into_iter().enumerate() {
        let fingerprint = d.fingerprint.clone();
        out = out.child(
            col()
                .gap(space::S2)
                .child(text(d.subject).font(STRONG).color(p.ink).wrap())
                .children(d.organization.map(|o| line("Organization", o)))
                .child(line("Issued by", d.issuer))
                .child(line("Valid", format!("{} to {}", date(d.not_before), date(d.not_after))))
                .children((!d.names.is_empty()).then(|| line("Names", d.names.join(", "))))
                .child(line("SHA-256", d.fingerprint))
                .child(row().child(action(&format!("cert-copy-{i}"), "Copy SHA-256", Look::Plain, false, p, move |_, tx| tx.copy(fingerprint.clone())))),
        );
    }
    out
}

/// One of a few choices, side by side.
pub fn segments<T: Copy + PartialEq + 'static>(
    key: &str,
    choices: &[(T, &str)],
    current: T,
    p: &Palette,
    set: impl Fn(&mut State, T, &mut Tx) + Clone + 'static,
) -> El {
    let mut r = row().key(key.to_owned()).role("radiogroup").padding(2.0).gap(2.0).radius(radius::row()).fill(p.hover);
    for (i, (value, label)) in choices.iter().enumerate() {
        let (value, on, set) = (*value, *value == current, set.clone());
        let c = row()
            .key(format!("{key}-{i}"))
            .role("radio")
            .label((*label).to_owned())
            .checked(on)
            .focusable(true)
            .h(22.0)
            .px(space::S4)
            .grow(1.0)
            .radius(radius::CONTROL)
            .center()
            .on_press(move |s: &mut State, tx: &mut Tx| {
                set(s, value, tx);
                tx.instant();
            })
            .child(text((*label).to_owned()).font(type_::LABEL).color(if on { p.ink } else { p.ink_muted }));
        r = r.child(if on { c.fill(if p.ink.r > 0.5 { p.press } else { p.raised }).shadow(1.0, 2.0, p.lift) } else { c.hover_fill(p.hover) });
    }
    r
}

fn site_row(icon: &'static str, label: String, control: El, p: &Palette) -> El {
    row()
        .min_h(36.0)
        .gap(space::S4)
        .center_y()
        .child(glyph(icon, 15.0, p.ink_muted))
        .child(text(label).font(type_::BODY).color(p.ink).truncate().grow(1.0).shrink().min_w(0.0))
        .child(control)
}

/// Frames a field for code; Escape gives up what was typed.
fn code_box(field: El, p: &Palette, give_up: fn(&mut State)) -> El {
    let field = field.w_full().min_h(90.0).max_h(180.0).color(p.ink).on_input_key(move |s: &mut State, ev: &KeyEvent, _: &mut Tx| {
        let escape = ev.key == Key::Escape;
        if escape {
            give_up(s);
        }
        escape
    });
    el().w_full().padding(space::S4).radius(radius::CONTROL).fill(p.hover).child(field)
}

/// A switch of the site card.
fn site_switch(key: &str, on: bool, look: &SiteLook, flip: impl Fn(&mut State) + 'static) -> El {
    let (track, knob, ring) = look.switches[usize::from(on)];
    let switch = crate::settings::switch_in(key.to_owned(), on, track, knob, &look.p, flip);
    match ring {
        Some(ring) => switch.border(1.0, ring),
        None => switch,
    }
}

fn red_words(words: String, look: &SiteLook) -> El {
    let words = text(words).font(type_::LABEL.lh(17.0)).color(look.p.danger).wrap();
    if look.glass { words.padding(space::S4).radius(radius::CONTROL).fill(look.button.hover) } else { words }
}

/// The user's own style sheet for the site.
fn site_css(s: &State, host: &str, look: &SiteLook) -> El {
    let p = &look.p;
    let styles = &s.safety.styles;
    if !s.edits_site_css() {
        let edit = action("site-css-edit", "Edit…", Look::Plain, false, &look.button, |s, tx| s.edit_site_css(tx));
        return site_row("palette", "Site CSS".into(), edit, p);
    }
    let save = action("site-css-save", "Save", Look::Main, false, &look.plate, |s, _| s.save_site_css());
    let field = text_input(&styles.text, CODE)
        .key("site-css")
        .label(format!("CSS for {host}"))
        .placeholder("body { font-size: 18px }", p.ink_faint)
        .on_edit(|s: &mut State| &mut s.safety.styles.text);
    col()
        .gap(space::S3)
        .child(site_row("palette", "Site CSS".into(), save, p))
        .child(code_box(field, &look.plate, |s| s.safety.styles = Default::default()))
        .children(styles.error.clone().map(|why| red_words(why, look).role("status")))
}

/// The user's own script for the site (S34): its switch, its editor, and what it can do.
fn site_script(s: &State, profile: store::Id, host: &str, script: Option<store::SiteScript>, look: &SiteLook) -> El {
    let p = &look.p;
    let scripts = &s.safety.scripts;
    let setting = browser_core::settings::site_scripts(&s.core.disk);
    let editing = scripts.editing.as_ref().is_some_and(|(id, h)| (*id, h.as_str()) == (profile, host));
    let elsewhere = s.unsaved_script().filter(|_| !editing);
    let armed = s.asks_in_site_card();
    let flip = script.as_ref().map(|x| {
        site_switch("site-script-on", x.enabled, look, State::toggle_site_script)
            .label("Run this site's script")
            .tip(if x.enabled { "Turn off this site's script" } else { "Turn on this site's script" }, None)
    });
    let save = || action("site-script-save", "Save", Look::Main, false, &look.plate, |s, _| s.save_site_script());
    let edit = elsewhere
        .is_none()
        .then(|| if editing { save() } else { action("site-script-edit", "Edit…", Look::Plain, false, &look.button, |s, tx| s.edit_site_script(tx)) });
    let control = row().gap(space::S4).center_y().children(flip).children(edit);
    let mut out = col().gap(space::S3).child(site_row("code", "Site script".into(), control, p));
    if editing {
        let field = text_input(&scripts.text, CODE)
            .key("site-script")
            .label(format!("JavaScript for {host}"))
            .placeholder("document.body.style.fontSize = '18px'", p.ink_faint)
            .on_edit(|s: &mut State| &mut s.safety.scripts.text);
        out = out.child(code_box(field, &look.plate, |s| s.safety.scripts = Default::default()));
    }
    let words = if armed {
        Some(format!("{} Click the switch again to turn it on.", browser_core::settings::site_script_warning(host)))
    } else {
        (editing || script.is_some()).then(|| {
            if setting {
                browser_core::settings::site_script_note(setting, script.as_ref(), host)
            } else {
                browser_core::settings::site_scripts_off("Settings › Privacy & Shield")
            }
        })
    };
    if let Some(other) = elsewhere {
        let discard = action("site-script-discard", "Discard", Look::Plain, false, &look.button, |s, _| s.safety.scripts = Default::default());
        let said = scripts.error.clone().unwrap_or_else(|| browser_core::settings::site_script_unsaved(other));
        out = out.child(text(said).role("status").font(type_::LABEL.lh(17.0)).color(p.ink).wrap()).child(row().gap(space::S3).child(save()).child(discard));
    }
    if let Some(words) = scripts.error.clone().filter(|_| editing).or(words) {
        let warns = armed || editing && scripts.error.is_some();
        out = out.child(if warns { red_words(words, look).role("status") } else { small(words, p) });
    }
    out
}

/// What the toolbar above the site card and the margin below it take of the window.
const TOOLBAR_ROOM: f32 = 96.0;

/// What blurs WebKit's pages under the site card, and the card.
pub fn site_card(s: &State, cx: &Cx<State>, dark: bool) -> [Option<El>; 2] {
    let (wide, height) = cx.window_size();
    let room = wide - cx.chrome_insets().trailing.max(s.buttons.get());
    let meets = cx.layout("sidebar-rail").is_some_and(|[x, _, w, _]| x + w + space::S6 + size::SITE_CARD > room);
    with_its_blur(
        s,
        open_site_card(s, dark, height - crate::outdated::taken(s), if meets { size::HEADER } else { size::SITE_CARD_TOP }, cx.layout("site-card")),
    )
}

pub fn with_its_blur(s: &State, card: Option<El>) -> [Option<El>; 2] {
    if card.is_none() && s.safety.card_blur.is_none() {
        s.safety.card_view.take();
    }
    [s.site_blur_pane(), card]
}

/// What blurs the page under the slim notices. It goes right over that page and under all the shell
/// draws: a view beneath the shell's drawing clears what was drawn before it.
pub fn slim_blurs(s: &State) -> impl Iterator<Item = El> {
    Slim::ALL.into_iter().filter_map(|slim| {
        let of = s.slim(slim);
        if of.blur.is_none() && !s.slim_shows(slim) {
            of.view.take();
        }
        crate::themes::blur_pane(&format!("{}-blur", slim.key()), of.blur?, &of.view)
    })
}

/// The site card: what the lock says about the connection, and every choice kept for this site in
/// this profile. A private space keeps its choices in memory only.
fn open_site_card(s: &State, dark: bool, height: f32, top: f32, rect: Option<[f32; 4]>) -> Option<El> {
    if !s.safety.site_card {
        return None;
    }
    let (key, profile, host) = s.current_site()?;
    let t = s.active_tab()?;
    let look = &s.site_look(t.connection);
    let p = &look.p;
    let url = Url::parse(&t.url).ok()?;
    let store = s.core.store(key.private);
    let site = site_host(&url)?.to_owned();
    let excepted = s.cert_excepted((key.private, profile), &url);
    let (icon, ink, _) = crate::views::connection_mark(t.connection, p);
    let connection = match t.connection {
        Connection::Secure => "Connection is secure",
        Connection::NotSecure if excepted => "Not Secure: you trusted this site's certificate yourself",
        Connection::NotSecure => "Not Secure: this page is not encrypted",
        Connection::Unknown => "No page of this site is open yet",
    };
    let paused = s.site_paused(&site);
    let stopped = s.core.site_stopped(key.private, profile, &url);
    let block = {
        let site = site.clone();
        let flip = site_switch("site-blocking", !paused, look, move |s| s.pause_site(&site, !paused))
            .label("Block ads, trackers and cookie banners")
            .tip("Block ads, trackers and cookie banners", None);
        let count =
            stopped_chip(stopped).map(|n| text(n.clone()).font(type_::LABEL).color(p.ink_muted).role("text").label(format!("{n} blocked on this site")));
        row().gap(space::S4).center_y().children(count).child(flip)
    };
    let mark = el().key("site-icon").size(24.0, 24.0).radius(radius::CONTROL).center();
    let mark = if t.icon.is_some() {
        mark.fill(look.plate.hover).child(crate::views::favicon(t, 18.0, p, dark))
    } else {
        mark.child(crate::views::favicon(t, 24.0, p, dark))
    };
    let header = row().gap(space::S5).center_y().child(mark).child(
        col().grow(1.0).shrink().min_w(0.0).gap(space::S1).child(text(host.clone()).font(STRONG).color(p.ink).truncate()).child(
            row().gap(space::S2).center_y().child(glyph(icon, 11.0, ink)).child(text(connection).font(type_::LABEL).color(ink).truncate().shrink().min_w(0.0)),
        ),
    );

    let level = store.site_override(profile, &site).ok().flatten();
    let levels =
        [(None, "Default"), (Some(ShieldLevel::Standard), "Standard"), (Some(ShieldLevel::Strict), "Strict"), (Some(ShieldLevel::Lockdown), "Lockdown")];
    let line = if paused { "Ads, trackers and cookie banners are not blocked here.".to_owned() } else { site_level_line(level, s.shield()) };
    let shield =
        col().gap(space::S3).child(segments("site-shield", &levels, level, p, |s, level, _| s.site_shield(level)).fill(look.plate.hover)).child(small(line, p));

    let origin = popup_origin(&url);
    let popups = s.core.profiles.borrow().get(&(key.private, profile)).and_then(|rt| rt.rules.popups.borrow().get(&origin).copied()).unwrap_or_default();
    let set_popups = {
        let origin = origin.clone();
        move |s: &mut State, rule: PopupRule, _: &mut Tx| {
            let allow = match rule {
                PopupRule::Default => None,
                rule => Some(rule == PopupRule::Allow),
            };
            s.set_popups(key, &origin, allow);
        }
    };
    let is_dark = store.site_is_dark(profile, &host).unwrap_or(false);
    let zoom = s.pages.get(&key).map_or(1.0, |pg| pg.zoom());
    let step = |k: &str, icon: &'static str, label: &str, command: Command| {
        el().key(k.to_owned())
            .role("button")
            .label(label.to_owned())
            .tip(label, tip::keys(s, command))
            .focusable(true)
            .size(24.0, 22.0)
            .radius(radius::CONTROL)
            .center()
            .hover_fill(p.press)
            .on_press(move |s: &mut State, tx: &mut Tx| crate::views::run_command(s, command, tx))
            .child(glyph(icon, 12.0, p.ink))
    };
    let zoom = row()
        .gap(space::S1)
        .center_y()
        .child(step("site-zoom-out", "minus", "Zoom out", Command::ZoomOut))
        .child(
            action("site-zoom", &format!("{:.0}%", zoom * 100.0), Look::Quiet, false, &Palette { ink_muted: p.ink, ..*p }, |s, tx| {
                crate::views::run_command(s, Command::ZoomReset, tx)
            })
            .tip("Actual Size", tip::keys(s, Command::ZoomReset)),
        )
        .child(step("site-zoom-in", "plus", "Zoom in", Command::ZoomIn));
    let mut rows = col()
        .child(site_row("shield-check", "Block ads and trackers".into(), block, p))
        .child(site_row("app-window", "Pop-ups".into(), segments("site-popups", &POPUP_RULES, popups, p, set_popups).fill(look.plate.hover), p))
        .child(site_row(
            "moon",
            "Dark mode".into(),
            site_switch("site-dark", is_dark, look, move |s| s.site_dark(!is_dark)).label("Dark mode for this site"),
            p,
        ))
        .child(site_row("volume-x", "Mute".into(), site_switch("site-mute", t.muted, look, |s| s.mute_site()).label("Mute this site"), p))
        .child(site_row("zoom-in", "Zoom".into(), zoom, p));
    if excepted {
        let url = url.clone();
        let remove = action("site-certificate", "Remove", Look::Plain, false, &look.button, move |s, _| {
            if let Some((host, port)) = browser_core::cert_error::host_port(&url) {
                s.remove_cert_exception(&host, port);
            }
        });
        rows = rows.child(site_row("key-round", "Trusted certificate".into(), remove, p));
    }
    for (i, r) in browser_core::permissions::site_rows(store, profile, &url).into_iter().enumerate() {
        let icon = match r.kind.as_str() {
            "microphone" => "mic",
            "location" | "geolocation" => "map-pin",
            _ => "camera",
        };
        let current = DECISIONS.iter().map(|(d, _)| *d).find(|d| *d == r.decision).unwrap_or("ask");
        let set = move |s: &mut State, decision: &'static str, _: &mut Tx| {
            let allow = (decision != "ask").then_some(decision == "allow");
            s.set_permission(key.private, &r.origin, &r.kind, allow);
        };
        rows = rows.child(site_row(icon, r.label, segments(&format!("site-permission-{i}"), &DECISIONS, current, p, set).fill(look.plate.hover), p));
    }
    for (i, selector) in s.hidden_elements(&host).into_iter().enumerate() {
        let host = host.clone();
        let label = format!("Hidden: {}", bounded_title(&selector));
        let show = action(&format!("site-unhide-{i}"), "Show Again", Look::Plain, false, &look.button, move |s, _| s.unhide(&host, Some(&selector)));
        rows = rows.child(site_row("eye-off", label, show, p));
    }

    if let Some(missing) = browser_core::extensions::not_running_here(&s.extensions_missing_here()) {
        let reopen = action("site-extensions", "Reload in WebKit", Look::Plain, false, &look.button, move |s, _| s.switch_engine(key));
        rows = rows.child(col().py(space::S3).gap(space::S3).child(small(missing, p)).child(row().child(reopen)));
    }
    rows = rows.child(site_css(s, &host, look));
    if let Some((profile, host, script)) = s.site_script() {
        rows = rows.child(site_script(s, profile, &host, script, look));
    }

    let mut body = col().padding(space::S6).gap(space::S6).child(header).child(shield).child(rows);
    let plain_host = site.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-'));
    if !key.private && plain_host && s.model.spaces.iter().filter(|sp| !sp.private).count() > 1 {
        let rules = s.core.disk.space_rules().unwrap_or_default();
        let current = rules.into_iter().find(|r| r.host_pattern == site).map(|r| r.space_id);
        let spaces: Vec<(Option<store::Id>, &str)> =
            std::iter::once((None, "Any Space")).chain(s.model.spaces.iter().filter(|sp| !sp.private).map(|sp| (Some(sp.space.id), &*sp.space.name))).collect();
        let route = segments("site-space", &spaces, current, p, move |s, space, _| s.route_site(&site, space)).fill(look.plate.hover).flex_wrap();
        body = body.child(col().gap(space::S3).child(text("Always open in").font(type_::LABEL).color(p.ink_faint)).child(route));
    }
    let footer = row()
        .gap(space::S2)
        .center_y()
        .child(action("site-clear", "Clear Site Data…", Look::Danger, false, &look.button, |s, tx| {
            s.safety.site_card = false;
            crate::menus::clear_site(s, tx);
        }))
        .child(spacer())
        .child(action("site-privacy", "Privacy Settings…", Look::Plain, false, &look.button, |s, tx| {
            s.safety.site_card = false;
            crate::settings::show(s, crate::state::Section::Privacy, tx);
        }));
    let beside = crate::views::toolbar_in_sidebar(s);
    let (anchor, side, gap, margin) = if beside { ("sidebar-rail", Side::Right, space::S6, top) } else { ("lock", Side::Bottom, space::S2, space::S4) };
    let tall = (height - if beside { 2.0 * margin } else { TOOLBAR_ROOM }).min(620.0);
    Some(
        s.site_surface(col().key("site-card"), look, rect)
            .on_layout_tx(State::site_card_moved)
            .role("dialog")
            .label(format!("Settings for {host}"))
            .focusable(true)
            .w(size::SITE_CARD)
            .anchored(anchor, side, Align::Start, gap)
            .anchored_in("window")
            .anchored_margin(margin)
            .anchored_round()
            .transition(crate::menus::pop(side, Align::Start))
            .on_key_preview(crate::views::tab_in_card)
            .on_escape(|s: &mut State, tx: &mut Tx| {
                s.safety.site_card = false;
                tx.instant();
            })
            .child(crate::views::outside(State::close_site_card))
            .child(
                col()
                    .key("site-card-body")
                    .w_full()
                    .max_h(tall)
                    .radius(radius::float())
                    .clip_rounded(radius::float())
                    .scroll(ScrollSpec::default())
                    .child(body.child(footer)),
            ),
    )
}
