// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeSet;
use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use store::{Id, Store};

use crate::backdrop::Scene;
use crate::effects::{Effect, Style};
use crate::prefs::Switch;
use crate::tabs::SpaceRef;
use crate::theme::{self, Active, Backing, Corners, Glass, Origin, Scheme, Selection, Source, ThemeRef, Tokens};

pub const REVOKED_SETTING: &str = "theme.revoked";
pub const REVOKED_REPOS_SETTING: &str = "theme.revoked_repos";
pub const SEARCH_EFFECT_SETTING: &str = "search_effect";
pub const BACKDROP_SETTING: &str = "backdrop";
pub const DESIGN_SETTING: &str = "design";
pub const CORNERS_SETTING: &str = "design.corners";
/// Classic's corners, apart from Glass's, so each design keeps its own.
pub const CLASSIC_CORNERS_SETTING: &str = "design.classic_corners";
pub const STRENGTH_SETTING: &str = "design.glass.strength";
pub const SEE_THROUGH: Switch = Switch { key: "design.see_through", default: false };
/// Liquid Glass in the system's clear style instead of frosted.
pub const LIQUID_CLEAR: Switch = Switch { key: "design.liquid.clear", default: false };
/// How clear Liquid Glass controls are, from 0 (tinted with the theme) to 100 (clear).
pub const LIQUID_CLEARNESS: u8 = 70;

pub fn revoked(store: &Store) -> String {
    store.setting(REVOKED_SETTING).ok().flatten().unwrap_or_default()
}

pub fn merge_revocations(store: &Store, list: &shield::revocations::Revocations) -> bool {
    let stored = revoked(store);
    let merged = shield::revocations::merge(&stored, list);
    let grew = merged != stored && store.set_setting(REVOKED_SETTING, &merged).is_ok();
    remember_withdrawn_repos(store);
    grew
}

pub fn merge_cached_bundle(store: &Store, dir: &Path) -> bool {
    let Ok(bundle) = shield::cache::read(dir, &shield::groups::public_key()) else { return false };
    let list = shield::revocations::of(&bundle);
    list.is_some_and(|list| merge_revocations(store, &list))
}

pub fn remember_withdrawn_repos(store: &Store) {
    let revoked = revoked(store);
    let stored = store.setting(REVOKED_REPOS_SETTING).ok().flatten().unwrap_or_default();
    let mut repos: BTreeSet<u64> = stored.lines().filter_map(|l| l.parse().ok()).collect();
    let before = repos.len();
    let themes = store.themes().unwrap_or_default().into_iter().map(|t| (t.repo_id, t.sha256));
    let effects = store.effects().unwrap_or_default().into_iter().map(|e| (e.repo_id, e.sha256));
    let backdrops = store.backdrops().unwrap_or_default().into_iter().map(|b| (b.repo_id, b.sha256));
    repos.extend(
        themes.chain(effects).chain(backdrops).filter(|(repo, sha)| *repo > 0 && shield::revocations::contains(&revoked, sha)).map(|(repo, _)| repo as u64),
    );
    if repos.len() != before {
        store.set_setting(REVOKED_REPOS_SETTING, &repos.iter().map(u64::to_string).collect::<Vec<_>>().join("\n")).ok();
    }
}

pub fn withdrawn(store: &Store, sha256: &str, repo_id: Option<u64>) -> bool {
    remember_withdrawn_repos(store);
    withdrawal_check(store)(sha256, repo_id)
}

fn withdrawal_check(store: &Store) -> impl Fn(&str, Option<u64>) -> bool {
    let (revoked, repos) = (revoked(store), store.setting(REVOKED_REPOS_SETTING).ok().flatten().unwrap_or_default());
    move |sha256, repo_id| shield::revocations::contains(&revoked, sha256) || repo_id.is_some_and(|id| repos.lines().any(|l| l == id.to_string()))
}

pub fn github_source(source: &str) -> Option<(u64, &str)> {
    let (id, name) = source.strip_prefix("github:")?.split_once(':')?;
    Some((id.parse().ok()?, name))
}

fn repo_of(row: &store::InstalledTheme) -> Option<u64> {
    u64::try_from(row.repo_id).ok().filter(|r| *r > 0)
}

pub fn current(store: &Store, system_light: bool, safe: bool) -> Active {
    let wanted = if safe { ThemeRef::DARK } else { Selection::load(store).active(system_light).clone() };
    resolved(store, &wanted)
}

fn resolved(store: &Store, id: &ThemeRef) -> Active {
    theme::resolve(store, id, &|sha, repo| withdrawn(store, sha, u64::try_from(repo).ok().filter(|r| *r > 0)))
}

/// The theme chosen for one appearance, for a shell that picks light or dark apart from the theme.
/// A choice made with Match system off sits in the dark slot whatever its scheme, so it counts for
/// its own; an appearance without a choice shows the built-in theme.
pub fn for_scheme(store: &Store, scheme: Scheme, safe: bool) -> Active {
    let own = if scheme == Scheme::Light { ThemeRef::LIGHT } else { ThemeRef::DARK };
    let load = |id: &ThemeRef| theme::resolve(store, id, &|sha, repo| withdrawn(store, sha, u64::try_from(repo).ok().filter(|r| *r > 0)));
    let selection = (!safe).then(|| Selection::load(store));
    let slots = selection.iter().flat_map(|s| match (s.match_system, scheme) {
        (false, _) => vec![&s.dark, &s.light],
        (true, Scheme::Light) => vec![&s.light],
        (true, Scheme::Dark) => vec![&s.dark],
    });
    slots.map(load).find(|a| a.parsed.meta.scheme == scheme).unwrap_or_else(|| load(&own))
}

/// Chooses `id` for the appearance it is made for and leaves the other one's theme alone.
pub fn choose(store: &Store, id: ThemeRef, scheme: Scheme) -> Result<(), String> {
    if !Selection::load(store).match_system {
        set_match_system(store, true)?;
    }
    select(store, id, scheme)
}

/// The theme `space` picked: `None` for "Default", a private space, or a key that names no theme.
pub fn space_pick(space: Option<&SpaceRef>) -> Option<ThemeRef> {
    space.filter(|s| !s.private).and_then(|s| ThemeRef::parse(s.space.theme_id.as_deref()?))
}

/// The theme a space shows in place of `current`, which keeps choosing between the dark and the
/// light theme under Match system. `None` when the space has no pick, in safe mode, or when the
/// pick is gone, unreadable or withdrawn: the space then shows the chosen theme.
pub fn for_space(store: &Store, pick: Option<&ThemeRef>, safe: bool) -> Option<Active> {
    let pick = pick.filter(|_| !safe)?;
    Some(resolved(store, pick)).filter(|a| a.notice.is_none())
}

/// What a space can show: "Default" (the theme chosen in Settings), then each theme not withdrawn.
pub fn space_choices(store: &Store) -> Vec<(Option<ThemeRef>, String)> {
    let themes = cards(store).into_iter().filter(|c| !c.withdrawn).map(|c| (Some(c.id), c.name));
    std::iter::once((None, SPACE_DEFAULT.to_owned())).chain(themes).collect()
}

pub const SPACE_DEFAULT: &str = "Default";

/// The choice `by` steps away from `pick` in `space_choices`, wrapping; a pick not listed shows as
/// Default. `by` 0 is the choice the card shows.
pub fn space_choice<'a>(choices: &'a [(Option<ThemeRef>, String)], pick: Option<&ThemeRef>, by: isize) -> Option<&'a (Option<ThemeRef>, String)> {
    let at = choices.iter().position(|(id, _)| id.as_ref() == pick).unwrap_or(0) as isize;
    choices.get((at + by).rem_euclid(choices.len().max(1) as isize) as usize)
}

/// The search bar effect chosen in Settings: the theme's, none, or an installed effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EffectChoice {
    Theme,
    None,
    Installed(Id),
}

impl EffectChoice {
    pub fn key(self) -> String {
        match self {
            EffectChoice::Theme => "theme".to_owned(),
            EffectChoice::None => "none".to_owned(),
            EffectChoice::Installed(id) => format!("effect:{id}"),
        }
    }

    fn parse(s: &str) -> Option<EffectChoice> {
        match s {
            "theme" => Some(EffectChoice::Theme),
            "none" => Some(EffectChoice::None),
            _ => s.strip_prefix("effect:")?.parse().ok().map(EffectChoice::Installed),
        }
    }
}

/// The choice in Settings. An effect stored by its name, as Settings once kept it, becomes its
/// official copy here, installed from the compiled-in file when it is not installed yet.
pub fn effect_choice(store: &Store) -> EffectChoice {
    chosen(store).unwrap_or(EffectChoice::Theme)
}

fn chosen(store: &Store) -> Result<EffectChoice, String> {
    let Some(value) = store.setting(SEARCH_EFFECT_SETTING).ok().flatten() else { return Ok(EffectChoice::Theme) };
    EffectChoice::parse(&value).map_or_else(|| adopt_retired_effect(store, &value), Ok)
}

pub fn set_effect_choice(store: &Store, choice: EffectChoice) -> Result<(), String> {
    store.set_setting(SEARCH_EFFECT_SETTING, &choice.key()).map_err(|e| e.to_string())
}

/// Chooses the next of: the theme's effect, none, then each installed effect that is not withdrawn.
pub fn next_effect(store: &Store) -> Result<EffectChoice, String> {
    let installed = effect_rows(store).into_iter().filter(|e| !e.withdrawn);
    let order: Vec<EffectChoice> = [EffectChoice::Theme, EffectChoice::None].into_iter().chain(installed.map(|e| EffectChoice::Installed(e.id))).collect();
    let current = effect_choice(store);
    let next = order.iter().position(|c| *c == current).map_or(EffectChoice::Theme, |ix| order[(ix + 1) % order.len()]);
    set_effect_choice(store, next)?;
    Ok(next)
}

/// Adds an effect file the user chose, as Unverified, and uses it.
pub fn add_effect(store: &Store, css: &str, now: i64) -> Result<Id, String> {
    let origin = Origin { sha256: sha256(css.as_bytes()), ..Default::default() };
    if withdrawn(store, &origin.sha256, None) {
        return Err("This effect was withdrawn as unsafe and cannot be added.".to_owned());
    }
    let id = crate::effect_file::save(store, 0, "file", css, origin, now)?;
    set_effect_choice(store, EffectChoice::Installed(id))?;
    Ok(id)
}

fn adopt_retired_effect(store: &Store, value: &str) -> Result<EffectChoice, String> {
    let Some((name, css)) = crate::effects::RETIRED.iter().find(|(name, _)| name.eq_ignore_ascii_case(value)) else { return Ok(EffectChoice::Theme) };
    let id = match crate::theme_fetch::installed_official_effect(store, name) {
        Some(id) => id,
        None => {
            let origin = Origin { sha256: sha256(css.as_bytes()), ..Default::default() };
            if withdrawn(store, &origin.sha256, None) {
                return Err(withdrawn_notice(&crate::effect_file::parse(css).map_or_else(|_| name.to_string(), |p| p.name)));
            }
            let Ok(id) = crate::effect_file::save(store, 0, &format!("official:{name}"), css, origin, crate::now()) else { return Ok(EffectChoice::Theme) };
            id
        }
    };
    let adopted = EffectChoice::Installed(id);
    Ok(if set_effect_choice(store, adopted).is_ok() { adopted } else { EffectChoice::Theme })
}

/// What the search bar draws, and why it may differ from the choice.
#[derive(Clone, Debug, PartialEq)]
pub struct SearchEffect {
    pub style: Style,
    pub notice: Option<String>,
}

/// The chosen effect, in the theme's effect colours when it names none. A removed, unreadable or
/// withdrawn effect falls back to the theme's with a notice, and its row is kept.
pub fn search_effect(store: &Store, active: &Active) -> SearchEffect {
    let theme = Style::from_theme(&crate::prefs::accented(active.parsed.tokens, store));
    let drawn = chosen(store).and_then(|choice| match choice {
        EffectChoice::Theme => Ok(theme),
        EffectChoice::None => Ok(Style { kind: Effect::None, ..theme }),
        EffectChoice::Installed(id) => installed_style(store, id).map(|style| style.or_colors(&theme)),
    });
    match drawn {
        Ok(style) => SearchEffect { style, notice: None },
        Err(notice) => SearchEffect { style: theme, notice: Some(notice) },
    }
}

/// Why the chosen effect is not drawn, without loading the theme.
pub fn effect_notice(store: &Store) -> Option<String> {
    match chosen(store) {
        Ok(EffectChoice::Installed(id)) => installed_style(store, id).err(),
        Ok(EffectChoice::Theme | EffectChoice::None) => None,
        Err(notice) => Some(notice),
    }
}

fn installed_style(store: &Store, id: Id) -> Result<Style, String> {
    let row = store.effect(id).ok().flatten().ok_or_else(|| "The chosen search bar effect was removed.".to_owned())?;
    if withdrawn(store, &row.sha256, effect_repo(&row)) {
        return Err(withdrawn_notice(&row.name));
    }
    crate::effect_file::parse(&row.css).map(|p| p.style).map_err(|e| format!("\u{201C}{}\u{201D} could not be used: {e}", shown(&row.name)))
}

fn withdrawn_notice(name: &str) -> String {
    format!("\u{201C}{}\u{201D} was withdrawn as unsafe and is no longer used.", shown(name))
}

fn effect_repo(row: &store::InstalledEffect) -> Option<u64> {
    u64::try_from(row.repo_id).ok().filter(|r| *r > 0)
}

/// An installed effect as Settings lists it; a withdrawn one can be removed but not chosen.
#[derive(Clone, Debug, PartialEq)]
pub struct EffectRow {
    pub id: Id,
    pub name: String,
    pub badge: String,
    pub withdrawn: bool,
}

pub fn effect_rows(store: &Store) -> Vec<EffectRow> {
    remember_withdrawn_repos(store);
    let is_withdrawn = withdrawal_check(store);
    let rows = store.effects().unwrap_or_default().into_iter();
    rows.map(|e| {
        let withdrawn = is_withdrawn(&e.sha256, effect_repo(&e));
        let badge = if withdrawn { "Withdrawn as unsafe".to_owned() } else { badge(&e.source) };
        EffectRow { id: e.id, name: shown(&e.name), badge, withdrawn }
    })
    .collect()
}

/// Deletes an installed effect; a choice that named it goes back to the theme's.
pub fn remove_effect(store: &Store, id: Id) -> Result<(), String> {
    remember_withdrawn_repos(store);
    let stored = store.setting(SEARCH_EFFECT_SETTING).ok().flatten().unwrap_or_default();
    let official = store.effect(id).ok().flatten().and_then(|e| e.source.strip_prefix("official:").map(str::to_owned));
    let chosen = EffectChoice::parse(&stored) == Some(EffectChoice::Installed(id)) || official.is_some_and(|name| name.eq_ignore_ascii_case(&stored));
    store.delete_effect(id).map_err(|e| e.to_string())?;
    if chosen {
        set_effect_choice(store, EffectChoice::Theme)?;
    }
    Ok(())
}

/// The start page backdrop chosen in Settings: the lake in the theme's colours, the theme's own,
/// none, or an installed backdrop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackdropChoice {
    Lake,
    Theme,
    None,
    Installed(Id),
}

impl BackdropChoice {
    pub fn key(self) -> String {
        match self {
            BackdropChoice::Lake => "lake".to_owned(),
            BackdropChoice::Theme => "theme".to_owned(),
            BackdropChoice::None => "none".to_owned(),
            BackdropChoice::Installed(id) => format!("backdrop:{id}"),
        }
    }

    fn parse(s: &str) -> Option<BackdropChoice> {
        match s {
            "lake" => Some(BackdropChoice::Lake),
            "theme" => Some(BackdropChoice::Theme),
            "none" => Some(BackdropChoice::None),
            _ => s.strip_prefix("backdrop:")?.parse().ok().map(BackdropChoice::Installed),
        }
    }
}

static LAKE: AtomicBool = AtomicBool::new(false);
static LAKE_WITHOUT_GLASS: AtomicBool = AtomicBool::new(false);

/// Set by a client whose start page draws `floating::lake`.
pub fn set_lake(drawn: bool) {
    LAKE.store(drawn, Ordering::Relaxed);
}

/// Set by a client whose solid look changes no picture either, so turning glass off keeps the lake.
pub fn set_lake_without_glass(kept: bool) {
    LAKE_WITHOUT_GLASS.store(kept, Ordering::Relaxed);
}

pub fn lake_offered(store: &Store) -> bool {
    lake_in(LAKE.load(Ordering::Relaxed), LAKE_WITHOUT_GLASS.load(Ordering::Relaxed), glass_on(store))
}

fn lake_in(drawn: bool, kept: bool, glass: bool) -> bool {
    drawn && (glass || kept)
}

pub fn backdrop_choice(store: &Store) -> BackdropChoice {
    choice_or_theme(store.setting(BACKDROP_SETTING).ok().flatten().as_deref(), lake_offered(store))
}

fn choice_or_theme(stored: Option<&str>, lake: bool) -> BackdropChoice {
    stored.and_then(BackdropChoice::parse).filter(|c| lake || *c != BackdropChoice::Lake).unwrap_or(BackdropChoice::Theme)
}

/// Whether the start page under `shown`, a space's theme perhaps, draws the lake.
pub fn draws_lake(store: &Store, shown: &Active) -> bool {
    shown.parsed.tokens.glass > 0 && backdrop_choice(store) == BackdropChoice::Lake
}

pub fn set_backdrop_choice(store: &Store, choice: BackdropChoice) -> Result<(), String> {
    store.set_setting(BACKDROP_SETTING, &choice.key()).map_err(|e| e.to_string())
}

/// Chooses the next of: the lake where it is offered, the theme's backdrop, none, then each installed backdrop that is not withdrawn.
pub fn next_backdrop(store: &Store) -> Result<BackdropChoice, String> {
    let installed = backdrop_rows(store).into_iter().filter(|b| !b.withdrawn);
    let order: Vec<BackdropChoice> = lake_offered(store)
        .then_some(BackdropChoice::Lake)
        .into_iter()
        .chain([BackdropChoice::Theme, BackdropChoice::None])
        .chain(installed.map(|b| BackdropChoice::Installed(b.id)))
        .collect();
    let current = backdrop_choice(store);
    let next = order.iter().position(|c| *c == current).map_or(BackdropChoice::Theme, |ix| order[(ix + 1) % order.len()]);
    set_backdrop_choice(store, next)?;
    Ok(next)
}

/// Adds a backdrop file the user chose, as Unverified, and uses it.
pub fn add_backdrop(store: &Store, css: &str, now: i64) -> Result<Id, String> {
    let origin = Origin { sha256: sha256(css.as_bytes()), ..Default::default() };
    if withdrawn(store, &origin.sha256, None) {
        return Err("This backdrop was withdrawn as unsafe and cannot be added.".to_owned());
    }
    let id = crate::backdrop_file::save(store, 0, "file", css, origin, now)?;
    set_backdrop_choice(store, BackdropChoice::Installed(id))?;
    Ok(id)
}

/// What the start page draws behind the card: nothing, the theme's own layers or its fog, or the
/// installed backdrop in the theme's fog colours where it names none. A removed, unreadable or
/// withdrawn backdrop falls back to the theme's (`backdrop_notice` says why), and its row is kept.
pub fn scene(store: &Store, active: &Active) -> Scene {
    scene_of(store, &active.parsed)
}

fn scene_of(store: &Store, parsed: &theme::Parsed) -> Scene {
    let tokens = &parsed.tokens;
    let theme = || parsed.backdrop.clone().map_or_else(|| Scene::fog(tokens), |s| s.with_theme(tokens));
    match backdrop_choice(store) {
        BackdropChoice::Lake | BackdropChoice::Theme => theme(),
        BackdropChoice::None => Scene::default(),
        BackdropChoice::Installed(id) => installed_scene(store, id).map_or_else(|_| theme(), |s| s.with_theme(tokens)),
    }
}

/// Whether the installed backdrop in use is light, whichever theme it is shown with.
pub fn backdrop_tone(store: &Store) -> Option<bool> {
    let BackdropChoice::Installed(id) = backdrop_choice(store) else { return None };
    let scene = installed_scene(store, id).ok()?;
    let light = |tokens: &Tokens| theme::reads_light(scene.clone().with_theme(tokens).ground(tokens));
    (light(&Tokens::DARK) == light(&Tokens::LIGHT)).then(|| light(&Tokens::DARK))
}

/// The theme with glass that is as light or dark as the backdrop its glass lies on, where `shown`
/// is not: the user's own of that scheme, else the built-in one.
pub fn facing(store: &Store, shown: &Active, light: bool, safe: bool) -> Option<Active> {
    let faces = |t: &Active| t.parsed.tokens.glass > 0 && (t.parsed.meta.scheme == theme::Scheme::Light) == light;
    (shown.parsed.tokens.glass > 0 && !faces(shown))
        .then(|| Some(current(store, light, safe)).filter(faces).unwrap_or_else(|| resolved(store, &if light { ThemeRef::LIGHT } else { ThemeRef::DARK })))
}

/// Why the chosen backdrop is not drawn.
pub fn backdrop_notice(store: &Store) -> Option<String> {
    match backdrop_choice(store) {
        BackdropChoice::Installed(id) => installed_scene(store, id).err(),
        BackdropChoice::Lake | BackdropChoice::Theme | BackdropChoice::None => None,
    }
}

fn installed_scene(store: &Store, id: Id) -> Result<Scene, String> {
    let row = store.backdrop(id).ok().flatten().ok_or_else(|| "The chosen backdrop was removed.".to_owned())?;
    if backdrop_withdrawn(store, &row) {
        return Err(format!("\u{201C}{}\u{201D} was withdrawn as unsafe and is no longer used.", shown(&row.name)));
    }
    crate::backdrop_file::parse(&row.css).map(|p| p.scene).map_err(|e| format!("\u{201C}{}\u{201D} could not be used: {e}", shown(&row.name)))
}

fn backdrop_withdrawn(store: &Store, row: &store::InstalledBackdrop) -> bool {
    withdrawn(store, &row.sha256, u64::try_from(row.repo_id).ok().filter(|r| *r > 0))
}

/// An installed backdrop as Settings lists it; a withdrawn one can be removed but not chosen.
pub type BackdropRow = EffectRow;

pub fn backdrop_rows(store: &Store) -> Vec<BackdropRow> {
    remember_withdrawn_repos(store);
    let is_withdrawn = withdrawal_check(store);
    let rows = store.backdrops().unwrap_or_default().into_iter();
    rows.map(|b| {
        let withdrawn = is_withdrawn(&b.sha256, u64::try_from(b.repo_id).ok().filter(|r| *r > 0));
        let badge = if withdrawn { "Withdrawn as unsafe".to_owned() } else { badge(&b.source) };
        EffectRow { id: b.id, name: shown(&b.name), badge, withdrawn }
    })
    .collect()
}

/// Deletes an installed backdrop; a choice that named it goes back to the theme's.
pub fn remove_backdrop(store: &Store, id: Id) -> Result<(), String> {
    remember_withdrawn_repos(store);
    store.delete_backdrop(id).map_err(|e| e.to_string())?;
    if backdrop_choice(store) == BackdropChoice::Installed(id) {
        set_backdrop_choice(store, BackdropChoice::Theme)?;
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub tokens: Tokens,
    pub window: Backing,
    pub transparency: u8,
}

static SYSTEM_GLASS: AtomicBool = AtomicBool::new(false);

pub fn set_system_glass(on: bool) {
    SYSTEM_GLASS.store(on, Ordering::Relaxed);
}

pub fn system_glass() -> bool {
    SYSTEM_GLASS.load(Ordering::Relaxed)
}

/// The brand mark (`mark`, its SVG) as one outline without its tile, for Liquid Glass, drawn in
/// the grey `ink`: light on a dark page, dark on a light one.
pub fn glass_mark(mark: &str, ink: u8) -> Option<String> {
    let path = |start: &str| mark.split_once(start).and_then(|(_, rest)| rest.split_once('"')).map(|(d, _)| d);
    let shape = path(r#"<path id="shape" d=""#)?;
    let water = mark.split_once(r#"" fill="url(#water)""#).and_then(|(before, _)| before.rsplit_once(r#"d=""#)).map(|(_, d)| d);
    let wave = water.and_then(|d| d.strip_suffix("V82H2Z"))?;
    Some(format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 100 100"><defs><clipPath id="s"><path d="{shape}"/></clipPath></defs><g transform="translate(50 50) scale(1.5) translate(-50 -46.4)" fill="none" stroke="#{ink:02x}{ink:02x}{ink:02x}" stroke-width="1.8" stroke-linejoin="round" stroke-linecap="round"><path d="{shape}" fill="#{ink:02x}{ink:02x}{ink:02x}" fill-opacity=".12"/><path d="{wave}" clip-path="url(#s)"/></g></svg>"##
    ))
}

pub fn glass_on(store: &Store) -> bool {
    glass_or_default(store.setting(DESIGN_SETTING).ok().flatten().as_deref(), system_glass())
}

fn glass_or_default(design: Option<&str>, system_glass: bool) -> bool {
    design.map_or(system_glass, |d| d == "glass")
}

pub const STYLES: [(bool, &str, &str); 2] = [(true, "Glass", "Buttons, tabs and pop-ups of glass"), (false, "Solid", "Flat and quiet")];

pub fn style_name(glass: bool) -> &'static str {
    if glass { "Glass" } else { "Solid" }
}

pub fn style_note(system_glass: bool) -> &'static str {
    if system_glass {
        "Glass gives buttons, tabs and the address field the system's Liquid Glass."
    } else {
        "Glass makes buttons, tabs and the address field look like glass."
    }
}

pub fn set_see_through(store: &Store, on: bool) -> Result<(), String> {
    if SEE_THROUGH.set(store, on) { Ok(()) } else { Err("The setting could not be saved.".to_owned()) }
}

pub fn set_glass_on(store: &Store, on: bool) -> Result<(), String> {
    store.set_setting(DESIGN_SETTING, if on { "glass" } else { "classic" }).map_err(|e| e.to_string())
}

pub fn glass_settings(store: &Store) -> Glass {
    let default = Glass::default();
    Glass { corners: store.setting(CORNERS_SETTING).ok().flatten().and_then(|v| Corners::parse(&v)).unwrap_or(default.corners), ..default }
}

pub fn see_through_note(on: bool, reached: u8, safe: bool) -> &'static str {
    match (on, reached) {
        (true, _) if safe => "Safe mode keeps the window opaque until Tarn restarts.",
        (true, 0) => "This theme's text cannot stay readable over the desktop, so the window stays opaque.",
        _ => "Shows the desktop behind the window, blurred where the system can.",
    }
}

pub fn set_liquid_clear(store: &Store, on: bool) -> Result<(), String> {
    if LIQUID_CLEAR.set(store, on) { Ok(()) } else { Err("The setting could not be saved.".to_owned()) }
}

/// Until the user picks others, the glass's corners where glass is the default, so turning it off
/// changes no shape, and the theme's own elsewhere.
pub fn classic_corners(store: &Store) -> Corners {
    let picked = store.setting(CLASSIC_CORNERS_SETTING).ok().flatten().and_then(|v| Corners::parse(&v));
    picked.unwrap_or(classic_default(system_glass(), glass_settings(store).corners))
}

fn classic_default(system_glass: bool, glass: Corners) -> Corners {
    if system_glass { glass } else { Corners::Theme }
}

pub fn set_classic_corners(store: &Store, corners: Corners) -> Result<(), String> {
    store.set_setting(CLASSIC_CORNERS_SETTING, corners.name()).map_err(|e| e.to_string())
}

/// The corners picked for the look in use; a shell with a design of its own keeps that until then.
pub fn picked_corners(store: &Store) -> Corners {
    let key = if glass_on(store) { CORNERS_SETTING } else { CLASSIC_CORNERS_SETTING };
    store.setting(key).ok().flatten().and_then(|v| Corners::parse(&v)).unwrap_or(Corners::Theme)
}

pub fn pick_corners(store: &Store, corners: Corners) -> Result<(), String> {
    if glass_on(store) { set_corners(store, corners) } else { set_classic_corners(store, corners) }
}

/// How see-through glass is, as the user set it: `floating::NORMAL` is as the theme asks.
pub fn glass_strength(store: &Store) -> u8 {
    let stored = store.setting(STRENGTH_SETTING).ok().flatten().and_then(|v| v.parse().ok());
    stored.map_or(crate::floating::NORMAL, |v: u8| v.min(100))
}

pub fn set_glass_strength(store: &Store, strength: u8) -> Result<(), String> {
    store.set_setting(STRENGTH_SETTING, &strength.min(100).to_string()).map_err(|e| e.to_string())
}

pub const STRENGTH_NOTE: &str = "How much shows through. Text stays readable at every step, so some themes show less.";
pub const TINT_NOTE: &str = "A colour for the glass alone. The address field, questions and warnings keep Tarn's own.";
pub const STRENGTHS: [(u8, &str); 5] = [(0, "Least"), (25, "Less"), (crate::floating::NORMAL, "Normal"), (75, "More"), (100, "Most")];

pub fn set_corners(store: &Store, corners: Corners) -> Result<(), String> {
    store.set_setting(CORNERS_SETTING, corners.name()).map_err(|e| e.to_string())
}

pub fn look(store: &Store, active: &Active, safe: bool, can: Backing) -> Look {
    let mut tokens = active.parsed.tokens;
    if safe {
        return Look { tokens, window: Backing::Opaque, transparency: 0 };
    }
    if !glass_on(store) {
        tokens.radius = classic_corners(store).apply(tokens.radius);
        return Look { tokens, window: Backing::Opaque, transparency: 0 };
    }
    let can = if SEE_THROUGH.on(store) { can } else { Backing::Opaque };
    let (tokens, window, transparency) = theme::glass(&tokens, glass_settings(store), can);
    Look { tokens, window, transparency }
}

pub fn pages_on(store: &Store, profile_id: Id) -> bool {
    store.setting(&theme::pages_setting(profile_id)).ok().flatten().as_deref() != Some("off")
}

pub fn set_pages(store: &Store, profile_id: Id, on: bool) -> Result<(), String> {
    store.set_setting(&theme::pages_setting(profile_id), if on { "on" } else { "off" }).map_err(|e| e.to_string())
}

pub fn profile_sheets(store: &Store, active: &Active, safe: bool, private: bool, profile_id: Id) -> Vec<(String, String)> {
    theme::page_sheets(active, !safe && !private && pages_on(store, profile_id))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    pub id: ThemeRef,
    pub name: String,
    pub badge: String,
    pub scheme: Scheme,
    pub swatches: [u32; 4],
    pub tokens: Tokens,
    /// What its start page draws, as `scene` has it for the theme in use.
    pub scene: Scene,
    pub editable: bool,
    pub stored: Option<Id>,
    pub hosts: Vec<String>,
    pub warnings: Vec<String>,
    pub adjusted: Vec<String>,
    pub page_css: bool,
    pub unverified: bool,
    pub withdrawn: bool,
    pub repo_id: Option<u64>,
}

impl Card {
    pub fn readable_note(&self) -> Option<String> {
        (!self.adjusted.is_empty()).then(|| format!("Made readable: {} (its contrast was too low).", self.adjusted.join(", ")))
    }
}

pub use crate::text::bounded_title as shown;

pub fn badge(source: &str) -> String {
    match source {
        "yours" => "Yours".to_owned(),
        "file" => "Unverified · file".to_owned(),
        s if s.starts_with("official:") => "Official".to_owned(),
        s => match github_source(s) {
            Some((_, repo)) => format!("Unverified · {}", shown(repo)),
            None => "Unverified".to_owned(),
        },
    }
}

pub fn cards(store: &Store) -> Vec<Card> {
    let built_in =
        theme::BUILT_IN.iter().map(|(id, css)| (ThemeRef::BuiltIn(id), (*css).to_owned(), Source::BuiltIn, "Built in".to_owned(), None, true, false, None));
    let stored = store.themes().unwrap_or_default().into_iter().map(|t| {
        let withdrawn = withdrawn(store, &t.sha256, repo_of(&t));
        let badge = if withdrawn { "Withdrawn as unsafe".to_owned() } else { badge(&t.source) };
        let repo_id = github_source(&t.source).map(|(id, _)| id);
        (ThemeRef::Stored(t.id), t.css, theme::source_of(&t.source), badge, Some(t.id), t.page_css, withdrawn, repo_id)
    });
    built_in
        .chain(stored)
        .filter_map(|(id, css, source, badge, stored, page_css, withdrawn, repo_id)| {
            let p = theme::parse(&css, source).ok()?;
            let t = p.tokens;
            Some(Card {
                name: if p.meta.name.is_empty() { "Untitled".to_owned() } else { shown(&p.meta.name) },
                badge,
                scheme: p.meta.scheme,
                swatches: [t.sidebar.from, t.surface, t.accent, t.text],
                tokens: t,
                scene: scene_of(store, &p),
                editable: source == Source::Yours,
                stored,
                hosts: p.sites.iter().flat_map(|s| s.hosts.iter().map(ToString::to_string)).collect(),
                warnings: p.warnings,
                adjusted: p.adjusted,
                page_css,
                unverified: source == Source::Unverified,
                withdrawn,
                repo_id,
                id,
            })
        })
        .collect()
}

pub fn select(store: &Store, id: ThemeRef, scheme: Scheme) -> Result<(), String> {
    let mut selection = Selection::load(store);
    if selection.match_system && scheme == Scheme::Light {
        selection.light = id;
    } else {
        selection.dark = id;
    }
    selection.save(store).map_err(|e| e.to_string())
}

/// A theme as the quick picker shows it: one theme, or a light and a dark one that belong together
/// and take turns with the page beneath.
#[derive(Clone, Debug, PartialEq)]
pub struct Offer {
    pub name: String,
    pub dark: Option<(ThemeRef, Tokens)>,
    pub light: Option<(ThemeRef, Tokens)>,
}

impl Offer {
    /// The theme and scheme the picker draws; `light` where the offer has both.
    pub fn shown(&self, light: bool) -> Option<(&Tokens, bool)> {
        let (dark, bright) = (self.dark.as_ref().map(|(_, t)| (t, false)), self.light.as_ref().map(|(_, t)| (t, true)));
        if light { bright.or(dark) } else { dark.or(bright) }
    }

    pub fn chosen(&self, selection: &Selection) -> bool {
        let is = |side: &Option<(ThemeRef, Tokens)>, id: &ThemeRef| side.as_ref().is_some_and(|(own, _)| own == id);
        if selection.match_system {
            is(&self.dark, &selection.dark) && is(&self.light, &selection.light)
        } else {
            is(&self.dark, &selection.dark) || is(&self.light, &selection.dark)
        }
    }
}

const LIGHT_HALF: &str = " Light";

/// Every theme not withdrawn; "Lake" and "Lake Light" of the same source make one offer.
pub fn offers(store: &Store) -> Vec<Offer> {
    let cards: Vec<(Card, Tokens)> = cards(store).into_iter().filter(|c| !c.withdrawn).filter_map(|c| tokens_of(store, &c.id).map(|t| (c, t))).collect();
    let half = |c: &Card| {
        cards.iter().find(|(other, _)| {
            c.scheme == Scheme::Dark && other.scheme == Scheme::Light && other.badge == c.badge && other.name.strip_suffix(LIGHT_HALF) == Some(&c.name)
        })
    };
    let taken: Vec<ThemeRef> = cards.iter().filter_map(|(c, _)| half(c)).map(|(c, _)| c.id.clone()).collect();
    cards
        .iter()
        .filter(|(c, _)| !taken.contains(&c.id))
        .map(|(c, t)| {
            let own = Some((c.id.clone(), *t));
            let name = c.name.clone();
            match c.scheme {
                Scheme::Dark => Offer { name, dark: own, light: half(c).map(|(c, t)| (c.id.clone(), *t)) },
                Scheme::Light => Offer { name, dark: None, light: own },
            }
        })
        .collect()
}

fn tokens_of(store: &Store, id: &ThemeRef) -> Option<Tokens> {
    let active = theme::resolve(store, id, &|_, _| false);
    active.notice.is_none().then_some(active.parsed.tokens)
}

/// Shows `offer`: a pair in light and dark, a single theme always.
pub fn take(store: &Store, offer: &Offer) -> Result<(), String> {
    let mut selection = Selection::load(store);
    match (&offer.dark, &offer.light) {
        (Some((dark, _)), Some((light, _))) => selection = Selection { dark: dark.clone(), light: light.clone(), match_system: true },
        (Some((id, _)), None) | (None, Some((id, _))) => (selection.dark, selection.match_system) = (id.clone(), false),
        (None, None) => return Ok(()),
    }
    selection.save(store).map_err(|e| e.to_string())
}

pub fn set_match_system(store: &Store, on: bool) -> Result<(), String> {
    let mut selection = Selection::load(store);
    let dark_scheme = cards(store).into_iter().find(|c| c.id == selection.dark).map_or(Scheme::Dark, |c| c.scheme);
    selection.set_match_system(on, dark_scheme);
    selection.save(store).map_err(|e| e.to_string())
}

pub fn sha256(bytes: &[u8]) -> String {
    <sha2::Sha256 as sha2::Digest>::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

pub fn add(store: &Store, css: &str, now: i64) -> Result<Id, String> {
    theme::held(css)?;
    let origin = Origin { sha256: sha256(css.as_bytes()), ..Default::default() };
    if withdrawn(store, &origin.sha256, None) {
        return Err("This theme was withdrawn as unsafe and cannot be added.".to_owned());
    }
    let id = theme::save(store, 0, "file", css, origin, now)?;
    let scheme = store.theme(id).ok().flatten().map_or(Scheme::Dark, |t| if t.scheme == "light" { Scheme::Light } else { Scheme::Dark });
    select(store, ThemeRef::Stored(id), scheme)?;
    Ok(id)
}

pub fn duplicate(store: &Store, id: &ThemeRef, now: i64) -> Result<Id, String> {
    if let ThemeRef::Stored(stored) = id
        && let Some(row) = store.theme(*stored).ok().flatten()
        && withdrawn(store, &row.sha256, repo_of(&row))
    {
        return Err("This theme was withdrawn as unsafe and cannot be copied.".to_owned());
    }
    theme::duplicate(store, id, now)
}

pub fn remove(store: &Store, id: Id) -> Result<(), String> {
    remember_withdrawn_repos(store);
    theme::remove(store, id).map_err(|e| e.to_string())
}

pub fn set_page_css(store: &Store, id: Id, on: bool) -> Result<(), String> {
    match store.theme(id) {
        Ok(Some(mut row)) => {
            row.page_css = on;
            store.put_theme(&row).map(drop).map_err(|e| e.to_string())
        }
        _ => Err("The theme is gone.".to_owned()),
    }
}

pub fn reset(store: &Store) -> Result<(), String> {
    let looks = [DESIGN_SETTING, CORNERS_SETTING, CLASSIC_CORNERS_SETTING, STRENGTH_SETTING, crate::prefs::GLASS_TINT, SEE_THROUGH.key, crate::frame::SETTING];
    for key in looks {
        store.delete_setting(key).map_err(|e| e.to_string())?;
    }
    Selection { dark: ThemeRef::DARK, light: ThemeRef::LIGHT, match_system: true }.save(store).map_err(|e| e.to_string())
}

/// An installed theme, effect or backdrop that a look setting names, as another store installs it.
#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct Carried {
    id: Id,
    source: String,
    css: String,
    repo_id: i64,
    owner_id: i64,
    tag: String,
    sha256: String,
    #[serde(default)]
    page_css: bool,
    #[serde(default)]
    your_colours: bool,
}

/// What `prefs::looks` sends for the look setting `key` set to `value`: the value itself, or the
/// file it names. Nothing for a file that is gone or withdrawn.
pub(crate) fn carry(store: &Store, key: &str, value: String) -> Option<serde_json::Value> {
    let your_colours = store.setting(YOUR_COLOURS_THEME).ok().flatten().and_then(|v| v.parse::<Id>().ok());
    let carried = match key {
        theme::DARK_SETTING | theme::LIGHT_SETTING => match ThemeRef::parse(&value) {
            Some(ThemeRef::Stored(id)) => store.theme(id).ok().flatten().map(|t| Carried {
                id,
                source: t.source,
                css: t.css,
                repo_id: t.repo_id,
                owner_id: t.owner_id,
                tag: t.tag,
                sha256: t.sha256,
                page_css: t.page_css,
                your_colours: your_colours == Some(id),
            }),
            _ => return Some(value.into()),
        },
        SEARCH_EFFECT_SETTING => match EffectChoice::parse(&value) {
            Some(EffectChoice::Installed(id)) => store.effect(id).ok().flatten().map(|e| Carried {
                id,
                source: e.source,
                css: e.css,
                repo_id: e.repo_id,
                owner_id: e.owner_id,
                tag: e.tag,
                sha256: e.sha256,
                page_css: false,
                your_colours: false,
            }),
            _ => return Some(value.into()),
        },
        BACKDROP_SETTING => match BackdropChoice::parse(&value) {
            Some(BackdropChoice::Installed(id)) => store.backdrop(id).ok().flatten().map(|b| Carried {
                id,
                source: b.source,
                css: b.css,
                repo_id: b.repo_id,
                owner_id: b.owner_id,
                tag: b.tag,
                sha256: b.sha256,
                page_css: false,
                your_colours: false,
            }),
            _ => return Some(value.into()),
        },
        _ => return Some(value.into()),
    }?;
    if carried_withdrawn(store, &carried) {
        return None;
    }
    serde_json::to_value(carried).ok()
}

fn carried_withdrawn(store: &Store, carried: &Carried) -> bool {
    withdrawn(store, &carried.sha256, u64::try_from(carried.repo_id).ok().filter(|r| *r > 0)) || withdrawn(store, &sha256(carried.css.as_bytes()), None)
}

/// Installs a file `carry` sent for `key`, parsed and checked as any install is, and returns the
/// setting's value that names it. `themes` maps the sending store's theme ids to this store's, so a
/// theme named twice is installed once.
pub(crate) fn take_carried(store: &Store, key: &str, value: serde_json::Value, themes: &mut std::collections::HashMap<Id, Id>) -> Option<String> {
    let carried: Carried = serde_json::from_value(value).ok()?;
    if carried_withdrawn(store, &carried) {
        return None;
    }
    let Carried { id, source, css, repo_id, owner_id, tag, sha256, page_css, your_colours } = carried;
    let origin = Origin { repo_id, owner_id, tag, sha256 };
    let now = crate::now();
    match key {
        theme::DARK_SETTING | theme::LIGHT_SETTING => {
            let taken = match themes.get(&id) {
                Some(taken) => *taken,
                None => {
                    let taken = theme::save(store, 0, &source, &css, origin, now).ok()?;
                    set_page_css(store, taken, page_css).ok()?;
                    if your_colours {
                        store.set_setting(YOUR_COLOURS_THEME, &taken.to_string()).ok()?;
                    }
                    themes.insert(id, taken);
                    taken
                }
            };
            Some(ThemeRef::Stored(taken).key())
        }
        SEARCH_EFFECT_SETTING => crate::effect_file::save(store, 0, &source, &css, origin, now).ok().map(|id| EffectChoice::Installed(id).key()),
        BACKDROP_SETTING => crate::backdrop_file::save(store, 0, &source, &css, origin, now).ok().map(|id| BackdropChoice::Installed(id).key()),
        _ => None,
    }
}

/// The withdrawn file hashes and repositories of `store`, as `take_withdrawals` merges them.
pub(crate) fn withdrawals(store: &Store) -> serde_json::Value {
    remember_withdrawn_repos(store);
    serde_json::json!([revoked(store), store.setting(REVOKED_REPOS_SETTING).ok().flatten().unwrap_or_default()])
}

pub(crate) fn take_withdrawals(store: &Store, value: &serde_json::Value) {
    let (Some(hashes), Some(repos)) = (value[0].as_str(), value[1].as_str()) else { return };
    let hashes = shield::revocations::merge(hashes, &shield::revocations::Revocations::default());
    merge_revocations(store, &shield::revocations::Revocations { sha256: hashes.lines().map(str::to_owned).collect() });
    let stored = store.setting(REVOKED_REPOS_SETTING).ok().flatten().unwrap_or_default();
    let all: BTreeSet<u64> = stored.lines().chain(repos.lines()).filter_map(|l| l.parse().ok()).collect();
    store.set_setting(REVOKED_REPOS_SETTING, &all.iter().map(u64::to_string).collect::<Vec<_>>().join("\n")).ok();
}

pub const YOUR_COLOURS_SETTING: &str = "your_colours";
const YOUR_COLOURS_THEME: &str = "your_colours.theme";
pub const YOUR_COLOURS_NAME: &str = "Your Colours";

/// The colours behind "Your Colours": one or two `0xRRGGBB` colours, how strong the tint is (0 to
/// 100), the gradient's direction in degrees and whether it is a light theme.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tint {
    pub colours: Vec<u32>,
    pub intensity: u8,
    pub angle: u16,
    pub light: bool,
}

impl Default for Tint {
    fn default() -> Self {
        Tint { colours: vec![crate::prefs::ACCENTS[0].1], intensity: 60, angle: 135, light: false }
    }
}

impl Tint {
    pub const MAX_COLOURS: usize = 2;

    fn key(&self) -> String {
        let colours: Vec<String> = self.colours.iter().map(|c| format!("{c:06x}")).collect();
        format!("{};{};{};{}", colours.join(","), self.intensity, self.angle, if self.light { "light" } else { "dark" })
    }

    fn parse(value: &str) -> Option<Tint> {
        let mut parts = value.split(';');
        let colours = parts.next()?.split(',').map(|c| (c.len() == 6).then(|| u32::from_str_radix(c, 16).ok()).flatten()).collect::<Option<Vec<u32>>>()?;
        let intensity = parts.next()?.parse::<u8>().ok().filter(|i| *i <= 100)?;
        let angle = parts.next()?.parse::<u16>().ok().filter(|a| *a < 360)?;
        let light = match parts.next()? {
            "light" => true,
            "dark" => false,
            _ => return None,
        };
        (parts.next().is_none() && (1..=Tint::MAX_COLOURS).contains(&colours.len())).then_some(Tint { colours, intensity, angle, light })
    }

    pub fn tokens(&self) -> Tokens {
        let (css, scheme) = if self.light { (theme::BUILT_IN[1].1, Scheme::Light) } else { (theme::RETIRED[0].1, Scheme::Dark) };
        let base = theme::parse(css, Source::BuiltIn).map_or(Tokens::DARK, |p| p.tokens);
        let first = self.colours.first().copied().unwrap_or(crate::prefs::ACCENTS[0].1);
        let second = self.colours.get(1).copied().unwrap_or(first);
        theme::tinted(&base, [first, second], self.intensity, f32::from(self.angle), scheme)
    }
}

pub fn your_colours(store: &Store) -> Option<Tint> {
    store.setting(YOUR_COLOURS_SETTING).ok().flatten().and_then(|v| Tint::parse(&v))
}

/// Whether Your Colours is the theme in use, for either scheme.
pub fn your_colours_active(store: &Store) -> bool {
    let Some(id) = store.setting(YOUR_COLOURS_THEME).ok().flatten().and_then(|v| v.parse::<Id>().ok()) else { return false };
    let selection = theme::Selection::load(store);
    [selection.dark, selection.light].contains(&ThemeRef::Stored(id))
}

/// Writes `tint` as the "Your Colours" theme, in place of the one written before, and shows it.
pub fn set_your_colours(store: &Store, tint: &Tint, now: i64) -> Result<Id, String> {
    if !(1..=Tint::MAX_COLOURS).contains(&tint.colours.len()) {
        return Err("Pick one or two colours.".to_owned());
    }
    let parsed = theme::Parsed {
        meta: theme::Meta {
            name: YOUR_COLOURS_NAME.to_owned(),
            author: String::new(),
            version: String::new(),
            scheme: if tint.light { Scheme::Light } else { Scheme::Dark },
        },
        tokens: tint.tokens(),
        font: None,
        adjusted: Vec::new(),
        warnings: Vec::new(),
        sites: Vec::new(),
        backdrop: None,
        layers_css: String::new(),
    };
    let css = theme::to_css(&parsed);
    let previous = store
        .setting(YOUR_COLOURS_THEME)
        .ok()
        .flatten()
        .and_then(|v| v.parse::<Id>().ok())
        .filter(|id| store.theme(*id).ok().flatten().is_some_and(|t| t.source == "yours" && t.name == YOUR_COLOURS_NAME));
    let origin = Origin { sha256: sha256(css.as_bytes()), ..Default::default() };
    let id = theme::save(store, previous.unwrap_or(0), "yours", &css, origin, now)?;
    store.set_setting(YOUR_COLOURS_THEME, &id.to_string()).map_err(|e| e.to_string())?;
    store.set_setting(YOUR_COLOURS_SETTING, &tint.key()).map_err(|e| e.to_string())?;
    select(store, ThemeRef::Stored(id), parsed.meta.scheme)?;
    Ok(id)
}

pub fn exportable(store: &Store, id: &ThemeRef) -> Result<String, String> {
    if let ThemeRef::Stored(stored) = id
        && let Some(row) = store.theme(*stored).ok().flatten()
        && withdrawn(store, &row.sha256, repo_of(&row))
    {
        return Err("This theme was withdrawn as unsafe and cannot be saved.".to_owned());
    }
    theme::css_of(store, id).ok_or_else(|| "The theme is gone.".to_owned())
}

pub fn read_file(path: &Path) -> Result<String, String> {
    if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("css")) {
        return Err("Choose a .css file.".to_owned());
    }
    let file = std::fs::File::open(path).map_err(|e| format!("The file could not be read: {e}"))?;
    let mut bytes = Vec::new();
    file.take(theme::MAX_THEME_BYTES as u64 + 1).read_to_end(&mut bytes).map_err(|e| format!("The file could not be read: {e}"))?;
    read_bytes(&path.to_string_lossy(), bytes)
}

pub fn read_bytes(name: &str, bytes: Vec<u8>) -> Result<String, String> {
    if !Path::new(name).extension().is_some_and(|e| e.eq_ignore_ascii_case("css")) {
        return Err("Choose a .css file.".to_owned());
    }
    if bytes.len() > theme::MAX_THEME_BYTES {
        return Err(format!("The file is larger than {} KB.", theme::MAX_THEME_BYTES / 1024));
    }
    String::from_utf8(bytes).map_err(|_| "The file is not UTF-8 text.".to_owned())
}

pub fn hex(c: u32) -> String {
    if c & 0xff == 0xff { format!("#{:06x}", c >> 8) } else { format!("#{c:08x}") }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_light_and_a_dark_half_make_one_offer_and_take_turns() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(dir.path()).unwrap();
        let fake = r#"@tarn-theme { name: "Lake Light"; scheme: light; }"#;
        theme::save(&s, 0, "file", fake, Origin::default(), 1).unwrap();
        let list = offers(&s);
        assert_eq!(
            list.iter().map(|o| o.name.as_str()).collect::<Vec<_>>(),
            ["Tarn", "High Contrast", "Lake", "Lake Light"],
            "a file cannot join a built-in pair"
        );
        let lake = &list[2];
        take(&s, lake).unwrap();
        let picked = Selection::load(&s);
        assert_eq!((picked.dark.key(), picked.light.key(), picked.match_system), ("builtin:lake".into(), "builtin:lake-light".into(), true));
        assert!(lake.chosen(&picked) && !list[0].chosen(&picked));
        assert_eq!((lake.shown(true).unwrap().1, list[1].shown(true).unwrap().1), (true, false));
        take(&s, &list[1]).unwrap();
        let picked = Selection::load(&s);
        assert!(!picked.match_system && list[1].chosen(&picked) && !lake.chosen(&picked));
    }

    #[test]
    fn the_themes_own_backdrop_is_the_default_and_the_lake_a_choice_where_it_is_drawn() {
        for (stored, lake, choice) in [
            (None, true, BackdropChoice::Theme),
            (None, false, BackdropChoice::Theme),
            (Some("lake"), true, BackdropChoice::Lake),
            (Some("lake"), false, BackdropChoice::Theme),
            (Some("theme"), true, BackdropChoice::Theme),
            (Some("none"), true, BackdropChoice::None),
        ] {
            assert_eq!(choice_or_theme(stored, lake), choice);
        }
        let (_d, s) = store();
        for scheme in [Scheme::Dark, Scheme::Light] {
            let shown = for_scheme(&s, scheme, false);
            assert!(!draws_lake(&s, &shown));
            assert_eq!(scene(&s, &shown), scene_of_theme(&shown));
            assert!(scene(&s, &shown).stands() && !Scene::fog(&shown.parsed.tokens).stands());
        }
    }

    #[test]
    fn turning_glass_off_keeps_the_lake_where_the_client_says_so() {
        assert!(lake_in(true, true, false), "the switch changes no picture");
        assert!(!lake_in(true, false, false) && lake_in(true, false, true), "elsewhere the lake goes with the glass");
        assert!(!lake_in(false, true, true), "nor does it come to a client that draws none");
    }

    #[test]
    fn a_dark_backdrop_turns_a_light_theme() {
        let (_d, s) = store();
        assert_eq!(backdrop_tone(&s), None, "the lake follows the theme");
        for (ground, light) in [("#06070c", false), ("#f4f4f0", true)] {
            let id = add_backdrop(&s, &format!("@tarn-backdrop {{ name: B; }} @tarn-layer gradient {{ colors: {ground}, {ground}; }}"), 1).unwrap();
            set_backdrop_choice(&s, BackdropChoice::Installed(id)).unwrap();
            assert_eq!(backdrop_tone(&s), Some(light), "{ground}");
        }
        let shown = current(&s, false, false);
        assert!(facing(&s, &shown, false, false).is_none());
        assert!(facing(&s, &shown, true, false).is_some_and(|a| a.id == ThemeRef::LIGHT));
        let plain = ThemeRef::BuiltIn("high-contrast");
        let light = theme::resolve(&s, &ThemeRef::LIGHT, &|_, _| false);
        let mine = add(&s, "@tarn-theme { name: Night; scheme: dark; }", 1).unwrap();
        for (dark, faces) in [(plain.clone(), ThemeRef::DARK), (ThemeRef::Stored(mine), ThemeRef::Stored(mine))] {
            Selection { match_system: true, dark, light: ThemeRef::LIGHT }.save(&s).unwrap();
            assert_eq!(facing(&s, &light, false, false).unwrap().id, faces, "a theme without glass would end the glass it is picked for");
        }
        assert!(facing(&s, &theme::resolve(&s, &plain, &|_, _| false), true, false).is_none());
        assert_eq!(facing(&s, &light, false, true).unwrap().id, ThemeRef::DARK, "safe mode keeps Tarn's own");
    }

    #[test]
    fn the_glass_mark_is_drawn_from_the_brand_mark() {
        let mark = super::glass_mark(include_str!("../../ui/brand/mark.svg"), 255).expect("the mark's outline and water line are found");
        assert!(mark.contains("stroke=\"#ffffff\"") && mark.contains("clip-path"), "{mark}");
        assert_eq!(super::glass_mark("<svg/>", 40), None);
    }

    use super::*;
    use shield::revocations::Revocations;

    const MINE: &str = "@tarn-theme { name: Mine; scheme: light; } :root { --tarn-accent: #224466; --tarn-search-effect: flames } \
        @tarn-site example.org { a { color: #ff0000 } }";

    fn store() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        (dir, store)
    }

    #[test]
    fn a_card_names_what_was_made_readable() {
        let (_dir, store) = store();
        let mut card = cards(&store).remove(0);
        assert_eq!(card.readable_note(), None);
        card.adjusted = vec!["muted".into(), "faint".into()];
        assert_eq!(card.readable_note().as_deref(), Some("Made readable: muted, faint (its contrast was too low)."));
    }

    #[test]
    fn glass_and_clear_glass_start_off() {
        let (_d, s) = store();
        assert!(!glass_on(&s), "Solid until the user picks Glass");
        assert!(!LIQUID_CLEAR.on(&s), "frosted until the user picks clear");
        set_liquid_clear(&s, true).unwrap();
        assert!(LIQUID_CLEAR.on(&s));
    }

    #[test]
    fn text_without_a_theme_adds_none_and_says_so() {
        let (_d, s) = store();
        let before = Selection::load(&s);
        let deep = format!("@tarn-theme {{ {} }}", "{".repeat(200));
        for text in ["Buy milk", "https://example.com/theme.css", "body { color: red; }", ":root { --main: #fff; }", "/* @tarn-theme */", &deep] {
            assert!(add(&s, text, 1).unwrap_err().contains("no theme"), "{text}");
        }
        assert!(s.themes().unwrap().is_empty() && Selection::load(&s) == before);
        for css in [":root { --tarn-accent: #ff0000; }", "@tarn-theme { name: P; }", "@TARN-SITE example.com { body { color: red; } }"] {
            add(&s, css, 1).unwrap();
        }
    }

    #[test]
    fn an_added_theme_is_used_for_its_scheme_and_lists_unverified_with_styles_off() {
        let (_d, s) = store();
        let id = add(&s, MINE, 1).unwrap();
        assert_eq!(Selection::load(&s).dark, ThemeRef::Stored(id), "without Match system a light theme still shows");
        let active = current(&s, true, false);
        assert_eq!(active.id, ThemeRef::Stored(id));
        assert_eq!(search_effect(&s, &active).style.kind, Effect::Flames);
        set_effect_choice(&s, EffectChoice::None).unwrap();
        assert_eq!((search_effect(&s, &active).style.kind, effect_choice(&s)), (Effect::None, EffectChoice::None));
        set_effect_choice(&s, EffectChoice::Theme).unwrap();
        assert_eq!(effect_choice(&s), EffectChoice::Theme);
        let card = cards(&s).into_iter().find(|c| c.stored == Some(id)).unwrap();
        assert_eq!(
            (card.name.as_str(), card.badge.as_str(), card.unverified, card.page_css, card.scheme),
            ("Mine", "Unverified · file", true, false, Scheme::Light)
        );
        assert_eq!(card.hosts, ["example.org"]);
        assert!(profile_sheets(&s, &active, false, false, 1).is_empty(), "unverified styles start off");
        set_page_css(&s, id, true).unwrap();
        let active = current(&s, true, false);
        assert_eq!(profile_sheets(&s, &active, false, false, 1).len(), 1);
        assert!(profile_sheets(&s, &active, true, false, 1).is_empty(), "safe mode");
        assert!(profile_sheets(&s, &active, false, true, 1).is_empty(), "private");
        set_pages(&s, 1, false).unwrap();
        assert!(profile_sheets(&s, &active, false, false, 1).is_empty() && !pages_on(&s, 1) && pages_on(&s, 2));
        assert_eq!(current(&s, true, true).id, ThemeRef::DARK, "safe mode shows the built-in theme");
    }

    #[test]
    fn each_effect_once_named_in_settings_becomes_its_official_copy_once() {
        let (_d, s) = store();
        let active = current(&s, false, false);
        let theme = Style::from_theme(&active.parsed.tokens);
        for (name, css) in crate::effects::RETIRED {
            s.set_setting(SEARCH_EFFECT_SETTING, &name.to_uppercase()).unwrap();
            let drawn = search_effect(&s, &active);
            assert_eq!(drawn, SearchEffect { style: Style { kind: Effect::parse(name).unwrap(), ..theme }, notice: None }, "{name}: today's look");
            let EffectChoice::Installed(id) = effect_choice(&s) else { panic!("{name} was not adopted") };
            let row = s.effect(id).unwrap().unwrap();
            assert_eq!((row.source, row.css.as_str(), row.sha256), (format!("official:{name}"), css, sha256(css.as_bytes())));
            assert_eq!(row.kind, *name);
            s.set_setting(SEARCH_EFFECT_SETTING, name).unwrap();
            assert_eq!(effect_choice(&s), EffectChoice::Installed(id), "{name}: an installed copy is reused");
        }
        assert_eq!(s.effects().unwrap().len(), 4);
        let (_d2, fresh) = store();
        merge_revocations(&fresh, &Revocations { sha256: vec![sha256(crate::effects::RETIRED[0].1.as_bytes())] });
        fresh.set_setting(SEARCH_EFFECT_SETTING, crate::effects::RETIRED[0].0).unwrap();
        assert_eq!((effect_choice(&fresh), fresh.effects().unwrap().len()), (EffectChoice::Theme, 0), "a withdrawn copy is not installed");
        let notice = "\u{201C}Glow\u{201D} was withdrawn as unsafe and is no longer used.".to_owned();
        assert_eq!(search_effect(&fresh, &active), SearchEffect { style: theme, notice: Some(notice.clone()) }, "and says why");
        assert_eq!(effect_notice(&fresh), Some(notice));
        s.set_setting(SEARCH_EFFECT_SETTING, "fire").unwrap();
        assert_eq!(effect_choice(&s), EffectChoice::Theme);
        assert_eq!(s.effects().unwrap().len(), 4);
    }

    #[test]
    fn an_effect_falls_back_to_the_themes_when_removed_or_withdrawn() {
        let (_d, s) = store();
        let active = current(&s, false, false);
        let theme = Style::from_theme(&active.parsed.tokens);
        assert_eq!(search_effect(&s, &active), SearchEffect { style: theme, notice: None });
        s.set_setting(SEARCH_EFFECT_SETTING, "sparkle").unwrap();
        let EffectChoice::Installed(id) = effect_choice(&s) else { panic!() };
        assert_eq!(search_effect(&s, &active).style.kind, Effect::Sparkle);
        let css = "@tarn-effect { name: Mine; } :root { --tarn-effect: aurora; --tarn-effect-colors: #102030, #405060; --tarn-effect-speed: 80 }";
        let mine = crate::effect_file::save(&s, 0, "file", css, Origin { sha256: sha256(css.as_bytes()), ..Default::default() }, 1).unwrap();
        set_effect_choice(&s, EffectChoice::Installed(mine)).unwrap();
        assert_eq!(search_effect(&s, &active).style, Style::new(Effect::Aurora, &[0x102030ff, 0x405060ff], 100, 80), "its own colours");
        merge_revocations(&s, &Revocations { sha256: vec![sha256(css.as_bytes())] });
        let drawn = search_effect(&s, &active);
        assert_eq!(drawn.style, theme);
        assert!(drawn.notice.unwrap().contains("\u{201C}Mine\u{201D} was withdrawn"));
        s.set_setting(SEARCH_EFFECT_SETTING, "effect:999").unwrap();
        assert!(search_effect(&s, &active).notice.unwrap().contains("removed"));
        set_effect_choice(&s, EffectChoice::Installed(id)).unwrap();
        remove_effect(&s, mine).unwrap();
        assert_eq!(effect_choice(&s), EffectChoice::Installed(id), "removing another effect keeps the choice");
        remove_effect(&s, id).unwrap();
        assert_eq!((effect_choice(&s), s.effect(id).unwrap()), (EffectChoice::Theme, None));
        s.set_setting(SEARCH_EFFECT_SETTING, "glow").unwrap();
        let EffectChoice::Installed(glow) = effect_choice(&s) else { panic!() };
        s.set_setting(SEARCH_EFFECT_SETTING, "Glow").unwrap();
        remove_effect(&s, glow).unwrap();
        assert_eq!(
            (s.setting(SEARCH_EFFECT_SETTING).unwrap().as_deref(), s.effects().unwrap().len()),
            (Some("theme"), 0),
            "a legacy name is not adopted again"
        );
        let other = add_effect(&s, ":root { --tarn-effect: flames }", 2).unwrap();
        s.set_setting(SEARCH_EFFECT_SETTING, "fire").unwrap();
        remove_effect(&s, other).unwrap();
        assert_eq!(s.setting(SEARCH_EFFECT_SETTING).unwrap().as_deref(), Some("fire"), "an unrelated choice is kept");
    }

    #[test]
    fn effects_cycle_from_the_palette_and_follow_the_users_accent() {
        let (_d, s) = store();
        let active = current(&s, false, false);
        assert!(crate::prefs::set_accent_choice(&s, 3));
        let accent = crate::prefs::accent(&s).unwrap() << 8 | 0xff;
        assert_eq!(search_effect(&s, &active).style.color(0), Some(accent), "an effect without colours takes the user's accent");
        assert_eq!(next_effect(&s), Ok(EffectChoice::None));
        assert_eq!(next_effect(&s), Ok(EffectChoice::Theme), "nothing installed: theme and none only");
        let css = "@tarn-effect { name: Mine; } :root { --tarn-effect: glow }";
        let mine = add_effect(&s, css, 1).unwrap();
        assert_eq!((effect_choice(&s), s.effect(mine).unwrap().unwrap().source.as_str()), (EffectChoice::Installed(mine), "file"));
        assert_eq!(search_effect(&s, &active).style.color(0), Some(accent));
        assert_eq!(next_effect(&s), Ok(EffectChoice::Theme));
        assert_eq!(next_effect(&s), Ok(EffectChoice::None));
        assert_eq!(next_effect(&s), Ok(EffectChoice::Installed(mine)));
        merge_revocations(&s, &Revocations { sha256: vec![sha256(css.as_bytes())] });
        assert_eq!(next_effect(&s), Ok(EffectChoice::Theme), "a withdrawn effect is skipped");
        assert_eq!(next_effect(&s), Ok(EffectChoice::None));
        assert!(add_effect(&s, css, 2).unwrap_err().contains("withdrawn"));
        let rows = effect_rows(&s);
        assert_eq!((rows.len(), rows[0].withdrawn, rows[0].badge.as_str()), (1, true, "Withdrawn as unsafe"));
        set_effect_choice(&s, EffectChoice::Installed(mine)).unwrap();
        assert!(effect_notice(&s).unwrap().contains("withdrawn"));
        set_effect_choice(&s, EffectChoice::None).unwrap();
        assert_eq!(effect_notice(&s), None);
    }

    #[test]
    fn the_backdrop_is_the_themes_fog_or_layers_until_the_user_picks_another() {
        let (_d, s) = store();
        let active = current(&s, false, false);
        assert_eq!((backdrop_choice(&s), scene(&s, &active)), (BackdropChoice::Theme, scene_of_theme(&active)), "the Tarn theme's own backdrop by default");
        add(&s, "@tarn-theme { name: P; }", 1).unwrap();
        let active = current(&s, false, false);
        assert_eq!(scene(&s, &active), Scene::fog(&active.parsed.tokens), "a theme without layers draws its fog");
        let layered = add(&s, "@tarn-theme { name: L; } :root { --tarn-fog-1: #010203; } @tarn-layer waves { count: 2; }", 1).unwrap();
        let active = current(&s, false, false);
        assert_eq!(active.id, ThemeRef::Stored(layered));
        let drawn = scene(&s, &active);
        assert_eq!((drawn.layers.len(), drawn.layers[0].colors.clone()), (1, active.parsed.tokens.fog.to_vec()), "the theme's layers in its fog colours");
        set_backdrop_choice(&s, BackdropChoice::None).unwrap();
        assert_eq!((backdrop_choice(&s), scene(&s, &active)), (BackdropChoice::None, Scene::default()));
        let css = "@tarn-backdrop { name: Rain; } @tarn-layer particles { motion: fall; colors: #8ab4ff; } @tarn-layer blobs { }";
        let rain = add_backdrop(&s, css, 2).unwrap();
        assert_eq!((backdrop_choice(&s), s.backdrop(rain).unwrap().unwrap().source.as_str()), (BackdropChoice::Installed(rain), "file"));
        let drawn = scene(&s, &active);
        assert_eq!((drawn.layers[0].colors.clone(), drawn.layers[1].colors.clone()), (vec![0x8ab4ffff], active.parsed.tokens.fog.to_vec()));
        assert_eq!(backdrop_notice(&s), None);
        assert_eq!(next_backdrop(&s), Ok(BackdropChoice::Theme));
        assert_eq!(next_backdrop(&s), Ok(BackdropChoice::None));
        assert_eq!(next_backdrop(&s), Ok(BackdropChoice::Installed(rain)));
        merge_revocations(&s, &Revocations { sha256: vec![sha256(css.as_bytes())] });
        assert_eq!(scene(&s, &active), scene_of_theme(&active), "a withdrawn backdrop falls back to the theme's");
        assert!(backdrop_notice(&s).unwrap().contains("\u{201C}Rain\u{201D} was withdrawn"));
        let rows = backdrop_rows(&s);
        assert_eq!((rows.len(), rows[0].withdrawn, rows[0].badge.as_str()), (1, true, "Withdrawn as unsafe"));
        assert_eq!(next_backdrop(&s), Ok(BackdropChoice::Theme), "a withdrawn backdrop is skipped");
        assert_eq!(next_backdrop(&s), Ok(BackdropChoice::None));
        assert_eq!(next_backdrop(&s), Ok(BackdropChoice::Theme));
        assert!(add_backdrop(&s, css, 3).unwrap_err().contains("withdrawn"));
        assert!(add_backdrop(&s, "@tarn-layer waves { }", 3).unwrap_err().contains("not a backdrop"));
        s.set_setting(BACKDROP_SETTING, "backdrop:999").unwrap();
        assert!(backdrop_notice(&s).unwrap().contains("removed"));
        s.set_setting(BACKDROP_SETTING, "fog").unwrap();
        assert_eq!(backdrop_choice(&s), BackdropChoice::Theme);
        set_backdrop_choice(&s, BackdropChoice::Installed(rain)).unwrap();
        remove_backdrop(&s, rain).unwrap();
        assert_eq!((backdrop_choice(&s), s.backdrop(rain).unwrap(), backdrop_rows(&s).len()), (BackdropChoice::Theme, None, 0));
    }

    fn scene_of_theme(active: &Active) -> Scene {
        active.parsed.backdrop.clone().unwrap().with_theme(&active.parsed.tokens)
    }

    #[test]
    fn turning_match_system_on_moves_a_light_pick_to_the_light_slot() {
        let (_d, s) = store();
        let id = add(&s, MINE, 1).unwrap();
        assert_eq!(Selection::load(&s).dark, ThemeRef::Stored(id));
        set_match_system(&s, true).unwrap();
        let selection = Selection::load(&s);
        assert_eq!((selection.light, selection.dark, selection.match_system), (ThemeRef::Stored(id), ThemeRef::DARK, true));
    }

    #[test]
    fn a_new_profile_offers_the_built_in_themes() {
        let (_d, s) = store();
        let names: Vec<String> = cards(&s).into_iter().filter(|c| c.badge == "Built in").map(|c| c.name).collect();
        assert_eq!(names, ["Tarn", "Tarn Light", "High Contrast", "Lake", "Lake Light"]);
    }

    #[test]
    fn match_system_picks_by_appearance_and_reset_goes_back_to_tarn() {
        let (_d, s) = store();
        set_match_system(&s, true).unwrap();
        let id = add(&s, MINE, 1).unwrap();
        assert_eq!(Selection::load(&s).light, ThemeRef::Stored(id));
        assert_eq!(current(&s, true, false).id, ThemeRef::Stored(id));
        assert_eq!(current(&s, false, false).id, ThemeRef::DARK);
        select(&s, ThemeRef::BuiltIn("high-contrast"), Scheme::Dark).unwrap();
        assert_eq!(current(&s, false, false).id, ThemeRef::BuiltIn("high-contrast"));
        reset(&s).unwrap();
        assert_eq!(Selection::load(&s), Selection { dark: ThemeRef::DARK, light: ThemeRef::LIGHT, match_system: true });
    }

    #[test]
    fn withdrawn_themes_stop_showing_and_cannot_be_added_copied_or_saved() {
        let (_d, s) = store();
        let id = add(&s, MINE, 1).unwrap();
        let hash = sha256(MINE.as_bytes());
        assert!(!merge_revocations(&s, &Revocations { sha256: vec![] }));
        assert!(merge_revocations(&s, &Revocations { sha256: vec![hash.clone()] }));
        assert!(!merge_revocations(&s, &Revocations { sha256: vec![hash] }), "nothing new");
        let active = current(&s, false, false);
        assert_eq!(active.id, ThemeRef::LIGHT, "the built-in theme of its scheme");
        assert!(active.notice.unwrap().contains("withdrawn"));
        assert!(cards(&s).iter().any(|c| c.withdrawn && c.badge == "Withdrawn as unsafe"));
        assert!(duplicate(&s, &ThemeRef::Stored(id), 2).unwrap_err().contains("withdrawn"));
        assert!(exportable(&s, &ThemeRef::Stored(id)).is_err());
        remove(&s, id).unwrap();
        assert!(add(&s, MINE, 3).unwrap_err().contains("withdrawn"));
        assert!(exportable(&s, &ThemeRef::DARK).unwrap().contains("--tarn-"));
    }

    #[test]
    fn a_withdrawn_repository_stays_withdrawn_after_its_theme_is_removed() {
        let (_d, s) = store();
        let origin = Origin { repo_id: 7, owner_id: 8, tag: "v1".into(), sha256: "a".repeat(64) };
        let id = theme::save(&s, 0, "github:7:o/r", MINE, origin, 1).unwrap();
        assert_eq!(badge("github:7:o/r"), "Unverified · o/r");
        assert!(!withdrawn(&s, "", Some(7)));
        let copy = theme::duplicate(&s, &ThemeRef::Stored(id), 2).unwrap();
        let other = Origin { repo_id: 7, owner_id: 8, tag: "v2".into(), sha256: "b".repeat(64) };
        theme::save(&s, 0, "github:7:o/r", MINE, other, 1).unwrap();
        merge_revocations(&s, &Revocations { sha256: vec!["b".repeat(64)] });
        assert!(duplicate(&s, &ThemeRef::Stored(copy), 3).unwrap_err().contains("withdrawn"), "a copy keeps its repository");
        assert!(cards(&s).iter().any(|c| c.stored == Some(copy) && c.withdrawn));
        remove(&s, id).unwrap();
        assert!(withdrawn(&s, "", Some(7)) && !withdrawn(&s, "", Some(9)));
        let origin = Origin { repo_id: 9, owner_id: 8, tag: "v1".into(), sha256: "c".repeat(64) };
        let backdrop = crate::backdrop_file::save(&s, 0, "github:9:o/b", "@tarn-backdrop { name: B; } @tarn-layer blobs { }", origin, 1).unwrap();
        merge_revocations(&s, &Revocations { sha256: vec!["c".repeat(64)] });
        remove_backdrop(&s, backdrop).unwrap();
        assert!(withdrawn(&s, "", Some(9)), "a backdrop's repository too");
    }

    #[test]
    fn copies_are_yours_and_names_are_one_clean_line() {
        let (_d, s) = store();
        let copy = duplicate(&s, &ThemeRef::DARK, 1).unwrap();
        let card = cards(&s).into_iter().find(|c| c.stored == Some(copy)).unwrap();
        assert!(card.editable && card.badge == "Yours" && card.name.ends_with("Copy"));
        theme::set_color(&s, copy, "accent", "#0a7aff", 2).unwrap();
        assert_eq!(theme::parse(&theme::css_of(&s, &ThemeRef::Stored(copy)).unwrap(), Source::Yours).unwrap().tokens.accent, 0x0a7affff);
        assert_eq!(shown("a\u{202e}b\n  c\u{7}"), "ab c");
        assert_eq!((hex(0x1f75b0ff), hex(0x1f75b080)), ("#1f75b0".to_owned(), "#1f75b080".to_owned()));
        assert_eq!(badge("official:x"), "Official");
    }

    #[test]
    fn a_space_shows_its_own_theme_until_it_is_gone_or_withdrawn() {
        let (_d, s) = store();
        let profile = s.create_profile("P", "u", false).unwrap();
        let mut space = SpaceRef { private: false, space: s.create_space(profile.id, "Work", "").unwrap() };
        assert_eq!(space_pick(Some(&space)), None, "a new space shows the chosen theme");
        let mine = add(&s, MINE, 1).unwrap();
        select(&s, ThemeRef::DARK, Scheme::Dark).unwrap();
        space.space.theme_id = Some(ThemeRef::Stored(mine).key());
        let pick = space_pick(Some(&space));
        assert_eq!(pick, Some(ThemeRef::Stored(mine)));
        assert_eq!(for_space(&s, pick.as_ref(), false).unwrap().id, ThemeRef::Stored(mine), "whatever the appearance");
        assert_eq!(for_space(&s, pick.as_ref(), true), None, "safe mode");
        assert_eq!(space_pick(Some(&SpaceRef { private: true, ..space.clone() })), None, "private spaces keep the chosen theme");
        space.space.theme_id = Some("builtin:nope".into());
        assert_eq!(space_pick(Some(&space)), None);
        assert_eq!(for_space(&s, Some(&ThemeRef::BuiltIn("high-contrast")), false).unwrap().id, ThemeRef::BuiltIn("high-contrast"));
        assert_eq!(for_space(&s, Some(&ThemeRef::Stored(999)), false), None, "a theme this device does not have");

        let choices = space_choices(&s);
        assert_eq!(choices[0], (None, SPACE_DEFAULT.to_owned()));
        let mine_at = choices.iter().position(|(id, _)| *id == Some(ThemeRef::Stored(mine))).unwrap();
        assert_eq!(space_choice(&choices, None, mine_at as isize).unwrap().0, Some(ThemeRef::Stored(mine)));
        assert_eq!(space_choice(&choices, None, -1), choices.last(), "steps wrap");
        assert_eq!(space_choice(&choices, choices.last().unwrap().0.as_ref(), 1).unwrap().0, None);
        assert_eq!(space_choice(&choices, Some(&ThemeRef::Stored(999)), 0).unwrap().1, SPACE_DEFAULT, "an unlisted pick shows as Default");
        assert_eq!(space_choice(&[], None, 1), None);
        assert!(choices.contains(&(Some(ThemeRef::Stored(mine)), "Mine".to_owned())));
        merge_revocations(&s, &Revocations { sha256: vec![sha256(MINE.as_bytes())] });
        assert_eq!(for_space(&s, Some(&ThemeRef::Stored(mine)), false), None, "withdrawn");
        assert!(!space_choices(&s).iter().any(|(id, _)| *id == Some(ThemeRef::Stored(mine))));

        s.set_space_theme(space.space.id, Some(&ThemeRef::Stored(mine).key())).unwrap();
        remove(&s, mine).unwrap();
        assert_eq!(s.spaces(profile.id).unwrap()[0].theme_id, None, "removing the theme sends the space back to Default");
    }

    #[test]
    fn the_design_defaults_round_trip_and_ignore_garbage() {
        let (_d, s) = store();
        assert_eq!((glass_on(&s), glass_settings(&s)), (false, Glass { transparency: 60, blur: true, corners: Corners::Round }));
        set_glass_on(&s, true).unwrap();
        set_corners(&s, Corners::Rounder).unwrap();
        s.set_setting("design.transparency", "100").unwrap();
        s.set_setting("design.blur", "off").unwrap();
        assert_eq!((glass_on(&s), glass_settings(&s)), (true, Glass { transparency: 60, blur: true, corners: Corners::Rounder }));
        s.set_setting(CORNERS_SETTING, "pointy").unwrap();
        s.set_setting(DESIGN_SETTING, "other").unwrap();
        assert_eq!((glass_on(&s), glass_settings(&s).corners), (false, Corners::Round));
    }

    #[test]
    fn glass_is_the_style_where_the_system_draws_liquid_glass_until_one_is_picked() {
        assert!(glass_or_default(None, true));
        assert!(!glass_or_default(None, false));
        assert!(!glass_or_default(Some("classic"), true));
        assert!(glass_or_default(Some("glass"), false));
        assert!(!glass_or_default(Some("other"), true));
    }

    #[test]
    fn look_is_classic_unless_glass_is_on_and_safe_mode_is_not() {
        let (_d, s) = store();
        let active = current(&s, false, false);
        let classic = Look { tokens: active.parsed.tokens, window: Backing::Opaque, transparency: 0 };
        assert_eq!(look(&s, &active, false, Backing::Blurred), classic);
        set_glass_on(&s, true).unwrap();
        assert_eq!(look(&s, &active, true, Backing::Blurred), classic);
        let solid_window = look(&s, &active, false, Backing::Blurred);
        assert!(!solid_window.tokens.see_through && solid_window.window == Backing::Opaque && solid_window.transparency == 0);
        set_see_through(&s, true).unwrap();
        assert_eq!(look(&s, &active, true, Backing::Blurred), classic);
        let glassy = look(&s, &active, false, Backing::Blurred);
        assert!(glassy.tokens.see_through && glassy.window == Backing::Blurred && glassy.transparency > 0);
        assert_eq!(look(&s, &active, false, Backing::Opaque).window, Backing::Opaque);
    }

    #[test]
    fn the_see_through_note_names_why_the_window_stays_opaque() {
        assert!(see_through_note(true, 0, true).starts_with("Safe mode"));
        assert!(see_through_note(true, 0, false).contains("stays opaque"));
        assert!(see_through_note(true, 40, false).starts_with("Shows the desktop"));
        assert!(see_through_note(false, 0, false).starts_with("Shows the desktop"));
    }

    #[test]
    fn classic_keeps_the_themes_corners_until_others_are_picked() {
        let (_d, s) = store();
        assert_eq!(classic_corners(&s), Corners::Theme);
        assert_eq!((classic_default(true, Corners::Round), classic_default(false, Corners::Round)), (Corners::Round, Corners::Theme));
        set_corners(&s, Corners::Rounder).unwrap();
        assert_eq!(classic_corners(&s), Corners::Theme, "Glass's choice stays Glass's");
        set_classic_corners(&s, Corners::Square).unwrap();
        assert_eq!((classic_corners(&s), glass_settings(&s).corners), (Corners::Square, Corners::Rounder));
    }

    #[test]
    fn reset_clears_the_design() {
        let (_d, s) = store();
        set_glass_on(&s, true).unwrap();
        set_see_through(&s, true).unwrap();
        set_corners(&s, Corners::Theme).unwrap();
        set_classic_corners(&s, Corners::Square).unwrap();
        crate::frame::set_margin(&s, 0).unwrap();
        reset(&s).unwrap();
        assert_eq!((glass_on(&s), glass_settings(&s), SEE_THROUGH.on(&s)), (false, Glass::default(), false));
        assert_eq!((classic_corners(&s), crate::frame::margin(&s)), (Corners::Theme, crate::frame::DEFAULT));
    }

    #[test]
    fn the_engines_take_as_much_theme_css_as_a_profile_gets() {
        assert_eq!(engine::page_scripts::MAX_THEME_SHEETS, store::MAX_SITE_CSS);
    }

    #[test]
    fn no_cached_bundle_withdraws_nothing() {
        let (dir, s) = store();
        assert!(!merge_cached_bundle(&s, &dir.path().join("filters")));
        assert!(revoked(&s).is_empty());
    }

    #[test]
    fn theme_files_must_be_small_css_text() {
        let dir = tempfile::tempdir().unwrap();
        let css = dir.path().join("t.css");
        std::fs::write(&css, MINE).unwrap();
        assert_eq!(read_file(&css).unwrap(), MINE);
        assert!(read_file(&dir.path().join("t.txt")).unwrap_err().contains(".css"));
        std::fs::write(&css, vec![b' '; theme::MAX_THEME_BYTES + 1]).unwrap();
        assert!(read_file(&css).is_err());
        std::fs::write(&css, [0xff, 0xfe]).unwrap();
        assert!(read_file(&css).unwrap_err().contains("UTF-8"));
        assert_eq!(read_bytes("Lagoon.CSS", b"a".to_vec()).unwrap(), "a");
        assert!(read_bytes("theme.txt", b"a".to_vec()).is_err());
        assert!(read_bytes("t.css", vec![b' '; theme::MAX_THEME_BYTES + 1]).is_err());
    }

    #[test]
    fn your_colours_is_one_theme_rewritten_in_place() {
        let (_d, s) = store();
        assert_eq!(your_colours(&s), None);
        let tint = Tint { colours: vec![0xa550a7, 0x0a7aff], intensity: 80, angle: 135, light: false };
        let id = set_your_colours(&s, &tint, 1).unwrap();
        assert_eq!(your_colours(&s).as_ref(), Some(&tint));
        assert_eq!(Selection::load(&s).dark, ThemeRef::Stored(id));
        let active = current(&s, false, false);
        assert_eq!(active.parsed.meta.name, YOUR_COLOURS_NAME);
        assert_eq!(active.parsed.tokens.accent, 0xa550a7ff);
        let again = set_your_colours(&s, &Tint { intensity: 20, ..tint.clone() }, 2).unwrap();
        assert_eq!(again, id, "rewritten, not added");
        assert_eq!(cards(&s).iter().filter(|c| c.name == YOUR_COLOURS_NAME).count(), 1);
        assert_eq!(s.theme(id).unwrap().unwrap().source, "yours", "Tarn wrote it, so it is the user's own, not Unverified");
        remove(&s, id).unwrap();
        let other = add(&s, "@tarn-theme { name: \"Other\"; scheme: dark; }\n:root { --tarn-accent: #ff0000; }", 4).unwrap();
        let mine = set_your_colours(&s, &tint, 5).unwrap();
        assert_ne!(mine, other);
        assert_eq!(s.theme(other).unwrap().unwrap().name, "Other", "a theme that took the old id is left alone");
        assert!(set_your_colours(&s, &Tint { colours: vec![], ..tint.clone() }, 3).is_err());
        assert!(set_your_colours(&s, &Tint { colours: vec![1, 2, 3], ..tint }, 3).is_err());
        for bad in ["", "zzzzzz;60;135;dark", "a550a7;101;135;dark", "a550a7;60;360;dark", "a550a7;60;1;dim", "a550a7,1,2;60;1;dark", "a550a7;60;1;dark;x"] {
            s.set_setting(YOUR_COLOURS_SETTING, bad).unwrap();
            assert_eq!(your_colours(&s), None, "{bad}");
        }
    }

    #[test]
    fn each_appearance_shows_the_theme_chosen_for_it() {
        let s = Store::open_in_memory().unwrap();
        let shown = |scheme| for_scheme(&s, scheme, false).id;
        assert_eq!((shown(Scheme::Dark), shown(Scheme::Light)), (ThemeRef::DARK, ThemeRef::LIGHT));
        select(&s, ThemeRef::BuiltIn("lake-light"), Scheme::Light).unwrap();
        assert_eq!((shown(Scheme::Dark), shown(Scheme::Light)), (ThemeRef::DARK, ThemeRef::BuiltIn("lake-light")), "a light pick in the dark slot");
        choose(&s, ThemeRef::BuiltIn("lake"), Scheme::Dark).unwrap();
        assert_eq!((shown(Scheme::Dark), shown(Scheme::Light)), (ThemeRef::BuiltIn("lake"), ThemeRef::BuiltIn("lake-light")));
        assert_eq!(for_scheme(&s, Scheme::Dark, true).id, ThemeRef::DARK, "safe mode");
    }
}
