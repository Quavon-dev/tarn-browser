// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Settings › Extensions: what is installed in the shown profile and what each may do, adding one,
//! and the question asked before a package runs.

use browser_core::extensions::install;
use browser_core::tarn_ext::servers::EVERY;
use browser_core::theme_fetch::downloads_on;
use rune::{Align, KeyEvent, Side, SurfaceFit, TextEdit};
use std::rc::Rc;

use super::*;
use crate::menus::{Entry, Item};
use crate::safety::{Look, action};
use crate::state::extensions::{DOWNLOADS_OFF, Row};

const NOTE: &str =
    "Extensions run in this profile's tabs only, never in a private space, at Lockdown or on sites set to Lockdown. Turning one on or off reloads open pages.";

fn note(words: impl Into<String>, p: &Palette) -> El {
    text(words.into()).font(type_::NOTE).color(p.ink_faint).wrap()
}

fn plain(key: String, label: &str, danger: bool, p: &Palette, act: impl Fn(&mut State, &mut Tx) + 'static) -> El {
    action_button(key, label, &Palette { ink: if danger { p.danger } else { p.ink }, ..*p }, act)
}

fn field(edit: &TextEdit, key: &'static str, hint: &'static str, p: &Palette, of: fn(&mut State) -> &mut TextEdit, submit: fn(&mut State)) -> El {
    let input = text_input(edit, TITLE.lh(18.0))
        .key(key)
        .label(hint)
        .single_line()
        .grow(1.0)
        .min_w(0.0)
        .color(p.ink)
        .caret_color(p.accent)
        .placeholder(hint, p.ink_faint)
        .on_edit(of)
        .on_input_key(|_: &mut State, _: &KeyEvent, _: &mut Tx| false)
        .on_submit(move |s: &mut State, _: &mut Tx| submit(s));
    row().grow(1.0).min_w(0.0).h(28.0).px(space::S4).radius(radius::CONTROL).fill(p.hover).border(1.0, p.line).center_y().child(input)
}

/// Asks once more in a small menu under `anchor` before `act`.
fn confirm(s: &mut State, tx: &mut Tx, anchor: String, words: String, yes: &'static str, act: impl Fn(&mut State) + 'static) {
    let ask = Entry::View(Rc::new(move |_: &State, p: &Palette| col().px(space::S4).py(space::S3).child(note(words.clone(), p))));
    let entries = vec![ask, Entry::Item(Item::new("yes", yes).destructive()), Entry::Item(Item::new("no", "Cancel"))];
    crate::menus::open(s, tx, anchor, Side::Bottom, Align::End, 280.0, entries, move |s, picked, _| {
        if picked == "yes" {
            act(s);
        }
    });
}

pub fn blocks(s: &State, dark: bool, p: &Palette) -> Vec<El> {
    if s.extension_profile().is_none() {
        return vec![group(vec![value_row("Extensions are off here", "They never run in a private space or in a profile at Lockdown.", el(), p)], p)];
    }
    let mut out = Vec::new();
    if s.every_site_notice() {
        let ok = plain("every-site-notice".into(), "OK", false, p, |s, _| s.dismiss_every_site_notice());
        let (title, detail) = (
            "Extensions you had turned on keep access to every site they list",
            "Their \u{201C}Every site it lists, without asking\u{201D} switch is on. Turn it off to be asked per site instead.",
        );
        out.push(group(vec![setting_row(title, detail, ok, p)], p));
    }
    if !s.ext.notices.is_empty() {
        let lines = s.ext.notices.iter().map(|n| row().min_h(ROW_H).py(space::S3).center_y().child(text(n.clone()).font(TITLE).color(p.ink).wrap()));
        let dismiss = row().min_h(ROW_H).center_y().child(spacer()).child(plain("extension-notices".into(), "Dismiss", false, p, |s, _| s.ext.notices.clear()));
        out.push(group(lines.chain([dismiss]).collect(), p));
    }
    if let Some(card) = store_offer(s, dark).or_else(|| consent(s, dark)) {
        out.push(card);
        return out;
    }
    out.extend(progress(s, p));
    let rows = s.extension_rows();
    if rows.is_empty() {
        let where_ = if cfg!(target_os = "macos") {
            "Apps with a Safari extension, such as Bitwarden, also appear here."
        } else {
            "Add one below from GitHub, the Chrome Web Store, a file or the official list."
        };
        out.push(group(vec![value_row("No extensions yet", where_, el(), p)], p));
    } else {
        out.push(group(rows.iter().map(|r| installed(s, r, p)).collect(), p));
    }
    out.extend([heading("Add", p), add(s, p)]);
    if install::catalog_configured() {
        out.extend([heading("Official", p), official(s, p)]);
    }
    out.extend(folded(s, "access", "Access", "Which sites extensions may use without asking, and downloads.", p, || vec![access(s, p)]));
    out.push(super::note("extensions", NOTE, p));
    out
}

/// A question about security, in Tarn's own colours on a fill they read on (S29).
fn question(card: El, p: &Palette) -> El {
    card.w_full().px(space::S6).radius(radius::card()).fill(p.float).border(1.0, p.line)
}

/// The longest name of a value that stands beside it in the question, not above.
const LONGEST_LABEL: usize = 24;

fn asks(title: String, p: &Palette) -> El {
    let title = text(title).font(type_::HEADER).color(p.ink).wrap().shrink().min_w(0.0);
    row().gap(space::S5).center_y().child(el().size(36.0, 36.0).radius(radius::row()).fill(p.hover).center().child(glyph("braces", 18.0, p.ink))).child(title)
}

/// What an Install in Tarn link would install; the download starts with a yes here.
fn store_offer(s: &State, dark: bool) -> Option<El> {
    let p = &s.secure_palette_in(dark);
    let (token, title, lines) = s.store_offer()?;
    let mut card = col().gap(space::S5).py(space::S6).child(asks(title, p));
    card = card.children(lines.into_iter().map(|line| text(line).font(TITLE).color(p.ink_muted).wrap()));
    let yes = action("store-yes", "Install", Look::Main, s.store_offer_guarded(), p, move |s, _| s.confirm_store_offer(&token));
    let no = action("store-no", "Cancel", Look::Plain, false, p, |s, _| s.cancel_store_offer());
    Some(question(card.child(row().gap(space::S3).child(spacer()).child(no).child(yes)), p))
}

/// What the package asks for, in the core's words; nothing of it runs before a yes.
fn consent(s: &State, dark: bool) -> Option<El> {
    let p = &s.secure_palette_in(dark);
    let (pending, classic) = s.ext.pending.as_ref()?;
    let said = |words: String| text(words).font(TITLE).color(p.ink_muted).wrap();
    let mut card = col().gap(space::S5).py(space::S6).child(asks(pending.title(), p));
    for line in pending.lines() {
        if line == install::UNREVIEWED {
            let warning = text(line).font(TITLE).color(p.danger).wrap().shrink().min_w(0.0);
            card = card.child(row().gap(space::S4).items_start().child(glyph("triangle-alert", 16.0, p.danger)).child(warning));
            continue;
        }
        let line = line.replace("Settings › Extensions & AI", "Settings › Extensions");
        card = card.child(match line.split_once(": ") {
            Some((what, which)) if what.len() <= LONGEST_LABEL => row()
                .gap(space::S5)
                .items_start()
                .child(row().w(170.0).child(said(what.to_owned())))
                .child(text(which.to_owned()).font(TITLE).color(p.ink).wrap().shrink().min_w(0.0)),
            _ => said(line),
        });
    }
    if classic.is_some() {
        card = card.child(text("It needs more than Tarn's own extension support, so it runs in WebKit tabs only.").font(TITLE).color(p.ink_muted).wrap());
    }
    let yes = if pending.slot.previous.is_some() { "Update" } else { "Install" };
    let yes = action("consent-yes", yes, Look::Main, s.install_guarded(), p, |s, _| s.confirm_install());
    let no = action("consent-no", "Cancel", Look::Plain, false, p, |s, _| s.cancel_install());
    let buttons = row().gap(space::S3).child(spacer()).child(no).child(yes);
    Some(question(card.child(buttons), p))
}

fn progress(s: &State, p: &Palette) -> Option<El> {
    let cancel = || plain("install-cancel".into(), "Cancel", false, p, |s, _| s.cancel_install());
    if let Some(busy) = s.ext.busy {
        return Some(group(vec![setting_row(busy, "", cancel(), p)], p));
    }
    let (input, assets) = s.ext.choice.as_ref()?;
    let mut rows = vec![setting_row("This release has several packages", "Pick the one for Chromium or Safari.", cancel(), p)];
    rows.extend(assets.iter().enumerate().map(|(i, a)| {
        let (input, url) = (input.clone(), a.url.clone());
        let pick = move |s: &mut State, _: &mut Tx| s.install_extension(browser_core::extensions::Install::GithubAsset(input.clone(), url.clone()), None);
        setting_row(&browser_core::theme_fetch::shown(&a.name), "", plain(format!("asset-{i}"), "Install", false, p, pick), p)
    }));
    Some(group(rows, p))
}

/// An install's row; a click on its name shows what it may do.
fn installed(s: &State, r: &Row, p: &Palette) -> El {
    let open = r.install.is_some() && s.ext.open == r.install;
    let id = r.install.clone();
    let face = match &r.icon {
        Some(icon) => el().size(24.0, 24.0).pixels_fit(icon, SurfaceFit::Fit),
        None => el().size(24.0, 24.0).radius(radius::CONTROL).fill(p.press).center().child(glyph("braces", 14.0, p.ink_muted)),
    };
    let key = r.install.clone().or_else(|| r.app.as_ref().map(|a| a.to_string_lossy().into_owned())).unwrap_or_default();
    let toggle = {
        let (id, app, on) = (r.install.clone(), r.app.clone(), r.enabled);
        switch(format!("extension-on-{key}"), on, p, move |s: &mut State| match (&id, &app) {
            (Some(id), _) => s.set_extension(id, !on),
            (None, Some(path)) => s.enable_app(path),
            _ => {}
        })
        .label(format!("Turn {} on or off", r.name))
    };
    // An app's extension not yet on shows what it asks for here: turning it on is the yes to it.
    let below = if r.install.is_none() { format!("{} \u{00B7} asks for {}", r.badge, r.permissions.join(", ")) } else { r.badge.clone() };
    let names = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .gap(space::S1)
        .child(text(r.name.clone()).font(TITLE).color(p.ink).truncate())
        .child(text(below).font(type_::NOTE).color(p.ink_faint).wrap())
        .children(r.webkit_only.then(|| text(browser_core::extensions::WEBKIT_ONLY).font(type_::NOTE).color(p.ink_faint).wrap()));
    let mut name = row().key(format!("extension-row-{key}")).grow(1.0).min_w(0.0).gap(space::S5).center_y().child(face).child(names);
    if id.is_some() {
        name = name
            .role("button")
            .label(format!("Details of {}", r.name))
            .expanded(open)
            .focusable(true)
            .child(glyph(if open { "chevron-down" } else { "chevron-right" }, 14.0, p.ink_faint))
            .on_press(move |s: &mut State| {
                s.ext.open = if s.ext.open == id { None } else { id.clone() };
                s.ext.server = TextEdit::new("");
            });
    }
    let head = row().min_h(52.0).gap(space::S5).center_y().child(name).child(toggle);
    let head = if r.webkit_only { head.py(space::S3) } else { head };
    let mut out = col().w_full().child(head);
    if open && let Some(id) = &r.install {
        out = out.child(details(s, r, id, p));
    }
    out
}

fn details(s: &State, r: &Row, id: &str, p: &Palette) -> El {
    let line = |label: &str, control: El| {
        row().min_h(32.0).gap(space::S5).center_y().child(text(label.to_owned()).font(TITLE).color(p.ink).grow(1.0)).child(control.label(label.to_owned()))
    };
    let mut out = col().pl(36.0).pb(space::S5).gap(space::S2);
    if !r.permissions.is_empty() {
        out = out.child(note(format!("Asks for: {}", r.permissions.join(", ")), p));
    }
    if let Some(all) = r.all_sites {
        let id = id.to_owned();
        let flip = move |s: &mut State| s.set_extension_every_site(&id, !all);
        out = out.child(line("Every site it lists, without asking", switch("extension-all".into(), all, p, flip)));
    }
    for (api, on) in &r.apis {
        let (id, api, on) = (id.to_owned(), *api, *on);
        out = out.child(line(api, switch(format!("extension-api-{api}"), on, p, move |s| s.set_extension_api(&id, api, !on))));
    }
    if let Some((granted, every)) = &r.servers {
        out = out.child(servers(s, id, granted, *every, p));
    }
    let mut actions = row().pt(space::S3).gap(space::S3).center_y();
    if r.options {
        let id = id.to_owned();
        actions = actions.child(plain("extension-options".into(), "Options", false, p, move |s, _| s.open_options(&id)));
    }
    let (forget, remove, name) = (id.to_owned(), id.to_owned(), r.name.clone());
    let ask = move |s: &mut State, tx: &mut Tx| {
        let id = remove.clone();
        let words = format!("Remove the extension \u{201C}{name}\u{201D}? Its files and the data it stored are deleted.");
        confirm(s, tx, "extension-remove".into(), words, "Remove", move |s| s.remove_extension(&id));
    };
    out.child(
        actions.child(plain("extension-forget".into(), "Forget Site Answers", false, p, move |s, _| s.forget_extension(&forget))).child(spacer()).child(plain(
            "extension-remove".into(),
            "Remove\u{2026}",
            true,
            p,
            ask,
        )),
    )
}

/// The servers the install's own pages may reach, each with a way to take it back, and adding one.
fn servers(s: &State, id: &str, granted: &[String], every: bool, p: &Palette) -> El {
    let none = "Its own pages reach no server beyond what sites allow them.";
    let mut out = col().gap(space::S2).pt(space::S3).child(note(if granted.is_empty() { none } else { "Servers its own pages may reach:" }, p));
    for (i, server) in granted.iter().enumerate() {
        let (id, taken) = (id.to_owned(), server.clone());
        let shown = browser_core::tarn_ext::servers::shown(server);
        let remove = plain(format!("server-remove-{i}"), "Remove", false, p, move |s, _| s.set_server(&id, &taken, false));
        out = out.child(row().min_h(30.0).gap(space::S5).center_y().child(text(shown).font(TITLE).color(p.ink).truncate().grow(1.0).min_w(0.0)).child(remove));
    }
    let grant = |s: &mut State| {
        let (id, server) = (s.ext.open.clone().unwrap_or_default(), s.ext.server.text.trim().to_owned());
        if !server.is_empty() {
            s.set_server(&id, &server, true);
        }
    };
    let input = field(&s.ext.server, "extension-server", "https://server.example", p, |s| &mut s.ext.server, grant);
    let mut add = row().gap(space::S3).center_y().child(input).child(plain("server-add".into(), "Add Server", false, p, move |s, _| grant(s)));
    if every && !granted.iter().any(|g| g == EVERY) {
        let id = id.to_owned();
        add = add.child(plain("server-every".into(), "Every Server\u{2026}", false, p, move |s, tx| {
            let Some((title, detail)) = s.wants_every_server(&id) else { return };
            let id = id.clone();
            confirm(s, tx, "server-every".into(), format!("{title} {detail}"), "Allow", move |s| s.set_server(&id, EVERY, true));
        }));
    }
    out.child(add)
}

fn add(s: &State, p: &Palette) -> El {
    let on = downloads_on(&s.core.disk);
    let install = |s: &mut State| {
        let input = s.ext.repo.text.clone();
        s.install_from(&input);
    };
    let mut rows = vec![setting_row(
        "From a file",
        "A folder, or a .zip, .crx or .xpi file.",
        // The Mac's dialog offers files and folders together.
        if cfg!(target_os = "macos") {
            plain("install-file".into(), "Choose\u{2026}", false, p, |s, tx| s.choose_package(false, tx))
        } else {
            row().gap(space::S3).child(plain("install-file".into(), "Choose File\u{2026}", false, p, |s, tx| s.choose_package(false, tx))).child(plain(
                "install-folder".into(),
                "Choose Folder\u{2026}",
                false,
                p,
                |s, tx| s.choose_package(true, tx),
            ))
        },
        p,
    )];
    if on {
        let input = field(&s.ext.repo, "extension-repo", "GitHub repository or Chrome Web Store link", p, |s| &mut s.ext.repo, install);
        rows.push(row().min_h(ROW_H).gap(space::S3).center_y().child(input).child(plain("install-github".into(), "Install", false, p, move |s, _| install(s))));
        let check = plain("extension-updates".into(), "Check for Updates", false, p, |s, _| s.check_extension_updates());
        rows.push(setting_row("Updates", "Asks GitHub, only when you press this.", check, p));
    } else {
        rows.push(value_row(DOWNLOADS_OFF, "", el(), p));
    }
    group(rows, p)
}

fn official(s: &State, p: &Palette) -> El {
    let downloads = downloads_on(&s.core.disk);
    let load = plain("catalog".into(), "Show Official Extensions", false, p, |s, _| s.fetch_catalog());
    let old = if s.catalog_is_old() { "This list is more than 30 days old. Show official extensions to get the current one." } else { "" };
    let mut rows = vec![
        setting_row(
            "Tarn's extension store",
            "Official extensions with screenshots and search; Install in Tarn asks here first.",
            plain("extension-store".into(), "Open", false, p, |s, _| s.new_tab(browser_core::extensions::STORE_URL)),
            p,
        ),
        if downloads { setting_row("Reviewed and signed by Tarn", old, load, p) } else { value_row("Reviewed and signed by Tarn", DOWNLOADS_OFF, el(), p) },
    ];
    for (id, name, description, version, have) in s.catalog_rows() {
        let control = if have {
            text("Installed").font(TITLE).color(p.ink_faint)
        } else if !downloads {
            el()
        } else {
            plain(format!("official-{id}"), "Install", false, p, move |s, _| s.install_official(&id))
        };
        rows.push(setting_row(&format!("{name} {version}"), &description, control, p));
    }
    group(rows, p)
}

fn access(s: &State, p: &Palette) -> El {
    let (every, bitwarden, downloads) = (s.every_site_switch(), s.bitwarden(), downloads_on(&s.core.disk));
    let mut rows = vec![setting_row(
        "Allow extensions on every site",
        "App and official extensions use every site they list without asking. Others always ask per site. This never lets one reach servers.",
        switch("extensions-every-site".into(), every, p, move |s| s.set_every_site(!every)),
        p,
    )];
    if cfg!(target_os = "macos") {
        rows.push(setting_row(
            "Bitwarden integration",
            "Lets Bitwarden's app extension unlock with Touch ID, use the clipboard and offer passkeys.",
            switch("extensions-bitwarden".into(), bitwarden, p, move |s| s.set_bitwarden(!bitwarden)),
            p,
        ));
    }
    rows.push(setting_row(
        "Download extensions and themes",
        "From GitHub, only when you press Install or Check for Updates. Files always work.",
        switch("extension-downloads".into(), downloads, p, move |s| s.set_extension_downloads(!downloads)),
        p,
    ));
    group(rows, p)
}
