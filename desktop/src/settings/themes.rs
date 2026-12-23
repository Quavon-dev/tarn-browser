//! Settings › Themes: the gallery, the theme's details and colours, search bar effects, backdrops
//! and where more come from. A badge, a confirmation and Reset are security UI (threat model S29):
//! they keep Tarn's own colours whatever the theme.

use browser_core::effects;
use browser_core::text::bounded_title;
use browser_core::theme::{Scheme, ThemeRef};
use browser_core::theme_fetch::{self as fetch, Item as Official};
use browser_core::theme_library::{self as library, BackdropChoice, Card, EffectChoice, EffectRow};
use rune::{Align, Side};
use store::Id;

use super::*;
use crate::library::view::pill;
use crate::menus::{Entry, Item, open};
use crate::themes::library::{Asking, Kind};

const CARD_W: f32 = 142.0;
const GLASS_LOOK: &[(bool, &str)] = &[(false, "Frosted"), (true, "Clear")];

/// The Glass row of General › Appearance, while the window has any.
pub fn glass(s: &State, p: &Palette) -> Option<El> {
    (crate::views::GLASS && s.prefs.translucent).then(|| {
        let clear = library::LIQUID_CLEAR.on(&s.core.disk);
        let pick = dropdown("glass", GLASS_LOOK, clear, p, |s, v| s.save_look(|disk| library::set_liquid_clear(disk, v)));
        setting_row("Glass", "Frosted blurs what sits behind; clear lets more of it show.", pick, p)
    })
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
    out.push(row().key("themes").role("radiogroup").label("Themes").w_full().flex_wrap().gap(space::S4).children(cards.iter().enumerate().map(|(i, c)| {
        let mut on: Vec<&str> = Vec::new();
        on.extend((c.id == used[0]).then_some("Dark"));
        on.extend((c.id == used[1]).then_some("Light"));
        card(i, c, &on, c.id == focused, p, secure)
    })));
    if let Some(c) = cards.iter().find(|c| c.id == focused) {
        out.push(details(s, c, p, secure));
        out.extend(colours(s, c, p));
    }

    out.push(heading("Backdrop", p));
    let theme = if shown.plain { "Tarn's own theme leaves the start page bare." } else { "The theme's own backdrop, or its fog." };
    out.push(installables(
        s,
        "backdrop",
        [(BackdropChoice::Theme, "From theme", theme), (BackdropChoice::None, "None", "Nothing behind the start page.")],
        library::backdrop_rows(&s.core.disk),
        library::backdrop_choice(&s.core.disk),
        BackdropChoice::Installed,
        library::set_backdrop_choice,
        library::remove_backdrop,
        (p, secure),
    ));
    out.extend(library::backdrop_notice(&s.core.disk).map(|n| words(&n, secure.danger)));
    out.push(words("Behind the start page. One that reacts to the pointer sees it there only.", p.ink_faint));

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
    out.push(row().w_full().gap(space::S4).center_y().child(filled("theme-reset", "Reset Appearance", secure, |s, _| s.reset_look())).child(
        words("Tarn's own look. Holding Shift while Tarn opens also shows it, for that run.", secure.ink_muted).grow(1.0).shrink().min_w(0.0),
    ));
    out
}

fn words(message: &str, ink: Color) -> El {
    text(message.to_owned()).font(type_::LABEL.lh(17.0)).color(ink).wrap().px(space::S2)
}

/// A button that stands on its own.
fn filled(key: impl Into<String>, label: &str, p: &Palette, act: impl Fn(&mut State, &mut Tx) + 'static) -> El {
    pill(key, label, false, p, act).fill(p.hover).hover_fill(p.press)
}

/// A window in the theme's colours, its name and where it came from.
fn card(ix: usize, c: &Card, used: &[&str], focused: bool, p: &Palette, secure: &Palette) -> El {
    let plain = [ThemeRef::DARK, ThemeRef::LIGHT].contains(&c.id).then(|| crate::design::palette(c.scheme == Scheme::Dark));
    let [side, page, accent, ink] = plain.map_or_else(|| c.swatches.map(Color::srgba), |own| [own.backdrop, own.card, own.accent, own.ink]);
    let line = |w: f32, a: f32| el().h(3.0).w(w).radius(1.5).fill(ink.alpha(a));
    let window = row()
        .size(CARD_W - 2.0, 78.0)
        .padding(5.0)
        .gap(5.0)
        .fill(side)
        .child(col().w(32.0).pt(space::S3).gap(space::S2).child(el().h(9.0).w_full().radius(3.0).fill(ink.alpha(0.16))).child(line(22.0, 0.5)).child(line(26.0, 0.5)).child(line(18.0, 0.5)))
        .child(col().grow(1.0).h_full().radius(5.0).fill(page).padding(space::S4).gap(space::S2).child(line(42.0, 0.85)).child(line(58.0, 0.4)).child(line(50.0, 0.4)).child(spacer()).child(el().h(9.0).w(26.0).radius(4.5).fill(accent)));
    let badge = if used.is_empty() { c.badge.clone() } else { format!("{} · {}", used.join(" and "), c.badge) };
    let (id, scheme, withdrawn, warn) = (c.id.clone(), c.scheme, c.withdrawn, c.withdrawn);
    col()
        .key(format!("theme-card-{ix}"))
        .role("radio")
        .label(format!("{}, {badge}", c.name))
        .checked(!used.is_empty())
        .focusable(true)
        .w(CARD_W)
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
            el().size(CARD_W, 80.0)
                .radius(radius::CARD)
                .clip_rounded(radius::CARD)
                .border(if focused { 2.0 } else { 1.0 }, if focused { p.accent } else { p.line })
                .child(window),
        )
        .child(text(c.name.clone()).font(TITLE).color(p.ink).truncate().mt(space::S2))
        .child(text(badge).font(type_::LABEL).color(if warn { secure.danger } else { secure.ink_muted }).truncate())
}

fn details(s: &State, c: &Card, p: &Palette, secure: &Palette) -> El {
    let mut rows = Vec::new();
    let mut about = col().w_full().py(space::S4).gap(space::S1).child(text(c.name.clone()).font(STRONG).color(p.ink)).child(text(c.badge.clone()).font(type_::LABEL).color(secure.ink_muted));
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
        ways = ways.child(filled("theme-remove", "Remove…", p, move |s, tx| confirm_remove(s, "theme-remove", &format!("Remove “{name}”?"), tx, move |s| s.remove_theme(id))));
    }
    rows.push(ways);
    group(rows, p)
}

fn confirm_remove(s: &mut State, anchor: &str, question: &str, tx: &mut Tx, remove: impl Fn(&mut State) + 'static) {
    let entries = vec![Entry::Header(question.to_owned()), Entry::Item(Item::new("remove", "Remove").destructive()), Entry::Item(Item::new("cancel", "Cancel"))];
    open(s, tx, anchor, Side::Bottom, Align::End, 240.0, entries, move |s, picked, _| {
        if picked == "remove" {
            remove(s);
        }
    });
}

/// A field per colour of one of the user's own themes; Return or leaving it saves.
fn colours(s: &State, c: &Card, p: &Palette) -> Option<El> {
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
            .placeholder("#rrggbb", p.ink_faint)
            .on_edit(move |s: &mut State| s.themes.pane.colour(ix))
            .on_focus_change(move |s: &mut State, focused: bool, _: &mut Tx| {
                if !focused {
                    s.save_colour(ix);
                }
            })
            .on_submit(move |s: &mut State, _: &mut Tx| s.save_colour(ix));
        row()
            .w(284.0)
            .h(32.0)
            .gap(space::S4)
            .center_y()
            .child(el().size(18.0, 18.0).radius(9.0).fill(shown).border(1.0, p.line))
            .child(text(label).font(type_::LABEL).color(p.ink_muted).truncate().grow(1.0).min_w(0.0))
            .child(row().w(104.0).h(26.0).px(space::S4).radius(radius::CONTROL).fill(p.hover).center_y().child(input))
    };
    let grid = row().key("theme-colour-grid").w_full().py(space::S4).gap(space::S2).flex_wrap().children(s.themes.pane.colours.iter().enumerate().map(field));
    Some(col().w_full().gap(space::S4).child(heading("Colours", p)).child(group(vec![grid], p)).child(words("Text that would be hard to read is made readable.", p.ink_faint)))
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
    let mut rows: Vec<El> =
        fixed.into_iter().enumerate().map(|(ix, (value, name, note))| choice(ix, value, name, text(note.to_owned()).font(type_::LABEL).color(p.ink_faint).wrap(), true)).collect();
    for (ix, item) in installed.into_iter().enumerate() {
        let badge = text(item.badge.clone()).font(type_::LABEL).color(if item.withdrawn { secure.danger } else { secure.ink_muted });
        let (id, anchor, question) = (item.id, format!("{key}-remove-{ix}"), format!("Remove “{}”?", bounded_title(&item.name)));
        let away = filled(anchor.clone(), "Remove…", p, move |s, tx| confirm_remove(s, &anchor, &question, tx, move |s| s.save_look(|disk| remove(disk, id))));
        rows.push(row().w_full().gap(space::S4).center_y().child(choice(ix + 2, of(id), &item.name, badge, !item.withdrawn)).child(away));
    }
    group(rows, p).role("radiogroup")
}

/// Whether themes may style websites in the profile in front; a private space never lets them.
fn websites(s: &State, p: &Palette) -> Option<El> {
    let (_, id) = s.model.profile().filter(|(private, _)| !private)?;
    let name = bounded_title(&s.core.disk.profile(id).ok()?.name);
    let on = library::pages_on(&s.core.disk, id);
    let note = format!("In the {name} profile, for themes that bring them. Never in private spaces, burner tabs or at Lockdown; pages pick up a change as they load.");
    let flip = switch("theme-pages".into(), on, p, move |s| s.save_look(|disk| library::set_pages(disk, id, !on)));
    Some(col().w_full().gap(space::S4).child(heading("Websites", p)).child(group(vec![setting_row("Theme styles on websites", &note, flip, p)], p)))
}

/// Official themes, effects and backdrops the user has, and a check the user asks for.
fn official(s: &State, p: &Palette) -> Option<El> {
    if !fetch::catalog_configured() || !fetch::any_official(&s.core.disk) {
        return None;
    }
    let label = if s.themes.pane.asking == Some(Asking::Catalog) { "Asking…" } else { "Check for Updates" };
    let mut rows =
        vec![setting_row("Updates", "Tarn asks GitHub for the official list only when you click.", filled("theme-catalog", label, p, |s, _| s.fetch_theme_catalog()), p)];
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
        .radius(radius::CARD)
        .fill(p.float)
        .border(1.0, p.line)
        .child(text(title).font(STRONG).color(p.ink).wrap());
    c = c.children(lines.iter().map(|l| text(l.clone()).font(type_::LABEL.lh(17.0)).color(p.ink_muted).wrap()));
    c.child(buttons)
}

fn buttons(yes: El, no: El) -> El {
    row().pt(space::S2).gap(space::S3).child(spacer()).child(no).child(yes)
}

fn pending(s: &State, p: &Palette) -> Option<El> {
    let pending = s.themes.pane.pending.as_ref()?;
    let yes = filled("theme-install", if pending.existing.is_some() { "Update" } else { "Install" }, p, |s, _| s.confirm_pending());
    Some(sheet(pending.title(), &pending.lines, buttons(yes, pill("theme-cancel", "Cancel", false, p, |s, _| s.themes.pane.pending = None)), p))
}

fn offer(s: &State, p: &Palette) -> Option<El> {
    let offer = s.themes.pane.offer.shown()?;
    let (title, lines, label) = fetch::store_sheet(&offer.entry);
    let token = offer.token.clone();
    let yes = filled("theme-offer", label, p, move |s, _| s.confirm_offer(&token));
    Some(sheet(title, &lines, buttons(yes, pill("theme-offer-cancel", "Cancel", false, p, |s, _| s.themes.pane.offer.clear())), p))
}
