// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::rc::Rc;

use shield::ShieldLevel;
use url::Url;

use crate::handover::Storage;
use crate::nav_policy::SiteFor;
use crate::{DataStore, Event, Host, Popup};

/// A tab's page. Chromium is the only engine on Windows; the shell treats it as its default
/// engine, so `is_chromium` is false and no engine switch is offered.
pub struct WebView {
    view: crate::chromium::WebView,
    filtered: bool,
}

impl crate::Host {
    /// Windows has no layer under the shell's drawing.
    pub fn set_scene(&self, _: &[u8]) {}

    pub fn show_scene(&self, _: bool) {}
}

impl WebView {
    /// A Lockdown `level` makes a view without JavaScript that loads only Lockdown sites; `site_for`
    /// is enforced through the data store's Shield, which the shell keeps current with
    /// `DataStore::set_shield`.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        host: &Host,
        data: &DataStore,
        level: ShieldLevel,
        features: crate::Features,
        inspectable: bool,
        _site_for: SiteFor,
        sink: Rc<dyn Fn(Event)>,
    ) -> Self {
        let filtered = features.filtered;
        WebView { view: crate::chromium::WebView::for_store(host, data, level == ShieldLevel::Lockdown, filtered, inspectable, sink), filtered }
    }

    pub fn is_chromium(&self) -> bool {
        false
    }

    /// Whether the window clips the page where it reaches past the window's edge: a child window
    /// always is.
    pub fn clipped_by_window(&self) -> bool {
        true
    }

    pub fn adopt(popup: Popup, host: &Host, inspectable: bool, sink: Rc<dyn Fn(Event)>) -> Option<Self> {
        let view = popup.view.rehost(host, sink.clone());
        view.set_inspectable(inspectable);
        for event in popup.pending.take() {
            sink(event);
        }
        Some(WebView { filtered: view.filtered(), view })
    }

    pub fn rehost(self, host: &Host, sink: Rc<dyn Fn(Event)>) -> Self {
        WebView { view: self.view.rehost(host, sink), filtered: self.filtered }
    }

    pub fn load(&self, url: &Url) {
        self.view.load(url);
    }

    pub fn load_file(&self, url: &Url) {
        self.view.load_file(url);
    }

    pub fn load_link(&self, url: &Url, opener: Option<&Url>) {
        self.view.load_link_from(url, opener);
    }

    pub fn set_frame(&self, x: f64, y: f64, width: f64, height: f64) {
        self.view.set_frame(x, y, width, height);
    }

    pub fn set_frame_within(&self, x: f64, y: f64, width: f64, height: f64, _: (f64, f64)) {
        self.set_frame(x, y, width, height);
    }

    pub fn goes_beneath(&self) -> bool {
        false
    }

    pub fn set_frame_beneath(&self, _: (f64, f64), _: f64, _: f64, _: f64) {}

    pub fn set_pane_frame(&self, _: f64, _: f64, _: f64, _: f64, _: f64) {}

    pub fn set_corner_radius(&self, radius: f64) {
        self.view.set_corner_radius(radius);
    }

    pub fn set_dark(&self, dark: bool) {
        self.view.set_dark(dark);
    }

    /// Two-finger swipe back and forward on a precision touchpad, for every view at once.
    pub fn set_gestures(&self, on: bool) {
        self.view.set_gestures(on);
    }

    pub fn set_assistant_menu(&self, commands: Option<Vec<String>>) {
        self.view.set_assistant_menu(commands);
    }

    /// Chromium keeps its own WebAuthn: CEF has no per-view switch for it (docs/port-backlog.md).
    pub fn set_passkeys(&self, _on: bool) {}

    /// The local picker requires macOS WebKit (docs/port-backlog.md).
    pub fn set_passwords(&self, _vault: Option<&str>, _palette: &[f32]) {}

    pub fn open_passwords(&self) {}

    pub fn set_visible(&self, visible: bool) {
        self.view.set_visible(visible);
    }

    pub fn set_alpha(&self, alpha: f64) {
        self.view.set_alpha(alpha);
    }

    pub fn raise(&self) {
        self.view.raise();
    }

    pub fn focus(&self) {
        self.view.focus();
    }

    pub fn set_inspectable(&self, on: bool) {
        self.view.set_inspectable(on);
    }

    /// DevTools opens in a window of its own on Windows (`on_before_dev_tools_popup`).
    pub fn toggle_inspector(&self) {
        self.view.toggle_inspector();
    }

    pub fn move_inspector(&self) {}

    /// Chromium fills the shell's window with an element's full screen; the shell fills the screen.
    pub fn owns_fullscreen_window(&self) -> bool {
        false
    }

    /// The page may stay full screen inside its tab; putting the view away ends it.
    pub fn exit_fullscreen(&self) {}

    pub fn filtered(&self) -> bool {
        self.filtered
    }

    pub fn url(&self) -> Option<Url> {
        self.view.url()
    }

    pub fn committed_url(&self) -> Option<Url> {
        self.view.url()
    }

    pub fn find(&self, text: &str, backwards: bool, found: impl Fn(usize, Option<usize>) + 'static) {
        self.view.find(text, backwards, found);
    }

    pub fn clear_find(&self) {
        self.view.clear_find();
    }

    pub fn find_text(&self, query: &str, done: impl Fn(Vec<String>) + 'static) {
        self.view.find_text(query, done);
    }

    pub fn stop_picking(&self) {
        self.view.stop_picking();
    }

    pub fn pick_element(&self, done: impl Fn(String) + 'static) {
        self.view.pick_element(done);
    }

    pub fn pick_rect(&self, done: impl Fn(String) + 'static) {
        self.view.pick_rect(done);
    }

    pub fn insert_text(&self, text: &str, done: impl Fn(String) + 'static) {
        self.view.insert_text(text, done);
    }

    /// Refuses every download of this view, and of pop-ups it opens, before anything is written.
    pub fn refuse_downloads(&self) {
        self.view.refuse_downloads();
    }

    pub fn set_agent_gate(&self, gate: Option<crate::agent_scripts::Gate>) {
        self.view.set_agent_gate(gate);
    }

    pub fn agent(&self, source: &str, done: impl Fn(String) + 'static) {
        self.view.agent(source, done);
    }

    pub fn icon_links(&self, origin: &Url, done: impl Fn(String) + 'static) {
        self.view.icon_links(origin, done);
    }

    pub fn fetch_icon(&self, origin: &Url, urls: &[Url], max_bytes: usize, done: impl Fn(String) + 'static) {
        self.view.fetch_icon(origin, urls, max_bytes, done);
    }

    pub fn page_text(&self, origin: &Url, max_chars: usize, done: impl Fn(String, String) + 'static) {
        self.view.page_text(origin, max_chars, done);
    }

    pub fn ping(&self, done: impl Fn() + 'static) {
        self.view.ping(done);
    }

    pub fn selected_text(&self, done: impl Fn(String, String) + 'static) {
        self.view.selected_text(done);
    }

    pub fn media_state(&self, done: impl Fn(String) + 'static) {
        self.view.media_state(done);
    }

    pub fn media_command(&self, command: crate::page_scripts::MediaCommand) {
        self.view.media_command(command);
    }

    pub fn meet_chat(&self, done: impl Fn(String) + 'static) {
        self.view.meet_chat(done);
    }

    pub fn meet_send(&self, text: &str, done: impl Fn(String) + 'static) {
        self.view.meet_send(text, done);
    }

    pub fn snapshot_rect(&self, area: crate::view_policy::SnapshotArea, done: impl Fn(Option<Vec<u8>>) + 'static) {
        self.view.snapshot_rect(area, done);
    }

    pub fn article(&self, origin: &Url, probe: bool, done: impl Fn(String) + 'static) {
        self.view.article(origin, probe, done);
    }

    pub fn live_items(&self, origin: &Url, done: impl Fn(String, String) + 'static) {
        self.view.live_items(origin, done);
    }

    pub fn json_text(&self, origin: &Url, max_bytes: usize, done: impl Fn(String) + 'static) {
        self.view.json_text(origin, max_bytes, done);
    }

    pub fn page_source(&self, origin: &Url, max_chars: usize, done: impl Fn(String) + 'static) {
        self.view.page_source(origin, max_chars, done);
    }

    /// On-device translation is macOS's Translation framework; there is none on Windows.
    pub fn translation_step(&self, _step: &crate::translation::Step, done: impl Fn(String) + 'static) {
        done(String::new());
    }

    pub fn process_id(&self) -> Option<i32> {
        self.view.process_id()
    }

    /// Chromium evicts its own back/forward cache under memory pressure and after a timeout; CEF
    /// cannot flush one browser's.
    pub fn drop_back_forward_cache(&self) {}

    pub fn is_muted(&self) -> bool {
        self.view.is_muted()
    }

    pub fn media_playing(&self, done: impl Fn(bool) + 'static) {
        self.view.media_playing(done);
    }

    pub fn page_keep(&self, done: impl Fn(Option<crate::page_scripts::PageKeep>) + 'static) {
        self.view.page_keep(done);
    }

    pub fn scroll_to(&self, offset: (f64, f64)) {
        self.view.scroll_to(offset);
    }

    pub fn set_muted(&self, muted: bool) {
        self.view.set_muted(muted);
    }

    pub fn print(&self) {
        self.view.print();
    }

    pub fn snapshot_png(&self, width: Option<f64>, done: impl Fn(Option<Vec<u8>>) + 'static) {
        self.view.snapshot_png(width, done);
    }

    pub fn pdf(&self, done: impl Fn(Option<Vec<u8>>) + 'static) {
        self.view.pdf(done);
    }

    pub fn picture_in_picture(&self, mode: crate::page_scripts::PipMode, done: impl Fn(String) + 'static) {
        self.view.picture_in_picture(mode, done);
    }

    pub fn is_loading(&self) -> bool {
        self.view.is_loading()
    }

    pub fn title(&self) -> String {
        self.view.title()
    }

    pub fn back(&self) {
        self.view.back();
    }

    pub fn forward(&self) {
        self.view.forward();
    }

    pub fn history_list(&self, back: bool) -> Vec<crate::view_policy::HistoryItem> {
        self.view.history_list(back)
    }

    pub fn go_to_history(&self, offset: i32, url: &Url) {
        self.view.go_to_history(offset, url);
    }

    pub fn reload_from_origin(&self) {
        self.view.reload_from_origin();
    }

    pub fn reload(&self) {
        self.view.reload();
    }

    pub fn recover(&self) {
        self.view.recover();
    }

    pub fn stop(&self) {
        self.view.stop();
    }

    /// Downloads `url` in the view's profile through its download checks into Downloads, as a
    /// link the user saved; `started` gets the download's id once it saves, or why it did not.
    pub fn download(&self, url: &Url, name: Option<&str>, started: impl FnOnce(Result<u64, String>) + 'static) {
        self.view.download(url, name, started);
    }

    pub fn edit(&self, command: crate::chromium::EditCommand) {
        self.view.edit(command);
    }

    pub fn zoom(&self) -> f64 {
        self.view.zoom()
    }

    pub fn page_scale(&self, done: impl Fn(f64) + 'static) {
        self.view.page_scale(done);
    }

    pub fn page_colour(&self) -> Option<u32> {
        None
    }

    pub fn set_zoom(&self, zoom: f64) {
        self.view.set_zoom(zoom);
    }

    pub fn read_storage(&self, done: impl FnOnce(Option<Storage>) + 'static) {
        self.view.read_storage(done);
    }

    pub fn hand_over(&self, storage: Storage) {
        self.view.hand_over(storage);
    }

    /// Chromium cannot take a back list back, so Tarn saves the URLs of its own and steps through
    /// them itself after a restore (`chromium::WebView::restore_history`).
    pub fn interaction_state(&self) -> Option<Vec<u8>> {
        self.view.saved_history()
    }

    /// Windows only ever saved Tarn's own format; anything else is ignored.
    pub fn restore_interaction_state(&self, bytes: &[u8], _address: Option<&Url>) {
        self.view.restore_history(bytes);
    }
}

impl crate::tarn_ext::ExtensionView for WebView {
    fn set_extension_gate(&self, gate: crate::tarn_ext::Gate) {
        self.view.set_extension_gate(gate);
    }

    fn set_extension_menu(&self, menu: crate::tarn_ext::ExtensionMenu) {
        self.view.set_extension_menu(menu);
    }

    fn add_extension_scripts(&self, scripts: Rc<crate::tarn_ext::WorldScripts>) {
        self.view.add_extension_scripts(scripts);
    }

    fn remove_extension_scripts(&self, world: &crate::tarn_ext::World) {
        self.view.remove_extension_scripts(world);
    }

    fn post_extension_message(&self, world: &crate::tarn_ext::World, frame: Option<crate::tarn_ext::FrameId>, json: &str) {
        self.view.post_extension_message(world, frame, json);
    }

    fn run_extension_script(&self, world: &crate::tarn_ext::World, run: &crate::tarn_ext::ScriptRun, request: u64) {
        self.view.run_extension_script(world, run, request);
    }
}
