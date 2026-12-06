// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `tarn.extpage`: an install's own page (its hidden background page or its popup) served from
//! `tarn-extension://`, with the extension bridge in that page's main frame only.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use block2::{DynBlock, RcBlock};
use engine::tarn_ext::SCHEME;
use nsh_platform_ios::{ComponentContext, Components, NativeComponent};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_foundation::{NSArray, NSData, NSDictionary, NSError, NSHTTPURLResponse, NSObject, NSString, NSURL, NSURLRequest};
use objc2_ui_kit::{UIView, UIViewAutoresizing};
use objc2_web_kit::{
    WKContentRuleList, WKContentRuleListStore, WKContentWorld, WKNavigation, WKNavigationAction, WKNavigationActionPolicy, WKNavigationDelegate,
    WKScriptMessage, WKScriptMessageHandler, WKURLSchemeHandler, WKURLSchemeTask, WKUserContentController, WKUserScript, WKUserScriptInjectionTime,
    WKWebViewConfiguration,
};
use serde_json::{Value, json};
use shield::ShieldLevel;
use shield::rules::builtin_rules;
use url::Url;

use crate::data::{StoreKind, store_kind};
use crate::ext_scripts::{HANDLER, MESSAGE, PAGE_FAILED, POPUP_SIZE, POST, SERVERS, page_script};
use crate::webkit::WebView;
use crate::{stores, tarn_ext};

type ActionHandler = DynBlock<dyn Fn(WKNavigationActionPolicy)>;

#[derive(Clone, Default, PartialEq)]
struct Props {
    profile: String,
    world: String,
    url: String,
    bootstrap: String,
    level: String,
}

struct Built {
    web: Retained<WebView>,
    controller: Retained<WKUserContentController>,
    _delegate: Retained<PageDelegate>,
    _scheme: Retained<SchemeHandler>,
    props: Props,
    lists: Vec<Retained<WKContentRuleList>>,
    /// The built-in list, or the page's own while it may reach servers.
    rules: Retained<WKContentRuleList>,
}

/// The page's own rules in place of the built-in list (`None` keeps that) and its CORS patterns.
type Servers = (Option<String>, Vec<String>);

pub(crate) struct Page {
    mtm: MainThreadMarker,
    context: ComponentContext,
    root: Retained<UIView>,
    props: RefCell<Props>,
    built: RefCell<Option<Built>>,
    compiling: Cell<bool>,
    groups: RefCell<Vec<String>>,
    servers: RefCell<Servers>,
    /// Counts the changes of `servers`, so rules compiled for an older one never replace newer ones.
    changes: Cell<u64>,
    /// The change whose rules are attached; the page loads only while it is the latest.
    attached: Cell<u64>,
    /// What to load once the latest change's rules are attached.
    pending: RefCell<Option<Retained<NSURL>>>,
    /// Messages for the page held until the latest change's rules are attached, in order; they
    /// belong to the document that is showing, so a new document drops them when it commits.
    held: RefCell<Vec<String>>,
}

thread_local! {
    static PAGES: RefCell<Vec<Weak<Page>>> = const { RefCell::new(Vec::new()) };
}

pub(crate) fn each(apply: impl Fn(&Page)) {
    let pages: Vec<Rc<Page>> = PAGES.with_borrow_mut(|p| {
        p.retain(|page| page.strong_count() > 0);
        p.iter().filter_map(Weak::upgrade).collect()
    });
    pages.iter().for_each(|page| apply(page));
}

fn set_cors(web: &WebView, cors: &[String]) {
    if web.respondsToSelector(sel!(_setCORSDisablingPatterns:)) {
        let patterns: Vec<_> = cors.iter().map(|p| NSString::from_str(p)).collect();
        let patterns = NSArray::from_retained_slice(&patterns);
        // SAFETY: main thread; the view answers the selector, which takes an NSArray of NSString and returns nothing.
        let _: () = unsafe { msg_send![web, _setCORSDisablingPatterns: &*patterns] };
    }
}

fn ns_url(url: Option<Retained<NSURL>>) -> Option<Url> {
    url.and_then(|u| u.absoluteString()).and_then(|s| Url::parse(&s.to_string()).ok())
}

impl Page {
    fn origin(&self) -> Option<String> {
        let url = Url::parse(&self.built.borrow().as_ref()?.props.url).ok()?;
        url.host_str().map(str::to_owned)
    }

    pub(crate) fn apply_lists(&self) {
        if let Some(built) = self.built.borrow_mut().as_mut() {
            crate::filter_lists::attach(&built.controller, &mut built.lists, &self.groups.borrow());
        }
    }

    fn update(self: &Rc<Self>) {
        let props = self.props.borrow().clone();
        if self.built.borrow().as_ref().is_some_and(|b| b.props == props) || self.compiling.get() {
            return;
        }
        self.teardown();
        let level = ShieldLevel::parse(&props.level).unwrap_or(ShieldLevel::Lockdown);
        let persistent = matches!(store_kind(&props.profile), StoreKind::Persistent(_));
        let url = Url::parse(&props.url).ok().filter(|u| u.scheme() == SCHEME && u.host_str().is_some());
        let (Some(url), true, false) = (url, persistent, level == ShieldLevel::Lockdown) else { return };
        if props.bootstrap.is_empty() || !props.world.starts_with(engine::tarn_ext::WORLD_PREFIX) {
            return;
        }
        match stores::rule_list(level) {
            Some(list) => self.build(props, &url, &list),
            None => self.compile(level),
        }
    }

    fn compile(self: &Rc<Self>, level: ShieldLevel) {
        // SAFETY: main thread (marker); the default store exists in an app container.
        let Some(store) = (unsafe { WKContentRuleListStore::defaultStore(self.mtm) }) else { return };
        self.compiling.set(true);
        let this = Rc::downgrade(self);
        let done = RcBlock::new(move |list: *mut WKContentRuleList, _error: *mut NSError| {
            // SAFETY: WebKit passes a valid rule list or null, retained for the duration of the call.
            let list = unsafe { Retained::retain(list) };
            let Some(page) = this.upgrade() else { return };
            page.compiling.set(false);
            if let Some(list) = list {
                stores::keep_rule_list(level, list);
                page.update();
            }
        });
        let rules = NSString::from_str(&builtin_rules(&level.policy()));
        let id = NSString::from_str(&format!("tarn.builtin.{}", level.as_str()));
        // SAFETY: main thread; the arguments are valid and WebKit copies the block.
        unsafe { store.compileContentRuleListForIdentifier_encodedContentRuleList_completionHandler(Some(&id), Some(&rules), Some(&done)) };
    }

    fn build(self: &Rc<Self>, props: Props, url: &Url, list: &WKContentRuleList) {
        let mtm = self.mtm;
        let origin = url.host_str().unwrap_or_default().to_owned();
        let scheme = SchemeHandler::new(mtm, props.profile.clone(), origin.clone());
        let delegate = PageDelegate::new(mtm, Rc::downgrade(self));
        let lists = crate::filter_lists::lists(&self.groups.borrow());
        // SAFETY: plain allocations and setters on the main thread; the web view copies the
        // configuration. The page script runs only in this page's main frame on its own origin.
        let configuration = unsafe {
            let controller = WKUserContentController::new(mtm);
            controller.addContentRuleList(list);
            for list in &lists {
                controller.addContentRuleList(list);
            }
            let world = WKContentWorld::pageWorld(mtm);
            let script = WKUserScript::initWithSource_injectionTime_forMainFrameOnly_inContentWorld(
                WKUserScript::alloc(mtm),
                &NSString::from_str(&page_script(&origin, &props.bootstrap)),
                WKUserScriptInjectionTime::AtDocumentStart,
                true,
                &world,
            );
            controller.addUserScript(&script);
            controller.addScriptMessageHandler_contentWorld_name(ProtocolObject::from_ref(&*delegate), &world, &NSString::from_str(HANDLER));
            let configuration = WKWebViewConfiguration::new(mtm);
            configuration.setWebsiteDataStore(&stores::store_for(&props.profile, mtm));
            configuration.setUserContentController(&controller);
            configuration.setApplicationNameForUserAgent(Some(&crate::webkit::safari_application_name(mtm)));
            configuration.setURLSchemeHandler_forURLScheme(Some(ProtocolObject::from_ref(&*scheme)), &NSString::from_str(SCHEME));
            configuration.preferences().setJavaScriptCanOpenWindowsAutomatically(false);
            configuration
        };
        // SAFETY: main thread (marker); the configuration copied the controller, and this getter returns that copy.
        let controller = unsafe { configuration.userContentController() };
        let web = WebView::init_with(WebView::alloc(mtm), self.root.bounds(), &configuration);
        web.setAutoresizingMask(UIViewAutoresizing::FlexibleWidth | UIViewAutoresizing::FlexibleHeight);
        web.set_navigation_delegate(Some(ProtocolObject::from_ref(&*delegate)));
        self.root.addSubview(&web);
        *self.built.borrow_mut() = Some(Built { web, controller, _delegate: delegate, _scheme: scheme, props, lists, rules: list.retain() });
        self.apply_servers();
        *self.pending.borrow_mut() = NSURL::URLWithString(&NSString::from_str(url.as_str()));
        self.load_pending();
    }

    fn set_servers(self: &Rc<Self>, servers: Servers) {
        if *self.servers.borrow() == servers && servers.0.is_some() {
            return;
        }
        *self.servers.borrow_mut() = servers;
        self.apply_servers();
    }

    /// Gives the built page its servers: until its own rules are attached it reads nothing across
    /// origins and keeps at least the built-in list; if they fail to compile, the page closes.
    fn apply_servers(self: &Rc<Self>) {
        let (rules, cors) = self.servers.borrow().clone();
        let level = {
            let mut built = self.built.borrow_mut();
            let Some(built) = built.as_mut() else { return };
            set_cors(&built.web, &[]);
            ShieldLevel::parse(&built.props.level).unwrap_or(ShieldLevel::Lockdown)
        };
        let change = self.changes.get() + 1;
        self.changes.set(change);
        let Some(builtin) = stores::rule_list(level) else { return self.failed() };
        self.attach(&builtin);
        let Some(json) = rules else { return self.attached(change, &cors) };
        // SAFETY: main thread (marker); the default store exists in an app container.
        let Some(store) = (unsafe { WKContentRuleListStore::defaultStore(self.mtm) }) else { return self.failed() };
        let this = Rc::downgrade(self);
        let done = RcBlock::new(move |list: *mut WKContentRuleList, _error: *mut NSError| {
            // SAFETY: WebKit passes a valid rule list or null, retained for the duration of the call.
            let list = unsafe { Retained::retain(list) };
            let Some(page) = this.upgrade().filter(|p| p.changes.get() == change) else { return };
            match list {
                Some(list) => {
                    page.attach(&list);
                    page.attached(change, &cors);
                }
                None => page.failed(),
            }
        });
        let id = format!("tarn.page.{}.{:016x}", self.origin().unwrap_or_default(), crate::scripts::fnv(&json));
        // SAFETY: main thread; the arguments are valid and WebKit copies the block.
        unsafe {
            store.compileContentRuleListForIdentifier_encodedContentRuleList_completionHandler(
                Some(&NSString::from_str(&id)),
                Some(&NSString::from_str(&json)),
                Some(&done),
            );
        }
    }

    /// Puts `list` in place of the page's rules, adding it before the old one goes.
    fn attach(&self, list: &WKContentRuleList) {
        let mut built = self.built.borrow_mut();
        let Some(built) = built.as_mut() else { return };
        // SAFETY: main thread; both lists are live and the controller is the view's own.
        unsafe {
            if built.rules.identifier() == list.identifier() {
                return;
            }
            built.controller.addContentRuleList(list);
            built.controller.removeContentRuleList(&built.rules);
        }
        built.rules = list.retain();
    }

    /// The rules of `change` are attached: the page may read across origins and load what waits.
    fn attached(&self, change: u64, cors: &[String]) {
        self.attached.set(change);
        if let Some(built) = self.built.borrow().as_ref() {
            set_cors(&built.web, cors);
            self.held.take().iter().for_each(|script| self.evaluate(built, script));
        }
        self.load_pending();
    }

    fn load_pending(&self) {
        if self.attached.get() != self.changes.get() {
            return;
        }
        let built = self.built.borrow();
        let (Some(built), Some(url)) = (built.as_ref(), self.pending.take()) else { return };
        built.web.load_request(&NSURLRequest::requestWithURL(&url));
    }

    /// The page's rules could not be attached: nothing loads and the page closes.
    fn failed(&self) {
        if self.built.borrow().is_none() {
            return;
        }
        self.teardown();
        self.context.emit(PAGE_FAILED, json!({}));
    }

    fn teardown(&self) {
        self.pending.take();
        self.held.take();
        if let Some(old) = self.built.borrow_mut().take() {
            // SAFETY: main thread; the handler was added under this name in the page world.
            unsafe { old.controller.removeScriptMessageHandlerForName_contentWorld(&NSString::from_str(HANDLER), &WKContentWorld::pageWorld(self.mtm)) };
            old.web.set_navigation_delegate(None);
            old.web.stop_loading();
            old.web.removeFromSuperview();
        }
    }

    fn message(&self, message: &WKScriptMessage) {
        // SAFETY: WebKit passes a live message on the main thread; its frame is valid during the call.
        let (body, main, origin) = unsafe {
            let frame = message.frameInfo();
            let origin = frame.securityOrigin();
            (message.body(), frame.isMainFrame(), (origin.protocol().to_string(), origin.host().to_string()))
        };
        if !main || origin.0 != SCHEME || Some(origin.1) != self.origin() {
            return;
        }
        let Some(json) = body.downcast_ref::<NSString>().map(|s| s.to_string()).filter(|j| j.len() <= tarn_ext::MAX_MESSAGE_BYTES) else { return };
        let world = self.built.borrow().as_ref().map(|b| b.props.world.clone()).unwrap_or_default();
        self.context.emit(MESSAGE, json!({ "world": world, "frame": 0, "json": json }));
    }

    fn post(&self, args: &Value) {
        let built = self.built.borrow();
        let Some(built) = built.as_ref() else { return };
        if args.get("world").and_then(Value::as_str) != Some(built.props.world.as_str()) {
            return;
        }
        let Some(json) = args.get("json").and_then(Value::as_str) else { return };
        let script = engine::tarn_ext::reply(None, json);
        if self.attached.get() != self.changes.get() {
            return self.held.borrow_mut().push(script);
        }
        self.evaluate(built, &script);
    }

    /// Tells the shell how large the page asks to be (`page_scripts::POPUP_SIZE_SCRIPT`).
    fn measure(&self) {
        let built = self.built.borrow();
        let Some(built) = built.as_ref() else { return };
        let context = self.context.clone();
        // SAFETY: main thread (marker); the script runs in the shell's isolated world, not the page's.
        let world = unsafe { WKContentWorld::defaultClientWorld(self.mtm) };
        let block = RcBlock::new(move |value: *mut AnyObject, _error: *mut NSError| {
            // SAFETY: WebKit passes the script's result, or null, on the main thread for the duration of the call.
            let text = unsafe { value.as_ref() }.and_then(|v| v.downcast_ref::<NSString>()).map(|s| s.to_string()).unwrap_or_default();
            context.emit(POPUP_SIZE, json!({ "text": text }));
        });
        built.web.call_async(&NSString::from_str(engine::page_scripts::POPUP_SIZE_SCRIPT), None, None, &world, Some(&block));
    }

    fn evaluate(&self, built: &Built, script: &str) {
        // SAFETY: main thread (marker); the extension's own page runs in the page world.
        let world = unsafe { WKContentWorld::pageWorld(self.mtm) };
        built.web.evaluate(&NSString::from_str(script), None, &world, None);
    }
}

fn servers(value: Option<&Value>) -> Servers {
    let rules = value.and_then(|v| v.get("rules")).and_then(Value::as_str).map(str::to_owned);
    let cors = value.and_then(|v| v.get("cors")).and_then(Value::as_array).map(|c| c.iter().filter_map(Value::as_str).map(str::to_owned).collect());
    (rules, cors.unwrap_or_default())
}

pub(crate) struct DelegateState {
    page: Weak<Page>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "TarnExtensionPageDelegate"]
    #[ivars = DelegateState]
    pub(crate) struct PageDelegate;

    unsafe impl NSObjectProtocol for PageDelegate {}

    unsafe impl WKNavigationDelegate for PageDelegate {
        #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
        fn decide(&self, _web: &WebView, action: &WKNavigationAction, handler: &ActionHandler) {
            // SAFETY: WebKit hands over a live navigation action on the main thread.
            let (main, url) = unsafe { (action.targetFrame().is_none_or(|f| f.isMainFrame()), ns_url(action.request().URL())) };
            let origin = self.ivars().page.upgrade().and_then(|p| p.origin());
            let allowed = origin.zip(url).is_some_and(|(origin, url)| engine::tarn_ext::page_loads(&url, &origin, main));
            handler.call((if allowed { WKNavigationActionPolicy::Allow } else { WKNavigationActionPolicy::Cancel },));
        }

        #[unsafe(method(webView:didCommitNavigation:))]
        fn committed(&self, _web: &WebView, _navigation: Option<&WKNavigation>) {
            if let Some(page) = self.ivars().page.upgrade() {
                page.held.take();
            }
        }

        #[unsafe(method(webView:didFinishNavigation:))]
        fn finished(&self, _web: &WebView, _navigation: Option<&WKNavigation>) {
            if let Some(page) = self.ivars().page.upgrade() {
                page.measure();
            }
        }
    }

    unsafe impl WKScriptMessageHandler for PageDelegate {
        #[unsafe(method(userContentController:didReceiveScriptMessage:))]
        fn received(&self, _controller: &WKUserContentController, message: &WKScriptMessage) {
            if let Some(page) = self.ivars().page.upgrade() {
                page.message(message);
            }
        }
    }
);

impl PageDelegate {
    fn new(mtm: MainThreadMarker, page: Weak<Page>) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(DelegateState { page });
        // SAFETY: NSObject's designated initializer on a freshly allocated instance.
        unsafe { msg_send![super(this), init] }
    }
}

pub(crate) struct SchemeState {
    store: String,
    origin: String,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "TarnExtensionSchemeHandler"]
    #[ivars = SchemeState]
    pub(crate) struct SchemeHandler;

    unsafe impl NSObjectProtocol for SchemeHandler {}

    unsafe impl WKURLSchemeHandler for SchemeHandler {
        #[unsafe(method(webView:startURLSchemeTask:))]
        fn start(&self, _web: &WebView, task: &ProtocolObject<dyn WKURLSchemeTask>) {
            self.serve(task);
        }

        #[unsafe(method(webView:stopURLSchemeTask:))]
        fn stop(&self, _web: &WebView, _task: &ProtocolObject<dyn WKURLSchemeTask>) {}
    }
);

impl SchemeHandler {
    fn new(mtm: MainThreadMarker, store: String, origin: String) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(SchemeState { store, origin });
        // SAFETY: NSObject's designated initializer on a freshly allocated instance.
        unsafe { msg_send![super(this), init] }
    }

    /// Answers the task at once with the bytes the profile's resolver gives for its URL, for the
    /// page's own origin only.
    fn serve(&self, task: &ProtocolObject<dyn WKURLSchemeTask>) {
        // SAFETY: WebKit hands over a live task on the main thread.
        let ns = unsafe { task.request() }.URL();
        let url = ns_url(ns.clone()).filter(|u| u.host_str() == Some(self.ivars().origin.as_str()));
        let resource = url.as_ref().zip(tarn_ext::resources(&self.ivars().store)).map(|(url, resources)| resources(url));
        let response = ns.zip(resource.as_ref()).and_then(|(ns, r)| {
            let mut keys = vec![NSString::from_str("Content-Type"), NSString::from_str("X-Content-Type-Options")];
            let mut values = vec![NSString::from_str(r.mime), NSString::from_str("nosniff")];
            if let Some(csp) = r.csp {
                keys.push(NSString::from_str("Content-Security-Policy"));
                values.push(NSString::from_str(csp));
            }
            let headers = NSDictionary::from_slices(&keys.iter().map(|k| &**k).collect::<Vec<_>>(), &values.iter().map(|v| &**v).collect::<Vec<_>>());
            NSHTTPURLResponse::initWithURL_statusCode_HTTPVersion_headerFields(
                NSHTTPURLResponse::alloc(),
                &ns,
                isize::try_from(r.status).unwrap_or(500),
                Some(&NSString::from_str("HTTP/1.1")),
                Some(&headers),
            )
        });
        // SAFETY: the task is live until it is finished or failed, each called once here on the main thread.
        unsafe {
            match (response, resource) {
                (Some(response), Some(resource)) => {
                    task.didReceiveResponse(&response);
                    task.didReceiveData(&NSData::from_vec(resource.body));
                    task.didFinish();
                }
                _ => task.didFailWithError(&NSError::errorWithDomain_code_userInfo(&NSString::from_str("NSURLErrorDomain"), -1100, None)),
            }
        }
    }
}

struct TarnExtPage(Rc<Page>);

impl NativeComponent for TarnExtPage {
    fn view(&self) -> &UIView {
        &self.0.root
    }

    fn set_prop(&mut self, name: &str, value: Option<&Value>) {
        if name == "lists" {
            *self.0.groups.borrow_mut() = crate::filter_lists::groups(value);
            return self.0.apply_lists();
        }
        if name == SERVERS {
            return self.0.set_servers(servers(value));
        }
        let text = value.and_then(Value::as_str).unwrap_or_default().to_owned();
        {
            let mut props = self.0.props.borrow_mut();
            match name {
                "profile" => props.profile = text,
                "world" => props.world = text,
                "url" => props.url = text,
                "bootstrap" => props.bootstrap = text,
                "level" => props.level = text,
                _ => return,
            }
        }
        self.0.update();
    }

    fn command(&mut self, name: &str, args: &Value) {
        match name {
            POST => self.0.post(args),
            SERVERS => self.0.set_servers(servers(Some(args))),
            _ => {}
        }
    }
}

impl Drop for TarnExtPage {
    fn drop(&mut self) {
        self.0.teardown();
    }
}

pub fn register(components: &Components) {
    components.register(
        "tarn.extpage",
        Rc::new(|context: ComponentContext| -> Box<dyn NativeComponent> {
            let mtm = MainThreadMarker::new().expect("components are made on the main thread");
            let page = Rc::new(Page {
                mtm,
                context,
                root: UIView::new(mtm),
                props: RefCell::new(Props::default()),
                built: RefCell::new(None),
                compiling: Cell::new(false),
                groups: RefCell::default(),
                servers: RefCell::default(),
                changes: Cell::new(0),
                attached: Cell::new(0),
                pending: RefCell::default(),
                held: RefCell::default(),
            });
            PAGES.with_borrow_mut(|p| p.push(Rc::downgrade(&page)));
            Box::new(TarnExtPage(page))
        }),
    );
}
