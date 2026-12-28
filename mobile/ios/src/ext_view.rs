// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::ptr::NonNull;
use std::rc::{Rc, Weak};

use block2::{DynBlock, RcBlock};
use engine::tarn_ext::{Decisions, FrameId, FrameNav, RunAt, World, WorldScripts, injections};
use engine::view_policy::Levels;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send};
use objc2_foundation::{NSError, NSObject, NSString};
use objc2_web_kit::{
    WKContentRuleList, WKContentRuleListStore, WKContentWorld, WKFrameInfo, WKNavigationAction, WKNavigationActionPolicy, WKScriptMessage,
    WKScriptMessageHandler, WKUserContentController, WKUserScript, WKUserScriptInjectionTime, WKWebpagePreferences,
};
use serde_json::{Value, json};
use shield::ShieldLevel;
use url::Url;

use crate::component::{Built, Inner};
use crate::data::{StoreKind, store_kind};
use crate::ext_scripts::{HANDLER, SETUP, TOKEN};
use crate::tarn_ext;
use crate::webkit::WebView;

thread_local! {
    static NEXT_FRAME_REQUEST: Cell<u64> = const { Cell::new(1) };
    static LISTS: RefCell<HashMap<String, Option<Retained<WKContentRuleList>>>> = RefCell::new(HashMap::new());
    static COMPILING: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
}

#[derive(Default)]
pub(crate) struct ExtView {
    worlds: Vec<Rc<WorldScripts>>,
    approved: HashMap<World, Decisions>,
    handlers: Vec<(World, Retained<ExtHandler>)>,
    frames: HashMap<(World, String), (u64, Retained<WKFrameInfo>, String)>,
    main: HashMap<World, Retained<WKFrameInfo>>,
    next_frame: u64,
    rules: Vec<(String, String)>,
    lists: Vec<Retained<WKContentRuleList>>,
    pending: HashMap<u64, Held>,
}

pub(crate) type ActionHandler = DynBlock<dyn Fn(WKNavigationActionPolicy, NonNull<WKWebpagePreferences>)>;

pub(crate) struct Held {
    handler: RcBlock<dyn Fn(WKNavigationActionPolicy, NonNull<WKWebpagePreferences>)>,
    preferences: Retained<WKWebpagePreferences>,
    url: Url,
    top: Url,
    main: bool,
}

impl ExtView {
    /// Every held navigation is cancelled when its view goes.
    pub(crate) fn cancel_pending(&mut self) {
        for (_, held) in self.pending.drain() {
            held.handler.call((WKNavigationActionPolicy::Cancel, NonNull::from(&*held.preferences)));
        }
    }
}

pub(crate) struct ExtState {
    inner: Weak<Inner>,
    world: World,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "TarnExtensionMessageHandler"]
    #[ivars = ExtState]
    pub(crate) struct ExtHandler;

    unsafe impl NSObjectProtocol for ExtHandler {}

    unsafe impl WKScriptMessageHandler for ExtHandler {
        #[unsafe(method(userContentController:didReceiveScriptMessage:))]
        fn received(&self, _controller: &WKUserContentController, message: &WKScriptMessage) {
            if let Some(inner) = self.ivars().inner.upgrade() {
                inner.ext_message(&self.ivars().world, message);
            }
        }
    }
);

impl ExtHandler {
    fn new(mtm: MainThreadMarker, inner: Weak<Inner>, world: World) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(ExtState { inner, world });
        // SAFETY: NSObject's designated initializer on a freshly allocated instance.
        unsafe { msg_send![super(this), init] }
    }
}

fn content_world(world: &World, mtm: MainThreadMarker) -> Retained<WKContentWorld> {
    // SAFETY: main thread (marker); a named world is created once per name and shared.
    unsafe { WKContentWorld::worldWithName(&NSString::from_str(world.name()), mtm) }
}

fn web_origin(frame: &WKFrameInfo) -> Option<String> {
    // SAFETY: WebKit passes a live frame on the main thread.
    let origin = unsafe { frame.securityOrigin() };
    crate::handler::security_origin(&origin).filter(|u| matches!(u.scheme(), "http" | "https")).map(|u| u.origin().ascii_serialization())
}

/// Tarn's page-world scripts (Netflix's always-visible page, the YouTube ad script) and its own of the last field for a view at `level`.
pub(crate) fn tarn_scripts(youtube: Option<&str>, last: bool, level: ShieldLevel, levels: &Levels, mtm: MainThreadMarker) -> Vec<Retained<WKUserScript>> {
    [Some(engine::page_scripts::ALWAYS_VISIBLE), youtube]
        .into_iter()
        .flatten()
        .filter_map(|source| engine::page_scripts::tarn_page_script(source.to_owned(), level, levels))
        .map(|source| page_world(&source, mtm))
        .chain((last && level != ShieldLevel::Lockdown).then(|| last_field(mtm)))
        .collect()
}

fn last_field(mtm: MainThreadMarker) -> Retained<WKUserScript> {
    // SAFETY: main-thread creation of a fresh script in the shell's isolated world, main frame only.
    unsafe {
        WKUserScript::initWithSource_injectionTime_forMainFrameOnly_inContentWorld(
            WKUserScript::alloc(mtm),
            &NSString::from_str(engine::page_scripts::LAST_FIELD),
            WKUserScriptInjectionTime::AtDocumentStart,
            true,
            &WKContentWorld::defaultClientWorld(mtm),
        )
    }
}

/// A document-start script in the page world for every frame; `source` checks the host itself.
pub(crate) fn page_world(source: &str, mtm: MainThreadMarker) -> Retained<WKUserScript> {
    // SAFETY: main-thread creation of a fresh script in the page world.
    unsafe {
        WKUserScript::initWithSource_injectionTime_forMainFrameOnly_inContentWorld(
            WKUserScript::alloc(mtm),
            &NSString::from_str(source),
            WKUserScriptInjectionTime::AtDocumentStart,
            false,
            &WKContentWorld::pageWorld(mtm),
        )
    }
}

/// Every user script of the view again: Tarn's own site styles, then each install's guarded scripts.
pub(crate) fn install_scripts(built: &Built, mtm: MainThreadMarker) {
    // SAFETY: main thread (marker); the controller belongs to this view, the scripts are copied by
    // WebKit and run only in the shell's or the install's isolated world.
    unsafe {
        built.controller.removeAllUserScripts();
        for script in tarn_scripts(built.youtube.as_deref().filter(|_| built.filtered), built.last_field, built.level, &built.levels, mtm) {
            built.controller.addUserScript(&script);
        }
        if let Some(site) = &built.site_script {
            built.controller.addUserScript(site);
        }
        for script in &built.user_script_list {
            built.controller.addUserScript(script);
        }
        for world in &built.ext.worlds {
            let content = content_world(&world.world, mtm);
            let none = Decisions::default();
            for script in injections(world, built.ext.approved.get(&world.world).unwrap_or(&none), SETUP) {
                let time =
                    if script.run_at == RunAt::DocumentStart { WKUserScriptInjectionTime::AtDocumentStart } else { WKUserScriptInjectionTime::AtDocumentEnd };
                let user = WKUserScript::initWithSource_injectionTime_forMainFrameOnly_inContentWorld(
                    WKUserScript::alloc(mtm),
                    &NSString::from_str(&script.source),
                    time,
                    !script.all_frames,
                    &content,
                );
                built.controller.addUserScript(&user);
            }
        }
    }
}

fn list_ids(rules: &[(String, String)]) -> Vec<(String, String)> {
    rules.iter().map(|(install, json)| (format!("tarn.ext.{install}.{:016x}", crate::scripts::fnv(json)), json.clone())).collect()
}

/// Compiles the rule lists of `store_id` WebKit does not have yet, counted in its load hold; its
/// views attach each once it is compiled, or go without it when it failed.
pub(crate) fn compile(store_id: &str, rules: &[(String, String)], mtm: MainThreadMarker) {
    // SAFETY: main thread (marker); the default store exists in an app container.
    let Some(store) = (unsafe { WKContentRuleListStore::defaultStore(mtm) }) else { return };
    for (id, json) in list_ids(rules) {
        if LISTS.with(|l| l.borrow().contains_key(&id)) || !COMPILING.with(|c| c.borrow_mut().insert(id.clone())) {
            continue;
        }
        let token = tarn_ext::compiling(store_id);
        let (key, owner) = (id.clone(), store_id.to_owned());
        let done = RcBlock::new(move |list: *mut WKContentRuleList, _error: *mut NSError| {
            // SAFETY: WebKit passes a valid rule list or null, retained for the duration of the call.
            let list = unsafe { Retained::retain(list) };
            COMPILING.with(|c| c.borrow_mut().remove(&key));
            LISTS.with(|l| l.borrow_mut().insert(key.clone(), list));
            tarn_ext::lists_compiled(&owner);
            tarn_ext::compiled(&owner, token);
        });
        // SAFETY: main thread; the arguments are valid and WebKit copies the block.
        unsafe {
            store.compileContentRuleListForIdentifier_encodedContentRuleList_completionHandler(
                Some(&NSString::from_str(&id)),
                Some(&NSString::from_str(&json)),
                Some(&done),
            )
        };
    }
}

impl Inner {
    pub(crate) fn extensions_allowed(&self, built: &Built) -> bool {
        matches!(store_kind(&self.profile()), StoreKind::Persistent(_)) && built.level != ShieldLevel::Lockdown
    }

    /// Brings the view's worlds, message handlers and network rules to what the shell set for its profile.
    pub fn apply_extensions(self: &Rc<Self>) {
        let profile = self.profile();
        let rules = {
            let mut built = self.built.borrow_mut();
            let Some(built) = built.as_mut() else { return };
            let on = self.extensions_allowed(built);
            let worlds = if on { tarn_ext::scripts(&profile) } else { Vec::new() };
            let same = worlds.len() == built.ext.worlds.len() && worlds.iter().zip(&built.ext.worlds).all(|(a, b)| Rc::ptr_eq(a, b));
            if !same {
                let name = NSString::from_str(HANDLER);
                let gone: Vec<_> = built.ext.handlers.extract_if(.., |(w, _)| !worlds.iter().any(|x| x.world == *w)).collect();
                for (world, _) in gone {
                    // SAFETY: main thread; the handler was added under this name for this world.
                    unsafe { built.controller.removeScriptMessageHandlerForName_contentWorld(&name, &content_world(&world, self.mtm)) };
                }
                let added: Vec<&Rc<WorldScripts>> = worlds.iter().filter(|x| !built.ext.handlers.iter().any(|(w, _)| *w == x.world)).collect();
                for world in added {
                    let handler = ExtHandler::new(self.mtm, Rc::downgrade(self), world.world.clone());
                    // SAFETY: main thread; no handler is registered under this name in this world (checked above).
                    unsafe {
                        built.controller.addScriptMessageHandler_contentWorld_name(
                            ProtocolObject::from_ref(&*handler),
                            &content_world(&world.world, self.mtm),
                            &name,
                        )
                    };
                    built.ext.handlers.push((world.world.clone(), handler));
                }
                built.ext.approved.retain(|w, _| worlds.iter().any(|x| x.world == *w));
                built.ext.worlds = worlds;
                install_scripts(built, self.mtm);
            }
            let rules = if on { tarn_ext::rules(&profile) } else { Vec::new() };
            if rules == built.ext.rules {
                return;
            }
            built.ext.rules.clone_from(&rules);
            rules
        };
        self.apply_rules(rules);
    }

    fn apply_rules(self: &Rc<Self>, rules: Vec<(String, String)>) {
        let ids = list_ids(&rules);
        if ids.iter().any(|(id, _)| !LISTS.with(|l| l.borrow().contains_key(id))) {
            return compile(&self.profile(), &rules, self.mtm);
        }
        let lists: Vec<Retained<WKContentRuleList>> = ids.iter().filter_map(|(id, _)| LISTS.with(|l| l.borrow().get(id).cloned().flatten())).collect();
        let mut built = self.built.borrow_mut();
        let Some(built) = built.as_mut().filter(|b| b.ext.rules == rules) else { return };
        // SAFETY: main thread; the lists belong to this view's controller and apply from the next load.
        unsafe {
            for old in built.ext.lists.drain(..) {
                built.controller.removeContentRuleList(&old);
            }
            for list in &lists {
                built.controller.addContentRuleList(list);
            }
        }
        built.ext.lists = lists;
    }

    /// Attaches the view's rule lists again, those compiled meanwhile included.
    pub(crate) fn reapply_rules(self: &Rc<Self>) {
        let rules = self.built.borrow().as_ref().map(|b| b.ext.rules.clone());
        if let Some(rules) = rules.filter(|r| !r.is_empty()) {
            self.apply_rules(rules);
        }
    }

    /// Holds a frame's allowed navigation while the shell's gate decides, on its own thread, which
    /// of each world's scripts may run in the document it brings. False: nothing to ask.
    pub(crate) fn defer_frame(&self, web: &WebView, action: &WKNavigationAction, preferences: &WKWebpagePreferences, handler: &ActionHandler) -> bool {
        // SAFETY: WebKit hands over a live navigation action on the main thread.
        let (main, raw) = unsafe { (action.targetFrame().is_none_or(|f| f.isMainFrame()), action.request().URL().and_then(|u| u.absoluteString())) };
        let url = raw.and_then(|s| Url::parse(&s.to_string()).ok()).filter(|u| matches!(u.scheme(), "http" | "https"));
        let top = if main { url.clone() } else { self.page_shown(web) };
        let (tab, profile) = {
            let props = self.props.borrow();
            (props.tab.clone(), props.profile.clone())
        };
        let mut guard = self.built.borrow_mut();
        let Some(built) = guard.as_mut().filter(|b| !b.ext.worlds.is_empty()) else { return false };
        let (Some(url), Some(top)) = (url, top) else {
            if main && built.ext.approved.values().any(|t| !t.is_empty()) {
                built.ext.approved.clear();
                install_scripts(built, self.mtm);
            }
            return false;
        };
        let request = NEXT_FRAME_REQUEST.with(|n| n.replace(n.get() + 1));
        let worlds: Vec<&str> = built.ext.worlds.iter().map(|w| w.world.name()).collect();
        let data = json!({ "request": request, "tab": tab, "store": profile, "worlds": worlds, "url": url.as_str(), "top": top.as_str(), "main": main });
        built.ext.pending.insert(request, Held { handler: handler.copy(), preferences: preferences.retain(), url, top, main });
        drop(guard);
        self.emit(crate::ext_scripts::FRAME, data);
        true
    }

    /// The gate's answer to a held navigation: approve exactly what it returned, then let it go on.
    pub(crate) fn frame_answer(&self, request: u64, runs: &[(String, Vec<usize>)]) -> bool {
        let held = {
            let mut built = self.built.borrow_mut();
            let Some(built) = built.as_mut() else { return false };
            let Some(held) = built.ext.pending.remove(&request) else { return false };
            let mut changed = false;
            for (name, run) in runs {
                let Some(world) = World::parse(name).filter(|w| built.ext.worlds.iter().any(|x| x.world == *w)) else { continue };
                let decisions = built.ext.approved.entry(world).or_default();
                let before = decisions.clone();
                if held.main {
                    *decisions = Decisions::default();
                }
                decisions.record(&FrameNav { url: &held.url, top: &held.top, main_frame: held.main }, run.clone());
                changed |= *decisions != before;
            }
            if changed {
                install_scripts(built, self.mtm);
            }
            held
        };
        held.handler.call((WKNavigationActionPolicy::Allow, NonNull::from(&*held.preferences)));
        true
    }

    pub(crate) fn ext_message(&self, world: &World, message: &WKScriptMessage) {
        // SAFETY: WebKit passes a live message on the main thread.
        let (body, frame) = unsafe { (message.body(), message.frameInfo()) };
        let Some(text) = body.downcast_ref::<NSString>().map(|s| s.to_string()) else { return };
        if text.len() < TOKEN || text.len() > TOKEN + tarn_ext::MAX_MESSAGE_BYTES || !text.is_char_boundary(TOKEN) {
            return;
        }
        let (token, json) = text.split_at(TOKEN);
        let Some(origin) = web_origin(&frame).filter(|_| token.bytes().all(|b| b.is_ascii_hexdigit())) else { return };
        // SAFETY: a plain getter of a live frame on the main thread.
        let main = unsafe { frame.isMainFrame() };
        let sent = (!main).then(|| origin.clone());
        let id = {
            let mut built = self.built.borrow_mut();
            let Some(ext) = built.as_mut().map(|b| &mut b.ext) else { return };
            if main {
                ext.main.insert(world.clone(), frame);
                FrameId::MAIN.0
            } else {
                match ext.frames.get_mut(&(world.clone(), token.to_owned())) {
                    Some((id, info, known)) if *known == origin => {
                        *info = frame;
                        *id
                    }
                    Some(_) => return,
                    None if json.is_empty() => {
                        ext.next_frame += 1;
                        let id = ext.next_frame;
                        ext.frames.insert((world.clone(), token.to_owned()), (id, frame, origin));
                        id
                    }
                    None => return,
                }
            }
        };
        if !json.is_empty() {
            self.emit(crate::ext_scripts::MESSAGE, json!({ "world": world.name(), "frame": id, "origin": sent, "json": json }));
        }
    }

    /// The main frame committed a new document: its frames are new.
    pub(crate) fn ext_committed(&self) {
        if let Some(built) = self.built.borrow_mut().as_mut() {
            built.ext.frames.clear();
            built.ext.main.clear();
        }
    }

    /// Evaluates the shell's `scripts` for `scripting.executeScript`, `insertCSS` or `removeCSS`
    /// in the install's content world: `scripts` in the top frame, each behind its origin check,
    /// and `subframes` in the subframes `frames` names where the world runs, each behind that
    /// document's token. The answer is `[frame, text]` for each frame, the last script's string
    /// value, `null` when a script threw.
    pub(crate) fn ext_run(self: &Rc<Self>, args: &Value) {
        let world = args.get("world").and_then(Value::as_str).and_then(World::parse);
        let list =
            |key: &str| -> Vec<String> { args.get(key).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect() };
        let (scripts, subframes) = (list("scripts"), list("subframes"));
        let only: Option<Vec<u64>> = args.get("frames").and_then(Value::as_array).map(|ids| ids.iter().filter_map(Value::as_u64).collect());
        let reached = |id: u64| only.as_ref().is_none_or(|ids| ids.contains(&id));
        let built = world.as_ref().and_then(|world| {
            let built = self.built.borrow();
            let built =
                built.as_ref().filter(|b| self.extensions_allowed(b) && b.ext.worlds.iter().any(|w| w.world == *world) && self.page_shown(&b.web).is_some())?;
            let frames: Vec<(u64, Retained<WKFrameInfo>, String)> = built
                .ext
                .frames
                .iter()
                .filter(|((w, _), (id, _, _))| w == world && reached(*id) && !subframes.is_empty())
                .map(|((_, token), (id, info, _))| (*id, info.clone(), token.clone()))
                .collect();
            Some((built.web.clone(), frames))
        });
        let (web, frames) = match built {
            Some((web, frames)) => (Some(web), frames),
            None => (None, Vec::new()),
        };
        let mut targets: Vec<(u64, Option<Retained<WKFrameInfo>>, Vec<String>)> = Vec::new();
        if web.is_some() && !scripts.is_empty() {
            targets.push((0, None, scripts));
        }
        targets.extend(frames.into_iter().map(|(id, info, token)| (id, Some(info), engine::tarn_ext::subframe_scripts(&subframes, Some(&token)))));
        let answer = {
            let (inner, request, name) = (Rc::downgrade(self), args.get("request").cloned(), world.as_ref().map(|w| w.name().to_owned()));
            engine::tarn_ext::gather(targets.len(), move |results| {
                let results: Vec<Value> = results.into_iter().map(|(frame, text)| json!([frame.0, text])).collect();
                if let Some(inner) = inner.upgrade() {
                    inner.emit(crate::ext_scripts::RUN_DONE, json!({ "world": name, "request": request, "results": results }));
                }
            })
        };
        let (Some(world), Some(web)) = (world, web) else { return };
        let content = content_world(&world, self.mtm);
        for (id, frame, scripts) in targets {
            let last = scripts.len().saturating_sub(1);
            for (ix, script) in scripts.iter().enumerate() {
                let done = (ix == last).then(|| {
                    let answer = answer.clone();
                    RcBlock::new(move |result: *mut AnyObject, error: *mut NSError| {
                        // SAFETY: WebKit passes the result or null for the duration of the call, read only as an NSString after a class check.
                        let text = unsafe { result.as_ref() }.and_then(|r| r.downcast_ref::<NSString>()).map(|s| s.to_string());
                        answer(engine::tarn_ext::FrameId(id), error.is_null().then(|| text.unwrap_or_default()));
                    })
                });
                web.evaluate(&NSString::from_str(script), frame.as_deref(), &content, done.as_deref());
            }
        }
    }

    pub(crate) fn ext_post(&self, args: &Value) {
        let Some(world) = args.get("world").and_then(Value::as_str).and_then(World::parse) else { return };
        let Some(json) = args.get("json").and_then(Value::as_str) else { return };
        let frame = args.get("frame").and_then(Value::as_u64);
        let (web, targets) = {
            let built = self.built.borrow();
            let Some(built) = built.as_ref().filter(|b| b.ext.worlds.iter().any(|w| w.world == world)) else { return };
            let subframes = built.ext.frames.iter().filter(|((w, _), _)| *w == world);
            let subframe = |((_, token), (_, info, _)): (&(World, String), &(u64, Retained<WKFrameInfo>, String))| (Some(info.clone()), Some(token.clone()));
            let targets: Vec<(Option<Retained<WKFrameInfo>>, Option<String>)> = match frame {
                None => std::iter::once((None, None)).chain(subframes.map(subframe)).collect(),
                Some(0) => vec![(None, None)],
                Some(n) => subframes.filter(|(_, (id, _, _))| *id == n).map(subframe).collect(),
            };
            (built.web.clone(), targets)
        };
        let content = content_world(&world, self.mtm);
        for (target, token) in targets {
            web.evaluate(&NSString::from_str(&engine::tarn_ext::reply(token.as_deref(), json)), target.as_deref(), &content, None);
        }
    }
}
