// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use browser_core::theme::{Active, Selection, ThemeRef};
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::time::{Duration, Instant};

use gpui::{App, WindowAppearance, WindowBackgroundAppearance};
use ui::theme::Theme;

use crate::shared::AppCore;

/// The theme in use, what decided it, and whether safe mode replaced it for this run.
#[derive(Default)]
pub(crate) struct State {
    pub active: Option<Active>,
    /// Shift was held at launch: the built-in theme shows, without page styles, until quit.
    pub safe: bool,
    pub system_light: bool,
    pub reached: u8,
    pub glass: bool,
    /// The theme of the space in the window in front, if it picked one; tokens are process-wide.
    pub space: Option<ThemeRef>,
    pub store_sheet: browser_core::extensions::install::StoreSheet<browser_core::theme_fetch::StoreOffer>,
    pub store_busy: bool,
    pub effect_notice: Option<String>,
    pub backdrop_notice: Option<String>,
}

pub(crate) fn merge_revocations(core: &AppCore, list: &shield::revocations::Revocations) -> bool {
    browser_core::theme_library::merge_revocations(&core.disk, list)
}

/// 0 while the system decides, else what the page in front calls for (1 light, 2 dark) or the start
/// page's backdrop (3 light, 4 dark), which also turns a theme picked for every system look.
static PAGE: AtomicU8 = AtomicU8::new(0);
static PAGES_DARK: AtomicBool = AtomicBool::new(false);
static LAKE: AtomicBool = AtomicBool::new(false);
/// Whether an installed backdrop is light (1) or dark (2), 0 for any other.
static BACKDROP: AtomicU8 = AtomicU8::new(0);

/// Whether the start page is the lake: while the chrome floats, unless another backdrop is chosen
/// or the theme has no glass.
pub(crate) fn lake() -> bool {
    Theme::floats() && LAKE.load(Ordering::Relaxed)
}

pub(crate) fn backdrop_tone() -> Option<bool> {
    match BACKDROP.load(Ordering::Relaxed) {
        0 => None,
        tone => Some(tone == 1),
    }
}

/// Whether the start page floats its search field and sites over the backdrop.
pub(crate) fn floating_start() -> bool {
    Theme::floats() && Theme::tokens().glass > 0
}

/// The scheme pages are told: the user's or the space's, never the one the glass took from a page.
pub(crate) fn pages_dark() -> bool {
    PAGES_DARK.load(Ordering::Relaxed)
}

/// How long the glass keeps a page's scheme at least, so a flashing page cannot flash the shell.
const KEPT: Duration = Duration::from_millis(500);

thread_local! {
    static FOLLOWED: Cell<Option<Instant>> = const { Cell::new(None) };
    static WAITING: Cell<bool> = const { Cell::new(false) };
}

/// Glass is light over light pages and dark over dark ones; `None` gives the choice back to the system.
pub(crate) fn follow_page(light: Option<bool>, start: bool, cx: &mut App) {
    let wanted = light.map_or(0, |light| u8::from(!light) + if start { 3 } else { 1 });
    if PAGE.load(Ordering::Relaxed) == wanted {
        return;
    }
    let wait = FOLLOWED.get().map_or(Duration::ZERO, |at| KEPT.saturating_sub(at.elapsed()));
    if !wait.is_zero() {
        if !WAITING.replace(true) {
            cx.spawn(async move |cx| {
                cx.background_executor().timer(wait).await;
                WAITING.set(false);
                cx.update(|cx| cx.refresh_windows()).ok();
            })
            .detach();
        }
        return;
    }
    FOLLOWED.set(Some(Instant::now()));
    PAGE.store(wanted, Ordering::Relaxed);
    cx.defer(|cx| {
        apply(&crate::shared::core(cx), system_light(cx));
        refresh(cx);
    });
}

pub(crate) fn system_light(cx: &App) -> bool {
    matches!(cx.window_appearance(), WindowAppearance::Light | WindowAppearance::VibrantLight)
}

/// Loads the theme of the space in front, else the chosen one (or the built-in one in safe mode),
/// into `ui::theme`, then the user's accent on top; the caller refreshes the windows. Website
/// styles and the scheme pages are told stay those the system calls for, whatever a page did to the glass.
pub(crate) fn apply(core: &AppCore, system_light: bool) {
    let mut state = core.themes.borrow_mut();
    state.system_light = system_light;
    let active = browser_core::theme_library::current(&core.disk, system_light, state.safe);
    let shown = browser_core::theme_library::for_space(&core.disk, state.space.as_ref(), state.safe);
    PAGES_DARK.store(shown.as_ref().unwrap_or(&active).parsed.meta.scheme == browser_core::theme::Scheme::Dark, Ordering::Relaxed);
    let (light, faced) = match PAGE.load(Ordering::Relaxed) {
        page @ 1..=2 => (page == 1, None),
        start @ 3.. => (system_light, Some(start == 3)),
        0 => (system_light, None),
    };
    let over_page = (light != system_light).then(|| browser_core::theme_library::current(&core.disk, light, state.safe));
    let shown = shown.as_ref().or(over_page.as_ref()).unwrap_or(&active);
    let effect = browser_core::theme_library::search_effect(&core.disk, shown);
    LAKE.store(browser_core::theme_library::draws_lake(&core.disk, shown), Ordering::Relaxed);
    let facing = faced.and_then(|light| browser_core::theme_library::facing(&core.disk, shown, light, state.safe));
    let shown = facing.as_ref().unwrap_or(shown);
    let p = &shown.parsed;
    let can = if cfg!(target_os = "macos") { browser_core::theme::Backing::Blurred } else { browser_core::theme::Backing::Opaque };
    let look = browser_core::theme_library::look(&core.disk, shown, state.safe, can);
    Theme::set_tokens(browser_core::prefs::accented(look.tokens, &core.disk), p.meta.scheme, p.font.clone());
    Theme::set_frame(browser_core::frame::margin(&core.disk));
    let liquid = apply_glass(&core.disk);
    Theme::set_liquid_clear(browser_core::theme_library::LIQUID_CLEAR.on(&core.disk));
    // Liquid Glass sits below GPUI's layer, which an opaque window would hide; its window is
    // opaque through the platform fills instead.
    let backing = match look.window {
        browser_core::theme::Backing::Opaque if liquid => CLEAR,
        browser_core::theme::Backing::Opaque => OPAQUE,
        browser_core::theme::Backing::Clear => CLEAR,
        browser_core::theme::Backing::Blurred => BLURRED,
    };
    BACKING.store(backing, Ordering::Relaxed);
    state.reached = look.transparency;
    state.glass = browser_core::theme_library::glass_on(&core.disk);
    let tone = browser_core::theme_library::backdrop_tone(&core.disk);
    BACKDROP.store(tone.map_or(0, |light| if light { 1 } else { 2 }), Ordering::Relaxed);
    Theme::set_search_effect(effect.style);
    Theme::set_scene(browser_core::theme_library::scene(&core.disk, shown));
    state.backdrop_notice = browser_core::theme_library::backdrop_notice(&core.disk);
    state.effect_notice = effect.notice;
    state.active = Some(active);
}

/// Shows `pick`, the theme of the space in the window now in front, when it differs from the one
/// shown.
pub(crate) fn follow_space(pick: Option<ThemeRef>, cx: &mut App) {
    let core = crate::shared::core(cx);
    if core.themes.borrow().space == pick {
        return;
    }
    core.themes.borrow_mut().space = pick;
    apply(&core, system_light(cx));
    refresh(cx);
}

/// Glass controls follow the Glass style: the system's Liquid Glass where it has one, else Tarn's
/// drawn glass. Returns whether the system's is on.
pub(crate) fn apply_glass(disk: &store::Store) -> bool {
    let on = browser_core::theme_library::glass_on(disk).then_some(browser_core::theme_library::LIQUID_CLEARNESS);
    let native = liquid_available();
    Theme::set_liquid(on.filter(|_| native));
    Theme::set_drawn_glass(on.filter(|_| !native));
    on.is_some() && native
}

/// The system's Liquid Glass material, which macOS has from version 26.
pub(crate) fn liquid_available() -> bool {
    cfg!(target_os = "macos") && gpui::glass_available()
}

static BACKING: AtomicU8 = AtomicU8::new(OPAQUE);
const OPAQUE: u8 = 0;
const CLEAR: u8 = 1;
const BLURRED: u8 = 2;

pub(crate) fn window_background() -> WindowBackgroundAppearance {
    match BACKING.load(Ordering::Relaxed) {
        CLEAR => WindowBackgroundAppearance::Transparent,
        BLURRED => WindowBackgroundAppearance::Blurred,
        _ => WindowBackgroundAppearance::Opaque,
    }
}

/// Deferred, as the caller may be inside the update of one of these windows.
fn refresh(cx: &mut App) {
    cx.defer(|cx| {
        let shells =
            cx.windows().into_iter().filter(|w| w.downcast::<crate::browser::Browser>().is_some() || w.downcast::<crate::settings::SettingsWindow>().is_some());
        for handle in shells.collect::<Vec<_>>() {
            handle
                .update(cx, |_, window, _| {
                    window.set_background_appearance(window_background());
                    if let Some(host) = engine::Host::from_window(window).filter(|_| handle.downcast::<crate::browser::Browser>().is_some()) {
                        let (x, y) = crate::shared::window_buttons();
                        host.place_window_buttons(x, y);
                    }
                })
                .ok();
        }
        cx.refresh_windows();
    });
}

/// Applies the stored theme choice after it or a theme changed, and redraws every window. Pages
/// get changed website styles as they load; Chromium views, which keep the script they were made
/// with, are made again (macOS; on Windows `set_site_styles` restyles open pages and is
/// never true).
pub(crate) fn changed(cx: &mut App) {
    let moved = reapply(cx);
    if !moved.is_empty() {
        crate::shared::each(cx, |b, window, cx| b.restart_views_of(&moved, true, window, cx));
    }
    refresh(cx);
}

/// Loads the theme and hands every open profile its sheets; returns the profiles whose sheets
/// changed.
fn reapply(cx: &mut App) -> Vec<(bool, store::Id)> {
    let core = crate::shared::core(cx);
    apply(&core, system_light(cx));
    let open: Vec<(bool, store::Id)> = core.profiles.borrow().keys().copied().collect();
    open.into_iter().filter(|(private, profile_id)| crate::site_settings::apply_site_styles(&core, *private, *profile_id)).collect()
}

pub(crate) fn pages_on(core: &AppCore, profile_id: store::Id) -> bool {
    browser_core::theme_library::pages_on(&core.disk, profile_id)
}

/// The active theme's website sheets for one profile (`browser_core::theme::page_sheets`).
pub(crate) fn page_sheets(core: &AppCore, private: bool, profile_id: store::Id) -> Vec<(String, String)> {
    let state = core.themes.borrow();
    state.active.as_ref().map(|a| browser_core::theme_library::profile_sheets(&core.disk, a, state.safe, private, profile_id)).unwrap_or_default()
}

pub(crate) fn remember_withdrawn_repos(core: &AppCore) {
    browser_core::theme_library::remember_withdrawn_repos(&core.disk);
}

/// Shift held while the first window opens starts this run in safe mode.
pub(crate) fn enter_safe_mode(core: &AppCore, cx: &mut App) {
    core.themes.borrow_mut().safe = true;
    // The restored tabs loaded with the theme's website styles already; they load again without.
    let moved = reapply(cx);
    if !moved.is_empty() {
        crate::shared::each(cx, |b, window, cx| b.restart_views_of(&moved, false, window, cx));
    }
    refresh(cx);
}

/// Called when macOS switches between light and dark: only a "Match system" choice follows it.
pub(crate) fn appearance_changed(core: &AppCore, cx: &mut App) {
    let light = system_light(cx);
    if core.themes.borrow().system_light == light {
        return;
    }
    let follows = Selection::load(&core.disk).match_system;
    core.themes.borrow_mut().system_light = light;
    if follows {
        // Runs inside a window's update, which `changed` must not lease again.
        cx.defer(changed);
    }
}

/// The accent the theme itself sets, for the "Theme" swatch.
pub(crate) fn theme_accent(core: &AppCore) -> u32 {
    core.themes.borrow().active.as_ref().map_or(browser_core::theme::Tokens::DARK.accent, |a| a.parsed.tokens.accent)
}

pub(crate) use browser_core::theme_fetch::catalog_configured;

pub(crate) fn catalog_dir() -> std::path::PathBuf {
    crate::browser::data_dir().join("catalog-themes")
}

pub(crate) fn cached_catalog() -> Option<shield::catalog::Index> {
    browser_core::theme_fetch::cached_catalog(&catalog_dir())
}
