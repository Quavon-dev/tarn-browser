// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The web view contract for Tarn extensions (`docs/shared-core.md` §1). Every engine supplies
//! only the transport: a `__tarnExtPost(string)` function in the extension's isolated world (or
//! in the main world of its own pages) that delivers to the shell as `Event::ExtensionMessage`,
//! and `post_extension_message`, which calls `__tarnExtReceive(string)` in that world. The
//! sender's identity is where the message arrived, never its body.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::Arc;

use serde_json::Value;
use url::Url;

use crate::handover::js_string;

pub const SCHEME: &str = "tarn-extension";
pub const WORLD_PREFIX: &str = "tarn-ext-";
pub const POST: &str = "__tarnExtPost";
pub const RECEIVE: &str = "__tarnExtReceive";
pub const MAX_MESSAGE_BYTES: usize = 1 << 20;
pub const STORE_HOST: &str = "extensions.tarnbrowser.com";
pub const STORE_URL: &str = "https://extensions.tarnbrowser.com/";
pub const STORE_EVENT: &str = "storeInstall";
/// A sign-in view stopped at the extension's redirect host without loading it (`router::auth_stops`).
pub const AUTH_STOP_EVENT: &str = "authStop";
pub const THEME_STORE_HOST: &str = "themes.tarnbrowser.com";
pub const THEME_STORE_URL: &str = "https://themes.tarnbrowser.com/";
const THEME_LINK: &str = "theme:";
/// Starts the messages an engine's own setup code sends; the shim only sends JSON objects.
pub const HELLO: char = '\u{1}';
pub const DOCUMENT: &str = "__tarnExtDoc";
/// Marks the id an engine gives a subframe, below 2^53 so an extension's script holds it exactly
/// and can name the frame again.
pub const SUBFRAME: u64 = 1 << 52;
pub const DOCUMENT_LEN: usize = 32;
const SHIM: &str = include_str!("tarn_ext_shim.js");
const RUN: &str = "__tarnExtRun";
const MAX_KEY_BYTES: usize = 8 << 10;
pub(crate) const MAX_DECISIONS: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct World(String);

impl World {
    pub fn for_install(install_id: &str) -> Option<Self> {
        let valid = !install_id.is_empty() && install_id.len() <= 64 && install_id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
        valid.then(|| World(format!("{WORLD_PREFIX}{install_id}")))
    }

    pub fn parse(name: &str) -> Option<Self> {
        World::for_install(name.strip_prefix(WORLD_PREFIX)?)
    }

    pub fn name(&self) -> &str {
        &self.0
    }

    pub fn install_id(&self) -> &str {
        &self.0[WORLD_PREFIX.len()..]
    }
}

/// A frame of one view, numbered by the engine; the main frame is `MAIN`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FrameId(pub u64);

impl FrameId {
    pub const MAIN: FrameId = FrameId(0);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunAt {
    DocumentStart,
    DocumentEnd,
    DocumentIdle,
}

/// One `content_scripts` entry: its sources, injected in this order after the bootstrap.
#[derive(Clone, Debug, PartialEq)]
pub struct Script {
    pub run_at: RunAt,
    pub all_frames: bool,
    pub js: Vec<String>,
    pub css: Vec<String>,
}

/// Everything one install injects; `bootstrap` runs first in the world, at document start, in
/// every frame that gets any of `scripts`.
#[derive(Clone, Debug, PartialEq)]
pub struct WorldScripts {
    pub world: World,
    pub bootstrap: String,
    pub scripts: Vec<Script>,
}

/// A frame about to get a document. `top` is the main frame's URL (the frame's own for it).
#[derive(Clone, Copy, Debug)]
pub struct FrameNav<'a> {
    pub url: &'a Url,
    pub top: &'a Url,
    pub main_frame: bool,
}

/// Asked synchronously for every frame navigation: the indexes of the world's `scripts` that may
/// run there. An engine never injects anything this has not returned.
pub type Gate = Rc<dyn Fn(&World, &FrameNav) -> Vec<usize>>;

/// Where the user opened a page's context menu, as the engine reported it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MenuContext {
    pub page: Option<Url>,
    /// The subframe the menu opened in; `None` in the main frame.
    pub frame: Option<Url>,
    pub link: Option<Url>,
    /// The address of the image, video or audio under the pointer, and which of the three.
    pub src: Option<(Url, &'static str)>,
    /// `Some` over a selection; empty where the engine reads its text only once an entry is chosen.
    pub selection: Option<String>,
    pub editable: bool,
}

pub const MAX_MENU_SELECTION: usize = 1024;
const MEDIA: [&str; 3] = ["image", "video", "audio"];

impl MenuContext {
    /// `selection` cut to `MAX_MENU_SELECTION` characters.
    pub fn with_selection(mut self, selection: Option<&str>) -> Self {
        self.selection = selection.map(|s| s.chars().take(MAX_MENU_SELECTION).collect());
        self
    }

    /// What a choice reports: over a selection, its text left for the shell to read in the page's
    /// isolated world, which hands over no secret field's text.
    pub fn unread(&self) -> Self {
        MenuContext { selection: self.selection.as_ref().map(|_| String::new()), ..self.clone() }
    }

    pub fn to_json(&self) -> Value {
        let url = |u: &Option<Url>| -> Value { u.as_ref().map(Url::as_str).into() };
        serde_json::json!({
            "page": url(&self.page),
            "frame": url(&self.frame),
            "link": url(&self.link),
            "src": self.src.as_ref().map(|(u, _)| u.as_str()),
            "media": self.src.as_ref().map(|(_, kind)| *kind),
            "selection": self.selection,
            "editable": self.editable,
        })
    }

    /// What a client's view reported with `to_json`; an address that does not parse is left out.
    pub fn from_json(v: &Value) -> Self {
        let url = |k: &str| v.get(k).and_then(Value::as_str).and_then(|s| Url::parse(s).ok());
        let media = v.get("media").and_then(Value::as_str).and_then(|m| MEDIA.into_iter().find(|k| *k == m));
        MenuContext {
            page: url("page"),
            frame: url("frame"),
            link: url("link"),
            src: url("src").zip(media),
            selection: None,
            editable: v.get("editable").and_then(Value::as_bool).unwrap_or(false),
        }
        .with_selection(v.get("selection").and_then(Value::as_str))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuKind {
    Normal,
    Checkbox,
    Radio,
    Separator,
}

/// One entry an install adds to the menu, below its parent at `depth`.
#[derive(Clone, Debug, PartialEq)]
pub struct MenuEntry {
    pub id: String,
    pub title: String,
    pub kind: MenuKind,
    pub checked: bool,
    pub enabled: bool,
    pub depth: usize,
}

/// One install's entries in a page's context menu: its id, its name and the entries in order,
/// each child after its parent. Engines show each install's entries in a submenu named after it,
/// after their own entries.
pub type MenuGroup = (String, String, Vec<MenuEntry>);

/// Asked synchronously as a page's context menu opens: what the installs add there.
pub type ExtensionMenu = Rc<dyn Fn(&MenuContext) -> Vec<MenuGroup>>;

/// Every entry for the page at an address, as `PageMenu::to_json` of the core writes them.
pub type PageEntries = Rc<dyn Fn(&Url) -> Value>;

/// Whether entry `at` of `entries` holds the entries after it: a submenu rather than a choice.
pub fn has_children(entries: &[MenuEntry], at: usize) -> bool {
    entries.get(at + 1).is_some_and(|next| entries.get(at).is_some_and(|e| next.depth > e.depth))
}

/// The indexes of the entries right below entry `parent`, or of the top entries.
pub fn menu_children(entries: &[MenuEntry], parent: Option<usize>) -> Vec<usize> {
    let (start, depth) = parent.map_or((0, 0), |p| (p + 1, entries.get(p).map_or(0, |e| e.depth + 1)));
    let below = entries.iter().enumerate().skip(start).take_while(|(_, e)| e.depth >= depth);
    below.filter(|(_, e)| e.depth == depth).map(|(at, _)| at).collect()
}

/// The groups' entries in order, as `(install id, entry id)`: what a native item's index names.
pub fn menu_choices(groups: &[MenuGroup]) -> Vec<(String, String)> {
    groups.iter().flat_map(|(install, _, entries)| entries.iter().map(move |e| (install.clone(), e.id.clone()))).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PageKind {
    Background,
    Popup,
    Options,
    SidePanel,
    /// A hidden document `chrome.offscreen` created, served and isolated like the background page.
    Offscreen,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resource {
    pub status: u16,
    pub mime: &'static str,
    pub csp: Option<&'static str>,
    pub body: Vec<u8>,
}

/// The profile's `tarn-extension://` handler; engines may call it off the main thread.
pub type Resources = Arc<dyn Fn(&Url) -> Resource + Send + Sync>;

/// What an extension page view (`PageKind`) is made with: the install's world and origin, the
/// bootstrap for its main world (`bootstrap(true)`) and the profile's handler, which the view
/// limits to `origin`.
#[derive(Clone)]
pub struct PageSpec {
    pub world: World,
    pub origin: String,
    pub bootstrap: String,
    pub resources: Resources,
    pub inspectable: bool,
    /// The page's content rules in place of the profile's built-in list, while it may reach
    /// servers the user granted it; `None` keeps the built-in list.
    pub rules: Option<String>,
    /// What the page may read across origins, as match patterns without a port.
    pub cors: Vec<String>,
}

/// What every web view implements for Tarn extensions, beside `Event::ExtensionMessage`.
pub trait ExtensionView {
    fn set_extension_gate(&self, gate: Gate);
    /// The view's page context menu adds what `menu` lists; a choice is `Event::ExtensionMenu`.
    fn set_extension_menu(&self, menu: ExtensionMenu);
    /// As `set_extension_menu` for a view that cannot ask as its menu opens: what every
    /// entry of the page is made from.
    fn set_page_menu(&self, _: PageEntries) {}
    fn add_extension_scripts(&self, scripts: Rc<WorldScripts>);
    fn remove_extension_scripts(&self, world: &World);
    /// `None`: every frame of the view where the world runs.
    fn post_extension_message(&self, world: &World, frame: Option<FrameId>, json: &str);
    /// Runs `run` now in the frames it names: the top frame with `run_scripts`, a subframe where
    /// the install's world runs with `subframe_scripts`. A view with a gate answers every call once
    /// with `Event::ExtensionScriptDone` for `request`, also when it has no page.
    fn run_extension_script(&self, world: &World, run: &ScriptRun, request: u64);
}

/// What `scripting.executeScript` runs in a tab: `sources` in order, in the install's world. In the
/// top frame each runs only while it shows `origin`, and `bootstrap` runs first where the world
/// has no shim yet. Never the page's own world, where a script's function declarations would take
/// effect before its check.
#[derive(Clone, Debug, PartialEq)]
pub struct ScriptRun {
    pub origin: String,
    pub bootstrap: Option<String>,
    pub sources: Vec<String>,
    pub frames: RunFrames,
}

/// The frames of a tab a run reaches: its top frame, every frame, or the frames named. A subframe
/// is reached only where the install's world already runs, which the gate allows only for a frame
/// whose own host the install holds a grant for and that is not at Lockdown (S42).
#[derive(Clone, Debug, PartialEq)]
pub enum RunFrames {
    Top,
    All,
    Only(Vec<FrameId>),
}

impl RunFrames {
    pub fn reaches(&self, frame: FrameId) -> bool {
        match self {
            RunFrames::Top => frame == FrameId::MAIN,
            RunFrames::All => true,
            RunFrames::Only(ids) => ids.contains(&frame),
        }
    }

    pub fn reaches_subframes(&self) -> bool {
        match self {
            RunFrames::Top => false,
            RunFrames::All => true,
            RunFrames::Only(ids) => ids.iter().any(|f| *f != FrameId::MAIN),
        }
    }
}

/// The scripts an engine evaluates for `run`, in order, with its `setup` (as for
/// `gate_injection`). The last one's completion value is the answer: its text when it is a
/// string, empty otherwise, `None` when it threw.
pub fn run_scripts(run: &ScriptRun, setup: &str) -> Vec<String> {
    let origin = js_string(&run.origin);
    let guard = format!("if (location.origin !== {origin}) throw 'Tarn: the page changed.';");
    let boot = run.bootstrap.as_ref().map(|bootstrap| {
        format!(
            "(() => {{ if (location.origin !== {origin} || Object.prototype.hasOwnProperty.call(globalThis, '{RECEIVE}')) return;\n{setup}\n{bootstrap}}})();"
        )
    });
    boot.into_iter().chain(run.sources.iter().map(|s| prefixed(&guard, s))).collect()
}

/// The scripts an engine evaluates for a run's `sources` in a subframe, in order: each runs only while the
/// install's world has its shim there, and with `doc` only while the frame shows the document that
/// drew it (`DOCUMENT`). No bootstrap, so a subframe the gate kept the world out of runs nothing.
pub fn subframe_scripts(sources: &[String], doc: Option<&str>) -> Vec<String> {
    let document = doc.map(|d| format!("globalThis.{DOCUMENT} !== {} || ", js_string(d))).unwrap_or_default();
    let guard = format!("if ({document}!Object.prototype.hasOwnProperty.call(globalThis, '{RECEIVE}')) throw 'Tarn: the page changed.';");
    sources.iter().map(|s| prefixed(&guard, s)).collect()
}

/// Answers a run reaching `frames` frames once every one of them has: the returned function takes
/// each frame's answer, and `done` gets them all, at once when `frames` is 0.
pub fn gather(frames: usize, done: impl FnOnce(Vec<(FrameId, Option<String>)>) + 'static) -> Rc<dyn Fn(FrameId, Option<String>)> {
    if frames == 0 {
        done(Vec::new());
        return Rc::new(|_, _| {});
    }
    let state = Rc::new(RefCell::new((frames, Vec::new(), Some(done))));
    Rc::new(move |frame: FrameId, result: Option<String>| {
        let finished = {
            let mut state = state.borrow_mut();
            state.1.push((frame, result));
            state.0 = state.0.saturating_sub(1);
            if state.0 == 0 { state.2.take().map(|done| (done, std::mem::take(&mut state.1))) } else { None }
        };
        if let Some((done, results)) = finished {
            done(results);
        }
    })
}

/// Whether an extension page view of `origin` may load `url` into a frame: its own origin, or a
/// blank subframe; never a web document.
pub fn page_loads(url: &Url, origin: &str, main_frame: bool) -> bool {
    (url.scheme() == SCHEME && url.host_str() == Some(origin)) || (!main_frame && url.scheme() == "about")
}

/// Whether a link, `tabs.create` or `tabs.update` of an extension opens as a tab: a web page `nav_policy` allows,
/// never a private-network address (S10).
pub fn opens_as_tab(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https")
        && crate::nav_policy::decide(url, crate::nav_policy::Source::Link) == crate::nav_policy::Decision::Allow
        && !shield::rules::is_local(url, true)
}

/// Whether a download the shell started may follow a redirect to `url`, whose site is at `level`:
/// only to an address it could have started at itself, over https where its level asks for it,
/// never to a site at Lockdown.
pub fn download_redirect_allowed(url: &Url, https_only: bool, level: Option<shield::ShieldLevel>) -> bool {
    opens_as_tab(url)
        && level.is_some_and(|l| l != shield::ShieldLevel::Lockdown)
        && !((https_only || level.is_some_and(|l| l.policy().https_only)) && url.scheme() == "http")
}

/// Whether a download the shell started may follow a redirect to `url`, whose site the shell
/// judged `site`: as `download_redirect_allowed`, and never to a host on a switched-on domain set
/// or the malware list.
pub fn download_hop_allowed(url: &Url, https_only: bool, site: crate::nav_policy::Site) -> bool {
    download_redirect_allowed(url, https_only, Some(site.level)) && site.blocked.is_none() && !site.malware
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StoreLink {
    Extension(String),
    Theme(String),
}

impl StoreLink {
    pub fn parse(payload: &str) -> Option<StoreLink> {
        let link = match payload.strip_prefix(THEME_LINK) {
            Some(id) => StoreLink::Theme(id.to_owned()),
            None => StoreLink::Extension(payload.to_owned()),
        };
        shield::catalog::valid_id(link.id()).then_some(link)
    }

    pub fn id(&self) -> &str {
        match self {
            StoreLink::Extension(id) | StoreLink::Theme(id) => id,
        }
    }
}

/// The `STORE_EVENT` payload for a user's click on a store's `/install/<id>` address: the id,
/// prefixed for the theme store (`StoreLink::parse` reads it back).
pub fn store_install(url: &Url) -> Option<String> {
    if url.scheme() != "https" || url.port().is_some() || !url.username().is_empty() || url.password().is_some() {
        return None;
    }
    let prefix = match url.host_str()? {
        STORE_HOST => "",
        THEME_STORE_HOST => THEME_LINK,
        _ => return None,
    };
    let id = url.path().strip_prefix("/install/")?;
    let id = id.strip_suffix('/').unwrap_or(id);
    shield::catalog::valid_id(id).then(|| format!("{prefix}{id}"))
}

/// The shim that defines `chrome.*` and `browser.*` from `config`, made by the core.
pub fn bootstrap(config: &Value) -> String {
    format!("{SHIM}({config});\n")
}

/// What a document of `frame` looks up in the world's decisions, as its script computes it: a
/// subframe's key holds its top page's origin, because the gate's answer depends on it.
pub fn frame_key(frame: &FrameNav) -> Option<String> {
    let mut url = frame.url.clone();
    url.set_fragment(None);
    let key = if frame.main_frame {
        format!("m {}", url.as_str())
    } else {
        let top = frame.top.origin();
        if !top.is_tuple() {
            return None;
        }
        format!("s {} {}", top.ascii_serialization(), url.as_str())
    };
    (key.len() <= MAX_KEY_BYTES).then_some(key)
}

/// The gate's latest answers for one world, by frame key. An engine asks the gate as a frame
/// navigates and carries the answers into the world's scripts before the document starts; a
/// document whose key is missing runs nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Decisions(VecDeque<(String, Vec<usize>)>);

impl Decisions {
    /// Records the gate's answer for `frame`; true when the world's scripts must be replaced.
    pub fn record(&mut self, frame: &FrameNav, run: Vec<usize>) -> bool {
        let Some(key) = frame_key(frame) else { return false };
        match (self.0.iter().position(|(k, _)| *k == key), run.is_empty()) {
            (Some(at), _) if self.0[at].1 == run => false,
            (Some(at), true) => {
                self.0.remove(at);
                true
            }
            (Some(at), false) => {
                self.0[at].1 = run;
                true
            }
            (None, true) => false,
            (None, false) => {
                if self.0.len() >= MAX_DECISIONS {
                    self.0.pop_front();
                }
                self.0.push_back((key, run));
                true
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// One script an engine registers in the world.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Injection {
    pub source: String,
    pub run_at: RunAt,
    pub all_frames: bool,
}

/// The world's scripts in the order an engine registers them: the gate, then each content script
/// file.
pub fn injections(scripts: &WorldScripts, decisions: &Decisions, setup: &str) -> Vec<Injection> {
    let mut out = vec![gate_injection(scripts, decisions, setup)];
    out.extend(content_injections(scripts));
    out
}

/// The gate, at document start in every frame: it looks the document up in `decisions`, runs the
/// engine's `setup` (it must define `POST`, or `return` to run nothing), the bootstrap and the
/// style sheets.
pub fn gate_injection(scripts: &WorldScripts, decisions: &Decisions, setup: &str) -> Injection {
    let runs: Vec<(&str, &[usize])> = decisions.0.iter().map(|(k, run)| (k.as_str(), run.as_slice())).collect();
    let css: Vec<&[String]> = scripts.scripts.iter().map(|s| s.css.as_slice()).collect();
    let gate = format!(
        "(() => {{\n\
         const prefix = window === window.top ? 'm ' : 's ' + Array.prototype.at.call(location.ancestorOrigins || [], -1) + ' ';\n\
         const run = new Map({runs}).get(prefix + location.href.split('#')[0]);\n\
         if (!run) return;\n\
         {setup}\n\
         Object.defineProperty(globalThis, '{RUN}', {{ value: Object.freeze(run) }});\n\
         {bootstrap}\
         const css = {css};\n\
         const style = () => {{ for (const i of run) for (const text of css[i] || []) {{ const s = document.createElement('style'); s.textContent = text; (document.head || document.documentElement).append(s); }} }};\n\
         if (document.documentElement) style(); else new MutationObserver((_, o) => {{ if (document.documentElement) {{ o.disconnect(); style(); }} }}).observe(document, {{ childList: true }});\n\
         }})();\n",
        runs = serde_json::to_string(&runs).unwrap_or_else(|_| "[]".into()),
        bootstrap = scripts.bootstrap,
        css = serde_json::to_string(&css).unwrap_or_else(|_| "[]".into()),
    );
    Injection { source: gate, run_at: RunAt::DocumentStart, all_frames: true }
}

/// Each content script file, which runs only where the gate let its entry through.
pub fn content_injections(scripts: &WorldScripts) -> Vec<Injection> {
    scripts
        .scripts
        .iter()
        .enumerate()
        .flat_map(|(ix, script)| script.js.iter().map(move |js| Injection { source: guarded(ix, js), run_at: script.run_at, all_frames: script.all_frames }))
        .collect()
}

/// `source` with a first statement that ends the script unless the gate let entry `ix` run. A
/// script that throws runs nothing after the throw; its file keeps its own top level, so it shares
/// globals with the entry's other files as in Chrome. A leading `'use strict'` stays a directive.
fn guarded(ix: usize, source: &str) -> String {
    prefixed(&format!("if (!(globalThis.{RUN} || []).includes({ix})) throw 'Tarn: not granted here.';"), source)
}

fn prefixed(guard: &str, source: &str) -> String {
    let start = skip_comments(source);
    let rest = &source[start..];
    match ["'use strict'", "\"use strict\""].iter().find(|d| rest.starts_with(**d)) {
        Some(directive) => {
            let end = start + directive.len();
            let end = if source[end..].starts_with(';') { end + 1 } else { end };
            let separator = if source[..end].ends_with(';') { "" } else { ";" };
            format!("{}{separator}{guard}{}", &source[..end], &source[end..])
        }
        None => format!("{guard}{source}"),
    }
}

fn skip_comments(source: &str) -> usize {
    let mut at = 0;
    loop {
        let rest = &source[at..];
        let trimmed = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
        at += rest.len() - trimmed.len();
        if let Some(line) = trimmed.strip_prefix("//") {
            at += 2 + line.find(['\n', '\r', '\u{2028}', '\u{2029}']).unwrap_or(line.len());
        } else if let Some(block) = trimmed.strip_prefix("/*") {
            match block.find("*/") {
                Some(end) => at += 2 + end + 2,
                None => return 0,
            }
        } else {
            return at;
        }
    }
}

pub fn split_document(text: &str) -> Option<(&str, &str)> {
    let doc = text.get(..DOCUMENT_LEN).filter(|d| d.bytes().all(|b| b.is_ascii_hexdigit()))?;
    Some((doc, &text[DOCUMENT_LEN..]))
}

pub fn reply(doc: Option<&str>, json: &str) -> String {
    let only = doc.map(|d| format!("if (globalThis.{DOCUMENT} === {}) ", js_string(d))).unwrap_or_default();
    format!("{only}{}", receive(json))
}

/// Calls the receiver the shim defined (read-only) with `json`, never a function a script declared
/// under its name, which exists before the script's first statement runs.
pub fn receive(json: &str) -> String {
    format!(
        "(d => {{ if (d && d.writable === false && typeof d.value === 'function') d.value({}); }})(Object.getOwnPropertyDescriptor(globalThis, '{RECEIVE}'));",
        js_string(json)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_menu_context_crosses_threads_as_json_and_keeps_only_what_parses() {
        let url = |s: &str| Url::parse(s).ok();
        let ctx = MenuContext {
            page: url("https://a.test/p"),
            frame: url("https://b.test/f"),
            link: url("https://a.test/l"),
            src: url("https://a.test/v.mp4").map(|u| (u, "video")),
            selection: None,
            editable: true,
        }
        .with_selection(Some(&"s".repeat(MAX_MENU_SELECTION + 5)));
        assert_eq!(ctx.selection.as_ref().map(|s| s.chars().count()), Some(MAX_MENU_SELECTION));
        assert_eq!(MenuContext::from_json(&ctx.to_json()), ctx);
        let odd = MenuContext::from_json(&serde_json::json!({"page": "nowhere", "src": "https://a.test/i.png", "media": "font", "editable": "yes"}));
        assert_eq!(odd, MenuContext::default());
    }

    #[test]
    fn menu_entries_hold_the_deeper_ones_after_them_and_are_named_by_index() {
        let entry = |id: &str, depth| MenuEntry { id: id.into(), title: id.into(), kind: MenuKind::Normal, checked: false, enabled: true, depth };
        let entries = vec![entry("a", 0), entry("b", 1), entry("c", 0)];
        assert_eq!((0..4).map(|at| has_children(&entries, at)).collect::<Vec<_>>(), [true, false, false, false]);
        assert_eq!((menu_children(&entries, None), menu_children(&entries, Some(0)), menu_children(&entries, Some(1))), (vec![0, 2], vec![1], vec![]));
        let groups = vec![("x".to_owned(), "X".to_owned(), entries), ("y".to_owned(), "Y".to_owned(), vec![entry("a", 0)])];
        assert_eq!(menu_choices(&groups)[3], ("y".to_owned(), "a".to_owned()));
    }

    #[test]
    fn a_download_redirect_never_reaches_lockdown_or_the_private_network() {
        use shield::ShieldLevel::{Lockdown, Standard};
        let page = Url::parse("https://files.example/a.zip").unwrap();
        assert!(download_redirect_allowed(&page, false, Some(Standard)));
        assert!(!download_redirect_allowed(&page, false, None), "a download whose site level is unknown");
        assert!(!download_redirect_allowed(&page, false, Some(Lockdown)), "a site at Lockdown");
        assert!(!download_redirect_allowed(&Url::parse("http://127.0.0.1/a").unwrap(), false, Some(Standard)), "the private network");
        assert!(!download_redirect_allowed(&Url::parse("http://files.example/a").unwrap(), true, Some(Standard)), "http when https is asked for");
    }

    #[test]
    fn a_download_hop_never_reaches_a_listed_host() {
        use crate::nav_policy::Site;
        let page = Url::parse("https://files.example/a.zip").unwrap();
        let site = Site::new(shield::ShieldLevel::Standard);
        assert!(download_hop_allowed(&page, false, site));
        assert!(!download_hop_allowed(&page, false, Site { blocked: Some(shield::Category::Trackers), ..site }), "a host on a domain set");
        assert!(!download_hop_allowed(&page, false, Site { malware: true, ..site }), "the malware list, also when the user let the site through");
        assert!(!download_hop_allowed(&page, false, Site::new(shield::ShieldLevel::Lockdown)));
        assert!(!download_hop_allowed(&Url::parse("http://127.0.0.1/a").unwrap(), false, site));
    }

    #[test]
    fn the_theme_store_install_address_names_a_theme() {
        let link = |s: &str| store_install(&Url::parse(s).unwrap()).and_then(|p| StoreLink::parse(&p));
        assert_eq!(link("https://themes.tarnbrowser.com/install/graphite/"), Some(StoreLink::Theme("graphite".into())));
        assert_eq!(link("https://extensions.tarnbrowser.com/install/graphite"), Some(StoreLink::Extension("graphite".into())));
        for refused in [
            "http://themes.tarnbrowser.com/install/graphite",
            "https://evil.themes.tarnbrowser.com/install/graphite",
            "https://themes.tarnbrowser.com:8443/install/graphite",
            "https://user@themes.tarnbrowser.com/install/graphite",
            "https://themes.tarnbrowser.com/theme/graphite/",
            "https://themes.tarnbrowser.com/install/Graphite",
        ] {
            assert_eq!(link(refused), None, "{refused}");
        }
        assert_eq!(StoreLink::parse("theme:"), None);
        assert_eq!(StoreLink::parse("theme:a:b"), None);
    }

    #[test]
    fn only_the_store_install_address_names_a_catalog_id() {
        let id = |s: &str| store_install(&Url::parse(s).unwrap());
        assert_eq!(id("https://extensions.tarnbrowser.com/install/ublock-lite"), Some("ublock-lite".into()));
        assert_eq!(id("https://extensions.tarnbrowser.com/install/ublock-lite/"), Some("ublock-lite".into()));
        assert_eq!(id("https://EXTENSIONS.tarnbrowser.com/install/a1?x=1#y"), Some("a1".into()));
        assert_eq!(id("https://extensions.tarnbrowser.com:443/install/a1"), Some("a1".into()));
        assert_eq!(id(&format!("https://extensions.tarnbrowser.com/install/{}", "a".repeat(64))), Some("a".repeat(64)));
        for refused in [
            "http://extensions.tarnbrowser.com/install/a1",
            "https://extensions.tarnbrowser.com./install/a1",
            "https://evil.extensions.tarnbrowser.com/install/a1",
            "https://tarnbrowser.com/install/a1",
            "https://extensions.tarnbrowser.com.evil.test/install/a1",
            "https://extensions.tarnbrowser.com:8443/install/a1",
            "https://user@extensions.tarnbrowser.com/install/a1",
            "https://:pw@extensions.tarnbrowser.com/install/a1",
            "https://extensions.tarnbrowser.com/",
            "https://extensions.tarnbrowser.com/install/",
            "https://extensions.tarnbrowser.com/install//",
            "https://extensions.tarnbrowser.com/install",
            "https://extensions.tarnbrowser.com/extension/a1",
            "https://extensions.tarnbrowser.com/install/a1/b",
            "https://extensions.tarnbrowser.com/install/a1//",
            "https://extensions.tarnbrowser.com/install/A1",
            "https://extensions.tarnbrowser.com/install/a_1",
            "https://extensions.tarnbrowser.com/install/a%2D1",
            "https://extensions.tarnbrowser.com/x/install/a1",
            "tarn-extension://extensions.tarnbrowser.com/install/a1",
        ] {
            assert_eq!(id(refused), None, "{refused}");
        }
        assert_eq!(id(&format!("https://extensions.tarnbrowser.com/install/{}", "a".repeat(65))), None);
    }

    #[test]
    fn worlds_name_one_install() {
        let world = World::for_install("0123abcd").unwrap();
        assert_eq!(world.name(), "tarn-ext-0123abcd");
        assert_eq!(world.install_id(), "0123abcd");
        assert_eq!(World::parse("tarn-ext-0123abcd"), Some(world));
        for bad in ["", "A1", "a/b", "a-b", "ab\n"] {
            assert!(World::for_install(bad).is_none(), "{bad:?}");
        }
        assert!(World::parse("other-0123").is_none());
    }

    fn scripts() -> WorldScripts {
        WorldScripts {
            world: World::for_install("ab12").unwrap(),
            bootstrap: "BOOT;\n".into(),
            scripts: vec![
                Script {
                    run_at: RunAt::DocumentStart,
                    all_frames: false,
                    js: vec!["'use strict';\nlet a = 1;".into(), "// c\nwindow.b = 2;".into()],
                    css: vec!["p{}".into()],
                },
                Script { run_at: RunAt::DocumentIdle, all_frames: true, js: vec!["/* x */ \"use strict\"\nwindow.c = 3;".into()], css: vec![] },
            ],
        }
    }

    #[test]
    fn decisions_follow_the_gate_and_stay_bounded() {
        let (url, top) = (Url::parse("https://a.test/p?q#frag").unwrap(), Url::parse("https://a.test/").unwrap());
        let main = FrameNav { url: &url, top: &top, main_frame: true };
        let mut d = Decisions::default();
        assert!(!d.record(&main, vec![]));
        assert!(d.record(&main, vec![0]));
        assert!(!d.record(&main, vec![0]));
        assert_eq!(frame_key(&main).as_deref(), Some("m https://a.test/p?q"));
        assert!(d.record(&FrameNav { main_frame: false, ..main }, vec![1]));
        let other = Url::parse("https://b.test:8443/x").unwrap();
        assert_eq!(frame_key(&FrameNav { url: &url, top: &other, main_frame: false }).as_deref(), Some("s https://b.test:8443 https://a.test/p?q"));
        let opaque = Url::parse("data:text/html,x").unwrap();
        assert!(!d.record(&FrameNav { url: &url, top: &opaque, main_frame: false }, vec![0]), "no key under an opaque top");
        assert!(d.record(&main, vec![]));
        assert_eq!(d.0.len(), 1);
        for n in 0..100 {
            let u = Url::parse(&format!("https://a.test/{n}")).unwrap();
            d.record(&FrameNav { url: &u, top: &top, main_frame: true }, vec![0]);
        }
        assert_eq!(d.0.len(), MAX_DECISIONS);
        let long = Url::parse(&format!("https://a.test/{}", "x".repeat(MAX_KEY_BYTES))).unwrap();
        assert!(!d.record(&FrameNav { url: &long, top: &top, main_frame: true }, vec![0]));
    }

    #[test]
    fn a_reply_names_the_document_it_is_for_and_a_message_its_sender() {
        let doc = "0123456789abcdef0123456789ABCDEF";
        assert_eq!(split_document(&format!("{doc}{{}}")), Some((doc, "{}")));
        assert_eq!(split_document(doc), Some((doc, "")));
        assert_eq!(split_document("0123456789abcdef0123456789abcdeg{}"), None, "not hex");
        assert_eq!(split_document("0123"), None, "too short");
        assert_eq!(split_document("0123456789abcdef0123456789abcd\u{e9}{}"), None, "not on a character boundary");
        assert_eq!(reply(None, "{}"), receive("{}"));
        assert!(
            receive("{}").contains("d.writable === false") && receive("{}").ends_with("(Object.getOwnPropertyDescriptor(globalThis, '__tarnExtReceive'));")
        );
        assert_eq!(reply(Some("ab"), "{\"a\":\"</script>\"}"), format!("if (globalThis.{DOCUMENT} === \"ab\") {}", receive("{\"a\":\"</script>\"}")));
    }

    #[test]
    fn content_scripts_run_only_behind_the_gate() {
        let url = Url::parse("https://a.test/").unwrap();
        let mut d = Decisions::default();
        d.record(&FrameNav { url: &url, top: &url, main_frame: true }, vec![0, 1]);
        let out = injections(&scripts(), &d, "SETUP;");
        assert_eq!(out.len(), 4);
        let gate = &out[0];
        assert_eq!((gate.run_at, gate.all_frames), (RunAt::DocumentStart, true));
        assert!(gate.source.contains(r#"new Map([["m https://a.test/",[0,1]]])"#));
        let (setup, boot, run) = (gate.source.find("SETUP;").unwrap(), gate.source.find("BOOT;").unwrap(), gate.source.find("if (!run) return;").unwrap());
        assert!(run < setup && setup < boot);
        assert!(gate.source.contains(r#"const css = [["p{}"],[]]"#));
        assert_eq!(out[1].source, "'use strict';if (!(globalThis.__tarnExtRun || []).includes(0)) throw 'Tarn: not granted here.';\nlet a = 1;");
        assert!(out[2].source.starts_with("if (!(globalThis.__tarnExtRun || []).includes(0)) throw") && out[2].source.ends_with("// c\nwindow.b = 2;"));
        assert!(out[3].source.starts_with("/* x */ \"use strict\";if (!(globalThis.__tarnExtRun || []).includes(1)) throw"));
        assert_eq!((out[3].run_at, out[3].all_frames), (RunAt::DocumentIdle, true));
        assert_eq!((out[1].run_at, out[1].all_frames), (RunAt::DocumentStart, false));
        assert!(injections(&scripts(), &Decisions::default(), "").first().unwrap().source.contains("new Map([])"));
        assert_eq!(skip_comments("/* open"), 0);
        assert!(
            guarded(0, "\u{feff}'use strict';f();").starts_with("\u{feff}'use strict';if (!(globalThis.__tarnExtRun"),
            "a BOM is space before the directive"
        );
        for end in ['\r', '\u{2028}', '\u{2029}'] {
            let source = format!("// x{end}f();\n'use strict';g();");
            assert!(guarded(0, &source).starts_with("if (!(globalThis.__tarnExtRun"), "a line comment ends at {end:?}, so the guard comes first");
        }
    }

    #[test]
    fn a_script_run_holds_to_its_origin_and_boots_only_the_isolated_world() {
        let run = ScriptRun {
            origin: "https://a.test".into(),
            bootstrap: Some("BOOT;".into()),
            sources: vec!["'use strict';\nf();".into(), "g()".into()],
            frames: RunFrames::Top,
        };
        let out = run_scripts(&run, "SETUP;");
        assert_eq!(out.len(), 3);
        assert!(out[0].contains(r#"location.origin !== "https://a.test" || Object.prototype.hasOwnProperty.call(globalThis, '__tarnExtReceive')) return;"#));
        assert!(out[0].find("SETUP;").unwrap() < out[0].find("BOOT;").unwrap());
        assert_eq!(out[1], "'use strict';if (location.origin !== \"https://a.test\") throw 'Tarn: the page changed.';\nf();");
        assert!(out[2].starts_with("if (location.origin !== \"https://a.test\") throw") && out[2].ends_with("g()"));
        assert_eq!(run_scripts(&ScriptRun { bootstrap: None, ..run.clone() }, "SETUP;").len(), 2);
        let odd = run_scripts(&ScriptRun { origin: "\"x</script>".into(), ..run }, "");
        assert!(odd.iter().all(|s| !s.contains("\"x</script>\"")), "the origin stays a string");
    }

    #[test]
    fn a_run_answers_once_every_frame_has() {
        type Answers = Vec<(FrameId, Option<String>)>;
        let got: Rc<RefCell<Vec<Answers>>> = Rc::default();
        let into = |got: &Rc<RefCell<Vec<_>>>| {
            let got = got.clone();
            move |r| got.borrow_mut().push(r)
        };
        gather(0, into(&got));
        assert_eq!(got.borrow_mut().pop(), Some(Vec::new()), "a run that reached no frame answers at once");
        let answer = gather(2, into(&got));
        answer(FrameId(3), None);
        assert!(got.borrow().is_empty());
        answer(FrameId::MAIN, Some("a".into()));
        answer(FrameId(4), Some("late".into()));
        assert_eq!(*got.borrow(), vec![vec![(FrameId(3), None), (FrameId::MAIN, Some("a".into()))]], "once");
    }

    #[test]
    fn a_subframe_run_needs_the_world_and_its_document_and_never_boots() {
        let run =
            ScriptRun { origin: "https://a.test".into(), bootstrap: Some("BOOT;".into()), sources: vec!["'use strict';\nf();".into()], frames: RunFrames::All };
        let shim = "if (!Object.prototype.hasOwnProperty.call(globalThis, '__tarnExtReceive')) throw 'Tarn: the page changed.';";
        assert_eq!(subframe_scripts(&run.sources, None), vec![format!("'use strict';{shim}\nf();")]);
        let doc = subframe_scripts(&run.sources, Some("d\"1"));
        let guard = "if (globalThis.__tarnExtDoc !== \"d\\\"1\" || !Object.prototype.hasOwnProperty.call(globalThis, '__tarnExtReceive')) throw";
        assert_eq!(doc, vec![format!("'use strict';{guard} 'Tarn: the page changed.';\nf();")]);
        assert!(!doc[0].contains("BOOT;") && !doc[0].contains("location.origin"));
        assert!(RunFrames::Top.reaches(FrameId::MAIN) && !RunFrames::Top.reaches(FrameId(7)) && !RunFrames::Top.reaches_subframes());
        let only = RunFrames::Only(vec![FrameId(7)]);
        assert!(only.reaches(FrameId(7)) && !only.reaches(FrameId::MAIN) && only.reaches_subframes());
        assert!(!RunFrames::Only(vec![FrameId::MAIN]).reaches_subframes() && RunFrames::All.reaches(FrameId(9)));
    }

    #[test]
    fn extension_pages_load_only_their_own_origin_and_blank_frames() {
        let origin = "0123456789abcdef0123456789abcdef";
        let load = |url: &str, main| page_loads(&Url::parse(url).unwrap(), origin, main);
        assert!(load(&format!("tarn-extension://{origin}/popup.html"), true));
        assert!(load(&format!("tarn-extension://{origin}/frame.html"), false));
        assert!(load("about:blank", false) && load("about:srcdoc", false));
        assert!(!load("about:blank", true));
        assert!(!load("https://example.com/", false) && !load("http://example.com/", true));
        assert!(!load("tarn-extension://ffffffffffffffffffffffffffffffff/x.html", false));
    }

    #[test]
    fn the_bootstrap_calls_the_shim_with_its_config() {
        let script = bootstrap(&serde_json::json!({"id": "x"}));
        assert!(script.starts_with("(function (config)"));
        assert!(script.ends_with("({\"id\":\"x\"});\n"));
        assert!(script.contains(POST) && script.contains(RECEIVE));
        assert!(!script.contains("eval(") && !script.contains("new Function"));
    }
}
