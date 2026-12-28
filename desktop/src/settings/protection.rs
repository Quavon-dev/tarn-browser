// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The Shield card, and Privacy & Shield's cards: what is blocked, every choice kept for a site, and
//! the connections Tarn makes itself.

use browser_core::onboarding::privacy;
use browser_core::prefs;
use browser_core::settings_layout::{self, Connection};
use browser_core::shield_card::{self, thousands};
use browser_core::text::bounded_title;

use super::shield_image::Goal;
use super::*;

pub fn blocking(s: &State, p: &Palette) -> Vec<El> {
    let words = "Applies to every profile.\nDangerous and adult sites are stopped whole, with a warning page; the other lists act inside pages.";
    vec![heading("Blocking", p), blocked(s, p), note("Blocking", words, p)]
}

pub fn connections(s: &State, p: &Palette) -> Vec<El> {
    vec![asked(s, p), note("Connections Tarn makes", settings_layout::CONNECTIONS_NOTE, p)]
}

/// The profile's Shield card: its counters, the last week and the sites most was stopped on.
pub fn card(s: &State, p: &Palette) -> Option<El> {
    let (private, _) = s.model.profile()?;
    let store = s.core.store(private);
    let card = s.shield_card()?;
    let (level, motto) = shield_card::motto(card.level);
    let since = match card.days.zip(card.since.as_deref()) {
        Some((days, since)) => shield_card::protected_text(days, since),
        None if private => "Kept until this space closes".to_owned(),
        None => "Counting starts with the first thing Shield stops".to_owned(),
    };
    let numbers = card.counters.iter().zip(shield_card::NUMBERS).map(|((_, n), what)| format!("{} {what}", thousands((*n).max(0) as u64)));
    let says = format!("{level}: {}. {since}. {}", motto.to_lowercase(), numbers.collect::<Vec<_>>().join(", "));
    let act = |key, label, act: fn(&mut State)| action_button(key, label, p, move |s, _| act(s));
    let mut acts = row().gap(space::S3).flex_wrap().child(act("flip-shield-card", "Flip", State::flip_shield_card)).child(act(
        "new-shield-design",
        "Change Design",
        State::change_shield_design,
    ));
    if !private {
        if cfg!(target_os = "macos") {
            acts = acts.child(act("share-shield-card", "Share…", |s| s.send_shield_card(Goal::Share)));
        }
        acts = acts.child(act("save-shield-card", "Save as Image", |s| s.send_shield_card(Goal::Save)));
    }
    let beside = col()
        .grow(1.0)
        .w(200.0)
        .gap(space::S2)
        .child(
            col()
                .role("group")
                .label(says)
                .gap(space::S2)
                .child(text(level).font(TextStyle::new(17.0, 600.0)).color(p.ink))
                .child(text(motto).font(TITLE).color(p.ink_muted).wrap())
                .child(text(since).font(type_::LABEL).color(p.ink_faint).wrap()),
        )
        .child(acts.pt(space::S4));
    let top = row().w_full().py(space::S5).gap(space::S6).flex_wrap().center_y().child(shield_face::view(s, &card)).child(beside);
    let week = more(s, "week", "Last 7 days", "What Shield stopped each day, and where.", p, || {
        vec![week(&card, store, p), note("the counts", &counted(private), p).px(0.0).pb(space::S5)]
    });
    Some(group(std::iter::once(top).chain(week).collect(), p).key("shield-card"))
}

/// What was stopped on each day, and the sites most was stopped on.
fn week(card: &shield_card::Card, store: &store::Store, p: &Palette) -> El {
    let days = shield_card::day_totals(&card.week);
    let most = days.iter().map(|(_, n)| *n).max().unwrap_or(0).max(1) as f32;
    let bars = row().h(56.0).gap(space::S3).items_end().children(days.iter().map(|(day, n)| {
        let h = if *n > 0 { (*n as f32 / most * 36.0).max(3.0) } else { 2.0 };
        col()
            .grow(1.0)
            .gap(space::S2)
            .items_center()
            .label(format!("{} stopped", thousands((*n).max(0) as u64)))
            .child(el().w_full().h(h).radius(2.0).fill(if *n > 0 { p.accent } else { p.line }))
            .child(text(*day).font(TextStyle::new(10.0, 500.0)).color(p.ink_faint))
    }));
    let out = col().w_full().py(space::S5).gap(space::S5).children((!days.is_empty()).then_some(bars));
    if card.sites.is_empty() {
        return out.child(text(shield_card::sites_empty(store)).font(type_::LABEL).color(p.ink_faint).wrap());
    }
    out.child(col().gap(space::S3).children(card.sites.iter().map(|(host, n)| {
        row()
            .child(text(bounded_title(host)).font(type_::LABEL).color(p.ink_muted).truncate().grow(1.0).min_w(0.0))
            .child(text(thousands((*n).max(0) as u64)).font(type_::LABEL).color(p.ink_faint))
    })))
}

/// Where the card's counts are kept, and what they leave out.
fn counted(private: bool) -> String {
    let kept = if private {
        "Counts stay in memory and are gone once the private space closes.".to_owned()
    } else {
        format!("Counted on {} only and never sent anywhere.", crate::native::DEVICE)
    };
    let left_out = if crate::native::WEBKIT {
        "Only what Tarn stops itself counts: ad and tracker blocks in WebKit tabs are not counted, because WebKit does not report what its blocking rules stop."
    } else {
        "Only what Tarn stops itself counts."
    };
    format!("{kept} {left_out}")
}

/// How much the installed lists of a blocking switch hold.
fn listed(s: &State, key: &str) -> Option<String> {
    let category = key.strip_prefix("block_")?;
    let count = s.filters.as_ref()?.status.counts.get(category)?;
    let unit = if matches!(category, "popups" | "malware" | "adult") { "domains" } else { "rules" };
    Some(format!("{} {unit}.", thousands(*count)))
}

fn reset_zooms(s: &mut State, tx: &mut Tx) {
    use crate::menus::{Entry, Item, more, open};
    use rune::{Align, Side};
    let entries = vec![Entry::Header("Reset every saved zoom level?".into()), more::danger(Item::new("reset", "Reset All")), more::cancel()];
    open(s, tx, "zoom-all", Side::Bottom, Align::End, 260.0, entries, |s, picked, _| {
        if picked == "reset" {
            s.forget_zoom(None);
        }
    });
}

fn blocked(s: &State, p: &Palette) -> El {
    let mut rows: Vec<El> = browser_core::site::BLOCKING
        .iter()
        .map(|b| {
            let on = b.switch.on(&s.core.disk);
            let note = listed(s, b.switch.key).map_or_else(|| b.note.to_owned(), |count| format!("{} {count}", b.note));
            setting_row(b.name, &note, switch(b.switch.key.into(), on, p, move |s| s.set_blocking(b.switch, !on)).label(format!("Block {}", b.name)), p)
        })
        .collect();
    if let Some(c) = privacy::choice(prefs::SHIELD_SITES) {
        let on = c.switch.on(&s.core.disk);
        rows.push(setting_row(
            c.name,
            c.note,
            switch("shield-sites".into(), on, p, move |s| {
                s.core.set_shield_sites(!on);
            })
            .label(c.name),
            p,
        ));
    }
    group(rows, p)
}

/// One kept choice: the site, what is kept, and the way to forget it.
fn kept(key: String, site: &str, value: String, undo: &'static str, p: &Palette, act: impl Fn(&mut State) + 'static) -> El {
    let button = row()
        .key(key)
        .role("button")
        .label(format!("{undo}: {site}"))
        .focusable(true)
        .h(26.0)
        .px(space::S5)
        .radius(radius::BUTTON)
        .center_y()
        .fill(p.press)
        .hover_fill(p.line)
        .on_press(move |s: &mut State| act(s))
        .child(text(undo).font(type_::LABEL).color(p.ink));
    row()
        .w_full()
        .min_h(36.0)
        .gap(space::S5)
        .center_y()
        .child(text(bounded_title(site)).font(TITLE).color(p.ink).truncate().grow(1.0).shrink().min_w(0.0))
        .child(text(value).font(type_::LABEL).color(p.ink_faint))
        .child(button)
}

/// Every list of kept choices that holds something; the site card is where they are made.
pub fn sites(s: &State, p: &Palette) -> Vec<El> {
    let Some((private, id)) = s.model.profile() else { return Vec::new() };
    let store = s.core.store(private);
    let mut lists: Vec<(&str, Vec<El>)> = Vec::new();

    let mut overrides = store.site_overrides(id).unwrap_or_default();
    overrides.sort();
    let rows = overrides.into_iter().map(|(host, level)| {
        let h = host.clone();
        kept(format!("override-{host}"), &host, level.label().into(), "Remove", p, move |s| s.remove_override(&h))
    });
    lists.push(("Shield level by site", rows.collect()));

    let rows = store.paused_sites(id).unwrap_or_default().into_iter().map(|host| {
        let h = host.clone();
        kept(format!("paused-{host}"), &host, "Not blocked".into(), "Turn On", p, move |s| s.pause_site(&h, false))
    });
    lists.push(("Blocking turned off", rows.collect()));

    let zooms = store.site_zooms(id).unwrap_or_default();
    let many = zooms.len() > 1;
    let mut rows: Vec<El> = zooms
        .into_iter()
        .map(|(host, zoom)| {
            let h = host.clone();
            kept(format!("zoom-{host}"), &host, format!("{:.0}%", zoom * 100.0), "Reset", p, move |s| s.forget_zoom(Some(&h)))
        })
        .collect();
    if many {
        rows.push(setting_row("Every saved zoom", "", action_button("zoom-all", "Reset All…", p, reset_zooms), p));
    }
    lists.push(("Zoom", rows));

    let rows = store.muted_sites(id).unwrap_or_default().into_iter().map(|host| {
        let h = host.clone();
        kept(format!("muted-{host}"), &host, String::new(), "Unmute", p, move |s| s.unmute_site(&h))
    });
    lists.push(("Muted sites", rows.collect()));

    let rows = browser_core::permissions::list(store, id).into_iter().map(|a| {
        let value = format!("{}: {}", a.label, if a.allowed { "allowed" } else { "blocked" });
        kept(format!("answer-{}-{}", a.origin, a.kind), &a.site, value, "Forget", p, move |s| s.set_permission(private, &a.origin, &a.kind, None))
    });
    lists.push(("Permissions and pop-ups", rows.collect()));

    if !private {
        let rows = store.cert_exceptions(id).unwrap_or_default().into_iter().map(|(host, port, fingerprint)| {
            let short = format!("SHA-256 {}…", fingerprint.get(..16).unwrap_or(&fingerprint).to_ascii_uppercase());
            kept(format!("certificate-{host}-{port}"), &format!("{host}:{port}"), short, "Remove", p, move |s| s.remove_cert_exception(&host, port))
        });
        lists.push(("Trusted certificates", rows.collect()));
        let rows = store.zapped_elements(id).unwrap_or_default().into_iter().map(|(host, selector)| {
            let shown = bounded_title(&selector);
            kept(format!("hidden-{host}-{selector}"), &host.clone(), shown, "Show Again", p, move |s| s.unhide(&host, Some(&selector)))
        });
        lists.push(("Hidden elements", rows.collect()));
        let rows = store.site_scripts(id).unwrap_or_default().into_iter().filter(|script| script.enabled).map(|script| {
            let host = script.host.clone();
            kept(format!("script-{host}"), &script.host, String::new(), "Turn Off", p, move |s| s.enable_site_script(id, &host, false))
        });
        lists.push(("Site scripts turned on", rows.collect()));
        let rows = store.space_rules().unwrap_or_default().into_iter().filter_map(|r| {
            let space = s.model.spaces.iter().find(|sp| !sp.private && sp.space.id == r.space_id && sp.space.profile_id == id)?;
            let value = format!("Opens in {}", bounded_title(&space.space.name));
            Some(kept(format!("route-{}", r.id), &r.host_pattern, value, "Remove", p, move |s| drop(s.core.disk.delete_space_rule(r.id))))
        });
        lists.push(("Always open in a space", rows.collect()));
    }

    let scripts = browser_core::settings::site_scripts(&s.core.disk);
    let flip = switch("site-scripts".into(), scripts, p, move |s| s.set_site_scripts(!scripts)).label("Site scripts");
    let mut out =
        vec![heading("Sites", p).key("kept-for-sites"), group(vec![setting_row("Site scripts", browser_core::settings::SITE_SCRIPTS_NOTE, flip, p)], p)];
    lists.retain(|(_, rows)| !rows.is_empty());
    if lists.is_empty() {
        out.push(note("Sites", "No site has settings of its own yet. Click the shield beside an address to give it some.", p));
    }
    for (title, rows) in lists {
        out.push(text(title.to_owned()).font(type_::LABEL).color(p.ink_muted).px(space::S2).pt(space::S3));
        out.push(group(rows, p));
    }
    out
}

/// The switch for saved logins and what the shown profile saved; nothing where no page can fill one.
pub fn passwords(s: &State, p: &Palette) -> Vec<El> {
    use browser_core::passwords::{AUTOFILL, NOTE};
    if !crate::passwords::AVAILABLE {
        return Vec::new();
    }
    let on = AUTOFILL.on(&s.core.disk);
    let flip = switch("passwords".into(), on, p, move |s| s.set_switch(AUTOFILL, !on)).label("AutoFill passwords");
    let mut rows = vec![setting_row("AutoFill passwords", NOTE, flip, p)];
    if let Some(profile @ (private, id)) = s.model.profile()
        && let Some(imports) = s.core.manages_logins(private, id)
    {
        let name = s.core.disk.profile(id).map(|p| bounded_title(&p.name)).unwrap_or_default();
        let button = |key, label, import| action_button(key, label, p, move |s, _| s.manage_logins(profile, import));
        let acts = row().gap(space::S3).child(button("password-manage", "Manage…", false));
        let acts = acts.children(imports.then(|| button("password-import", "Import from Safari…", true)));
        rows.push(value_row("Saved passwords", &name, acts, p));
    }
    vec![heading("Passwords", p), group(rows, p)]
}

fn asked(s: &State, p: &Palette) -> El {
    let status = s.filters.as_ref().map(|w| w.status.summary()).unwrap_or_default();
    let updates = Some((s.updates.available(), privacy::UPDATE_CHECKS.on(&s.core.disk)));
    let translation = cfg!(all(target_os = "macos", feature = "translation"));
    let listed = settings_layout::connections(&settings_layout::Connections { filters: &status, updates, translation });
    let mut rows: Vec<El> = listed
        .into_iter()
        .map(|mut c| {
            // The shared words name the panes of Tarn's other clients.
            c.detail = c.detail.replace("in General", "in About").replace("Settings › Extensions & AI", "Settings › AI");
            c
        })
        .map(|c| match c.connection {
            Connection::FilterUpdates if shield::update::configured() => {
                let on = privacy::FILTER_UPDATES.on(&s.core.disk);
                setting_row(c.name, &c.detail, switch("filter-updates".into(), on, p, move |s| s.set_filter_updates(!on)).label(c.name), p)
            }
            Connection::Downloads => {
                let on = browser_core::theme_fetch::downloads_on(&s.core.disk);
                setting_row(c.name, &c.detail, switch("downloads-allowed".into(), on, p, move |s| s.set_extension_downloads(!on)).label(c.name), p)
            }
            _ => value_row(c.name, &c.detail, el(), p),
        })
        .collect();
    let time = prefs::CHROMIUM_NETWORK_TIME;
    let on = time.on(&s.core.disk);
    let flip = switch(time.key.into(), on, p, move |s| s.set_switch(time, !on)).label(prefs::NETWORK_TIME_TITLE);
    rows.push(setting_row(
        prefs::NETWORK_TIME_TITLE,
        &format!("Asks Google for the time when Chromium starts; Google sees your IP address.\n{}", prefs::NETWORK_TIME_NOTE),
        flip,
        p,
    ));
    group(rows, p)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::tests::fresh;

    fn settle(rt: &mut rune::Runtime<State>) {
        rt.invalidate();
        for _ in 0..60 {
            rt.frame(1.0 / 60.0);
        }
    }

    #[test]
    fn downloads_are_switched_off_here_and_every_zoom_goes_only_after_a_question() {
        let mut s = fresh();
        let (_, profile) = s.model.profile().unwrap();
        for host in ["a.test", "b.test"] {
            s.core.disk.set_site_zoom(profile, host, Some(1.5)).unwrap();
        }
        s.section = Section::Privacy;
        let mut rt = rune::Runtime::new(s, crate::settings::view, (900.0, 4000.0), rune::Env::new(true, 1.0));
        settle(&mut rt);
        rt.click("more-connections");
        settle(&mut rt);
        rt.click("downloads-allowed");
        assert!(!browser_core::theme_fetch::downloads_on(&rt.state.core.disk));
        settle(&mut rt);
        rt.click("downloads-allowed");
        assert!(browser_core::theme_fetch::downloads_on(&rt.state.core.disk));
        settle(&mut rt);
        rt.click("zoom-all");
        settle(&mut rt);
        assert_eq!(rt.state.core.disk.site_zooms(profile).unwrap().len(), 2, "asked first");
    }

    #[test]
    fn the_card_says_where_its_counts_stay() {
        assert!(counted(false).contains("never sent anywhere"));
        assert!(counted(true).contains("gone once the private space closes"));
    }
}
