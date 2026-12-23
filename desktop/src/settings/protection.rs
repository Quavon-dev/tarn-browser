//! Privacy & Shield's cards: what is blocked, the Shield card, every choice kept for a site, and
//! the connections Tarn makes itself.

use browser_core::onboarding::privacy;
use browser_core::settings_layout::{self, Connection};
use browser_core::shield_card::{self, thousands};
use browser_core::text::bounded_title;

use super::*;

pub fn blocks(s: &State, p: &Palette) -> Vec<El> {
    let mut out = Vec::new();
    out.extend(card(s, p));
    out.push(heading("Blocking", p));
    out.push(blocking(s, p));
    out.push(note("Applies to every profile. Dangerous and adult sites are stopped whole, with a warning page; the other lists act inside pages.", p));
    out.extend(sites(s, p));
    out.push(heading("Connections Tarn makes", p));
    out.push(connections(s, p));
    out.push(note(settings_layout::CONNECTIONS_NOTE, p));
    out
}

fn note(words: &str, p: &Palette) -> El {
    text(words.to_owned()).font(type_::LABEL.lh(17.0)).color(p.ink_faint).wrap().w_full().px(space::S2)
}

/// The profile's Shield card: its counters, the last week and the sites most was stopped on.
fn card(s: &State, p: &Palette) -> Option<El> {
    let (private, id) = s.model.profile()?;
    let store = s.core.store(private);
    let name = bounded_title(&store.profile(id).ok()?.name);
    let card = shield_card::read(store, id, private, name, browser_core::now())?;
    let (level, motto) = shield_card::motto(card.level);
    let since = card.days.zip(card.since.as_deref()).map_or_else(|| "Kept until this space closes".to_owned(), |(d, s)| shield_card::protected_text(d, s));
    let head = row().gap(space::S5).center_y().child(glyph("shield-check", 26.0, p.accent)).child(
        col()
            .grow(1.0)
            .gap(space::S1)
            .child(text(format!("{level}: {}", motto.to_lowercase())).font(STRONG).color(p.ink))
            .child(text(since).font(type_::LABEL).color(p.ink_faint)),
    );
    let numbers = row().gap(space::S5).children(card.counters.iter().zip(shield_card::NUMBERS).map(|((_, n), what)| {
        col()
            .grow(1.0)
            .w(0.0)
            .gap(space::S1)
            .child(text(thousands((*n).max(0) as u64)).font(TextStyle::new(22.0, 600.0)).color(p.ink))
            .child(text(what).font(type_::LABEL).color(p.ink_faint))
    }));
    let days = shield_card::day_totals(&card.week);
    let most = days.iter().map(|(_, n)| *n).max().unwrap_or(0).max(1) as f32;
    let week = row().h(56.0).gap(space::S3).items_end().children(days.iter().map(|(day, n)| {
        let h = if *n > 0 { (*n as f32 / most * 36.0).max(3.0) } else { 2.0 };
        col()
            .grow(1.0)
            .gap(space::S2)
            .items_center()
            .label(format!("{} stopped", thousands((*n).max(0) as u64)))
            .child(el().w_full().h(h).radius(2.0).fill(if *n > 0 { p.accent } else { p.line }))
            .child(text(*day).font(TextStyle::new(10.0, 500.0)).color(p.ink_faint))
    }));
    let mut out = col().key("shield-card").w_full().padding(space::S6).gap(space::S6).radius(radius::CARD).fill(p.hover).child(head).child(numbers);
    if !days.is_empty() {
        out = out.child(week);
    }
    if card.sites.is_empty() {
        out = out.child(text(shield_card::sites_empty(store)).font(type_::LABEL).color(p.ink_faint).wrap());
    } else {
        out = out.child(col().gap(space::S3).children(card.sites.iter().map(|(host, n)| {
            row()
                .child(text(bounded_title(host)).font(type_::LABEL).color(p.ink_muted).truncate().grow(1.0).min_w(0.0))
                .child(text(thousands((*n).max(0) as u64)).font(type_::LABEL).color(p.ink_faint))
        })));
    }
    Some(out)
}

fn blocking(s: &State, p: &Palette) -> El {
    let mut rows: Vec<El> = browser_core::site::BLOCKING
        .iter()
        .map(|b| {
            let on = b.switch.on(&s.core.disk);
            setting_row(b.name, b.note, switch(b.switch.key.into(), on, p, move |s| s.set_blocking(b.switch, !on)).label(format!("Block {}", b.name)), p)
        })
        .collect();
    if let Some(c) = privacy::choice(browser_core::prefs::SHIELD_SITES) {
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
        .h(24.0)
        .px(space::S4)
        .radius(radius::CONTROL)
        .center_y()
        .hover_fill(p.press)
        .on_press(move |s: &mut State| act(s))
        .child(text(undo).font(type_::LABEL).color(p.ink_muted));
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
fn sites(s: &State, p: &Palette) -> Vec<El> {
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
        rows.push(kept("zoom-all".into(), "Every saved zoom", String::new(), "Reset All", p, |s| s.forget_zoom(None)));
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
            kept(format!("hidden-{host}-{selector}"), &host.clone(), shown, "Show Again", p, move |s| s.unhide(&host, &selector))
        });
        lists.push(("Hidden elements", rows.collect()));
        let rows = store.space_rules().unwrap_or_default().into_iter().filter_map(|r| {
            let space = s.model.spaces.iter().find(|sp| !sp.private && sp.space.id == r.space_id && sp.space.profile_id == id)?;
            let value = format!("Opens in {}", bounded_title(&space.space.name));
            Some(kept(format!("route-{}", r.id), &r.host_pattern, value, "Remove", p, move |s| drop(s.core.disk.delete_space_rule(r.id))))
        });
        lists.push(("Always open in a space", rows.collect()));
    }

    let mut out = vec![heading("Sites", p)];
    lists.retain(|(_, rows)| !rows.is_empty());
    if lists.is_empty() {
        out.push(note("No site has settings of its own yet. Click the lock beside an address to change what a site may do.", p));
    }
    for (title, rows) in lists {
        out.push(text(title.to_owned()).font(type_::LABEL).color(p.ink_muted).px(space::S2).pt(space::S3));
        out.push(group(rows, p));
    }
    out
}

fn connections(s: &State, p: &Palette) -> El {
    let status = s.filters.as_ref().map(|w| w.status.summary()).unwrap_or_default();
    let updates = Some((s.updates.available(), privacy::UPDATE_CHECKS.on(&s.core.disk)));
    let translation = cfg!(all(target_os = "macos", feature = "translation"));
    let listed = settings_layout::connections(&settings_layout::Connections { filters: &status, updates, translation });
    let rows = listed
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
            _ => setting_row(c.name, &c.detail, el(), p),
        })
        .collect();
    group(rows, p)
}
