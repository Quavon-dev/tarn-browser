// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;

use gpui::prelude::FluentBuilder;
use gpui::{
    Action, AnyElement, AnyView, App, Context, Div, Focusable, FontWeight, InteractiveElement, IntoElement, KeyBinding, KeyDownEvent, Keystroke, ParentElement,
    ScrollHandle, SharedString, StatefulInteractiveElement, Styled, Window, actions, div, point, px,
};
use ui::controls::{button, key_hint, note, segment, segmented, tab_stop, text_block};
use ui::theme::{Elevation, TEXT, TEXT_TITLE, Theme};

use browser_core::shortcuts::{self as core, Action as Shortcut, Keyboard, Keystrokes};

use crate::browser::Browser;

actions!(tarn, [ToggleShortcuts]);

/// The keys of a shortcut-list row: an action the user can rebind, or keys fixed to a range of
/// actions or to text editing, as shown.
pub(crate) enum Keys {
    Bound(Shortcut),
    Fixed(&'static str),
}

pub(crate) const FIXED: [(Shortcut, &str, &str); 16] = [
    (Shortcut::CloseAllTabs, "Select tab 1–8", "⌘1 ⌘2 ⌘3 ⌘4 ⌘5 ⌘6 ⌘7 ⌘8"),
    (Shortcut::PreviousTab, "Next or previous tab, other keys", "⌘} ⌘{ ⌥⌘→ ⌥⌘←"),
    (Shortcut::Back, "Back, other key", "⌥←"),
    (Shortcut::Forward, "Forward, other key", "⌥→"),
    (Shortcut::Reload, "Reload, other key", "F5"),
    (Shortcut::ZoomIn, "Zoom in, other key", "⌘+"),
    (Shortcut::Print, "Open link in a peek", "⇧-click"),
    (Shortcut::ToggleDownloads, "Show downloads, other key", "⌃J"),
    (Shortcut::ShowHistory, "Show history, other key", "⌃H"),
    (Shortcut::BurnerTab, "Switch to space 1–9", "⌃1 … ⌃9"),
    (Shortcut::ToggleShortcuts, "Open the menu", "F10"),
    (Shortcut::ToggleShortcuts, "Move between page, address field and sidebar", "F6  ⇧F6"),
    (Shortcut::ToggleShortcuts, "Close command bar, overlay, popover or link peek", "Esc"),
    (Shortcut::ToggleShortcuts, "Open or close the assistant", "⇧Esc"),
    (Shortcut::ToggleShortcuts, "Undo / Redo", "⌘Z  ⇧⌘Z"),
    (Shortcut::ToggleShortcuts, "Quit", "⌘Q"),
];

const WINDOWS_ONLY: [&str; 6] = ["F10", "⌥←", "⌥→", "F5", "⌃J", "⌃H"];

pub(crate) fn sections() -> Vec<(&'static str, Vec<(&'static str, Keys)>)> {
    core::SECTIONS
        .iter()
        .map(|(name, rows)| {
            let items = rows.iter().flat_map(|(label, action, _)| {
                let fixed = FIXED.iter().filter(move |(after, _, keys)| after == action && (!WINDOWS_ONLY.contains(keys) || cfg!(windows)));
                MAC.offered(*action).then_some((*label, Keys::Bound(*action))).into_iter().chain(fixed.map(|(_, label, keys)| (*label, Keys::Fixed(keys))))
            });
            (*name, items.collect())
        })
        .collect()
}

/// Keys no rebindable action may take: the fixed rows' bindings, text fields' own and ⌘⇥.
pub(crate) const RESERVED: [&str; 40] = [
    "cmd-1",
    "cmd-2",
    "cmd-3",
    "cmd-4",
    "cmd-5",
    "cmd-6",
    "cmd-7",
    "cmd-8",
    "ctrl-1",
    "ctrl-2",
    "ctrl-3",
    "ctrl-4",
    "ctrl-5",
    "ctrl-6",
    "ctrl-7",
    "ctrl-8",
    "ctrl-9",
    "cmd-z",
    "cmd-shift-z",
    "cmd-x",
    "cmd-c",
    "cmd-v",
    "cmd-a",
    "cmd-left",
    "cmd-right",
    "shift-cmd-left",
    "shift-cmd-right",
    "cmd-backspace",
    "cmd-delete",
    "ctrl-cmd-space",
    "ctrl-a",
    "ctrl-e",
    "ctrl-k",
    "cmd-tab",
    "cmd-q",
    "cmd-+",
    "cmd-}",
    "cmd-{",
    "alt-cmd-right",
    "alt-cmd-left",
];

const WINDOWS_RESERVED: [&str; 2] = ["ctrl-h", "ctrl-j"];

/// One keystroke in GPUI's canonical form, if it can be a shortcut: ⌘ or ⌃ with a key.
pub(crate) fn parse_keys(raw: &str) -> Result<String, &'static str> {
    let keystroke = Keystroke::parse(&raw.trim().replace("secondary-", "cmd-"))
        .ok()
        .filter(|_| !raw.trim().contains(char::is_whitespace))
        .ok_or("Not a key combination.")?;
    if ["shift", "control", "alt", "platform", "function"].contains(&keystroke.key.as_str()) {
        return Err("Add a key to the modifiers.");
    }
    if !(keystroke.modifiers.platform || keystroke.modifiers.control) {
        return Err(if cfg!(windows) { "Use Ctrl with the key, or Alt with Shift or a digit." } else { "Use ⌘ or ⌃ with the key." });
    }
    Ok(unparse(&keystroke))
}

/// GPUI's text for a keystroke with the platform key named `cmd` everywhere; GPUI says `win` on
/// Windows and `super` on Linux.
fn unparse(keystroke: &Keystroke) -> String {
    keystroke.unparse().replace("win-", "cmd-").replace("super-", "cmd-")
}

fn bound(keys: &str) -> Option<String> {
    Keystroke::parse(&platform(keys)).map(|k| k.unparse()).ok()
}

pub(crate) struct Mac;

pub(crate) const MAC: Mac = Mac;

impl Keystrokes for Mac {
    fn keyboard(&self) -> Keyboard {
        Keyboard::Apple
    }

    fn offered(&self, action: Shortcut) -> bool {
        gpui_action(action).is_some_and(|a| !macos_only(a))
    }

    fn written(&self, keys: &str) -> String {
        let keys = keys.replace("mod", "cmd").replace('+', "-");
        parse_keys(&keys).unwrap_or(keys)
    }

    fn parse(&self, raw: &str) -> Result<String, &'static str> {
        parse_keys(raw)
    }

    fn parse_binding(&self, action: Shortcut, raw: &str) -> Result<String, &'static str> {
        let keys = self.parse(raw)?;
        if cfg!(windows) && action == Shortcut::ToggleInspector {
            validate_windows_inspector_binding(&keys)?;
        }
        Ok(keys)
    }

    // Windows takes ⌘ as Ctrl, but ⌥⌘I would be Ctrl+Alt+I, AltGr+I on many layouts, which a page
    // keeps; Ctrl+Shift+I is the key browsers there use.
    fn own_default(&self, action: Shortcut) -> Option<&'static str> {
        (cfg!(windows) && action == Shortcut::ToggleInspector).then_some("mod+shift+i")
    }

    fn fixed(&self, keys: &str) -> bool {
        // ⌘⇥, ⌃⌘Space and the Emacs keys are macOS's own; on Windows ⌘⇥ would land on Ctrl+Tab, Tarn's
        // recent tab, and ⌃E on Ctrl+E, which ⌘E maps to.
        let os_only = |r: &&str| cfg!(windows) && matches!(*r, "cmd-tab" | "ctrl-cmd-space" | "ctrl-a" | "ctrl-e" | "ctrl-k");
        let mine = bound(keys);
        let windows_only = if cfg!(windows) { &WINDOWS_RESERVED[..] } else { &[] };
        RESERVED.iter().filter(|r| !os_only(r)).chain(windows_only).any(|r| bound(r) == mine)
    }

    fn same(&self, a: &str, b: &str) -> bool {
        bound(a) == bound(b)
    }

    fn display(&self, keys: &str) -> String {
        ui::controls::keys(&display(keys))
    }
}

pub(crate) fn gpui_action(action: Shortcut) -> Option<&'static dyn Action> {
    use Shortcut as S;
    Some(match action {
        S::NewTab => &crate::NewTab,
        S::OpenLocation => &crate::OpenLocation,
        S::OpenFile => &crate::OpenFile,
        S::CloseTab => &crate::CloseTab,
        S::ReopenClosedTab => &crate::ReopenClosedTab,
        S::CloseAllTabs => &crate::CloseAllTabs,
        S::NextTab => &crate::NextTab,
        S::PreviousTab => &crate::PreviousTab,
        S::RecentTab => &crate::RecentTab,
        S::RecentTabBack => &crate::RecentTabBack,
        S::LastTab => &crate::LastTab,
        S::TogglePin => &crate::TogglePin,
        S::NewGroup => &crate::NewGroup,
        S::ToggleSplitView => &crate::split::ToggleSplitView,
        S::FocusNextPane => &crate::split::FocusNextPane,
        S::FocusPreviousPane => &crate::split::FocusPreviousPane,
        S::SwapPanes => &crate::split::SwapPanes,
        S::RotateSplitLayout => &crate::split::RotateSplitLayout,
        S::RemoveFromSplitView => &crate::split::RemoveFromSplitView,
        S::Reload => &crate::Reload,
        S::ReloadFromOrigin => &crate::ReloadFromOrigin,
        S::StopLoading => &crate::StopLoading,
        S::Back => &crate::Back,
        S::Forward => &crate::Forward,
        S::Find => &crate::Find,
        S::FindNext => &crate::FindNext,
        S::FindPrevious => &crate::FindPrevious,
        S::FindInTabs => &crate::find_tabs::FindInTabs,
        S::ZoomIn => &crate::ZoomIn,
        S::ZoomOut => &crate::ZoomOut,
        S::ZoomReset => &crate::ZoomReset,
        S::CopyLink => &crate::CopyLink,
        S::CopyCleanLink => &crate::CopyCleanLink,
        S::CopyMarkdownLink => &crate::capture::CopyMarkdownLink,
        S::TakeScreenshot => &crate::capture::TakeScreenshot,
        S::ToggleReader => &crate::reader::ToggleReader,
        S::PictureInPicture => &crate::capture::PictureInPicture,
        S::ToggleInspector => &crate::capture::ToggleInspector,
        S::Print => &crate::Print,
        S::BookmarkTab => &crate::BookmarkTab,
        S::ToggleLibrary => &crate::ToggleLibrary,
        S::ToggleDownloads => &crate::ToggleDownloads,
        S::ManageBookmarks => &crate::menubar::ManageBookmarks,
        S::ShowHistory => &crate::menubar::ShowHistory,
        S::NewWindow => &crate::NewWindow,
        S::CloseWindow => &crate::CloseWindow,
        S::ToggleSidebar => &crate::ToggleSidebar,
        S::ToggleTabsOnTop => &crate::ToggleTabsOnTop,
        S::NewSpace => &crate::NewSpace,
        S::PrivateSpace => &crate::PrivateSpace,
        S::BurnerTab => &crate::BurnerTab,
        S::Minimize => &crate::menubar::Minimize,
        S::ToggleFullScreen => &crate::ToggleFullScreen,
        S::HideTarn => &crate::HideTarn,
        S::HideOthers => &crate::HideOthers,
        S::Settings => &crate::Settings,
        S::ToggleShortcuts => &ToggleShortcuts,
        S::CommandBar | S::SelectTab(_) | S::SwitchSpace(_) => return None,
    })
}

pub(crate) fn keymap(stored: &HashMap<String, String>) -> Vec<(String, &'static dyn Action)> {
    core::keymap(&MAC, stored).into_iter().filter_map(|(keys, action)| Some((keys, gpui_action(action)?))).collect()
}

pub(crate) use core::stored;

/// Binds every key again with the stored overrides and lets the menus show the new keys.
pub(crate) fn rebind(cx: &mut App) {
    let stored = stored(&crate::shared::core(cx).disk);
    cx.clear_key_bindings();
    crate::bind_keys(cx, &keymap(&stored));
    crate::shared::each(cx, |b, _, _| b.menu.reset());
    // Settings is in front while recording, and the menu bar lists the front browser's menus.
    if let Some(front) = cx.window_stack().into_iter().flatten().find_map(|w| w.downcast::<crate::browser::Browser>()) {
        front.update(cx, |b, _, cx| b.refresh_menus(cx)).ok();
    }
    cx.refresh_windows();
}

/// Hiding apps and bringing every window forward are macOS-only; GPUI on Windows does not do them.
pub(crate) fn macos_only(action: &dyn Action) -> bool {
    cfg!(windows)
        && (action.partial_eq(&crate::HideTarn)
            || action.partial_eq(&crate::HideOthers)
            || action.partial_eq(&crate::ShowAll)
            || action.partial_eq(&crate::menubar::BringAllToFront))
}

pub(crate) fn binding(keys: &str, action: &dyn Action) -> Option<KeyBinding> {
    if macos_only(action) {
        return None;
    }
    KeyBinding::load(&platform(keys), action.boxed_clone(), None, false, None, &gpui::DummyKeyboardMapper).ok()
}

/// The keys GPUI binds for canonical keys on this system. Ctrl is the shortcut key on Windows,
/// so ⌘ becomes Ctrl there, ⌃ with a digit becomes Alt, ⌃⌘ becomes Alt+Shift and ⌃⌘F is F11.
pub(crate) fn platform(keys: &str) -> String {
    if cfg!(windows) { to_windows(keys) } else { keys.to_owned() }
}

/// Canonical keys for keys GPUI bound on this system; the inverse of `platform`.
pub(crate) fn canonical(keys: &str) -> String {
    if cfg!(windows) { from_windows(keys) } else { keys.to_owned() }
}

fn chord(ctrl: bool, alt: bool, shift: bool, cmd: bool, key: &str) -> String {
    [(ctrl, "ctrl"), (alt, "alt"), (shift, "shift"), (cmd, "cmd")].iter().filter(|(on, _)| *on).map(|(_, m)| *m).chain([key]).collect::<Vec<_>>().join("-")
}

fn to_windows(keys: &str) -> String {
    let Ok(k) = Keystroke::parse(keys) else { return keys.to_owned() };
    let (m, key) = (k.modifiers, k.key.as_str());
    match (m.platform, m.control) {
        (true, true) if key == "f" => "f11".to_owned(),
        (true, true) => chord(false, true, true, false, key),
        (true, false) => chord(true, m.alt, m.shift, false, key),
        (false, true) if key.chars().all(|c| c.is_ascii_digit()) => chord(false, true, m.shift, false, key),
        _ => keys.to_owned(),
    }
}

fn validate_windows_inspector_binding(keys: &str) -> Result<(), &'static str> {
    let message = "Choose an Inspector shortcut that works inside a page, such as Ctrl+Shift+I.";
    if Keystroke::parse(keys).map_err(|_| message)?.modifiers.function {
        return Err(message);
    }
    let chord = Keystroke::parse(&to_windows(keys)).map_err(|_| message)?;
    let m = chord.modifiers;
    if !engine::windows_shortcuts::binding_reaches_shell(m.control, m.alt, m.shift, &chord.key) {
        return Err(message);
    }
    Ok(())
}

fn from_windows(keys: &str) -> String {
    let Ok(k) = Keystroke::parse(keys) else { return keys.to_owned() };
    let (m, key) = (k.modifiers, k.key.as_str());
    match (m.control, m.alt, m.shift) {
        _ if key == "f11" && !m.control && !m.alt && !m.shift => chord(true, false, false, true, "f"),
        (false, true, true) => chord(true, false, false, true, key),
        (false, true, false) if key.chars().all(|c| c.is_ascii_digit()) => chord(true, false, false, false, key),
        (true, _, _) if key != "tab" => chord(false, m.alt, m.shift, true, key),
        _ => keys.to_owned(),
    }
}

/// `shift-cmd-t` as `⇧⌘T`.
pub(crate) fn display(keys: &str) -> String {
    let Ok(k) = Keystroke::parse(keys) else { return keys.to_owned() };
    let m = k.modifiers;
    let mods = [(m.control, "⌃"), (m.alt, "⌥"), (m.shift, "⇧"), (m.platform, "⌘")].iter().filter(|(on, _)| *on).map(|(_, s)| *s).collect::<String>();
    let key = match k.key.as_str() {
        "tab" => "⇥".to_owned(),
        "escape" => "Esc".to_owned(),
        "enter" => "↩".to_owned(),
        "space" => "Space".to_owned(),
        "backspace" => "⌫".to_owned(),
        "delete" => "⌦".to_owned(),
        "left" => "←".to_owned(),
        "right" => "→".to_owned(),
        "up" => "↑".to_owned(),
        "down" => "↓".to_owned(),
        "pageup" => "⇞".to_owned(),
        "pagedown" => "⇟".to_owned(),
        key => key.to_uppercase(),
    };
    mods + &key
}

/// The keys bound to `action` now, such as `cmd-shift-t`, or empty: the first ones, which GPUI's
/// menu bar shows too and which are the rebindable ones.
pub(crate) fn keys(action: &dyn Action, cx: &App) -> String {
    let bindings = cx.key_bindings();
    let keymap = bindings.borrow();
    keymap.bindings_for_action(action).next().and_then(|b| b.keystrokes().first()).map_or(String::new(), |k| canonical(&k.inner().unparse()))
}

/// The keys bound to `action` now, as shown, or empty.
pub(crate) fn shown(action: &dyn Action, cx: &App) -> String {
    let keys = keys(action, cx);
    if keys.is_empty() { keys } else { ui::controls::keys(&display(&keys)) }
}

/// A tooltip naming `action`'s keys, looked up when it opens rather than on every frame.
pub(crate) fn tip(text: impl Into<SharedString>, action: &'static dyn Action) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text = text.into();
    move |window, cx| ui::controls::tooltip(text.clone(), Some(shown(action, cx).into()))(window, cx)
}

pub fn listen(root: Div, cx: &mut Context<Browser>) -> Div {
    root.on_action(cx.listener(|b, _: &ToggleShortcuts, w, cx| b.toggle_shortcuts(w, cx))).on_key_down(cx.listener(|b, e: &KeyDownEvent, _, cx| {
        if b.shortcuts_open && scroll_sheet(&b.shortcuts_scroll, &e.keystroke.key) {
            cx.stop_propagation();
            cx.notify();
        }
    }))
}

/// Scrolls the sheet for an arrow, page or Home and End key; false for any other key.
fn scroll_sheet(scroll: &ScrollHandle, key: &str) -> bool {
    const LINE: f32 = 40.;
    let (y, page, end) = (f32::from(scroll.offset().y), f32::from(scroll.bounds().size.height) - LINE, f32::from(scroll.max_offset().height));
    let y = match key {
        "down" => y - LINE,
        "up" => y + LINE,
        "pagedown" | "space" => y - page,
        "pageup" => y + page,
        "home" => 0.,
        "end" => -end,
        _ => return false,
    };
    scroll.set_offset(point(px(0.), px(y.clamp(-end, 0.))));
    true
}

impl Browser {
    /// The cheat sheet covers the page like the command card, so the web view is hidden under it.
    pub fn toggle_shortcuts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let open = !self.shortcuts_open;
        let kept = self.reader.take().filter(|r| crate::reader::keeps_reader(open, r.speaking()));
        self.close_command(window, cx);
        self.reader = kept.or(self.reader.take());
        if !open {
            return;
        }
        self.shortcuts_open = true;
        self.shortcuts_scroll.set_offset(point(px(0.), px(0.)));
        if let Some(view) = self.active_view() {
            view.set_visible(false);
        }
        if let Some(host) = &self.host {
            host.focus();
        }
        window.focus(&self.focus_handle(cx));
        cx.notify();
    }
}

impl Browser {
    fn record_shortcut(&mut self, action: Shortcut, window: &mut Window, cx: &mut Context<Self>) {
        let me = cx.entity().downgrade();
        let sheet = window.window_handle().window_id();
        let interceptor = cx.intercept_keystrokes(move |event, window, cx| {
            if window.window_handle().window_id() != sheet {
                me.update(cx, |b, cx| {
                    if let Some((_, interceptor)) = b.shortcut_recording.take() {
                        cx.defer(move |_| drop(interceptor));
                        cx.notify();
                    }
                })
                .ok();
                return;
            }
            cx.stop_propagation();
            let keystroke = event.keystroke.clone();
            if me.update(cx, |b, cx| b.recorded(&keystroke, cx)).unwrap_or(false) {
                cx.defer(rebind);
            }
        });
        self.shortcut_recording = Some((action, interceptor));
        self.shortcut_error = None;
        cx.notify();
    }

    fn recorded(&mut self, keystroke: &Keystroke, cx: &mut Context<Self>) -> bool {
        let Some((action, interceptor)) = self.shortcut_recording.take() else { return false };
        cx.defer(move |_| drop(interceptor));
        cx.notify();
        if keystroke.key == "escape" && keystroke.modifiers == gpui::Modifiers::none() {
            return false;
        }
        if cfg!(windows) && keystroke.modifiers.platform {
            self.shortcut_error = Some("The Windows key belongs to Windows; use Ctrl, or Alt with Shift or a digit.".to_owned());
            return false;
        }
        match core::save(&MAC, &self.core.disk, action, &canonical(&keystroke.unparse())) {
            Ok(()) => true,
            Err(e) => {
                self.shortcut_error = Some(e);
                false
            }
        }
    }

    fn reset_shortcuts(&mut self, action: Option<Shortcut>, cx: &mut Context<Self>) {
        self.shortcut_recording = None;
        self.shortcut_error = core::reset(&MAC, &self.core.disk, action).err();
        cx.defer(rebind);
        cx.notify();
    }

    fn set_ctrl_tab(&mut self, choice: core::CtrlTab, cx: &mut Context<Self>) {
        self.shortcut_recording = None;
        self.shortcut_error = core::set_ctrl_tab(&MAC, &self.core.disk, choice).err();
        cx.defer(rebind);
        cx.notify();
    }
}

/// The keys of one rebindable row: a button that records new keys, and Reset once they differ
/// from the default.
fn bound_keys(b: &Browser, n: usize, action: Shortcut, custom: bool, cx: &mut Context<Browser>) -> Div {
    let on = b.shortcut_recording.as_ref().is_some_and(|(a, _)| *a == action);
    let shown = match gpui_action(action) {
        _ if on => "Press keys…".to_owned(),
        Some(gpui) => shown(gpui, cx),
        None => String::new(),
    };
    div()
        .ml_auto()
        .flex()
        .items_center()
        .gap_1()
        .when(custom, |d| d.child(button(("shortcut-reset", n), "Reset", false).on_click(cx.listener(move |b, _, _, cx| b.reset_shortcuts(Some(action), cx)))))
        .child(button(("shortcut", n), shown, on).on_click(cx.listener(move |b, _, window, cx| b.record_shortcut(action, window, cx))))
}

pub fn render(b: &Browser, cx: &mut Context<Browser>) -> AnyElement {
    let stored = stored(&b.core.disk);
    let defaults = core::keymap(&MAC, &Default::default());
    let changed: Vec<Shortcut> = core::keymap(&MAC, &stored).into_iter().zip(&defaults).filter(|((k, _), (d, _))| k != d).map(|((_, a), _)| a).collect();
    let mut n = 0usize;
    let mut columns = Vec::new();
    for (title, items) in sections() {
        let mut column = div().w(px(250.)).flex().flex_col().gap_1().child(ui::controls::caption(title).pb_1());
        for (name, keys) in items {
            let line = div().min_h(px(26.)).flex().flex_wrap().items_center().gap_x_3().child(div().max_w_full().child(name));
            column = column.child(match keys {
                Keys::Bound(action) => {
                    n += 1;
                    line.child(bound_keys(b, n, action, changed.contains(&action), cx))
                }
                Keys::Fixed(keys) => line.child(key_hint(keys).max_w_full().ml_auto()),
            });
        }
        columns.push(column);
    }
    let mode = core::ctrl_tab(&MAC, &b.core.disk);
    let ctrl_tab = segmented("ctrl-tab").children(core::CtrlTab::ALL.into_iter().enumerate().map(|(ix, choice)| {
        tab_stop(segment(("ctrl-tab", ix), choice.label(), choice == mode)).on_click(cx.listener(move |b, _, _, cx| b.set_ctrl_tab(choice, cx)))
    }));
    let how = if cfg!(windows) {
        "Click a shortcut and press the new keys, with Ctrl, or Alt with Shift or a digit; Esc cancels."
    } else {
        "Click a shortcut and press the new keys, with ⌘ or ⌃; Esc cancels."
    };
    let list = div()
        .id("shortcuts")
        .track_scroll(&b.shortcuts_scroll)
        .flex_shrink()
        .min_h_0()
        .overflow_y_scroll()
        .p_5()
        .flex()
        .flex_col()
        .gap_4()
        .text_size(px(TEXT))
        .child(
            div()
                .flex()
                .justify_between()
                .items_center()
                .child(div().text_size(px(TEXT_TITLE)).font_weight(FontWeight::SEMIBOLD).child("Keyboard Shortcuts"))
                .child(key_hint("Esc to close")),
        )
        .child(div().flex().flex_wrap().items_center().gap_3().child(note(how).flex_1().pt_0()).when(!changed.is_empty(), |d| {
            d.child(button("shortcut-reset-all", "Reset All", false).on_click(cx.listener(|b, _, _, cx| b.reset_shortcuts(None, cx))))
        }))
        .children(b.shortcut_error.clone().map(|e| note(e).pt_0().text_color(Theme::warning())))
        .child(div().flex().flex_wrap().items_center().gap_3().child(text_block(browser_core::onboarding::CTRL_TAB, mode.note()).flex_1()).child(ctrl_tab))
        .child(div().flex().flex_wrap().gap_6().children(columns));
    let card =
        ui::controls::raised_surface(Theme::radius_card(), Elevation::Modal.offset_blur()).w(px(1100.)).max_w_full().max_h_full().flex().flex_col().child(list);
    // A click beside the sheet closes it, as one outside a pop-up does.
    div()
        .flex_1()
        .min_h_0()
        .flex()
        .justify_center()
        .items_start()
        .pt(px(48.))
        .px_4()
        .on_mouse_down(gpui::MouseButton::Left, cx.listener(|b, _, w, cx| b.dismiss_overlay(w, cx)))
        .child(card.occlude())
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    #[test]
    fn windows_keys_round_trip() {
        for (mac, win) in [
            ("cmd-shift-t", "ctrl-shift-t"),
            ("ctrl-3", "alt-3"),
            ("ctrl-cmd-n", "alt-shift-n"),
            ("ctrl-cmd-]", "alt-shift-]"),
            ("ctrl-cmd-f", "f11"),
            ("alt-cmd-g", "ctrl-alt-g"),
            ("ctrl-tab", "ctrl-tab"),
            ("cmd-,", "ctrl-,"),
        ] {
            assert_eq!(super::to_windows(mac), win);
            assert_eq!(super::to_windows(&super::from_windows(win)), win, "{win}");
        }
    }

    use super::*;

    #[test]
    fn keys_parse_to_one_canonical_keystroke_with_cmd_or_ctrl() {
        assert_eq!(parse_keys("shift-cmd-T"), Ok("cmd-shift-t".to_owned()));
        assert_eq!(parse_keys(" alt-cmd-k "), Ok("alt-cmd-k".to_owned()));
        assert_eq!(parse_keys("ctrl-tab"), Ok("ctrl-tab".to_owned()));
        assert_eq!(parse_keys("cmd--"), Ok("cmd--".to_owned()));
        assert!(parse_keys("t").is_err() && parse_keys("shift-alt-t").is_err(), "plain typing keys stay free");
        assert!(parse_keys("cmd-shift").is_err() && parse_keys("cmd").is_err());
        assert!(parse_keys("cmd-k cmd-j").is_err() && parse_keys("").is_err() && parse_keys("cmd-k-j").is_err());
        assert_eq!(display("ctrl-alt-cmd-shift-t"), "⌃⌥⇧⌘T");
        assert_eq!(display("ctrl-shift-tab"), "⌃⇧⇥");
    }

    #[test]
    fn the_defaults_are_valid_and_distinct() {
        let defaults = core::keymap(&MAC, &HashMap::new());
        assert_eq!(defaults.len(), core::rebindable(&MAC).count());
        for (keys, action) in &defaults {
            assert_eq!(parse_keys(keys).as_deref(), Ok(keys.as_str()), "{action:?} has no valid default");
            assert_eq!(core::conflict(&MAC, keys, *action, &defaults), None, "{keys} is taken twice");
        }
    }

    #[test]
    fn every_offered_action_keeps_its_stored_setting_and_default() {
        for (_, action) in core::rebindable(&MAC) {
            let gpui = gpui_action(action).unwrap();
            assert_eq!(action.setting_key(), format!("keymap.{}", gpui.name()), "keys stored for {action:?} still apply");
        }
        let map = keymap(&HashMap::new());
        let keys = |action: &dyn Action| map.iter().find(|(_, a)| a.partial_eq(action)).map(|(k, _)| k.as_str());
        for (action, default) in [
            (&crate::Back as &dyn Action, "cmd-["),
            (&crate::split::ToggleSplitView, "ctrl-cmd-n"),
            (&crate::capture::CopyMarkdownLink, "alt-shift-cmd-c"),
            (&crate::capture::TakeScreenshot, "alt-cmd-s"),
            (&crate::reader::ToggleReader, "alt-cmd-r"),
            (&crate::menubar::ShowHistory, "cmd-y"),
            (&crate::ToggleDownloads, "shift-cmd-j"),
            (&crate::CopyCleanLink, "ctrl-shift-cmd-c"),
            (&crate::ToggleFullScreen, "ctrl-cmd-f"),
            (&crate::StopLoading, "cmd-."),
            (&crate::find_tabs::FindInTabs, "shift-cmd-f"),
            (&crate::capture::ToggleInspector, if cfg!(windows) { "shift-cmd-i" } else { "alt-cmd-i" }),
        ] {
            assert_eq!(keys(action).map(|k| parse_keys(k).unwrap()), Some(parse_keys(default).unwrap()), "{}", action.name());
        }
        assert!(sections().iter().all(|(_, rows)| rows.iter().all(|(_, keys)| !matches!(keys, Keys::Bound(Shortcut::CommandBar)))));
    }

    #[test]
    fn windows_inspector_bindings_must_reach_a_focused_page() {
        for keys in ["cmd-shift-i", "cmd-shift-k", "cmd-.", "ctrl-cmd-k", "cmd-f1", "cmd-f24", "cmd-insert"] {
            assert!(validate_windows_inspector_binding(keys).is_ok(), "{keys}");
        }
        for keys in ["cmd-alt-shift-i", "cmd-v", "cmd-left", "cmd-menu", "ctrl-cmd-f", "cmd-f25", "cmd-unknown", "fn-ctrl-k", "fn-cmd-shift-i"] {
            assert!(validate_windows_inspector_binding(keys).is_err(), "{keys}");
        }
        let stored = HashMap::from([(Shortcut::ToggleInspector.setting_key(), "cmd-alt-shift-i".to_owned())]);
        let map = core::keymap(&MAC, &stored);
        let keys = map.iter().find(|(_, action)| *action == Shortcut::ToggleInspector).map(|(keys, _)| keys);
        let expected = if cfg!(windows) { core::default(&MAC, Shortcut::ToggleInspector) } else { "alt-cmd-shift-i".to_owned() };
        assert_eq!(keys, Some(&expected));
        if cfg!(windows) {
            let disk = store::Store::open_in_memory().unwrap();
            let action = Shortcut::ToggleInspector;
            for raw in ["cmd-alt-shift-i", "cmd-f25", "fn-ctrl-k"] {
                assert!(core::save(&MAC, &disk, action, raw).is_err(), "{raw}");
                disk.set_setting(&action.setting_key(), raw).unwrap();
                assert!(core::keymap(&MAC, &core::stored(&disk)).contains(&(expected.clone(), action)), "{raw}");
            }
            core::save(&MAC, &disk, action, "cmd-f24").unwrap();
            assert!(core::keymap(&MAC, &core::stored(&disk)).contains(&("cmd-f24".to_owned(), action)));
        }
    }

    #[test]
    fn taken_and_reserved_keys_conflict() {
        let map = core::keymap(&MAC, &HashMap::new());
        let conflict = |keys: &str, action| core::conflict(&MAC, keys, action, &map);
        assert_eq!(conflict("cmd-shift-t", Shortcut::NewTab), Some("Reopen closed tab"));
        assert_eq!(conflict("cmd-shift-t", Shortcut::ReopenClosedTab), None, "an action keeps its own keys");
        assert_eq!(conflict("cmd-c", Shortcut::NewTab), Some("a fixed shortcut"));
        assert_eq!(conflict("cmd-3", Shortcut::NewTab), Some("a fixed shortcut"));
        assert_eq!(conflict("cmd-shift-z", Shortcut::NewTab), Some("a fixed shortcut"));
        assert_eq!(conflict("alt-cmd-k", Shortcut::NewTab), None);
        let hide = if cfg!(windows) { "a fixed shortcut" } else { "Hide Tarn" };
        assert_eq!(conflict("cmd-h", Shortcut::NewTab), Some(hide), "on Windows Ctrl+H is history, as in other Windows browsers");
    }

    #[test]
    fn stored_keys_may_take_defaults_that_moved_away() {
        let stored = HashMap::from([(Shortcut::NewTab.setting_key(), "cmd-l".to_owned()), (Shortcut::OpenLocation.setting_key(), "cmd-t".to_owned())]);
        let map = keymap(&stored);
        let keys = |action: &dyn Action| map.iter().find(|(_, a)| a.partial_eq(action)).map(|(k, _)| k.as_str());
        assert_eq!((keys(&crate::NewTab), keys(&crate::OpenLocation)), (Some("cmd-l"), Some("cmd-t")));
    }

    #[test]
    fn a_fallback_never_leaves_two_actions_on_one_key() {
        let stored = HashMap::from([(Shortcut::NewTab.setting_key(), "cmd-l".to_owned()), (Shortcut::OpenLocation.setting_key(), "cmd-r".to_owned())]);
        let map = keymap(&stored);
        let keys = |action: &dyn Action| map.iter().find(|(_, a)| a.partial_eq(action)).map(|(k, _)| k.as_str());
        assert_eq!((keys(&crate::NewTab), keys(&crate::OpenLocation), keys(&crate::Reload)), (Some("cmd-t"), Some("cmd-l"), Some("cmd-r")));
        let map = core::keymap(&MAC, &stored);
        assert!(map.iter().all(|(k, a)| core::conflict(&MAC, k, *a, &map).is_none()));
    }

    #[test]
    fn fixed_and_text_field_bindings_are_reserved() {
        let reserved: Vec<String> = RESERVED.iter().chain(&WINDOWS_RESERVED).map(|r| unparse(&Keystroke::parse(r).unwrap())).collect();
        for source in [include_str!("lib.rs"), include_str!("../../ui/src/text_input.rs")] {
            for binding in source.replace("KeyBinding::new(&shortcuts::platform(\"", "KeyBinding::new(\"").split("KeyBinding::new(\"").skip(1) {
                let keys = binding.split('"').next().unwrap_or_default();
                if let Ok(keys) = parse_keys(keys) {
                    assert!(reserved.contains(&keys), "{keys} is bound but not reserved");
                }
            }
        }
    }

    #[test]
    fn valid_free_overrides_replace_the_defaults() {
        let stored = HashMap::from([
            (Shortcut::NewTab.setting_key(), "alt-cmd-k".to_owned()),
            (Shortcut::Reload.setting_key(), "cmd-shift-t".to_owned()),
            (Shortcut::Back.setting_key(), "cmd-left".to_owned()),
            (Shortcut::Print.setting_key(), "nonsense-".to_owned()),
            (Shortcut::Find.setting_key(), "cmd-c".to_owned()),
        ]);
        assert_eq!(Shortcut::NewTab.setting_key(), "keymap.tarn::NewTab");
        let map = keymap(&stored);
        let keys = |action: &dyn Action| map.iter().find(|(_, a)| a.partial_eq(action)).map(|(k, _)| k.as_str());
        assert_eq!(keys(&crate::NewTab), Some("alt-cmd-k"));
        assert_eq!(keys(&crate::Reload), Some("cmd-r"), "taken by Reopen closed tab");
        assert_eq!(keys(&crate::NewGroup), Some("alt-cmd-g"));
        assert_eq!(keys(&crate::Print), Some("cmd-p"), "unparsable");
        assert_eq!(keys(&crate::Find), Some("cmd-f"), "reserved");
        assert_eq!(keys(&crate::Back), Some("cmd-["), "a text field's own");
        assert_eq!(keys(&crate::CloseTab), Some("cmd-w"));
    }

    #[test]
    fn shortcuts_list_every_key_binding() {
        let listed = crate::shortcuts::sections()
            .iter()
            .flat_map(|(_, items)| items.iter())
            .map(|(_, keys)| match keys {
                super::Keys::Fixed(keys) => (*keys).to_owned(),
                super::Keys::Bound(action) => crate::shortcuts::display(&browser_core::shortcuts::default(&crate::shortcuts::MAC, *action)),
            })
            .chain(crate::shortcuts::FIXED.iter().map(|(_, _, keys)| (*keys).to_owned()))
            .collect::<Vec<_>>()
            .join("  ");
        for binding in include_str!("lib.rs").replace("KeyBinding::new(&shortcuts::platform(\"", "KeyBinding::new(\"").split("KeyBinding::new(\"").skip(1) {
            let binding = binding.split('"').next().unwrap_or_default();
            let (mods, key) = match binding.strip_suffix("--") {
                Some(mods) => (mods, "-"),
                None => binding.rsplit_once('-').unwrap_or(("", binding)),
            };
            let symbols: String = [("ctrl", "⌃"), ("alt", "⌥"), ("shift", "⇧"), ("cmd", "⌘")]
                .iter()
                .filter(|(m, _)| mods.split('-').any(|p| p == *m || (p == "secondary" && *m == "cmd")))
                .map(|(_, s)| *s)
                .collect();
            let key = match key {
                "escape" => "Esc".to_owned(),
                "tab" => "⇥".to_owned(),
                "left" => "←".to_owned(),
                "right" => "→".to_owned(),
                k if mods == "ctrl" && k.parse::<u8>().is_ok() => "1".to_owned(),
                k => k.to_uppercase(),
            };
            let shown = format!("{symbols}{key}");
            assert!(listed.split_whitespace().any(|k| k == shown), "{binding} is missing from SHORTCUTS");
        }
    }
}
