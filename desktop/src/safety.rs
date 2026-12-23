//! Draws what stands between a page and the user (`state::safety`): questions, notices, the pages
//! shown in place of a stopped load, and the site card under the lock. All of it is the shell's own
//! opaque surface, names the site it is about, and has a way out.

use browser_core::cert_error::{CertError, CertPage, Problem, Step};
use browser_core::https_page::HttpsPage;
use browser_core::permissions::DECISIONS;
use browser_core::shield_card::site_shield_line;
use browser_core::site::{POPUP_RULES, popup_origin, site_host};
use browser_core::text::{bounded_origin, bounded_title, bounded_url};
use engine::nav_policy::PopupRule;
use engine::{Prompt, PromptKind};
use rune::{Align, El, Key, KeyEvent, ScrollSpec, Side, Tx, col, el, row, spacer, text, text_input};
use shield::{Category, ShieldLevel};
use url::Url;

use crate::design::{Palette, radius, size, space, text as type_};
use crate::icons::glyph;
use crate::keys::Command;
use crate::state::State;
use crate::state::safety::{Offer, Stopped, kind_name};

const COMPUTER: &str = "Mac";
const PROMPT_W: f32 = 440.0;
const MAX_MESSAGE: usize = 600;
const STRONG: rune::TextStyle = rune::TextStyle::new(13.0, 600.0);
const TITLE: rune::TextStyle = rune::TextStyle::new(17.0, 600.0);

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
        let card = match stopped {
            Stopped::Listed { url, category } => listed(url, *category, s.guarded(), p),
            Stopped::Https(page) => https(page, p),
            Stopped::Cert(page) => certificate(s, page, p),
        };
        out.push(
            col()
                .key("stopped-page")
                .role("alertdialog")
                .focusable(true)
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .fill(s.secure_ground())
                .items_center()
                .scroll(ScrollSpec::default())
                .child(card.w_full().max_w(560.0).px(space::S7).pt(96.0).pb(space::S7)),
        );
    }
    let mut stack = col().key("page-asks").pin(Some(0.0), Some(space::S5), Some(0.0), None).items_center().gap(space::S4);
    let asks = [t.notice.is_some().then(|| notice(s, p)).flatten(), external(s, p), s.front_prompt().map(|q| prompt(s, q, p))];
    if asks.iter().any(Option::is_some) {
        stack = stack.children(asks.into_iter().flatten());
        out.push(stack);
    }
    out
}

fn float(key: &str, p: &Palette) -> El {
    col()
        .key(key.to_owned())
        .w_full()
        .max_w(PROMPT_W)
        .radius(radius::FLOAT)
        .fill(p.float)
        .border(1.0, p.line)
        .shadow(10.0, 32.0, p.shadow)
        .transition(crate::menus::pop(Side::Bottom, Align::Center))
}

/// A one-line message with its choices, under the toolbar.
fn bar(key: &str, icon: &'static str, message: String, p: &Palette) -> El {
    float(key, p).max_w(640.0).child(
        row()
            .min_h(40.0)
            .pl(space::S5)
            .pr(space::S3)
            .py(space::S3)
            .gap(space::S3)
            .center_y()
            .child(glyph(icon, 15.0, p.ink_muted))
            .child(text(message).font(type_::BODY).color(p.ink).wrap().grow(1.0).shrink().min_w(0.0)),
    )
}

fn notice(s: &State, p: &Palette) -> Option<El> {
    let n = s.tab_safety()?.notice.as_ref()?;
    let waiting = s.guarded();
    let mut buttons = row().px(space::S3).pb(space::S3).gap(space::S2).center_y().child(spacer());
    if let Some(offer) = &n.offer {
        let label = match offer {
            Offer::Open(_) => "Open Anyway",
            Offer::Popup { .. } => "Open",
            Offer::WebKit(_) => "Open in WebKit",
            Offer::Translate(..) => "Translate",
            Offer::ShowOriginal => "Show Original",
        };
        if matches!(offer, Offer::Popup { origin: Some(_), .. }) {
            buttons = buttons.child(action("notice-always", "Always Allow for This Site", Look::Quiet, waiting, p, |s, _| s.take_offer(true)));
        }
        buttons = buttons.child(action("notice-open", label, Look::Plain, waiting, p, |s, _| s.take_offer(false)));
    }
    buttons = buttons.child(action("notice-dismiss", "Dismiss", Look::Quiet, false, p, |s, _| s.dismiss_notice()));
    Some(bar("notice", "shield", bounded_title(&n.text), p).role("status").child(buttons))
}

fn external(s: &State, p: &Palette) -> Option<El> {
    let e = s.tab_safety()?.external.as_ref()?;
    let url = bounded_url(e.url.as_str());
    let ask = match &e.origin {
        Some(origin) => format!("{} wants to open “{url}” in another app", bounded_origin(origin)),
        None => format!("Open “{url}” in another app?"),
    };
    let buttons = row()
        .px(space::S3)
        .pb(space::S3)
        .gap(space::S2)
        .center_y()
        .child(spacer())
        .child(action("external-cancel", "Cancel", Look::Quiet, false, p, |s, _| s.resolve_external(false)))
        .child(action("external-open", "Open", Look::Plain, s.guarded(), p, |s, _| s.resolve_external(true)));
    Some(bar("external", "external-link", ask, p).role("alertdialog").child(buttons))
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
            } else {
                s.answer_prompt(true, false);
            }
        });
    let input = if key == "prompt-password" { input.secure() } else { input };
    row().h(32.0).px(space::S4).radius(radius::CONTROL).fill(p.hover).border(1.0, p.line).center_y().child(input)
}

/// A page's question. Esc says no; Return says yes only to an alert or a confirm, whose answer
/// gives the page nothing it could time a key press for.
fn prompt(s: &State, q: &Prompt, p: &Palette) -> El {
    let origin = match &q.top_origin {
        Some(top) => format!("{} (embedded in {})", bounded_origin(&q.origin), bounded_origin(top)),
        None => bounded_origin(&q.origin),
    };
    let kind = kind_name(&q.kind);
    let (lead, ask) = match &q.kind {
        PromptKind::Alert | PromptKind::Confirm | PromptKind::Text { .. } => (origin, "says".to_owned()),
        PromptKind::Camera => (origin, "wants to use your camera".into()),
        PromptKind::Microphone => (origin, "wants to use your microphone".into()),
        PromptKind::CameraAndMicrophone => (origin, "wants to use your camera and microphone".into()),
        PromptKind::Location => (origin, "wants to know where you are".into()),
        PromptKind::Credentials { realm } if realm.is_empty() => (origin, "asks you to sign in".into()),
        PromptKind::Credentials { realm } => (origin, format!("asks you to sign in ({})", bounded_title(realm))),
        PromptKind::ClientCertificate { .. } => (origin, "asks for a certificate to identify you".into()),
        PromptKind::ExtensionAccess { extension, .. } => {
            (format!("The extension “{}”", bounded_title(extension)), format!("wants to read and change {origin}"))
        }
        PromptKind::MaliciousDownload { file } => (format!("Keep “{}”", bounded_title(file)), format!("from {origin}?")),
        PromptKind::ResendForm => (origin, browser_core::prompts::RESEND_ASK.to_owned()),
    };
    let detail = match q.message.is_empty() {
        true => browser_core::prompts::meaning(kind).map(str::to_owned),
        false => Some(page_text(&q.message)),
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
    let mut words = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .gap(space::S2)
        .child(text(lead.clone()).font(STRONG).color(p.ink).wrap())
        .child(text(ask.clone()).font(type_::BODY).color(p.ink).wrap());
    if let Some(detail) = detail {
        words = words.child(col().max_h(180.0).scroll(ScrollSpec::default()).child(text(detail).font(type_::BODY).color(p.ink_muted).wrap()));
    }
    let mut card = float("prompt", p)
        .role("alertdialog")
        .label(format!("{lead} {ask}"))
        .focusable(true)
        .padding(space::S6)
        .gap(space::S5)
        .on_key(|s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
            let simple = s.front_prompt().is_some_and(|q| matches!(q.kind, PromptKind::Alert | PromptKind::Confirm));
            match ev.key {
                Key::Escape => s.answer_prompt(false, false),
                Key::Enter if simple && ev.mods == rune::Mods::default() => s.answer_prompt(true, false),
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
    let mut buttons = row().gap(space::S2).center_y();
    // A warning about one download or form says nothing about the page's other questions.
    if !matches!(q.kind, PromptKind::MaliciousDownload { .. } | PromptKind::ResendForm) {
        buttons = buttons.child(action("prompt-silence", "Block Requests", Look::Quiet, false, p, |s, _| s.silence_page()));
    }
    buttons = buttons.child(spacer());
    match &q.kind {
        k if k.is_permission() => {
            if matches!(k, PromptKind::ExtensionAccess { .. }) {
                buttons = buttons.child(action("prompt-never", "Never", Look::Quiet, false, p, |s, _| s.answer_prompt(false, true)));
            }
            buttons = buttons.child(no("Deny", Look::Quiet));
            if s.may_remember() {
                let always = action("prompt-always", "Always Allow", Look::Main, waiting, p, |s, _| s.answer_prompt(true, true));
                buttons.child(yes("Allow Once", Look::Plain)).child(always)
            } else {
                buttons.child(yes("Allow Once", Look::Main))
            }
        }
        PromptKind::Alert => buttons.child(yes("OK", Look::Main)),
        PromptKind::MaliciousDownload { .. } => buttons.child(yes("Keep Anyway", Look::Danger)).child(no("Cancel Download", Look::Main)),
        PromptKind::ResendForm => buttons.child(yes("Send Again", Look::Danger)).child(no("Cancel", Look::Main)),
        PromptKind::ClientCertificate { .. } => buttons.child(no("Cancel", Look::Plain)),
        PromptKind::Credentials { .. } => buttons.child(no("Cancel", Look::Quiet)).child(yes("Sign In", Look::Main)),
        _ => buttons.child(no("Cancel", Look::Quiet)).child(yes("OK", Look::Main)),
    }
}

fn head(icon: &'static str, colour: rune::Color, heading: &str, site: String, p: &Palette) -> El {
    col()
        .gap(space::S3)
        .child(glyph(icon, 32.0, colour))
        .child(text(heading.to_owned()).font(TITLE).color(p.ink).wrap().mt(space::S4))
        .child(text(site).font(STRONG).color(p.ink_muted).truncate())
}

fn body(message: String, p: &Palette) -> El {
    text(message).font(type_::BODY.lh(19.0)).color(p.ink_muted).wrap()
}

fn small(message: impl Into<String>, p: &Palette) -> El {
    text(message.into()).font(type_::LABEL.lh(17.0)).color(p.ink_faint).wrap()
}

fn go_back(p: &Palette) -> El {
    action("stopped-back", "Go Back", Look::Main, false, p, |s, _| s.leave_stopped())
}

fn listed(url: &Url, category: Category, waiting: bool, p: &Palette) -> El {
    use browser_core::site::{warning_heading, warning_reason, warning_source};
    let malware = category == Category::Malware;
    let site = bounded_origin(&url.origin().ascii_serialization());
    let mut actions = row().pt(space::S4).gap(space::S4).center_y().child(go_back(p)).child(spacer());
    if malware {
        actions = actions.child(action("stopped-visit", "Visit Anyway", Look::Quiet, waiting, p, |s, _| s.visit_anyway()));
    }
    col()
        .gap(space::S5)
        .child(head("shield", if malware { p.danger } else { p.ink_muted }, warning_heading(category), site, p))
        .child(body(warning_reason(category, COMPUTER), p))
        .child(small(warning_source(category), p))
        .child(actions)
}

/// A level that opens sites only over HTTPS kept an insecure address from showing. There is no way
/// to the insecure address here; the site's Shield level is the user's to change.
fn https(page: &HttpsPage, p: &Palette) -> El {
    col()
        .gap(space::S5)
        .child(head("lock", p.ink_muted, HttpsPage::HEADING, page.site(), p))
        .child(body(page.reason(), p))
        .children(page.detail().map(|d| small(d, p)))
        .child(small(HttpsPage::SETTINGS_HINT, p))
        .child(
            row()
                .pt(space::S4)
                .gap(space::S4)
                .center_y()
                .child(go_back(p))
                .child(action("stopped-https", HttpsPage::TRY_HTTPS, Look::Plain, false, p, |s, _| s.try_https()))
                .child(spacer())
                .child(action("stopped-site", "Site Settings…", Look::Quiet, false, p, |s, _| s.safety.site_card = true)),
        )
}

/// The certificate error page (threat model S7): the way through sits under the details, never
/// beside Go Back, and asks a second time with the host's name.
fn certificate(s: &State, page: &CertPage, p: &Palette) -> El {
    let error = &page.error;
    let may = s.model.active.is_some_and(|key| s.cert_may_continue(key, error));
    let step = page.shown(may);
    let revoked = error.problem == Problem::Revoked;
    let mut card = col().gap(space::S5).child(head("triangle-alert", p.danger, error.heading(), error.site(), p)).child(body(error.reason(COMPUTER), p));
    if !revoked {
        card = card.child(small(CertError::WARNING, p));
    }
    if step == Step::Confirm {
        return card.child(
            col()
                .key("cert-confirm")
                .padding(space::S6)
                .gap(space::S4)
                .radius(radius::CARD)
                .border(1.0, p.danger)
                .child(text(format!("Trust the certificate of {}?", error.site())).font(STRONG).color(p.ink).wrap())
                .child(body(format!("{} The connection may be intercepted.", error.confirm_message()), p))
                .child(small("Tarn asks for Touch ID or your password next.", p))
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
    let mut actions = row().pt(space::S4).gap(space::S4).center_y().child(go_back(p)).child(spacer()).child(action(
        "cert-show",
        if page.viewer { "Hide Certificate" } else { "Show Certificate" },
        Look::Quiet,
        false,
        p,
        |s, _| s.toggle_cert_viewer(),
    ));
    if may {
        let next = if details { Step::Summary } else { Step::Details };
        actions = actions.child(action("cert-details", if details { "Hide Details" } else { "Details" }, Look::Quiet, false, p, move |s, _| s.cert_step(next)));
    }
    card = card.child(actions);
    if details {
        card = card
            .child(el().h(1.0).w_full().fill(p.line))
            .child(body(
                "If you know this site and its certificate, such as a router, NAS or server on your own network, you can trust this exact certificate in this profile.".into(),
                p,
            ))
            .child(row().child(action("cert-continue", &error.continue_label(), Look::Quiet, false, p, |s, _| s.cert_step(Step::Confirm))));
    }
    if page.viewer {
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
            .child(text(value).font(type_::LABEL.lh(17.0)).color(p.ink).wrap().grow(1.0).shrink().min_w(0.0))
    };
    let mut out = col().key("cert-viewer").padding(space::S6).gap(space::S5).radius(radius::CARD).fill(p.hover);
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
fn segments<T: Copy + PartialEq + 'static>(
    key: &str,
    choices: &[(T, &str)],
    current: T,
    p: &Palette,
    set: impl Fn(&mut State, T, &mut Tx) + Clone + 'static,
) -> El {
    let mut r = row().key(key.to_owned()).role("radiogroup").padding(2.0).gap(2.0).radius(radius::ROW).fill(p.hover);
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
        r = r.child(if on { c.fill(p.float).shadow(1.0, 2.0, p.lift) } else { c.hover_fill(p.hover) });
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

/// The site card: what the lock says about the connection, and every choice kept for this site in
/// this profile. A private space keeps its choices in memory only.
pub fn site_card(s: &State, dark: bool) -> Option<El> {
    if !s.safety.site_card {
        return None;
    }
    let p = &s.secure_palette();
    let (key, profile, host) = s.current_site()?;
    let t = s.active_tab()?;
    let url = Url::parse(&t.url).ok()?;
    let store = s.core.store(key.private);
    let site = site_host(&url)?.to_owned();
    let excepted = s.cert_excepted((key.private, profile), &url);
    let (icon, ink, connection) = if excepted {
        ("triangle-alert", p.danger, "Not secure: you trusted this site's certificate")
    } else if t.secure {
        ("lock", p.ink_faint, "Connection is secure")
    } else {
        ("triangle-alert", p.danger, "Not secure: this page is not encrypted")
    };
    let paused = s.site_paused(&site);
    let block = {
        let site = site.clone();
        crate::settings::switch("site-blocking".into(), !paused, p, move |s| s.pause_site(&site, !paused)).label("Block ads, trackers and cookie banners")
    };
    let header = row().gap(space::S5).center_y().child(crate::views::favicon(t, 24.0, p, dark)).child(
        col().grow(1.0).shrink().min_w(0.0).gap(space::S1).child(text(host.clone()).font(STRONG).color(p.ink).truncate()).child(
            row().gap(space::S2).center_y().child(glyph(icon, 11.0, ink)).child(text(connection).font(type_::LABEL).color(ink).truncate().shrink().min_w(0.0)),
        ),
    );

    let level = store.site_override(profile, &site).ok().flatten();
    let levels =
        [(None, "Default"), (Some(ShieldLevel::Standard), "Standard"), (Some(ShieldLevel::Strict), "Strict"), (Some(ShieldLevel::Lockdown), "Lockdown")];
    let stopped = s.core.site_stopped(key.private, profile, &url);
    let line = if paused { "Ads, trackers and cookie banners are not blocked here.".to_owned() } else { site_shield_line(level, s.shield(), stopped) };
    let shield = col().gap(space::S3).child(segments("site-shield", &levels, level, p, |s, level, _| s.site_shield(level))).child(small(line, p));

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
            .focusable(true)
            .size(24.0, 22.0)
            .radius(radius::CONTROL)
            .center()
            .hover_fill(p.press)
            .on_press(move |s: &mut State, tx: &mut Tx| crate::views::run_command(s, command, tx))
            .child(glyph(icon, 12.0, p.ink_muted))
    };
    let zoom = row()
        .gap(space::S1)
        .center_y()
        .child(step("site-zoom-out", "minus", "Zoom out", Command::ZoomOut))
        .child(action("site-zoom", &format!("{:.0}%", zoom * 100.0), Look::Quiet, false, p, |s, tx| crate::views::run_command(s, Command::ZoomReset, tx)))
        .child(step("site-zoom-in", "plus", "Zoom in", Command::ZoomIn));
    let mut rows = col()
        .child(site_row("shield-check", "Block ads and trackers".into(), block, p))
        .child(site_row("app-window", "Pop-ups".into(), segments("site-popups", &POPUP_RULES, popups, p, set_popups), p))
        .child(site_row(
            "moon",
            "Dark mode".into(),
            crate::settings::switch("site-dark".into(), is_dark, p, move |s| s.site_dark(!is_dark)).label("Dark mode for this site"),
            p,
        ))
        .child(site_row("volume-x", "Mute".into(), crate::settings::switch("site-mute".into(), t.muted, p, |s| s.mute_site()).label("Mute this site"), p))
        .child(site_row("zoom-in", "Zoom".into(), zoom, p));
    if excepted {
        let url = url.clone();
        let remove = action("site-certificate", "Remove", Look::Plain, false, p, move |s, _| {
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
        rows = rows.child(site_row(icon, r.label, segments(&format!("site-permission-{i}"), &DECISIONS, current, p, set), p));
    }
    for (i, selector) in s.hidden_elements(&host).into_iter().enumerate() {
        let host = host.clone();
        let label = format!("Hidden: {}", bounded_title(&selector));
        let show = action(&format!("site-unhide-{i}"), "Show Again", Look::Plain, false, p, move |s, _| s.unhide(&host, &selector));
        rows = rows.child(site_row("eye-off", label, show, p));
    }

    let mut body = col().padding(space::S6).gap(space::S6).child(header).child(shield).child(rows);
    let plain_host = site.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-'));
    if !key.private && plain_host && s.model.spaces.iter().filter(|sp| !sp.private).count() > 1 {
        let rules = s.core.disk.space_rules().unwrap_or_default();
        let current = rules.into_iter().find(|r| r.host_pattern == site).map(|r| r.space_id);
        let spaces: Vec<(Option<store::Id>, &str)> =
            std::iter::once((None, "Any Space")).chain(s.model.spaces.iter().filter(|sp| !sp.private).map(|sp| (Some(sp.space.id), &*sp.space.name))).collect();
        let route = segments("site-space", &spaces, current, p, move |s, space, _| s.route_site(&site, space)).flex_wrap();
        body = body.child(col().gap(space::S3).child(text("Always open in").font(type_::LABEL).color(p.ink_faint)).child(route));
    }
    let footer = row()
        .gap(space::S2)
        .center_y()
        .child(action("site-clear", "Clear Site Data…", Look::Danger, false, p, |s, tx| {
            s.safety.site_card = false;
            crate::menus::clear_site(s, tx);
        }))
        .child(spacer())
        .child(action("site-privacy", "Privacy Settings…", Look::Quiet, false, p, |s, tx| {
            s.safety.site_card = false;
            crate::settings::show(s, crate::state::Section::Privacy, tx);
        }));
    Some(
        col()
            .key("site-card")
            .role("dialog")
            .label(format!("Settings for {host}"))
            .focusable(true)
            .w(380.0)
            .max_h(620.0)
            .radius(radius::FLOAT)
            .fill(p.float)
            .border(1.0, p.line)
            .shadow(10.0, 32.0, p.shadow)
            .scroll(ScrollSpec::default())
            .anchored("lock", Side::Bottom, Align::Start, space::S2)
            .anchored_round()
            .transition(crate::menus::pop(Side::Bottom, Align::Start))
            .on_escape(|s: &mut State, tx: &mut Tx| {
                s.safety.site_card = false;
                tx.instant();
            })
            .child(crate::views::outside(State::close_site_card))
            .child(body.child(footer)),
    )
}
