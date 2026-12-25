// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::{Cell, RefCell};
use std::ops::Deref;
use std::rc::Rc;

use browser_core::windows::{Frame, onto_screen, work_area};
use engine::Event;
use futures::StreamExt;
use futures::channel::{mpsc, oneshot};
use gpui::{App, AppContext, Bounds, DisplayId, Global, Pixels, TitlebarOptions, Window, WindowBounds, WindowOptions, point, px, size};
use store::{Id, SavedWindow};

use crate::browser::{Browser, WindowStart, data_dir};
use crate::prefs::Prefs;
use browser_core::tabs::Torn;

const MINUTE: std::time::Duration = std::time::Duration::from_secs(60);

/// `crate::browser::Core` with what only the GPUI shell knows: the switches, the filter-list status
/// and the extensions found at launch. Every window holds the same one.
pub(crate) struct AppCore {
    core: crate::browser::Core,
    pub prefs: Cell<Prefs>,
    pub filters: RefCell<crate::filters::Status>,
    pub extensions: RefCell<crate::extensions::Extensions>,
    pub tarn: RefCell<crate::tarn_ext::Tarn>,
    /// Download events of every profile's data store, whichever window opened it.
    pub downloads: mpsc::UnboundedSender<(bool, Id, Event)>,
    /// `None` when this build names no update feed.
    pub updater: Option<platform::updater::Updater>,
    /// The version an installed update waits to start on Restart, as the updater last reported.
    pub update_ready: RefCell<Option<String>>,
    /// Check Now is under way, and the last one it started ended without an error.
    pub update_check: Cell<(bool, bool)>,
    /// A browser-data import is reading or writing; only one runs at a time.
    pub importing: Cell<bool>,
    pub themes: RefCell<crate::themes::State>,
    /// Browse for Me's data stores with their profile, which Shield changes reach as a profile's do.
    pub browse_stores: RefCell<Vec<(Id, std::rc::Weak<engine::DataStore>)>>,
}

impl Deref for AppCore {
    type Target = crate::browser::Core;

    fn deref(&self) -> &crate::browser::Core {
        &self.core
    }
}

struct Shared(Rc<AppCore>);

impl Global for Shared {}

pub(crate) fn core(cx: &App) -> Rc<AppCore> {
    cx.global::<Shared>().0.clone()
}

pub(crate) fn try_core(cx: &App) -> Option<Rc<AppCore>> {
    cx.try_global::<Shared>().map(|s| s.0.clone())
}

pub(crate) fn browser_windows(cx: &App) -> usize {
    cx.windows().into_iter().filter(|w| w.downcast::<Browser>().is_some()).count()
}

/// Runs `f` in every browser window except one being updated already, which GPUI cannot lease twice.
pub(crate) fn each(cx: &mut App, f: impl FnMut(&mut Browser, &mut Window, &mut gpui::Context<Browser>)) {
    each_except(cx, None, f);
}

/// `each` from inside a browser's update, skipping that browser: its floating sidebar and popups
/// update it without leasing its window, so GPUI would not refuse it.
pub(crate) fn others(cx: &mut gpui::Context<Browser>, f: impl FnMut(&mut Browser, &mut Window, &mut gpui::Context<Browser>)) {
    let me = cx.entity_id();
    each_except(cx, Some(me), f);
}

fn each_except(cx: &mut App, skip: Option<gpui::EntityId>, mut f: impl FnMut(&mut Browser, &mut Window, &mut gpui::Context<Browser>)) {
    for handle in cx.windows().into_iter().filter_map(|w| w.downcast::<Browser>()) {
        // A window on the stack cannot be read; its update below fails on its own.
        if skip.is_some_and(|me| cx.update_window(handle.into(), |root, _, _| root.entity_id() == me).unwrap_or(true)) {
            continue;
        }
        handle.update(cx, |b, window, cx| f(b, window, cx)).ok();
    }
}

/// Moves the sandboxed app's data out of its container on the first unsandboxed start of a
/// release build; development bundles carry the same bundle ID and must not take an installed
/// app's data. `Ok` carries what kept it there; an error means nothing may start.
#[cfg(target_os = "macos")]
fn move_container() -> Result<Option<String>, std::io::Error> {
    use browser_core::container::{BUNDLE_ID, Outcome, SANDBOXED_ID, move_out};
    if option_env!("TARN_RELEASE_BUILD").is_none_or(str::is_empty)
        || std::env::var_os("TARN_DATA_DIR").is_some()
        || platform::xpc::sandboxed()
        || engine::bundle_identifier().as_deref() != Some(BUNDLE_ID)
    {
        return Ok(None);
    }
    let Some(home) = std::env::home_dir() else { return Ok(None) };
    browser_core::container::move_renamed(&home)?;
    Ok(match move_out(&home)? {
        Outcome::TargetExists(target) => {
            Some(format!("Data of the sandboxed Tarn is still in ~/Library/Containers/{SANDBOXED_ID}: nothing was moved because {} exists.", target.display()))
        }
        Outcome::Moved(skipped) if !skipped.is_empty() => {
            let names: Vec<String> = skipped.iter().map(|p| p.display().to_string()).collect();
            Some(format!("Some data of the sandboxed Tarn stayed in its container because it is a symbolic link: {}.", names.join(", ")))
        }
        Outcome::Nothing | Outcome::Moved(_) => None,
    })
}

/// Only the macOS App Sandbox ever kept Tarn's data elsewhere.
#[cfg(not(target_os = "macos"))]
fn move_container() -> Result<Option<String>, std::io::Error> {
    Ok(None)
}

/// Opens the app-level state and starts what runs once per app: extension discovery, the
/// filter-list task and the archive timer. False when the app quits instead.
pub(crate) fn start(cx: &mut App) -> bool {
    let kept = match move_container() {
        Ok(kept) => kept,
        // Starting would create the targets, so a later launch could never move the data.
        #[cfg(target_os = "macos")]
        Err(e) => {
            let detail = format!(
                "{e}\n\nYour data is unchanged in ~/Library/Containers/{}. Fix the cause (a symbolic link or a folder Tarn cannot write) and open Tarn again; it quits without opening anything until then.",
                browser_core::container::SANDBOXED_ID
            );
            engine::alert("Tarn could not move its data out of the App Sandbox container.", &detail);
            cx.quit();
            return false;
        }
        #[cfg(not(target_os = "macos"))]
        Err(e) => {
            engine::alert("Tarn could not start.", &e.to_string());
            cx.quit();
            return false;
        }
    };
    #[cfg(windows)]
    let kept = browser_core::portable_dir()
        .filter(|dir| *dir == data_dir())
        .and_then(|dir| {
            let e = engine::restrict_to_user(&dir).err()?;
            Some(format!("Other accounts on this computer may read the portable data in {}: its permissions could not be limited to you ({e}).", dir.display()))
        })
        .or(kept);
    let mut core = crate::browser::Core::open(&data_dir(), cfg!(feature = "chromium"));
    engine::startup::mark("store open");
    core.storage_warning = core.storage_warning.or(kept);
    #[cfg(windows)]
    engine::chromium::set_root(&data_dir().join("Chromium"));
    #[cfg(feature = "chromium")]
    crate::browser::prepare_chromium(&core);
    let mut filters = crate::filters::Status::default();
    filters.updates = core.disk.setting(crate::filters::SETTING).ok().flatten().as_deref() != Some("off");
    let prefs = Cell::new(Prefs::load(&core.disk));
    show_logo(prefs.get().get(crate::prefs::Pref::OriginalLogo));
    #[cfg(any(feature = "chromium", windows))]
    chromium_start_prefs(prefs.get());
    let (reports, mut update_reports) = mpsc::unbounded();
    let (checks, nightly) = (prefs.get().get(crate::prefs::Pref::UpdateChecks), prefs.get().get(crate::prefs::Pref::NightlyUpdates));
    let updater = platform::updater::Updater::start(checks, nightly, browser_core::portable_dir().is_some(), &data_dir().join("updates"), move |report| {
        drop(reports.unbounded_send(report))
    });
    let (downloads, mut download_events) = mpsc::unbounded();
    let core = Rc::new(AppCore {
        core,
        prefs,
        filters: RefCell::new(filters),
        extensions: RefCell::default(),
        tarn: RefCell::default(),
        downloads,
        update_ready: RefCell::new(updater.as_ref().and_then(platform::updater::Updater::ready_version)),
        update_check: Cell::new((false, true)),
        updater,
        importing: Cell::new(false),
        themes: RefCell::default(),
        browse_stores: RefCell::default(),
    });
    browser_core::theme_fetch::merge_cached_catalog(&core.disk, &crate::themes::catalog_dir());
    crate::themes::remember_withdrawn_repos(&core);
    browser_core::theme_library::set_system_glass(crate::themes::liquid_available());
    crate::themes::apply(&core, crate::themes::system_light(cx));
    if !core.chromium_allowed() {
        core.default_web_engine.set(store::WebEngine::WebKit);
    }
    core.set_update_checks(core.update_checks());
    cx.set_global(Shared(core.clone()));
    crate::profiles::delete_retired_stores(&core);
    for vault in browser_core::passwords::retired(&core.disk) {
        crate::profiles::purge_passwords(&core, vault, cx);
    }
    crate::extensions::store_host_decisions(core.clone());
    let (tabs, mut extension_tabs) = mpsc::unbounded();
    engine::extensions::on_open_tab(move |seed, url, front| drop(tabs.unbounded_send((seed, url, front))));
    cx.spawn(async move |cx| {
        while let Some((seed, url, front)) = extension_tabs.next().await {
            if cx.update(|cx| crate::extensions::open_tab(&seed, &url, front, cx)).is_err() {
                break;
            }
        }
    })
    .detach();
    #[cfg(any(feature = "chromium", windows))]
    check_chromium(cx);
    let (tarn, mut tarn_events) = mpsc::unbounded();
    core.tarn.borrow_mut().set_sender(tarn);
    cx.spawn(async move |cx| {
        while let Some(msg) = tarn_events.next().await {
            if cx.update(|cx| crate::tarn_ext::on_msg(msg, cx)).is_err() {
                break;
            }
        }
    })
    .detach();
    cx.spawn(async move |cx| {
        let mut wait = crate::tarn_ext::TICK;
        loop {
            cx.background_executor().timer(wait).await;
            let Ok(next) = cx.update(crate::tarn_ext::tick) else { break };
            wait = next;
        }
    })
    .detach();

    let (tx, rx) = oneshot::channel();
    engine::extensions::discover(move |found| drop(tx.send(found)));
    cx.spawn(async move |cx| {
        if let Ok(found) = rx.await {
            cx.update(|cx| crate::extensions::discovered(found, cx)).ok();
        }
    })
    .detach();
    cx.spawn(async move |cx| {
        while let Some((private, profile_id, event)) = download_events.next().await {
            if cx.update(|cx| crate::browser::on_download(private, profile_id, event, cx)).is_err() {
                break;
            }
        }
    })
    .detach();
    cx.spawn(async move |cx| {
        while let Some(report) = update_reports.next().await {
            if cx.update(|cx| updater_reported(report, cx)).is_err() {
                break;
            }
        }
    })
    .detach();
    crate::sync::start(cx);
    crate::filters::spawn(data_dir().join("filters"), core, cx).detach();
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(browser_core::closed::ARCHIVE_INTERVAL).await;
            let archived = cx.update(|cx| {
                each(cx, |b, _, cx| {
                    b.archive_unused_tabs(cx);
                });
                each(cx, |b, window, cx| b.sync_shared(window, cx));
                #[cfg(any(feature = "chromium", windows))]
                check_chromium(cx);
            });
            if archived.is_err() {
                break;
            }
        }
    })
    .detach();
    let (pressure, mut raised) = mpsc::unbounded();
    platform::memory::on_pressure(move || drop(pressure.unbounded_send(())));
    cx.spawn(async move |cx| {
        while raised.next().await.is_some() {
            if cx
                .update(|cx| {
                    each(cx, |b, _, cx| {
                        b.sleep_idle_tabs(cx);
                    })
                })
                .is_err()
            {
                break;
            }
        }
    })
    .detach();
    cx.spawn(async move |cx| {
        let mut was_active = true;
        loop {
            cx.background_executor().timer(MINUTE).await;
            let ticked = cx.update(|cx| {
                let mut closed = false;
                each(cx, |b, window, cx| {
                    closed |= b.sleep_idle_tabs(cx);
                    b.follow_schedule(window, cx);
                });
                let active = engine::app_active();
                if engine::lifecycle::release_memory(closed, std::mem::replace(&mut was_active, active), active) {
                    platform::memory::release_free();
                }
                #[cfg(any(feature = "chromium", windows))]
                count_chromium_blocks(&self::core(cx));
            });
            if ticked.is_err() {
                break;
            }
        }
    })
    .detach();
    cx.on_app_quit(|cx| {
        each(cx, |b, window, _| {
            b.save_all();
            b.save_window(window);
        });
        let core = self::core(cx);
        core.profiles.borrow().values().for_each(|rt| rt.stores().for_each(engine::DataStore::quit_downloads));
        core.retired_stores.borrow().iter().for_each(engine::DataStore::quit_downloads);
        // Before Chromium shuts down, which can take seconds; the installer waits for Tarn to exit.
        if let Some(updater) = &self::core(cx).updater {
            updater.quitting();
        }
        #[cfg(windows)]
        {
            count_chromium_blocks(&self::core(cx));
            engine::chromium::shutdown();
        }
        #[cfg(feature = "chromium")]
        {
            engine::chromium::shutdown();
            count_chromium_blocks(&self::core(cx));
            crate::browser::prepare_chromium(&self::core(cx));
        }
        async {}
    })
    .detach();
    true
}

/// Adds the requests Chromium's filter cancelled to the Shield counters of the profile using Chromium.
#[cfg(feature = "chromium")]
#[cfg(not(windows))]
pub(crate) fn count_chromium_blocks(core: &AppCore) {
    let blocked = engine::chromium::take_blocked();
    let Some(profile_id) = core.chromium_profile.get() else { return };
    if blocked.is_empty() {
        return;
    }
    let items: Vec<_> = blocked.iter().map(|(host, n)| (Some(host.as_str()), *n)).collect();
    core.disk.count_many(profile_id, store::Counter::ChromiumRequests, &items).ok();
    crate::shield_card::touch();
}

/// Each profile has its own Chromium profile on Windows, so each counts its own blocks.
#[cfg(windows)]
pub(crate) fn count_chromium_blocks(core: &AppCore) {
    let mut counted = false;
    for (&(private, profile_id), rt) in core.profiles.borrow().iter() {
        for blocked in rt.stores().map(engine::DataStore::take_blocked).filter(|blocked| !blocked.is_empty()) {
            let items: Vec<_> = blocked.iter().map(|(host, n)| (Some(host.as_str()), *n)).collect();
            core.store(private).count_many(profile_id, store::Counter::ChromiumRequests, &items).ok();
            counted = true;
        }
    }
    if counted {
        crate::shield_card::touch();
    }
}

/// The browser window used last, in front of every other browser window.
pub(crate) fn front_browser(cx: &App) -> Option<gpui::WindowHandle<Browser>> {
    cx.window_stack().unwrap_or_else(|| cx.windows()).into_iter().find_map(|w| w.downcast::<Browser>())
}

fn toast_front(tone: browser_core::toast::Tone, text: impl Into<gpui::SharedString>, action: Option<crate::toast::Action>, cx: &mut App) {
    let front = front_browser(cx);
    if let Some(handle) = front {
        handle.update(cx, |b, _, cx| b.show_toast_as(tone, text, action, cx)).ok();
    }
}

pub(crate) fn check_for_updates(cx: &mut App) {
    let core = core(cx);
    if let Some(updater) = &core.updater {
        core.update_check.set((true, true));
        updater.check_now();
        cx.refresh_windows();
    }
}

/// Quits through the normal path; the updater then starts the installer, which starts Tarn again.
pub(crate) fn restart_to_update(cx: &mut App) {
    if core(cx).updater.as_ref().is_some_and(platform::updater::Updater::install_on_quit) {
        cx.quit();
    } else {
        core(cx).update_ready.take();
        toast_front(browser_core::toast::Tone::Warning, "The update is no longer ready; check for updates again", None, cx);
        cx.refresh_windows();
    }
}

fn updater_reported(report: platform::updater::Report, cx: &mut App) {
    use platform::updater::Report;
    let core = core(cx);
    match &report {
        Report::UpToDate | Report::UpdateReady(_) | Report::UpdateAvailable { .. } | Report::CheckEnded(true) => core.update_check.set((false, true)),
        Report::CheckFailed | Report::NightlyUnavailable | Report::CheckEnded(false) => core.update_check.set((false, false)),
        Report::FeedVerified | Report::CriticalFound => {}
    }
    match report {
        Report::FeedVerified => core.feed_verified(browser_core::now()),
        Report::CriticalFound => core.critical_found(browser_core::now()),
        Report::UpdateReady(version) => {
            core.update_ready.replace(Some(version.clone()));
            toast_front(browser_core::toast::Tone::Info, format!("Tarn {version} is ready to install"), Some(crate::toast::Action::RestartToUpdate), cx)
        }
        Report::UpToDate => toast_front(browser_core::toast::Tone::Success, "Tarn is up to date", None, cx),
        Report::NightlyUnavailable => {
            toast_front(browser_core::toast::Tone::Warning, "The Nightly channel is unavailable right now", Some(crate::toast::Action::UseReleaseChannel), cx)
        }
        Report::CheckFailed => toast_front(browser_core::toast::Tone::Warning, "Tarn could not check for updates", None, cx),
        Report::UpdateAvailable { version, page } => {
            toast_front(browser_core::toast::Tone::Info, format!("Tarn {version} is available"), page.map(crate::toast::Action::Download), cx)
        }
        Report::CheckEnded(_) => {}
    }
    #[cfg(any(feature = "chromium", windows))]
    check_chromium(cx);
    cx.refresh_windows();
}

/// Judges Chromium's age, tells the engine when to stop navigating and, once Chromium is
/// unavailable, closes the Chromium views of every window.
#[cfg(any(feature = "chromium", windows))]
pub(crate) fn check_chromium(cx: &mut App) {
    use browser_core::staleness::{Staleness, closes_at, released_at};
    let core = core(cx);
    let staleness = core.check_chromium();
    let unavailable = matches!(staleness, Staleness::Unavailable(_));
    let deadline = if unavailable { i64::MIN } else { closes_at(released_at(), core.updates.get()) };
    let judged = core.judged_now();
    engine::chromium::close_in(if unavailable { 0 } else { deadline.saturating_sub(judged) }, deadline);
    if unavailable {
        #[cfg(feature = "chromium")]
        cx.defer(|cx| each(cx, |b, _, cx| b.close_stale_chromium(cx)));
        // On Windows the engine itself refuses every request once Chromium is closed.
        #[cfg(not(feature = "chromium"))]
        cx.refresh_windows();
    } else if CHROMIUM_DEADLINE.replace(deadline) != deadline {
        let wait = std::time::Duration::from_millis(deadline.saturating_sub(judged).max(0) as u64);
        cx.spawn(async move |cx| {
            cx.background_executor().timer(wait).await;
            cx.update(|cx| {
                if CHROMIUM_DEADLINE.get() == deadline {
                    CHROMIUM_DEADLINE.set(i64::MIN);
                    check_chromium(cx);
                }
            })
            .ok();
        })
        .detach();
    }
}

#[cfg(any(feature = "chromium", windows))]
thread_local! {
    /// The deadline a timer waits for, so open pages close when it passes and not at the next tick.
    static CHROMIUM_DEADLINE: Cell<i64> = const { Cell::new(i64::MIN) };
}

thread_local! {
    /// When links from other apps arrived lately, so a flood of them is dropped.
    static INCOMING: RefCell<Vec<std::time::Instant>> = const { RefCell::new(Vec::new()) };
}

fn frame(bounds: Bounds<Pixels>) -> Frame {
    [bounds.origin.x, bounds.origin.y, bounds.size.width, bounds.size.height].map(f64::from)
}

/// The part of `display` a window may cover: without the menu bar, Dock or taskbar.
pub(crate) fn usable_bounds(display: &dyn gpui::PlatformDisplay) -> Bounds<Pixels> {
    let [x, y, w, h] = work_area(frame(display.bounds()), engine::screen_insets(display.id().into())).map(|v| px(v as f32));
    Bounds::new(point(x, y), size(w, h))
}

/// shortcut: GPUI 0.2.2 reports frames relative to the window's display and every display at
/// origin zero, so a window from a second display reopens on the primary one; keeping the display
/// needs its UUID saved with the row.
pub(crate) fn window_frame(window: &Window) -> Frame {
    frame(window.window_bounds().get_bounds())
}

/// At launch: reopens the saved windows and opens the launch arguments in the first; quits when
/// no window can open.
pub(crate) fn open_windows(cx: &mut App) {
    let Some(first) = restore_windows(cx) else { return cx.quit() };
    if engine::shift_held() {
        crate::themes::enter_safe_mode(&core(cx), cx);
    }
    let links = !crate::browser::launch_urls(std::env::args().skip(1)).is_empty();
    let target = if links { link_window(cx).unwrap_or(first) } else { first };
    target.update(cx, |b, window, cx| b.open_args(window, cx)).ok();
}

fn usable_window(cx: &App) -> Option<gpui::WindowHandle<Browser>> {
    let browsers = cx.window_stack().unwrap_or_else(|| cx.windows()).into_iter().filter_map(|w| w.downcast::<Browser>());
    browsers.into_iter().find(|h| h.read(cx).is_ok_and(|b| !b.model.burner_shown() && b.model.confined.is_none()))
}

fn link_window(cx: &mut App) -> Option<gpui::WindowHandle<Browser>> {
    usable_window(cx).or_else(|| open_window(new_window_row(cx), None, None, WindowStart::Saved, cx))
}

/// A saved row for a new, centred window.
fn new_window_row(cx: &mut App) -> SavedWindow {
    let window = size(px(1280.), px(820.));
    let centred = cx.primary_display().map_or_else(|| Bounds::centered(None, window, cx), |d| Bounds::centered_at(usable_bounds(&*d).center(), window));
    let [x, y, width, height] = frame(centred);
    let row = SavedWindow { x, y, width, height, ..Default::default() };
    core(cx).disk.create_window(&row).unwrap_or(row)
}

/// A new window offset from the frontmost one on its screen, or centred when none is open.
pub(crate) fn new_window(start: WindowStart, cx: &mut App) {
    // The window the action came from is leased until dispatch ends; its frame is read after.
    cx.defer(move |cx| {
        open_new_window(start, cx);
    });
}

pub(crate) fn open_new_window(start: WindowStart, cx: &mut App) -> Option<gpui::WindowHandle<Browser>> {
    let front = front_browser(cx);
    let placed = front.and_then(|h| h.update(cx, |_, window, cx| (window_frame(window), window.display(cx).map(|d| d.id()))).ok());
    let (row, display) = match placed {
        Some(([x, y, width, height], display)) => {
            let row = SavedWindow { x: x + 30., y: y + 30., width, height, ..Default::default() };
            (core(cx).disk.create_window(&row).unwrap_or(row), display)
        }
        None => (new_window_row(cx), None),
    };
    let handle = open_window(row, display, None, start, cx)?;
    let opened = handle
        .update(cx, |b, window, cx| {
            if b.abandoned {
                return false;
            }
            if start == WindowStart::Burner && b.model.burner_shown() {
                b.open_burner(window, cx);
            }
            window.activate_window();
            true
        })
        .unwrap_or(false);
    cx.activate(true);
    opened.then_some(handle)
}

pub(crate) fn open_torn(torn: Torn, row: SavedWindow, display: Option<DisplayId>, from: Option<gpui::WindowHandle<Browser>>, cx: &mut App) {
    let core = core(cx);
    let opened = match core.disk.create_window(&row) {
        Ok(row) => {
            let opened = open_window(row.clone(), display, Some(torn), WindowStart::Saved, cx);
            if opened.is_none() {
                core.disk.delete_window(row.id).ok();
            }
            opened
        }
        Err(_) => None,
    };
    match opened {
        Some(handle) => drop(handle.update(cx, |_, window, _| window.activate_window())),
        None => torn.undo(&core),
    }
    if let Some(from) = from {
        from.update(cx, |b, window, cx| {
            if opened.is_none() {
                b.sync_shared(window, cx);
            }
            if b.model.active.is_none_or(|a| b.model.tab(a).is_none()) {
                b.pick_active(window, cx);
            }
        })
        .ok();
    }
}

/// The Dock icon clicked while no window is open brings the saved windows back, or a new one;
/// nothing while a failed start's alert is up, before the store exists.
pub(crate) fn reopen(cx: &mut App) {
    if cx.has_global::<Shared>() && !cx.windows().iter().any(|w| w.downcast::<Browser>().is_some()) {
        restore_windows(cx);
    }
}

/// Reopens every saved window, or one new window on a first launch or after the last was closed.
fn restore_windows(cx: &mut App) -> Option<gpui::WindowHandle<Browser>> {
    let core = core(cx);
    let mut saved = core.disk.windows().unwrap_or_default();
    if saved.is_empty() {
        saved.push(new_window_row(cx));
    }
    let opened: Vec<_> = saved.into_iter().filter_map(|row| open_window(row, None, None, WindowStart::Saved, cx)).collect();
    each(cx, |b, _, cx| {
        b.archive_unused_tabs(cx);
    });
    opened.first().copied()
}

/// `display` is the screen `row`'s frame is relative to; `None` for the primary one.
pub(crate) fn open_window(
    row: SavedWindow,
    display: Option<DisplayId>,
    torn: Option<Torn>,
    start: WindowStart,
    cx: &mut App,
) -> Option<gpui::WindowHandle<Browser>> {
    let screen = display.and_then(|id| cx.find_display(id)).or_else(|| cx.primary_display());
    let screens: Vec<Frame> = screen.map(|d| frame(usable_bounds(&*d))).into_iter().collect();
    let [x, y, width, height] = onto_screen([row.x, row.y, row.width, row.height], &screens).map(|v| v as f32);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(point(px(x), px(y)), size(px(width), px(height))))),
        display_id: display,
        titlebar: Some(TitlebarOptions { title: Some("Tarn".into()), appears_transparent: true, traffic_light_position: None }),
        window_background: crate::themes::window_background(),
        window_min_size: Some(size(px(720.), px(480.))),
        ..Default::default()
    };
    let opened = cx.open_window(options, |window, cx| cx.new(|cx| Browser::new(row, torn, start, window, cx)));
    #[cfg(windows)]
    engine::menu::set_app_icon(crate::content::original_logo().then_some(ORIGINAL_ICON));
    opened.inspect_err(|e| eprintln!("tarn: could not open window: {e}")).ok()
}

#[cfg(target_os = "macos")]
const ORIGINAL_ICON: &[u8] = include_bytes!("../../../packaging/Tarn-original.icns");
#[cfg(windows)]
const ORIGINAL_ICON: &[u8] = include_bytes!("../../../packaging/windows/tarn-original.ico");

/// Draws the mark the user chose in the app and shows it as the app's icon.
pub(crate) fn show_logo(original: bool) {
    crate::content::set_original_logo(original);
    if original {
        std::thread::spawn(|| std::sync::LazyLock::force(&crate::content::MARK_IMAGES[1]));
    }
    engine::menu::set_app_icon(original.then_some(ORIGINAL_ICON));
}

/// Whether `window` is the one in use: active itself, or holding the keyboard in a Chromium page,
/// whose own window becomes key when clicked.
pub(crate) fn window_in_use(window: &gpui::Window) -> bool {
    window.is_window_active() || engine::Host::from_window(window).is_some_and(|host| host.holds_key())
}

/// The main window's own close, minimise and zoom buttons, from its top left corner, in points.
pub(crate) const WINDOW_BUTTONS: (f64, f64) = (20., 20.);

/// Keeps the window's own buttons at `at`: AppKit lays its title bar out again when the window
/// resizes, becomes active or leaves full screen, at times after the change is reported, so the
/// buttons are placed again on the next frame. The last bounds change of leaving full screen
/// arrives while the window still counts as full screen, so the buttons are placed again once
/// the transition is over.
pub(crate) fn keep_window_buttons<T: 'static>(at: (f64, f64), window: &mut gpui::Window, cx: &mut gpui::Context<T>) -> [gpui::Subscription; 2] {
    let now = move |window: &mut gpui::Window| {
        if let Some(host) = engine::Host::from_window(window) {
            host.place_window_buttons(at.0, at.1);
        }
    };
    let place = move |window: &mut gpui::Window| {
        now(window);
        window.on_next_frame(move |window, _| now(window));
    };
    place(window);
    let bounds = cx.observe_window_bounds(window, move |_, window, cx| {
        place(window);
        if window.is_fullscreen() {
            cx.spawn_in(window, async move |_, cx| {
                cx.background_executor().timer(std::time::Duration::from_millis(800)).await;
                cx.update(|window, _| place(window)).ok();
            })
            .detach();
        }
    });
    [bounds, cx.observe_window_activation(window, move |_, window, _| place(window))]
}

/// Whether another window shows `key` in a live view.
pub(crate) fn live_elsewhere(key: crate::browser::TabKey, cx: &mut gpui::Context<Browser>) -> bool {
    let mut found = false;
    others(cx, |b, _, _| found |= b.views.contains_key(&key));
    found
}

/// Links from another app open in a mini window or as new tabs (`Browser::open_urls`) of the
/// frontmost browser window that does not show a burner tab or a temporary space, a new window when
/// every one does, or the windows restored when none is open; a flood beyond `admit` is dropped
/// with a toast saying so.
pub(crate) fn open_urls(urls: Vec<String>, cx: &mut App) {
    let (urls, dropped) = INCOMING.with_borrow_mut(|seen| browser_core::incoming::admit_links(seen, std::time::Instant::now(), urls));
    // A flood must not keep restoring windows or stealing focus.
    if urls.is_empty() {
        return;
    }
    if usable_window(cx).is_none() && browser_windows(cx) == 0 {
        restore_windows(cx);
    }
    let Some(handle) = link_window(cx) else { return };
    let (spaces, urls) = browser_core::space_share::split_opened(urls);
    handle
        .update(cx, |b, window, cx| {
            b.open_space_files(&spaces, window, cx);
            let mini = b.open_urls(urls, true, window, cx);
            if dropped > 0 {
                b.show_toast(browser_core::incoming::dropped_notice(dropped), None, cx);
            }
            if !mini || dropped > 0 || !spaces.is_empty() {
                window.activate_window();
            }
        })
        .ok();
    cx.activate(true);
}

/// Brings the front browser window forward, restoring the saved windows when none is open.
#[cfg(windows)]
pub(crate) fn bring_forward(cx: &mut App) {
    // Counted with links, so a flood of empty launches cannot keep stealing focus.
    if INCOMING.with_borrow_mut(|seen| browser_core::incoming::admit(seen, std::time::Instant::now(), 1)) == 0 {
        return;
    }
    let browsers: Vec<_> = cx.window_stack().unwrap_or_else(|| cx.windows()).into_iter().filter_map(|w| w.downcast::<Browser>()).collect();
    let open = browsers
        .iter()
        .copied()
        .find(|h| h.read(cx).is_ok_and(|b| !b.model.burner_shown() && b.model.confined.is_none()))
        .or_else(|| browsers.first().copied());
    if let Some(handle) = open.or_else(|| restore_windows(cx)) {
        handle.update(cx, |_, window, _| window.activate_window()).ok();
        cx.activate(true);
    }
}

/// Called as a window closes: its row goes, and with the last window the private space's data,
/// which would otherwise stay in memory with no window to show it.
pub(crate) fn window_closed(core: &AppCore, id: Id, cx: &mut App) {
    core.disk.delete_window(id).ok();
    if browser_windows(cx) <= 1 {
        core.profiles.borrow_mut().retain(|(private, _), _| !*private);
        core.burners.borrow_mut().clear();
        for profile in core.store(true).profiles().unwrap_or_default() {
            core.store(true).delete_profile(profile.id).ok();
        }
    }
    platform::memory::release_free();
}

/// Hands Chromium the requests to Google the user allowed and the passkey switch; they take effect
/// when Chromium starts.
#[cfg(any(feature = "chromium", windows))]
pub(crate) fn chromium_start_prefs(prefs: Prefs) {
    engine::chromium::set_google_time_check(prefs.get(crate::prefs::Pref::ChromiumNetworkTime));
    engine::chromium::set_passkeys_at_start(prefs.get(crate::prefs::Pref::Passkeys));
}
