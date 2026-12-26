//! What a space or profile is edited in: the card over its dot in the sidebar, and what is asked
//! before a space file is added or a profile's data goes.

use browser_core::space_share::{self, Shared};
use browser_core::type_scale::sentence_case;
use rune::{Align, Color, El, ScrollSpec, Side, Tx, col, el, row, spacer, text, text_input};
use shield::ShieldLevel;

use crate::design::{Palette, radius, size, space, text as type_};
use crate::keys::Command;
use crate::menus::{self, Entry, Item, pop};
use crate::state::spaces::{COLOURS, Editor, ICONS};
use crate::state::{Layout, Overlay, State, colour_hue};
use crate::tip::Tip;
use crate::views::{button, space_colour};

/// `Schedule::days` bits (Sunday is bit 0), Monday first.
const DAYS: [(&str, &str, u8); 7] =
    [("M", "Monday", 1), ("T", "Tuesday", 2), ("W", "Wednesday", 3), ("T", "Thursday", 4), ("F", "Friday", 5), ("S", "Saturday", 6), ("S", "Sunday", 0)];
const WIDTH: f32 = 328.0;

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
        .on_submit(|s: &mut State, _: &mut Tx| s.save_space_card())
}

fn boxed(field: El, p: &Palette) -> El {
    row().h(size::BUTTON + 2.0).px(space::S4).gap(space::S3).radius(radius::CONTROL).fill(p.hover).center_y().child(field)
}

fn label(word: &'static str, p: &Palette) -> El {
    text(word).font(type_::LABEL).color(p.ink_faint)
}

/// A labelled line of the card.
fn line(word: &'static str, control: El, p: &Palette) -> El {
    row().min_h(size::BUTTON).center_y().gap(space::S4).child(label(word, p)).child(spacer()).child(control)
}

fn chip(key: String, word: String, on: bool, p: &Palette) -> El {
    let chip = row().key(key).role("radio").checked(on).label(word.clone()).focusable(true).h(24.0).px(space::S4).radius(12.0).center_y();
    chip.fill(if on { p.accent.alpha(0.16) } else { p.hover })
        .hover_fill(p.press)
        .child(text(word).font(type_::LABEL).color(if on { p.accent } else { p.ink_muted }).truncate().max_w(140.0))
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
    row().center_y().child(dots).child(spacer()).child(boxed(own, p).w(92.0).child(swatch))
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
    grid
}

fn hour(h: u8) -> String {
    format!("{h:02}:00")
}

/// The days the space opens on its own, and from when to when.
fn schedule(e: &Editor, p: &Palette) -> El {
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
            .fill(if on { p.accent } else { p.hover })
            .hover_fill(if on { p.accent } else { p.press })
            .on_press(move |s: &mut State| change(s, |e| e.draft.schedule.days ^= 1 << bit))
            .child(text(short).font(type_::LABEL).color(if on { p.card } else { p.ink_muted }))
    }));
    let mut part = col().gap(space::S2).child(line("Open on", days, p));
    if plan.days != 0 {
        let turn = |h: u8, by: isize| (h as isize + by).rem_euclid(24) as u8;
        part = part
            .child(line("From", stepper("from", hour(plan.start), p, move |s, by| change(s, |e| e.draft.schedule.start = turn(e.draft.schedule.start, by))), p))
            .child(line("Until", stepper("until", hour(plan.end), p, move |s, by| change(s, |e| e.draft.schedule.end = turn(e.draft.schedule.end, by))), p));
    }
    part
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
    chips.extend(profiles.iter().map(|q| {
        let id = q.id;
        chip(format!("share-{id}"), q.name.clone(), e.draft.share == Some(id), p).on_press(move |s: &mut State| change(s, |e| e.draft.share = Some(id)))
    }));
    let part = col()
        .gap(space::S2)
        .child(line("Shield", stepper("profile-shield", e.draft.level.label().to_owned(), p, level), p))
        .child(line("Search", stepper("profile-search", ENGINES[e.draft.engine].name.to_owned(), p, engine), p))
        .child(label("Logins, cookies and site data", p))
        .child(row().flex_wrap().gap(space::S2).children(chips));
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
    let mut part = col().gap(space::S2).child(label("Profile", p)).child(row().flex_wrap().gap(space::S2).children(chips));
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
        part = part.child(boxed(name, p)).children(name_note(s, e, p)).child(dots.label("Profile colour")).child(fresh_profile(&profiles, e, p));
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

/// The card that makes or edits a space or profile, clear of the title bar in a window `height` tall.
pub fn card(s: &State, p: &Palette, dark: bool, height: f32) -> Option<El> {
    let e = s.editor.as_ref()?;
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
        .py(space::S5)
        .gap(space::S5 - space::S1)
        .radius(radius::float())
        .fill(p.float)
        .border(1.0, p.line)
        .shadow(12.0, 40.0, p.shadow)
        .directional_focus()
        .on_key_preview(crate::views::tab_in_card)
        .on_escape(|s: &mut State, _: &mut Tx| s.leave_card(Overlay::Space))
        .child(crate::views::outside(|s| s.leave_card(Overlay::Space)))
        .child(text(title).font(type_::STRONG).color(p.ink).mx(space::S5));
    let mut body = col().key("space-card-body").w_full().shrink().min_h(0.0).scroll(ScrollSpec::default()).px(space::S5).py(space::S1).gap(space::S5);
    if e.edits_profile() {
        let name = boxed(field(&e.profile, "profile-name", "Profile name", p, |e| &mut e.profile), p);
        body = body.child(name).children(name_note(s, e, p)).child(colours(e, p, dark));
    } else {
        if e.draft.editing.is_none() {
            body = body.child(profile(s, e, p, dark));
        }
        body = body
            .child(boxed(field(&e.name, "space-name", "Space name", p, |e| &mut e.name).select_all_on_focus(true), p))
            .child(colours(e, p, dark))
            .child(icons(e, p));
        if !e.draft.private {
            body = body.child(theme(s, e, p));
            // A new space has no row to keep a schedule in yet.
            if e.draft.editing.is_some() {
                body = body.child(schedule(e, p));
            }
        }
    }
    let ready = s.space_card_ready();
    let action = |key: &'static str, word: &'static str| {
        row().key(key).role("button").label(word).focusable(true).h(size::BUTTON).px(space::S5).radius(radius::CONTROL).center_y()
    };
    let save = action("space-save", "Save")
        .fill(p.accent)
        .opacity(if ready { 1.0 } else { 0.4 })
        .on_press(|s: &mut State| s.save_space_card())
        .child(text("Save").font(type_::BODY).color(p.card));
    let cancel = action("space-cancel", "Cancel").hover_fill(p.hover).on_press(|s: &mut State| s.leave_card(Overlay::Space));
    let cancel = cancel.child(text("Cancel").font(type_::BODY).color(p.ink_muted));
    let actions = row().px(space::S5).gap(space::S2).child(spacer()).child(cancel).child(save);
    let (at, side, align) = anchor(s);
    Some(card.child(body).child(actions).anchored_fit(at, side, align, space::S4).anchored_round().transition(pop(side, align)))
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
    let shared = !private && browser_core::profile_data::store_is_shared(&s.core.disk, id, &profile.data_store_uuid);
    let also = if shared && !cfg!(target_os = "macos") {
        " Cookies and site data shared with another profile are deleted there too."
    } else if shared {
        " Cookies and site data shared with another profile are deleted there too in WebKit tabs; in Chromium tabs they stay with the profile they are shared from."
    } else {
        ""
    };
    let detail =
        format!("Its spaces, tabs, history, cookies, site data and site settings are deleted.{also} Files you downloaded stay. This cannot be undone.");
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
