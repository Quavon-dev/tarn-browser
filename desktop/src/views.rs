//! The window: the sidebar (or a tab row) on the backdrop, one content card with the toolbar and
//! page, and floats (command bar, menus) above both.

use browser_core::tabs::TabKey;
use rune::{
    Align, Color, Cursor, Cx, Drag, El, Key, KeyEvent, Phase, ScrollSpec, Side, SpringPair, TextEdit, Transition, Tx, Vec2, col, el, oklch, row, spacer, text,
    text_input,
};

use crate::design::{Palette, motion, radius, size, space, text as type_};
use crate::icons::glyph;
use crate::keys::{self, Command};
use crate::sidebar::{DRAGGED, resize_handle, sidebar};
use crate::state::windows::Start;
use crate::state::{Layout, Pick, Section, State, Tab, shield_label};
use crate::picker::Aim;
use crate::tools::Shot;
use crate::web::View;

/// macOS draws the window behind the card with the system sidebar material, as Finder and Mail do.
pub const GLASS: bool = cfg!(target_os = "macos");

/// Menus and popovers grow from the side that opened them and fade, as Rune's own overlays do:
/// 0.96 to full size on `POP_IN`, out on `EXIT`.
fn pop(side: Side, align: Align) -> Transition {
    let along = match align {
        Align::Start => 0.0,
        Align::Center => 0.5,
        Align::End => 1.0,
    };
    let origin = match side {
        Side::Top => Vec2::new(along, 1.0),
        Side::Bottom => Vec2::new(along, 0.0),
        Side::Left => Vec2::new(1.0, along),
        Side::Right => Vec2::new(0.0, along),
    };
    Transition::scale_anchor(0.96, origin).springs(SpringPair::new(motion::POP_IN, motion::EXIT))
}

pub fn space_colour(hue: f32, dark: bool) -> Color {
    if dark { oklch(0.72, 0.11, hue) } else { oklch(0.62, 0.12, hue) }
}

/// A space's own colour: the one the user typed, else its named or derived one.
pub fn space_ink(sp: &crate::state::Space, dark: bool) -> Color {
    sp.rgb.map_or_else(|| space_colour(sp.hue, dark), Color::srgb)
}

pub fn key_id(k: TabKey) -> String {
    format!("{}{}", if k.private { "p" } else { "d" }, k.id)
}

/// The site's icon, or until it has one, its initial on a tint of its host.
pub fn favicon(t: &Tab, px: f32, p: &Palette, dark: bool) -> El {
    if let Some(icon) = &t.icon {
        return el().size(px, px).radius(px * 0.2).pixels_fit(icon, rune::SurfaceFit::Fit);
    }
    if t.loading && t.title.is_empty() {
        return el().size(px, px).center().child(glyph("reload", px * 0.8, p.ink_faint));
    }
    let hue = t.host.bytes().fold(0u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32)) % 360;
    let fill = if dark { oklch(0.4, 0.05, hue as f32) } else { oklch(0.88, 0.04, hue as f32) };
    let initial: String = t.host.trim_start_matches("www.").chars().find(|c| c.is_alphanumeric()).map(|c| c.to_uppercase().collect()).unwrap_or_default();
    if initial.is_empty() {
        return el().size(px, px).center().child(glyph("globe", px * 0.85, p.ink_faint));
    }
    el().size(px, px).radius(px * 0.25).fill(fill).center().child(text(initial).font(rune::TextStyle::new(px * 0.6, 600.0)).color(p.ink_muted))
}

pub fn button(key: impl Into<String>, name: &'static str, label: &'static str, p: &Palette) -> El {
    el().key(key.into())
        .role("button")
        .label(label)
        .focusable(true)
        .size(size::BUTTON, size::BUTTON)
        .radius(radius::CONTROL)
        .center()
        .hover_fill(p.hover)
        .press_fill(p.press)
        .child(glyph(name, size::ICON, p.ink_muted))
}

pub fn is_dark(s: &State, cx: &Cx<State>) -> bool {
    s.draws_dark(cx.system_dark())
}

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let dark = is_dark(s, cx);
    s.drawn_dark.set(dark);
    s.backdrop.focused.set(cx.window_focused());
    size::set_compact(browser_core::prefs::COMPACT.on(&s.core.disk));
    let glass = GLASS && s.prefs.translucent;
    let p = s.glass_palette(dark, glass);
    let lead = cx.chrome_insets().leading;
    let instant = s.resizing || s.prefs.reduce_motion;
    // While an agent uses this window its bar stays in sight, so no page fills it alone (S22).
    let fullscreen = s.page_fullscreen.is_some() && s.page_fullscreen == s.model.active && s.agent_banner().is_none();
    let body = match s.layout {
        // A page in full screen (a video) fills the window with nothing around it.
        _ if fullscreen => col().w_full().h_full().min_h(0.0).fill(Color::BLACK).children(s.active_tab().map(|t| tab_page(s, t, &p))),
        Layout::Sidebar => {
            let shown = s.sidebar;
            // The sidebar stays mounted and its width springs to 0, so hiding and showing animate.
            let rail = el()
                .key("sidebar-rail")
                .w(if shown { s.sidebar_width } else { 0.0 })
                .h_full()
                .motion(if instant { motion::INSTANT } else { motion::PANEL })
                .clip_rounded(0.0)
                .children((s.sidebar || !s.bar.peek.open).then(|| sidebar(s, &p, dark, lead)))
                .child(resize_handle(s));
            let content = col()
                .key("content")
                .grow(1.0)
                .h_full()
                .min_h(0.0)
                .motion(if instant { motion::INSTANT } else { motion::PANEL })
                .pt(size::INSET)
                .pr(size::INSET)
                .pb(size::INSET)
                .pl(if shown { 0.0 } else { size::INSET })
                .child(card(s, &p, dark, if shown { 0.0 } else { lead }));
            let peek = (!shown).then(|| crate::sidebar::peek(s, &p, dark, lead, glass));
            row().w_full().h_full().min_h(0.0).child(rail).child(content).child(crate::assistant::rail(s, &p, cx)).children(peek)
        }
        Layout::TopTabs => col()
            .w_full()
            .h_full()
            .min_h(0.0)
            .child(tab_row(s, &p, dark, lead))
            .child(col().grow(1.0).min_h(0.0).px(size::INSET).pb(size::INSET).child(card(s, &p, dark, 0.0))),
    };
    let mut root = col().key("window").w_full().h_full().overlay_target(DRAGGED);
    root = s.grounded(root, &p, dark, glass);
    root = root.child(body);
    for spec in keys::specs() {
        let c = spec.command;
        root = root.on_action_id(spec.id, move |s: &mut State, tx: &mut Tx| {
            run_command(s, c, tx);
            true
        });
    }
    root = root.children(crate::sidebar::floats(s, &p, dark)).children(crate::switcher::view(s, &p, dark));
    if let Some(edit) = &s.command {
        root = root.child(command_bar(s, edit, &p, dark));
    }
    if let Some(edit) = &s.address {
        root = root.child(address_suggestions(s, edit, &p, dark));
    }
    root = root.children(crate::extensions::ask(s, &p));
    root = root.children(crate::safety::site_card(s, dark)).children(crate::spaces::card(s, &p, dark));
    if let Some(menu) = crate::menus::render(s, &p, &s.at) {
        root = root.child(menu);
    }
    root
}

/// What a shortcut does; the keys for each live in `keys::Bindings` and can be changed.
pub fn run_command(s: &mut State, c: Command, tx: &mut Tx) {
    match c {
        Command::Themes => return crate::settings::show(s, Section::Themes, tx),
        Command::SyncSettings => return crate::settings::show(s, Section::Sync, tx),
        Command::AddTheme => s.add_file(crate::themes::library::Kind::Theme, tx),
        Command::SpaceTheme => crate::themes::library::space_menu(s, tx),
        Command::NextBackdrop | Command::NextEffect | Command::GlassStyle => s.step_look(c),
        Command::CheckForUpdates => s.check_for_updates(),
        Command::RestartToUpdate => s.restart_to_update(tx),
        Command::SyncNow => s.sync_now(),
        Command::BookmarkPage | Command::SaveForLater => {
            if let Some(key) = s.model.active {
                if c == Command::BookmarkPage { s.toggle_bookmark(key) } else { s.save_for_later(key) }
            }
        }
        Command::BookmarkAll => s.bookmark_all(),
        Command::SetUp => s.begin_setup(),
        Command::ShowBookmarks | Command::ShowHistory | Command::ShowDownloads | Command::ImportData
        | Command::ShowNotes | Command::ShowSnippets | Command::ShowEasels | Command::ShowSnapshots | Command::ShowMemory => {
            if let Some(shelf) = crate::menus::more::shelf(c) {
                s.toggle_shelf(shelf);
            }
        }
        Command::NewNote => s.new_entry(crate::library::Shelf::Notes),
        Command::NewSnippet => s.new_entry(crate::library::Shelf::Snippets),
        Command::NewEasel => s.new_entry(crate::library::Shelf::Easels),
        Command::SaveSnapshot => s.new_entry(crate::library::Shelf::Snapshots),
        Command::ClipToEasel => s.clip_to_easel(),
        Command::ShowArchived => s.show_archived(),
        Command::AddQuickLink => s.add_quick_link(),
        Command::ToggleQuickLinks => s.toggle_quick_links(),
        Command::ClearHistory => crate::menus::more::clear_history(s, "page-menu", tx),
        Command::Inspector => {
            if let Some(key) = s.model.active {
                s.inspect(key, None);
            }
        }
        Command::ViewSource => s.view_source(),
        Command::Measure => s.toggle_measure(),
        Command::DeviceSize => s.next_size(),
        Command::LocalServers => crate::dev::servers_menu(s, tx),
        Command::DeveloperTools => s.toggle_developer(),
        Command::Assistant => s.toggle_assistant(),
        Command::AskPage => s.ask_page(None),
        Command::AskVoice => {
            s.show_assistant(true);
            tx.focus_when_shown("assistant-voice", true);
        }
        Command::NewChat => {
            s.show_assistant(true);
            s.new_chat();
        }
        Command::GroupWithAssistant => s.group_with_assistant(),
        Command::TidyTitles => s.tidy_titles(),
        Command::AiSettings => return crate::settings::show(s, Section::Ai, tx),
        Command::StopAgent => s.stop_agent(tx),
        Command::Reader => s.toggle_reader(),
        Command::PictureInPicture => s.picture_in_picture(),
        Command::Screenshot => s.capture(Shot::Visible),
        Command::ScreenshotArea => s.capture(Shot::Area),
        Command::ScreenshotFull => s.capture(Shot::FullPage),
        Command::SavePdf => s.capture(Shot::Pdf),
        Command::OpenFile => s.open_file(tx),
        Command::Extensions => return crate::settings::show(s, Section::Extensions, tx),
        Command::InstallExtension => s.choose_package(tx),
        Command::CloseSidePanel => drop(s.close_panel()),
        Command::Share => crate::menus::more::share(s, tx),
        Command::ZapElement => s.pick(Aim::Hide),
        Command::ScreenshotElement => s.pick(Aim::Capture),
        Command::InsertSnippet => crate::menus::insert_snippet(s, "page-menu", tx),
        Command::ReadAloud => s.read_aloud(),
        Command::TranslatePage => s.translate_page(),
        Command::KeepPeek => s.keep_peek(false),
        Command::PlayPause => s.press_media(browser_core::media::Control::PlayPause),
        Command::ShowPlaying => s.show_playing(),
        Command::AllTabs => s.toggle_deck(tx),
        Command::SwipeGestures => s.flip(browser_core::prefs::GESTURES, "Swipe gestures"),
        Command::AutoPictureInPicture => s.flip(browser_core::prefs::AUTO_PICTURE_IN_PICTURE, "Picture in Picture when leaving a tab"),
        Command::QrCode => crate::menus::more::qr_code(s, tx),
        Command::NewTab => s.new_tab_key(),
        Command::EditAddress => s.edit_address(),
        Command::CommandBar => s.open_command(),
        // ⌘W closes the window it is pressed in, as in every Mac app: Settings, or else a tab.
        Command::CloseTab if tx.window_key() == Some("settings") => tx.close_window(),
        // ⌘W in a DevTools window closes that.
        Command::CloseTab if engine::osr::close_key_inspector() => {}
        Command::CloseTab => s.close_active(),
        Command::UndoClose => {
            if let Some(edit) = s
                .command
                .as_mut()
                .or(s.address.as_mut())
                .or(s.find.as_mut())
                .or_else(|| (s.start.focused && s.start.history_len().0 > 0).then_some(&mut s.start))
                .filter(|e| e.focused)
            {
                edit.undo();
            } else if tx.window_key() != Some("settings") {
                s.undo_step();
            }
        }
        Command::NewSpace | Command::EditSpace | Command::DeleteSpace | Command::NewProfile | Command::EditProfile | Command::DeleteProfile => s.edit_space(c),
        Command::NewWindow => s.open_window(Start::New, tx),
        Command::PrivateWindow => s.open_window(Start::Private, tx),
        Command::BurnerWindow => s.open_window(Start::Burner, tx),
        Command::CloseWindow => tx.close_window(),
        Command::TabToWindow => {
            if let Some(key) = s.model.active {
                s.tear_off(key, None, tx);
            }
        }
        Command::NextRegion | Command::PreviousRegion => step_region(s, c == Command::PreviousRegion, tx),
        Command::ShareSpace | Command::ShareSpaces => s.share_space(c == Command::ShareSpaces, tx),
        Command::ImportSpace => s.import_space(tx),
        Command::DeveloperProfile => s.developer_profile(),
        Command::ExportProfile => s.export_profile(),
        Command::DeleteProfileData => crate::spaces::confirm_delete_data(s, None, tx),
        Command::DefaultBrowser => s.become_default_browser(),
        Command::LiveFolder => s.ask_live_source(None),
        Command::HideSpace => s.toggle_space_hidden(),
        Command::BackHistory | Command::ForwardHistory => crate::menus::page_history(s, c == Command::BackHistory, tx),
        Command::ClearSite => crate::menus::clear_site(s, tx),
        Command::SiteSettings => s.toggle_site_card(tx),
        Command::PrivacySettings => return crate::settings::show(s, Section::Privacy, tx),
        Command::PauseSite => s.toggle_pause(),
        Command::DarkSite => s.toggle_site_dark(),
        Command::MuteSite => s.mute_site(),
        Command::SiteDefault => s.site_shield(None),
        Command::SiteStandard => s.site_shield(Some(shield::ShieldLevel::Standard)),
        Command::SiteStrict => s.site_shield(Some(shield::ShieldLevel::Strict)),
        Command::SiteLockdown => s.site_shield(Some(shield::ShieldLevel::Lockdown)),
        Command::Recent => crate::menus::recent(s, tx),
        Command::CloseAll => s.clear_tabs(),
        Command::CloseDuplicates => s.close_duplicates(),
        Command::RenameTab => {
            if let Some(key) = s.model.active {
                s.begin_rename(crate::state::sidebar::Subject::Tab(key));
            }
        }
        Command::NewFolder => s.new_folder(None),
        Command::NewGroup => s.new_group(None),
        Command::CleanUp => {
            s.clean_up();
            return;
        }
        Command::RecentTab | Command::RecentTabBack => s.press_switcher(c == Command::RecentTab),
        Command::FindInTabs => s.open_find_in_tabs(),
        Command::ToggleSplit => return s.toggle_split(),
        Command::SwapPanes => return s.swap_panes(),
        Command::NextPane | Command::PreviousPane => s.step_pane(c == Command::NextPane),
        Command::HoverCards => s.set_tab_look(browser_core::prefs::HOVER_CARDS, !s.bar.hover_cards),
        Command::UnreadDots => s.set_tab_look(browser_core::prefs::UNREAD_DOTS, !s.bar.unread_dots),
        Command::DimSleeping => s.set_tab_look(browser_core::prefs::DIM_SLEEPING, !s.bar.dim_sleeping),
        Command::AddToGroup
        | Command::CloseOthers
        | Command::CloseBelow
        | Command::RotateSplit
        | Command::LeaveSplit
        | Command::ResetTitle
        | Command::SleepOthers
        | Command::MoveToSpace
        | Command::ReturnPinned
        | Command::SetPinned
        | Command::CopyClean
        | Command::CopyTitle
        | Command::CopyMarkdown => {
            if let Some(key) = s.model.active {
                tab_command(s, key, c, tx);
            }
        }
        Command::Stop => s.with_page(|p| p.stop()),
        Command::ReloadOrigin => s.with_page(|p| {
            if let Some(v) = p.osr() {
                v.reload_from_origin()
            } else if let Some(v) = p.webkit() {
                v.reload_from_origin()
            }
        }),
        Command::FindNext | Command::FindPrevious => {
            if s.find.is_none() {
                open_find(s)
            } else {
                find_step(s, c == Command::FindNext, true)
            }
        }
        Command::Shortcuts => return crate::settings::show(s, Section::Shortcuts, tx),
        Command::ReopenTab => s.reopen_tab(),
        Command::NextTab => s.step_tab(true),
        Command::PreviousTab => s.step_tab(false),
        Command::ToggleSidebar => {
            if s.layout == Layout::Sidebar {
                s.sidebar = !s.sidebar;
            }
            return;
        }
        Command::NextSpace => s.step_space(1),
        Command::PreviousSpace => s.step_space(-1),
        Command::Back => s.with_page(|v| v.back()),
        Command::Forward => s.with_page(|v| v.forward()),
        Command::Reload => s.with_page(|v| v.reload()),
        Command::Find => open_find(s),
        Command::ZoomIn => zoom(s, Some(1.1)),
        Command::ZoomOut => zoom(s, Some(1.0 / 1.1)),
        Command::ZoomReset => zoom(s, None),
        Command::PinTab => {
            if let Some(k) = s.model.active {
                s.toggle_pin(k);
            }
        }
        Command::MuteTab => {
            if let Some(k) = s.model.active {
                s.toggle_mute(k);
            }
        }
        Command::BurnerTab => s.open_burner(),
        Command::PrivateSpace => s.private_space(),
        Command::Print => s.with_page(|v| v.print()),
        Command::Settings => {
            let section = s.section;
            return crate::settings::show(s, section, tx);
        }
    }
    tx.instant();
}

pub fn tab_command(s: &mut State, key: TabKey, c: Command, tx: &mut Tx) {
    let Some(t) = s.tab(key) else { return };
    match c {
        Command::AddToGroup => crate::tab_menus::add_to_group(s, key, tx),
        Command::CloseOthers => s.close_others(key),
        Command::CloseBelow => s.close_batch(s.model.tabs_below(key)),
        Command::RotateSplit => s.rotate_split(key),
        Command::LeaveSplit => s.leave_split(key),
        Command::ResetTitle => s.rename_tab(key, ""),
        Command::SleepOthers => s.sleep_others(key),
        Command::MoveToSpace => crate::menus::move_to_space(s, key, tx),
        Command::ReturnPinned | Command::SetPinned => s.pinned_url(key, c == Command::SetPinned),
        Command::CopyClean => tx.copy(shield::url_clean::clean_link(&t.url).0),
        Command::CopyMarkdown => tx.copy(browser_core::text::markdown_link(&t.title, &t.url)),
        Command::CopyTitle => tx.copy(browser_core::text::bounded_title(&t.title)),
        _ => {}
    }
}

fn zoom(s: &mut State, by: Option<f64>) {
    if s.responsive() {
        return;
    }
    let mut shown = None;
    s.with_page(|p| {
        p.set_zoom(by.map_or(1.0, |f| p.zoom() * f));
        shown = Some(p.zoom());
    });
    if let Some(z) = shown {
        s.remember_zoom(z);
        s.show_toast(format!("Zoom {}%", (z * 100.0).round()));
    }
}

/// F6: the keyboard goes from the page to the address, to the sidebar and round again.
fn step_region(s: &mut State, back: bool, tx: &mut Tx) {
    use browser_core::focus::{Region, next_region};
    let from = if tx.focus_within("sidebar") {
        Region::Sidebar
    } else if s.address.is_some() || (s.on_start_page() && s.start.focused) {
        Region::Address
    } else {
        Region::Page
    };
    let shown = s.model.active.filter(|k| s.library.shelf.is_none() && s.pages.contains_key(k));
    let next = next_region(from, back, shown.is_some(), s.layout == Layout::Sidebar && s.sidebar);
    if next == Region::Address {
        return s.edit_address();
    }
    s.address = None;
    s.start.focused = false;
    match (next, shown) {
        (Region::Page, Some(key)) => match s.pages.get(&key).and_then(crate::web::Page::webkit) {
            Some(v) => v.focus(),
            None if s.pages[&key].slot().is_some() => tx.focus("chromium-view", false),
            None => tx.focus(format!("page-{}", key_id(key)), false),
        },
        _ => match s.active_tab() {
            Some(t) => tx.focus(format!("{}-{}", if t.kind == store::TabKind::Tile { "tile" } else { "tab" }, key_id(t.key)), true),
            None => tx.focus("new-tab", true),
        },
    }
}

fn open_find(s: &mut State) {
    if s.on_start_page() {
        return;
    }
    let text = s.find.as_ref().map(|e| e.text.clone()).unwrap_or_default();
    let mut edit = TextEdit::new(text.clone());
    edit.set_selection(0, text.len());
    edit.focused = true;
    s.find = Some(edit);
}

pub fn find_step(s: &mut State, forward: bool, next: bool) {
    let Some(q) = s.find.as_ref().map(|e| e.text.clone()) else { return };
    let Some(key) = s.model.active else { return };
    if q.is_empty() {
        s.with_page(|p| p.clear_find());
        s.find_count = None;
        return;
    }
    if let Some(page) = s.pages.get(&key) {
        page.find(&s.engine, key, &q, forward, next);
    }
}

/// ⌘1–9 picks a tab and ⌃1–9 a space; Esc closes what floats. These are fixed, not rebindable.
pub fn number_keys(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.key == Key::Escape {
        return s.close_overlays() || s.close_dev() || s.close_tools() || s.close_shelf();
    }
    let digit = match &ev.key {
        Key::Command(c) => c.to_digit(10),
        Key::Text(t) => t.chars().next().and_then(|c| c.to_digit(10)),
        _ => None,
    }
    .filter(|d| *d >= 1);
    let Some(d) = digit else { return false };
    if ev.mods.ctrl && !ev.mods.cmd {
        s.switch_space(d as usize - 1);
    } else if ev.mods.cmd {
        s.select_slot(d as usize);
    } else {
        return false;
    }
    tx.instant();
    true
}

/// After running a pick that may have asked for Settings.
fn after_pick(s: &mut State, tx: &mut Tx) {
    if let Some(c) = s.pending_command.take() {
        return run_command(s, c, tx);
    }
    if s.want_settings {
        let section = s.section;
        crate::settings::show(s, section, tx);
    } else {
        tx.instant();
    }
}

fn tab_row(s: &State, p: &Palette, dark: bool, lead: f32) -> El {
    let sp = s.current();
    let mut r = row().key("tab-row").h(size::HEADER).pl(lead.max(space::S4)).pr(size::INSET).gap(space::S2).center_y().window_drag().child(
        el().key("top-space")
            .role("button")
            .label("Spaces")
            .size(size::BUTTON, size::BUTTON)
            .radius(radius::CONTROL)
            .center()
            .hover_fill(p.hover)
            .on_press(|s: &mut State, tx: &mut Tx| crate::menus::spaces(s, tx))
            .child(el().size(8.0, 8.0).radius(4.0).fill(space_ink(sp, dark))),
    );
    for t in sp.tiles.iter().chain(&sp.pinned) {
        let key = t.key;
        let kid = key_id(key);
        let on = s.model.active == Some(key);
        let tab = el()
            .key(format!("top-pin-{kid}"))
            .role("tab")
            .label(t.title.clone())
            .size(size::TAB + 6.0, size::TAB)
            .radius(radius::ROW)
            .center()
            .on_press(move |s: &mut State, tx: &mut Tx| {
                s.select_key(key);
                tx.instant();
            })
            .on_secondary_press({
                let anchor = format!("top-pin-{kid}");
                move |s: &mut State, _, tx: &mut Tx| crate::tab_menus::tab(s, key, anchor.clone(), tx)
            })
            .child(favicon(t, size::FAVICON, p, dark));
        r = r.child(if on { tab.fill(p.selected).shadow(1.0, 2.0, p.lift).border(0.5, p.line) } else { tab.hover_fill(p.hover) });
    }
    for t in &sp.tabs {
        let key = t.key;
        let kid = key_id(key);
        let on = s.model.active == Some(key);
        let tab = row()
            .key(format!("top-tab-{kid}"))
            .role("tab")
            .label(t.title.clone())
            .focusable(true)
            .h(size::TAB)
            .w(200.0)
            .shrink()
            .min_w(80.0)
            .px(space::S4)
            .gap(space::S4)
            .radius(radius::ROW)
            .center_y()
            .hover_group()
            .on_press(move |s: &mut State, tx: &mut Tx| {
                s.select_key(key);
                tx.instant();
            })
            .on_middle_press(move |s: &mut State, tx: &mut Tx| {
                s.close_tab(key);
                tx.instant();
            })
            .on_secondary_press({
                let anchor = format!("top-tab-{kid}");
                move |s: &mut State, _, tx: &mut Tx| crate::tab_menus::tab(s, key, anchor.clone(), tx)
            })
            .child(favicon(t, size::FAVICON, p, dark))
            .child(text(t.title.clone()).font(type_::BODY).color(if on { p.ink } else { p.ink_muted }).truncate().grow(1.0))
            .child(
                el().key(format!("top-close-{kid}"))
                    .role("button")
                    .label("Close tab")
                    .size(18.0, 18.0)
                    .radius(radius::CONTROL)
                    .center()
                    .group_opacity(0.0, 1.0)
                    .hover_fill(p.press)
                    .on_press(move |s: &mut State, tx: &mut Tx| {
                        s.close_tab(key);
                        tx.instant();
                    })
                    .child(glyph("close", 11.0, p.ink_faint)),
            );
        r = r.child(if on { tab.fill(p.selected).shadow(1.0, 2.0, p.lift).border(0.5, p.line) } else { tab.hover_fill(p.hover) });
    }
    r.child(button("top-new", "plus", "New tab", p).on_press(|s: &mut State| s.new_tab_key())).child(spacer())
}

fn card(s: &State, p: &Palette, dark: bool, lead: f32) -> El {
    let body = crate::tools::cover(s, p).unwrap_or_else(|| if s.on_start_page() { start_page(s, p, dark) } else { crate::split::view(s, p) });
    col()
        .key("card")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .radius(radius::CARD)
        .clip_rounded(radius::CARD)
        .fill(p.card)
        .border(1.0, p.card_edge)
        // What hangs from the toolbar hangs from the card's top edge while the sidebar has it.
        .child(if toolbar_in_sidebar(s) { el().key("toolbar").w_full().h(0.0) } else { toolbar(s, p, dark, lead) })
        .children(crate::agent::bar(s))
        .child(crate::extensions::beside(s, p, body))
        .children(crate::peek::view(s, p, dark))
        .children(crate::toast::view(s))
}

/// The site alone, where a full address has no room; its end is what names the site.
fn host_text(s: &State, t: &Tab, p: &Palette) -> El {
    // Cut here, at the start, since an ellipsis at the end would hide the domain.
    let host = browser_core::command::history_detail(&t.url).0;
    let room = ((s.sidebar_width - 150.0) / 7.5).max(8.0) as usize;
    text(browser_core::command::host_tail(&host, room)).font(type_::BODY).color(p.ink).truncate().shrink().min_w(0.0)
}

/// The full address: scheme and path quieter than the host, which is what says where you are.
fn address_text(url: &str, p: &Palette) -> El {
    let (scheme, rest) = url.split_once("://").map_or(("", url), |(a, b)| (a, b));
    let (host, path) = rest.find('/').map_or((rest, ""), |i| rest.split_at(i));
    let mut r = row().shrink().min_w(0.0).center_y();
    if !scheme.is_empty() {
        r = r.child(text(format!("{scheme}://")).font(type_::BODY).color(p.ink_faint));
    }
    r.child(text(host.to_owned()).font(type_::BODY).color(p.ink)).child(text(path.to_owned()).font(type_::BODY).color(p.ink_faint).truncate().shrink())
}

/// The address: a click edits it in place, as ⌘L does.
fn address_button(p: &Palette) -> El {
    row()
        .key("address")
        .role("button")
        .label("Edit address")
        .focusable(true)
        .h(size::BUTTON)
        .shrink()
        .min_w(0.0)
        .ml(space::S3)
        .px(space::S4)
        .gap(space::S3)
        .radius(radius::CONTROL)
        .center_y()
        .hover_fill(p.hover)
        .on_press(|s: &mut State| s.edit_address())
}

/// Back, forward and reload (stop while loading) for the shown tab.
pub fn nav_buttons(s: &State, r: El, p: &Palette) -> El {
    let (back, forward, loading) = s.active_tab().map_or((false, false, false), |t| (t.back, t.forward, t.loading));
    r.child(
        button("back", "chevron-left", "Back", p)
            .opacity(if back { 1.0 } else { 0.35 })
            .on_long_press(|s: &mut State, _, tx: &mut Tx| crate::menus::page_history(s, true, tx))
            .long_press_delay(browser_core::page_history::HOLD)
            .on_press(|s: &mut State| s.with_page(|v| v.back())),
    )
    .child(
        button("forward", "chevron-right", "Forward", p)
            .opacity(if forward { 1.0 } else { 0.35 })
            .on_long_press(|s: &mut State, _, tx: &mut Tx| crate::menus::page_history(s, false, tx))
            .long_press_delay(browser_core::page_history::HOLD)
            .on_press(|s: &mut State| s.with_page(|v| v.forward())),
    )
    .child(if loading {
        button("stop", "close", "Stop", p).on_press(|s: &mut State| s.with_page(|v| v.stop()))
    } else {
        button("reload", "reload", "Reload", p).on_press(|s: &mut State| s.with_page(|v| v.reload()))
    })
}

/// Whether the address sits in the sidebar, which the user chose and which holds only while the
/// sidebar is docked: the page's origin is always on screen.
pub fn toolbar_in_sidebar(s: &State) -> bool {
    s.layout == Layout::Sidebar && s.sidebar && s.chosen(browser_core::prefs::SIDEBAR_TOOLBAR, false)
}

/// Back, forward and reload, then the page's full address, then Shield and the page menu.
pub fn toolbar(s: &State, p: &Palette, dark: bool, lead: f32) -> El {
    let aside = toolbar_in_sidebar(s);
    // A shelf of the library is Tarn's own page, so no site's address stands over it.
    let tab = s.active_tab().filter(|_| s.library.shelf.is_none());
    let mut bar = row()
        .key(if aside { "sidebar-toolbar" } else { "toolbar" })
        .h(size::TOOLBAR)
        .pl(lead.max(space::S4))
        .pr(space::S4)
        .gap(space::S1)
        .center_y()
        .window_drag()
        .on_wheel(|s: &mut State, w: rune::WheelEvent, tx: &mut Tx| s.toolbar_wheel(&w, tx));
    if s.layout == Layout::Sidebar && !s.sidebar {
        bar = bar.child(button("show-sidebar", "sidebar", "Show sidebar", p).on_press(|s: &mut State| s.sidebar = true));
    }
    // With the sidebar shown, back, forward and reload sit in its header instead, as in Arc.
    if !(s.layout == Layout::Sidebar && s.sidebar) {
        bar = nav_buttons(s, bar, p);
    }
    // The address and Shield keep Tarn's own colours in every theme (S29), on a fill they read on.
    let c = &s.chip_palette();
    let chip = |el: El| if s.chips_filled() { el.fill(c.float) } else { el };
    let place = match tab {
        Some(t) => {
            let lock = el()
                .key("lock")
                .role("button")
                .label(if t.secure { "Connection is secure" } else { "Connection is not secure" })
                .focusable(true)
                .size(22.0, 22.0)
                .radius(radius::CONTROL)
                .center()
                .hover_fill(c.press)
                .on_press(|s: &mut State, tx: &mut Tx| s.toggle_site_card(tx))
                .child(if t.secure { glyph("lock", 13.0, c.ink_muted) } else { glyph("triangle-alert", 13.0, c.danger) });
            let row_ = chip(row().key("address-row").shrink().min_w(0.0).ml(space::S3).gap(space::S1).radius(radius::CONTROL).center_y()).child(lock);
            match &s.address {
                Some(edit) => row_.grow(1.0).max_w(720.0).child(address_field(edit, t, c, dark)),
                None => row_.child(address_button(c).ml(0.0).child(favicon(t, size::FAVICON, c, dark)).child(if aside {
                    host_text(s, t, c)
                } else {
                    address_text(&t.url, c)
                })),
            }
        }
        None => chip(address_button(c))
            .child(glyph("search", 14.0, c.ink_faint))
            .child(text(s.library.shelf.map_or("New Tab", |shelf| shelf.label())).font(type_::BODY).color(c.ink_faint)),
    };
    let blocked = tab.map_or(0, |t| t.blocked);
    let level = s.shield();
    let shield_icon = if level == shield::ShieldLevel::Standard { "shield" } else { "shield-check" };
    let mut shield = chip(row())
        .key("shield")
        .role("button")
        .label(format!("Shield {}, {blocked} blocked", shield_label(level)))
        .h(size::BUTTON)
        .px(space::S3)
        .gap(space::S2)
        .radius(radius::CONTROL)
        .center_y()
        .hover_fill(c.hover)
        .on_press(|s: &mut State, tx: &mut Tx| crate::menus::shield(s, tx))
        .child(glyph(shield_icon, size::ICON, if level == shield::ShieldLevel::Lockdown { c.danger } else { c.accent }));
    if blocked > 0 {
        shield = shield.child(text(blocked.to_string()).font(type_::LABEL).color(c.ink_faint));
    }
    let page_zoom = s.model.active.and_then(|k| s.pages.get(&k)).map_or(1.0, |pg| pg.zoom());
    let mut end = row().gap(space::S1).center_y();
    if (page_zoom - 1.0).abs() > 0.01 && !s.responsive() {
        end = end.child(
            row()
                .key("zoom")
                .role("button")
                .label("Reset zoom")
                .h(22.0)
                .px(space::S3)
                .radius(radius::CONTROL)
                .center_y()
                .fill(p.hover)
                .hover_fill(p.press)
                .on_press(|s: &mut State| zoom(s, None))
                .child(text(format!("{}%", (page_zoom * 100.0).round())).font(type_::LABEL).color(p.ink_muted)),
        );
    }
    if let Some(t) = tab
        && t.engine == store::WebEngine::WebKit
        && !aside
    {
        end = end.child(
            row()
                .key("engine-badge")
                .role("button")
                .label("This tab runs in WebKit")
                .h(22.0)
                .px(space::S3)
                .radius(radius::CONTROL)
                .center_y()
                .hover_fill(p.hover)
                .on_press(|s: &mut State, tx: &mut Tx| crate::menus::page(s, tx))
                .child(text("WebKit").font(type_::LABEL).color(p.ink_faint)),
        );
    }
    bar.child(place)
        .child(spacer())
        .child(end)
        .child(shield)
        .child(crate::extensions::buttons(s, p))
        .children(crate::split::toolbar_button(s, p))
        .child(button("page-menu", "ellipsis", "Page menu", p).on_press(|s: &mut State, tx: &mut Tx| crate::menus::page(s, tx)))
}

fn result_rows(s: &State, results: &[Pick], p: &Palette, dark: bool) -> El {
    let mut list = col().key("results").gap(space::S1).w_full();
    for (i, pick) in results.iter().enumerate() {
        let on = i == s.picked;
        let (lead, title, detail, hint) = match pick {
            Pick::Tab(k) => match s.tab(*k) {
                Some(tab) => (favicon(tab, size::FAVICON, p, dark), tab.title.clone(), tab.host.clone(), "Switch to Tab".to_owned()),
                None => continue,
            },
            Pick::Text(k, _, found) => match s.tab(*k) {
                Some(tab) => (favicon(tab, size::FAVICON, p, dark), found.clone(), tab.title.clone(), "Find in Tab".to_owned()),
                None => continue,
            },
            Pick::Visit(url, title) => {
                let (host, _) = browser_core::command::history_detail(url);
                let title = if title.is_empty() { url.clone() } else { title.clone() };
                (glyph(if s.is_bookmarked(url) { "bookmark" } else { "history" }, 14.0, p.ink_faint), title, host, String::new())
            }
            Pick::Extension(_, title) => (glyph("braces", 14.0, p.ink_faint), title.clone(), String::new(), "Extension".to_owned()),
            Pick::Action(a) => (
                glyph("chevron-right", 14.0, p.ink_faint),
                a.title.to_owned(),
                String::new(),
                match a.id {
                    crate::state::ActionId::Command(c) => s.bindings.get(c).map(keys::label).unwrap_or_default(),
                    _ => a.keys.to_owned(),
                },
            ),
            Pick::Go(q) => {
                let url = s.to_url(q).unwrap_or_default();
                let search = !url.contains(q.trim()) || q.contains(' ');
                (
                    glyph(if search { "search" } else { "globe" }, 14.0, p.ink_faint),
                    q.clone(),
                    String::new(),
                    if search { "Search".to_owned() } else { "Open".to_owned() },
                )
            }
        };
        let pick = pick.clone();
        let mut r = row()
            .key(format!("pick-{i}"))
            .role("option")
            .label(title.clone())
            .h(34.0)
            .px(space::S4)
            .gap(space::S4)
            .radius(radius::ROW)
            .center_y()
            .fill(if on { p.press } else { Color::TRANSPARENT })
            .hover_fill(p.hover)
            .on_press(move |s: &mut State, tx: &mut Tx| {
                s.run(pick.clone());
                after_pick(s, tx);
            })
            .child(el().size(size::FAVICON, size::FAVICON).center().child(lead))
            .child(text(title).font(type_::BODY).color(p.ink).truncate().shrink().min_w(0.0));
        if !detail.is_empty() {
            r = r.child(text(format!("— {detail}")).font(type_::BODY).color(p.ink_faint).truncate().shrink().min_w(0.0));
        }
        list = list.child(r.child(spacer()).child(text(hint).font(type_::LABEL).color(p.ink_faint)));
    }
    list
}

fn pick_keys(s: &mut State, ev: &KeyEvent, query: &str) -> bool {
    let n = s.results(query).len();
    match ev.key {
        Key::Down if n > 0 => s.picked = if s.picked >= n { 0 } else { (s.picked + 1) % n },
        Key::Up if n > 0 => s.picked = if s.picked >= n { n - 1 } else { (s.picked + n - 1) % n },
        _ => return false,
    }
    true
}

fn osr_mods(m: rune::Mods) -> engine::osr::Mods {
    engine::osr::Mods { shift: m.shift, ctrl: m.ctrl, alt: m.alt, cmd: m.cmd }
}

fn osr_key(k: &Key) -> Option<engine::osr::Key> {
    use engine::osr::Key as K;
    Some(match k {
        Key::Text(t) => K::Text(t.clone()),
        Key::Enter => K::Enter,
        Key::Backspace => K::Backspace,
        Key::Delete => K::Delete,
        Key::Tab => K::Tab,
        Key::Escape => K::Escape,
        Key::Left => K::Left,
        Key::Right => K::Right,
        Key::Up => K::Up,
        Key::Down => K::Down,
        Key::Home => K::Home,
        Key::End => K::End,
        Key::PageUp => K::PageUp,
        Key::PageDown => K::PageDown,
        _ => return None,
    })
}

fn rune_cursor(c: engine::osr::Cursor) -> Cursor {
    use engine::osr::Cursor as C;
    match c {
        C::Pointer => Cursor::Default,
        C::Hand => Cursor::Pointer,
        C::Text => Cursor::Text,
        C::Wait | C::Progress => Cursor::Default,
        C::Crosshair => Cursor::Default,
        C::Move => Cursor::Move,
        C::NotAllowed => Cursor::NotAllowed,
        C::ResizeColumn => Cursor::ResizeColumn,
        C::ResizeRow => Cursor::ResizeRow,
        C::Grab => Cursor::Grab,
        C::Grabbing => Cursor::Grabbing,
        C::Help => Cursor::Default,
    }
}

fn osr(s: &State, key: TabKey) -> Option<std::rc::Rc<engine::osr::OsrView>> {
    s.pages.get(&key).and_then(|p| p.osr())
}

/// A Chromium page: its newest frame drawn like any other image, so anything can draw over it.
/// Pointer, wheel and keys go to Chromium; its size follows the card.
fn chromium_page(s: &State, key: TabKey, page: El) -> El {
    let mut page = page.focusable(true).cursor(rune_cursor(s.cursor));
    // The frame keeps its own size while the window resizes, until Chromium paints the new one.
    if let Some((px, scale)) = s.pages.get(&key).and_then(|pg| pg.pixels.as_ref().map(|px| (px, pg.scale))) {
        let (w, h) = px.size();
        page = page.fill(Color::WHITE).child(el().absolute(0.0, 0.0).size(w as f32 / scale, h as f32 / scale).pixels_fit(px, rune::SurfaceFit::Fill));
    }
    page.on_layout_tx(move |s: &mut State, r: [f32; 4], tx: &mut Tx| {
        let scale = tx.scale();
        s.engine.size = (r[2], r[3], scale);
        if let Some(v) = osr(s, key) {
            v.resize(r[2], r[3], scale);
        }
    })
    .on_pointer_move_local(move |s: &mut State, e: rune::PointerEvent, tx: &mut Tx| {
        s.page_pointer = (e.x, e.y);
        if let Some(v) = osr(s, key) {
            v.mouse_move(e.x, e.y, osr_mods(tx.mods()), false);
        }
    })
    .on_hover_change(move |s: &mut State, inside: bool, _: &mut Tx| {
        if !inside && let Some(v) = osr(s, key) {
            v.mouse_move(-1.0, -1.0, engine::osr::Mods::default(), true);
            s.hover_link = None;
        }
    })
    .on_drag(move |s: &mut State, d: &mut Drag, tx: &mut Tx| {
        let Some(v) = osr(s, key) else { return };
        let (x, y) = (d.start_x + d.dx, d.start_y + d.dy);
        let mods = osr_mods(tx.mods());
        match d.phase {
            Phase::Down => {
                s.close_overlays();
                v.set_focus(true);
                v.mouse_button(x, y, engine::osr::Button::Left, false, d.clicks, mods);
            }
            Phase::Move => v.mouse_move(x, y, mods, false),
            Phase::Up => v.mouse_button(x, y, engine::osr::Button::Left, true, d.clicks, mods),
        }
    })
    .on_secondary_press_local(move |s: &mut State, e: rune::PointerEvent, tx: &mut Tx| {
        if let Some(v) = osr(s, key) {
            let mods = osr_mods(tx.mods());
            v.mouse_button(e.x, e.y, engine::osr::Button::Right, false, 1, mods);
            v.mouse_button(e.x, e.y, engine::osr::Button::Right, true, 1, mods);
        }
    })
    .on_button(move |s: &mut State, b: rune::PointerButton, tx: &mut Tx| {
        // A middle click on a link opens it in a new tab, through Chromium's pop-up path.
        if b != rune::PointerButton::Middle {
            return false;
        }
        let Some(v) = osr(s, key) else { return false };
        let ((x, y), mods) = (s.page_pointer, osr_mods(tx.mods()));
        v.mouse_button(x, y, engine::osr::Button::Middle, false, 1, mods);
        v.mouse_button(x, y, engine::osr::Button::Middle, true, 1, mods);
        true
    })
    .on_wheel(move |s: &mut State, w: rune::WheelEvent, _: &mut Tx| {
        if let Some(v) = osr(s, key) {
            v.wheel(w.x, w.y, w.dx, w.dy, osr_mods(w.mods));
        }
        if !w.momentum && w.precise {
            use engine::osr::SwipePhase as P;
            let phase = match w.phase {
                rune::GesturePhase::Began => P::Started,
                rune::GesturePhase::Moved => P::Moved,
                rune::GesturePhase::Ended => P::Ended,
            };
            s.page_swipe(key, phase, w.dx, w.dy);
        }
        true
    })
    .on_focus_change(move |s: &mut State, focused: bool, _: &mut Tx| {
        if let Some(v) = osr(s, key) {
            v.set_focus(focused);
        }
    })
    .on_key(move |s: &mut State, ev: &KeyEvent, _: &mut Tx| {
        let Some(v) = osr(s, key) else { return false };
        if ev.mods.cmd {
            return match ev.key {
                Key::Command(c) if "cvxaz".contains(c.to_ascii_lowercase()) => {
                    v.edit(c.to_ascii_lowercase());
                    true
                }
                _ => false,
            };
        }
        match osr_key(&ev.key) {
            Some(k) => {
                v.key(&k, osr_mods(ev.mods));
                true
            }
            None => false,
        }
    })
}

/// A WebKit page: Rune leaves a clear hole and WebKit's own view shows through it from beneath,
/// so the shell draws over it like over anything else.
fn webkit_page(s: &State, key: TabKey, page: El) -> El {
    let Some(slot) = s.pages.get(&key).and_then(|p| p.slot()) else { return page };
    page.native_view_under(slot).on_layout(move |s: &mut State, r: [f32; 4]| {
        let Some(pg) = s.pages.get(&key) else { return };
        pg.size.set((r[2], r[3]));
        if let Some(v) = pg.webkit() {
            v.set_frame(0.0, 0.0, f64::from(r[2]), f64::from(r[3]));
        }
    })
}

/// A Chromium page in its own view, above Rune's canvas. The view sits in a child of its own so
/// that what floats over the page (find bar, link, toast, menus) is drawn after it and Rune cuts
/// those out of it; input goes to Chromium directly.
fn chromium_native_page(s: &State, key: TabKey, page: El) -> El {
    let Some(slot) = s.pages.get(&key).and_then(|p| p.slot()) else { return page };
    // A click in the page gives it the keyboard; what floats over it closes, as in the shell.
    let host =
        el().key("chromium-view").absolute(0.0, 0.0).w_full().h_full().native_view(slot).on_focus_change(move |s: &mut State, focused: bool, _: &mut Tx| {
            if focused {
                if !s.peeks(key) {
                    s.close_peek();
                    s.focus_pane(key);
                }
                s.close_overlays();
            }
        });
    page.fill(Color::WHITE).child(host).on_layout_tx(move |s: &mut State, r: [f32; 4], tx: &mut Tx| {
        s.engine.size = (r[2], r[3], tx.scale());
        if let Some(pg) = s.pages.get(&key) {
            pg.size.set((r[2], r[3]));
        }
    })
}

/// The page, with what floats over it: find, the link under the pointer, a load error, a toast.
pub fn tab_page(s: &State, t: &Tab, p: &Palette) -> El {
    let key = t.key;
    let front = s.model.active == Some(key);
    let base = col().key(format!("page-{}", key_id(key))).grow(1.0).w_full().min_h(0.0).clip_rounded(0.0).label("Page");
    let mut page = match s.pages.get(&key).map(|pg| &pg.view) {
        Some(View::Chromium(_)) => chromium_page(s, key, base),
        Some(View::ChromiumNative { .. }) => chromium_native_page(s, key, base),
        Some(View::WebKit { .. }) => webkit_page(s, key, base),
        None => base.fill(p.card),
    };
    if let Some(message) = s.live.get(&key).and_then(|l| l.failed.clone()) {
        page = page.child(
            col()
                .key("load-error")
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .fill(p.card)
                .center()
                .gap(space::S5)
                .child(glyph("triangle-alert", 28.0, p.ink_faint))
                .child(text(message).font(type_::BODY).color(p.ink_muted).wrap().max_w(420.0))
                .child(
                    row()
                        .key("retry")
                        .role("button")
                        .label("Reload")
                        .h(size::BUTTON)
                        .px(space::S6)
                        .radius(radius::CONTROL)
                        .center()
                        .fill(p.hover)
                        .hover_fill(p.press)
                        .on_press(move |s: &mut State| {
                            s.live_mut(key).failed = None;
                            s.drop_page(key);
                        })
                        .child(text("Reload").font(type_::BODY).color(p.ink)),
                ),
        );
    }
    if let Some((k, menu)) = &s.page_menu
        && *k == key
    {
        page = page.child(el().key("page-menu-anchor").absolute(menu.x, menu.y).size(1.0, 1.0));
    }
    if !front {
        return page;
    }
    page = page.children(crate::safety::layers(s)).children(crate::picker::hint(s, p)).children(crate::swipe::arrow(s, key, p));
    if let Some(edit) = &s.find {
        page = page.child(find_bar(s, edit, p));
    }
    if let Some(link) = &s.hover_link {
        let p = &s.secure_palette();
        page = page.child(
            row()
                .key("status")
                .pin(None, None, None, Some(space::S3))
                .ml(space::S3)
                .max_w(560.0)
                .h(24.0)
                .px(space::S4)
                .radius(radius::CONTROL)
                .center_y()
                .fill(p.float)
                .border(0.5, p.line)
                .shadow(2.0, 8.0, p.shadow)
                .child(text(link.clone()).font(type_::LABEL).color(p.ink_muted).truncate()),
        );
    }
    page
}

fn find_bar(s: &State, edit: &TextEdit, p: &Palette) -> El {
    let count = match s.find_count {
        Some((0, _)) if !edit.text.is_empty() => "No matches".to_owned(),
        Some((n, Some(c))) if c > 0 => format!("{c} of {n}"),
        Some((n, _)) if n > 0 => format!("{n} matches"),
        _ => String::new(),
    };
    let field = text_input(edit, type_::BODY.lh(18.0))
        .key("find-field")
        .label("Find in page")
        .single_line()
        .w(200.0)
        .color(p.ink)
        .placeholder("Find in page", p.ink_faint)
        .on_edit(|s: &mut State| s.find.get_or_insert_with(|| TextEdit::new("")))
        .on_input_change(|s: &mut State, _| find_step(s, true, false))
        .on_input_key(|s: &mut State, ev: &KeyEvent, _: &mut Tx| {
            if ev.key == Key::Escape {
                s.close_overlays();
                return true;
            }
            false
        })
        .on_submit(|s: &mut State, tx: &mut Tx| {
            let back = tx.mods().shift;
            find_step(s, !back, true);
        });
    row()
        .key("find-bar")
        .pin(None, Some(space::S4), Some(space::S4), None)
        .h(36.0)
        .pl(space::S5)
        .pr(space::S2)
        .gap(space::S3)
        .radius(radius::FLOAT)
        .center_y()
        .fill(p.float)
        .border(1.0, p.line)
        .shadow(8.0, 24.0, p.shadow)
        .transition(pop(Side::Bottom, Align::End))
        .child(glyph("search", 14.0, p.ink_faint))
        .child(field)
        .child(text(count).font(type_::LABEL).color(p.ink_faint))
        .child(button("find-prev", "chevron-up", "Previous match", p).on_press(|s: &mut State| find_step(s, false, true)))
        .child(button("find-next", "chevron-down", "Next match", p).on_press(|s: &mut State| find_step(s, true, true)))
        .child(button("find-close", "close", "Close find", p).on_press(|s: &mut State| {
            s.close_overlays();
        }))
}

/// The new tab page: its own search field takes the typing.
fn start_page(s: &State, p: &Palette, dark: bool) -> El {
    let field = text_input(&s.start, type_::FIELD.lh(22.0))
        .key("start-field")
        .label("Search or enter address")
        .single_line()
        .grow(1.0)
        .color(p.ink)
        .placeholder("Search or enter address", p.ink_faint)
        .on_edit(|s: &mut State| &mut s.start)
        .on_input_change(|s: &mut State, _| {
            s.expand_snippet(|s| Some(&mut s.start));
            s.picked = 0;
            s.start_open = true;
        })
        .on_focus_change(|s: &mut State, focused: bool, _: &mut Tx| s.start_open = focused)
        .on_input_key(|s: &mut State, ev: &KeyEvent, _: &mut Tx| {
            let q = s.start.text.clone();
            pick_keys(s, ev, &q)
        })
        .on_submit(|s: &mut State, tx: &mut Tx| {
            let q = s.start.text.clone();
            if let Some(pick) = s.results(&q).get(s.picked).cloned().filter(|_| !q.trim().is_empty()) {
                s.run(pick);
                after_pick(s, tx);
            }
        });
    let mut panel = col()
        .key("start-panel")
        .w(560.0)
        .radius(radius::FLOAT)
        .fill(if s.has_backdrop() { p.float } else { p.selected })
        .on_layout(State::place_search)
        .border(1.0, p.card_edge)
        .shadow(2.0, 10.0, p.lift)
        .child(row().h(48.0).px(space::S6).gap(space::S4).center_y().child(glyph("search", size::ICON, p.ink_faint)).child(field))
        .on_any_press(|s: &mut State, _: rune::PointerButton, e: rune::PointerEvent, tx: &mut Tx| {
            if e.x < 0.0 || e.y < 0.0 || e.x > e.w || e.y > e.h {
                s.start_open = false;
                tx.blur();
            }
        });
    if s.start_open && !s.start.text.trim().is_empty() {
        let results = s.results(&s.start.text);
        panel = panel.child(el().h(1.0).fill(p.line)).child(col().padding(space::S2).child(result_rows(s, &results, p, dark)));
    }
    let title = if s.current().private { "Private" } else { "Where to?" };
    let mut page = col().key("start").grow(1.0).w_full().items_center().pt(160.0).gap(space::S6).children(crate::backdrop::view(s, p)).child(text(title).font(type_::HERO).color(p.ink).pb(s.search_rise())).child(crate::backdrop::around(s, p, panel));
    if !(s.start_open && !s.start.text.trim().is_empty()) {
        page = page.children(crate::library::quick_links::view(s, p));
    }
    if s.current().private {
        let c = &s.chip_palette();
        let note = text("Nothing from this space is kept after you close it.").font(type_::BODY).color(c.ink_muted);
        page = page.child(row().key("private-note").px(space::S5).py(space::S3).radius(radius::ROW).fill(c.float).child(note));
    }
    page.children(crate::dev::start_servers(s, p))
}

/// Closes what it is mounted in on a press outside it, without taking the press.
pub fn outside(close: fn(&mut State)) -> El {
    el().key("outside").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).a11y_hidden().on_any_press(move |s: &mut State, _, pt, tx: &mut Tx| {
        if pt.x < 0.0 || pt.y < 0.0 || pt.x > pt.w || pt.y > pt.h {
            close(s);
            tx.instant();
        }
    })
}

/// The address while editing: the toolbar's own field, its text all selected when editing
/// starts. Return opens what it holds, Esc puts the page's address back, and leaving the field
/// (clicking the page, another control) does the same.
fn address_field(edit: &TextEdit, t: &Tab, p: &Palette, dark: bool) -> El {
    let field = text_input(edit, type_::BODY.lh(18.0))
        .key("address-field")
        .label("Address")
        .single_line()
        .select_all_on_focus(true)
        .grow(1.0)
        .min_w(0.0)
        .color(p.ink)
        .placeholder("Search or enter address", p.ink_faint)
        .on_edit(|s: &mut State| s.address.get_or_insert_with(|| TextEdit::new("")))
        .on_input_change(|s: &mut State, _| {
            s.expand_snippet(|s| s.address.as_mut());
            s.complete_address();
        })
        .on_input_key(|s: &mut State, ev: &KeyEvent, _: &mut Tx| {
            if ev.key == Key::Escape {
                s.address = None;
                return true;
            }
            let q = s.address.as_ref().map(|e| e.text.clone()).unwrap_or_default();
            pick_keys(s, ev, &q)
        })
        .on_focus_change(|s: &mut State, focused: bool, tx: &mut Tx| {
            if !focused && !tx.focus_within("address-suggestions") {
                s.address = None;
            }
        })
        .on_submit(|s: &mut State, tx: &mut Tx| {
            s.submit_address();
            after_pick(s, tx);
        });
    // The same box as the address it replaces, so nothing in the bar moves when editing starts.
    row()
        .key("address-edit")
        .h(size::BUTTON)
        .grow(1.0)
        .min_w(0.0)
        .px(space::S4)
        .gap(space::S3)
        .radius(radius::CONTROL)
        .center_y()
        .fill(p.hover)
        .child(favicon(t, size::FAVICON, p, dark))
        .child(field)
        // A press anywhere else ends editing, even on content that takes no focus.
        .on_any_press(|s: &mut State, _: rune::PointerButton, e: rune::PointerEvent, tx: &mut Tx| {
            let inside = |r: [f32; 4]| e.window_x >= r[0] && e.window_x <= r[0] + r[2] && e.window_y >= r[1] && e.window_y <= r[1] + r[3];
            let on_field = e.x >= 0.0 && e.y >= 0.0 && e.x <= e.w && e.y <= e.h;
            if !on_field && !s.suggestions_at.is_some_and(inside) {
                s.address = None;
                s.suggestions_at = None;
                tx.blur();
            }
        })
}

/// What the typed address would open, under the field; only once something is typed.
fn address_suggestions(s: &State, edit: &TextEdit, p: &Palette, dark: bool) -> El {
    let typed = s.active_tab().is_none_or(|t| t.url != edit.text) && !edit.text.trim().is_empty();
    if !typed {
        return el();
    }
    let results = s.results(&edit.text);
    col()
        .key("address-suggestions")
        .role("listbox")
        .w(620.0)
        .radius(radius::FLOAT)
        .fill(p.float)
        .border(1.0, p.line)
        .shadow(8.0, 28.0, p.shadow)
        .padding(space::S2)
        .anchored("address-row", Side::Bottom, Align::Start, space::S2)
        .anchored_round()
        .transition(pop(Side::Bottom, Align::Start))
        .on_layout(|s: &mut State, r: [f32; 4]| s.suggestions_at = Some(r))
        .child(result_rows(s, &results, p, dark))
}

fn command_bar(s: &State, edit: &TextEdit, p: &Palette, dark: bool) -> El {
    let prompt = s.prompt.map(|(c, _)| keys::spec(c).title);
    let results = if prompt.is_some() { Vec::new() } else { s.results(&edit.text) };
    let field = text_input(edit, type_::FIELD.lh(22.0))
        .key("command-field")
        .label(prompt.unwrap_or("Search or enter address"))
        .single_line()
        .grow(1.0)
        .color(p.ink)
        .placeholder(if s.find_tabs.is_some() { "Find in the tabs of this space" } else { "Search, enter address, or type > for commands" }, p.ink_faint)
        .on_edit(|s: &mut State| s.command.get_or_insert_with(|| TextEdit::new("")))
        .on_input_change(|s: &mut State, _| {
            s.expand_snippet(|s| s.command.as_mut());
            s.picked = 0;
            s.search_tabs();
        })
        .on_input_key(|s: &mut State, ev: &KeyEvent, _: &mut Tx| {
            if ev.key == Key::Escape {
                s.command = None;
                return true;
            }
            if s.prompt.is_some() {
                return false;
            }
            let q = s.command.as_ref().map(|e| e.text.clone()).unwrap_or_default();
            pick_keys(s, ev, &q)
        })
        .on_submit(|s: &mut State, tx: &mut Tx| {
            let Some(q) = s.command.as_ref().map(|e| e.text.clone()) else { return };
            if s.prompt.is_some() {
                return s.submit_prompt(&q);
            }
            if let Some(pick) = s.results(&q).get(s.picked).cloned() {
                s.run(pick);
                after_pick(s, tx);
            }
        });
    let mut panel = col()
        .key("command-bar")
        .role("dialog")
        .label("Command bar")
        .w(620.0)
        .max_h(460.0)
        .radius(radius::FLOAT)
        .fill(p.float)
        .border(1.0, p.line)
        .shadow(12.0, 40.0, p.shadow)
        .child(
            row()
                .h(48.0)
                .px(space::S6)
                .gap(space::S4)
                .center_y()
                .child(match prompt {
                    Some(title) => text(title).font(type_::LABEL).color(p.ink_faint),
                    None => glyph("search", size::ICON, p.ink_faint),
                })
                .child(field),
        );
    if let Some((c, _)) = s.prompt {
        if let Some(d) = &s.draft {
            let (name, goes) = match c {
                Command::DeleteProfile => (&d.profile_name, "this profile, its spaces, tabs, history, cookies and site data"),
                _ => (&d.name, "this space and its tabs"),
            };
            panel = panel.child(text(format!("Type “{name}” to delete {goes}.")).font(type_::BODY).color(p.ink).wrap().mx(space::S6));
        }
        panel = panel.child(
            row()
                .h(42.0)
                .px(space::S6)
                .gap(space::S4)
                .center_y()
                .child(spacer())
                .child(text("Cancel").key("prompt-cancel").font(type_::BODY).color(p.ink_faint).on_press(|s: &mut State| s.command = None))
                .child(
                    text(if matches!(c, Command::DeleteProfile | Command::DeleteSpace) { "Delete" } else { "Save" })
                        .key("prompt-save")
                        .font(type_::BODY)
                        .color(p.ink)
                        .on_press(|s: &mut State| {
                            if let Some(edit) = &s.command {
                                s.submit_prompt(&edit.text.clone())
                            }
                        }),
                ),
        );
    }
    if !results.is_empty() {
        panel = panel
            .child(el().h(1.0).fill(p.line))
            .child(col().max_h(400.0).scroll(ScrollSpec::default()).padding(space::S2).child(result_rows(s, &results, p, dark)));
    }
    crate::backdrop::around(s, p, panel.child(outside(|s| s.command = None)))
        .anchored("toolbar", Side::Bottom, Align::Center, 72.0)
        .anchored_round()
        .transition(pop(Side::Bottom, Align::Center))
}
