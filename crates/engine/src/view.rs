// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::rc::Rc;

use shield::ShieldLevel;
use url::Url;

use crate::handover::Storage;
use crate::nav_policy::{OpenedAnyway, SiteFor};
use crate::webview::{self, Host, Popup};
use crate::{DataStore, Event};

pub enum WebView {
    WebKit(webview::WebView),
    #[cfg(feature = "chromium")]
    Chromium(crate::chromium::WebView),
}

macro_rules! both {
    ($self:ident, $v:ident => $e:expr) => {
        match $self {
            WebView::WebKit($v) => $e,
            #[cfg(feature = "chromium")]
            WebView::Chromium($v) => $e,
        }
    };
}

macro_rules! webkit_only {
    ($self:ident, $v:ident => $e:expr, $otherwise:expr) => {
        match $self {
            WebView::WebKit($v) => $e,
            #[cfg(feature = "chromium")]
            WebView::Chromium(_) => $otherwise,
        }
    };
}

impl WebView {
    pub fn new(
        host: &Host,
        data: &DataStore,
        level: ShieldLevel,
        features: crate::Features,
        inspectable: bool,
        site_for: SiteFor,
        sink: Rc<dyn Fn(Event)>,
    ) -> Self {
        WebView::WebKit(webview::WebView::new(host, data, level, features, inspectable, site_for, sink))
    }

    /// A Chromium view for the profile with this UUID, Chromium's data under `root`; `data` is the
    /// profile's WebKit store, whose cookies the bridge shares. `None` when Chromium cannot run in
    /// this build or belongs to another profile.
    #[cfg(feature = "chromium")]
    pub fn chromium(host: &Host, data: &DataStore, root: &std::path::Path, profile: &str, inspectable: bool, sink: Rc<dyn Fn(Event)>) -> Option<Self> {
        crate::chromium::WebView::new(host, data, root, profile, inspectable, sink).map(WebView::Chromium)
    }

    pub fn is_chromium(&self) -> bool {
        webkit_only!(self, _v => false, true)
    }

    /// Whether the window clips the page where it reaches past the window's edge; a Chromium page
    /// on macOS is a window of its own and would draw beyond it.
    pub fn clipped_by_window(&self) -> bool {
        !self.is_chromium()
    }

    pub fn adopt(popup: Popup, host: &Host, inspectable: bool, sink: Rc<dyn Fn(Event)>) -> Option<Self> {
        webview::WebView::adopt(popup, host, inspectable, sink).map(WebView::WebKit)
    }

    pub fn rehost(self, host: &Host, sink: Rc<dyn Fn(Event)>) -> Self {
        match self {
            WebView::WebKit(v) => WebView::WebKit(v.rehost(host, sink)),
            #[cfg(feature = "chromium")]
            WebView::Chromium(v) => WebView::Chromium(v.rehost(host, sink)),
        }
    }

    pub fn load(&self, url: &Url) {
        both!(self, v => v.load(url))
    }

    /// Shows a file the user picked with Open File; `load` refuses `file:` URLs.
    pub fn load_file(&self, url: &Url) {
        both!(self, v => v.load_file(url))
    }

    /// Loads `url`, which `word` lets through; the Chromium view here has no such load
    /// and takes it as a page's link.
    pub fn load_anyway(&self, url: &Url, word: &OpenedAnyway) {
        match self {
            WebView::WebKit(v) => v.load_anyway(url, word),
            #[cfg(feature = "chromium")]
            WebView::Chromium(v) => v.load_link(url),
        }
    }

    /// A load the page, not the user, is credited with, so S10 applies to it in both engines.
    pub fn load_link(&self, url: &Url, opener: Option<&Url>) {
        match self {
            WebView::WebKit(v) => v.load_link(url, opener),
            #[cfg(feature = "chromium")]
            WebView::Chromium(v) => v.load_link(url),
        }
    }

    /// Downloads `url` in the view's profile through its download checks into Downloads, as a
    /// link the user saved; `started` gets the download's id once it saves, or why it did not.
    pub fn download(&self, url: &Url, name: Option<&str>, started: impl FnOnce(Result<u64, String>) + 'static) {
        both!(self, v => v.download(url, name, started))
    }

    pub fn set_frame(&self, x: f64, y: f64, width: f64, height: f64) {
        both!(self, v => v.set_frame(x, y, width, height))
    }

    /// `set_frame` for a page whose host view lies under the shell's drawing.
    pub fn set_frame_within(&self, x: f64, y: f64, width: f64, height: f64, sheet: (f64, f64)) {
        webkit_only!(self, v => v.set_frame_within(x, y, width, height, sheet), self.set_frame(x, y, width, height))
    }

    /// Whether the page can lie under the shell's glass (`set_frame_beneath`).
    pub fn goes_beneath(&self) -> bool {
        webkit_only!(self, _v => webview::extends_background(), false)
    }

    pub fn set_frame_beneath(&self, across: (f64, f64), height: f64, top: f64, bottom: f64) {
        webkit_only!(self, v => v.set_frame_beneath(across, height, top, bottom), ())
    }

    pub fn set_pane_frame(&self, x: f64, y: f64, width: f64, height: f64, top: f64) {
        webkit_only!(self, v => v.set_pane_frame(x, y, width, height, top), ())
    }

    pub fn set_corner_radius(&self, radius: f64) {
        webkit_only!(self, v => v.set_corner_radius(radius), ())
    }

    pub fn set_dark(&self, dark: bool) {
        both!(self, v => v.set_dark(dark))
    }

    pub fn set_gestures(&self, on: bool) {
        webkit_only!(self, v => v.set_gestures(on), ())
    }

    pub fn set_visible(&self, visible: bool) {
        both!(self, v => v.set_visible(visible))
    }

    pub fn set_alpha(&self, alpha: f64) {
        both!(self, v => v.set_alpha(alpha))
    }

    pub fn raise(&self) {
        both!(self, v => v.raise())
    }

    pub fn focus(&self) {
        both!(self, v => v.focus())
    }

    /// As `webview::WebView::keys_adrift`; a Chromium page's window is its own.
    pub fn keys_adrift(&self) -> bool {
        webkit_only!(self, v => v.keys_adrift(), false)
    }

    /// Hands the keyboard back to the window's own view, when this page or no view has it.
    pub fn unfocus(&self) {
        webkit_only!(self, v => v.unfocus(), ())
    }

    /// Whether this page has its window's keyboard. A Chromium page's window is its own.
    pub fn focused(&self) -> bool {
        webkit_only!(self, v => v.focused(), false)
    }

    /// Calls `pressed` for each click of the left or right button in the page, which still gets it.
    pub fn on_press(&self, pressed: impl Fn() + 'static) -> Option<crate::menu::EventMonitor> {
        webkit_only!(self, v => v.on_press(pressed), None)
    }

    /// Whether `focused`, the view with the keyboard, is in this page. A Chromium page's window is its own.
    pub fn holds(&self, focused: &objc2_app_kit::NSView) -> bool {
        webkit_only!(self, v => v.holds(focused), false)
    }

    /// Undoes typing if a field of this WebKit page has the keyboard; false when none has.
    pub fn undo_typing(&self) -> bool {
        webkit_only!(self, v => v.undo_typing(), false)
    }

    /// Turns the inspector on or off for the page now showing; a Lockdown view stays off.
    pub fn set_inspectable(&self, on: bool) {
        both!(self, v => v.set_inspectable(on))
    }

    /// Opens the inspector beside the page, or closes it; only where it is on (`inspectable`).
    pub fn toggle_inspector(&self) {
        both!(self, v => v.toggle_inspector())
    }

    /// Moves a docked Chromium inspector to the page's other side; WebKit's has its own dock buttons.
    pub fn move_inspector(&self) {
        match self {
            WebView::WebKit(_) => {}
            #[cfg(feature = "chromium")]
            WebView::Chromium(v) => v.move_inspector(),
        }
    }

    /// Whether the engine shows an element's full screen in a window of its own (WebKit) rather
    /// than across the shell's window, which the shell must then fill the screen with (Chromium).
    pub fn owns_fullscreen_window(&self) -> bool {
        !self.is_chromium()
    }

    pub fn exit_fullscreen(&self) {
        webkit_only!(self, v => v.exit_fullscreen(), ())
    }

    pub fn filtered(&self) -> bool {
        webkit_only!(self, v => v.filtered(), false)
    }

    pub fn url(&self) -> Option<Url> {
        both!(self, v => v.url())
    }

    /// As `webview::WebView::take_refused_link`; the Chromium view here does not tell.
    pub fn take_refused_link(&self, url: &Url) -> bool {
        match self {
            WebView::WebKit(v) => v.take_refused_link(url),
            #[cfg(feature = "chromium")]
            WebView::Chromium(_) => false,
        }
    }

    /// The page the view last committed, never one still loading or refused: Chromium's main frame
    /// reports its last committed address.
    pub fn committed_url(&self) -> Option<Url> {
        match self {
            WebView::WebKit(v) => v.committed_url(),
            #[cfg(feature = "chromium")]
            WebView::Chromium(v) => v.url(),
        }
    }

    pub fn find(&self, text: &str, backwards: bool, found: impl Fn(usize, Option<usize>) + 'static) {
        both!(self, v => v.find(text, backwards, found))
    }

    pub fn clear_find(&self) {
        both!(self, v => v.clear_find())
    }

    pub fn find_text(&self, query: &str, done: impl Fn(Vec<String>) + 'static) {
        both!(self, v => v.find_text(query, done))
    }

    pub fn pick_element(&self, done: impl Fn(String) + 'static) {
        webkit_only!(self, v => v.pick_element(done), done(String::new()))
    }

    /// Lets the user pick an element as `pick_element` does, answering its rectangle in the visible
    /// page for `browser_core::capture::element_area`; empty when cancelled or under Lockdown.
    pub fn pick_rect(&self, done: impl Fn(String) + 'static) {
        both!(self, v => v.pick_rect(done))
    }

    /// Ends a pick that still waits for a click; its answer is the empty one.
    pub fn stop_picking(&self) {
        both!(self, v => v.stop_picking())
    }

    /// Types `text` into the page's focused text field for Insert Snippet; answers "1" when it did
    /// (`browser_core::snippets::inserted`), empty otherwise and under Lockdown.
    pub fn insert_text(&self, text: &str, done: impl Fn(String) + 'static) {
        both!(self, v => v.insert_text(text, done))
    }

    /// Refuses every download of this view, and of pop-ups it opens, before anything is written.
    pub fn refuse_downloads(&self) {
        both!(self, v => v.refuse_downloads())
    }

    /// Holds page-started main-frame navigations the gate refuses (`Event::AgentHeld`), for the
    /// tabs of an agent's window (S31) and an extension's sign-in window (S18).
    pub fn set_agent_gate(&self, gate: Option<crate::agent_scripts::Gate>) {
        both!(self, v => v.set_agent_gate(gate))
    }

    /// Runs an AI agent's script (`agent_scripts`, S31) in the isolated world, not as a gesture on
    /// Chromium (WebKit counts every isolated-world script as one, S23); empty under Lockdown.
    pub fn agent(&self, source: &str, done: impl Fn(String) + 'static) {
        both!(self, v => v.agent(source, done))
    }

    pub fn icon_links(&self, origin: &Url, done: impl Fn(String) + 'static) {
        both!(self, v => v.icon_links(origin, done))
    }

    pub fn fetch_icon(&self, origin: &Url, urls: &[Url], max_bytes: usize, done: impl Fn(String) + 'static) {
        both!(self, v => v.fetch_icon(origin, urls, max_bytes, done))
    }

    /// The page's text (`page_scripts::page_text_script`) after the address it was read from.
    pub fn page_text(&self, origin: &Url, max_chars: usize, done: impl Fn(String, String) + 'static) {
        both!(self, v => v.page_text(origin, max_chars, done))
    }

    /// Calls `done` once the page ran `page_scripts::PING` (`lifecycle::Hang`); at once under
    /// Lockdown, where no script of Tarn's runs, so a hang goes unnoticed there.
    pub fn ping(&self, done: impl Fn() + 'static) {
        both!(self, v => v.ping(done))
    }

    /// The address the selection was read from and the top document's selected text, at most
    /// `page_scripts::SELECTION_MAX` UTF-16 units, read in the isolated world; both empty under
    /// Lockdown. `browser_core::page_ops::selection` bounds it.
    pub fn selected_text(&self, done: impl Fn(String, String) + 'static) {
        both!(self, v => v.selected_text(done))
    }

    /// The audible media element and the state of a video in Picture in Picture, as
    /// `page_scripts::media_state_script` answers them for `browser_core::page_ops::MediaState::parse`;
    /// empty under Lockdown.
    pub fn media_state(&self, done: impl Fn(String) + 'static) {
        both!(self, v => v.media_state(done))
    }

    pub fn media_command(&self, command: crate::page_scripts::MediaCommand) {
        both!(self, v => v.media_command(command))
    }

    /// The Meet call's chat as `page_scripts::meet_chat_script` answers it, for
    /// `browser_core::page_ops::MeetChat::parse`; empty on any other page and under Lockdown.
    pub fn meet_chat(&self, done: impl Fn(String) + 'static) {
        both!(self, v => v.meet_chat(done))
    }

    /// Sends `text`, a line the user typed, to the Meet call's chat (`page_scripts::meet_send_script`).
    pub fn meet_send(&self, text: &str, done: impl Fn(String) + 'static) {
        both!(self, v => v.meet_send(text, done))
    }

    /// A PNG of `area`; a full page is cut to `view_policy::SNAPSHOT_MAX_SIDE`.
    pub fn snapshot_rect(&self, area: crate::view_policy::SnapshotArea, done: impl Fn(Option<Vec<u8>>) + 'static) {
        both!(self, v => v.snapshot_rect(area, done))
    }

    pub fn article(&self, origin: &Url, probe: bool, done: impl Fn(String) + 'static) {
        both!(self, v => v.article(origin, probe, done))
    }

    /// The address the page answered from and its live folder candidates
    /// (`page_scripts::live_items_script`), read in the isolated world; both empty under Lockdown.
    pub fn live_items(&self, origin: &Url, done: impl Fn(String, String) + 'static) {
        both!(self, v => v.live_items(origin, done))
    }

    pub fn page_source(&self, origin: &Url, max_chars: usize, done: impl Fn(String) + 'static) {
        both!(self, v => v.page_source(origin, max_chars, done))
    }

    pub fn json_text(&self, origin: &Url, max_bytes: usize, done: impl Fn(String) + 'static) {
        webkit_only!(self, v => v.json_text(origin, max_bytes, done), done(String::new()))
    }

    pub fn translation_step(&self, step: &crate::translation::Step, done: impl Fn(String) + 'static) {
        webkit_only!(self, v => v.translation_step(step, done), done(String::new()))
    }

    pub fn is_muted(&self) -> bool {
        both!(self, v => v.is_muted())
    }

    pub fn media_playing(&self, done: impl Fn(bool) + 'static) {
        both!(self, v => v.media_playing(done))
    }

    /// What sleeping the page would lose: input the user typed and the scroll offset; `None` when it could not say.
    pub fn page_keep(&self, done: impl Fn(Option<crate::page_scripts::PageKeep>) + 'static) {
        both!(self, v => v.page_keep(done))
    }

    pub fn scroll_to(&self, offset: (f64, f64)) {
        both!(self, v => v.scroll_to(offset))
    }

    /// The page's own process; in Chromium the renderer of the top document, once it said which.
    pub fn process_id(&self) -> Option<i32> {
        both!(self, v => v.process_id())
    }

    /// Ends the processes kept for the view's earlier pages; the shown page and its history stay.
    /// Chromium evicts its own back/forward cache under memory pressure and after a timeout, and CEF
    /// cannot flush one browser's.
    pub fn drop_back_forward_cache(&self) {
        webkit_only!(self, v => v.drop_back_forward_cache(), ())
    }

    pub fn set_muted(&self, muted: bool) {
        both!(self, v => v.set_muted(muted))
    }

    pub fn print(&self) {
        both!(self, v => v.print())
    }

    pub fn snapshot_png(&self, width: Option<f64>, done: impl Fn(Option<Vec<u8>>) + 'static) {
        webkit_only!(self, v => v.snapshot_png(width, done), done(None))
    }

    pub fn pdf(&self, done: impl Fn(Option<Vec<u8>>) + 'static) {
        webkit_only!(self, v => v.pdf(done), done(None))
    }

    /// Names the search entry of a selection's menu, which then sends `Event::SearchSelection` in
    /// place of WebKit's own search with the system's engine; `None` shows no search entry.
    pub fn set_search_menu(&self, label: Option<String>) {
        webkit_only!(self, v => v.set_search_menu(label), ())
    }

    /// Leaves search, snippet, assistant and extension entries out of the page's menu: for a page
    /// whose shell takes none of them, as an extension's sign-in (`Event::auth_step`).
    pub fn set_plain_menu(&self) {
        webkit_only!(self, v => v.set_plain_menu(), ())
    }

    /// Offers Zap Element… in the page's menu, and Back and Forward on empty ground also where there
    /// is nowhere to go; WebKit's own menu leaves them out then.
    pub fn set_page_entries(&self, on: bool) {
        webkit_only!(self, v => v.set_page_entries(on), ())
    }

    /// What a selection's menu offers the assistant (`Event::AssistantSelection`): `None` shows no
    /// assistant entry, as where the assistant is not allowed for the page.
    pub fn set_assistant_menu(&self, commands: Option<Vec<String>>) {
        both!(self, v => v.set_assistant_menu(commands))
    }

    /// Chromium tabs keep Chromium's own WebAuthn: CEF has no per-view switch for it.
    pub fn set_passkeys(&self, on: bool) {
        webkit_only!(self, v => v.set_passkeys(on), ())
    }

    pub fn set_passwords(&self, vault: Option<&str>, palette: &[f32]) {
        webkit_only!(self, v => v.set_passwords(vault, palette), ())
    }

    /// Opens the login picker at the page's focused field, as a click on it does.
    pub fn open_passwords(&self) {
        webkit_only!(self, v => v.open_passwords(), ())
    }

    pub fn picture_in_picture(&self, mode: crate::page_scripts::PipMode, done: impl Fn(String) + 'static) {
        webkit_only!(self, v => v.picture_in_picture(mode, done), done("refused".into()))
    }

    /// Whether a WebKit view has a load under way; a Chromium one reports its own.
    pub fn is_loading(&self) -> bool {
        webkit_only!(self, v => v.is_loading(), false)
    }

    pub fn title(&self) -> String {
        both!(self, v => v.title())
    }

    pub fn back(&self) {
        both!(self, v => v.back())
    }

    pub fn forward(&self) {
        both!(self, v => v.forward())
    }

    /// The back (`true`) or forward list, nearest page first, read when the user asks to see it.
    pub fn history_list(&self, back: bool) -> Vec<crate::view_policy::HistoryItem> {
        both!(self, v => v.history_list(back))
    }

    /// Goes to the page `offset` entries back (negative) or forward in the tab's list, if that
    /// entry still holds `url`.
    pub fn go_to_history(&self, offset: i32, url: &Url) {
        both!(self, v => v.go_to_history(offset, url))
    }

    pub fn reload_from_origin(&self) {
        both!(self, v => v.reload_from_origin())
    }

    pub fn reload(&self) {
        both!(self, v => v.reload())
    }

    pub fn recover(&self) {
        both!(self, v => v.recover())
    }

    pub fn stop(&self) {
        both!(self, v => v.stop())
    }

    /// The page's pinch zoom, 1 while it is not zoomed in.
    pub fn page_scale(&self, done: impl Fn(f64) + 'static) {
        both!(self, v => v.page_scale(done))
    }

    pub fn zoom(&self) -> f64 {
        both!(self, v => v.zoom())
    }

    pub fn page_colour(&self) -> Option<u32> {
        both!(self, v => v.page_colour())
    }

    pub fn set_zoom(&self, zoom: f64) {
        both!(self, v => v.set_zoom(zoom))
    }

    /// The storage of the page's top-level origin, read in an isolated world, for an engine switch
    /// the user started.
    pub fn read_storage(&self, done: impl FnOnce(Option<Storage>) + 'static) {
        both!(self, v => v.read_storage(done))
    }

    /// Hands `storage` to this new view of the same tab and profile; call before its first load.
    /// The caller never hands over a Lockdown site's storage.
    pub fn hand_over(&self, storage: Storage) {
        both!(self, v => v.hand_over(storage))
    }

    pub fn interaction_state(&self) -> Option<Vec<u8>> {
        webkit_only!(self, v => v.interaction_state(), None)
    }

    pub fn restore_interaction_state(&self, bytes: &[u8], address: Option<&Url>) {
        webkit_only!(self, v => v.restore_interaction_state(bytes, address), ())
    }

    /// Calls `leave` with the address the user waits for when the page on screen keeps it back; the shell
    /// then drops this view and has a new one `load_apart`. Without it the load only starts again here.
    /// The page then also starts nothing from an event that `covers` it until the next load or `cover(false)`.
    pub fn on_kept_back(&self, leave: impl Fn(Url) + 'static) {
        webkit_only!(self, v => v.on_kept_back(leave), ())
    }

    /// Whether `on_kept_back` named `url` and the user loaded nothing else since.
    pub fn kept_back(&self, url: &Url) -> bool {
        webkit_only!(self, v => v.kept_back(url), false)
    }

    /// Whether a card of the shell's stands over the page, which then starts no load.
    pub fn cover(&self, covered: bool) {
        webkit_only!(self, v => v.cover(covered), ())
    }

    /// Loads `url` for the user in this new view, after `history`, the old view's `interaction_state`.
    pub fn load_apart(&self, url: &Url, history: Option<&[u8]>, word: Option<&OpenedAnyway>) {
        webkit_only!(self, v => v.load_apart(url, history, word), ())
    }
}

impl crate::tarn_ext::ExtensionView for WebView {
    fn set_extension_gate(&self, gate: crate::tarn_ext::Gate) {
        both!(self, v => v.set_extension_gate(gate))
    }

    fn set_extension_menu(&self, menu: crate::tarn_ext::ExtensionMenu) {
        both!(self, v => v.set_extension_menu(menu))
    }

    fn add_extension_scripts(&self, scripts: Rc<crate::tarn_ext::WorldScripts>) {
        both!(self, v => v.add_extension_scripts(scripts))
    }

    fn remove_extension_scripts(&self, world: &crate::tarn_ext::World) {
        both!(self, v => v.remove_extension_scripts(world))
    }

    fn post_extension_message(&self, world: &crate::tarn_ext::World, frame: Option<crate::tarn_ext::FrameId>, json: &str) {
        both!(self, v => v.post_extension_message(world, frame, json))
    }

    fn run_extension_script(&self, world: &crate::tarn_ext::World, run: &crate::tarn_ext::ScriptRun, request: u64) {
        both!(self, v => v.run_extension_script(world, run, request))
    }
}
