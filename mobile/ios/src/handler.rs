// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::ffi::c_void;
use std::ptr::NonNull;
use std::rc::{Rc, Weak};
use std::time::Instant;

use block2::{DynBlock, RcBlock};
use engine::cert::{Problem, bounded_chain};
use engine::view_policy;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool, NSObjectProtocol, ProtocolObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_core_foundation::{CFArray, CFData, CFError, CFRetained, CGRect};
use objc2_foundation::{
    NSArray, NSDictionary, NSError, NSHTTPURLResponse, NSInteger, NSObject, NSString, NSTimer, NSURL, NSURLAuthenticationChallenge, NSURLCredential,
    NSURLProtectionSpace,
};
use objc2_ui_kit::{
    UIAction, UIContextMenuConfiguration, UIGestureRecognizer, UIGestureRecognizerDelegate, UIGestureRecognizerState, UIMenu, UIMenuBuilder, UIMenuElement,
    UIMenuElementAttributes, UIMenuElementState, UIMenuOptions, UIMenuRoot, UIMenuSystem, UIPinchGestureRecognizer, UIResponder, UIScrollView, UIView,
};
use objc2_web_kit::{
    WKDownload, WKFrameInfo, WKMediaCaptureType, WKNavigation, WKNavigationAction, WKNavigationActionPolicy, WKNavigationDelegate, WKNavigationResponse,
    WKNavigationResponsePolicy, WKNavigationType, WKPermissionDecision, WKSecurityOrigin, WKUIDelegate, WKWebViewConfiguration, WKWebpagePreferences,
    WKWindowFeatures,
};
use serde_json::json;
use shield::ShieldLevel;
use url::Url;

use crate::component::{DISPOSITION_REJECT, DISPOSITION_USE, Frame, Inner, MediaRequest, Pending, settle};
use crate::webkit::WebView;

const SETTLED_SECONDS: f64 = 0.1;

pub struct State {
    inner: Weak<Inner>,
    level: ShieldLevel,
    scrolled: Cell<Option<((f32, bool), Instant)>>,
    /// The pinch under way began with a zoomable page at its minimum zoom.
    pinch_armed: Cell<bool>,
}

#[link(name = "Security", kind = "framework")]
unsafe extern "C" {
    fn SecTrustSetNetworkFetchAllowed(trust: *const c_void, allowed: bool) -> i32;
    fn SecTrustEvaluateWithError(trust: *const c_void, error: *mut *mut CFError) -> bool;
    fn SecTrustCopyCertificateChain(trust: *const c_void) -> *mut CFArray;
    fn SecCertificateCopyData(certificate: *const c_void) -> *mut CFData;
}

type ActionHandler = DynBlock<dyn Fn(WKNavigationActionPolicy, NonNull<WKWebpagePreferences>)>;
type ResponseHandler = DynBlock<dyn Fn(WKNavigationResponsePolicy)>;
type AuthHandler = DynBlock<dyn Fn(NSInteger, *mut NSURLCredential)>;

const DISPOSITION_DEFAULT: NSInteger = 1;
pub(crate) const CANCELLED: [(&str, isize); 2] = [("NSURLErrorDomain", -999), ("WebKitErrorDomain", 102)];
const SERVER_TRUST: &str = "NSURLAuthenticationMethodServerTrust";
const PASSWORD_METHODS: [&str; 3] = ["NSURLAuthenticationMethodHTTPBasic", "NSURLAuthenticationMethodHTTPDigest", "NSURLAuthenticationMethodNTLM"];

fn ns_url(url: Option<Retained<NSURL>>) -> Option<Url> {
    url.and_then(|u| u.absoluteString()).and_then(|s| Url::parse(&s.to_string()).ok())
}

/// Whether a frame inside the page started the navigation; its request for another app never opens (S6).
pub(crate) fn from_frame(action: &WKNavigationAction) -> bool {
    // SAFETY: main-thread reads of the live action and its source frame.
    unsafe { action.sourceFrame().is_some_and(|f| !f.isMainFrame()) }
}

/// The address of the frame inside the page that started the navigation, if one did.
fn frame_of(action: &WKNavigationAction) -> Option<Url> {
    // SAFETY: a main-thread read of the live action's source frame.
    from_frame(action).then(|| unsafe { action.sourceFrame() }.and_then(|f| frame_origin(&f)).unwrap_or_else(crate::rebuild::blank))
}

/// The page a main-frame navigation comes from: the one `shown`, or a frame in it that is less trusted.
pub(crate) fn page_of(action: &WKNavigationAction, shown: Url) -> Url {
    match frame_of(action) {
        Some(frame) => crate::loads::asking(frame, shown),
        None => shown,
    }
}

/// Whether `action` sends a form again (`rebuild::resends`).
pub(crate) fn resends(action: &WKNavigationAction) -> bool {
    // SAFETY: main-thread reads of the live action and its request.
    let (kind, method) = unsafe { (action.navigationType(), action.request().HTTPMethod()) };
    crate::rebuild::resends(crate::rebuild::by_page(), kind == WKNavigationType::FormResubmitted, method.map(|m| m.to_string()).as_deref())
}

fn navigation_id(navigation: Option<&WKNavigation>) -> usize {
    navigation.map_or(0, |n| n as *const WKNavigation as usize)
}

fn frame_origin(frame: &WKFrameInfo) -> Option<Url> {
    // SAFETY: WebKit passes a live frame on the main thread.
    let origin = unsafe { frame.securityOrigin() };
    security_origin(&origin)
}

pub(crate) fn security_origin(origin: &WKSecurityOrigin) -> Option<Url> {
    // SAFETY: plain getters of a live origin on the main thread.
    let (scheme, host, port) = unsafe { (origin.protocol().to_string(), origin.host().to_string(), origin.port()) };
    let port = if port > 0 { format!(":{port}") } else { String::new() };
    Url::parse(&format!("{scheme}://{host}{port}/")).ok()
}

define_class!(
    // SAFETY: a WKWebView that only adds entries to the menus UIKit builds for it; it has no ivars.
    #[unsafe(super(WebView, UIView, UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "TarnPageWebView"]
    pub struct PageWebView;

    unsafe impl NSObjectProtocol for PageWebView {}

    impl PageWebView {
        // A selection's edit menu gains Ask Assistant about Selection and the Ask Assistant to
        // submenu where the shell set the commands for this page; each reads the selection.
        #[unsafe(method(buildMenuWithBuilder:))]
        fn build_menu(&self, builder: &ProtocolObject<dyn UIMenuBuilder>) {
            // SAFETY: UIKit's own entries first, with the builder it passed, as the method expects.
            let _: () = unsafe { msg_send![super(self), buildMenuWithBuilder: builder] };
            let mtm = self.mtm();
            if *builder.system() != *UIMenuSystem::contextSystem(mtm) {
                return;
            }
            // SAFETY: main-thread queries of the view itself.
            let can = |action: Sel| -> bool { unsafe { msg_send![self, canPerformAction: action, withSender: None::<&AnyObject>] } };
            // WebKit offers Copy only over a selected range, and Cut, Paste or Select only in an
            // editable field; UIKit has no other public test for one.
            let selected = can(sel!(copy:));
            let editable = can(sel!(cut:)) || can(sel!(paste:)) || can(sel!(select:));
            if !selected && !editable {
                return;
            }
            // SAFETY: main-thread read of the view's own UI delegate, a `Handler` or nil.
            let delegate: Option<Retained<AnyObject>> = unsafe { msg_send![self, UIDelegate] };
            let Some(inner) = delegate.and_then(|d| d.downcast::<Handler>().ok()).and_then(|h| h.inner()) else { return };
            let page = inner.web().and_then(|web| inner.page_shown(&web));
            let ctx = engine::tarn_ext::MenuContext { page, selection: Some(String::new()), ..Default::default() };
            let mut items: Vec<Retained<UIMenuElement>> = editable.then(|| snippet_element(&inner, mtm)).into_iter().collect();
            if selected {
                items.extend(search_element(&inner, mtm));
                items.extend(assistant_elements(&inner, mtm));
                items.extend(extension_elements(&inner, &ctx, mtm));
            }
            if items.is_empty() {
                return;
            }
            let menu = UIMenu::menuWithTitle_image_identifier_options_children(&NSString::new(), None, None, UIMenuOptions::DisplayInline, &NSArray::from_retained_slice(&items), mtm);
            // SAFETY: `UIMenuRoot` is UIKit's constant identifier of every menu's root.
            builder.insertChildMenu_atEndOfMenuForIdentifier(&menu, unsafe { UIMenuRoot });
        }
    }
);

fn snippet_element(inner: &Rc<Inner>, mtm: MainThreadMarker) -> Retained<UIMenuElement> {
    let inner = Rc::downgrade(inner);
    let insert = RcBlock::new(move |_: NonNull<UIAction>| {
        if let Some(inner) = inner.upgrade() {
            inner.emit("insertSnippet", serde_json::Value::Null);
        }
    });
    // SAFETY: the handler is a valid block, which UIKit copies; no image or identifier.
    let action = unsafe {
        UIAction::actionWithTitle_image_identifier_handler(&NSString::from_str(view_policy::INSERT_SNIPPET), None, None, RcBlock::as_ptr(&insert), mtm)
    };
    Retained::into_super(action)
}

/// Search with the chosen engine; not at Lockdown, where Tarn does not read the page.
fn search_element(inner: &Rc<Inner>, mtm: MainThreadMarker) -> Option<Retained<UIMenuElement>> {
    let title = inner.props.borrow().search_menu.clone().filter(|_| !inner.locked())?;
    let inner = Rc::downgrade(inner);
    let search = RcBlock::new(move |_: NonNull<UIAction>| {
        if let Some(inner) = inner.upgrade() {
            inner.search_selection();
        }
    });
    // SAFETY: the handler is a valid block, which UIKit copies; no image or identifier.
    let action = unsafe { UIAction::actionWithTitle_image_identifier_handler(&NSString::from_str(&title), None, None, RcBlock::as_ptr(&search), mtm) };
    Some(Retained::into_super(action))
}

/// Ask Assistant about Selection and its commands, where the tab's page may be shared with it.
fn assistant_elements(inner: &Rc<Inner>, mtm: MainThreadMarker) -> Vec<Retained<UIMenuElement>> {
    let Some(commands) = inner.props.borrow().assistant_menu.clone() else { return Vec::new() };
    let action = |title: &str, command: Option<String>| -> Retained<UIMenuElement> {
        let inner = Rc::downgrade(inner);
        let ask = RcBlock::new(move |_: NonNull<UIAction>| {
            if let Some(inner) = inner.upgrade() {
                inner.ask_selection(command.clone());
            }
        });
        // SAFETY: the handler is a valid block, which UIKit copies; no image or identifier.
        let action = unsafe { UIAction::actionWithTitle_image_identifier_handler(&NSString::from_str(title), None, None, RcBlock::as_ptr(&ask), mtm) };
        Retained::into_super(action)
    };
    let mut items = vec![action(view_policy::ASK_SELECTION, None)];
    if !commands.is_empty() {
        let children: Vec<Retained<UIMenuElement>> = commands.into_iter().map(|name| action(&name.clone(), Some(name))).collect();
        let sub = UIMenu::menuWithTitle_children(&NSString::from_str(view_policy::ASSISTANT_COMMANDS), &NSArray::from_retained_slice(&children), mtm);
        items.push(Retained::into_super(sub));
    }
    items
}

/// What the tab's extensions add to a menu opened at `ctx`, a submenu per extension. UIKit menus
/// have no separators; a separator entry is left out.
fn extension_elements(inner: &Rc<Inner>, ctx: &engine::tarn_ext::MenuContext, mtm: MainThreadMarker) -> Vec<Retained<UIMenuElement>> {
    if inner.locked() {
        return Vec::new();
    }
    let groups = inner.props.borrow().extension_menu.entries(ctx);
    let choices = engine::tarn_ext::menu_choices(&groups);
    let mut base = 0;
    let mut out = Vec::new();
    for (_, name, entries) in &groups {
        let children = extension_children(inner, entries, None, (&choices[base..], ctx), mtm);
        base += entries.len();
        out.push(Retained::into_super(UIMenu::menuWithTitle_children(&NSString::from_str(name), &NSArray::from_retained_slice(&children), mtm)));
    }
    out
}

fn extension_children(
    inner: &Rc<Inner>,
    entries: &[engine::tarn_ext::MenuEntry],
    parent: Option<usize>,
    (choices, ctx): (&[(String, String)], &engine::tarn_ext::MenuContext),
    mtm: MainThreadMarker,
) -> Vec<Retained<UIMenuElement>> {
    use engine::tarn_ext::MenuKind;
    let shown = engine::tarn_ext::menu_children(entries, parent).into_iter().filter(|at| entries[*at].kind != MenuKind::Separator);
    shown
        .map(|at| {
            let entry = &entries[at];
            let title = NSString::from_str(&entry.title);
            if engine::tarn_ext::has_children(entries, at) {
                let below = extension_children(inner, entries, Some(at), (choices, ctx), mtm);
                return Retained::into_super(UIMenu::menuWithTitle_children(&title, &NSArray::from_retained_slice(&below), mtm));
            }
            let (weak, (install, id), ctx) = (Rc::downgrade(inner), choices[at].clone(), ctx.clone());
            let choose = RcBlock::new(move |_: NonNull<UIAction>| {
                if let Some(inner) = weak.upgrade() {
                    inner.extension_menu(install.clone(), id.clone(), ctx.clone());
                }
            });
            // SAFETY: the handler is a valid block, which UIKit copies; no image or identifier.
            let action = unsafe { UIAction::actionWithTitle_image_identifier_handler(&title, None, None, RcBlock::as_ptr(&choose), mtm) };
            if matches!(entry.kind, MenuKind::Checkbox | MenuKind::Radio) && entry.checked {
                action.setState(UIMenuElementState::On);
            }
            if !entry.enabled {
                action.setAttributes(UIMenuElementAttributes::Disabled);
            }
            Retained::into_super(action)
        })
        .collect()
}

impl PageWebView {
    pub(crate) fn make(mtm: MainThreadMarker, frame: CGRect, configuration: &WKWebViewConfiguration) -> Retained<WebView> {
        // SAFETY: WKWebView's designated initializer, on the main thread (marker); the subclass adds no ivars.
        let web: Retained<Self> = unsafe { msg_send![Self::alloc(mtm), initWithFrame: frame, configuration: configuration] };
        Retained::into_super(web)
    }
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "TarnWebViewHandler"]
    #[ivars = State]
    pub struct Handler;

    unsafe impl NSObjectProtocol for Handler {}

    unsafe impl WKNavigationDelegate for Handler {
        #[unsafe(method(webView:decidePolicyForNavigationAction:preferences:decisionHandler:))]
        fn decide_action(&self, web: &WebView, action: &WKNavigationAction, preferences: &WKWebpagePreferences, handler: &ActionHandler) {
            let policy = match self.inner() {
                Some(inner) => {
                    let policy = inner.decide(web, action, preferences, self.ivars().level);
                    // SAFETY: plain property reads on the live navigation action and its frame, on the main thread.
                    let main = unsafe { action.targetFrame().is_none_or(|f| f.isMainFrame()) };
                    if policy != WKNavigationActionPolicy::Allow {
                        if main {
                            inner.end_popup();
                            // SAFETY: the request of a live navigation action, read on the main thread.
                            let (tag, url) = unsafe { (action.request().timeoutInterval(), action.request().URL()) };
                            let own = inner.loads.borrow_mut().stopped(tag, ns_url(url).as_ref());
                            if own { inner.let_go() } else { inner.page_refused() }
                            inner.end_pull();
                        }
                    } else if main && resends(action) {
                        // SAFETY: the request of a live navigation action, read on the main thread.
                        let url = ns_url(unsafe { action.request() }.URL());
                        let (handler, preferences, web, action, weak) = (handler.copy(), preferences.retain(), web.retain(), action.retain(), Rc::downgrade(&inner));
                        let reply = RcBlock::new(move |send: Bool| {
                            let alive = weak.upgrade();
                            if let Some(i) = alive.as_ref().filter(|_| !send.as_bool()) {
                                i.end_pull();
                                i.cancelled();
                            }
                            let inner = alive.filter(|_| send.as_bool());
                            if inner.as_ref().is_some_and(|i| i.defer_frame(&web, &action, &preferences, &handler)) {
                                return;
                            }
                            let policy = if inner.is_some() { WKNavigationActionPolicy::Allow } else { WKNavigationActionPolicy::Cancel };
                            handler.call((policy, NonNull::from(&*preferences)));
                        });
                        inner.ask("resend form", url, json!({}), Pending::Confirm(reply), false);
                        return;
                    } else if inner.defer_frame(web, action, preferences, handler) {
                        if main {
                            inner.expect_start();
                        }
                        return;
                    }
                    if main {
                        inner.expect_start();
                    }
                    policy
                }
                None => WKNavigationActionPolicy::Cancel,
            };
            handler.call((policy, NonNull::from(preferences)));
        }

        #[unsafe(method(webView:decidePolicyForNavigationResponse:decisionHandler:))]
        fn decide_response(&self, _web: &WebView, response: &WKNavigationResponse, handler: &ResponseHandler) {
            let browse = self.inner().is_none_or(|i| i.props.borrow().browse);
            let download = is_download(response);
            // SAFETY: a plain property read on the live response, on the main thread.
            let refused = download && !unsafe { response.isForMainFrame() };
            if let Some(inner) = self.inner().filter(|_| refused) {
                inner.frame_download_refused();
            }
            let policy = match download {
                true if browse || refused => WKNavigationResponsePolicy::Cancel,
                true => WKNavigationResponsePolicy::Download,
                false => WKNavigationResponsePolicy::Allow,
            };
            // SAFETY: a plain property read on the live response, on the main thread.
            let main = unsafe { response.isForMainFrame() };
            if let Some(inner) = self.inner().filter(|_| main) {
                inner.answered(policy == WKNavigationResponsePolicy::Allow && !is_empty(response), policy == WKNavigationResponsePolicy::Download);
            }
            handler.call((policy,));
        }

        #[unsafe(method(webView:didStartProvisionalNavigation:))]
        fn did_start_provisional(&self, web: &WebView, navigation: Option<&WKNavigation>) {
            if let Some(inner) = self.inner() {
                let url = web.current_url();
                inner.loads.borrow_mut().started(navigation.map(|n| n.retain()), url.as_ref());
                inner.main_load.set(Some(navigation_id(navigation)));
            }
            self.emit("started", json!({}));
        }

        #[unsafe(method(webView:didCommitNavigation:))]
        fn did_commit(&self, web: &WebView, navigation: Option<&WKNavigation>) {
            if let Some(inner) = self.inner() {
                inner.restarts(navigation.map(|n| n.retain()).as_ref(), false);
            }
            self.settle(navigation, true);
            if let Some(inner) = self.inner() {
                inner.committed();
                inner.emit("committed", inner.page(web));
            }
            self.keep_clear();
        }

        #[unsafe(method(webView:didFinishNavigation:))]
        fn did_finish(&self, web: &WebView, _navigation: Option<&WKNavigation>) {
            if let Some(inner) = self.inner() {
                inner.loads.borrow_mut().settled();
                inner.page_finished();
            }
            self.emit("finished", self.inner().filter(|i| i.main_load.get().is_some()).map_or_else(|| web.page(), |i| i.page(web)));
            self.keep_clear();
        }

        #[unsafe(method(webView:didFailProvisionalNavigation:withError:))]
        fn did_fail_provisional(&self, web: &WebView, navigation: Option<&WKNavigation>, error: &NSError) {
            let id = navigation.map(|n| n.retain());
            let restarts = self.inner().is_some_and(|inner| inner.restarts(id.as_ref(), cancelled(error)));
            let load = self.inner().and_then(|inner| inner.load_of(id.as_ref()));
            self.settle(navigation, false);
            if let Some(inner) = self.inner() {
                inner.not_committed(web);
                inner.end_popup();
            }
            if restarts {
                return;
            }
            self.failed(web, error, load);
        }

        #[unsafe(method(webView:didFailNavigation:withError:))]
        fn did_fail(&self, web: &WebView, _navigation: Option<&WKNavigation>, error: &NSError) {
            if let Some(inner) = self.inner() {
                inner.loads.borrow_mut().settled();
            }
            self.failed(web, error, None);
        }

        #[unsafe(method(webViewWebContentProcessDidTerminate:))]
        fn terminated(&self, _web: &WebView) {
            if let Some(inner) = self.inner() {
                inner.let_go();
                if crate::rebuild::by_page() {
                    inner.decline();
                    inner.loads.borrow_mut().emptied();
                    inner.emit("emptied", json!({}));
                }
            }
            self.emit("crashed", serde_json::Value::Null);
        }

        #[unsafe(method(webView:didReceiveAuthenticationChallenge:completionHandler:))]
        fn challenge(&self, web: &WebView, challenge: &NSURLAuthenticationChallenge, handler: &AuthHandler) {
            let space = challenge.protectionSpace();
            let method = space.authenticationMethod().to_string();
            let failures = u32::try_from(challenge.previousFailureCount()).unwrap_or(u32::MAX);
            let origin = space.protocol().and_then(|scheme| Url::parse(&format!("{scheme}://{}:{}/", space.host(), space.port())).ok());
            // Server trust keeps WebKit's default handling unless the user confirmed this certificate (S7).
            if method == SERVER_TRUST {
                return match self.server_trust(&space) {
                    Some(credential) => handler.call((DISPOSITION_USE, Retained::as_ptr(&credential).cast_mut())),
                    None => handler.call((DISPOSITION_DEFAULT, std::ptr::null_mut())),
                };
            }
            if !PASSWORD_METHODS.contains(&method.as_str()) {
                return handler.call((DISPOSITION_DEFAULT, std::ptr::null_mut()));
            }
            let allowed = origin.as_ref().is_some_and(|o| view_policy::may_ask_credentials(o, web.current_url().as_ref(), failures));
            let Some(inner) = self.inner().filter(|_| allowed) else {
                return handler.call((DISPOSITION_REJECT, std::ptr::null_mut()));
            };
            let fields = json!({ "realm": space.realm().map(|r| r.to_string()), "insecure": !space.receivesCredentialSecurely() });
            inner.ask("credentials", origin, fields, Pending::Auth(handler.copy()), true);
        }

        #[unsafe(method(webView:navigationAction:didBecomeDownload:))]
        fn action_download(&self, _web: &WebView, _action: &WKNavigationAction, download: &WKDownload) {
            self.adopt(download, None);
        }

        #[unsafe(method(webView:navigationResponse:didBecomeDownload:))]
        fn response_download(&self, _web: &WebView, _response: &WKNavigationResponse, download: &WKDownload) {
            self.adopt(download, self.inner().and_then(|inner| inner.downloads_load.take()));
        }
    }

    unsafe impl UIGestureRecognizerDelegate for Handler {
        // The summary pinch watches beside WebKit's own gestures and never takes one from the page.
        #[unsafe(method(gestureRecognizer:shouldRecognizeSimultaneouslyWithGestureRecognizer:))]
        fn simultaneous(&self, _gesture: &UIGestureRecognizer, _other: &UIGestureRecognizer) -> bool {
            true
        }
    }

    unsafe impl WKUIDelegate for Handler {
        #[unsafe(method(webViewDidClose:))]
        fn did_close(&self, _web: &WebView) {
            self.emit("closed", serde_json::Value::Null);
        }

        #[unsafe(method(webView:createWebViewWithConfiguration:forNavigationAction:windowFeatures:))]
        fn create(&self, web: &WebView, _configuration: &WKWebViewConfiguration, action: &WKNavigationAction, _features: &WKWindowFeatures) -> *mut WebView {
            if let Some(inner) = self.inner() {
                // SAFETY: WebKit passes a live navigation action on the main thread.
                let (url, kind) = unsafe { (ns_url(action.request().URL()), action.navigationType()) };
                // SAFETY: as above; the frame comes back retained or nil.
                let source: Option<Retained<WKFrameInfo>> = unsafe { msg_send![action, sourceFrame] };
                // SAFETY: a plain property read on the retained frame, on the main thread.
                let main = source.is_some_and(|f| unsafe { f.isMainFrame() });
                if !main && url.as_ref().is_some_and(|u| engine::nav_policy::decide(u, engine::nav_policy::Source::Popup) == engine::nav_policy::Decision::Prompt) {
                    return std::ptr::null_mut();
                }
                let asked = (if main { Frame::Main } else { Frame::Embedded }, frame_of(action));
                inner.popup(web, url, kind == WKNavigationType::LinkActivated, false, Some(asked), false);
            }
            std::ptr::null_mut()
        }

        // A link's menu adds Open Link in New Tab, Open Link in Split View where the layout shows
        // splits, and Peek before WebKit's own entries; all take the pop-up path and its checks.
        #[unsafe(method(webView:contextMenuConfigurationForElement:completionHandler:))]
        fn context_menu(&self, web: &WebView, element: &AnyObject, handler: &DynBlock<dyn Fn(*mut UIContextMenuConfiguration)>) {
            // SAFETY: WebKit passes a live WKContextMenuElementInfo on the main thread; `linkURL` returns an NSURL or nil.
            let link = ns_url(unsafe { msg_send![element, linkURL] });
            let split = self.inner().is_some_and(|inner| inner.props.borrow().split_links);
            let (inner, web, mtm) = (self.ivars().inner.clone(), web.retain(), self.mtm());
            let provider = RcBlock::new(move |suggested: NonNull<NSArray<UIMenuElement>>| -> *mut UIMenu {
                let mut items: Vec<Retained<UIMenuElement>> = Vec::new();
                for (title, beside, peek) in [("Open Link in New Tab", false, false), ("Open Link in Split View", true, false), ("Peek", false, true)] {
                    let Some(url) = link.clone().filter(|_| !beside || split) else { continue };
                    let (inner, web) = (inner.clone(), web.clone());
                    let open = RcBlock::new(move |_: NonNull<UIAction>| {
                        if let Some(inner) = inner.upgrade() {
                            inner.popup(&web, Some(url.clone()), true, beside, None, peek);
                        }
                    });
                    // SAFETY: the handler is a valid block, which UIKit copies; no image or identifier.
                    let action = unsafe { UIAction::actionWithTitle_image_identifier_handler(&NSString::from_str(title), None, None, RcBlock::as_ptr(&open), mtm) };
                    items.push(Retained::into_super(action));
                }
                // SAFETY: UIKit passes WebKit's suggested entries, valid for the duration of the call.
                items.extend(unsafe { suggested.as_ref() }.iter());
                if let Some(inner) = inner.upgrade() {
                    let ctx = engine::tarn_ext::MenuContext { page: inner.page_shown(&web), link: link.clone(), ..Default::default() };
                    let extensions = extension_elements(&inner, &ctx, mtm);
                    if !extensions.is_empty() {
                        let group = NSArray::from_retained_slice(&extensions);
                        let group = UIMenu::menuWithTitle_image_identifier_options_children(&NSString::new(), None, None, UIMenuOptions::DisplayInline, &group, mtm);
                        items.push(Retained::into_super(group));
                    }
                }
                Retained::autorelease_return(UIMenu::menuWithChildren(&NSArray::from_retained_slice(&items), mtm))
            });
            // SAFETY: no identifier or preview provider (WebKit's preview), and a valid action provider, which UIKit copies.
            let configuration = unsafe {
                UIContextMenuConfiguration::configurationWithIdentifier_previewProvider_actionProvider(None, std::ptr::null_mut(), RcBlock::as_ptr(&provider), mtm)
            };
            handler.call((Retained::as_ptr(&configuration).cast_mut(),));
        }

        #[unsafe(method(webView:runJavaScriptAlertPanelWithMessage:initiatedByFrame:completionHandler:))]
        fn alert(&self, _web: &WebView, message: &NSString, frame: &WKFrameInfo, handler: &DynBlock<dyn Fn()>) {
            let pending = Pending::Alert(handler.copy());
            self.dialog("alert", frame, json!({ "message": message.to_string() }), pending);
        }

        #[unsafe(method(webView:runJavaScriptConfirmPanelWithMessage:initiatedByFrame:completionHandler:))]
        fn confirm(&self, _web: &WebView, message: &NSString, frame: &WKFrameInfo, handler: &DynBlock<dyn Fn(Bool)>) {
            let pending = Pending::Confirm(handler.copy());
            self.dialog("confirm", frame, json!({ "message": message.to_string() }), pending);
        }

        #[unsafe(method(webView:runJavaScriptTextInputPanelWithPrompt:defaultText:initiatedByFrame:completionHandler:))]
        fn text(&self, _web: &WebView, prompt: &NSString, default: Option<&NSString>, frame: &WKFrameInfo, handler: &DynBlock<dyn Fn(*mut NSString)>) {
            let pending = Pending::Text(handler.copy());
            self.dialog("text", frame, json!({ "message": prompt.to_string(), "default": default.map(|d| d.to_string()) }), pending);
        }

        #[unsafe(method(webView:requestMediaCapturePermissionForOrigin:initiatedByFrame:type:decisionHandler:))]
        fn media(&self, _web: &WebView, origin: &WKSecurityOrigin, _frame: &WKFrameInfo, kind: WKMediaCaptureType, handler: &DynBlock<dyn Fn(WKPermissionDecision)>) {
            let Some(inner) = self.inner() else { return handler.call((WKPermissionDecision::Deny,)) };
            let kinds: &[&str] = match kind {
                WKMediaCaptureType::Camera => &["camera"],
                WKMediaCaptureType::Microphone => &["microphone"],
                _ => &["camera", "microphone"],
            };
            let request = Rc::new(MediaRequest { block: handler.copy(), remaining: Cell::new(kinds.len() as u8), granted: Cell::new(true) });
            for kind in kinds {
                inner.ask(kind, security_origin(origin), json!({}), Pending::Media(Rc::clone(&request)), true);
            }
        }
    }

    impl Handler {
        #[unsafe(method(pullReload:))]
        fn pull_reload(&self, _control: &AnyObject) {
            self.emit("pullReload", json!(null));
        }

        #[unsafe(method(swiped:))]
        fn swiped(&self, swipe: &UIGestureRecognizer) {
            if let Some(inner) = self.inner().filter(|_| swipe.state() == UIGestureRecognizerState::Ended) {
                inner.swiped.set(Some(Instant::now()));
            }
        }

        /// A pinch-in that began with a zoomable page at its minimum zoom; a page that turns zoom
        /// off, such as a map, keeps its own pinch (`browser_core::gesture::PINCH_EVENT`).
        #[unsafe(method(pinched:))]
        fn pinched(&self, pinch: &UIPinchGestureRecognizer) {
            let zoomed_out = || {
                let scroll = self.inner().and_then(|inner| inner.web()).map(|web| web.scroll_view());
                scroll.is_some_and(|s| s.minimumZoomScale() < s.maximumZoomScale() && s.zoomScale() <= s.minimumZoomScale() + 0.01)
            };
            match pinch.state() {
                UIGestureRecognizerState::Began => self.ivars().pinch_armed.set(zoomed_out()),
                UIGestureRecognizerState::Ended if self.ivars().pinch_armed.replace(false) && zoomed_out() => {
                    self.emit(browser_core::gesture::PINCH_EVENT, json!({ "scale": pinch.scale() }));
                }
                UIGestureRecognizerState::Ended | UIGestureRecognizerState::Cancelled | UIGestureRecognizerState::Failed => self.ivars().pinch_armed.set(false),
                _ => {}
            }
        }

        #[unsafe(method(observeValueForKeyPath:ofObject:change:context:))]
        fn observe(&self, path: Option<&NSString>, object: Option<&AnyObject>, _change: Option<&NSDictionary>, _context: *mut c_void) {
            if let Some(scroll) = object.and_then(|o| o.downcast_ref::<UIScrollView>()) {
                return self.scrolled(scroll);
            }
            let Some(web) = object.and_then(|o| o.downcast_ref::<WebView>()) else { return };
            if path.is_some_and(|p| p.to_string() == "title") {
                self.emit("title", json!({ "title": web.title().map(|t| t.to_string()).unwrap_or_default() }));
            } else if path.is_some_and(|p| p.to_string() == "underPageBackgroundColor") {
                self.keep_clear();
            } else {
                self.emit("history", json!({ "canGoBack": web.can_go_back(), "canGoForward": web.can_go_forward() }));
            }
        }
    }
);

/// Evaluates `trust`: the problem when it fails, `None` when it passes, and the certificates, leaf first.
///
/// # Safety
/// `trust` is a live SecTrustRef.
unsafe fn evaluate(trust: *const c_void) -> (Option<Problem>, Vec<Vec<u8>>) {
    let mut error: *mut CFError = std::ptr::null_mut();
    // SAFETY: a live SecTrustRef (the caller's contract). Revocation and missing intermediates are
    // not fetched by the shell, so the evaluation neither reaches the network nor blocks on it; the
    // error, if any, is returned +1.
    // A trust whose fetching cannot be turned off counts as passed: WebKit's own evaluation decides.
    let passed = unsafe { SecTrustSetNetworkFetchAllowed(trust, false) != 0 || SecTrustEvaluateWithError(trust, &mut error) };
    // SAFETY: a +1 CFErrorRef from the evaluation above, or NULL, released by `CFRetained`.
    let code = NonNull::new(error).map(|e| unsafe { CFRetained::from_raw(e) }.code()).unwrap_or_default();
    // SAFETY: a live, evaluated SecTrustRef; the chain is returned +1 or NULL.
    let certificates = NonNull::new(unsafe { SecTrustCopyCertificateChain(trust) }).map(|a| unsafe { CFRetained::from_raw(a) });
    let chain = certificates.iter().flat_map(|array| {
        (0..array.count()).map(|ix| {
            // SAFETY: `ix` is below the array's count; its values are SecCertificateRefs, whose
            // data is returned +1.
            let data = unsafe { SecCertificateCopyData(array.value_at_index(ix)) };
            // SAFETY: a +1 CFDataRef or NULL, released by `CFRetained`. An unreadable
            // certificate stays in place, empty, so an issuer never stands in for the leaf.
            NonNull::new(data).map(|d| unsafe { CFRetained::from_raw(d) }.to_vec()).unwrap_or_default()
        })
    });
    ((!passed).then(|| Problem::from_sec_trust(code as i64)), bounded_chain(chain))
}

fn is_download(response: &WKNavigationResponse) -> bool {
    // SAFETY: WebKit passes a live response on the main thread.
    let (shows, response) = unsafe { (response.canShowMIMEType(), response.response()) };
    let attachment = response
        .downcast_ref::<NSHTTPURLResponse>()
        .and_then(|r| r.valueForHTTPHeaderField(&NSString::from_str("Content-Disposition")))
        .is_some_and(|v| v.to_string().trim_start().to_ascii_lowercase().starts_with("attachment"));
    attachment || !shows
}

/// WebKit keeps the page on screen after an answer without content.
fn is_empty(response: &WKNavigationResponse) -> bool {
    // SAFETY: WebKit passes a live response on the main thread.
    let response = unsafe { response.response() };
    response.downcast_ref::<NSHTTPURLResponse>().is_some_and(|http| matches!(http.statusCode(), 204 | 205))
}

fn cancelled(error: &NSError) -> bool {
    let (domain, code) = (error.domain().to_string(), error.code());
    CANCELLED.iter().any(|(d, c)| *d == domain && *c == code)
}

impl Handler {
    /// WebKit settles whether a page asks for the whole screen a moment after it reports the page.
    /// One timer at a time, so a page that keeps changing its colour cannot flood the shell.
    fn keep_clear(&self) {
        if self.inner().is_none_or(|inner| inner.settling.replace(true)) {
            return;
        }
        let inner = self.ivars().inner.clone();
        let block = RcBlock::new(move |_: NonNull<NSTimer>| {
            let Some(inner) = inner.upgrade() else { return };
            inner.settling.set(false);
            if let Some(web) = inner.web() {
                web.set_covered(inner.props.borrow().covered);
                web.force_dark(inner.shows_dark(), &inner.forced_dark);
                inner.emit("tone", json!({ "rgb": web.page_color() }));
            }
        });
        // SAFETY: main thread; the run loop keeps the one-shot timer and its block until it fires.
        unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(SETTLED_SECONDS, false, &block) };
    }

    pub fn new(mtm: MainThreadMarker, inner: Weak<Inner>, level: ShieldLevel) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(State { inner, level, scrolled: Cell::new(None), pinch_armed: Cell::new(false) });
        // SAFETY: NSObject's designated initializer on a freshly allocated instance.
        unsafe { msg_send![super(this), init] }
    }

    fn inner(&self) -> Option<Rc<Inner>> {
        self.ivars().inner.upgrade()
    }

    fn scrolled(&self, scroll: &UIScrollView) {
        if !(scroll.isTracking() || scroll.isDecelerating()) {
            return;
        }
        let (offset, inset) = (scroll.contentOffset().y, scroll.adjustedContentInset());
        let end = offset + scroll.bounds().size.height - inset.bottom >= scroll.contentSize().height - 1.;
        let now = ((offset + inset.top) as f32, end);
        let last = self.ivars().scrolled.get();
        let since = last.map_or(0, |(_, at)| at.elapsed().as_millis() as u64);
        if browser_core::gesture::scroll_due(last.map(|(now, _)| now), since, now) {
            self.ivars().scrolled.set(Some((now, Instant::now())));
            self.emit("scrolled", json!({ "y": now.0, "end": end }));
        }
    }

    /// `navigation` ended, with its page shown (`committed`) or without one.
    fn settle(&self, navigation: Option<&WKNavigation>, committed: bool) {
        let Some(inner) = self.inner() else { return };
        if inner.main_load.get() == Some(navigation_id(navigation)) {
            inner.main_load.set(None);
        }
        inner.loads.borrow_mut().ended(navigation.map(|n| n.retain()).as_ref(), committed);
    }

    fn emit(&self, name: &str, data: serde_json::Value) {
        if let Some(inner) = self.inner() {
            inner.emit(name, data);
        }
    }

    fn dialog(&self, kind: &str, frame: &WKFrameInfo, fields: serde_json::Value, pending: Pending) {
        match self.inner() {
            Some(inner) => inner.ask(kind, frame_origin(frame), fields, pending, true),
            None => settle(pending, false, &serde_json::Value::Null),
        }
    }

    /// `load`: the number of the shell's load that ended, if it was one.
    fn failed(&self, web: &WebView, error: &NSError, load: Option<u64>) {
        let (domain, code) = (error.domain().to_string(), error.code());
        if cancelled(error) {
            return self.emit("stopped", json!({ "loading": web.is_loading(), "load": load }));
        }
        let info = error.userInfo();
        let url = info
            .objectForKey(&NSString::from_str("NSErrorFailingURLStringKey"))
            .and_then(|v| v.downcast::<NSString>().ok())
            .or_else(|| info.objectForKey(&NSString::from_str("NSErrorFailingURLKey")).and_then(|v| v.downcast::<NSURL>().ok()?.absoluteString()))
            .map(|s| s.to_string());
        // NSURLErrorSecureConnectionFailed through NSURLErrorServerCertificateNotYetValid; the
        // error carries the server trust that failed.
        if domain == "NSURLErrorDomain"
            && (-1204..=-1200).contains(&code)
            && let Some(failed) = url.as_deref().and_then(|u| Url::parse(u).ok())
            && let Some(trust) = info.objectForKey(&NSString::from_str("NSURLErrorFailingURLPeerTrustErrorKey"))
        {
            // SAFETY: Foundation stores a SecTrustRef under this key, kept alive by `trust`.
            let (problem, chain) = unsafe { evaluate(Retained::as_ptr(&trust).cast()) };
            let chain: Vec<String> = chain.iter().map(|der| der.iter().map(|b| format!("{b:02x}")).collect()).collect();
            let Some(problem) = problem else {
                return self.emit("failed", json!({ "url": url, "message": error.localizedDescription().to_string(), "domain": domain, "code": code }));
            };
            return self.emit("certificate_error", json!({ "url": failed.as_str(), "problem": problem.as_str(), "chain": chain }));
        }
        self.emit("failed", json!({ "url": url, "message": error.localizedDescription().to_string(), "domain": domain, "code": code }));
    }

    /// The credential that answers a server-trust challenge for a certificate the user confirmed,
    /// or `None` for WebKit's default handling; a site without an exception is not evaluated here.
    fn server_trust(&self, space: &NSURLProtectionSpace) -> Option<Retained<NSURLCredential>> {
        let host = space.host().to_string().to_ascii_lowercase();
        let host = if host.contains(':') && !host.starts_with('[') { format!("[{host}]") } else { host };
        let port = u16::try_from(space.port()).ok()?;
        let inner = self.inner()?;
        let props = inner.props.borrow();
        let level = Url::parse(&format!("https://{host}:{port}/")).map_or(ShieldLevel::Lockdown, |url| props.site(&url)).max(self.ivars().level);
        if level == ShieldLevel::Lockdown || !props.cert_exceptions.has(&host, port) {
            return None;
        }
        type TrustGetter = unsafe extern "C-unwind" fn(*const NSURLProtectionSpace, Sel) -> *const c_void;
        // SAFETY: `objc_msgSend` with the exact signature of `-[NSURLProtectionSpace serverTrust]`,
        // which returns a +0 SecTrustRef owned by the protection space, or NULL.
        let trust = unsafe {
            let send: TrustGetter = std::mem::transmute(objc2::ffi::objc_msgSend as unsafe extern "C-unwind" fn());
            send(space, sel!(serverTrust))
        };
        if trust.is_null() {
            return None;
        }
        // SAFETY: a live SecTrustRef owned by the protection space.
        let (problem, chain) = unsafe { evaluate(trust) };
        if !props.cert_exceptions.allows(&host, port, chain.first()?, problem?) {
            return None;
        }
        type CredentialMaker = unsafe extern "C-unwind" fn(*const AnyClass, Sel, *const c_void) -> *mut NSURLCredential;
        let class = AnyClass::get(c"NSURLCredential")?;
        // SAFETY: `objc_msgSend` with the exact signature of `+[NSURLCredential credentialForTrust:]`,
        // given the live SecTrustRef; it returns a +0 credential, retained here.
        unsafe {
            let send: CredentialMaker = std::mem::transmute(objc2::ffi::objc_msgSend as unsafe extern "C-unwind" fn());
            Retained::retain(send(class, sel!(credentialForTrust:), trust))
        }
    }

    fn adopt(&self, download: &WKDownload, load: Option<u64>) {
        crate::transfers::adopt(download, self.ivars().inner.clone(), load, self.mtm());
    }
}
