// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ptr::NonNull;
use std::rc::Rc;
use std::time::Instant;

use block2::RcBlock;
use engine::nav_policy::{self, Decision, GateAction, LevelAction, Next, PopupRule, Source, UserLoad};
use engine::view_policy::{self, Levels};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, NSObjectProtocol, ProtocolObject};
use objc2::{MainThreadMarker, MainThreadOnly, msg_send, sel};
use objc2_foundation::{
    NSError, NSInteger, NSKeyValueObservingOptions, NSObjectNSKeyValueObserverRegistration, NSOperationQueue, NSString, NSTimer, NSURL, NSURLCredential,
    NSURLCredentialPersistence, NSURLRequest, NSURLRequestCachePolicy,
};
use objc2_ui_kit::{
    UIColor, UIControlEvents, UIGestureRecognizer, UIPinchGestureRecognizer, UIRectEdge, UIRefreshControl, UIScreenEdgePanGestureRecognizer,
    UIUserInterfaceStyle, UIView, UIViewAutoresizing,
};
use objc2_web_kit::{
    WKContentRuleList, WKContentWorld, WKNavigation, WKNavigationAction, WKNavigationActionPolicy, WKNavigationType, WKPermissionDecision,
    WKUserContentController, WKWebViewConfiguration, WKWebpagePreferences,
};
use serde_json::{Value, json};
use shield::ShieldLevel;
use url::Url;

use crate::find;
use crate::handler::Handler;
use crate::host::{PageContext, PageHost};
use crate::loads::{Loads, Step};
use crate::rebuild::{self, Asked};
use crate::stores;
use crate::webkit::WebView;
use crate::zoom;

const MAX_DIALOGS: u32 = 10;
/// Marks the request of an Open Anyway load: WebKit keeps a request's timeout through the server's
/// redirects, and gives none of a page's own requests this one.
const ANYWAY_SECONDS: f64 = 61.;
/// The web view's properties the handler reports: the title, and the history a same-document
/// navigation (`pushState`, a fragment) changes without a `committed`.
const OBSERVED: [&str; 4] = ["title", "canGoBack", "canGoForward", "underPageBackgroundColor"];
const SCROLLED: &str = "contentOffset";
/// How long WebKit has to start a load of the user's before the shell starts it again.
const RESTART_SECONDS: f64 = 0.02;
/// How long a process for the next page may take to start.
const LAUNCH_SECONDS: f64 = 2.;

thread_local! {
    static NEXT_PROMPT: Cell<u64> = const { Cell::new(1) };
}
pub(crate) const DISPOSITION_USE: NSInteger = 0;
pub const DISPOSITION_REJECT: NSInteger = 3;

pub struct MediaRequest {
    pub block: RcBlock<dyn Fn(WKPermissionDecision)>,
    pub remaining: Cell<u8>,
    pub granted: Cell<bool>,
}

pub enum Pending {
    Alert(RcBlock<dyn Fn()>),
    Confirm(RcBlock<dyn Fn(Bool)>),
    Text(RcBlock<dyn Fn(*mut NSString)>),
    Media(Rc<MediaRequest>),
    Auth(RcBlock<dyn Fn(NSInteger, *mut NSURLCredential)>),
}

#[derive(Clone, Default)]
pub(crate) struct Props {
    pub(crate) styles: Vec<(String, String)>,
    pub(crate) theme_styles: Vec<(String, String)>,
    /// The user's site scripts that may run, as (host, JavaScript).
    pub(crate) site_scripts: Vec<(String, String)>,
    pub(crate) zaps: Vec<(String, String)>,
    pub(crate) sort_downloads: bool,
    pub(crate) lists: Vec<String>,
    safe_browsing_off: bool,
    pub(crate) profile: String,
    pub(crate) tab: String,
    level: ShieldLevel,
    levels: Value,
    load: Option<(String, u64)>,
    opener: Option<String>,
    file: bool,
    adopt: bool,
    anyway: bool,
    active: bool,
    dark: bool,
    accent: Option<[f64; 4]>,
    pub(crate) split_links: bool,
    inspectable: bool,
    /// The page zoom Responsive Size draws the page at; `None` is the page's own size.
    page_scale: Option<f64>,
    /// How much of the page's bottom lies under Tarn's glass.
    pub(crate) covered: f64,
    /// The YouTube ad script (`shield::youtube::script`), or `None` while Block YouTube ads is off.
    youtube: Option<String>,
    /// The certificates the user confirmed in this profile (threat model S7).
    pub(crate) cert_exceptions: engine::cert::Exceptions,
    /// The user's choices for sites in this profile: blocking paused, pop-ups, Visit Anyway.
    site_rules: browser_core::site::SiteRules,
    /// The commands a selection's edit menu offers after Ask Assistant about Selection; none hides both.
    pub(crate) assistant_menu: Option<Vec<String>>,
    /// The entry of a selection's edit menu that searches for it in Tarn, or `None` without one.
    pub(crate) search_menu: Option<String>,
    /// Whether text may be inserted into the field the user last left (`page_scripts::LAST_FIELD`).
    last_field: bool,
    /// What the tab's extensions add to its long-press and selection menus.
    pub(crate) extension_menu: browser_core::tarn_ext::router::PageMenu,
    /// The redirect an extension's sign-in sheet stops at; `None` outside one.
    pub(crate) auth_redirect: Option<String>,
    /// Browse for Me's hidden view (S40): no download, and no main-frame navigation `Browse::may_load` refuses.
    pub(crate) browse: bool,
}

impl Props {
    pub(crate) fn site(&self, url: &Url) -> ShieldLevel {
        self.levels().level(url)
    }

    pub(crate) fn forced_dark(&self, url: Option<&Url>) -> bool {
        let Some((url, host)) = url.and_then(|u| Some((u, u.host_str()?))) else { return false };
        self.site(url) != ShieldLevel::Lockdown && self.styles.iter().any(|(site, css)| site == host && css.starts_with(engine::page_scripts::DARK_CSS))
    }

    fn asked(&self, url: &Url) -> Asked {
        Asked::given(url, self.opener.as_deref().and_then(|o| Url::parse(o).ok()), self.anyway)
    }

    pub(crate) fn browse_refuses(&self, url: &Url) -> bool {
        self.browse && !browser_core::browse::Browse::may_load(url, |u| self.site(u))
    }

    pub(crate) fn levels(&self) -> Levels {
        Levels::parse(&self.levels, self.level)
    }

    pub(crate) fn verdict(&self, url: &Url) -> nav_policy::Site {
        crate::filter_lists::site(self.site(url), &self.site_rules, url)
    }
}

pub(crate) struct Built {
    pub(crate) web: Retained<WebView>,
    pub(crate) handler: Retained<Handler>,
    gestures: Vec<Retained<UIGestureRecognizer>>,
    pub(crate) controller: Retained<WKUserContentController>,
    pub(crate) styles: Option<Vec<(String, String)>>,
    pub(crate) zaps: Option<String>,
    pub(crate) zap_list: Option<Retained<WKContentRuleList>>,
    pub(crate) site_script: Option<Retained<objc2_web_kit::WKUserScript>>,
    /// The user's site scripts (`page_scripts::site_scripts`) as installed, and their user scripts.
    pub(crate) user_scripts: Option<Vec<(String, String)>>,
    pub(crate) user_script_list: Vec<Retained<objc2_web_kit::WKUserScript>>,
    lists: Vec<Retained<WKContentRuleList>>,
    pub(crate) ext: crate::ext_view::ExtView,
    pub(crate) youtube: Option<String>,
    /// Whether the page's scripts include `youtube`: not on a site with blocking paused.
    pub(crate) filtered: bool,
    pub(crate) last_field: bool,
    pub(crate) levels: Levels,
    profile: String,
    pub(crate) level: ShieldLevel,
    safe_browsing_off: bool,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Frame {
    Main,
    Embedded,
}

pub struct Inner {
    pub(crate) mtm: MainThreadMarker,
    context: RefCell<PageContext>,
    pub(crate) root: Retained<UIView>,
    pub(crate) props: RefCell<Props>,
    pub(crate) built: RefCell<Option<Built>>,
    /// The page shown; the web view's own URL already names the target of a pending load.
    shown: RefCell<Option<Url>>,
    /// The page being loaded.
    next: RefCell<Option<Url>>,
    pub(crate) settling: Cell<bool>,
    /// The levels before the first change to them or the store that the view does not show yet.
    old_levels: RefCell<Option<Levels>>,
    /// The next load keeps the level of its view, which may be above its site's own.
    keeps_level: Cell<bool>,
    pub(crate) forced_dark: Cell<bool>,
    safe_browsing_dirty: Cell<bool>,
    loaded_seq: Cell<u64>,
    scheduled: Cell<bool>,
    compiling: Cell<bool>,
    shell_load: RefCell<Option<Url>>,
    shell_file: Cell<bool>,
    opened_files: RefCell<std::collections::HashSet<Url>>,
    /// Who asked for each load, in the native app.
    pub(crate) loads: RefCell<Loads<Retained<WKNavigation>>>,
    /// The load the user waits for, in the native app, and who asked for it and whether it is an opened file.
    waiting: RefCell<UserLoad>,
    wanted: RefCell<Option<(Url, Asked, bool)>>,
    /// The number of the shell's load whose answer becomes a download.
    pub(crate) downloads_load: Cell<Option<u64>>,
    /// When the user last swiped from the edge.
    pub(crate) swiped: Cell<Option<Instant>>,
    /// The same in the app on NSH: for the load under way, until the view shows a page.
    asked: RefCell<Option<Asked>>,
    shell_history: Cell<bool>,
    /// The shell's own Back or Forward just went through, so WebKit's following `FormResubmitted` is
    /// the user's too; a Reload of a form's page arrives as `FormResubmitted` with `shell_history` set.
    resend_credit: Cell<bool>,
    find: Rc<find::Find>,
    popups: RefCell<view_policy::Burst>,
    popup_notices: RefCell<view_policy::Burst>,
    download_notices: RefCell<view_policy::Burst>,
    /// The main-frame load in flight; a request for another app then may come from a server
    /// redirect, so its question names no site.
    pub(crate) main_load: Cell<Option<usize>>,
    /// The view showed a page: one that never did and whose load became a download has nothing to show.
    pub(crate) showed_page: Cell<bool>,
    downloads: RefCell<view_policy::Burst>,
    zoom: Cell<f64>,
    pending: RefCell<HashMap<u64, Pending>>,
    pub(crate) closed: Cell<bool>,
    pub dialogs: Cell<u32>,
}

fn origin_of(url: &Url) -> String {
    url.origin().ascii_serialization()
}

impl Inner {
    pub fn emit(&self, name: &str, data: Value) {
        if matches!(name, "finished" | "failed" | "stopped" | "certificate_error" | "crashed") {
            self.end_pull();
        }
        self.context().emit(name, data);
    }

    /// The element the page reports to; a page moved from the mini window reports to its new tab's.
    pub fn context(&self) -> PageContext {
        self.context.borrow().clone()
    }

    pub(crate) fn end_pull(&self) {
        let Ok(built) = self.built.try_borrow() else { return };
        if let Some(pull) = built.as_ref().and_then(|b| b.web.scroll_view().refreshControl()).filter(|p| p.isRefreshing()) {
            pull.endRefreshing();
        }
    }

    fn asking_origin(&self, web: &WebView) -> String {
        self.page_shown(web).filter(|_| self.main_load.get().is_none()).and_then(|u| view_policy::origin(&u)).unwrap_or_default()
    }

    /// Tells the user why a frame's download was refused, at most once per burst.
    pub(crate) fn frame_download_refused(&self) {
        if !self.props.borrow().browse && self.download_notices.borrow_mut().admit(1, Instant::now()) {
            self.emit("download", json!({ "id": "", "state": "failed", "message": nav_policy::FRAME_DOWNLOAD_BLOCKED }));
        }
    }

    /// Whether this tab may start another download now (`view_policy::DOWNLOAD_BURST`).
    pub fn admit_download(&self, now: std::time::Instant) -> bool {
        self.downloads.borrow_mut().admit(view_policy::DOWNLOAD_BURST, now)
    }

    pub fn profile(&self) -> String {
        self.props.borrow().profile.clone()
    }

    pub fn web(&self) -> Option<Retained<WebView>> {
        self.built.borrow().as_ref().map(|b| b.web.clone())
    }

    /// The page `web` shows, whatever waits to load (`rebuild::page_shown`).
    pub(crate) fn page_shown(&self, web: &WebView) -> Option<Url> {
        rebuild::page_shown(rebuild::by_page(), self.shown.borrow().clone(), web.current_url())
    }

    pub(crate) fn schedule(self: &Rc<Self>) {
        if self.scheduled.replace(true) {
            return;
        }
        let this = Rc::clone(self);
        let block = RcBlock::new(move || this.flush());
        // SAFETY: the main queue runs the block on the main thread, where every captured object lives.
        unsafe { NSOperationQueue::mainQueue().addOperationWithBlock(&block) };
    }

    fn flush(self: &Rc<Self>) {
        self.scheduled.set(false);
        if self.compiling.get() || self.closed.get() {
            return;
        }
        crate::transfers::flush(self);
        self.apply_content();
        self.apply_lists();
        let props = self.props.borrow().clone();
        self.apply_active(props.active);
        if let Some(web) = self.web() {
            apply_dark(&web, props.dark);
        }
        let load = props.load.clone().filter(|(_, seq)| *seq != self.loaded_seq.get());
        let target = match &load {
            Some((url, _)) => Some(url.clone()),
            None if self.old_levels.borrow().is_some() || self.safe_browsing_dirty.get() => self.web().and_then(|w| w.current_url()).map(|u| u.to_string()),
            None => None,
        };
        let Some(raw) = target else {
            self.old_levels.take();
            self.safe_browsing_dirty.set(false);
            let stale = self
                .built
                .borrow()
                .as_ref()
                .filter(|b| b.safe_browsing_off != props.safe_browsing_off || b.youtube != props.youtube)
                .map(|b| (b.profile.clone(), b.level));
            if let Some((profile, level)) = stale
                && let Some(list) = stores::rule_list(level)
            {
                self.build(&profile, level, &list, props.safe_browsing_off);
            }
            return;
        };
        let Ok(url) = Url::parse(&raw) else {
            if let Some((_, seq)) = load {
                self.loaded_seq.set(seq);
            }
            return self.emit("failed", json!({ "url": raw, "message": "This is not a web address." }));
        };
        let kept = self.built.borrow().as_ref().filter(|_| load.is_none()).and_then(|b| match self.old_levels.borrow().as_ref() {
            None if b.profile == props.profile => Some(b.level),
            Some(old) if b.profile != props.profile => Some(nav_policy::remade_level(b.level, old.level(&url), props.site(&url))),
            _ => None,
        });
        let level = kept.unwrap_or_else(|| props.site(&url));
        if level != ShieldLevel::Lockdown && crate::tarn_ext::loads_held(&props.profile) {
            return;
        }
        let on_the_way = load.is_none().then(|| {
            let shown = self.shown.borrow().clone();
            if rebuild::by_page() { self.loads.borrow().carried(&url, shown) } else { rebuild::carried(&url, shown, self.asked.borrow().clone()) }
        });
        let same =
            self.built.borrow().as_ref().is_some_and(|b| {
                b.profile == props.profile && b.level == level && b.safe_browsing_off == props.safe_browsing_off && b.youtube == props.youtube
            });
        if !same {
            let Some(list) = stores::rule_list(level) else { return self.compile(level, load.map(|(_, seq)| seq)) };
            self.build(&props.profile, level, &list, props.safe_browsing_off);
        } else if load.is_none() {
            self.old_levels.take();
            self.safe_browsing_dirty.set(false);
            return;
        }
        self.old_levels.take();
        self.safe_browsing_dirty.set(false);
        let asked = on_the_way.unwrap_or_else(|| props.asked(&url));
        let file = if load.is_none() { self.opened_files.borrow().contains(&url) } else { props.file };
        if let Some((_, seq)) = load {
            self.loaded_seq.set(seq);
        }
        self.keeps_level.set(kept.is_some());
        self.load(&url, asked, file);
    }

    fn levels_change(&self, props: &Props) {
        self.old_levels.borrow_mut().get_or_insert_with(|| props.levels());
    }

    fn apply_active(&self, active: bool) {
        if !active && let Some(web) = self.web() {
            web.pause_media(None);
        }
    }

    fn compile(self: &Rc<Self>, level: ShieldLevel, seq: Option<u64>) {
        self.compiling.set(true);
        let this = Rc::clone(self);
        stores::builtin_list(level, self.mtm, move |result| {
            this.compiling.set(false);
            match result {
                Ok(_) => this.flush(),
                Err(message) => this.rules_failed(seq, message),
            }
        });
    }

    fn rules_failed(&self, seq: Option<u64>, message: String) {
        if let Some(seq) = seq {
            self.loaded_seq.set(seq);
        }
        self.old_levels.take();
        self.safe_browsing_dirty.set(false);
        self.emit("failed", json!({ "url": null, "message": format!("Shield's rules could not be compiled: {message}") }));
    }

    fn build(self: &Rc<Self>, profile: &str, level: ShieldLevel, list: &WKContentRuleList, safe_browsing_off: bool) {
        let replaces = self.built.borrow().is_some() && rebuild::by_page();
        self.teardown();
        if replaces {
            self.decline();
        }
        self.shown.take();
        self.next.take();
        self.loads.borrow_mut().reset();
        self.let_go();
        let mtm = self.mtm;
        let (youtube, last_field, levels) = {
            let props = self.props.borrow();
            (props.youtube.clone(), props.last_field, props.levels())
        };
        let store = stores::store_for(profile, mtm);
        // SAFETY: plain allocations and setters on the main thread; the web view copies the configuration.
        let configuration = unsafe {
            let controller = WKUserContentController::new(mtm);
            controller.addContentRuleList(list);
            for script in crate::ext_view::tarn_scripts(youtube.as_deref(), last_field, level, &levels, mtm) {
                controller.addUserScript(&script);
            }
            let preferences = WKWebpagePreferences::new(mtm);
            preferences.setAllowsContentJavaScript(level.policy().javascript);
            let configuration = WKWebViewConfiguration::new(mtm);
            configuration.setWebsiteDataStore(&store);
            configuration.setUserContentController(&controller);
            configuration.setApplicationNameForUserAgent(Some(&crate::webkit::safari_application_name(mtm)));
            configuration.setDefaultWebpagePreferences(Some(&preferences));
            configuration.preferences().setJavaScriptCanOpenWindowsAutomatically(false);
            configuration.preferences().setFraudulentWebsiteWarningEnabled(!safe_browsing_off);
            configuration
        };
        // SAFETY: main thread (marker); the configuration copied the controller, and this getter returns that copy.
        let controller = unsafe { configuration.userContentController() };
        let web = crate::handler::PageWebView::make(mtm, self.root.bounds(), &configuration);
        web.setAutoresizingMask(UIViewAutoresizing::FlexibleWidth | UIViewAutoresizing::FlexibleHeight);
        web.set_back_forward_gestures(true);
        apply_dark(&web, self.props.borrow().dark);
        let handler = Handler::new(mtm, Rc::downgrade(self), level);
        let pull = UIRefreshControl::new(mtm);
        apply_accent(&pull, self.props.borrow().accent);
        // SAFETY: `Handler` implements `pullReload:`; the control holds its target unretained, and
        // `teardown` takes the control off the view before the built view drops the handler.
        unsafe { pull.addTarget_action_forControlEvents(Some(&handler), sel!(pullReload:), UIControlEvents::ValueChanged) };
        let scroll = web.scroll_view();
        scroll.setAlwaysBounceVertical(true);
        scroll.setRefreshControl(Some(&pull));
        // SAFETY: `Handler` implements `pinched:` and `swiped:`; each recognizer holds its target
        // unretained, and `teardown` takes them off the view before the built view drops the handler.
        let gestures: Vec<Retained<UIGestureRecognizer>> = unsafe {
            let swipe = |edge| {
                let swipe =
                    UIScreenEdgePanGestureRecognizer::initWithTarget_action(UIScreenEdgePanGestureRecognizer::alloc(mtm), Some(&handler), Some(sel!(swiped:)));
                swipe.setEdges(edge);
                Retained::into_super(Retained::into_super(swipe))
            };
            let pinch = UIPinchGestureRecognizer::initWithTarget_action(UIPinchGestureRecognizer::alloc(mtm), Some(&handler), Some(sel!(pinched:)));
            let mut gestures = vec![Retained::into_super(pinch)];
            if rebuild::by_page() {
                gestures.extend([swipe(UIRectEdge::Left), swipe(UIRectEdge::Right)]);
            }
            gestures
        };
        for gesture in &gestures {
            gesture.setCancelsTouchesInView(false);
            gesture.setDelegate(Some(ProtocolObject::from_ref(&*handler)));
            web.addGestureRecognizer(gesture);
        }
        web.set_navigation_delegate(Some(ProtocolObject::from_ref(&*handler)));
        web.set_ui_delegate(Some(ProtocolObject::from_ref(&*handler)));
        for path in OBSERVED {
            web.add_observer(&handler, &NSString::from_str(path), 1, std::ptr::null_mut());
        }
        // SAFETY: `teardown` removes the observer before the built view drops the handler.
        unsafe {
            scroll.addObserver_forKeyPath_options_context(&handler, &NSString::from_str(SCROLLED), NSKeyValueObservingOptions::empty(), std::ptr::null_mut())
        };
        web.set_inspectable(self.props.borrow().inspectable && level != ShieldLevel::Lockdown);
        web.set_page_zoom(self.props.borrow().page_scale.unwrap_or(1.0));
        self.root.addSubview(&web);
        web.set_covered(self.props.borrow().covered);
        *self.built.borrow_mut() = Some(Built {
            web,
            handler,
            gestures,
            controller,
            styles: None,
            zaps: None,
            zap_list: None,
            site_script: None,
            user_scripts: None,
            user_script_list: Vec::new(),
            lists: Vec::new(),
            ext: crate::ext_view::ExtView::default(),
            youtube,
            filtered: true,
            last_field,
            levels,
            profile: profile.to_owned(),
            level,
            safe_browsing_off,
        });
        self.apply_content();
        self.apply_lists();
        self.apply_extensions();
        if replaces {
            self.loads.borrow_mut().emptied();
            self.emit("emptied", json!({}));
        }
    }

    /// The lists and scripts for the page shown and the one that loads next. A site with blocking
    /// paused keeps only the lists that cannot be (`shield::groups::pausable`), and only once its
    /// page is the one shown.
    pub(crate) fn apply_lists(&self) {
        let (groups, scripts) = {
            let props = self.props.borrow();
            let judged = |page: &RefCell<Option<Url>>| page.borrow().as_ref().map(|url| props.verdict(url).filtered);
            let (filtered, scripts) = browser_core::site::filtering(judged(&self.shown), judged(&self.next));
            (props.lists.iter().filter(|g| filtered || !shield::groups::pausable(g)).cloned().collect::<Vec<_>>(), scripts)
        };
        if let Some(built) = self.built.borrow_mut().as_mut() {
            crate::filter_lists::attach(&built.controller, &mut built.lists, &groups);
            if std::mem::replace(&mut built.filtered, scripts) != scripts && built.youtube.is_some() {
                crate::ext_view::install_scripts(built, self.mtm);
            }
        }
    }

    /// What the web view shows, under the address of the page that committed.
    pub(crate) fn page(&self, web: &WebView) -> Value {
        let mut page = web.page();
        if let Some(shown) = self.shown.borrow().as_ref().filter(|shown| web.current_url().as_ref() != Some(shown)) {
            page["url"] = json!(shown.as_str());
        }
        page
    }

    /// A load ended without a page. One that a newer load replaced ends after that one began.
    pub(crate) fn not_committed(&self, web: &WebView) {
        if !web.is_loading() {
            if let Some(url) = web.current_url().filter(|_| !rebuild::by_page()) {
                *self.shown.borrow_mut() = Some(url);
            }
            self.cancelled();
        }
    }

    pub(crate) fn shows_dark(&self) -> bool {
        self.props.borrow().forced_dark(self.shown.borrow().as_ref())
    }

    pub(crate) fn cancelled(&self) {
        self.next.take();
        self.apply_lists();
    }

    fn listed(&self, url: &Url, main: bool, from_shell: bool, download: bool) -> bool {
        match nav_policy::gate(self.props.borrow().verdict(url).blocked, main, from_shell, download) {
            GateAction::Allow => false,
            GateAction::Warn(category) | GateAction::Notice(category) => {
                self.emit("blocked", json!({ "url": url.as_str(), "reason": "listed", "category": category.as_str() }));
                self.emit("shielded", json!({ "kind": "listed", "url": url.as_str() }));
                true
            }
            GateAction::Cancel => true,
        }
    }

    fn teardown(&self) {
        let old = self.built.borrow_mut().take();
        if let Some(mut old) = old {
            old.ext.cancel_pending();
            self.find.clear(&old.web);
            for path in OBSERVED {
                old.web.remove_observer(&old.handler, &NSString::from_str(path));
            }
            old.web.set_navigation_delegate(None);
            old.web.set_ui_delegate(None);
            // SAFETY: the handler was added as this observer when the view was built.
            unsafe { old.web.scroll_view().removeObserver_forKeyPath(&old.handler, &NSString::from_str(SCROLLED)) };
            old.web.scroll_view().setRefreshControl(None);
            for gesture in &old.gestures {
                old.web.removeGestureRecognizer(gesture);
            }
            old.web.stop_loading();
            old.web.removeFromSuperview();
        }
    }

    fn load(&self, url: &Url, asked: Asked, file: bool) {
        self.let_go();
        let Some(web) = self.web() else { return };
        let opener = asked.page();
        let file = file && opener.is_none() && url.scheme() == "file";
        let source = if file {
            Source::FileOpen
        } else if opener.is_some() {
            Source::Popup
        } else {
            Source::Typed
        };
        match nav_policy::decide(url, source) {
            Decision::Allow => {}
            Decision::Prompt => {
                return self.emit("external", json!({ "url": url.as_str(), "origin": opener.and_then(view_policy::origin).unwrap_or_default() }));
            }
            Decision::Block => return self.emit("blocked", json!({ "url": url.as_str(), "reason": "nav_policy" })),
        }
        let block_private_network = self.props.borrow().site(url).policy().block_private_network;
        if opener.is_some_and(|from| nav_policy::into_private_network(url, Some(from), false, block_private_network)) {
            self.emit("blocked", json!({ "url": url.as_str(), "reason": "local_network" }));
            return self.emit("shielded", json!({ "kind": "local_network", "url": url.as_str() }));
        }
        let same_page = self.main_load.get().is_none() && web.current_url().is_some_and(|shown| rebuild::within(&shown, url));
        if rebuild::by_page() && matches!(asked, Asked::User(_)) && !same_page {
            self.swiped.take();
            self.waiting.borrow_mut().begin(url.clone());
            *self.wanted.borrow_mut() = Some((url.clone(), asked.clone(), file));
        }
        self.request(&web, url, asked, file);
    }

    fn request(&self, web: &WebView, url: &Url, asked: Asked, file: bool) {
        let Some(ns_url) = NSURL::URLWithString(&NSString::from_str(url.as_str())) else { return self.let_go() };
        let read_access = file.then(|| nav_policy::file_read_access(url)).flatten();
        if file && read_access.is_none() {
            self.let_go();
            return self.emit("blocked", json!({ "url": url.as_str(), "reason": "nav_policy" }));
        }
        *self.shell_load.borrow_mut() = Some(url.clone());
        self.shell_file.set(file);
        if file {
            self.opened_files.borrow_mut().insert(url.clone());
        }
        let within = |seconds| NSURLRequest::requestWithURL_cachePolicy_timeoutInterval(&ns_url, NSURLRequestCachePolicy::UseProtocolCachePolicy, seconds);
        let folder = read_access.map(|dir| NSURL::fileURLWithPath(&NSString::from_str(&dir.to_string_lossy())));
        if rebuild::by_page() {
            let request = within(self.loads.borrow_mut().set(url.clone(), asked));
            let id = match folder {
                Some(folder) => web.load_file_url(&ns_url, &folder),
                None => web.load_request(&request),
            };
            return self.loads.borrow_mut().named(id);
        }
        let request = if asked.opened().is_some() { within(ANYWAY_SECONDS) } else { NSURLRequest::requestWithURL(&ns_url) };
        *self.asked.borrow_mut() = Some(asked);
        match folder {
            Some(folder) => drop(web.load_file_url(&ns_url, &folder)),
            None => drop(web.load_request(&request)),
        }
    }

    /// The user does not wait for a load any more.
    pub(crate) fn let_go(&self) {
        self.waiting.borrow_mut().end();
        self.wanted.take();
    }

    /// The number of the shell's load that `id` is, `None` for any other.
    pub(crate) fn load_of(&self, id: Option<&Retained<WKNavigation>>) -> Option<u64> {
        self.loads.borrow().of_shell(id).then(|| self.loaded_seq.get())
    }

    /// The answer to what runs is there: the view `shows` it, or it becomes a `download`, or neither.
    pub(crate) fn answered(&self, shows: bool, download: bool) {
        let loads = self.loads.borrow();
        self.downloads_load.set((download && loads.runs_of_shell()).then(|| self.loaded_seq.get()));
        if loads.ends(shows) {
            drop(loads);
            self.let_go();
        }
    }

    /// Declines what the page still asks, which has gone.
    pub(crate) fn decline(&self) {
        for (_, pending) in self.pending.take() {
            settle(pending, false, &Value::Null);
        }
    }

    /// `id` ended without its page. Whether it is the load the user waits for, which WebKit `cancelled`
    /// although the user did nothing, and which the shell now starts again.
    pub(crate) fn restarts(self: &Rc<Self>, id: Option<&Retained<WKNavigation>>, cancelled: bool) -> bool {
        if !self.waiting.borrow().waits() || !self.loads.borrow().is(id) {
            return false;
        }
        match cancelled {
            true => self.start_again(),
            false => self.let_go(),
        }
        cancelled
    }

    /// Whether the user brought `action` about: a tap that WebKit itself saw on a link or a button, which
    /// a script's click never is, or a swipe from the edge.
    fn by_user(&self, web: &WebView, action: &WKNavigationAction, kind: WKNavigationType, url: Option<&Url>) -> bool {
        match kind {
            WKNavigationType::LinkActivated | WKNavigationType::FormSubmitted => {
                let button: Option<NSInteger> = action.respondsToSelector(sel!(buttonNumber)).then(|| {
                    // SAFETY: a main-thread read of the live action; the getter (iOS 18.4, checked) returns an integer mask.
                    unsafe { msg_send![action, buttonNumber] }
                });
                rebuild::pressed(button)
            }
            WKNavigationType::BackForward => rebuild::swiped(self.swiped.take().map(|at| at.elapsed()), web.current_url().as_ref() == url),
            _ => false,
        }
    }

    fn after(self: &Rc<Self>, seconds: f64, then: impl Fn(&Rc<Inner>) + 'static) {
        let (this, tag) = (Rc::downgrade(self), self.loads.borrow().tag());
        let block = RcBlock::new(move |_: NonNull<NSTimer>| {
            if let Some(this) = this.upgrade().filter(|this| this.waits_for(tag)) {
                then(&this);
            }
        });
        // SAFETY: main thread; the run loop keeps the one-shot timer and its block until it fires.
        unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(seconds, false, &block) };
    }

    /// Whether the user still waits for the load with `tag`, which does not run.
    fn waits_for(&self, tag: f64) -> bool {
        let loads = self.loads.borrow();
        !self.closed.get() && self.waiting.borrow().waits() && loads.tag() == tag && !loads.runs()
    }

    /// The page asked for a load of its own, at which WebKit may drop the user's.
    pub(crate) fn page_refused(self: &Rc<Self>) {
        if self.loads.borrow().due() && self.waiting.borrow().starts_within().is_some() {
            self.start_again();
        }
    }

    fn start_again(self: &Rc<Self>) {
        self.after(RESTART_SECONDS, |this| {
            let url = this.waiting.borrow_mut().leaves();
            if url.is_some_and(|url| this.leave(&url)) {
                return;
            }
            let (next, wanted, web) = (this.waiting.borrow_mut().again(), this.wanted.borrow().clone(), this.web());
            if let (Some((url, _)), Some((_, asked, file)), Some(web)) = (next, wanted, web) {
                return this.request(&web, &url, asked, file);
            }
            let url = this.waiting.borrow_mut().end();
            this.let_go();
            this.cancelled();
            this.emit("failed", json!({ "url": url.map(String::from), "message": "This address did not load." }));
        });
    }

    /// Loads `url` in a new view with the history of this one, whose page keeps it from loading.
    fn leave(self: &Rc<Self>, url: &Url) -> bool {
        let old = self.built.borrow().as_ref().map(|b| (b.profile.clone(), b.level, b.safe_browsing_off, b.web.interaction_state()));
        let (Some((profile, level, safe_browsing_off, history)), Some((_, asked, file))) = (old, self.wanted.borrow().clone()) else { return false };
        let Some(list) = stores::rule_list(level) else { return false };
        self.build(&profile, level, &list, safe_browsing_off);
        self.waiting.borrow_mut().begin_apart(url.clone());
        let Some(web) = self.web() else { return false };
        self.swiped.take();
        web.set_interaction_state(history.as_deref());
        *self.wanted.borrow_mut() = Some((url.clone(), asked.clone(), file));
        self.request(&web, url, asked, file);
        true
    }

    /// Looks whether the user's load, which may go on, began: a page that stops its loads just then has
    /// WebKit drop it without a word.
    pub(crate) fn expect_start(self: &Rc<Self>) {
        self.look_for_start(0.);
    }

    fn look_for_start(self: &Rc<Self>, waited: f64) {
        let Some(seconds) = self.waiting.borrow().starts_within().filter(|_| self.loads.borrow().due() && self.shown.borrow().is_some()) else { return };
        self.after(seconds, move |this| {
            let Some(web) = this.web() else { return };
            // The view says so while a new process starts for the page, but also after WebKit dropped the load.
            if web.is_loading() && waited + seconds < LAUNCH_SECONDS {
                return this.look_for_start(waited + seconds);
            }
            let (weak, tag) = (Rc::downgrade(this), this.loads.borrow().tag());
            // The page's process answers in order, so a load it still had to begin has begun by its answer.
            let answered = RcBlock::new(move |at: *mut AnyObject, _: *mut NSError| {
                let Some(this) = weak.upgrade().filter(|this| this.waits_for(tag)) else { return };
                // SAFETY: WebKit passes the script's result, a live object or nil, for the length of the call.
                let at = unsafe { at.as_ref() }.and_then(|at| at.downcast_ref::<NSString>()).and_then(|at| Url::parse(&at.to_string()).ok());
                let there = at.is_some_and(|at| at.fragment().is_some() && this.wanted.borrow().as_ref().is_some_and(|(url, ..)| *url == at));
                if there { this.let_go() } else { this.start_again() }
            });
            // SAFETY: main thread (marker); the script runs in the shell's isolated world, not the page's.
            let world = unsafe { WKContentWorld::defaultClientWorld(this.mtm) };
            web.evaluate(&NSString::from_str("location.href"), None, &world, Some(&answered));
        });
    }

    pub fn decide(&self, web: &WebView, action: &WKNavigationAction, preferences: &WKWebpagePreferences, view: ShieldLevel) -> WKNavigationActionPolicy {
        // SAFETY: WebKit hands over a live navigation action on the main thread; its frames are valid during the call.
        let (main, here, raw, kind, download, tag) = unsafe {
            let target = action.targetFrame();
            let here = target.is_some();
            let main = target.is_none_or(|frame| frame.isMainFrame());
            let request = action.request();
            let raw = request.URL().and_then(|url| url.absoluteString()).map(|s| s.to_string());
            (main, here, raw, action.navigationType(), action.shouldPerformDownload(), request.timeoutInterval())
        };
        if raw.as_deref().and_then(|s| Url::parse(s).ok()).is_some_and(|url| self.auth_stopped(&url, main)) {
            return WKNavigationActionPolicy::Cancel;
        }
        if !main {
            let frame = raw.as_deref().and_then(|s| Url::parse(s).ok());
            let listed = frame.is_some_and(|url| matches!(url.scheme(), "http" | "https") && self.listed(&url, false, false, download));
            if download && !listed {
                self.frame_download_refused();
            }
            return if listed || download { WKNavigationActionPolicy::Cancel } else { WKNavigationActionPolicy::Allow };
        }
        let by_page = rebuild::by_page();
        if !download && self.waiting.borrow().waits() {
            let url = raw.as_deref().and_then(|s| Url::parse(s).ok());
            let own = self.loads.borrow().is_own(tag, url.as_ref());
            if self.waiting.borrow_mut().refuses(Next { own, gesture: !own && self.by_user(web, action, kind, url.as_ref()) }) {
                return WKNavigationActionPolicy::Cancel;
            }
        }
        let resend = crate::handler::resends(action);
        let stepped = if resend { self.resend_credit.take() | self.shell_history.take() } else { self.shell_history.take() };
        self.resend_credit.set(stepped && kind == WKNavigationType::BackForward);
        let history = stepped && (kind == WKNavigationType::BackForward || resend);
        let shell_file = self.shell_file.take();
        let Some(url) = raw.as_deref().and_then(|s| Url::parse(s).ok()) else {
            self.emit("blocked", json!({ "url": raw, "reason": "nav_policy" }));
            return WKNavigationActionPolicy::Cancel;
        };
        if self.props.borrow().browse && (download || self.props.borrow().browse_refuses(&url)) {
            self.emit("blocked", json!({ "url": url.as_str(), "reason": "nav_policy" }));
            return WKNavigationActionPolicy::Cancel;
        }
        // Only a new load: Back and Reload bring the tag back that the page was loaded with.
        if by_page && kind == WKNavigationType::Other && self.loads.borrow().replaced(tag) {
            return WKNavigationActionPolicy::Cancel;
        }
        let first = self.loads.borrow().first(tag, &url).map(|page| page.cloned());
        let shell_file = if by_page { first == Some(None) } else { shell_file && self.shell_load.borrow().as_ref() == Some(&url) };
        let step = stepped && matches!(kind, WKNavigationType::BackForward | WKNavigationType::Reload) && self.opened_files.borrow().contains(&url);
        let source = if nav_policy::file_open(&url, shell_file || step) { Source::FileOpen } else { Source::Link };
        match nav_policy::decide(&url, source) {
            Decision::Allow => {}
            Decision::Prompt if crate::handler::from_frame(action) => return WKNavigationActionPolicy::Cancel,
            Decision::Prompt => {
                self.emit("external", json!({ "url": url.as_str(), "origin": self.asking_origin(web) }));
                return WKNavigationActionPolicy::Cancel;
            }
            Decision::Block => {
                self.emit("blocked", json!({ "url": url.as_str(), "reason": "nav_policy" }));
                return WKNavigationActionPolicy::Cancel;
            }
        }
        let expected = self.shell_load.take().is_some_and(|expected| expected == url);
        let (from_shell, opener) =
            if by_page { (first.is_some(), first.flatten()) } else { (expected, self.asked.borrow().as_ref().and_then(Asked::page).cloned()) };
        if crate::store_link::asks(from_shell && opener.is_none(), kind == WKNavigationType::LinkActivated)
            && let Some(id) = engine::tarn_ext::store_install(&url)
        {
            self.emit(engine::tarn_ext::STORE_EVENT, json!({ "id": id }));
            return WKNavigationActionPolicy::Cancel;
        }
        if self.listed(&url, true, from_shell, download) {
            return WKNavigationActionPolicy::Cancel;
        }
        let mut site = self.props.borrow().verdict(&url);
        if from_shell && self.keeps_level.take() {
            site.level = site.level.max(view);
        }
        let policy = site.level.max(view).policy();
        let user_started = (from_shell && opener.is_none()) || history;
        // Only the user's own Back or Forward asks to send a form again; a page's `history.back()` cannot.
        if resend && !user_started {
            self.emit("blocked", json!({ "url": url.as_str(), "reason": "resend" }));
            return WKNavigationActionPolicy::Cancel;
        }
        let private = |url: &Url, from: Option<&Url>| nav_policy::into_private_network(url, from, false, policy.block_private_network);
        let mut asked = None;
        let refused = if by_page {
            let step = Step {
                tag,
                url: url.clone(),
                back: kind == WKNavigationType::BackForward,
                history,
                named: web.current_url().as_ref() == Some(&url),
                loading: web.is_loading(),
            };
            let shown = self.shown.borrow().clone().or_else(|| (kind == WKNavigationType::Reload).then(|| url.clone()));
            let (by, refused) = self.loads.borrow().judge(&step, crate::handler::page_of(action, shown.unwrap_or_else(rebuild::blank)), private);
            asked = Some((step, by));
            refused
        } else {
            let hop = tag == ANYWAY_SECONDS && !from_shell && kind == WKNavigationType::Other;
            let mut now = self.asked.borrow_mut();
            let opened = if let Some(Asked::User(opened)) = now.as_mut() { opened.as_mut() } else { None };
            let (holds, from) = rebuild::hop(hop, opened, &url, opener.or_else(|| web.current_url()));
            !user_started && !holds && private(&url, from.as_ref())
        };
        if refused {
            self.emit("blocked", json!({ "url": url.as_str(), "reason": "local_network" }));
            self.emit("shielded", json!({ "kind": "local_network", "url": url.as_str() }));
            return WKNavigationActionPolicy::Cancel;
        }
        if nav_policy::upgrades_to_https(&url, policy.https_only) && !history {
            self.emit("shielded", json!({ "kind": "https_upgrade", "url": url.as_str() }));
        }
        match nav_policy::level_action(site, view, site.filtered, from_shell, &url) {
            LevelAction::Continue { javascript } => {
                if here && !download {
                    if let Some((step, by)) = asked {
                        self.loads.borrow_mut().allowed(step, by);
                    }
                    *self.next.borrow_mut() = Some(url.clone());
                    self.apply_lists();
                }
                // SAFETY: the preferences belong to this pending navigation and stay mutable until the handler is called.
                unsafe { preferences.setAllowsContentJavaScript(javascript) };
                if download { WKNavigationActionPolicy::Download } else { WKNavigationActionPolicy::Allow }
            }
            LevelAction::BlockInsecure => {
                self.emit("blocked", json!({ "url": url.as_str(), "reason": "https_only", "user": user_started }));
                WKNavigationActionPolicy::Cancel
            }
            LevelAction::Rebuild => {
                self.emit("blocked", json!({ "url": url.as_str(), "reason": "rebuild" }));
                WKNavigationActionPolicy::Cancel
            }
        }
    }

    /// A sign-in sheet cancels every navigation to its extension's redirect host before it is
    /// requested (`router::auth_stops`), its frames' too; a main-frame one is reported (`authStop`)
    /// for the core to judge.
    fn auth_stopped(&self, url: &Url, main: bool) -> bool {
        let stops = self.props.borrow().auth_redirect.as_deref().is_some_and(|r| browser_core::tarn_ext::router::auth_stops(r, url));
        if stops && main {
            self.emit(engine::tarn_ext::AUTH_STOP_EVENT, json!({ "url": url.as_str() }));
        }
        stops
    }

    pub fn committed(&self) {
        self.showed_page.set(true);
        self.dialogs.set(0);
        if let Some(web) = self.web()
            && self.find.clear(&web)
        {
            self.context().emit("found", json!({}));
        }
        let page = browser_core::site::committed(self.next.take(), self.web().and_then(|w| w.current_url()));
        *self.shown.borrow_mut() = page;
        self.apply_lists();
        self.ext_committed();
        self.end_popup();
    }

    pub fn end_popup(&self) {
        self.asked.borrow_mut().take();
    }

    pub fn shown(&self) -> Option<Url> {
        self.shown.borrow().clone()
    }

    /// `asked`: the page's frame that opens the window and the address of one inside the page, unless the user does.
    pub fn popup(&self, web: &WebView, url: Option<Url>, link: bool, split: bool, asked: Option<(Frame, Option<Url>)>, peek: bool) {
        let (frame, address) = asked.unzip();
        let Some(url) = url else { return };
        if !self.popups.borrow_mut().admit(view_policy::POPUP_BURST, Instant::now()) {
            if let Some(page) = self.page_shown(web) {
                self.emit("shielded", json!({ "kind": "popup", "url": page.as_str() }));
            }
            if nav_policy::decide(&url, Source::Popup) == Decision::Allow && self.popup_notices.borrow_mut().admit(1, Instant::now()) {
                self.emit("blocked", json!({ "url": url.as_str(), "reason": "popup_limit", "popup": true }));
            }
            return;
        }
        match nav_policy::decide(&url, Source::Popup) {
            Decision::Allow => {}
            Decision::Prompt => {
                // A link's menu does not say which frame holds the link.
                let origin = if frame.is_some() { self.asking_origin(web) } else { String::new() };
                return self.emit("external", json!({ "url": url.as_str(), "origin": origin }));
            }
            Decision::Block => return self.emit("blocked", json!({ "url": url.as_str(), "reason": "nav_policy" })),
        }
        let shown = self.shown();
        let (target, opener) = {
            let props = self.props.borrow();
            let target = props.verdict(&url);
            let mut page = shown.as_ref().map_or(nav_policy::Site::new(target.level), |page| props.verdict(page));
            // A site's "Allow" covers its own pages, not the ad frames it embeds.
            if frame == Some(Frame::Embedded) && page.popups == PopupRule::Allow {
                page.popups = PopupRule::Default;
            }
            (target, page)
        };
        if frame.is_some() && !nav_policy::popup_allowed(opener, Some(target)) {
            let Some(category) = target.blocked else {
                return self.emit("blocked", json!({ "url": url.as_str(), "reason": "shield", "popup": true }));
            };
            self.emit("blocked", json!({ "url": url.as_str(), "reason": "listed", "category": category.as_str(), "popup": true }));
            return self.emit("shielded", json!({ "kind": "listed", "url": url.as_str() }));
        }
        let policy = target.level.policy();
        let Some(mut window) = crate::loads::window(&url, address.flatten(), shown, policy.block_private_network) else {
            self.emit("blocked", json!({ "url": url.as_str(), "reason": "shield", "popup": true }));
            return self.emit("shielded", json!({ "kind": "local_network", "url": url.as_str() }));
        };
        for (name, on) in [("link", link), ("split", split), ("page", frame.is_some()), ("peek", peek)] {
            window[name] = on.into();
        }
        self.emit("popup", window);
    }

    pub fn ask(&self, kind: &str, origin: Option<Url>, fields: Value, pending: Pending, dialog: bool) {
        if dialog && self.dialogs.replace(self.dialogs.get() + 1) >= MAX_DIALOGS {
            return settle(pending, false, &Value::Null);
        }
        let id = NEXT_PROMPT.with(|n| n.replace(n.get() + 1));
        let mut data = json!({ "id": id, "kind": kind, "origin": origin.as_ref().map(origin_of).unwrap_or_default() });
        // A sign-in and a form sent again belong to the load that waits, the rest to the page shown.
        let waits = matches!(kind, "credentials" | "resend form");
        let top = self.web().and_then(|w| if waits { w.current_url() } else { self.page_shown(&w) }).map(|u| origin_of(&u));
        if let (Some(top), Some(origin)) = (top, origin.as_ref().map(origin_of))
            && top != origin
        {
            data["topOrigin"] = json!(top);
        }
        if let (Some(data), Value::Object(fields)) = (data.as_object_mut(), fields) {
            data.extend(fields);
        }
        self.pending.borrow_mut().insert(id, pending);
        self.emit("prompt", data);
    }

    fn command(self: &Rc<Self>, name: &str, args: &Value) {
        if self.script_command(name, args) || crate::transfers::command(name, args, self.mtm) {
            return;
        }
        match name {
            crate::ext_scripts::POST => return self.ext_post(args),
            crate::ext_scripts::RUN => return self.ext_run(args),
            crate::ext_scripts::COOKIES => return crate::cookies::command(self, args),
            crate::ext_scripts::DOWNLOAD => return crate::transfers::start(self, args),
            _ => {}
        }
        if name == "answer" {
            let pending = args.get("id").and_then(Value::as_u64).and_then(|id| self.pending.borrow_mut().remove(&id));
            if let Some(pending) = pending {
                settle(pending, args.get("accept").and_then(Value::as_bool).unwrap_or(false), args);
            }
            return;
        }
        let Some(web) = self.web() else { return };
        if matches!(name, "back" | "forward" | browser_core::page_history::GO | "reload" | "reloadFromOrigin" | "stop") {
            self.let_go();
        }
        match name {
            "back" if web.can_go_back() => {
                self.shell_history.set(true);
                let step = web.go_back();
                self.loads.borrow_mut().steps(step);
            }
            "forward" if web.can_go_forward() => {
                self.shell_history.set(true);
                let step = web.go_forward();
                self.loads.borrow_mut().steps(step);
            }
            browser_core::page_history::READ => {
                if let Some(back) = browser_core::page_history::read_args(args) {
                    self.emit(browser_core::page_history::LIST, browser_core::page_history::event(back, &web.history_list(back)));
                }
            }
            browser_core::page_history::GO => {
                let target = browser_core::page_history::go_args(args).and_then(|(offset, url)| Some((web.back_forward_list().item_at(offset as isize)?, url)));
                if let Some((item, _)) = target.filter(|(item, url)| item.page_url().as_ref() == Some(url)) {
                    self.shell_history.set(true);
                    let step = web.go_to_item(&item);
                    if step.is_none() {
                        self.shell_history.set(false);
                    }
                    self.loads.borrow_mut().steps(step);
                }
            }
            "reload" | "reloadFromOrigin" => match web.current_url().filter(|u| self.opened_files.borrow().contains(u)) {
                // A new content process needs the opened file's read grant again.
                Some(url) => self.load(&url, Asked::User(None), true),
                None => {
                    self.shell_history.set(true);
                    let started = if name == "reload" { web.reload() } else { web.reload_from_origin() };
                    self.loads.borrow_mut().steps(started.clone());
                    if started.is_none() {
                        self.shell_history.set(false);
                        self.end_pull();
                        let wanted = {
                            let props = self.props.borrow();
                            let url = props.load.as_ref().and_then(|(u, _)| Url::parse(u).ok());
                            let held = |u: &Url| props.site(u) != ShieldLevel::Lockdown && crate::tarn_ext::loads_held(&props.profile);
                            url.filter(|u| !held(u)).map(|u| (props.asked(&u), u, props.file))
                        };
                        if let Some((asked, url, file)) = wanted.filter(|_| web.current_url().is_none()) {
                            self.load(&url, asked, file);
                        }
                    }
                }
            },
            "stop" => {
                if let Some((_, seq)) = self.props.borrow().load.clone() {
                    self.loaded_seq.set(seq);
                }
                web.stop_loading();
            }
            "zoom" => {
                self.zoom.set(zoom::clamp(args.get("factor").and_then(Value::as_f64).unwrap_or(1.0)));
                self.apply_zoom(&web);
            }
            "find" => {
                let text = args.get("text").and_then(Value::as_str).unwrap_or_default();
                self.find.find(&web, &self.context(), text, args.get("backwards").and_then(Value::as_bool).unwrap_or(false));
            }
            "clearFind" => {
                self.find.clear(&web);
            }
            // WebKit has no public way to end the processes it keeps for earlier pages; its private `_clearBackForwardCache` does.
            "dropBackForwardCache" if web.respondsToSelector(sel!(_clearBackForwardCache)) => {
                // SAFETY: the selector exists on this WKWebView (checked above), takes no arguments and returns nothing.
                let _: () = unsafe { msg_send![&**web, _clearBackForwardCache] };
            }
            _ => {}
        }
    }

    pub fn page_finished(&self) {
        if !zoom::is_actual_size(self.zoom.get())
            && let Some(web) = self.web()
        {
            self.apply_zoom(&web);
        }
    }

    fn apply_zoom(&self, web: &WebView) {
        // SAFETY: main thread (marker); the script runs in the shell's isolated world, not the page's.
        let world = unsafe { WKContentWorld::defaultClientWorld(self.mtm) };
        web.evaluate(&NSString::from_str(&zoom::script(self.zoom.get())), None, &world, None);
    }

    fn close(&self) {
        self.closed.set(true);
        self.let_go();
        self.teardown();
        self.decline();
    }
}

fn apply_accent(pull: &UIRefreshControl, accent: Option<[f64; 4]>) {
    let color = accent.map(|[r, g, b, a]| UIColor::colorWithRed_green_blue_alpha(r, g, b, a));
    // SAFETY: main thread (a main-thread-only control); a nil tint restores the default.
    unsafe { pull.setTintColor(color.as_deref()) };
}

fn apply_dark(web: &WebView, dark: bool) {
    web.setOverrideUserInterfaceStyle(if dark { UIUserInterfaceStyle::Dark } else { UIUserInterfaceStyle::Light });
}

pub fn settle(pending: Pending, accept: bool, args: &Value) {
    let field = |name: &str| args.get(name).and_then(Value::as_str);
    match pending {
        Pending::Alert(block) => block.call(()),
        Pending::Confirm(block) => block.call((Bool::new(accept),)),
        Pending::Text(block) => match accept.then(|| NSString::from_str(field("text").unwrap_or_default())) {
            Some(text) => block.call((Retained::as_ptr(&text).cast_mut(),)),
            None => block.call((std::ptr::null_mut(),)),
        },
        Pending::Media(request) => {
            if request.remaining.get() == 0 {
                return;
            }
            request.granted.set(request.granted.get() && accept);
            request.remaining.set(if accept { request.remaining.get() - 1 } else { 0 });
            if request.remaining.get() == 0 {
                request.block.call((if request.granted.get() { WKPermissionDecision::Grant } else { WKPermissionDecision::Deny },));
            }
        }
        Pending::Auth(block) => match (accept, field("user"), field("password")) {
            (true, Some(user), Some(password)) => {
                let credential = NSURLCredential::credentialWithUser_password_persistence(
                    &NSString::from_str(user),
                    &NSString::from_str(password),
                    NSURLCredentialPersistence::ForSession,
                );
                block.call((DISPOSITION_USE, Retained::as_ptr(&credential).cast_mut()));
            }
            _ => block.call((DISPOSITION_REJECT, std::ptr::null_mut())),
        },
    }
}

pub(crate) struct TarnWebView(pub(crate) Rc<Inner>);

impl PageHost for TarnWebView {
    fn view(&self) -> &UIView {
        &self.0.root
    }

    fn set_prop(&mut self, name: &str, value: Option<&Value>) {
        let text = || value.and_then(Value::as_str).unwrap_or_default().to_owned();
        {
            let mut props = self.0.props.borrow_mut();
            match name {
                "profile" => {
                    let profile = text();
                    if props.profile != profile {
                        self.0.levels_change(&props);
                    }
                    props.profile = profile;
                }
                "level" => {
                    let level = ShieldLevel::parse(&text()).unwrap_or(ShieldLevel::Lockdown);
                    if props.level != level {
                        self.0.levels_change(&props);
                    }
                    props.level = level;
                }
                "levels" => {
                    let levels = value.cloned().unwrap_or(Value::Null);
                    if props.levels != levels {
                        self.0.levels_change(&props);
                    }
                    props.levels = levels;
                    if let Some(built) = self.0.built.borrow_mut().as_mut().filter(|b| b.levels != props.levels()) {
                        built.levels = props.levels();
                        crate::ext_view::install_scripts(built, self.0.mtm);
                    }
                }
                "load" => {
                    props.load = value.and_then(|v| Some((v.get("url")?.as_str()?.to_owned(), v.get("seq")?.as_u64()?)));
                    props.opener = value.and_then(|v| v.get("opener")?.as_str().map(str::to_owned));
                    props.file = value.and_then(|v| v.get("file")?.as_bool()).unwrap_or(false);
                    props.adopt = value.and_then(|v| v.get("adopt")?.as_bool()).unwrap_or(false);
                    props.anyway = value.and_then(|v| v.get("anyway")?.as_bool()).unwrap_or(false);
                }
                "tab" => props.tab = text(),
                "active" => props.active = value.and_then(Value::as_bool).unwrap_or(false),
                "dark" => props.dark = value.and_then(Value::as_bool).unwrap_or(false),
                "accent" => {
                    props.accent =
                        value.and_then(Value::as_array).and_then(|c| <[f64; 4]>::try_from(c.iter().map(Value::as_f64).collect::<Option<Vec<_>>>()?).ok());
                    if let Some(pull) = self.0.web().and_then(|web| web.scroll_view().refreshControl()) {
                        apply_accent(&pull, props.accent);
                    }
                    return;
                }
                "splitLinks" => {
                    props.split_links = value.and_then(Value::as_bool).unwrap_or(false);
                    return;
                }
                "youtube" => props.youtube = value.and_then(Value::as_str).map(str::to_owned),
                "inspectable" => {
                    props.inspectable = value.and_then(Value::as_bool).unwrap_or(false);
                    if let Some(built) = self.0.built.borrow().as_ref() {
                        built.web.set_inspectable(props.inspectable && built.level != ShieldLevel::Lockdown);
                    }
                    return;
                }
                "covered" => {
                    props.covered = value.and_then(Value::as_f64).filter(|c| c.is_finite()).map_or(0., |c| c.max(0.));
                    if let Some(built) = self.0.built.borrow().as_ref() {
                        built.web.set_covered(props.covered);
                    }
                    return;
                }
                "pageScale" => {
                    props.page_scale = value.and_then(Value::as_f64).filter(|s| s.is_finite() && *s > 0.0 && *s < 1.0);
                    if let Some(built) = self.0.built.borrow().as_ref() {
                        built.web.set_page_zoom(props.page_scale.unwrap_or(1.0));
                    }
                    return;
                }
                "assistantMenu" => {
                    props.assistant_menu = value.and_then(engine::view_policy::menu_commands);
                    return;
                }
                "searchMenu" => {
                    props.search_menu = value.and_then(Value::as_str).map(str::to_owned);
                    return;
                }
                "lastField" => {
                    let on = value.and_then(Value::as_bool).unwrap_or(false);
                    props.last_field = on;
                    drop(props);
                    return self.0.set_last_field(on);
                }
                "extensionMenu" => {
                    props.extension_menu = value.map(browser_core::tarn_ext::router::PageMenu::from_json).unwrap_or_default();
                    return;
                }
                "browse" => {
                    props.browse = value.and_then(Value::as_bool).unwrap_or(false);
                    return;
                }
                "authRedirect" => {
                    props.auth_redirect = value.and_then(Value::as_str).map(str::to_owned);
                    return;
                }
                "lists" => props.lists = crate::filter_lists::groups(value),
                "styles" => props.styles = crate::scripts::host_map(value).into_iter().filter_map(|(h, v)| Some((h, v.as_str()?.to_owned()))).collect(),
                "themeStyles" => props.theme_styles = value.map(engine::page_scripts::theme_sheets).unwrap_or_default(),
                "siteScripts" => props.site_scripts = value.map(engine::page_scripts::site_scripts_prop).unwrap_or_default(),
                "zaps" => {
                    props.zaps = crate::scripts::host_map(value)
                        .into_iter()
                        .flat_map(|(h, v)| v.as_array().into_iter().flatten().filter_map(Value::as_str).map(|s| (h.clone(), s.to_owned())).collect::<Vec<_>>())
                        .collect()
                }
                "certExceptions" => {
                    props.cert_exceptions.set(engine::cert::Exception::list_from_json(value.unwrap_or(&Value::Null)));
                    return;
                }
                "blocking" => {
                    props.site_rules = browser_core::site::SiteRules::default();
                    props.site_rules.set_from_json(value.unwrap_or(&Value::Null));
                }
                "sortDownloads" => props.sort_downloads = value.and_then(Value::as_bool).unwrap_or(false),
                "safeBrowsing" => {
                    let off = value.and_then(Value::as_bool) == Some(false);
                    self.0.safe_browsing_dirty.set(self.0.safe_browsing_dirty.get() || props.safe_browsing_off != off);
                    props.safe_browsing_off = off;
                }
                _ => return,
            }
        }
        if name == "load"
            && let Some(parked) = adopt(&self.0)
        {
            self.0.close();
            self.0 = parked;
        }
        self.0.schedule();
    }

    fn command(&mut self, name: &str, args: &Value) {
        self.0.command(name, args);
    }
}

impl Drop for TarnWebView {
    fn drop(&mut self) {
        if !PARKED.with_borrow(|p| p.as_ref().is_some_and(|p| Rc::ptr_eq(p, &self.0))) {
            self.0.close();
        }
    }
}

/// How long a page moving from the mini window waits for its new tab.
const PARKED_SECONDS: f64 = 5.;

thread_local! {
    static PARKED: RefCell<Option<Rc<Inner>>> = const { RefCell::new(None) };
}

/// Keeps the mini window's loaded page for Open in Tarn, whose new tab takes it over (`adopt`);
/// a page still loading or at Lockdown is not kept, and one nobody takes is closed.
pub(crate) fn park(inner: &Rc<Inner>) {
    let keep = inner.built.borrow().as_ref().is_some_and(|b| b.level != ShieldLevel::Lockdown && !b.web.is_loading() && b.web.current_url().is_some());
    PARKED.with_borrow_mut(|p| p.take()).inspect(|old| old.close());
    if !keep {
        return;
    }
    inner.root.removeFromSuperview();
    PARKED.with_borrow_mut(|p| *p = Some(Rc::clone(inner)));
    let weak = Rc::downgrade(inner);
    let block = RcBlock::new(move |_: NonNull<NSTimer>| {
        let stale = PARKED.with_borrow_mut(|p| p.take_if(|p| weak.upgrade().is_some_and(|w| Rc::ptr_eq(p, &w))));
        if let Some(stale) = stale {
            stale.close();
        }
    });
    // SAFETY: main thread; the run loop keeps the one-shot timer and its block until it fires.
    unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(PARKED_SECONDS, false, &block) };
}

/// The parked page, re-keyed to `fresh`'s element, when `fresh` loads the same address with
/// `adopt` in the same profile and no stricter level; it then reports to `fresh`'s element.
fn adopt(fresh: &Rc<Inner>) -> Option<Rc<Inner>> {
    let props = fresh.props.borrow().clone();
    let (url, seq) = props.load.clone().filter(|_| props.adopt)?;
    let url = Url::parse(&url).ok()?;
    let parked = PARKED.with_borrow_mut(|p| {
        p.take_if(|p| {
            p.built.borrow().as_ref().is_some_and(|b| {
                b.profile == props.profile
                    && b.level >= props.site(&url)
                    && b.safe_browsing_off == props.safe_browsing_off
                    && b.youtube == props.youtube
                    && b.web.current_url().as_ref() == Some(&url)
            })
        })
    })?;
    *parked.context.borrow_mut() = fresh.context();
    *parked.props.borrow_mut() = props;
    parked.loaded_seq.set(seq);
    let root = &parked.root;
    root.setTranslatesAutoresizingMaskIntoConstraints(true);
    root.setFrame(fresh.root.bounds());
    root.setAutoresizingMask(UIViewAutoresizing::FlexibleWidth | UIViewAutoresizing::FlexibleHeight);
    fresh.root.addSubview(root);
    if let Some(web) = parked.web() {
        parked.emit("committed", web.page());
        parked.emit("finished", web.page());
        parked.emit("tone", json!({ "rgb": web.page_color() }));
    }
    Some(parked)
}

pub(crate) fn inner(context: PageContext) -> Rc<Inner> {
    let mtm = MainThreadMarker::new().expect("components are made on the main thread");
    let inner = Rc::new_cyclic(|weak| Inner {
        mtm,
        context: RefCell::new(context),
        root: crate::page_root::PageRoot::view(mtm, weak.clone()),
        props: RefCell::new(Props::default()),
        built: RefCell::new(None),
        shown: RefCell::default(),
        next: RefCell::default(),
        settling: Cell::default(),
        old_levels: RefCell::new(None),
        keeps_level: Cell::new(false),
        forced_dark: Cell::default(),
        safe_browsing_dirty: Cell::new(false),
        loaded_seq: Cell::new(0),
        scheduled: Cell::new(false),
        compiling: Cell::new(false),
        shell_load: RefCell::new(None),
        shell_file: Cell::new(false),
        opened_files: RefCell::default(),
        loads: RefCell::default(),
        waiting: RefCell::default(),
        wanted: RefCell::default(),
        swiped: Cell::default(),
        downloads_load: Cell::default(),
        asked: RefCell::new(None),
        shell_history: Cell::new(false),
        resend_credit: Cell::new(false),
        find: Rc::default(),
        popups: RefCell::default(),
        popup_notices: RefCell::default(),
        download_notices: RefCell::default(),
        main_load: Cell::new(None),
        showed_page: Cell::new(false),
        downloads: RefCell::default(),
        zoom: Cell::new(1.0),
        pending: RefCell::new(HashMap::new()),
        closed: Cell::new(false),
        dialogs: Cell::new(0),
    });
    crate::transfers::register(&inner);
    crate::tarn_ext::register(&inner);
    inner
}
