// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `osr` where Tarn is built without Chromium: Linux, whose pages are WebKitGTK's. No page of these
//! types can exist, so the shell's calls to one compile and never run.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use shield::ShieldLevel;
use url::Url;

#[path = "osr/plain.rs"]
mod plain;
use plain::hold_data;
pub use plain::{
    Button, By, Carried, Cursor, Extended, Key, Menu, Mode, Mods, NoStart, Opening, OsrEvent, PageFrame, Readiness, Rules, Seat, SwipePhase, comes_back,
};

use crate::cookies::Cookie;
use crate::handover::Storage;
use crate::nav_policy::OpenedAnyway;
use crate::page_scripts::{MediaCommand, PageKeep, PipMode};
use crate::page_tree::{Item, NodeId};
use crate::tarn_ext::{ExtensionMenu, ExtensionView, FrameId, Gate, PageSpec, ScriptRun, World, WorldScripts};
use crate::{Event, cert, request_filter, translation};

/// Methods of a type without values, which nothing can call.
macro_rules! never {
    ($name:ident { $(fn $method:ident($($arg:ty),*) $(-> $answer:ty)?;)* }) => {
        impl $name {
            $(pub fn $method(&self $(, _: $arg)*) $(-> $answer)? {
                match *self {}
            })*
        }
    };
}

pub enum OsrView {}

impl OsrView {
    pub fn new(_: Opening, _: f32) -> Option<Self> {
        None
    }
}

never!(OsrView {
    fn agent(&str, impl FnOnce(String) + 'static);
    fn article(&Url, bool, impl FnOnce(String) + 'static);
    fn back();
    fn close_inspector();
    fn commit_text(&str);
    fn compose(&str, Option<(usize, usize)>);
    fn composing() -> bool;
    fn cost() -> Option<(u64, f64)>;
    fn cover(bool);
    fn download(&Url, Option<&str>, impl FnOnce(Result<u64, String>) + 'static);
    fn drop_files(&[PathBuf], f32, f32, Mods);
    fn edit(char);
    fn exit_fullscreen();
    fn fetch_icon(&Url, &[Url], usize, impl Fn(String) + 'static);
    fn find(&str, bool, bool);
    fn find_text(&str, impl FnOnce(Vec<String>) + 'static);
    fn focus_told(NodeId);
    fn forward();
    fn gave_download() -> bool;
    fn hand_over(Storage);
    fn icon_links(&Url, impl Fn(String) + 'static);
    fn id() -> u64;
    fn ime_caret() -> Option<[f32; 4]>;
    fn insert_text(&str, impl FnOnce(String) + 'static);
    fn inspect_at(f32, f32);
    fn is_muted() -> bool;
    fn json_text(&Url, usize, impl FnOnce(String) + 'static);
    fn keep_downloads();
    fn key(&Key, Mods, bool);
    fn last_picture(f64, impl FnOnce(Option<Vec<u8>>) + 'static);
    fn live_items(&Url, impl Fn(String, String) + 'static);
    fn load(&str);
    fn load_anyway(&Url, &OpenedAnyway);
    fn load_link(&Url);
    fn look_at_field();
    fn may_swipe(impl FnOnce(String) + 'static);
    fn media_command(MediaCommand);
    fn media_playing(impl FnOnce(bool) + 'static);
    fn media_state(impl FnOnce(String) + 'static);
    fn meet_chat(impl FnOnce(String) + 'static);
    fn meet_send(&str, impl FnOnce(String) + 'static);
    fn mouse_button(f32, f32, Button, bool, u32, Mods);
    fn mouse_move(f32, f32, Mods, bool);
    fn move_inspector();
    fn navigation_history(impl FnOnce(Option<&serde_json::Value>) -> Option<i32> + 'static);
    fn page_keep(impl FnOnce(Option<PageKeep>) + 'static);
    fn page_scale(impl FnOnce(f64) + 'static);
    fn page_source(&Url, usize, impl FnOnce(String) + 'static);
    fn page_text(&Url, usize, impl Fn(String, String) + 'static);
    fn pdf(impl FnOnce(Option<Vec<u8>>) + 'static);
    fn pick_element(impl FnOnce(String) + 'static);
    fn pick_rect(impl FnOnce(String) + 'static);
    fn picture_in_picture(PipMode, impl FnOnce(String) + 'static);
    fn ping(impl FnOnce() + 'static);
    fn press_told(NodeId);
    fn print();
    fn process_id() -> Option<i32>;
    fn read_storage(impl FnOnce(Option<Storage>) + 'static);
    fn reload();
    fn reload_from_origin();
    fn resize(f32, f32, f32);
    fn scroll_to((f64, f64));
    fn selected_text(impl Fn(String, String) + 'static);
    fn set_focus(bool);
    fn set_hidden(bool);
    fn set_muted(bool);
    fn set_styles(Option<&str>);
    fn set_zoom(f64);
    fn show_told(NodeId);
    fn snapshot_full(impl FnOnce(Option<Vec<u8>>) + 'static);
    fn snapshot_png(impl FnOnce(Option<Vec<u8>>) + 'static);
    fn stop();
    fn stop_finding();
    fn stop_picking();
    fn take_frame() -> Option<PageFrame>;
    fn take_refused_link(&Url) -> bool;
    fn take_told() -> Option<(Vec<Item>, Option<NodeId>)>;
    fn tell(bool);
    fn thumbnail(f64, impl FnOnce(Option<Vec<u8>>) + 'static);
    fn title() -> String;
    fn toggle_inspector();
    fn translation_step(&translation::Step, impl FnOnce(String) + 'static);
    fn typing() -> bool;
    fn undo_typing() -> bool;
    fn url() -> Option<Url>;
    fn wheel(f32, f32, f32, f32, Mods);
    fn zoom() -> f64;
});

impl ExtensionView for OsrView {
    fn set_extension_gate(&self, _: Gate) {
        match *self {}
    }

    fn set_extension_menu(&self, _: ExtensionMenu) {
        match *self {}
    }

    fn add_extension_scripts(&self, _: Rc<WorldScripts>) {
        match *self {}
    }

    fn remove_extension_scripts(&self, _: &World) {
        match *self {}
    }

    fn post_extension_message(&self, _: &World, _: Option<FrameId>, _: &str) {
        match *self {}
    }

    fn run_extension_script(&self, _: &World, _: &ScriptRun, _: u64) {
        match *self {}
    }
}

pub enum ExtensionPage {}

impl ExtensionPage {
    pub fn new(_: Seat, _: ShieldLevel, _: PageSpec, _: Rc<dyn Fn(Event)>, _: Rc<dyn Fn()>) -> Option<Self> {
        None
    }
}

never!(ExtensionPage {
    fn cursor() -> Cursor;
    fn load(&Url);
    fn popup_size() -> (f32, f32);
    fn post(&str);
    fn show(bool, bool);
    fn view() -> &Rc<OsrView>;
});

/// Keeps other processes from the folder of Tarn's data under `root`, as with Chromium.
pub fn prepare(root: &Path) -> Result<PathBuf, NoStart> {
    hold_data(root)
}

pub fn subprocess() -> Option<i32> {
    None
}

pub fn start(_: &Path, _: Mode, _: bool, _: Arc<dyn Fn() + Send + Sync>) -> Result<(), NoStart> {
    Err(NoStart::Failed)
}

pub fn readiness(_: &Seat) -> Readiness {
    Readiness::Unavailable
}

pub fn has_shield(_: &Seat) -> bool {
    false
}

pub fn set_shield(_: &Seat, _: request_filter::Shield, _: cert::Exceptions) {}

pub fn set_page_script(_: &Seat, _: Option<&str>) {}

pub fn set_extension_rules(_: &Seat, _: &[String]) {}

pub fn take_blocked() -> BTreeMap<(String, String), i64> {
    BTreeMap::new()
}

pub fn clear_cert_decisions(_: &Seat) {}

pub fn clear_cache(_: &Seat) {}

pub fn cookies(_: &Seat, done: impl FnOnce(Vec<Cookie>) + 'static) {
    done(Vec::new());
}

pub fn set_cookie(_: &Seat, _: Cookie, done: impl FnOnce(bool) + 'static) {
    done(false);
}

pub fn delete_cookie(_: &Seat, _: &Cookie, done: impl FnOnce() + 'static) {
    done();
}

pub fn import_cookies(_: &Seat, _: Vec<Cookie>, _: i64, done: impl FnOnce(usize, usize) + 'static) {
    done(0, 0);
}

pub fn clear_site(_: &Seat, _: &str, _: bool, done: impl FnOnce() + 'static) {
    done();
}

pub fn forget(_: &Seat, _: bool) -> bool {
    true
}

pub fn forget_locations() {}

pub fn set_sort_downloads(_: bool) {}

pub fn pause_download(_: u64) {}

pub fn resume_download(_: u64) {}

pub fn cancel_download(_: u64) {}

pub fn close_key_inspector() -> bool {
    false
}

pub fn beat(_: Duration) -> Duration {
    Duration::MAX
}

pub fn pump() {}

pub fn shutdown() {}
