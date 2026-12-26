//! Settings › Themes: the gallery, the theme's details and colours, search bar effects, backdrops
//! and where more come from. A badge, a confirmation and Reset are security UI (threat model S29):
//! they keep Tarn's own colours whatever the theme.

use browser_core::effects;
use browser_core::floating::Floating;
use browser_core::frame::{self, Preset};
#[cfg(target_os = "macos")]
use browser_core::prefs;
use browser_core::text::bounded_title;
use browser_core::theme::{Corners, Scheme, ThemeRef};
use browser_core::theme_fetch::{self as fetch, Item as Official};
use browser_core::theme_library::{self as library, BackdropChoice, Card, EffectChoice, EffectRow};
use rune::{Align, Side};
use store::Id;

use super::*;
use crate::library::view::pill;
use crate::menus::{Entry, Item, open};
use crate::safety::segments;
use crate::themes::library::{Asking, Kind};

/// Four fit beside each other.
const CARD: (f32, f32) = (138.0, 86.0);
const GLASS_LOOK: [(bool, &str); 2] = [(false, "Frosted"), (true, "Clear")];

/// Liquid Glass and how clear it is, where macOS has the material, and where the address field sits.
fn look(s: &State, p: &Palette, secure: &Palette) -> El {
    let mut rows = Vec::new();
    if library::system_glass() {
        let (on, clear) = (library::glass_on(&s.core.disk), library::LIQUID_CLEAR.on(&s.core.disk));
        let flip = switch("liquid-glass".into(), on, p, move |s| s.save_look(|disk| library::set_glass_on(disk, !on))).label("Liquid Glass");
        rows.push(setting_row("Liquid Glass", "Turn it off for solid colours in the whole browser.", flip, p));
        if on && cfg!(target_os = "macos") {
            let pick = segments("glass", &GLASS_LOOK, clear, p, |s, v, _| s.save_look(|disk| library::set_liquid_clear(disk, v)));
            rows.push(setting_row("Glass", "Frosted blurs what sits behind. Clear shows more of it, mostly in light.", pick, p));
        }
        if on {
            let strength = library::STRENGTHS.into_iter().min_by_key(|(v, _)| v.abs_diff(library::glass_strength(&s.core.disk))).map_or(0, |(v, _)| v);
            let pick = segments("glass-strength", &library::STRENGTHS, strength, p, |s, v, _| s.save_look(|disk| library::set_glass_strength(disk, v)));
            rows.push(setting_row("See-through", library::STRENGTH_NOTE, pick, p));
            rows.push(setting_row("Glass colour", library::TINT_NOTE, browsing::glass_tints(s, p), p));
        }
    }
    let corners = Corners::ALL.map(|c| (c, c.label()));
    let pick = segments("corners", &corners, library::picked_corners(&s.core.disk), p, |s, v, _| s.save_look(|disk| library::pick_corners(disk, v)));
    rows.push(setting_row("Corners", "Of panels, cards, rows and pages. Theme keeps the theme's own.", pick, p));
    let margin = frame::chosen(&s.core.disk);
    let presets = [(None, "Standard")].into_iter().chain(Preset::ALL.map(|f| (Some(f.margin()), f.label()))).collect::<Vec<_>>();
    let pick = segments("frame", &presets, margin.map(|m| Preset::of(m).margin()), p, |s, v, _| s.save_look(|disk| frame::choose(disk, v)));
    let liquid = library::system_glass() && library::glass_on(&s.core.disk);
    let note = match margin {
        _ if liquid => frame::GLASS_NOTE,
        Some(m) => Preset::of(m).note(),
        None => "A page fills the window; split pages keep a little room",
    };
    rows.push(setting_row("Frame", note, pick, p));
    if let Some(m) = margin.filter(|m| *m > 0) {
        let steps = frame::STEPS.map(|m| (m, format!("{m} pt")));
        let steps: Vec<_> = steps.iter().map(|(m, label)| (*m, label.as_str())).collect();
        let pick = segments("frame-thickness", &steps, frame::snap(m), p, |s, v, _| s.save_look(|disk| frame::choose(disk, Some(v))));
        rows.push(setting_row("Thickness", "The room between the page and the window.", pick, p));
    }
    #[cfg(target_os = "macos")]
    {
        let original = prefs::ORIGINAL_LOGO.on(&s.core.disk);
        let logos = [(false, prefs::LOGO_CHOICES[0]), (true, prefs::LOGO_CHOICES[1])];
        let pick = segments("logo", &logos, original, p, |s, v, _| {
            s.set_switch(prefs::ORIGINAL_LOGO, v);
        });
        rows.push(setting_row("Logo", "The app's icon in the Dock while Tarn runs.", pick, p));
    }
    rows.push(browsing::search_bar(s, p));
    let chosen = library::backdrop_choice(&s.core.disk);
    let name = backdrops(s).into_iter().find(|(c, ..)| *c == chosen).map_or_else(String::new, |(_, name, _)| name);
    let note = "What lies under the glass on the start page. One that reacts to the pointer sees it there only.";
    rows.push(setting_row("Backdrop", note, filled("backdrop", &name, p, backdrop_menu), p));
    let withdrawn = library::backdrop_notice(&s.core.disk).map(|n| words(&n, secure.danger));
    col().w_full().gap(space::S4).child(group(rows, p)).children(withdrawn)
}

/// The backdrops to choose from, by name, and whether each may be used.
fn backdrops(s: &State) -> Vec<(BackdropChoice, String, bool)> {
    let disk = &s.core.disk;
    let own = [(BackdropChoice::Lake, "Lake"), (BackdropChoice::Theme, "From theme"), (BackdropChoice::None, "None")];
    let installed =
        library::backdrop_rows(disk).into_iter().map(|b| (BackdropChoice::Installed(b.id), format!("{} · {}", bounded_title(&b.name), b.badge), !b.withdrawn));
    own.into_iter().skip(usize::from(!library::lake_offered(disk))).map(|(c, name)| (c, name.to_owned(), true)).chain(installed).collect()
}

fn backdrop_menu(s: &mut State, tx: &mut Tx) {
    let (all, chosen) = (backdrops(s), library::backdrop_choice(&s.core.disk));
    let mut entries: Vec<Entry> =
        all.iter().map(|(c, name, usable)| Entry::Item(Item::new(c.key(), name.as_str()).checked(*c == chosen).enabled(*usable))).collect();
    let installed: Vec<(Id, String)> =
        all.iter().filter_map(|(c, name, _)| if let BackdropChoice::Installed(id) = c { Some((*id, name.clone())) } else { None }).collect();
    if !installed.is_empty() {
        entries.push(Entry::Separator);
        entries.extend(installed.iter().map(|(id, name)| Entry::Item(Item::new(format!("remove:{id}"), format!("Remove {name}…")).destructive())));
    }
    open(s, tx, "backdrop", Side::Bottom, Align::End, 280.0, entries, move |s, picked, tx| {
        if let Some((id, name)) = installed.iter().find(|(id, _)| picked == format!("remove:{id}")) {
            let id = *id;
            confirm_remove(s, "backdrop", &format!("Remove the backdrop “{name}”?"), tx, move |s| s.save_look(|disk| library::remove_backdrop(disk, id)));
        } else if let Some((choice, ..)) = all.iter().find(|(c, ..)| c.key() == picked) {
            let choice = *choice;
            s.save_look(|disk| library::set_backdrop_choice(disk, choice));
        }
    });
}

pub fn blocks(s: &State, dark: bool, p: &Palette) -> Vec<El> {
    let secure = &s.secure_palette_in(dark);
    let pane = &s.themes.pane;
    let mut out: Vec<El> = Vec::new();
    out.extend(offer(s, secure));
    out.extend(pending(s, secure));
    let shown = s.shown_theme(dark);
    if s.themes.safe {
        out.push(words("Safe mode: Tarn started with its own theme because Shift was held. Quit and open it again to use yours.", secure.danger));
    }
    out.extend(shown.active.notice.as_ref().map(|n| words(n, secure.danger)));
    out.extend(pane.message.as_ref().map(|(error, m)| words(m, if *error { secure.danger } else { p.ink_muted }).key("theme-message").role("status")));

    let cards = s.theme_cards();
    let used = [(true, Scheme::Dark), (false, Scheme::Light)].map(|(_, scheme)| library::for_scheme(&s.core.disk, scheme, s.themes.safe).id);
    let focused = pane.focused.clone().filter(|f| cards.iter().any(|c| c.id == *f)).unwrap_or_else(|| used[usize::from(!dark)].clone());
    out.push(words("One theme for dark appearance and one for light. Click a theme to use it.", p.ink_faint));
    out.push(row().key("themes").role("radiogroup").label("Themes").w_full().flex_wrap().gap(space::S5).children(cards.iter().enumerate().map(|(i, c)| {
        let mut on: Vec<&str> = Vec::new();
        on.extend((c.id == used[0]).then_some("Dark"));
        on.extend((c.id == used[1]).then_some("Light"));
        card(s, i, c, &on, c.id == focused, p, secure)
    })));
    out.push(heading("Look", p));
    out.push(look(s, p, secure));
    if let Some(c) = cards.iter().find(|c| c.id == focused) {
        out.push(details(s, c, p, secure));
        out.extend(colours(s, c, p, secure.danger));
    }

    out.push(heading("Search bar effect", p));
    out.push(installables(
        s,
        "effect",
        [(EffectChoice::Theme, "From theme", "The theme's own effect, if it has one."), (EffectChoice::None, "None", "Nothing around the search field.")],
        library::effect_rows(&s.core.disk),
        library::effect_choice(&s.core.disk),
        EffectChoice::Installed,
        library::set_effect_choice,
        library::remove_effect,
        (p, secure),
    ));
    out.extend(shown.effect_notice.as_ref().map(|n| words(n, secure.danger)));
    if shown.effect.kind != effects::Effect::None && s.still() {
        out.push(words("Holds still while motion is reduced.", p.ink_faint));
    }

    out.extend(websites(s, p));
    out.extend(official(s, p));
    out.push(heading("Add", p));
    out.push(sources(s, p));
    out.push(
        row()
            .w_full()
            .gap(space::S4)
            .center_y()
            .child(filled("theme-reset", "Reset Appearance", secure, |s, _| s.reset_look()))
            .child(words("Tarn's own look. Holding Shift while Tarn opens also shows it, for that run.", secure.ink_muted).grow(1.0).shrink().min_w(0.0)),
    );
    out
}

fn words(message: &str, ink: Color) -> El {
    text(message.to_owned()).font(type_::NOTE.lh(17.0)).color(ink).wrap().px(space::S2)
}

/// A button that stands on its own.
fn filled(key: impl Into<String>, label: &str, p: &Palette, act: impl Fn(&mut State, &mut Tx) + 'static) -> El {
    pill(key, label, false, p, act).radius(radius::BUTTON).fill(p.hover).hover_fill(p.press)
}

/// The start page in the theme's colours: the lake with a sidebar, the search field and quick links.
fn on_lake(lake: &rune::Pixels, c: &Card) -> El {
    const SIDE: f32 = 28.0;
    let look = Floating::of(&c.tokens, c.scheme == Scheme::Light, true);
    let (bar, ink) = (Color::srgba(look.bar), Color::srgba(look.text));
    let line = |w: f32, a: f32| el().h(2.0).w(w).radius(1.0).fill(ink.alpha(a));
    let side = col()
        .pin(Some(2.0), None, Some(2.0), Some(2.0))
        .w(SIDE)
        .radius(4.0)
        .fill(bar)
        .padding(4.0)
        .gap(4.0)
        .child(line(20.0, 0.25))
        .children([14.0, 17.0, 12.0].map(|w| line(w, 0.55)));
    let links = row().gap(5.0).children((0..4).map(|_| el().size(6.0, 6.0).radius(2.0).fill(bar)));
    let start = col()
        .pin(None, Some(0.0), Some(0.0), Some(SIDE))
        .h(CARD.1 * 0.42)
        .items_center()
        .gap(6.0)
        .child(el().size(62.0, 7.0).radius(3.5).fill(bar))
        .child(links);
    let whole = |e: El| e.pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0));
    el().size(CARD.0 - 2.0, CARD.1 - 2.0).child(whole(el()).radius(radius::card()).pixels_fit(lake, rune::SurfaceFit::Stretch)).child(side).child(start)
}

/// A window in the theme's colours, its name and where it came from.
fn card(s: &State, ix: usize, c: &Card, used: &[&str], focused: bool, p: &Palette, secure: &Palette) -> El {
    let plain = [ThemeRef::DARK, ThemeRef::LIGHT].contains(&c.id).then(|| crate::design::palette(c.scheme == Scheme::Dark));
    let [side, page, accent, ink] = plain.map_or_else(|| c.swatches.map(Color::srgba), |own| [own.backdrop, own.card, own.accent, own.ink]);
    let line = |w: f32, a: f32| el().h(3.0).w(w).radius(1.5).fill(ink.alpha(a));
    let window = row()
        .size(CARD.0 - 2.0, CARD.1 - 2.0)
        .padding(5.0)
        .gap(5.0)
        .fill(side)
        .child(
            col()
                .w(32.0)
                .pt(space::S3)
                .gap(space::S2)
                .child(el().h(9.0).w_full().radius(3.0).fill(ink.alpha(0.16)))
                .child(line(22.0, 0.5))
                .child(line(26.0, 0.5))
                .child(line(18.0, 0.5)),
        )
        .child(
            col()
                .grow(1.0)
                .h_full()
                .radius(5.0)
                .fill(page)
                .padding(space::S4)
                .gap(space::S2)
                .child(line(42.0, 0.85))
                .child(line(58.0, 0.4))
                .child(line(50.0, 0.4))
                .child(spacer())
                .child(el().h(9.0).w(26.0).radius(4.5).fill(accent)),
        );
    let badge = if used.is_empty() { c.badge.clone() } else { format!("{} · {}", used.join(" and "), c.badge) };
    let (id, scheme, withdrawn, warn) = (c.id.clone(), c.scheme, c.withdrawn, c.withdrawn);
    col()
        .key(format!("theme-card-{ix}"))
        .role("radio")
        .label(format!("{}, {badge}", c.name))
        .checked(!used.is_empty())
        .focusable(true)
        .w(CARD.0)
        .gap(space::S1)
        .on_press(move |s: &mut State, _: &mut Tx| {
            if withdrawn {
                s.themes.pane.focused = Some(id.clone());
                s.themes.pane.message = Some((true, "This theme was withdrawn as unsafe and cannot be used. Remove it below.".into()));
            } else {
                s.choose_theme(id.clone(), scheme);
            }
        })
        .child(
            el().size(CARD.0, CARD.1)
                .radius(radius::card())
                .clip_rounded(radius::card())
                .border(if focused { 2.0 } else { 1.0 }, if focused { p.accent } else { p.line })
                .child(s.theme_picture(c, CARD.0, CARD.1).map_or(window, |lake| on_lake(&lake, c))),
        )
        .child(text(c.name.clone()).font(TITLE).color(p.ink).truncate().mt(space::S2))
        .child(text(badge).font(type_::LABEL).color(if warn { secure.danger } else { secure.ink_muted }).truncate())
}

fn details(s: &State, c: &Card, p: &Palette, secure: &Palette) -> El {
    let mut rows = Vec::new();
    let mut about = col()
        .w_full()
        .py(space::S4)
        .gap(space::S1)
        .child(text(c.name.clone()).font(STRONG).color(p.ink))
        .child(text(c.badge.clone()).font(type_::LABEL).color(secure.ink_muted));
    about = about.children(c.readable_note().map(|n| words(&n, p.ink_faint).px(0.0)));
    about = about.children(c.warnings.iter().take(5).map(|w| words(&bounded_title(w), p.ink_faint).px(0.0)));
    if c.warnings.len() > 5 {
        about = about.child(words(&format!("{} more notes", c.warnings.len() - 5), p.ink_faint).px(0.0));
    }
    rows.push(about);
    if let (Some(id), false) = (c.stored, c.hosts.is_empty()) {
        let on = c.page_css;
        let review = if c.unverified { "Nobody reviewed these styles; they may only change colours and fonts. " } else { "" };
        let note = format!("{review}{}", bounded_title(&format!("Sites: {}", c.hosts.join(", "))));
        let flip = switch("theme-page-css".into(), on, p, move |s| s.save_look(|disk| library::set_page_css(disk, id, !on)));
        rows.push(setting_row("Styles for websites", &note, flip, p));
    }
    let mut ways = row().w_full().py(space::S4).gap(space::S3).flex_wrap();
    if !c.withdrawn {
        let id = c.id.clone();
        let label = if c.editable { "Duplicate" } else { "Duplicate and Edit" };
        ways = ways.child(filled("theme-duplicate", label, p, move |s, _| s.duplicate_theme(&id)));
    }
    if let (Some(id), true) = (c.stored, c.editable) {
        let editing = s.themes.pane.editing == Some(id);
        ways = ways
            .child(filled("theme-colours", if editing { "Done with Colours" } else { "Edit Colours" }, p, move |s, _| {
                if s.themes.pane.editing.take() != Some(id) {
                    s.edit_colours(id);
                }
            }))
            .child(filled("theme-editor", "Edit in Text Editor", p, move |s, _| s.edit_css(id)));
    }
    if let (Some(id), Some(repo)) = (c.stored, c.repo_id) {
        let label = if s.themes.pane.asking == Some(Asking::Theme(id)) { "Asking…" } else { "Check for Updates" };
        ways = ways.child(filled("theme-update", label, p, move |s, _| s.check_theme(id, repo)));
    }
    if !c.withdrawn {
        let (id, name) = (c.id.clone(), c.name.clone());
        ways = ways.child(filled("theme-save", "Save as File…", p, move |s, tx| s.save_theme(id.clone(), &name, tx)));
    }
    if let Some(id) = c.stored {
        let name = bounded_title(&c.name);
        ways = ways.child(filled("theme-remove", "Remove…", p, move |s, tx| {
            confirm_remove(s, "theme-remove", &format!("Remove the theme “{name}”?"), tx, move |s| s.remove_theme(id))
        }));
    }
    rows.push(ways);
    group(rows, p)
}

fn confirm_remove(s: &mut State, anchor: &str, question: &str, tx: &mut Tx, remove: impl Fn(&mut State) + 'static) {
    let entries = vec![
        crate::menus::more::words(question.to_owned()),
        Entry::Item(Item::new("remove", "Remove").destructive()),
        Entry::Item(Item::new("cancel", "Cancel")),
    ];
    open(s, tx, anchor, Side::Bottom, Align::End, 240.0, entries, move |s, picked, _| {
        if picked == "remove" {
            remove(s);
        }
    });
}

/// A field per colour of one of the user's own themes; Return or leaving it saves.
fn colours(s: &State, c: &Card, p: &Palette, danger: Color) -> Option<El> {
    let id = s.themes.pane.editing.filter(|id| c.stored == Some(*id))?;
    let stored = s.own_colours(id);
    let field = |(ix, (name, edit)): (usize, &(&'static str, rune::TextEdit))| {
        let shown = stored.iter().find(|(n, _)| n == name).map_or(Color::TRANSPARENT, |(_, c)| Color::srgba(*c));
        let label = name.replace('-', " ");
        let input = text_input(edit, type_::BODY.lh(18.0))
            .key(format!("theme-colour-{name}"))
            .label(label.clone())
            .single_line()
            .grow(1.0)
            .min_w(0.0)
            .color(p.ink)
            .caret_color(p.accent)
            .placeholder("#rrggbb", p.ink_faint)
            .on_edit(move |s: &mut State| s.themes.pane.colour(ix))
            .on_focus_change(move |s: &mut State, focused: bool, _: &mut Tx| {
                if !focused {
                    s.save_colour(ix);
                }
            })
            .on_submit(move |s: &mut State, _: &mut Tx| s.save_colour(ix));
        let error = s.themes.pane.colour_error.as_ref().filter(|(at, _)| *at == ix);
        let line = row()
            .w_full()
            .h(32.0)
            .gap(space::S4)
            .center_y()
            .child(el().size(18.0, 18.0).radius(9.0).fill(shown).border(1.0, p.line))
            .child(text(label).font(type_::LABEL).color(p.ink_muted).truncate().grow(1.0).min_w(0.0))
            .child(row().w(104.0).h(26.0).px(space::S4).radius(radius::CONTROL).fill(p.hover).center_y().child(input));
        col().w(284.0).child(line).children(error.map(|(_, why)| words(why, danger).px(0.0).key("theme-colour-error").role("status")))
    };
    let grid = row().key("theme-colour-grid").w_full().py(space::S4).gap(space::S2).flex_wrap().children(s.themes.pane.colours.iter().enumerate().map(field));
    Some(
        col()
            .w_full()
            .gap(space::S4)
            .child(heading("Colours", p))
            .child(group(vec![grid], p))
            .child(words("Text that would be hard to read is made readable.", p.ink_faint)),
    )
}

type Choose<C> = fn(&store::Store, C) -> Result<(), String>;

#[allow(clippy::too_many_arguments)]
fn installables<C: Copy + PartialEq + 'static>(
    s: &State,
    key: &'static str,
    fixed: [(C, &str, &str); 2],
    installed: Vec<EffectRow>,
    chosen: C,
    of: fn(Id) -> C,
    choose: Choose<C>,
    remove: fn(&store::Store, Id) -> Result<(), String>,
    (p, secure): (&Palette, &Palette),
) -> El {
    let _ = s;
    let choice = |ix: usize, value: C, name: &str, note: El, usable: bool| {
        let on = usable && value == chosen;
        let dot = el().size(16.0, 16.0).radius(8.0).center().border(if on { 5.0 } else { 1.0 }, if on { p.accent } else { p.ink_faint });
        let r = row()
            .key(format!("{key}-{ix}"))
            .role("radio")
            .label(name.to_owned())
            .checked(on)
            .grow(1.0)
            .min_w(0.0)
            .min_h(ROW_H)
            .py(space::S3)
            .gap(space::S5)
            .center_y()
            .child(dot)
            .child(col().grow(1.0).min_w(0.0).gap(space::S1).child(text(name.to_owned()).font(TITLE).color(p.ink).truncate()).child(note));
        if usable { r.focusable(true).on_press(move |s: &mut State, _: &mut Tx| s.save_look(|disk| choose(disk, value))) } else { r.opacity(0.6) }
    };
    let mut rows: Vec<El> = fixed
        .into_iter()
        .enumerate()
        .map(|(ix, (value, name, note))| choice(ix, value, name, text(note.to_owned()).font(type_::NOTE).color(p.ink_faint).wrap(), true))
        .collect();
    for (ix, item) in installed.into_iter().enumerate() {
        let badge = text(item.badge.clone()).font(type_::LABEL).color(if item.withdrawn { secure.danger } else { secure.ink_muted });
        let (id, anchor, question) = (item.id, format!("{key}-remove-{ix}"), format!("Remove the {key} “{}”?", bounded_title(&item.name)));
        let away =
            filled(anchor.clone(), "Remove…", p, move |s, tx| confirm_remove(s, &anchor, &question, tx, move |s| s.save_look(|disk| remove(disk, id))));
        rows.push(row().w_full().gap(space::S4).center_y().child(choice(ix + 2, of(id), &item.name, badge, !item.withdrawn)).child(away));
    }
    group(rows, p).role("radiogroup")
}

/// Whether themes may style websites in the profile in front; a private space never lets them.
fn websites(s: &State, p: &Palette) -> Option<El> {
    let (_, id) = s.model.profile().filter(|(private, _)| !private)?;
    let name = bounded_title(&s.core.disk.profile(id).ok()?.name);
    let on = library::pages_on(&s.core.disk, id);
    let note =
        format!("In the {name} profile, for themes that bring them. Never in private spaces, burner tabs or at Lockdown; pages pick up a change as they load.");
    let flip = switch("theme-pages".into(), on, p, move |s| s.save_look(|disk| library::set_pages(disk, id, !on)));
    Some(col().w_full().gap(space::S4).child(heading("Websites", p)).child(group(vec![setting_row("Theme styles on websites", &note, flip, p)], p)))
}

/// Official themes, effects and backdrops the user has, and a check the user asks for.
fn official(s: &State, p: &Palette) -> Option<El> {
    if !fetch::catalog_configured() || !fetch::any_official(&s.core.disk) {
        return None;
    }
    let label = if s.themes.pane.asking == Some(Asking::Catalog) { "Asking…" } else { "Check for Updates" };
    let mut rows = vec![setting_row(
        "Updates",
        "Tarn asks GitHub for the official list only when you click.",
        filled("theme-catalog", label, p, |s, _| s.fetch_theme_catalog()),
        p,
    )];
    let index = crate::themes::library::catalog();
    let listed = index.map(|c| fetch::official_rows(&s.core.disk, &c)).unwrap_or_default();
    for (ix, r) in listed.into_iter().filter(|r| r.existing.is_some()).enumerate() {
        let (entry, existing): (Official, _) = (r.entry, r.existing);
        let control = match r.action {
            Some(label) => filled(format!("theme-official-{ix}"), label, p, move |s, _| s.install_theme_item(entry.clone(), existing)),
            None => text("Up to date").font(type_::LABEL).color(p.ink_faint),
        };
        rows.push(setting_row(&r.name, &r.detail, control, p));
    }
    Some(col().w_full().gap(space::S4).child(heading("Official", p)).child(group(rows, p)))
}

fn sources(s: &State, p: &Palette) -> El {
    let asking = s.themes.pane.asking == Some(Asking::Install);
    let repo = text_input(&s.themes.pane.repo, type_::BODY.lh(18.0))
        .key("theme-repo")
        .label("GitHub repository of a theme")
        .single_line()
        .grow(1.0)
        .min_w(0.0)
        .color(p.ink)
        .caret_color(p.accent)
        .placeholder("owner/repository", p.ink_faint)
        .on_edit(|s: &mut State| &mut s.themes.pane.repo)
        .on_submit(|s: &mut State, _: &mut Tx| s.fetch_repo());
    let from_github = row()
        .gap(space::S3)
        .center_y()
        .child(row().w(190.0).h(size::BUTTON).px(space::S4).radius(radius::CONTROL).fill(p.hover).center_y().child(repo))
        .child(filled("theme-github", if asking { "Asking…" } else { "Install" }, p, |s, _| s.fetch_repo()));
    let from_file = row()
        .gap(space::S3)
        .child(filled("add-theme", "Theme…", p, |s, tx| s.add_file(Kind::Theme, tx)))
        .child(filled("add-effect", "Effect…", p, |s, tx| s.add_file(Kind::Effect, tx)))
        .child(filled("add-backdrop", "Backdrop…", p, |s, tx| s.add_file(Kind::Backdrop, tx)));
    group(
        vec![
            setting_row(
                "Tarn's theme gallery",
                "Themes, search bar effects and backdrops, reviewed and signed by Tarn. Press Install there.",
                filled("theme-store", "Open", p, |s, _| s.new_tab(engine::tarn_ext::THEME_STORE_URL)),
                p,
            ),
            setting_row("From GitHub", "The theme.css of a repository's release. Tarn asks GitHub only when you click Install.", from_github, p),
            setting_row("From a file", "A .css file from someone else, marked Unverified.", from_file, p),
            setting_row("From the clipboard", "A theme you copied.", filled("theme-paste", "Paste Theme", p, |s, tx| s.paste_theme(tx)), p),
        ],
        p,
    )
}

/// A confirmation, on Tarn's own colours.
fn sheet(title: String, lines: &[String], buttons: El, p: &Palette) -> El {
    let mut c = col()
        .key("theme-confirm")
        .role("alertdialog")
        .label(title.clone())
        .w_full()
        .padding(space::S6)
        .gap(space::S4)
        .radius(radius::card())
        .fill(p.float)
        .border(1.0, p.line)
        .child(text(title).font(STRONG).color(p.ink).wrap());
    c = c.children(lines.iter().map(|l| text(l.clone()).font(type_::NOTE.lh(17.0)).color(p.ink_muted).wrap()));
    c.child(buttons)
}

fn buttons(yes: El, no: El) -> El {
    row().pt(space::S2).gap(space::S3).child(spacer()).child(no).child(yes)
}

fn pending(s: &State, p: &Palette) -> Option<El> {
    let pending = s.themes.pane.pending.as_ref()?;
    let yes = filled("theme-install", if pending.existing.is_some() { "Update" } else { "Install" }, p, |s, _| s.confirm_pending());
    Some(sheet(
        pending.title(),
        &pending.lines,
        buttons(yes, pill("theme-cancel", "Cancel", false, p, |s, _| s.themes.pane.pending = None).radius(radius::BUTTON)),
        p,
    ))
}

fn offer(s: &State, p: &Palette) -> Option<El> {
    let offer = s.themes.pane.offer.shown()?;
    let (title, lines, label) = fetch::store_sheet(&offer.entry);
    let token = offer.token.clone();
    let yes = filled("theme-offer", label, p, move |s, _| s.confirm_offer(&token));
    Some(sheet(title, &lines, buttons(yes, pill("theme-offer-cancel", "Cancel", false, p, |s, _| s.themes.pane.offer.clear()).radius(radius::BUTTON)), p))
}
