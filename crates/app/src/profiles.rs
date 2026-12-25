// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::rc::Rc;

use gpui::{
    AnyElement, App, AppContext, Context, Div, Entity, FocusHandle, Focusable, FontWeight, InteractiveElement, IntoElement, KeyBinding, ParentElement,
    StatefulInteractiveElement, Styled, Subscription, Window, actions, div, prelude::FluentBuilder, px, relative, rgb, transparent_black,
};
use shield::ShieldLevel;
use store::{Id, Profile};
use ui::command::ENGINES;
use ui::controls::{button, caption, key_hint, segment, segmented, surface, swatch, switch, text_block};
use ui::icon::{Icon, icon};
use ui::motion::hover_fill;
use ui::motion::pop_in;
use ui::text_input::{TextInput, TextInputEvent};
use ui::theme::{Elevation, PROFILE_COLORS, TEXT, TEXT_SMALL, TEXT_TITLE, Theme};

use crate::browser::Browser;
use crate::prefs::option_index;
use crate::settings::level_description;
use crate::shared::AppCore;
use crate::spaces::SpaceCard;

actions!(profiles, [NewProfile, EditProfile, ConfirmProfile, NextField, PreviousField, NextOption, PreviousOption]);

pub fn bind_keys(cx: &mut App) {
    let ctx = Some("ProfileEditor");
    cx.bind_keys([
        KeyBinding::new("enter", ConfirmProfile, ctx),
        KeyBinding::new("escape", crate::CloseOverlay, ctx),
        KeyBinding::new("tab", NextField, ctx),
        KeyBinding::new("shift-tab", PreviousField, ctx),
        KeyBinding::new("right", NextOption, ctx),
        KeyBinding::new("down", NextOption, ctx),
        KeyBinding::new("left", PreviousOption, ctx),
        KeyBinding::new("up", PreviousOption, ctx),
    ]);
}

pub struct ProfileEditor {
    editing: Option<Id>,
    protection: bool,
    pub(crate) name: Entity<TextInput>,
    pub(crate) color: Option<usize>,
    share: Option<Id>,
    level: ShieldLevel,
    engine: usize,
    pub(crate) field: usize,
    pub(crate) focus: FocusHandle,
    pub(crate) space: Option<SpaceCard>,
    pub(crate) floating: bool,
    _subscription: Subscription,
}

pub use browser_core::space_card::valid_name;
use browser_core::space_card::{name_too_long, step_profile_color};

use browser_core::command::engine_key;

/// Only stores Tarn retired itself: other data folders share WebKit's store folder.
pub(crate) fn delete_retired_stores(core: &Rc<AppCore>) {
    for retired in core.take_retired_stores() {
        delete_store(core.clone(), retired.uuid);
    }
}

/// Revoke outstanding prompts immediately. Only the Keychain call runs
/// off the main thread. A shutdown or failure leaves the token for launch.
#[cfg(target_os = "macos")]
pub(crate) fn purge_passwords(core: &Rc<AppCore>, vault: String, cx: &mut App) {
    engine::passwords::retire(&vault);
    let core = core.clone();
    cx.spawn(async move |cx| {
        let token = vault.clone();
        if cx.background_spawn(async move { engine::passwords::purge(&token) }).await {
            core.disk.forget_retired_password_vault(&vault).ok();
        }
    })
    .detach();
}

/// Windows cannot remove items from a Mac's Keychain. Keep the retry record.
#[cfg(windows)]
pub(crate) fn purge_passwords(_core: &Rc<AppCore>, _vault: String, _cx: &mut App) {}

fn delete_store(core: Rc<AppCore>, uuid: String) {
    engine::DataStore::delete_persistent(&uuid.clone(), move |gone| {
        if gone {
            browser_core::profiles::set_retired(&core.disk, &uuid, false);
        }
    });
}

/// Empties and deletes the stores of spaces that no longer keep one, once no view uses them.
pub(crate) fn settle_stores(cx: &mut App) {
    let core = crate::shared::core(cx);
    for retired in core.take_retired_stores() {
        // WebKit holds a download's delegate weakly, so the store outlives its downloads.
        core.retired_stores.borrow_mut().extend(retired.open.filter(|(_, downloading)| *downloading).map(|(data, _)| data));
        engine::DataStore::wipe_persistent(&retired.uuid);
        delete_store_later(core.clone(), retired.uuid, cx);
    }
}

fn delete_store_later(core: Rc<AppCore>, uuid: String, cx: &App) {
    cx.spawn(async move |cx| {
        cx.background_executor().timer(std::time::Duration::from_secs(3)).await;
        delete_store(core, uuid);
    })
    .detach();
}

impl Browser {
    /// Removes the store a few seconds from now, once its views and extension pages let go of it,
    /// and keeps it listed until WebKit confirms, so a later launch retries.
    pub(crate) fn retire_store(&mut self, uuid: &str, cx: &mut Context<Self>) {
        browser_core::profiles::set_retired(&self.core.disk, uuid, true);
        delete_store_later(self.core.clone(), uuid.to_owned(), cx);
    }

    /// The Chromium side of deleting a profile's website data, once its Chromium views are
    /// closed.
    #[cfg(feature = "chromium")]
    pub(crate) fn wipe_chromium(&self, own_store: &str, to: &str) {
        engine::chromium::wipe(&crate::browser::data_dir().join("Chromium"), own_store, to);
    }

    /// The Chromium side of clearing one site.
    #[cfg(feature = "chromium")]
    pub(crate) fn clear_chromium_site(&self, own_store: &str, host: &str) {
        engine::chromium::clear_site(&crate::browser::data_dir().join("Chromium"), own_store, host);
    }

    /// Whether this profile borrows another's store or another profile borrows this one's.
    pub(crate) fn store_is_shared(&self, id: Id, own_store: &str) -> bool {
        browser_core::profile_data::store_is_shared(&self.core.disk, id, own_store)
    }
}

pub fn profile_dot(color: &str, size: f32) -> Div {
    div().w(px(size)).h(px(size)).flex_none().rounded_full().bg(Theme::profile_color(color).unwrap_or(Theme::faint()))
}

impl Browser {
    pub fn search_engine(&self) -> usize {
        let Some(space) = self.model.current_space() else { return 0 };
        let names = ENGINES.map(|e| e.name);
        let stored = self.core.disk.setting(&engine_key(space.private, space.space.profile_id)).ok().flatten();
        option_index(&names, stored.as_deref()).unwrap_or(0)
    }

    pub fn set_search_engine(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(space) = self.model.current_space() else { return };
        let key = engine_key(space.private, space.space.profile_id);
        if let Some(engine) = ENGINES.get(ix)
            && self.core.disk.set_setting(&key, engine.name).is_ok()
        {
            cx.notify();
        }
    }

    fn other_profiles(&self, except: Option<Id>) -> Vec<Profile> {
        self.core.disk.profiles().unwrap_or_default().into_iter().filter(|p| Some(p.id) != except).collect()
    }

    pub(crate) fn editor_name(&self, cx: &App) -> Option<String> {
        let editor = self.profile_editor.as_ref()?;
        let others = self.other_profiles(editor.editing);
        let typed = editor.name.read(cx).text();
        valid_name(typed, others.iter().map(|p| p.name.as_str())).filter(|_| !name_too_long(typed))
    }

    pub fn open_profile_editor(&mut self, editing: Option<Id>, window: &mut Window, cx: &mut Context<Self>) {
        if self.in_space_popover(window, cx, move |b, window, cx| b.open_profile_editor(editing, window, cx)) {
            return;
        }
        self.start_editor(editing, false, window, cx);
    }

    pub(crate) fn start_editor(&mut self, editing: Option<Id>, floating: bool, window: &mut Window, cx: &mut Context<Self>) {
        let profile = editing.and_then(|id| self.core.disk.profile(id).ok());
        if editing.is_some() && profile.is_none() {
            return;
        }
        if floating && (self.inline_editing() || self.overlay_exit.is_some() || self.profile_editor.as_ref().is_some_and(|e| !e.floating)) {
            self.close_command(window, cx);
        }
        if !floating {
            self.command_mode = None;
            self.forget_text_matches();
            self.overlay_exit = None;
            self.reader = None;
        }
        let name = cx.new(|cx| TextInput::new("Profile Name", cx));
        if let Some(p) = &profile {
            name.update(cx, |input, cx| input.set_text(p.name.clone(), cx));
        }
        let subscription = cx.subscribe_in(&name, window, |b, _, event: &TextInputEvent, window, cx| match event {
            TextInputEvent::Submit => b.confirm_profile(window, cx),
            TextInputEvent::Cancel => b.dismiss_overlay(window, cx),
            TextInputEvent::MenuClosed => b.space_menu_closed(cx),
            _ => cx.notify(),
        });
        let color = browser_core::space_card::profile_color_index(profile.as_ref().map(|p| p.color.as_str()), &PROFILE_COLORS);
        self.profile_editor = Some(ProfileEditor {
            editing,
            protection: false,
            name: name.clone(),
            color,
            share: None,
            level: ShieldLevel::Standard,
            engine: 0,
            field: 0,
            focus: cx.focus_handle(),
            space: None,
            floating,
            _subscription: subscription,
        });
        if floating {
            return cx.notify();
        }
        if let Some(view) = self.active_view() {
            view.set_visible(false);
        }
        if let Some(host) = &self.host {
            host.focus();
        }
        window.activate_window();
        window.focus(&name.focus_handle(cx));
        cx.notify();
    }

    pub fn edit_current_profile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(space) = self.model.current_space().filter(|s| !s.private) {
            self.open_profile_editor(Some(space.space.profile_id), window, cx);
        }
    }

    pub(crate) fn update_editor(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut ProfileEditor)) {
        if let Some(editor) = &mut self.profile_editor {
            f(editor);
            cx.notify();
        }
    }

    fn profile_step(&mut self, protection: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = &mut self.profile_editor else { return };
        editor.protection = protection;
        editor.field = 0;
        let focus = if protection { editor.focus.clone() } else { editor.name.focus_handle(cx) };
        window.focus(&focus);
        cx.notify();
    }

    fn field_count(&self) -> usize {
        let Some(editor) = &self.profile_editor else { return 0 };
        if editor.protection {
            return 2;
        }
        let sharing = editor.editing.is_none() && !self.other_profiles(None).is_empty();
        2 + usize::from(sharing) + usize::from(sharing && editor.share.is_some())
    }

    fn move_field(&mut self, step: isize, window: &mut Window, cx: &mut Context<Self>) {
        if self.space_card().is_some() {
            return self.move_space_field(step, window, cx);
        }
        let count = self.field_count() as isize;
        let Some(editor) = &mut self.profile_editor else { return };
        editor.field = (editor.field as isize + step).rem_euclid(count.max(1)) as usize;
        let focus = if editor.field == 0 && !editor.protection { editor.name.focus_handle(cx) } else { editor.focus.clone() };
        window.focus(&focus);
        cx.notify();
    }

    fn move_option(&mut self, step: isize, cx: &mut Context<Self>) {
        if self.space_card().is_some() {
            return self.move_space_option(step, cx);
        }
        let candidates: Vec<Id> = self.other_profiles(None).iter().map(|p| p.id).collect();
        let shift = |ix: usize, len: usize| (ix as isize + step).clamp(0, len as isize - 1) as usize;
        self.update_editor(cx, |e| match (e.protection, e.field) {
            (true, 0) => {
                let ix = ShieldLevel::ALL.iter().position(|l| *l == e.level).unwrap_or(0);
                e.level = ShieldLevel::ALL[shift(ix, ShieldLevel::ALL.len())];
            }
            (true, _) => e.engine = shift(e.engine, ENGINES.len()),
            (false, 1) => e.color = step_profile_color(e.color, step, e.editing.is_some(), PROFILE_COLORS.len()),
            (false, 2) => e.share = if step > 0 { candidates.first().copied() } else { None },
            (false, 3) => {
                let ix = candidates.iter().position(|id| Some(*id) == e.share).unwrap_or(0);
                e.share = candidates.get(shift(ix, candidates.len())).copied();
            }
            _ => {}
        });
    }

    pub fn confirm_profile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.in_space_popover(window, cx, |b, window, cx| b.confirm_profile(window, cx)) {
            return;
        }
        if self.space_card().is_some() {
            return self.confirm_space(window, cx);
        }
        let Some(name) = self.editor_name(cx) else { return };
        let Some(editor) = &self.profile_editor else { return };
        if editor.editing.is_none() && !editor.protection {
            return self.profile_step(true, window, cx);
        }
        let Some(editor) = self.profile_editor.take() else { return };
        self.close_command(window, cx);
        let color = browser_core::space_card::profile_color_name(editor.color, &PROFILE_COLORS);
        match editor.editing {
            Some(id) => {
                if self.core.disk.set_profile(id, &name, color).is_ok()
                    && let Some(rt) = self.core.profiles.borrow_mut().get_mut(&(false, id))
                {
                    rt.profile.name = name;
                    rt.profile.color = color.into();
                }
            }
            None => {
                self.create_profile(&editor, &name, color, [&name, "", ""], window, cx);
            }
        }
    }

    /// Writes the profile with its first space, given as `[name, color, icon]`, and switches to it.
    pub(crate) fn create_profile(
        &mut self,
        editor: &ProfileEditor,
        name: &str,
        color: &str,
        space: [&str; 3],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Id> {
        let new = browser_core::profiles::NewProfile { name, color, level: editor.level, engine: ENGINES[editor.engine].name, share: editor.share, space };
        let (id, space) = match browser_core::profiles::create(&self.core.disk, &new, &uuid::Uuid::new_v4().to_string()) {
            Ok(made) => made,
            Err(e) => {
                self.warning = Some(format!("The profile could not be created ({e})."));
                cx.notify();
                return None;
            }
        };
        self.reload_spaces();
        if let Some(ix) = self.model.spaces.iter().position(|s| !s.private && s.space.profile_id == id) {
            self.switch_space(ix, window, cx);
        }
        Some(space)
    }

    /// Deletes a saved profile with its spaces, tabs and history; website data goes too unless
    /// another profile still uses the same store.
    pub fn delete_profile(&mut self, id: Id, window: &mut Window, cx: &mut Context<Self>) {
        if !browser_core::profiles::deletable(&self.core.disk, id) {
            return;
        }
        let keys: Vec<_> = self.views.keys().filter(|k| !k.private && self.profile_of(**k) == Some(id)).copied().collect();
        for key in keys {
            self.hibernate(key, cx);
        }
        self.close_link_peek_of((false, id), cx);
        crate::shared::others(cx, |b, _, cx| b.close_link_peek_of((false, id), cx));
        self.close_auth_of(id, cx);
        crate::shared::others(cx, |b, _, cx| b.close_auth_of(id, cx));
        let current = self.model.current_space().map(|s| (s.private, s.space.id));
        let passwords = browser_core::passwords::vault(&self.core.disk, id, false);
        let Some(deleted) = browser_core::profiles::delete(&self.core.disk, id) else { return };
        if let Some(vault) = passwords {
            purge_passwords(&self.core, vault, cx);
        }
        cx.defer(crate::sync::forget_stale_key);
        let own_store = deleted.own_store;
        Self::sync_other_windows(cx);
        crate::shared::others(cx, |b, _, _| {
            b.forget_history(false, id);
            b.forget_assistant(id);
        });
        self.forget_assistant(id);
        #[cfg(feature = "chromium")]
        self.wipe_chromium(&own_store, &own_store);
        crate::ext_package::remove_tree(&crate::extensions::root().join(id.to_string())).ok();
        #[cfg(windows)]
        crate::shared::count_chromium_blocks(&self.core);
        if let Some(rt) = self.core.profiles.borrow_mut().remove(&(false, id)) {
            rt.data().set_extensions(&[], &[], rt.profile.shield_level);
            if deleted.still_used || self.downloads_popover.active.get(&(false, id)).is_some_and(|n| *n > 0) {
                self.core.retired_stores.borrow_mut().extend(rt.into_stores());
            }
        }
        engine::DataStore::wipe_extensions(&own_store);
        crate::zaps::forget(&own_store);
        self.forget_favicons((false, id));
        self.core.wiped_at.borrow_mut().remove(&(false, id));
        self.core.snippets_changed();
        self.core.quick_links_changed();
        self.pages.retain(|k, _| k.private || self.core.disk.tab(k.id).is_ok());
        if !deleted.still_used {
            engine::DataStore::wipe_persistent(&deleted.store);
            self.retire_store(&deleted.store, cx);
        }
        self.reload_spaces();
        self.model.closed_tabs.retain(&self.model.spaces);
        let ix = self.model.spaces.iter().position(|s| Some((s.private, s.space.id)) == current).unwrap_or(0);
        self.switch_space(ix, window, cx);
    }
}

pub(crate) fn focus_ring(d: Div, on: bool) -> Div {
    d.p(px(2.)).rounded(px(Theme::radius_row() + 2.)).border_2().border_color(if on { Theme::accent_soft().into() } else { transparent_black() })
}

pub(crate) fn input(focused: bool) -> Div {
    div().h(px(32.)).px_2().flex().flex_col().justify_center().rounded(px(Theme::radius_row())).bg(Theme::raised()).border_1().border_color(if focused {
        Theme::accent_soft().into()
    } else {
        transparent_black()
    })
}

pub(crate) fn choice_row(id: impl Into<gpui::ElementId>, selected: bool) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .min_h(px(30.))
        .px_2()
        .py_1p5()
        .flex()
        .items_center()
        .gap_2p5()
        .rounded(px(Theme::radius_row()))
        .cursor_pointer()
        .relative()
        .child(ui::motion::state_fill(selected, Theme::selected(), Theme::radius_row()))
        .when(!selected, |d| d.child(hover_fill(Theme::radius_row())))
}

pub(crate) fn color_row(
    id: &'static str,
    selected: Option<usize>,
    none: bool,
    ring: bool,
    cx: &mut Context<Browser>,
    pick: fn(&mut ProfileEditor, Option<usize>),
    extra: Option<gpui::AnyElement>,
) -> Div {
    let none = none.then(|| {
        let glyph = if selected.is_none() { Icon::Check } else { Icon::Close };
        // Opaque, so the selection ring, a shadow, does not show through it.
        swatch((id, PROFILE_COLORS.len()), Theme::raised(), selected.is_none(), 26.)
            .child(icon(glyph, 14., Theme::muted()))
            .on_click(cx.listener(move |b, _, _, cx| b.update_editor(cx, |e| pick(e, None))))
    });
    let colors = PROFILE_COLORS.iter().enumerate().map(|(ix, (_, c))| {
        let on = selected == Some(ix);
        swatch((id, ix), rgb(*c), on, 26.)
            .when(on, |d| d.child(icon(Icon::Check, 14., Theme::on_fill(rgb(*c)))))
            .on_click(cx.listener(move |b, _, _, cx| b.update_editor(cx, |e| pick(e, Some(ix)))))
    });
    div().flex().ml(px(-4.)).child(focus_ring(div().flex(), ring).child(div().flex().gap_2p5().children(none).children(colors).children(extra)))
}

fn details(b: &Browser, editor: &ProfileEditor, window: &Window, cx: &mut Context<Browser>) -> Div {
    let focused = editor.name.focus_handle(cx).is_focused(window);
    let ring = |field: usize| editor.field == field && editor.focus.is_focused(window);
    let candidates = if editor.editing.is_none() { b.other_profiles(None) } else { Vec::new() };
    let share = editor.share;
    let first = candidates.first().map(|p| p.id);
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(caption("Name"))
        .child(input(focused).child(editor.name.clone()))
        .when(b.editor_name(cx).is_none(), |d| {
            let others = b.other_profiles(editor.editing);
            let message = browser_core::space_card::profile_name_note(editor.name.read(cx).text(), others.iter().map(|p| p.name.as_str()));
            d.when_some(message, |d, message| d.child(div().text_size(px(TEXT_SMALL)).text_color(Theme::warning()).child(message)))
        })
        .child(div().pt_2().child(caption("Color")))
        .child(color_row("profile-color", editor.color, editor.editing.is_some(), ring(1), cx, |e, ix| e.color = ix, None))
        .when(!candidates.is_empty(), |d| {
            d.child(
                div()
                    .id("profile-share")
                    .mt_3()
                    .p_3()
                    .flex()
                    .items_center()
                    .gap_3()
                    .rounded(px(Theme::radius_group()))
                    .bg(Theme::raised())
                    .border_1()
                    .border_color(if ring(2) { Theme::accent() } else { Theme::hairline() })
                    .cursor_pointer()
                    .child(text_block(
                        "Share data with another profile",
                        "Both profiles use the same logins, cookies and site data, so sites can link them. Deleting data in either, or choosing Lockdown in the one whose data is shared, clears it for both.",
                    ))
                    .child(switch(share.is_some()))
                    .on_click(cx.listener(move |b, _, _, cx| b.update_editor(cx, |e| e.share = if share.is_some() { None } else { first }))),
            )
            .when(share.is_some(), |d| {
                d.child(focus_ring(div().flex().flex_col().mx(px(-4.)), ring(3)).children(candidates.into_iter().map(|p| {
                    let id = p.id;
                    choice_row(("share-from", id as usize), share == Some(id))
                        .child(profile_dot(&p.color, 10.))
                        .child(ui::text::bounded_title(&p.name))
                        .on_click(cx.listener(move |b, _, _, cx| b.update_editor(cx, |e| e.share = Some(id))))
                })))
            })
        })
}

fn protection(editor: &ProfileEditor, window: &Window, cx: &mut Context<Browser>) -> Div {
    let engine = editor.engine;
    let ring = |field: usize| editor.field == field && editor.focus.is_focused(window);
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(caption("Shield"))
        .child(focus_ring(div().flex().flex_col().gap_1().mx(px(-4.)), ring(0)).children(ShieldLevel::ALL.into_iter().map(|level| {
            choice_row(level.as_str(), level == editor.level)
                .child(text_block(level.label(), level_description(level)))
                .on_click(cx.listener(move |b, _, _, cx| b.update_editor(cx, |e| e.level = level)))
        })))
        .child(div().pt_3().pb_1().child(caption("Search engine")))
        .child(div().flex().ml(px(-4.)).child(focus_ring(div().flex(), ring(1)).child(segmented("profile-engine").children(ENGINES.iter().enumerate().map(
            |(ix, e)| segment(("profile-engine", ix), e.name, ix == engine).on_click(cx.listener(move |b, _, _, cx| b.update_editor(cx, |e| e.engine = ix))),
        )))))
}

/// Title, subtitle, body, the footer's leading controls, the confirm label and whether it is enabled.
pub(crate) type Parts = (&'static str, &'static str, Div, Div, &'static str, bool);

fn profile_parts(b: &Browser, editor: &ProfileEditor, window: &Window, cx: &mut Context<Browser>) -> Parts {
    let ready = b.editor_name(cx).is_some();
    let creating = editor.editing.is_none();
    let step = editor.protection;
    let (title, subtitle) = match (creating, step) {
        (_, true) => ("Protection and Search", "How strictly this profile blocks trackers, and where it searches. Both can be changed later in Settings."),
        (true, false) => ("Create Profile", "Each profile keeps its own logins, cookies, site data, history, bookmarks and tabs."),
        (false, false) => ("Edit Profile", "Rename the profile or give it another colour."),
    };
    let confirm = match (creating, step) {
        (false, _) => "Save",
        (true, false) => "Continue",
        (true, true) => "Create Profile",
    };
    let body = if step { protection(editor, window, cx) } else { details(b, editor, window, cx) };
    let leading = div()
        .flex_1()
        .flex()
        .items_center()
        .gap_2()
        .when(creating, |d| d.child(key_hint(if step { "Step 2 of 2" } else { "Step 1 of 2" })))
        .child(div().flex_1())
        .when(step, |d| d.child(button("profile-back", "Back", false).on_click(cx.listener(|b, _, w, cx| b.profile_step(false, w, cx)))));
    (title, subtitle, body, leading, confirm, ready)
}

pub fn render_editor(b: &Browser, window: &Window, cx: &mut Context<Browser>) -> Option<AnyElement> {
    let editor = b.profile_editor.as_ref().filter(|e| !e.floating)?;
    let card = editor_card(b, editor, window, cx).w(px(480.)).max_w_full().shadow(Elevation::Modal.shadow());
    Some(
        div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .pt(relative(0.12))
            .px_4()
            .child(pop_in(card, ("profile-editor", editor.protection as usize), ui::motion::reduced()))
            .into_any_element(),
    )
}

pub(crate) fn editor_card(b: &Browser, editor: &ProfileEditor, window: &Window, cx: &mut Context<Browser>) -> gpui::Stateful<Div> {
    let (title, subtitle, body, leading, confirm, ready) = match &editor.space {
        Some(card) => crate::spaces::parts(b, editor, card, window, cx),
        None => profile_parts(b, editor, window, cx),
    };
    let footer = div()
        .pt_2()
        .flex()
        .items_center()
        .gap_2()
        .child(leading)
        .child(button("profile-cancel", "Cancel", false).child(key_hint("ESC")).on_click(cx.listener(|b, _, w, cx| b.dismiss_overlay(w, cx))))
        .child(
            button("profile-confirm", confirm, ready)
                .child(key_hint("↩"))
                .when(!ready, |d| d.text_color(Theme::faint()).cursor_default())
                .when(ready, |d| d.on_click(cx.listener(|b, _, w, cx| b.confirm_profile(w, cx)))),
        );
    surface(Theme::radius_panel())
        .id("profile-editor")
        .key_context("ProfileEditor")
        .track_focus(&editor.focus)
        .on_action(cx.listener(|b, _: &ConfirmProfile, w, cx| b.confirm_profile(w, cx)))
        .on_action(cx.listener(|b, _: &NextField, w, cx| b.move_field(1, w, cx)))
        .on_action(cx.listener(|b, _: &PreviousField, w, cx| b.move_field(-1, w, cx)))
        .on_action(cx.listener(|b, _: &NextOption, _, cx| b.move_option(1, cx)))
        .on_action(cx.listener(|b, _: &PreviousOption, _, cx| b.move_option(-1, cx)))
        .on_action(cx.listener(|b, _: &crate::CloseOverlay, w, cx| b.dismiss_overlay(w, cx)))
        .p_4()
        .flex()
        .flex_col()
        .gap_4()
        .text_size(px(TEXT))
        .text_color(Theme::text())
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(div().text_size(px(TEXT_TITLE)).font_weight(FontWeight::SEMIBOLD).child(title))
                .child(div().text_size(px(TEXT_SMALL)).text_color(Theme::muted()).child(subtitle)),
        )
        .child(div().id("profile-editor-body").flex_shrink().min_h_0().overflow_y_scroll().child(body))
        .child(footer)
}
