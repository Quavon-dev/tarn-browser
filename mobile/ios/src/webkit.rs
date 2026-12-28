// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::ptr::NonNull;

use block2::DynBlock;
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyObject, NSObjectProtocol, ProtocolObject};
use objc2::{MainThreadMarker, MainThreadOnly, extern_class, extern_methods, sel};
use objc2_core_foundation::{CGPoint, CGRect};
use objc2_foundation::{NSData, NSError, NSObject, NSString, NSURL, NSURLRequest};
use objc2_ui_kit::{
    UIColor, UIDevice, UIEdgeInsets, UIImage, UIResponder, UIScrollView, UIScrollViewContentInsetAdjustmentBehavior, UIUserInterfaceIdiom, UIView,
};
use objc2_web_kit::{
    WKContentWorld, WKDownload, WKFrameInfo, WKNavigation, WKNavigationDelegate, WKSnapshotConfiguration, WKUIDelegate, WKWebViewConfiguration,
};

extern_class!(
    #[unsafe(super(UIView, UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "WKWebView"]
    pub struct WebView;
);

// SAFETY: the signatures match WKWebView's UIKit headers (objc2-web-kit 0.3.2 declares the class only
// for macOS); all are main-thread methods of a main-thread-only class.
impl WebView {
    extern_methods!(
        #[unsafe(method(initWithFrame:configuration:))]
        pub fn init_with(this: Allocated<Self>, frame: CGRect, configuration: &WKWebViewConfiguration) -> Retained<Self>;
        #[unsafe(method(setNavigationDelegate:))]
        pub fn set_navigation_delegate(&self, delegate: Option<&ProtocolObject<dyn WKNavigationDelegate>>);
        #[unsafe(method(setUIDelegate:))]
        pub fn set_ui_delegate(&self, delegate: Option<&ProtocolObject<dyn WKUIDelegate>>);
        #[unsafe(method(setAllowsBackForwardNavigationGestures:))]
        pub fn set_back_forward_gestures(&self, allow: bool);
        #[unsafe(method(loadRequest:))]
        pub fn load_request(&self, request: &NSURLRequest) -> Option<Retained<WKNavigation>>;
        #[unsafe(method(loadFileURL:allowingReadAccessToURL:))]
        pub fn load_file_url(&self, url: &NSURL, read_access: &NSURL) -> Option<Retained<WKNavigation>>;
        #[unsafe(method(interactionState))]
        pub fn interaction_state(&self) -> Option<Retained<AnyObject>>;
        #[unsafe(method(setInteractionState:))]
        pub fn set_interaction_state(&self, state: Option<&AnyObject>);
        #[unsafe(method(goBack))]
        pub fn go_back(&self) -> Option<Retained<WKNavigation>>;
        #[unsafe(method(goForward))]
        pub fn go_forward(&self) -> Option<Retained<WKNavigation>>;
        #[unsafe(method(reload))]
        pub fn reload(&self) -> Option<Retained<WKNavigation>>;
        #[unsafe(method(reloadFromOrigin))]
        pub fn reload_from_origin(&self) -> Option<Retained<WKNavigation>>;
        #[unsafe(method(stopLoading))]
        pub fn stop_loading(&self);
        #[unsafe(method(isLoading))]
        pub fn is_loading(&self) -> bool;
        #[unsafe(method(canGoBack))]
        pub fn can_go_back(&self) -> bool;
        #[unsafe(method(canGoForward))]
        pub fn can_go_forward(&self) -> bool;
        #[unsafe(method(URL))]
        pub fn url(&self) -> Option<Retained<NSURL>>;
        #[unsafe(method(title))]
        pub fn title(&self) -> Option<Retained<NSString>>;
        #[unsafe(method(evaluateJavaScript:inFrame:inContentWorld:completionHandler:))]
        pub fn evaluate(
            &self,
            script: &NSString,
            frame: Option<&WKFrameInfo>,
            world: &WKContentWorld,
            done: Option<&DynBlock<dyn Fn(*mut AnyObject, *mut NSError)>>,
        );
        #[unsafe(method(callAsyncJavaScript:arguments:inFrame:inContentWorld:completionHandler:))]
        pub fn call_async(
            &self,
            body: &NSString,
            arguments: Option<&AnyObject>,
            frame: Option<&WKFrameInfo>,
            world: &WKContentWorld,
            done: Option<&DynBlock<dyn Fn(*mut AnyObject, *mut NSError)>>,
        );
        #[unsafe(method(startDownloadUsingRequest:completionHandler:))]
        pub fn start_download(&self, request: &NSURLRequest, done: &DynBlock<dyn Fn(NonNull<WKDownload>)>);
        #[unsafe(method(resumeDownloadFromResumeData:completionHandler:))]
        pub fn resume_download(&self, data: &NSData, done: &DynBlock<dyn Fn(NonNull<WKDownload>)>);
        #[unsafe(method(takeSnapshotWithConfiguration:completionHandler:))]
        pub fn take_snapshot(&self, configuration: Option<&WKSnapshotConfiguration>, done: &DynBlock<dyn Fn(*mut UIImage, *mut NSError)>);
        #[unsafe(method(createPDFWithConfiguration:completionHandler:))]
        pub fn create_pdf(&self, configuration: Option<&AnyObject>, done: &DynBlock<dyn Fn(*mut NSData, *mut NSError)>);
        #[unsafe(method(scrollView))]
        pub fn scroll_view(&self) -> Retained<UIScrollView>;
        #[unsafe(method(setInspectable:))]
        pub fn set_inspectable(&self, inspectable: bool);
        #[unsafe(method(pageZoom))]
        pub fn page_zoom(&self) -> f64;
        #[unsafe(method(setPageZoom:))]
        pub fn set_page_zoom(&self, zoom: f64);
        #[unsafe(method(underPageBackgroundColor))]
        fn under_page_color(&self) -> Option<Retained<UIColor>>;
        #[unsafe(method(setUnderPageBackgroundColor:))]
        fn set_under_page_color(&self, color: Option<&UIColor>);
        #[unsafe(method(setObscuredContentInsets:))]
        fn set_obscured_insets(&self, insets: UIEdgeInsets);
        #[unsafe(method(setMinimumViewportInset:maximumViewportInset:))]
        fn set_viewport_insets(&self, least: UIEdgeInsets, most: UIEdgeInsets);
        #[unsafe(method(requestMediaPlaybackStateWithCompletionHandler:))]
        pub fn request_playback_state(&self, done: &DynBlock<dyn Fn(isize)>);
        #[unsafe(method(pauseAllMediaPlaybackWithCompletionHandler:))]
        pub fn pause_media(&self, done: Option<&DynBlock<dyn Fn()>>);
        #[unsafe(method(addObserver:forKeyPath:options:context:))]
        pub fn add_observer(&self, observer: &AnyObject, path: &NSString, options: usize, context: *mut std::ffi::c_void);
        #[unsafe(method(removeObserver:forKeyPath:))]
        pub fn remove_observer(&self, observer: &AnyObject, path: &NSString);
        #[unsafe(method(backForwardList))]
        pub fn back_forward_list(&self) -> Retained<BackForwardList>;
        #[unsafe(method(goToBackForwardListItem:))]
        pub fn go_to_item(&self, item: &BackForwardItem) -> Option<Retained<WKNavigation>>;
    );
}

extern_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "WKBackForwardList"]
    pub struct BackForwardList;
);

extern_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "WKBackForwardListItem"]
    pub struct BackForwardItem;
);

// SAFETY: the signatures match WKBackForwardList's and WKBackForwardListItem's headers; both are
// main-thread classes.
impl BackForwardList {
    extern_methods!(
        #[unsafe(method(itemAtIndex:))]
        pub fn item_at(&self, index: isize) -> Option<Retained<BackForwardItem>>;
    );
}

// SAFETY: as for `BackForwardList`.
impl BackForwardItem {
    extern_methods!(
        #[unsafe(method(URL))]
        pub fn url(&self) -> Retained<NSURL>;
        #[unsafe(method(title))]
        pub fn title(&self) -> Option<Retained<NSString>>;
    );
}

impl BackForwardItem {
    pub fn page_url(&self) -> Option<url::Url> {
        self.url().absoluteString().and_then(|s| url::Url::parse(&s.to_string()).ok())
    }
}

impl WebView {
    /// Keeps the page's content clear of the `bottom` points something covers and, unless the page
    /// asks for the whole screen (`viewport-fit=cover`), of the status bar, while the page itself
    /// runs on beneath both (`obscuredContentInsets`, iOS 26 and later).
    pub fn set_covered(&self, bottom: f64) {
        if !self.respondsToSelector(sel!(setObscuredContentInsets:)) {
            return;
        }
        let (scroll, own) = (self.scroll_view(), self.safeAreaInsets());
        let kept = scroll.contentInset().top;
        let whole = scroll.contentInsetAdjustmentBehavior() == UIScrollViewContentInsetAdjustmentBehavior::Never;
        let top = match self.window().filter(|_| self.bounds().size.height > 0.) {
            Some(_) if whole => 0.,
            Some(window) => (window.safeAreaInsets().top - self.convertRect_toView(self.bounds(), None).origin.y - own.top).max(0.),
            None => kept,
        };
        let insets = UIEdgeInsets { top, left: 0., bottom: (bottom - own.bottom).max(0.), right: 0. };
        if scroll.contentInset() != insets {
            let resting = scroll.contentOffset().y <= -kept - own.top;
            scroll.setContentInset(insets);
            if resting && top != kept {
                scroll.setContentOffset(CGPoint::new(scroll.contentOffset().x, -top - own.top));
            }
        }
        let hidden = UIEdgeInsets { top: top + own.top, left: 0., bottom, right: 0. };
        self.set_obscured_insets(hidden);
        // For `svh` and `lvh`, alike as folding the bar moves neither inset; `vh` stays the whole view,
        // which only a private call of WebKit changes. WebKit throws where they leave no room.
        if self.frame().size.height > hidden.top + hidden.bottom {
            self.set_viewport_insets(hidden, hidden);
        }
    }

    /// The colour WebKit shows behind the page, from the page's own background, over white.
    pub fn page_color(&self) -> Option<[f64; 3]> {
        let (mut r, mut g, mut b, mut a) = (0., 0., 0., 0.);
        let color = self.under_page_color()?;
        // SAFETY: the four pointers are live locals UIKit writes the components to.
        unsafe { color.getRed_green_blue_alpha(&mut r, &mut g, &mut b, &mut a) }.then(|| [r, g, b].map(|c| c * a + 1. - a))
    }

    /// Forced dark mode inverts the document only, so the space around it is turned black here;
    /// otherwise WebKit's own colour comes back. `forced` is what the last call left.
    pub fn force_dark(&self, dark: bool, forced: &Cell<bool>) {
        let light = self
            .page_color()
            .is_some_and(|c| browser_core::theme::reads_light(c.iter().fold(0, |all, v| all << 8 | (v.clamp(0., 1.) * 255.) as u32) << 8 | 0xff));
        if dark && light {
            forced.set(true);
            self.set_under_page_color(Some(&UIColor::blackColor()));
        } else if !dark && forced.replace(false) {
            self.set_under_page_color(None);
        }
    }

    pub fn page(&self) -> serde_json::Value {
        let url = self.url().and_then(|u| u.absoluteString()).map(|s| s.to_string());
        let title = self.title().map(|t| t.to_string()).unwrap_or_default();
        serde_json::json!({ "url": url, "title": title, "canGoBack": self.can_go_back(), "canGoForward": self.can_go_forward() })
    }

    /// The back (`true`) or forward list, nearest page first, up to the first entry without an address.
    pub fn history_list(&self, back: bool) -> Vec<engine::view_policy::HistoryItem> {
        let (list, step) = (self.back_forward_list(), if back { -1 } else { 1 });
        (1..)
            .map_while(|n| list.item_at(step * n))
            .take(browser_core::page_history::MAX_SHOWN)
            .map_while(|item| Some(engine::view_policy::HistoryItem { url: item.page_url()?, title: item.title().map(|t| t.to_string()).unwrap_or_default() }))
            .collect()
    }

    pub fn current_url(&self) -> Option<url::Url> {
        self.url().and_then(|u| u.absoluteString()).and_then(|s| url::Url::parse(&s.to_string()).ok())
    }
}

/// Matches Safari's user agent (S15). WebKit appends the name in both content modes, so the iPad,
/// which loads desktop pages, gets Safari's desktop suffix.
pub fn safari_application_name(mtm: MainThreadMarker) -> Retained<NSString> {
    let device = UIDevice::currentDevice(mtm);
    let system = device.systemVersion().to_string();
    let version = system.split('.').take(2).collect::<Vec<_>>().join(".");
    let suffix = if device.userInterfaceIdiom() == UIUserInterfaceIdiom::Pad { "Safari/605.1.15" } else { "Mobile/15E148 Safari/604.1" };
    NSString::from_str(&format!("Version/{version} {suffix}"))
}
