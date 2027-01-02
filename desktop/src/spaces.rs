// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a space or profile is edited in: the card over its dot in the sidebar, and what is asked
//! before a space file is added or a profile's data goes.

use browser_core::space_card::{SEPARATE, SEPARATE_NOTE, share_question};
use browser_core::space_share::{self, Shared};
use browser_core::tabs::SpaceRef;
use browser_core::type_scale::sentence_case;
use rune::{Align, Color, El, ScrollSpec, Side, Tx, col, el, row, spacer, text, text_input};
use shield::ShieldLevel;

use crate::design::{Palette, radius, size, space, text as type_};
use crate::keys::Command;
use crate::menus::{self, Entry, Item};
use crate::page_bar;
use crate::state::spaces::{COLOURS, Editor, ICONS};
use crate::state::{Layout, Overlay, State, colour_hue};
use crate::tip::Tip;
use crate::views::{button, space_colour};

/// `Schedule::days` bits (Sunday is bit 0), Monday first.
const DAYS: [(&str, &str, u8); 7] =
    [("M", "Monday", 1), ("T", "Tuesday", 2), ("W", "Wednesday", 3), ("T", "Thursday", 4), ("F", "Friday", 5), ("S", "Saturday", 6), ("S", "Sunday", 0)];
const WIDTH: f32 = 340.0;
/// The name's field and the icon beside it.
const HEAD: f32 = 44.0;

/// Where something about the shown space hangs: its dot, its button in the tab row, or the
/// toolbar while the sidebar is hidden.
pub fn anchor(s: &State) -> (String, Side, Align) {
    match s.layout {
        Layout::TopTabs => ("top-space".to_owned(), Side::Bottom, Align::End),
        Layout::Sidebar if s.sidebar || s.bar.peek.open => (format!("space-dot-{}", s.space()), Side::Top, Align::Center),
        Layout::Sidebar | Layout::Gestures => ("toolbar".to_owned(), Side::Bottom, Align::Start),
    }
}

/// The colour stored for a space or profile, a named one or the user's own.
pub fn shade(stored: &str, name: &str, dark: bool) -> Color {
    browser_core::space_card::color_rgb(stored, &[]).map_or_else(|| space_colour(colour_hue(stored, name), dark), Color::srgb)
}

fn field(edit: &rune::TextEdit, key: &'static str, label: &'static str, p: &Palette, at: fn(&mut Editor) -> &mut rune::TextEdit) -> El {
    text_input(edit, type_::BODY.lh(18.0))
        .key(key)
        .label(label)
        .single_line()
        .grow(1.0)
        .min_w(0.0)
        .color(p.ink)
        .caret_color(p.accent)
        .placeholder(label, p.ink_faint)
        .on_edit(move |s: &mut State| at(s.editor.as_mut().expect("a field of the open card")))
        .on_submit(save)
}

fn boxed(field: El, p: &Palette) -> El {
    row().h(size::BUTTON + 2.0).px(space::S4).gap(space::S3).radius(radius::CONTROL).fill(p.hover).center_y().child(field)
}

fn label(word: &'static str, p: &Palette) -> El {
    text(word).font(type_::LABEL).color(p.ink_faint)
}

/// A labelled line of the card.
fn line(word: &'static str, control: El, p: &Palette) -> El {
    row().min_h(size::TAB).center_y().gap(space::S4).child(text(word).font(type_::BODY).color(p.ink)).child(spacer()).child(control)
}

/// Lines that belong together, on one fill.
fn panel(lines: Vec<El>, p: &Palette) -> El {
    let mut panel = col().w_full().px(space::S4).py(space::S2).radius(radius::row()).fill(p.hover);
    for (i, line) in lines.into_iter().enumerate() {
        panel = panel.children((i > 0).then(|| el().w_full().h(1.0).fill(p.line))).child(line);
    }
    panel
}

/// The name's field beside the icon as it will look; a dot stands for none.
fn named(name: El, colour: &str, icon: Option<&'static str>, p: &Palette, dark: bool) -> El {
    let ink = if colour.is_empty() { p.ink } else { shade(colour, "", dark) };
    let face = match icon {
        Some(name) => crate::icons::glyph(name, 20.0, ink),
        None => el().size(14.0, 14.0).radius(7.0).fill(ink),
    };
    row()
        .gap(space::S4)
        .center_y()
        .child(el().size(HEAD, HEAD).radius(radius::row()).fill(ink.alpha(0.16)).center().child(face))
        .child(boxed(name, p).h(HEAD).px(space::S5).radius(radius::row()).grow(1.0).min_w(0.0))
}

fn chip(key: String, word: String, on: bool, p: &Palette) -> El {
    let chip = row().key(key).role("radio").checked(on).label(word.clone()).focusable(true).h(24.0).px(space::S4).radius(12.0).center_y();
    chip.fill(if on { p.ink } else { p.hover })
        .hover_fill(if on { p.ink } else { p.press })
        .child(text(word).font(type_::LABEL).color(if on { p.card } else { p.ink }).truncate().max_w(140.0))
}

/// A value with a step to either side of it.
fn stepper(key: &'static str, value: String, p: &Palette, step: impl Fn(&mut State, isize) + Clone + 'static) -> El {
    let back = step.clone();
    row()
        .gap(space::S1)
        .center_y()
        .child(button(format!("{key}-back"), "chevron-left", "Previous", p).size(22.0, 22.0).on_press(move |s: &mut State| back(s, -1)))
        .child(text(value).font(type_::BODY).color(p.ink).truncate().max_w(150.0))
        .child(button(format!("{key}-next"), "chevron-right", "Next", p).size(22.0, 22.0).on_press(move |s: &mut State| step(s, 1)))
}

fn change(s: &mut State, f: impl FnOnce(&mut Editor)) {
    if let Some(e) = &mut s.editor {
        f(e);
    }
}

/// Dots in a row, the side of one and the gap between two.
const DOTS: (usize, f32, f32) = (6, 24.0, space::S2);

/// The named colours in two rows the arrow keys move across, after "No Colour" where there may be none.
pub fn colour_dots(
    key: &'static str,
    current: &str,
    none: bool,
    (columns, cell, gap): (usize, f32, f32),
    p: &Palette,
    dark: bool,
    pick: impl Fn(&mut State, &'static str) + Clone + 'static,
) -> El {
    let names: Vec<&'static str> = none.then_some("").into_iter().chain(COLOURS.iter().copied()).collect();
    col().key(key).role("radiogroup").label("Colour").gap(gap).directional_focus().children(names.chunks(columns).map(|names| {
        row().gap(gap).children(names.iter().map(|&name| {
            let (word, dot) = match name {
                "" => ("No Colour".to_owned(), el().border(1.5, p.ink_faint)),
                _ => (sentence_case(name), el().fill(space_colour(colour_hue(name, name), dark))),
            };
            let pick = pick.clone();
            el().key(format!("{key}-{}", if name.is_empty() { "none" } else { name }))
                .role("radio")
                .checked(current == name)
                .label(word.clone())
                .tip(word, None)
                .focusable(true)
                .size(cell, cell)
                .radius(cell / 2.0)
                .center()
                .hover_fill(p.hover)
                .border(1.5, if current == name { p.ink_muted } else { Color::TRANSPARENT })
                .on_press(move |s: &mut State| pick(s, name))
                .child(dot.size(14.0, 14.0).radius(7.0))
        }))
    }))
}

fn colours(e: &Editor, p: &Palette, dark: bool) -> El {
    let current = if e.edits_profile() { &e.draft.profile_color } else { &e.draft.color };
    let dots = colour_dots("colour", current, true, DOTS, p, dark, |s, name| change(s, |e| e.pick_colour(name)));
    let own = field(&e.colour, "colour-hex", "#hex", p, |e| &mut e.colour).on_input_change(|s: &mut State, _| change(s, Editor::typed_colour));
    let swatch = el().size(12.0, 12.0).radius(6.0).fill(if current.starts_with('#') { shade(current, "", dark) } else { p.press });
    panel(vec![row().py(space::S2).center_y().child(dots).child(spacer()).child(boxed(own, p).w(96.0).child(swatch))], p)
}

fn icons(e: &Editor, p: &Palette) -> El {
    let mut grid = col().gap(space::S1);
    for names in ICONS.chunks(10) {
        grid = grid.child(row().gap(space::S1).children(names.iter().map(|&name| {
            let on = e.draft.icon == name;
            button(format!("icon-{name}"), name, name, p)
                .help("")
                .fill(if on { p.press } else { Color::TRANSPARENT })
                .on_press(move |s: &mut State| change(s, |e| name.clone_into(&mut e.draft.icon)))
        })));
    }
    panel(vec![grid.py(space::S2)], p)
}

fn hour(h: u8) -> String {
    format!("{h:02}:00")
}

/// The days the space opens on its own, and from when to when.
fn schedule(e: &Editor, p: &Palette) -> Vec<El> {
    let plan = e.draft.schedule;
    let days = row().gap(space::S1).children(DAYS.map(|(short, name, bit)| {
        let on = plan.days & (1 << bit) != 0;
        el().key(format!("day-{bit}"))
            .role("checkbox")
            .checked(on)
            .label(name)
            .focusable(true)
            .size(24.0, 24.0)
            .radius(12.0)
            .center()
            .fill(if on { p.ink } else { p.hover })
            .hover_fill(if on { p.ink } else { p.press })
            .on_press(move |s: &mut State| change(s, |e| e.draft.schedule.days ^= 1 << bit))
            .child(text(short).font(type_::LABEL).color(if on { p.card } else { p.ink_muted }))
    }));
    let mut lines = vec![line("Open On", days, p)];
    if plan.days != 0 {
        let turn = |h: u8, by: isize| (h as isize + by).rem_euclid(24) as u8;
        lines.push(line(
            "From",
            stepper("from", hour(plan.start), p, move |s, by| change(s, |e| e.draft.schedule.start = turn(e.draft.schedule.start, by))),
            p,
        ));
        lines.push(line("Until", stepper("until", hour(plan.end), p, move |s, by| change(s, |e| e.draft.schedule.end = turn(e.draft.schedule.end, by))), p));
    }
    lines
}

/// Why the profile's name cannot be saved, once it is more than empty.
fn name_note(s: &State, e: &Editor, p: &Palette) -> Option<El> {
    let others = s.core.disk.profiles().unwrap_or_default();
    let editing = e.draft.profile.filter(|_| e.edits_profile());
    let taken = others.iter().filter(|q| Some(q.id) != editing).map(|q| q.name.as_str());
    let note = browser_core::space_card::profile_name_note(&e.profile.text, taken)?;
    Some(text(note).font(type_::LABEL).color(p.danger).wrap())
}

/// What a new profile starts with: how it blocks, where it searches and whose website data it uses.
fn fresh_profile(profiles: &[store::Profile], e: &Editor, p: &Palette) -> El {
    use browser_core::command::ENGINES;
    let level = |s: &mut State, by: isize| {
        let all = ShieldLevel::ALL;
        change(s, |e| {
            let at = all.iter().position(|l| *l == e.draft.level).unwrap_or(0) as isize;
            e.draft.level = all[(at + by).rem_euclid(all.len() as isize) as usize];
        });
    };
    let engine = |s: &mut State, by: isize| change(s, |e| e.draft.engine = (e.draft.engine as isize + by).rem_euclid(ENGINES.len() as isize) as usize);
    let mut chips = vec![chip("share-none".into(), "Its own".into(), e.draft.share.is_none(), p).on_press(|s: &mut State| change(s, |e| e.draft.share = None))];
    chips.extend(profiles.iter().filter(|q| q.shield_level != ShieldLevel::Lockdown).map(|q| {
        let id = q.id;
        chip(format!("share-{id}"), q.name.clone(), e.draft.share == Some(id), p).on_press(move |s: &mut State| change(s, |e| e.draft.share = Some(id)))
    }));
    let lines = vec![
        line("Shield", stepper("profile-shield", e.draft.level.label().to_owned(), p, level), p),
        line("Search", stepper("profile-search", ENGINES[e.draft.engine].name.to_owned(), p, engine), p),
    ];
    let part =
        col().gap(space::S4).child(panel(lines, p)).child(label("Logins, cookies and site data", p)).child(row().flex_wrap().gap(space::S2).children(chips));
    match e.draft.share {
        Some(_) => part.child(text(browser_core::profiles::SHARE_NOTE).font(type_::LABEL).color(p.ink_muted).wrap()),
        None => part,
    }
}

/// The profile a new space belongs to; its cookies, history and Shield level come with it.
fn profile(s: &State, e: &Editor, p: &Palette, dark: bool) -> El {
    let profiles = s.core.disk.profiles().unwrap_or_default();
    let mut chips: Vec<El> = profiles
        .iter()
        .map(|q| {
            let id = q.id;
            chip(format!("in-profile-{id}"), q.name.clone(), e.draft.profile == Some(id), p).on_press(move |s: &mut State| pick_profile(s, Some(id)))
        })
        .collect();
    chips.push(chip("in-profile-new".into(), "New Profile".into(), e.draft.profile.is_none(), p).on_press(|s: &mut State| pick_profile(s, None)));
    let mut part = col().gap(space::S4).child(label("Profile", p)).child(row().flex_wrap().gap(space::S2).children(chips));
    if e.draft.profile.is_none() {
        let name = field(&e.profile, "profile-name", "Profile name", p, |e| &mut e.profile).on_input_change(|s: &mut State, _| {
            // The first space follows the profile's name until it gets one of its own.
            change(s, |e| {
                e.draft.name.clone_from(&e.name.text);
                e.draft.name_profile(e.profile.text.clone());
                e.name = rune::TextEdit::new(&e.draft.name);
            });
        });
        let dots = colour_dots("profile-colour", &e.draft.profile_color, false, DOTS, p, dark, |s, name| {
            change(s, |e| name.clone_into(&mut e.draft.profile_color));
        });
        part = part
            .child(named(name, &e.draft.profile_color, Some("person"), p, dark))
            .children(name_note(s, e, p))
            .child(panel(vec![dots.label("Profile colour").py(space::S2)], p))
            .child(fresh_profile(&profiles, e, p));
    }
    part
}

fn pick_profile(s: &mut State, id: Option<store::Id>) {
    let spaces = std::mem::take(&mut s.model.spaces);
    change(s, |e| {
        e.draft.name.clone_from(&e.name.text);
        e.draft.pick_profile(id, &spaces);
        e.name = rune::TextEdit::new(&e.draft.name);
        e.profile.focused = id.is_none();
    });
    s.model.spaces = spaces;
}

/// The theme the space shows in place of the one chosen in Settings.
fn theme(s: &State, e: &Editor, p: &Palette) -> El {
    use browser_core::theme_library::{space_choice, space_choices};
    let shown = space_choice(&space_choices(&s.core.disk), e.draft.theme.as_ref(), 0).map_or_else(|| "Default".to_owned(), |(_, name)| name.clone());
    let step = |s: &mut State, by: isize| {
        let choices = space_choices(&s.core.disk);
        change(s, |e| {
            if let Some((pick, _)) = space_choice(&choices, e.draft.theme.as_ref(), by) {
                e.draft.theme.clone_from(pick);
            }
        });
    };
    line("Theme", stepper("space-theme", shown, p, step), p)
}

/// Opens what else a new profile's first space can have.
fn more(p: &Palette) -> El {
    let open = row().key("space-more").role("button").label("Colour, Icon and Theme").focusable(true).w_full().h(size::TAB).px(space::S4);
    open.radius(radius::row())
        .center_y()
        .fill(p.hover)
        .hover_fill(p.press)
        .on_press(|s: &mut State| change(s, |e| e.more = true))
        .child(text("Colour, Icon and Theme").font(type_::BODY).color(p.ink))
        .child(spacer())
        .child(crate::icons::glyph("chevron-down", 12.0, p.ink_muted))
}

/// Whether the space keeps sign-ins of its own.
fn separate(e: &Editor, p: &Palette) -> El {
    let flip = crate::settings::switch("space-own-sign-ins".into(), e.draft.separate, p, |s| change(s, |e| e.draft.separate = !e.draft.separate));
    let words = text(SEPARATE).font(type_::BODY).color(p.ink).wrap().grow(1.0).min_w(0.0);
    col()
        .py(space::S2)
        .gap(space::S2)
        .child(row().center_y().gap(space::S4).child(words).child(flip.label(SEPARATE)))
        .child(text(SEPARATE_NOTE).font(type_::NOTE).color(p.ink_muted).wrap())
}

/// Saves the card. Sharing the sign-ins again deletes the space's own, so that is asked first.
fn save(s: &mut State, tx: &mut Tx) {
    if let Some(space) = s.save_space_card() {
        confirm_share(s, space, tx);
    }
}

/// Gives the shown space sign-ins of its own or asks before it shares its profile's again.
pub fn switch_separate(s: &mut State, tx: &mut Tx) {
    let Some(space) = s.model.current_space().filter(|space| !space.private).cloned() else { return };
    if space.space.data_store_uuid.is_some() && s.model.confined.is_none() { confirm_share(s, space, tx) } else { s.set_separate(&space, true) }
}

fn confirm_share(s: &mut State, space: SpaceRef, tx: &mut Tx) {
    let entries = vec![
        menus::more::words(share_question(&space.space.name)),
        Entry::Item(Item::new("share", "Delete and Share").icon("trash").destructive()),
        menus::more::cancel(),
    ];
    let (at, side, align) = anchor(s);
    menus::open(s, tx, at, side, align, 340.0, entries, move |s, picked, _| {
        if picked == "share" {
            s.set_separate(&space, false);
        }
    });
}

/// The card that makes or edits a space or profile, clear of the title bar in a window `height` tall.
pub fn card(s: &State, dark: bool, height: f32) -> Option<El> {
    let e = s.editor.as_ref()?;
    let p = &s.sheet_palette(WIDTH, dark);
    let p = &Palette { danger: if s.liquid() { s.sheet_ink(p.danger, WIDTH, dark) } else { p.danger }, ..*p };
    let title = match e.command {
        Command::EditSpace => "Edit Space",
        Command::EditProfile => "Edit Profile",
        Command::NewProfile => "New Profile",
        _ => "New Space",
    };
    let card = col()
        .key("space-card")
        .role("dialog")
        .label(title)
        .w(WIDTH)
        .max_h(height - 2.0 * size::HEADER)
        .py(space::S5 + space::S1)
        .gap(space::S5)
        .directional_focus()
        .on_key_preview(crate::views::tab_in_card)
        .on_escape(|s: &mut State, _: &mut Tx| s.leave_card(Overlay::Space))
        .child(crate::views::outside(|s| s.leave_card(Overlay::Space)));
    let card = s.glass(Some("space-card"), card, WIDTH, radius::float(), dark).child(text(title).font(type_::HEADER).color(p.ink).mx(space::S5));
    let mut body =
        col().key("space-card-body").w_full().shrink().min_h(0.0).scroll(ScrollSpec::default()).px(space::S5).py(space::S1).gap(space::S4 + space::S1);
    if e.edits_profile() {
        let name = field(&e.profile, "profile-name", "Profile name", p, |e| &mut e.profile);
        body = body.child(named(name, &e.draft.profile_color, Some("person"), p, dark)).children(name_note(s, e, p)).child(colours(e, p, dark));
    } else {
        if e.draft.editing.is_none() {
            body = body.child(profile(s, e, p, dark)).child(label("Space", p));
        }
        let name = field(&e.name, "space-name", "Space name", p, |e| &mut e.name).select_all_on_focus(true);
        body = body.child(named(name, &e.draft.color, ICONS.iter().find(|name| **name == e.draft.icon).copied(), p, dark));
        if e.draft.profile.is_none() && !e.more {
            body = body.child(more(p));
        } else {
            body = body.child(colours(e, p, dark)).child(icons(e, p));
            if !e.draft.private {
                let mut lines = vec![theme(s, e, p)];
                // A new space has no row to keep a schedule in yet.
                if e.draft.editing.is_some() {
                    lines.extend(schedule(e, p));
                }
                body = body.child(panel(vec![separate(e, p)], p)).child(panel(lines, p));
            }
        }
    }
    let ready = s.space_card_ready();
    let save = page_bar::done(s, "space-save", "Save", p, save).opacity(if ready { 1.0 } else { 0.4 });
    let cancel = page_bar::action("space-cancel", "Cancel", vec![page_bar::words("Cancel", p)], p, |s, _| s.leave_card(Overlay::Space));
    let actions = row().px(space::S5).gap(space::S2).child(spacer()).child(cancel).child(save);
    let (at, side, align) = anchor(s);
    Some(
        card.child(body)
            .child(actions)
            .anchored_fit(at, side, align, space::S4)
            .anchored_in("window")
            .anchored_round()
            .transition(menus::sheet_pop(s, side, align)),
    )
}

/// Says what a space file brings before anything is added.
pub fn confirm_import(s: &mut State, profile: store::Id, name: &str, shared: Vec<Shared>, tx: &mut Tx) {
    let plan = space_share::plan(&s.core.disk, profile, name, &shared);
    let mut entries = vec![Entry::Header(plan.title), menus::more::words(plan.detail)];
    if plan.updates {
        entries.push(Entry::Item(Item::new("update", plan.update)));
    }
    entries.extend([Entry::Item(Item::new("add", plan.add)), menus::more::cancel()]);
    let (at, side, align) = anchor(s);
    menus::open(s, tx, at, side, align, 380.0, entries, move |s, picked, _| {
        if picked != "cancel" {
            s.add_shared(profile, &shared, picked == "update");
        }
    });
}

/// Asks before everything in the profile goes; `at` is the button it was asked from.
pub fn confirm_delete_data(s: &mut State, at: Option<&str>, tx: &mut Tx) {
    let Some((private, id)) = s.model.profile() else { return };
    let Ok(profile) = s.core.store(private).profile(id) else { return };
    let shared = !private && {
        let mut used = profile.clone();
        browser_core::share_store(&s.core.disk, &mut used);
        browser_core::profile_data::store_is_held(&s.core.disk, id, &used.data_store_uuid)
    };
    let also = if shared { " Cookies and site data shared with another profile are deleted there too." } else { "" };
    let logins = if crate::passwords::AVAILABLE && !private { "saved passwords, " } else { "" };
    let detail =
        format!("Its spaces, tabs, history, cookies, {logins}site data and site settings are deleted.{also} Files you downloaded stay. This cannot be undone.");
    let entries = vec![
        Entry::Header(format!("Delete everything in the profile “{}”?", browser_core::text::bounded_title(&profile.name))),
        menus::more::words(detail),
        Entry::Item(Item::new("delete", "Delete Everything").icon("trash").destructive()),
        menus::more::cancel(),
    ];
    let (at, side, align) = at.map_or_else(|| anchor(s), |at| (at.to_owned(), Side::Bottom, Align::End));
    menus::open(s, tx, at, side, align, 340.0, entries, |s, picked, _| {
        if picked == "delete" {
            s.delete_profile_data();
        }
    });
}
