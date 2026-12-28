// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The profile with its Shield card, the spaces and the snapshots.

use browser_core::prefs::SHIELD_SITES;
use browser_core::settings_layout::{self as layout, SiteSection, in_sections};
use browser_core::shield_card::{self, NUMBERS, days_text, thousands};
use browser_core::space_card::{self, PROFILE_COLORS, SpaceDraft};
use browser_core::space_share;
use browser_core::tabs::{Deletion, SpaceRef};
use browser_core::text::bounded_title;
use browser_core::theme::ThemeRef;
use browser_core::theme_library as library;
use serde_json::{Value, json};
use store::{Id, Profile};

use super::privacy::levels;
use super::rows::{self, act, acts, block, call, choice, drafts, field, form, item, menu, opens, option, saves, says, sends, small, with};
use super::writing::NEW;
use super::{Ctx, Open, asks, back, done, forget, index, refuse, share_file, show, text};
use crate::clock::Change;
use crate::data::Platform;
use crate::session::{Out, Session};
use crate::shell::Shell;
use crate::state::color;

pub(crate) const SHARED: &str = "A profile keeps its own cookies and website data; its spaces share them unless you keep their sign-ins separate.";
const CARD_FILE: &str = "Tarn Shield card.svg";
const CARD_FAILED: &str = "Tarn could not share the card.";
const FILE_FAILED: &str = "Tarn could not share the file.";
const WEEKDAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
/// The icons a space can have, named as the drawings are.
const ICONS: [&str; 20] = [
    "house",
    "briefcase",
    "code",
    "book-open",
    "graduation-cap",
    "flask-conical",
    "palette",
    "music",
    "gamepad-2",
    "shopping-cart",
    "plane",
    "heart",
    "star",
    "coffee",
    "camera",
    "globe",
    "wallet",
    "dumbbell",
    "sparkles",
    "user",
];
pub(super) const FORM: &str = "space";
pub(super) const EDIT: &str = "profile";
pub(super) const SNAPSHOT: &str = "snapshot";

/// How a drawing or colour is read out: "graduation-cap" as "Graduation Cap", "gamepad-2" as "Gamepad".
fn spoken(name: &str) -> String {
    let words = name.split('-').filter(|word| !matches!(*word, "2" | "open" | "conical"));
    words.map(|word| word[..1].to_uppercase() + &word[1..]).collect::<Vec<_>>().join(" ")
}

fn glyph(icon: &str) -> &str {
    match icon {
        "user" => "person",
        icon if ICONS.contains(&icon) => icon,
        _ => ICONS[0],
    }
}

fn paint(stored: &str) -> Option<String> {
    space_card::color_rgb(stored, &PROFILE_COLORS).map(|rgb| color(rgb << 8 | 0xff))
}

/// What a menu of the spaces offers besides switching: the space on screen, its file and the profiles.
pub(crate) fn space_menu<D: Platform>(s: &Shell<D>) -> Value {
    let runs = |label: &str, call: Value| json!({ "label": label, "call": call });
    let mut acts = Vec::new();
    if let Some(space) = s.model.current_space().filter(|space| !space.private) {
        acts.push(json!({ "label": "Edit Space…", "opens": space_page(space) }));
        acts.push(runs("Share Space…", call("shareSpace", json!({ "id": space.space.id }))));
        acts.push(runs("Share All Spaces…", call("shareSpaces", json!({}))));
        if s.can_add_space() {
            acts.push(runs("Import Space…", json!({ "do": "importSpace" })));
        }
    }
    let current = s.model.current_space().filter(|space| !space.private).map(|space| space.space.profile_id);
    let profiles = s
        .profiles()
        .into_iter()
        .filter(|p| !p.is_private)
        .map(|p| with(runs(&bounded_title(&p.name), call("profile", json!({ "id": p.id }))), json!({ "checked": current == Some(p.id) })));
    let manage = json!({ "label": "Manage Profiles…", "opens": "settings:profile" });
    json!({ "acts": acts, "profiles": { "label": "Profiles", "items": profiles.chain([manage]).collect::<Vec<_>>() } })
}

fn read_card<D: Platform>(s: &Shell<D>) -> Option<(shield_card::Card, bool)> {
    let (private, id) = s.model.profile()?;
    let store = s.core.store(private);
    let name = if private { "Private".to_owned() } else { engine::view_policy::title(&store.profile(id).ok()?.name) };
    shield_card::read(store, id, private, name, browser_core::now()).map(|card| (card, private))
}

/// Both sides of the Shield card, drawn and in words.
pub(crate) fn card_faces(card: &shield_card::Card) -> Value {
    let counts = card.counters.iter().map(|(name, n)| format!("{name}: {}", thousands((*n).max(0) as u64))).collect::<Vec<_>>().join(", ");
    json!({
        "spoken": format!("Shield card of {}: {counts}. Tap to turn.", card.name),
        "spokenBack": format!("Shield card, stamps side: {}. Tap to turn.", shield_card::stamps_text(&card.stamps)),
        "picture": shield_card::front_svg(card, true),
        "back": shield_card::back_svg(card),
    })
}

fn shield<D: Platform>(c: &Ctx<D>) -> Vec<Value> {
    let Some((card, private)) = read_card(c.s) else { return Vec::new() };
    let since = match (card.days, &card.since) {
        (Some(days), Some(since)) => format!("Protected for {} · since {since}", days_text(days)),
        _ if private => "Counts are deleted when the private space closes.".to_owned(),
        _ => "Counting starts with the first thing Shield stops.".to_owned(),
    };
    let numbers = card.counters.iter().zip(NUMBERS).map(|((_, n), label)| json!({ "value": thousands((*n).max(0) as u64), "label": label }));
    let own = json!({ "name": card.name, "numbers": numbers.collect::<Vec<_>>(), "since": since });
    let picture = with(card_faces(&card), own);
    let mut buttons = vec![with(act("Change Design", call("design", json!({}))), json!({ "glyph": "palette" }))];
    if !private {
        buttons.push(with(act("Share Card", call("shareCard", json!({}))), json!({ "glyph": "share" })));
    }
    vec![rows::row("shield", "shield", "", "", picture), acts("card", "", "", buttons)]
}

fn week<D: Platform>(c: &Ctx<D>) -> Vec<Value> {
    let Some((card, private)) = read_card(c.s) else { return Vec::new() };
    let days = shield_card::day_totals(&card.week);
    let total = thousands(days.iter().map(|(_, n)| n).sum::<i64>().max(0) as u64);
    let most = card.sites.iter().map(|(_, n)| *n).max().unwrap_or(0).max(1);
    let sites = card.sites.iter().map(|(host, n)| {
        let host = browser_core::command::host_tail(&engine::view_policy::title(host), 40);
        json!({ "host": host, "value": thousands((*n).max(0) as u64), "share": (*n).max(0) as f64 / most as f64 })
    });
    let kept = if private { "Counts are deleted when the private space closes." } else { "Counted on this device only and never sent anywhere." };
    let spoken = days.iter().map(|(day, n)| format!("{day} {}", thousands((*n).max(0) as u64))).collect::<Vec<_>>().join(", ");
    let days = days.iter().map(|(day, n)| json!({ "label": day, "value": n })).collect::<Vec<_>>();
    let week = rows::row(
        "week",
        "week",
        layout::fold_info(layout::Fold::Week).title,
        "",
        json!({ "total": format!("{total} protected"), "spoken": format!("Last 7 days: {total} protected. {spoken}"), "days": days, "sites": sites.collect::<Vec<_>>() }),
    );
    let mut out = vec![block("", kept, vec![week])];
    if card.sites.is_empty() && !SHIELD_SITES.on(&c.s.core.disk) {
        out.push(block("Most protected sites", "", vec![says("noSites", "muted", &in_sections(shield_card::sites_empty(&c.s.core.disk)))]));
    }
    out
}

/// The Shield card, or with an id the form of that profile.
pub(super) fn card<D: Platform>(c: &Ctx<D>, id: &str) -> Vec<Value> {
    if let Ok(id) = id.parse::<Id>() {
        return edit(c, id);
    }
    let mut blocks = vec![block("", "", shield(c)), block("", "", vec![levels(c)])];
    blocks.extend(week(c));
    blocks
}

/// What General shows of the profile: its card, spaces, the profiles and the sites it has settings for.
pub(super) fn overview<D: Platform>(c: &Ctx<D>) -> Vec<Value> {
    let s = c.s;
    let current = s.model.profile();
    let name = current.and_then(|(private, id)| s.core.store(private).profile(id).ok()).map(|p| p.name).unwrap_or_default();
    let card = with(
        opens("profile", if s.model.private() { "Private" } else { &name }, layout::info(layout::Pane::Profile).summary, "profile"),
        json!({ "glyph": "shield" }),
    );
    let profiles = s.profiles().into_iter().map(|p| {
        let mut value = Vec::new();
        value.extend((current == Some((p.is_private, p.id))).then_some("In use"));
        value.push(shield_card::motto(p.shield_level).0);
        let edit = json!({ "glyph": "pencil", "label": "Edit Profile", "opens": format!("profile:{}", p.id) });
        let row = with(
            rows::runs(&format!("profile:{}", p.id), &p.name, "", "person", call("profile", json!({ "id": p.id }))),
            json!({ "value": value.join(" · ") }),
        );
        with(row, json!({ "color": paint(&p.color), "acts": if p.is_private { Vec::new() } else { vec![edit] } }))
    });
    let entries = s
        .site_overrides()
        .into_iter()
        .map(|(host, _)| (SiteSection::Overrides, host))
        .chain(s.permissions().into_iter().map(|p| (SiteSection::Answers, p.site)))
        .chain(s.cert_exceptions().into_iter().map(|e| (SiteSection::Certificates, e.host)))
        .chain(s.space_rule_rows().into_iter().map(|(_, host, _)| (SiteSection::SpaceRules, host)))
        .collect::<Vec<_>>();
    let sites = layout::site_rows(entries);
    let mut listed: Vec<Value> = sites
        .iter()
        .take(layout::SITES_SHOWN)
        .map(|site| with(opens(&format!("site:{}", site.host), &site.host, &site.detail, "sites"), json!({ "glyph": "globe" })))
        .collect();
    if sites.len() > layout::SITES_SHOWN {
        listed.push(opens("allSites", &layout::all_sites_label(sites.len()), "", "sites"));
    }
    let mut blocks = vec![
        block("", "", vec![card]),
        block("", "", vec![with(opens("spaces", "Spaces", SHARED, "spaces"), json!({ "glyph": "layout-grid" }))]),
        block("Profiles", "", profiles.collect()),
    ];
    if !listed.is_empty() {
        blocks.push(block("Sites", "", listed));
    }
    blocks
}

pub(super) fn spaces<D: Platform>(c: &Ctx<D>) -> Vec<Value> {
    let s = c.s;
    let list = s.spaces().into_iter().map(|space| {
        let name = match (space.burner, space.private) {
            (true, _) => "Burner".to_owned(),
            (_, true) => "Private".to_owned(),
            _ => format!("{} — {}", space.name, space.profile),
        };
        let page = s.model.spaces.get(space.ix).map(space_page).unwrap_or_default();
        let edit = json!({ "glyph": "pencil", "label": format!("Edit {name}"), "opens": page });
        let own = s.model.spaces.get(space.ix).map(|s| &s.space);
        let mark = if space.private { "hand" } else { own.map_or(ICONS[0], |s| glyph(&s.icon)) };
        let note = if own.is_some_and(|s| s.data_store_uuid.is_some()) { space_card::SEPARATE_MARK } else { "" };
        let row = rows::runs(&page, &name, note, mark, call("space", json!({ "ix": space.ix })));
        let value = if space.ix == s.model.space_ix { Some("In use") } else { own.filter(|s| s.hidden).map(|_| "Hidden") };
        with(row, json!({ "color": own.and_then(|s| paint(&s.color)), "value": value, "acts": [edit] }))
    });
    let mut blocks = vec![block("", SHARED, list.collect())];
    if s.can_add_space() {
        let pick = json!({ "pick": { "kind": "file", "types": ["*/*"], "max": space_share::MAX_FILE } });
        blocks.push(block(
            "",
            "",
            vec![
                with(opens("new", "New Space", "", "space:new"), json!({ "glyph": "plus" })),
                with(rows::runs("import", "Import Space…", "", "folder-open", json!({ "do": "spaceFile" })), pick),
                rows::runs("shareAll", "Share All Spaces…", "", "share", call("shareSpaces", json!({}))),
            ],
        ));
    }
    if s.model.private() {
        return blocks;
    }
    let name = with(field("name", "Snapshot Name", c.open.draft(SNAPSHOT, "name").unwrap_or_default(), "Snapshot Name"), json!({ "live": true }));
    let save = act("Save Snapshot of This Space", call("saveSnapshot", json!({})));
    let snapshots = s.snapshots().into_iter().map(|snap| {
        let id = json!({ "id": snap.id });
        let restore = act("Restore", call("restoreSnapshot", id.clone()));
        item(
            &format!("snapshot:{}", snap.id),
            &snap.name,
            "Restore in a new space",
            vec![restore, small("trash", "Delete Snapshot".to_owned(), call("deleteSnapshot", id))],
        )
    });
    blocks.push(block("Snapshots", "", std::iter::once(form(SNAPSHOT, "", "", vec![name], vec![save])).chain(snapshots).collect()));
    blocks
}

const PRIVATE: &str = "private-";

/// The page of a space's form. It names the space by its id, as places move.
pub(crate) fn space_page(space: &SpaceRef) -> String {
    format!("space:{}{}", if space.private { PRIVATE } else { "" }, space.space.id)
}

/// Whether the page is about something only a private space holds.
pub(super) fn private_page(page: &str) -> bool {
    page.strip_prefix("space:").is_some_and(|id| id.starts_with(PRIVATE))
}

/// Where the space is that `space_page` names `id`.
pub(super) fn space_at<D: Platform>(s: &Shell<D>, id: &str) -> Option<usize> {
    let (private, id) = id.strip_prefix(PRIVATE).map_or((false, id), |id| (true, id));
    let id = id.parse::<Id>().ok()?;
    s.model.spaces.iter().position(|space| (space.private, space.space.id) == (private, id))
}

/// The space the open form describes: the stored one with what was picked and typed since.
fn space_draft<D: Platform>(s: &Shell<D>, open: &Open, id: &str) -> SpaceDraft {
    let mut draft = s.space_draft(space_at(s, id));
    let said = |name: &str| open.draft(FORM, name);
    if draft.editing.is_none() {
        if let Some(profile) = said("profile") {
            draft.pick_profile(profile.parse().ok(), &s.model.spaces);
        }
        if let Some(name) = said("profileName") {
            draft.name_profile(name.to_owned());
        }
        if let Some(color) = said("profileColor") {
            draft.profile_color = color.to_owned();
        }
    }
    for (to, name) in [(&mut draft.name, "name"), (&mut draft.icon, "icon"), (&mut draft.color, "color")] {
        if let Some(value) = said(name) {
            *to = value.to_owned();
        }
    }
    if draft.color == "#" {
        draft.color = said("custom").map_or_else(|| "#".to_owned(), |typed| space_card::custom_color(typed).unwrap_or_else(|| "#".to_owned()));
    }
    if let Some(separate) = said("separate") {
        draft.separate = separate == "1";
    }
    if let Some(theme) = said("theme") {
        draft.theme = ThemeRef::parse(theme);
    }
    let number = |name: &str| said(name).and_then(|n| n.parse::<u8>().ok());
    draft.schedule.days = number("days").unwrap_or(draft.schedule.days) & 0x7f;
    draft.schedule.start = number("start").filter(|h| *h < 24).unwrap_or(draft.schedule.start);
    draft.schedule.end = number("end").filter(|h| *h < 24).unwrap_or(draft.schedule.end);
    draft
}

fn swatches(key: &str, name: &str, label: &str, now: &str, extra: &[(&str, &str)]) -> Value {
    let named = extra.iter().map(|(value, label)| (*value, (*label).to_owned())).chain(PROFILE_COLORS.iter().map(|(name, _)| (*name, spoken(name))));
    let options =
        named.map(|(value, label)| with(option(&label, value == now, drafts(key, name, value)), json!({ "color": paint(value) }))).collect::<Vec<_>>();
    rows::row("swatches", name, label, "", json!({ "options": options }))
}

fn live(key: &str, name: &str, label: &str, value: &str, hint: &str) -> Value {
    let typed = with(field(name, label, value, hint), json!({ "live": true }));
    with(form(key, "", "", vec![typed], Vec::new()), json!({ "key": format!("{key}:{name}") }))
}

pub(super) fn space<D: Platform>(c: &Ctx<D>, id: &str) -> Vec<Value> {
    let s = c.s;
    let place = space_at(s, id);
    if place.is_none() && (id != NEW || !s.can_add_space()) {
        return Vec::new();
    }
    let draft = space_draft(s, c.open, id);
    let profiles = s.profiles();
    let new = draft.editing.is_none();
    let about = if new { space_card::NEW_SPACE_NOTE } else { "Rename the space, give it another colour, icon or theme, or schedule it." };
    let mut blocks = Vec::new();
    if new {
        let options = profiles
            .iter()
            .map(|p| with(option(&p.name, draft.profile == Some(p.id), drafts(FORM, "profile", &p.id.to_string())), json!({ "color": paint(&p.color) })))
            .chain([option("New Profile…", draft.profile.is_none(), drafts(FORM, "profile", "new"))]);
        blocks.push(block("", about, vec![menu("profile", "Profile", "", options.collect())]));
        if draft.profile.is_none() {
            let mut own = vec![live(FORM, "profileName", "Profile Name", &draft.profile_name, "")];
            let note = space_card::profile_name_note(&draft.profile_name, profiles.iter().map(|p| p.name.as_str()));
            own.extend(note.map(|note| says("profileNote", "warning", &note)));
            own.push(swatches(FORM, "profileColor", "Profile Colour", &draft.profile_color, &[]));
            blocks.push(block("New profile", "Starts empty, with its own logins, cookies, site data, history and bookmarks.", own));
        }
    }
    let label = if new { "Space Name" } else { "Name" };
    let mut look = vec![live(FORM, "name", label, &draft.name, "")];
    if !draft.private {
        let custom = draft.color.starts_with('#');
        let mut colors = swatches(FORM, "color", "Colour", &draft.color, &[("", "No Colour")]);
        let own = with(option("Custom Colour", custom, drafts(FORM, "color", "#")), json!({ "id": "custom", "color": paint(&draft.color).filter(|_| custom) }));
        if let Some(options) = colors["options"].as_array_mut() {
            options.push(own);
        }
        look.push(colors);
        if custom {
            let stored = if draft.color == "#" { "" } else { &draft.color };
            look.push(live(FORM, "custom", "Custom Colour", c.open.draft(FORM, "custom").unwrap_or(stored), "#3a7bd5"));
        }
    }
    let icons = ICONS.map(|name| {
        with(
            option(&spoken(name), name == draft.icon || draft.icon.is_empty() && name == ICONS[0], drafts(FORM, "icon", name)),
            json!({ "glyph": glyph(name) }),
        )
    });
    look.push(rows::row("icons", "icon", "Icon", "", json!({ "options": icons })));
    blocks.push(block("", if new { "" } else { about }, look));
    if !draft.private {
        let choices = library::space_choices(&s.core.disk);
        let shown = library::space_choice(&choices, draft.theme.as_ref(), 0).map(|(id, _)| id.clone());
        let options = choices.iter().map(|(id, name)| {
            let key = id.as_ref().map(ThemeRef::key).unwrap_or_default();
            option(name, shown.as_ref() == Some(id), drafts(FORM, "theme", &key))
        });
        blocks.push(block("", "", vec![menu("theme", "Theme", "", options.collect())]));
        let turn = |on| drafts(FORM, "separate", if on { "1" } else { "" });
        blocks.push(block("", "", vec![rows::switch("separate", space_card::SEPARATE, space_card::SEPARATE_ONE_ENGINE, draft.separate, turn)]));
        if !new {
            blocks.push(schedule(&draft));
        }
    }
    let mut save = call("saveSpace", json!({ "space": id }));
    if draft.separation() == Some(false) {
        save = with(save, json!({ "shares": draft.store }));
    }
    let save = if new { sends("Create Space", save) } else { saves(FORM, "Save", save) };
    let ready = draft.color != "#" && draft.ready(&s.model.spaces, &profiles).is_some();
    let mut buttons = vec![with(save, json!({ "enabled": ready }))];
    if let Some((ix, space)) = place.and_then(|ix| Some((ix, s.model.spaces.get(ix)?))).filter(|(_, space)| !space.private) {
        let named = json!({ "id": space.space.id });
        buttons.push(act("Share Space…", call("shareSpace", named.clone())));
        if space.space.hidden || s.model.can_hide_space(ix) {
            let label = if space.space.hidden { "Show Space" } else { "Hide Space" };
            buttons.push(act(label, call("hideSpace", with(named.clone(), json!({ "on": !space.space.hidden })))));
        }
        if let Some(asked) = s.model.deletion(ix) {
            let named = with(named, json!({ "profile": asked.profile, "store": asked.store }));
            buttons.push(with(act("Delete Space…", call("deleteSpace", named)), json!({ "danger": true })));
        }
    }
    blocks.push(block("", "", vec![acts("save", "", "", buttons)]));
    blocks
}

fn schedule(draft: &SpaceDraft) -> Value {
    let at = draft.schedule;
    let days = [1usize, 2, 3, 4, 5, 6, 0].map(|day| {
        let bit = 1u8 << day;
        option(WEEKDAYS[day], at.days & bit != 0, drafts(FORM, "days", &(at.days ^ bit).to_string()))
    });
    let hours = |name: &str, now: u8| (0..24u8).map(|h| option(&format!("{h:02}:00"), h == now, drafts(FORM, name, &h.to_string()))).collect::<Vec<_>>();
    block(
        "Schedule",
        "On these days and hours each window switches to this space, unless you changed space in the last hour. No days, no schedule.",
        vec![
            with(choice("days", "Days", "", days.into()), json!({ "many": true })),
            menu("start", "From", "", hours("start", at.start)),
            menu("end", "To", if at.end <= at.start { "next day" } else { "" }, hours("end", at.end)),
        ],
    )
}

fn edit<D: Platform>(c: &Ctx<D>, id: Id) -> Vec<Value> {
    let (mine, others): (Vec<Profile>, Vec<Profile>) = c.s.profiles().into_iter().partition(|p| p.id == id);
    let Some(profile) = mine.first().filter(|p| !p.is_private) else { return Vec::new() };
    let name = c.open.draft(EDIT, "name").unwrap_or(&profile.name);
    let color = c.open.draft(EDIT, "color").unwrap_or(&profile.color);
    let taken = || others.iter().map(|p| p.name.as_str());
    let mut fields = vec![live(EDIT, "name", "Name", name, "")];
    fields.extend(space_card::profile_name_note(name, taken()).map(|note| says("note", "warning", &note)));
    fields.push(swatches(EDIT, "color", "Colour", color, &[]));
    let ready = space_card::valid_name(name, taken()).is_some();
    let mut buttons = vec![with(saves(EDIT, "Save", call("saveProfile", json!({ "id": id }))), json!({ "enabled": ready }))];
    if !others.is_empty() {
        buttons.push(with(act("Delete Profile…", call("deleteProfile", json!({ "id": id }))), json!({ "danger": true })));
    }
    vec![block("", "Rename the profile or give it another colour.", fields), block("", "", vec![acts("save", "", "", buttons)])]
}

pub(super) fn question<D: Platform>(s: &Shell<D>, act: &str, args: &Value) -> Option<Value> {
    Some(match act {
        "deleteSpace" => {
            let ix = s.model.spaces.iter().position(|sp| !sp.private && args["id"] == sp.space.id)?;
            let (question, detail) = if s.model.profile_deleted_with(ix).is_some() {
                (
                    "Delete this space and its profile?",
                    "The last space of its profile: deletes the profile too, with its spaces, tabs and history, and its cookies and website data unless another profile shares them.",
                )
            } else {
                ("Delete this space?", "The space and all its tabs are deleted.")
            };
            asks(question, &format!("{detail}{}", space_card::delete_note(&s.model.spaces[ix].space)), "Delete")
        }
        "saveSpace" if args["shares"].is_string() => {
            let space = s.model.spaces.get(space_at(s, text(args, "space"))?)?;
            asks("Share the profile's sign-ins again?", &space_card::share_question(&space.space.name), "Delete")
        }
        "deleteProfile" => {
            let detail = "Its spaces, tabs and history are deleted, and its cookies and website data unless another profile shares them.";
            asks("Delete this profile?", detail, "Delete")
        }
        "deleteSnapshot" => asks("Delete this snapshot?", "Its saved tabs cannot be restored afterwards.", "Delete"),
        _ => return None,
    })
}

pub(super) fn run<D: Platform>(session: &mut Session<D>, page: &str, name: &str, args: &Value) -> Option<Out> {
    let id = args["id"].as_i64();
    let s = &session.shell;
    let snapshot = || s.snapshots().into_iter().find(|snap| Some(snap.id) == id);
    Some(match name {
        "design" => done(session, |s| {
            if let Some((private, id)) = s.model.profile() {
                s.core.store(private).new_shield_design(id).ok();
            }
        }),
        "shareCard" => {
            let (card, _) = read_card(s).filter(|(_, private)| !private)?;
            share_file(session, page, CARD_FILE, Ok(shield_card::front_svg(&card, true)), CARD_FAILED)
        }
        "profile" => {
            let ix = s.profile_space(id?)?;
            done(session, |s| _ = s.choose_space(ix, browser_core::now())).ask(show("page"))
        }
        "space" => {
            let ix = index(args, "ix");
            done(session, |s| _ = s.choose_space(ix, browser_core::now())).ask(show("page"))
        }
        "saveSpace" => {
            let id = text(args, "space");
            if id != NEW && space_at(s, id).is_none() {
                return Some(Out::default());
            }
            let mut draft = space_draft(s, session.settings.as_ref()?, id);
            // Leaving the page saves too, but only the user's yes deletes sign-ins, and only those the question was about.
            if draft.separation() == Some(false) && (args["confirmed"] != true || args["shares"].as_str() != draft.store.as_deref()) {
                draft.separate = true;
            }
            let (new, mut saved) = (draft.editing.is_none(), false);
            let out = done(session, |s| saved = draft.color != "#" && s.save_space(&draft));
            if !saved {
                return Some(out);
            }
            forget(session, FORM);
            if new { out.ask(show("page")) } else { back(out) }
        }
        "shareSpace" => {
            let space = s.model.spaces.iter().find(|sp| !sp.private && Some(sp.space.id) == id)?;
            let file = space_share::export(s.core.store(false), space).map_err(str::to_owned);
            let name = space_share::file_name(&space.space.name);
            share_file(session, page, &name, file, FILE_FAILED)
        }
        "shareSpaces" => match space_share::target(&s.model, &s.core.disk) {
            Some((profile, name)) => {
                let file = space_share::export_all(&s.core.disk, &s.model.spaces, profile).map_err(str::to_owned);
                share_file(session, page, &space_share::file_name_all(&name), file, FILE_FAILED)
            }
            None => {
                refuse(session, page, "Switch to a space of the profile to share its spaces.");
                Out::of(Change::Screen)
            }
        },
        "hideSpace" => {
            let id = id?;
            back(done(session, |s| s.set_space_hidden(false, id, args["on"] == true)))
        }
        "deleteSpace" => {
            let asked = Deletion { private: false, space: id?, profile: args["profile"].as_i64(), store: args["store"].as_str().map(str::to_owned) };
            forget(session, FORM);
            back(done(session, |s| s.delete_space_or_profile(&asked)))
        }
        "saveProfile" => {
            let id = id?;
            let stored = s.profiles().into_iter().find(|p| p.id == id && !p.is_private)?;
            let said = |name: &str| session.settings.as_ref().and_then(|open| open.draft(EDIT, name)).map(str::to_owned);
            let (name, color) = (said("name").unwrap_or(stored.name), said("color").unwrap_or(stored.color));
            let mut saved = false;
            let out = done(session, |s| saved = s.edit_profile(id, &name, &color));
            if !saved {
                return Some(out);
            }
            forget(session, EDIT);
            back(out)
        }
        "deleteProfile" => {
            let id = id?;
            forget(session, EDIT);
            back(done(session, |s| _ = s.delete_profile(id)))
        }
        "saveSnapshot" => {
            let typed = session.settings.as_mut().and_then(|open| open.drafts.remove(SNAPSHOT)).and_then(|mut d| d.remove("name")).unwrap_or_default();
            let named = Some(typed.trim().to_owned()).filter(|n| !n.is_empty());
            let name = named.or_else(|| s.model.current_space().map(|space| space.space.name.clone())).unwrap_or_default();
            done(session, |s| _ = s.save_snapshot(&name, browser_core::now()))
        }
        "restoreSnapshot" => {
            let saved = snapshot()?;
            done(session, |s| _ = s.restore_snapshot(&saved)).ask(show("page"))
        }
        "deleteSnapshot" => {
            let saved = snapshot()?;
            done(session, |s| s.delete_snapshot(&saved))
        }
        _ => return None,
    })
}
