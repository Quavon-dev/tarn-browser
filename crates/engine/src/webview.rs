// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::{Cell, OnceCell};
use std::rc::Rc;

use block2::RcBlock;
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyClass, AnyObject, NSObjectProtocol};
use objc2::{AllocAnyThread, ClassType, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAlert, NSAppearance, NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSAutoresizingMaskOptions, NSBackgroundExtensionView,
    NSBezierPath, NSBitmapImageFileType, NSBitmapImageRep, NSColor, NSImage, NSPanel, NSPrintInfo, NSPrintOperation, NSView, NSVisualEffectBlendingMode,
    NSVisualEffectMaterial, NSVisualEffectState, NSVisualEffectView, NSWindow, NSWindowButton, NSWindowOrderingMode, NSWindowStyleMask, NSWorkspace,
};
use objc2_foundation::{
    NSArray, NSBundle, NSData, NSDictionary, NSError, NSKeyValueObservingOptions, NSNumber, NSObject, NSObjectNSKeyValueObserverRegistration, NSPoint, NSRect,
    NSSize, NSString, NSURL, NSURLRequest, NSUserDefaults,
};
use objc2_quartz_core::{CAShapeLayer, kCAFillRuleEvenOdd};
use objc2_web_kit::{
    WKBackForwardListItem, WKContentWorld, WKFindConfiguration, WKFindResult, WKNavigation, WKPreferences, WKSnapshotConfiguration, WKUserContentController,
    WKUserScript, WKUserScriptInjectionTime, WKWebView, WKWebViewConfiguration,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use shield::ShieldLevel;
use url::Url;

use crate::delegates::{Delegate, DelegateState, Found, PrintDone, serialized_origin, to_url};
use crate::extensions::Tab;
use crate::handover::{self, Storage};
use crate::load_gate::LoadGate;
use crate::page_scripts::{
    PICKER, PipMode, fetch_icon_script, find_count, find_count_script, find_snippets, find_text_script, icon_links_script, json_text_script, page_text_script,
    picture_in_picture_script,
};
use crate::{DataStore, Event};

use crate::nav_policy::{self, SiteFor};

/// A popup WebKit asked for. Dropping it discards the popup.
pub struct Popup {
    pub url: Option<Url>,
    /// Opened by a link the user activated, not by a script's `window.open`.
    pub link: bool,
    pub(crate) parts: Option<(Retained<WKWebView>, Retained<Delegate>)>,
}

impl Drop for Popup {
    fn drop(&mut self) {
        if let Some((view, _)) = &self.parts {
            crate::tarn_webkit::forget_view(view);
            detach(view);
        }
    }
}

impl std::fmt::Debug for Popup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Popup")
    }
}

/// The native view of the shell window that web views are placed into.
#[derive(Clone)]
pub struct Host {
    pub(crate) view: Retained<NSView>,
}

impl Host {
    pub fn from_window(window: &impl HasWindowHandle) -> Option<Self> {
        MainThreadMarker::new()?;
        let RawWindowHandle::AppKit(handle) = window.window_handle().ok()?.as_raw() else {
            return None;
        };
        // SAFETY: an AppKit window handle points to a live NSView owned by the window, and we
        // are on the main thread. Retaining it keeps it alive for as long as the Host exists.
        let view = unsafe { Retained::retain(handle.ns_view.as_ptr().cast::<NSView>()) }?;
        crate::menu::keep_caret_keys_standard();
        Some(Host { view })
    }

    /// The layer under the shell's drawing and its glass, on windows that have one.
    fn page_layer(&self) -> Option<Retained<NSView>> {
        if !self.view.respondsToSelector(sel!(pageLayerView)) {
            return None;
        }
        // SAFETY: main thread; the shell's view answers the selector with a live NSView of its window.
        unsafe { msg_send![&*self.view, pageLayerView] }
    }

    /// Fills this view with the system's blur of what the window shows beneath it. Under a sheet of
    /// glass too thin to hide a page's letters it does so, and leaves their colour.
    pub fn blur_beneath(&self) {
        let blur = blur(self.view.mtm());
        blur.setFrame(self.view.bounds());
        blur.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable);
        self.view.addSubview(&blur);
    }

    /// Blurs what lies beneath this view in the shell's page layer, `sigma` points wide and cut to
    /// `corner`; false where the system cannot. `blur_beneath` is too narrow for letters as tall as a card.
    pub fn blur_widely(&self, sigma: f64, corner: f64) -> bool {
        // SAFETY: main thread; CIFilter's documented key-value interface, and layer and view properties of
        // the view the shell made for this one alone, beside those of its pages.
        unsafe {
            let Some(clip) = self.view.superview() else { return false };
            let (Some(layer), Some(class)) = (clip.layer(), AnyClass::get(c"CIFilter")) else { return false };
            let filter: Option<Retained<AnyObject>> = msg_send![class, filterWithName: &*NSString::from_str("CIGaussianBlur")];
            let Some(filter) = filter else { return false };
            let _: () = msg_send![&filter, setValue: &*NSNumber::new_f64(sigma), forKey: &*NSString::from_str("inputRadius")];
            clip.setLayerUsesCoreImageFilters(true);
            layer.setCornerRadius(corner);
            layer.setMasksToBounds(true);
            let _: () = msg_send![&layer, setBackgroundFilters: &*NSArray::from_retained_slice(&[filter])];
        }
        true
    }

    fn scene(&self) -> Option<Retained<objc2_app_kit::NSImageView>> {
        self.page_layer()?.subviews().iter().find_map(|v| v.downcast::<objc2_app_kit::NSImageView>().ok())
    }

    /// Puts a picture under every page of the window, filling it.
    pub fn set_scene(&self, picture: &[u8]) {
        let (Some(layer), Some(image)) = (self.page_layer(), NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(picture))) else { return };
        let view = self.scene().unwrap_or_else(|| {
            let view = objc2_app_kit::NSImageView::new(self.view.mtm());
            view.setImageScaling(objc2_app_kit::NSImageScaling::ScaleAxesIndependently);
            view.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable);
            layer.addSubview_positioned_relativeTo(&view, NSWindowOrderingMode::Below, None);
            view
        });
        view.setFrame(layer.bounds());
        view.setImage(Some(&image));
    }

    pub fn show_scene(&self, shown: bool) {
        if let Some(view) = self.scene() {
            view.setHidden(!shown);
        }
    }

    pub fn double_buffer(&self) {
        let Some(layer) = self.view.layer() else { return };
        if layer.respondsToSelector(sel!(setMaximumDrawableCount:)) {
            // SAFETY: main thread; the layer answers the selector, which takes an NSUInteger.
            let _: () = unsafe { msg_send![&*layer, setMaximumDrawableCount: 2usize] };
        }
        if layer.respondsToSelector(sel!(setAllowsNextDrawableTimeout:)) {
            // SAFETY: as above; with a timeout GPUI skips a frame instead of blocking the main
            // thread while both drawables are still in use.
            let _: () = unsafe { msg_send![&*layer, setAllowsNextDrawableTimeout: true] };
        }
    }

    /// Puts the window's own close, minimise and zoom buttons `x` points from the left and `y` from
    /// the top. The title bar container grows around them, so AppKit keeps tracking the pointer
    /// over all three and they highlight together the moment it arrives, as in any native window;
    /// moving the buttons alone leaves them outside the area AppKit watches.
    pub fn place_window_buttons(&self, x: f64, y: f64) {
        let Some(window) = self.view.window() else { return };
        if window.styleMask().contains(NSWindowStyleMask::FullScreen) {
            return;
        }
        let buttons =
            [NSWindowButton::CloseButton, NSWindowButton::MiniaturizeButton, NSWindowButton::ZoomButton].map(|kind| window.standardWindowButton(kind));
        let [Some(close), Some(minimise), Some(zoom)] = buttons else { return };
        // SAFETY: main thread (the view's window is reachable only there); a window button sits in
        // AppKit's title bar view, whose superview is the title bar container, both owned by the window.
        let Some(container) = (unsafe { close.superview().and_then(|bar| bar.superview()) }) else { return };
        let first = close.frame();
        let spacing = minimise.frame().origin.x - first.origin.x;
        let window_height = window.frame().size.height;
        let mut frame = container.frame();
        // AppKit keeps the buttons at a distance from the container's bottom that differs between
        // macOS versions, so the container grows by however far they still are from `y`.
        for _ in 0..2 {
            let top = window_height - close.convertRect_toView(close.bounds(), None).origin.y - first.size.height;
            frame.size.height = (frame.size.height + y - top).max(first.size.height);
            frame.origin.y = window_height - frame.size.height;
            container.setFrame(frame);
            container.layoutSubtreeIfNeeded();
        }
        for (i, button) in [close, minimise, zoom].iter().enumerate() {
            let mut origin = button.frame().origin;
            origin.x = x + i as f64 * spacing;
            button.setFrameOrigin(origin);
        }
    }

    /// Whether this window, or the window of a Chromium page placed in it, has the keyboard.
    pub fn holds_key(&self) -> bool {
        let Some(window) = self.view.window() else { return false };
        let key = MainThreadMarker::new().and_then(|mtm| objc2_app_kit::NSApplication::sharedApplication(mtm).keyWindow());
        key.is_some_and(|key| key == window || key.parentWindow().is_some_and(|parent| parent == window))
    }

    /// Gives keyboard focus back to the shell view, e.g. when the command bar opens. A Chromium
    /// page's own window that holds the keyboard hands it back to the shell's window first.
    pub fn focus(&self) {
        if let Some(window) = self.view.window() {
            if !window.isKeyWindow() && self.holds_key() {
                window.makeKeyWindow();
            }
            window.makeFirstResponder(Some(&self.view));
        }
    }

    /// Hides this GPUI pop-up window while another app is in front: its pop-up menu level would
    /// otherwise draw it over every app's windows.
    pub fn hide_on_deactivate(&self) {
        if let Some(window) = self.view.window() {
            window.setHidesOnDeactivate(true);
        }
    }

    /// Takes the frame and shadow off a GPUI pop-up window, so only what it draws is visible.
    pub fn strip_frame(&self) {
        self.hide_on_deactivate();
        if let Some(window) = self.view.window() {
            window.setStyleMask(NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel);
            window.setHasShadow(false);
            // A new style mask rebuilds the frame view, which drops the shell view's key focus.
            window.makeFirstResponder(Some(&self.view));
        }
    }

    /// Lets the pointer pass through this pop-up window to the window below, as a tooltip must.
    pub fn ignore_mouse(&self) {
        if let Some(window) = self.view.window() {
            window.setIgnoresMouseEvents(true);
        }
    }

    /// Moves this movable pop-up window with the pointer from the mouse-down being handled; GPUI
    /// cannot move a window on macOS. The window server runs the drag, so this returns at once.
    pub fn drag_window(&self) {
        let (Some(mtm), Some(window)) = (MainThreadMarker::new(), self.view.window()) else { return };
        if let Some(event) = objc2_app_kit::NSApplication::sharedApplication(mtm).currentEvent() {
            window.performWindowDragWithEvent(&event);
        }
    }

    /// Sizes this window to `width` by `height` points with its top-left corner in place; GPUI's
    /// resize keeps the bottom edge on macOS. Call it outside a GPUI update, as `place`.
    pub fn resize_keeping_top(&self, width: f64, height: f64) {
        let Some(window) = self.view.window() else { return };
        let frame = window.frame();
        let top = frame.origin.y + frame.size.height;
        window.setFrame_display(NSRect::new(NSPoint::new(frame.origin.x, top - height), NSSize::new(width, height)), true);
    }

    /// A GPUI pop-up opened without focus is a panel that a click does not make key on macOS.
    pub fn never_activate(&self) {}

    /// macOS draws a pop-up's transparent margin as it is; Windows clips it (see there).
    pub fn round_corners(&self, _top: f64, _left: f64, _right: f64, _bottom: f64, _radius: f64) {}

    /// Frames the window of `popup` at `x, y, width, height` in this view's coordinates (points,
    /// origin top-left), so a popup can follow a shell control; GPUI cannot move a window. The
    /// popup panel becomes key only when a text field in it needs to. Call it outside a GPUI
    /// update, or GPUI misses the resize.
    pub fn place(&self, popup: &Host, x: f64, y: f64, width: f64, height: f64) {
        let (Some(window), Some(panel)) = (self.view.window(), popup.view.window()) else { return };
        panel.setHidesOnDeactivate(true);
        let rect = self.view.convertRect_toView(self.rect(x, y, width, height), None);
        panel.setFrame_display(window.convertRectToScreen(rect), true);
        // A key panel that resized away from the pointer would hand key status to the window under it.
        if let Ok(panel) = panel.downcast::<NSPanel>()
            && !panel.isKeyWindow()
        {
            panel.setBecomesKeyOnlyIfNeeded(true);
        }
    }

    /// Makes `popup`'s window a child of this view's window, so it moves with it when dragged.
    pub fn follow(&self, popup: &Host) {
        if let (Some(window), Some(panel)) = (self.view.window(), popup.view.window())
            && panel.parentWindow().is_none()
        {
            // SAFETY: main-thread call on two live windows; AppKit drops the link when either closes.
            unsafe { window.addChildWindow_ordered(&panel, NSWindowOrderingMode::Above) };
        }
    }

    pub(crate) fn rect(&self, x: f64, y: f64, width: f64, height: f64) -> NSRect {
        let flipped_y = if self.view.isFlipped() { y } else { self.view.bounds().size.height - y - height };
        NSRect::new(NSPoint::new(x, flipped_y), NSSize::new(width.max(0.0), height.max(0.0)))
    }
}

pub const MIN_ZOOM: f64 = 0.3;

define_class!(
    // SAFETY: the superclass allows subclassing, and the overrides of `isFlipped` and `setFrameSize:` keep its contracts.
    /// It counts from the top as WebKit's view does; in one that counts from the bottom, AppKit
    /// continues a page taller than its view at the wrong height.
    #[unsafe(super(NSBackgroundExtensionView))]
    #[thread_kind = MainThreadOnly]
    #[name = "TarnPageExtension"]
    struct PageExtension;

    impl PageExtension {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        /// AppKit continues the page's edges anew only when the page itself moves.
        #[unsafe(method(setFrameSize:))]
        fn set_frame_size(&self, size: NSSize) {
            // SAFETY: the superclass's own method, on the main thread.
            let _: () = unsafe { msg_send![super(self), setFrameSize: size] };
            if let Some(page) = self.contentView() {
                let origin = page.frame().origin;
                page.setFrameOrigin(NSPoint::new(origin.x + 1., origin.y));
                page.setFrameOrigin(origin);
            }
        }
    }
);

impl PageExtension {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        // SAFETY: NSView's plain initializer, on the main thread (marker); the class adds no ivars.
        unsafe { msg_send![Self::alloc(mtm), init] }
    }
}

define_class!(
    // SAFETY: the superclass allows subclassing, and the override of `isFlipped` keeps its contract.
    /// Holds the page's extension and what lies over it.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "TarnPageBed"]
    struct PageBed;

    impl PageBed {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }
    }
);

impl PageBed {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        // SAFETY: NSView's plain initializer, on the main thread (marker); the class adds no ivars.
        unsafe { msg_send![Self::alloc(mtm), init] }
    }
}

/// Whether macOS has `NSBackgroundExtensionView` (26 and later).
pub fn extends_background() -> bool {
    AnyClass::get(c"NSBackgroundExtensionView").is_some()
}

/// The major and minor version of macOS.
pub fn macos_version() -> (u32, u32) {
    let v = objc2_foundation::NSProcessInfo::processInfo().operatingSystemVersion();
    (u32::try_from(v.majorVersion).unwrap_or(0), u32::try_from(v.minorVersion).unwrap_or(0))
}

pub struct WebView {
    view: Retained<WKWebView>,
    extension: OnceCell<Retained<PageExtension>>,
    bed: OnceCell<Retained<PageBed>>,
    _undocked: Option<Retained<NSView>>,
    host: Host,
    muted: Cell<bool>,
    _delegate: Retained<Delegate>,
    tab: Option<Retained<Tab>>,
    builtin: LoadGate,
    extension_rules: LoadGate,
    queued: Rc<Queued>,
}

/// Loads held until the built-in rule list is attached: only the latest runs, and a session
/// restore not yet applied still answers `interaction_state`, so saving the empty view loses nothing.
#[derive(Default)]
struct Queued {
    latest: Cell<u64>,
    restore: std::cell::RefCell<Option<Vec<u8>>>,
}

/// Prints the page, or only the page's `frame` where WebKit offers that, into a sheet on `window`.
/// `done` runs once the sheet closes; `false` when WebKit has nothing to print and it never will.
pub(crate) fn print(view: &WKWebView, window: &NSWindow, frame: Option<&AnyObject>, done: Option<PrintDone>) -> bool {
    let info = NSPrintInfo::sharedPrintInfo();
    let frame = frame.filter(|_| view.respondsToSelector(sel!(_printOperationWithPrintInfo:forFrame:)));
    // SAFETY: main thread and a live view; the private getter exists (checked above), takes WebKit's own
    // frame handle and returns an autoreleased operation or nil.
    let operation: Option<Retained<NSPrintOperation>> = unsafe {
        match frame {
            Some(frame) => msg_send![view, _printOperationWithPrintInfo: &*info, forFrame: frame],
            None => Some(view.printOperationWithPrintInfo(&info)),
        }
    };
    let Some(operation) = operation else { return false };
    if let Some(shown) = operation.view() {
        shown.setFrame(view.bounds());
    }
    let done = done.map(|done| (done.0.clone(), Box::into_raw(Box::new(done)).cast()));
    let (delegate, context) = done.unzip();
    // SAFETY: `did_print` has the signature AppKit documents for this selector and takes the boxed
    // context back; the box keeps the delegate alive until then, and leaks if AppKit never calls it.
    unsafe {
        operation.runOperationModalForWindow_delegate_didRunSelector_contextInfo(
            window,
            delegate.as_deref().map(|d| d as &AnyObject),
            delegate.as_deref().map(|_| sel!(printOperationDidRun:success:contextInfo:)),
            context.unwrap_or(std::ptr::null_mut()),
        );
    }
    true
}

impl WebView {
    /// `features.filtered` picks the profile's rule set with ad, tracker and cookie-banner blocking, off for paused sites.
    pub fn new(
        host: &Host,
        data: &DataStore,
        level: ShieldLevel,
        features: crate::Features,
        inspectable: bool,
        site_for: SiteFor,
        sink: Rc<dyn Fn(Event)>,
    ) -> Self {
        let filtered = features.filtered;
        let mtm = host.view.mtm();
        // SAFETY: all calls below configure freshly created objects on the main thread. The
        // configuration gets no script message handler, so page scripts cannot reach the shell.
        unsafe {
            let config = WKWebViewConfiguration::new(mtm);
            config.setWebsiteDataStore(&data.store);
            config.setUserContentController(data.controller(level, filtered));
            if features.extensions && level != ShieldLevel::Lockdown {
                config.setWebExtensionController(data.extension_controller().as_deref());
            }
            if let Some(name) = safari_application_name() {
                config.setApplicationNameForUserAgent(Some(&name));
            }
            let prefs = config.defaultWebpagePreferences();
            prefs.setAllowsContentJavaScript(level.policy().javascript);
            configure_page_preferences(&config.preferences(), data.safe_browsing());
            sample_top_colour(&config);

            share_process_pool(&config);
            let view = crate::page_view::new(mtm, &config);
            let delegate = Delegate::new(
                mtm,
                DelegateState {
                    cert_exceptions: data.cert_exceptions.clone(),
                    ..DelegateState::new(sink, site_for, level, filtered, data.downloads.clone(), false)
                },
            );
            delegate.attach(&view);
            let undocked = undock_inspector(&view);
            allow_inspector(&view, inspectable && level != ShieldLevel::Lockdown);
            host.view.addSubview(&view);
            observe(&view, &delegate);
            let tab = Tab::track(&view);
            WebView {
                view,
                extension: OnceCell::new(),
                bed: OnceCell::new(),
                _undocked: undocked,
                host: host.clone(),
                muted: Cell::new(false),
                _delegate: delegate,
                tab,
                builtin: data.builtin(level),
                extension_rules: if level == ShieldLevel::Lockdown { LoadGate::ready() } else { data.extension_rules_gate() },
                queued: Rc::default(),
            }
        }
    }

    /// Takes over a popup WebKit created, routing its events to `sink`.
    pub fn adopt(mut popup: Popup, host: &Host, inspectable: bool, sink: Rc<dyn Fn(Event)>) -> Option<Self> {
        let (view, delegate) = popup.parts.take()?;
        let undocked = undock_inspector(&view);
        allow_inspector(&view, inspectable && delegate.level() != ShieldLevel::Lockdown);
        delegate.set_sink(sink.clone());
        let title = crate::delegates::page_title(&view);
        objc2::DefinedClass::ivars(&*delegate).last_title.replace(title.clone());
        if !title.is_empty() {
            sink(Event::TitleChanged(title));
        }
        host.view.addSubview(&view);
        observe(&view, &delegate);
        let tab = Tab::track(&view);
        Some(WebView {
            view,
            extension: OnceCell::new(),
            bed: OnceCell::new(),
            _undocked: undocked,
            host: host.clone(),
            muted: Cell::new(false),
            _delegate: delegate,
            tab,
            builtin: LoadGate::ready(),
            extension_rules: LoadGate::ready(),
            queued: Rc::default(),
        })
    }

    /// Moves the view, with its page and history, into another shell window; its events go to `sink`.
    pub fn rehost(mut self, host: &Host, sink: Rc<dyn Fn(Event)>) -> Self {
        self.above_shell();
        host.view.addSubview(&self.view);
        self.host = host.clone();
        self._delegate.set_sink(sink);
        self
    }

    /// Loads a URL that the caller has already passed through `nav_policy`; never a `file:` URL.
    pub fn load(&self, url: &Url) {
        if url.scheme() == "file" {
            return self._delegate.emit(Event::Blocked { url: url.clone(), message: nav_policy::FILE_NOT_OPENED.to_owned(), category: None });
        }
        let url = url.clone();
        self.when_protected(Some(url.clone()), move |view, delegate| {
            delegate.mark_shell_load(&url);
            delegate.set_user_load(load_url(view, &url), &url);
        });
    }

    /// Loads `url`, which `word` lets through.
    pub fn load_anyway(&self, url: &Url, word: &nav_policy::OpenedAnyway) {
        let (url, word) = (url.clone(), word.clone());
        self.when_protected(Some(url.clone()), move |view, delegate| {
            delegate.mark_opened_anyway(&url, word);
            delegate.set_user_load(load_url(view, &url), &url);
        });
    }

    pub fn on_kept_back(&self, leave: impl Fn(Url) + 'static) {
        objc2::DefinedClass::ivars(&*self._delegate).leave.replace(Some(Rc::new(leave)));
    }

    pub fn kept_back(&self, url: &Url) -> bool {
        objc2::DefinedClass::ivars(&*self._delegate).waiting.borrow().left_for(url)
    }

    pub fn cover(&self, covered: bool) {
        objc2::DefinedClass::ivars(&*self._delegate).waiting.borrow_mut().cover(covered);
    }

    /// WebKit asks to load the page `history` was at too, which is refused like any load while the user's waits.
    pub fn load_apart(&self, url: &Url, history: Option<&[u8]>, word: Option<&nav_policy::OpenedAnyway>) {
        let (url, word, data) = (url.clone(), word.cloned(), history.map(NSData::with_bytes));
        *self.queued.restore.borrow_mut() = history.map(<[u8]>::to_vec);
        self.when_protected(Some(url.clone()), move |view, delegate| {
            if let Some(data) = &data {
                // SAFETY: main-thread call; WebKit validates the archive and ignores invalid data.
                unsafe { view.setInteractionState(Some(data)) };
            }
            match word {
                Some(word) => delegate.mark_opened_anyway(&url, word),
                None => delegate.mark_shell_load(&url),
            }
            delegate.wait_for_load(load_url(view, &url), |waiting| waiting.begin_apart(url));
            objc2::DefinedClass::ivars(delegate).restored.set(data.is_some());
        });
    }

    /// Shows a file the user picked with Open File (`nav_policy::Source::FileOpen`); the page may
    /// read its own folder.
    pub fn load_file(&self, url: &Url) {
        if nav_policy::file_read_access(url).is_none() {
            return;
        }
        let url = url.clone();
        self.when_protected(Some(url.clone()), move |view, delegate| {
            delegate.mark_shell_load(&url);
            objc2::DefinedClass::ivars(delegate).opened_files.borrow_mut().insert(url.clone());
            delegate.set_user_load(load_url(view, &url), &url);
        });
    }

    /// Loads a link the page chose, for a peek. Unlike `load` it is not the user's navigation, so it
    /// and its redirects get the public-to-private check (S10), judged from `opener` while the view
    /// has no page of its own.
    pub fn load_link(&self, url: &Url, opener: Option<&Url>) {
        let (url, opener) = (url.clone(), opener.cloned());
        self.when_protected(Some(url.clone()), move |view, delegate| {
            delegate.mark_link_load(&url, opener.as_ref());
            load_url(view, &url);
            delegate.set_user_load(None, &url);
        });
    }

    /// Downloads `url` in this view's data store, through its download checks into Downloads, as
    /// a link the user saved; `started` gets the download's id once it saves, or why it did not.
    pub fn download(&self, url: &Url, name: Option<&str>, started: impl FnOnce(Result<u64, String>) + 'static) {
        let site_for = objc2::DefinedClass::ivars(&*self._delegate).site_for.clone();
        let https_only = site_for(url).level.policy().https_only;
        let mut url = url.clone();
        if nav_policy::upgrades_to_https(&url, https_only) {
            let _ = url.set_scheme("https");
        }
        if !crate::tarn_ext::download_hop_allowed(&url, https_only, site_for(&url)) {
            return started(Err("This address cannot be downloaded.".into()));
        }
        let requested = std::cell::RefCell::new(Some(crate::downloads::Requested::new(name, started)));
        let Some(ns_url) = NSURL::URLWithString(&NSString::from_str(url.as_str())) else { return };
        let request = NSURLRequest::requestWithURL(&ns_url);
        let delegate = Weak::from_retained(&self._delegate);
        let adopt = RcBlock::new(move |download: std::ptr::NonNull<objc2_web_kit::WKDownload>| {
            // SAFETY: WebKit passes a live download for the duration of the call.
            let download = unsafe { download.as_ref() };
            match (delegate.load(), requested.take()) {
                (Some(delegate), Some(requested)) => delegate.adopt_requested(download, requested, https_only),
                // SAFETY: cancelling a live download; no completion handler needed.
                _ => unsafe { download.cancel(None) },
            }
        });
        // SAFETY: main-thread call with a valid request; WebKit copies the block.
        unsafe { self.view.startDownloadUsingRequest_completionHandler(&request, &adopt) };
    }

    /// Runs `load` once the profile's built-in rule list for this view's level is attached; that
    /// list carries the private-network and HTTPS rules, so if it failed nothing is loaded. It also
    /// waits while the filter lists attach, and then while the profile holds loads for its extensions'
    /// rules, which it can hold again at any time.
    fn when_protected(&self, url: Option<Url>, load: impl FnOnce(&WKWebView, &Delegate) + 'static) {
        let ticket = self.queued.latest.get() + 1;
        self.queued.latest.set(ticket);
        let (view, delegate, queued) = (Weak::from_retained(&self.view), Weak::from_retained(&self._delegate), Rc::downgrade(&self.queued));
        let extension_rules = self.extension_rules.clone();
        self.builtin.then(move |result| {
            let result = result.map_err(str::to_owned);
            let lists = crate::load_gate::filter_lists();
            lists.then(move |_| {
                extension_rules.then(move |_| {
                    let (Some(view), Some(delegate), Some(queued)) = (view.load(), delegate.load(), queued.upgrade()) else { return };
                    if queued.latest.get() != ticket {
                        return;
                    }
                    match result {
                        Ok(()) => {
                            queued.restore.take();
                            load(&view, &delegate);
                        }
                        Err(error) => delegate
                            .refuse(url, format!("Tarn could not prepare its protections ({error}), so the page was not opened. Restart Tarn to try again.")),
                    }
                })
            });
        });
    }

    /// Positions the view in shell coordinates: logical points, origin top-left.
    /// A frame that is already in place is not set again: AppKit would lay the page out anew.
    /// WebKit's full-screen window lays the view out itself until it hands it back.
    pub fn set_frame(&self, x: f64, y: f64, width: f64, height: f64) {
        if !self.in_fullscreen() {
            self.above_shell();
        }
        self.place(x, y, width, height);
    }

    fn place(&self, x: f64, y: f64, width: f64, height: f64) {
        if self.in_fullscreen() {
            return;
        }
        self.place_in(self.host.rect(x, y, width, height));
    }

    fn place_in(&self, rect: NSRect) {
        let current = self.view.frame();
        if current != rect {
            crate::startup::frame_set(current.size != rect.size);
            self.view.setFrame(rect);
        }
    }

    /// `set_frame` under the shell's drawing and its glass, `top` and `bottom` points short of the
    /// window's height, with the page's edges continued over the rest of the window, so glass
    /// beside the page shows it.
    pub fn set_frame_beneath(&self, (x, width): (f64, f64), height: f64, top: f64, bottom: f64) {
        let Some(layer) = self.page_layer() else { return self.set_frame(x, top, width, height - top - bottom) };
        self.place_extended(&layer, layer.bounds(), x, top, width, height - top - bottom);
        self.extended(|e| e.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable));
    }

    /// `set_frame` under the shell's drawing, for one of several pages side by side. The page
    /// starts `top` points down its pane and its edge continues up to the pane's.
    pub fn set_pane_frame(&self, x: f64, y: f64, width: f64, height: f64, top: f64) {
        let Some(layer) = self.page_layer() else { return self.set_frame(x, y + top, width, height - top) };
        let flipped = layer.bounds().size.height - y - height;
        let pane = NSRect::new(NSPoint::new(x, flipped), NSSize::new(width.max(0.), height.max(0.)));
        self.place_extended(&layer, pane, 0., top, width, height - top);
        self.extended(|e| e.setAutoresizingMask(NSAutoresizingMaskOptions::empty()));
    }

    /// `set_frame` for a page alone in a host view that lies under the shell's drawing, with the
    /// page's edges continued over the rest of the host, so glass beside the page shows it.
    /// `sheet` is the inset and the corner radius of the sheets beside the page.
    pub fn set_frame_within(&self, x: f64, y: f64, width: f64, height: f64, sheet: (f64, f64)) {
        if !extends_background() {
            return self.set_frame(x, y, width, height);
        }
        if y > 0. && !objc2::DefinedClass::ivars(&*self._delegate).samples_top.replace(true) {
            self._delegate.sample_top(&self.view);
        }
        let bed = self.bed();
        self.place_extended(bed, bed.bounds(), x, y, width, height);
        self.extended(|e| {
            let page = NSRect::new(NSPoint::new(x, y), NSSize::new(width, height));
            let [margin, foot, after] = self._delegate.margins(&self.view, page, bed.bounds().size.width, sheet);
            let mut added = false;
            let band = self._delegate.band(&self.view);
            band.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
            // The extension draws the page's continued edges over its own subviews.
            for over in [&**band, &**margin, &**foot, &**after] {
                // SAFETY: main-thread read of a live view.
                if !unsafe { over.superview() }.is_some_and(|s| std::ptr::eq(&*s, bed)) {
                    bed.addSubview_positioned_relativeTo(over, NSWindowOrderingMode::Above, Some(e));
                    added = true;
                }
            }
            // The page may have finished loading before there was anything here to colour.
            if added {
                self._delegate.follow_edge(&self.view);
            }
        });
        // The host may still be growing to its size: the page already has its own.
        self.view.setAutoresizingMask(NSAutoresizingMaskOptions::empty());
        self.extended(|e| e.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable));
    }

    /// Fills the host, which stretches everything put straight into it.
    fn bed(&self) -> &NSView {
        let host: &NSView = &self.host.view;
        let bed = self.bed.get_or_init(|| {
            let bed = PageBed::new(self.view.mtm());
            bed.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable);
            bed
        });
        // SAFETY: main-thread read of a live view.
        if unsafe { bed.superview() }.is_none() {
            bed.setFrame(host.bounds());
            host.addSubview(bed);
        }
        bed
    }

    fn page_layer(&self) -> Option<Retained<NSView>> {
        self.host.page_layer().filter(|_| extends_background())
    }

    /// Lays the page at `x, y, width, height` of `frame`, a part of `layer`, and continues its edges over the rest of it.
    fn place_extended(&self, layer: &NSView, frame: NSRect, x: f64, y: f64, width: f64, height: f64) {
        if self.in_fullscreen() {
            return;
        }
        let extension = self.extension.get_or_init(|| {
            let extension = PageExtension::new(self.view.mtm());
            extension.setAutomaticallyPlacesContentView(false);
            extension
        });
        // SAFETY: main-thread read of a live view.
        let placed = unsafe { extension.superview() }.is_some_and(|s| std::ptr::eq(&*s, layer));
        if extension.frame() != frame {
            extension.setFrame(frame);
        }
        if !placed {
            extension.setContentView(Some(&self.view));
            extension.setHidden(self.view.isHidden());
            extension.setAlphaValue(self.view.alphaValue());
            self.view.setAlphaValue(1.);
            layer.addSubview(extension);
            self.round();
        }
        let band = self._delegate.band(&self.view);
        // SAFETY: main-thread read of a live view.
        if unsafe { band.superview() }.is_none() {
            extension.addSubview(band);
        }
        band.setFrame(NSRect::new(NSPoint::ZERO, NSSize::new(frame.size.width, y)));
        self.place_in(NSRect::new(NSPoint::new(x, y), NSSize::new(width.max(0.), height.max(0.))));
    }

    /// Runs `f` on the page's extension while the page lies in it.
    fn extended(&self, f: impl FnOnce(&PageExtension)) -> bool {
        // SAFETY: main-thread read of a live view.
        let extension = self.extension.get().filter(|e| unsafe { e.superview() }.is_some());
        extension.map(|e| f(e)).is_some()
    }

    fn above_shell(&self) {
        let extended = self.extended(|extension| {
            extension.setContentView(None);
            self.view.setAlphaValue(extension.alphaValue());
            extension.removeFromSuperview();
        });
        if extended {
            self.bed.get().into_iter().for_each(|bed| bed.removeFromSuperview());
            // Out of sight until it is placed, as it would cover the toolbar for a frame.
            self.view.setFrameOrigin(NSPoint::new(-2. * self.view.frame().size.width, 0.));
            self.view.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable);
            self.host.view.addSubview(&self.view);
            self.round();
        }
    }

    /// In WebKit's full-screen window the page keeps square corners until it is handed back.
    pub fn set_corner_radius(&self, radius: f64) {
        objc2::DefinedClass::ivars(&*self._delegate).corner.set(radius);
        self.round();
    }

    /// The corners are the pane's: a page inside its extension has none of its own.
    fn round(&self) {
        if self.in_fullscreen() {
            return;
        }
        let radius = objc2::DefinedClass::ivars(&*self._delegate).corner.get();
        let extended = self.extended(|extension| round_corners(extension, radius));
        round_corners(&self.view, if extended { 0. } else { radius });
    }

    /// The colour scheme pages see (`prefers-color-scheme`) and form controls take: the shell's
    /// theme, not the system's.
    pub fn set_dark(&self, dark: bool) {
        // SAFETY: constant appearance names exported by AppKit.
        let name = unsafe { if dark { NSAppearanceNameDarkAqua } else { NSAppearanceNameAqua } };
        self.view.setAppearance(NSAppearance::appearanceNamed(name).as_deref());
    }

    /// Two-finger swipe back and forward and pinch to zoom.
    pub fn set_gestures(&self, on: bool) {
        // SAFETY: main-thread calls on a live web view.
        unsafe {
            self.view.setAllowsBackForwardNavigationGestures(on);
            self.view.setAllowsMagnification(on);
        }
    }

    pub fn set_search_menu(&self, label: Option<String>) {
        self._delegate.set_search_menu(label);
    }

    pub fn set_plain_menu(&self) {
        self._delegate.set_plain_menu();
    }

    pub fn set_page_entries(&self, on: bool) {
        self._delegate.set_page_entries(on);
    }

    pub fn set_assistant_menu(&self, commands: Option<Vec<String>>) {
        self._delegate.set_assistant_menu(commands);
    }

    /// Passkey and security-key sign-in (WebAuthn) for the next pages this view loads; on restores
    /// WebKit's own default. Passkeys from
    /// iCloud Keychain also need the `com.apple.developer.web-browser.public-key-credential` entitlement.
    pub fn set_passkeys(&self, on: bool) {
        // SAFETY: main-thread read; the view's configuration shares its live preferences object.
        let prefs = unsafe { self.view.configuration().preferences() };
        set_passkey_preferences(&prefs, on);
    }

    pub fn set_passwords(&self, vault: Option<&str>, palette: &[f32]) {
        crate::passwords::configure(&self.view, &self._delegate, vault, palette);
    }

    pub fn open_passwords(&self) {
        crate::passwords::show(&self.view);
    }

    pub fn set_visible(&self, visible: bool) {
        if !visible {
            crate::passwords::dismiss(&self.view);
            self.exit_fullscreen();
        }
        self.view.setHidden(!visible);
        if let Some(extension) = self.extension.get() {
            extension.setHidden(!visible);
        }
        if let Some(tab) = self.tab.as_ref().filter(|_| visible) {
            tab.activate();
        }
        if visible {
            self._delegate.sample_top(&self.view);
            self._delegate.follow_edge(&self.view);
        }
    }

    pub fn set_alpha(&self, alpha: f64) {
        let extended = self.extended(|extension| extension.setAlphaValue(alpha));
        self.view.setAlphaValue(if extended { 1. } else { alpha });
    }

    /// Orders the view above the other web views in the window.
    pub fn raise(&self) {
        if self.in_fullscreen() {
            return;
        }
        // SAFETY: main-thread read of a live view.
        match self.extension.get().and_then(|e| Some((e, unsafe { e.superview() }?))) {
            Some((extension, layer)) => layer.addSubview_positioned_relativeTo(extension, NSWindowOrderingMode::Above, None),
            None => self.host.view.addSubview_positioned_relativeTo(&self.view, NSWindowOrderingMode::Above, None),
        }
    }

    fn in_fullscreen(&self) -> bool {
        crate::delegates::holds_view(crate::delegates::fullscreen_state(&self.view))
    }

    /// Ends an element's full screen as Esc does; nothing once WebKit is already leaving it. Before
    /// WebKit's window has the view there is nothing to end yet: `Event::FullScreen` comes again then.
    pub fn exit_fullscreen(&self) {
        if !crate::delegates::shows_fullscreen(crate::delegates::fullscreen_state(&self.view)) {
            return;
        }
        let window = self.view.window().filter(|window| self.host.view.window().as_ref() != Some(window));
        // `closeAllMediaPresentations` forgets the view before it is back in its place, which leaves
        // the tab without a page.
        // SAFETY: main-thread reads of a live window and its controller, which answers the action
        // (checked) with any sender.
        unsafe {
            if let Some(controller) = window.and_then(|w| w.windowController()).filter(|c| c.respondsToSelector(sel!(cancelOperation:))) {
                let () = msg_send![&*controller, cancelOperation: None::<&AnyObject>];
            }
        }
    }

    /// A Lockdown view stays off, and turning it off closes an inspector that is open.
    pub fn set_inspectable(&self, on: bool) {
        let on = on && self._delegate.level() != ShieldLevel::Lockdown;
        if !on {
            self.toggle_inspector_if(true);
        }
        allow_inspector(&self.view, on);
    }

    /// Opens Web Inspector in a window of its own, or closes it; opening only where it is on.
    pub fn toggle_inspector(&self) {
        self.toggle_inspector_if(false);
    }

    fn toggle_inspector_if(&self, only_close: bool) {
        // SAFETY: main-thread calls on a live web view. `_inspector` is WebKit's `_WKInspector`
        // SPI (macOS 10.14.4 and later), checked before it is sent; `isVisible` returns a BOOL and
        // `show` and `close` take no argument.
        unsafe {
            if !self.view.respondsToSelector(sel!(_inspector)) {
                return;
            }
            let inspector: *mut objc2::runtime::AnyObject = msg_send![&*self.view, _inspector];
            let Some(inspector) = inspector.as_ref() else { return };
            let visible: bool = msg_send![inspector, isVisible];
            let supports_connected: bool = only_close && msg_send![inspector, respondsToSelector: sel!(isConnected)];
            let connected: bool = supports_connected && msg_send![inspector, isConnected];
            if visible || connected {
                let _: () = msg_send![inspector, close];
            } else if !only_close && self.view.isInspectable() {
                let _: () = msg_send![inspector, show];
            }
        }
    }

    pub fn focus(&self) {
        if let Some(window) = self.view.window() {
            window.makeFirstResponder(Some(&self.view));
        }
    }

    /// Whether no view of the window has the keyboard: a page that had it was taken out of the window
    /// or put elsewhere in it.
    pub fn keys_adrift(&self) -> bool {
        self.view.window().is_some_and(|w| w.firstResponder().is_none_or(|r| r.downcast::<objc2_app_kit::NSWindow>().is_ok()))
    }

    /// Hands the keyboard back to the window's own view, when this page or no view has it.
    pub fn unfocus(&self) {
        if (self.focused() || self.keys_adrift())
            && let Some(window) = self.view.window()
        {
            let shell = window.contentView();
            window.makeFirstResponder(shell.as_deref().map(|view| -> &objc2_app_kit::NSResponder { view }));
        }
    }

    /// Whether this page has its window's keyboard.
    pub fn focused(&self) -> bool {
        let responder = self.view.window().and_then(|w| w.firstResponder());
        responder.and_then(|r| r.downcast::<NSView>().ok()).is_some_and(|view| self.holds(&view))
    }

    /// Undoes typing if a field of this page has the keyboard; false when none has.
    pub fn undo_typing(&self) -> bool {
        let typing = self.focused() && crate::page_view::in_field(&self.view);
        if let Some(manager) = self.view.undoManager().filter(|m| typing && m.canUndo()) {
            manager.undo();
        }
        typing
    }

    /// Calls `pressed` for each click of the left or right button in the page, which still gets it.
    pub fn on_press(&self, pressed: impl Fn() + 'static) -> Option<crate::menu::EventMonitor> {
        use objc2_app_kit::NSEventMask;
        crate::menu::on_page_use(&self.view, NSEventMask::LeftMouseDown | NSEventMask::RightMouseDown, pressed)
    }

    /// Whether `focused`, the view with the keyboard, is in this page.
    pub fn holds(&self, focused: &NSView) -> bool {
        focused.isDescendantOf(&self.view)
    }

    /// Whether ad, tracker and cookie-banner rules apply in this view; a page-initiated navigation away from a
    /// paused site keeps them off until the shell loads a page again.
    pub fn filtered(&self) -> bool {
        self._delegate.filtered()
    }

    pub fn url(&self) -> Option<Url> {
        // SAFETY: main-thread read of a live web view.
        self._delegate.shown_url(to_url(unsafe { self.view.URL() }))
    }

    /// The page the view last committed, never one still loading or refused.
    pub fn committed_url(&self) -> Option<Url> {
        self._delegate.committed_url()
    }

    /// Whether the pop-up just refused was a link into the local network the user clicked for a new
    /// tab or peek; says so once.
    pub fn take_refused_link(&self, url: &Url) -> bool {
        self._delegate.take_refused_link(url)
    }

    /// Marks every match and moves to the next (or previous) one; `found` receives how many
    /// matches the page has and which one is current. WebKit draws the marks itself, out of the
    /// page's reach, through its private find API (Safari's); without it, the public one marks only
    /// the current match and cannot say which it is.
    pub fn find(&self, text: &str, backwards: bool, found: impl Fn(usize, Option<usize>) + 'static) {
        let lockdown = self._delegate.level() == ShieldLevel::Lockdown;
        if self.view.respondsToSelector(sel!(_findString:options:maxCount:)) && self.view.respondsToSelector(sel!(_setFindDelegate:)) {
            // WebKit numbers a new search's matches from wherever the selection is as if it were the
            // top, so a new text starts there; under Lockdown no script of Tarn's can move it.
            let found: Found = if lockdown { Rc::new(move |count, _| found(count, None)) } else { Rc::new(found) };
            let state = objc2::DefinedClass::ivars(&*self._delegate);
            let fresh = state.found.replace(Some((text.to_owned(), found))).is_none_or(|(old, _)| old != text);
            if !fresh && state.find_restart.get().1 {
                return;
            }
            // `_WKFindOptions`: CaseInsensitive, WrapAround, ShowOverlay, ShowFindIndicator, ShowHighlight, DetermineMatchIndex; Backwards.
            let options: usize = 1 | 1 << 4 | 1 << 5 | 1 << 6 | 1 << 7 | 1 << 9 | if backwards { 1 << 3 } else { 0 };
            let (view, delegate, text) = (self.view.clone(), self._delegate.clone(), text.to_owned());
            let search = move || {
                if objc2::DefinedClass::ivars(&*delegate).found.borrow().as_ref().is_none_or(|(running, _)| *running != text) {
                    return;
                }
                // SAFETY: both selectors exist on this WKWebView (checked above); the find delegate is a weak
                // property, and the delegate lives as long as the view; main thread.
                unsafe {
                    let _: () = msg_send![&*view, _setFindDelegate: &*delegate];
                    let _: () = msg_send![&*view, _findString: &*NSString::from_str(&text), options: options, maxCount: crate::page_scripts::FIND_COUNT_MAX];
                }
            };
            if fresh && !lockdown {
                let (restarting, id) = (Weak::from_retained(&self._delegate), state.find_restart.get().0 + 1);
                state.find_restart.set((id, true));
                return self.run_isolated(crate::page_scripts::FIND_RESTART, move |_| {
                    let Some(delegate) = restarting.load() else { return };
                    let restart = &objc2::DefinedClass::ivars(&*delegate).find_restart;
                    if restart.get() == (id, true) {
                        restart.set((id, false));
                        search();
                    }
                });
            }
            return search();
        }
        let mtm = self.view.mtm();
        let found = Rc::new(found);
        let view = self.view.clone();
        let count = find_count_script(text);
        // No script of Tarn's runs on a Lockdown page, so the native result stands as one match.
        // SAFETY: main-thread calls on a fresh configuration and a live web view; the block is
        // copied by WebKit and receives a valid result.
        unsafe {
            let config = WKFindConfiguration::new(mtm);
            config.setBackwards(backwards);
            config.setWraps(true);
            let done = RcBlock::new(move |result: std::ptr::NonNull<WKFindResult>| {
                if !result.as_ref().matchFound() {
                    return found(0, None);
                }
                if lockdown {
                    return found(1, None);
                }
                let found = found.clone();
                run_isolated(&view, &count, move |answer| found(find_count(true, &answer), None));
            });
            self.view.findString_withConfiguration_completionHandler(&NSString::from_str(text), Some(&config), &done);
        }
    }

    /// Hides the marker a find left; the match stays selected, as in Safari.
    pub fn clear_find(&self) {
        let state = objc2::DefinedClass::ivars(&*self._delegate);
        state.found.take();
        state.find_restart.set((state.find_restart.get().0, false));
        // WebKit has no public way to hide the match's marker; its private `_hideFindUI` does where it exists.
        if self.view.respondsToSelector(sel!(_hideFindUI)) {
            // SAFETY: the selector exists on this WKWebView (checked above), takes no arguments and returns nothing.
            let _: () = unsafe { msg_send![&*self.view, _hideFindUI] };
        }
    }

    /// Up to `FIND_MATCHES` snippets of the page's text around `query`, matched without case.
    pub fn find_text(&self, query: &str, done: impl Fn(Vec<String>) + 'static) {
        self.run_isolated(&find_text_script(query), move |found| done(find_snippets(&found)));
    }

    /// Lets the user point at an element of the top document: hovering outlines it, a click
    /// answers its selector, Escape or another pick answers an empty string. The selector comes
    /// from the page's own ids and classes, so callers check it before use. Nothing runs under
    /// Lockdown, where no script of Tarn's runs on the page.
    pub fn pick_element(&self, done: impl Fn(String) + 'static) {
        if self._delegate.level() == ShieldLevel::Lockdown {
            return;
        }
        self.run_isolated(PICKER, done);
    }

    /// `pick_element` answering the element's rectangle (`page_scripts::pick_rect_script`); empty
    /// under Lockdown.
    pub fn pick_rect(&self, done: impl Fn(String) + 'static) {
        self.read_isolated(&crate::page_scripts::pick_rect_script(), done);
    }

    /// Ends a pick that still waits, as Escape in the page does.
    pub fn stop_picking(&self) {
        self.read_isolated(crate::page_scripts::STOP_PICKING, |_| {});
    }

    /// Types `text` into the page's focused field (`page_scripts::insert_text_script`); "1" when
    /// it did, empty otherwise and under Lockdown.
    pub fn insert_text(&self, text: &str, done: impl Fn(String) + 'static) {
        self.read_isolated(&crate::page_scripts::insert_text_script(text), done);
    }

    /// Refuses every download of this view, and of pop-ups it opens, before anything is written.
    pub fn refuse_downloads(&self) {
        objc2::DefinedClass::ivars(&*self._delegate).no_downloads.set(true);
    }

    pub fn set_agent_gate(&self, gate: Option<crate::agent_scripts::Gate>) {
        if gate.is_some() {
            self.set_passwords(None, &[]);
        }
        *objc2::DefinedClass::ivars(&*self._delegate).agent_gate.borrow_mut() = gate;
    }

    /// Runs an agent's snapshot, action or wait (`agent_scripts`); empty under Lockdown.
    pub fn agent(&self, source: &str, done: impl Fn(String) + 'static) {
        self.read_isolated(source, done);
    }

    pub fn icon_links(&self, origin: &Url, done: impl Fn(String) + 'static) {
        match icon_links_script(origin) {
            Some(script) => self.run_isolated(&script, done),
            None => done(String::new()),
        }
    }

    /// The page's article for `reader::Article::parse`, or "1" with `probe` when it has one; empty
    /// when it has none. Read in the engine's isolated world.
    pub fn article(&self, origin: &Url, probe: bool, done: impl Fn(String) + 'static) {
        self.run_isolated(&crate::reader::script(&origin.origin().ascii_serialization(), probe), done);
    }

    pub fn fetch_icon(&self, origin: &Url, urls: &[Url], max_bytes: usize, done: impl Fn(String) + 'static) {
        match fetch_icon_script(origin, urls, max_bytes) {
            Some(script) => self.run_isolated(&script, done),
            None => done(String::new()),
        }
    }

    pub fn page_text(&self, origin: &Url, max_chars: usize, done: impl Fn(String, String) + 'static) {
        match page_text_script(origin, max_chars) {
            Some(script) => self.run_isolated(&crate::page_scripts::with_address(&script), crate::page_scripts::split_address(done)),
            None => done(String::new(), String::new()),
        }
    }

    /// Runs a read of Tarn's in the client world; `done` gets an empty string under Lockdown,
    /// where no script of Tarn's runs on the page.
    fn read_isolated(&self, body: &str, done: impl Fn(String) + 'static) {
        if self._delegate.level() == ShieldLevel::Lockdown {
            return done(String::new());
        }
        self.run_isolated(body, done);
    }

    /// Under Lockdown, where no script of Tarn's runs on the page, its process answers a question about its media.
    pub fn ping(&self, done: impl Fn() + 'static) {
        if self._delegate.level() == ShieldLevel::Lockdown {
            return self.media_playing(move |_| done());
        }
        self.run_isolated(crate::page_scripts::PING, move |_| done());
    }

    pub fn selected_text(&self, done: impl Fn(String, String) + 'static) {
        self.read_isolated(&crate::page_scripts::with_address(crate::page_scripts::SELECTED_TEXT), crate::page_scripts::split_address(done));
    }

    pub fn media_state(&self, done: impl Fn(String) + 'static) {
        self.read_isolated(&crate::page_scripts::media_state_script(), done);
    }

    pub fn meet_chat(&self, done: impl Fn(String) + 'static) {
        self.read_isolated(&crate::page_scripts::meet_chat_script(), done);
    }

    pub fn meet_send(&self, text: &str, done: impl Fn(String) + 'static) {
        self.read_isolated(&crate::page_scripts::meet_send_script(text), done);
    }

    /// WebKit treats every client world script as the user's gesture, so `play` is allowed, and a
    /// pause or seek lends the page one too (`docs/threat-model.md` S23).
    pub fn media_command(&self, command: crate::page_scripts::MediaCommand) {
        self.read_isolated(&crate::page_scripts::media_command_script(command), |_| {});
    }

    pub fn live_items(&self, origin: &Url, done: impl Fn(String, String) + 'static) {
        match crate::page_scripts::live_items_script(origin) {
            Some(script) => self.read_isolated(&crate::page_scripts::with_address(&script), crate::page_scripts::split_address(done)),
            None => done(String::new(), String::new()),
        }
    }

    /// The page's markup as it is now (`page_scripts::page_source_script`); empty under Lockdown.
    pub fn page_source(&self, origin: &Url, max_chars: usize, done: impl Fn(String) + 'static) {
        match crate::page_scripts::page_source_script(origin, max_chars) {
            Some(script) => self.read_isolated(&script, done),
            None => done(String::new()),
        }
    }

    /// The text of a JSON document WebKit shows at `origin`, if it is at most `max_bytes` in UTF-8;
    /// empty for any other document or once the tab shows another origin.
    pub fn json_text(&self, origin: &Url, max_bytes: usize, done: impl Fn(String) + 'static) {
        let Some(script) = json_text_script(origin, max_bytes) else { return };
        self.run_isolated(&script, done);
    }

    /// Runs a translation step in WebKit's client world; `done` gets an empty string under
    /// Lockdown, where no script of Tarn's runs on the page.
    pub fn translation_step(&self, step: &crate::translation::Step, done: impl Fn(String) + 'static) {
        if self._delegate.level() == ShieldLevel::Lockdown {
            return done(String::new());
        }
        self.run_isolated(&step.script(), done);
    }

    /// The storage of the top-level origin, read in WebKit's client world; `None` under Lockdown,
    /// for a non-web page, empty storage or more than `handover::MAX_BYTES`.
    pub fn read_storage(&self, done: impl FnOnce(Option<Storage>) + 'static) {
        let origin = self.url().as_ref().and_then(serialized_origin).filter(|_| self._delegate.level() != ShieldLevel::Lockdown);
        let Some(origin) = origin else { return done(None) };
        let done = std::cell::RefCell::new(Some(done));
        let script = format!("return {};", handover::read_script(&origin));
        self.run_isolated(&script, move |json| {
            if let Some(done) = done.take() {
                done(Storage::new(&origin, json));
            }
        });
    }

    /// Writes `storage` into the first document this view commits, if it has that origin; call
    /// before the first load. Only for a switch the user started, in the same profile; never
    /// under Lockdown. The script sits in the controller the view shares with the profile's
    /// other views at its level until that commit.
    pub fn hand_over(&self, storage: Storage) {
        if self._delegate.level() == ShieldLevel::Lockdown {
            return;
        }
        self._delegate.run_after_commit();
        let mtm = self.view.mtm();
        // SAFETY: main-thread calls on a live web view and a freshly created script; the client
        // world is out of page scripts' reach.
        unsafe {
            let controller = self.view.configuration().userContentController();
            let script = WKUserScript::initWithSource_injectionTime_forMainFrameOnly_inContentWorld(
                WKUserScript::alloc(mtm),
                &NSString::from_str(&handover::write_script(&storage)),
                WKUserScriptInjectionTime::AtDocumentStart,
                true,
                &WKContentWorld::defaultClientWorld(mtm),
            );
            controller.addUserScript(&script);
            self._delegate.after_commit(move || remove_user_script(&controller, &script));
        }
    }

    /// Runs `body` as an async function in WebKit's client content world, which page scripts can
    /// neither see nor alter; `done` receives its string result, or an empty string.
    fn run_isolated(&self, body: &str, done: impl Fn(String) + 'static) {
        run_isolated(&self.view, body, done);
    }

    pub fn is_muted(&self) -> bool {
        self.muted.get()
    }

    /// What sleeping would lose; nothing to read under Lockdown, where no script of Tarn's runs on the page,
    /// and `None` when the page could not say.
    pub fn page_keep(&self, done: impl Fn(Option<crate::page_scripts::PageKeep>) + 'static) {
        if self._delegate.level() == ShieldLevel::Lockdown {
            return done(Some(Default::default()));
        }
        self.run_isolated(crate::page_scripts::PAGE_KEEP, move |answer| done(crate::page_scripts::kept(&answer)));
    }

    pub fn scroll_to(&self, offset: (f64, f64)) {
        if self._delegate.level() != ShieldLevel::Lockdown {
            self.run_isolated(&crate::page_scripts::scroll_script(offset), |_| {});
        }
    }

    /// Whether the page is playing video or audio now, in any frame, or using the camera or microphone.
    /// WebKit calls the whole page paused once one of its elements is, even while another plays, so
    /// its private `_isPlayingAudio` is asked too where it exists.
    pub fn media_playing(&self, done: impl Fn(bool) + 'static) {
        use objc2_web_kit::WKMediaCaptureState;
        // SAFETY: main-thread calls on a live web view; WebKit copies the block, and `_isPlayingAudio`
        // exists on this view where it is called and returns a BOOL.
        unsafe {
            if self.view.cameraCaptureState() != WKMediaCaptureState::None || self.view.microphoneCaptureState() != WKMediaCaptureState::None {
                return done(true);
            }
            let audible = self.view.respondsToSelector(sel!(_isPlayingAudio)) && msg_send![&*self.view, _isPlayingAudio];
            let handler =
                RcBlock::new(move |state: objc2_web_kit::WKMediaPlaybackState| done(audible || state == objc2_web_kit::WKMediaPlaybackState::Playing));
            self.view.requestMediaPlaybackStateWithCompletionHandler(&handler);
        }
    }

    /// The id of the WebContent process the page runs in. WebKit has no public way to get it; its
    /// private `_webProcessIdentifier` is used where it exists.
    pub fn process_id(&self) -> Option<i32> {
        if !self.view.respondsToSelector(sel!(_webProcessIdentifier)) {
            return None;
        }
        // SAFETY: the selector exists on this WKWebView (checked above) and returns a `pid_t`, 0
        // while the page has no process.
        let pid: i32 = unsafe { msg_send![&*self.view, _webProcessIdentifier] };
        (pid > 0).then_some(pid)
    }

    /// Ends the processes WebKit keeps for this view's earlier pages; the shown page and its history
    /// stay, and Back loads the page again. There is no public API for it.
    pub fn drop_back_forward_cache(&self) {
        if self.view.respondsToSelector(sel!(_clearBackForwardCache)) {
            // SAFETY: the selector exists on this WKWebView (checked above), takes no argument and returns nothing.
            let () = unsafe { msg_send![&*self.view, _clearBackForwardCache] };
        }
    }

    /// WebKit has no public way to mute a page. Its private `_setPageMuted:` is used where it
    /// exists; otherwise the page's media elements are muted from the client content world.
    pub fn set_muted(&self, muted: bool) {
        self.muted.set(muted);
        let (get, set) = (sel!(_mediaMutedState), sel!(_setPageMuted:));
        if self.view.respondsToSelector(get) && self.view.respondsToSelector(set) {
            // SAFETY: both selectors exist on this WKWebView (checked above); they read and write
            // `_WKMediaMutedState`, an NSUInteger bit set whose bit 0 is audio. Other bits (capture
            // devices) are kept.
            unsafe {
                let state: usize = msg_send![&*self.view, _mediaMutedState];
                let _: () = msg_send![&*self.view, _setPageMuted: (state & !1) | usize::from(muted)];
            }
            return;
        }
        let script = crate::page_scripts::mute_script(muted);
        self.run_isolated(&script, |_| {});
    }

    pub fn print(&self) {
        if let Some(window) = self.view.window() {
            print(&self.view, &window, None, None);
        }
    }

    /// The visible part of the page as PNG, scaled to `width` points when given, or None when
    /// WebKit could not draw it. A scaled snapshot does not wait for a screen update, which a
    /// hidden background view may never get.
    pub fn snapshot_png(&self, width: Option<f64>, done: impl Fn(Option<Vec<u8>>) + 'static) {
        // SAFETY: main-thread calls on a live web view and a fresh configuration; WebKit copies
        // the block and passes an image or null, read only for the duration of the call.
        unsafe {
            let config = width.map(|w| {
                let config = WKSnapshotConfiguration::new(self.view.mtm());
                config.setSnapshotWidth(Some(&NSNumber::new_f64(w)));
                config.setAfterScreenUpdates(false);
                config
            });
            let handler = RcBlock::new(move |image: *mut NSImage, _: *mut NSError| done(image.as_ref().and_then(png)));
            self.view.takeSnapshotWithConfiguration_completionHandler(config.as_deref(), &handler);
        }
    }

    /// A PNG of `area` at the screen's scale. A full page is the document's area, which WebKit
    /// draws beyond the visible part; under Lockdown, where no script of Tarn's reads the
    /// document's size, it is the visible page.
    pub fn snapshot_rect(&self, area: crate::view_policy::SnapshotArea, done: impl Fn(Option<Vec<u8>>) + 'static) {
        use crate::view_policy::SnapshotArea;
        fn take(view: &WKWebView, rect: Option<NSRect>, done: Rc<dyn Fn(Option<Vec<u8>>)>) {
            // SAFETY: main-thread calls on a live web view and a fresh configuration; WebKit copies
            // the block and passes an image or null, read only for the duration of the call.
            unsafe {
                let config = WKSnapshotConfiguration::new(view.mtm());
                if let Some(rect) = rect {
                    config.setRect(rect);
                }
                config.setAfterScreenUpdates(false);
                let handler = RcBlock::new(move |image: *mut NSImage, _: *mut NSError| done(image.as_ref().and_then(png)));
                view.takeSnapshotWithConfiguration_completionHandler(Some(&config), &handler);
            }
        }
        let done: Rc<dyn Fn(Option<Vec<u8>>)> = Rc::new(done);
        let scale = self.view.window().map_or(2., |w| w.backingScaleFactor());
        match area.at_scale(scale) {
            None => done(None),
            Some(SnapshotArea::Rect { x, y, width, height }) => take(&self.view, Some(NSRect::new(NSPoint::new(x, y), NSSize::new(width, height))), done),
            Some(SnapshotArea::FullPage) if self._delegate.level() == ShieldLevel::Lockdown => take(&self.view, None, done),
            Some(SnapshotArea::FullPage) => {
                let view = self.view.clone();
                self.run_isolated(crate::page_scripts::DOCUMENT_SIZE, move |answer| match crate::page_scripts::document_size(&answer, scale) {
                    Some([x, y, w, h]) => take(&view, Some(NSRect::new(NSPoint::new(-x, -y), NSSize::new(w, h))), done.clone()),
                    None => done(None),
                });
            }
        }
    }

    /// The whole page as PDF, or None when WebKit could not create it.
    pub fn pdf(&self, done: impl Fn(Option<Vec<u8>>) + 'static) {
        // SAFETY: as in `snapshot_png`; the data or null is read only for the duration of the call.
        unsafe {
            let handler = RcBlock::new(move |data: *mut NSData, _: *mut NSError| done(data.as_ref().map(|d| d.to_vec())));
            self.view.createPDFWithConfiguration_completionHandler(None, &handler);
        }
    }

    /// Moves the page's video into Picture in Picture or back out of it, as `mode` says. WebKit
    /// treats the shell's script as a user gesture. `done` receives "pip", "open", "exit", "none"
    /// or "refused"; the automatic modes run nothing under Lockdown.
    pub fn picture_in_picture(&self, mode: PipMode, done: impl Fn(String) + 'static) {
        if mode != PipMode::Toggle && self._delegate.level() == ShieldLevel::Lockdown {
            return done("refused".into());
        }
        self.run_isolated(&picture_in_picture_script(mode), done);
    }

    pub fn is_loading(&self) -> bool {
        // SAFETY: main-thread read of a live web view.
        unsafe { self.view.isLoading() }
    }

    pub fn title(&self) -> String {
        crate::delegates::page_title(&self.view)
    }

    pub fn back(&self) {
        // SAFETY: main-thread calls on a live web view and its back-forward list.
        unsafe { self.history_step(item_url(self.view.backForwardList().backItem()), |view| view.goBack()) };
    }

    pub fn forward(&self) {
        // SAFETY: main-thread calls on a live web view and its back-forward list.
        unsafe { self.history_step(item_url(self.view.backForwardList().forwardItem()), |view| view.goForward()) };
    }

    /// The back (`true`) or forward list, nearest page first, up to the first entry without a
    /// readable address, so each item's position is its distance from the current page.
    pub fn history_list(&self, back: bool) -> Vec<crate::view_policy::HistoryItem> {
        let step: isize = if back { -1 } else { 1 };
        // SAFETY: main-thread reads of a live web view's back-forward list and its items.
        unsafe {
            let list = self.view.backForwardList();
            (1..)
                .map_while(|n| list.itemAtIndex(step * n))
                .map_while(|item| {
                    Some(crate::view_policy::HistoryItem { url: to_url(Some(item.URL()))?, title: item.title().map(|t| t.to_string()).unwrap_or_default() })
                })
                .collect()
        }
    }

    /// Goes to the page `offset` entries back (negative) or forward, as the user's Back does, if
    /// that entry still holds `url`.
    pub fn go_to_history(&self, offset: i32, url: &Url) {
        if offset == 0 {
            return;
        }
        // SAFETY: main-thread calls on a live web view and an item of its own back-forward list.
        unsafe {
            let Some(item) = self.view.backForwardList().itemAtIndex(offset as isize) else { return };
            let urls = item_url(Some(item.clone()));
            if urls.first() == Some(url) {
                self.history_step(urls, |view| view.goToBackForwardListItem(&item));
            }
        }
    }

    pub fn reload_from_origin(&self) {
        // SAFETY: main-thread calls on a live web view.
        unsafe { self.history_step(to_url(self.view.URL()).into_iter().collect(), |view| view.reloadFromOrigin()) };
    }

    pub fn reload(&self) {
        // SAFETY: main-thread calls on a live web view.
        unsafe { self.history_step(to_url(self.view.URL()).into_iter().collect(), |view| view.reload()) };
    }

    /// Counts the step as the user's only if WebKit starts a navigation for it, and only for a
    /// navigation to one of `urls`.
    fn history_step(&self, urls: Vec<Url>, step: impl FnOnce(&WKWebView) -> Option<Retained<WKNavigation>>) {
        self._delegate.let_go();
        self._delegate.set_history_step(urls);
        if step(&self.view).is_none() {
            self._delegate.set_history_step(Vec::new());
        }
    }

    /// Reloads a page whose content process ended; not the user's navigation, as a page can end
    /// its own process. An opened file loads again with its read grant.
    pub fn recover(&self) {
        let opened = self.url().filter(|u| objc2::DefinedClass::ivars(&*self._delegate).opened_files.borrow().contains(u));
        match opened {
            Some(url) => self.load_file(&url),
            // SAFETY: main-thread call on a live web view.
            None => drop(unsafe { self.view.reload() }),
        }
    }

    /// Also drops a load still waiting in `when_protected`, so the gate opening cannot start it.
    pub fn stop(&self) {
        self.queued.latest.set(self.queued.latest.get() + 1);
        self._delegate.let_go();
        // SAFETY: main-thread call on a live web view.
        unsafe { self.view.stopLoading() };
    }

    pub fn zoom(&self) -> f64 {
        // SAFETY: main-thread read of a live web view.
        unsafe { self.view.pageZoom() }
    }

    pub fn page_scale(&self, done: impl Fn(f64) + 'static) {
        // SAFETY: main-thread read of a live web view.
        done(unsafe { self.view.magnification() });
    }

    pub fn page_colour(&self) -> Option<u32> {
        // SAFETY: main-thread read of a live web view's colour, converted to a new sRGB colour it owns.
        let color = unsafe { self.view.underPageBackgroundColor().colorUsingColorSpace(&objc2_app_kit::NSColorSpace::sRGBColorSpace()) }?;
        let byte = |v: f64| (v.clamp(0., 1.) * 255.).round() as u32;
        let (r, g, b, a) = (color.redComponent(), color.greenComponent(), color.blueComponent(), color.alphaComponent());
        Some(byte(r) << 24 | byte(g) << 16 | byte(b) << 8 | byte(a))
    }

    pub fn set_zoom(&self, zoom: f64) {
        // SAFETY: main-thread call on a live web view.
        unsafe { self.view.setPageZoom(zoom.clamp(MIN_ZOOM, 3.0)) };
    }

    /// WebKit's opaque back-forward state, for hibernation and session restore.
    pub fn interaction_state(&self) -> Option<Vec<u8>> {
        if let Some(pending) = self.queued.restore.borrow().clone() {
            return Some(pending);
        }
        // SAFETY: main-thread read; the value is an NSData on macOS, checked by the downcast.
        let state = unsafe { self.view.interactionState() }?;
        Some(state.downcast::<NSData>().ok()?.to_vec())
    }

    /// Brings back the history `interaction_state` gave, or loads `address` where that history is
    /// damaged or stands at another page.
    pub fn restore_interaction_state(&self, bytes: &[u8], address: Option<&Url>) {
        let address = address.cloned();
        let data = NSData::with_bytes(bytes);
        *self.queued.restore.borrow_mut() = Some(bytes.to_vec());
        self.when_protected(None, move |view, delegate| {
            // SAFETY: main-thread calls; WebKit validates the archive and ignores invalid data.
            let url = to_url(unsafe {
                view.setInteractionState(Some(&data));
                view.URL()
            });
            if let Some(address) = address.filter(|a| url.as_ref() != Some(a)) {
                delegate.mark_shell_load(&address);
                return delegate.set_user_load(load_url(view, &address), &address);
            }
            delegate.set_history_step(url.into_iter().collect());
        });
    }
}

impl Drop for WebView {
    fn drop(&mut self) {
        self.set_passwords(None, &[]);
        for key in observed(&self.view) {
            // SAFETY: removes the observations added in `new`/`adopt` while both objects are alive.
            unsafe { self.view.removeObserver_forKeyPath(&self._delegate, &NSString::from_str(key)) };
        }
        if let Some(tab) = &self.tab {
            tab.close();
        }
        crate::tarn_webkit::forget_view(&self.view);
        self._delegate.run_after_commit();
        self.above_shell();
        detach(&self.view);
    }
}

/// Without a radius nothing is clipped: a mask makes Core Animation composite the page, its video
/// included, off screen.
pub(crate) fn round_corners(view: &NSView, radius: f64) {
    view.setWantsLayer(true);
    if let Some(layer) = view.layer() {
        layer.setCornerRadius(radius);
        layer.setMasksToBounds(radius > 0.);
        // SAFETY: a constant string static exported by Core Animation.
        layer.setCornerCurve(unsafe { objc2_quartz_core::kCACornerCurveContinuous });
    }
}

/// Gives `config` the process pool every web view shares, one that keeps a page process started
/// ahead, as Safari's does, so a new tab does not wait for one. WebKit only offers that through its
/// private process pool configuration; without it the view keeps WebKit's default pool.
pub(crate) fn share_process_pool(config: &WKWebViewConfiguration) {
    thread_local! {
        static POOL: std::cell::OnceCell<Option<Retained<objc2::runtime::AnyObject>>> = const { std::cell::OnceCell::new() };
    }
    let Some(pool) = POOL.with(|pool| pool.get_or_init(prewarming_pool).clone()) else { return };
    // SAFETY: `setProcessPool:` takes a WKProcessPool, which `pool` is.
    let () = unsafe { msg_send![config, setProcessPool: &*pool] };
}

fn prewarming_pool() -> Option<Retained<objc2::runtime::AnyObject>> {
    let settings = objc2::runtime::AnyClass::get(c"_WKProcessPoolConfiguration")?;
    let pool = objc2::runtime::AnyClass::get(c"WKProcessPool")?;
    if settings.instance_method(sel!(setPrewarmsProcessesAutomatically:)).is_none() || pool.instance_method(sel!(_initWithConfiguration:)).is_none() {
        return None;
    }
    // SAFETY: both selectors were checked above; `new` returns a retained configuration, and
    // `_initWithConfiguration:` consumes the allocated pool and returns it initialised or null.
    unsafe {
        let settings: Retained<objc2::runtime::AnyObject> = msg_send![settings, new];
        let () = msg_send![&*settings, setPrewarmsProcessesAutomatically: true];
        let allocated: *mut objc2::runtime::AnyObject = msg_send![pool, alloc];
        let pool: Retained<objc2::runtime::AnyObject> = Retained::from_raw(msg_send![allocated, _initWithConfiguration: &*settings])?;
        if pool.class().instance_method(sel!(_warmInitialProcess)).is_some() {
            let () = msg_send![&*pool, _warmInitialProcess];
        }
        Some(pool)
    }
}

/// `canGoBack`/`canGoForward` too, since `pushState` to the current URL changes only those;
/// `loading` for a Back or Forward within one document, which is only over when it ends;
/// `fullscreenState` tells the shell when WebKit takes the view into its own window.
const OBSERVED: [&str; 7] = ["title", "URL", "canGoBack", "canGoForward", "loading", "fullscreenState", "underPageBackgroundColor"];

/// WebKit's private name for the colour of the page's top row of pixels, `nil` unless the row is even.
pub(crate) const TOP_COLOUR: &str = "_sampledPageTopColor";
/// How far the row's colours may lie apart, as Safari sets it.
const EVEN: f64 = 5.;

fn observed(view: &WKWebView) -> impl Iterator<Item = &'static str> {
    OBSERVED.into_iter().chain(view.respondsToSelector(sel!(_sampledPageTopColor)).then_some(TOP_COLOUR))
}

fn sample_top_colour(config: &WKWebViewConfiguration) {
    if config.respondsToSelector(sel!(_setSampledPageTopColorMaxDifference:)) {
        // SAFETY: the configuration answers the selector (checked above), which takes a CGFloat.
        let () = unsafe { msg_send![config, _setSampledPageTopColorMaxDifference: EVEN] };
    }
}

pub(crate) fn top_colour(view: &WKWebView) -> Option<Retained<NSColor>> {
    if !view.respondsToSelector(sel!(_sampledPageTopColor)) {
        return None;
    }
    // SAFETY: the view answers the selector (checked above) with an NSColor or nil.
    unsafe { msg_send![view, _sampledPageTopColor] }
}

/// The colour of a view that has just grown where the page has not drawn yet; WebKit's own is the
/// system's, dark beside a light page.
pub(crate) fn fill_ahead(view: &WKWebView, colour: &NSColor) {
    if view.respondsToSelector(sel!(_setBackgroundColor:)) {
        // SAFETY: the view answers the selector (checked above), which takes an NSColor.
        let () = unsafe { msg_send![view, _setBackgroundColor: colour] };
    }
}

/// `colorAtX:y:` gives a picture's numbers as calibrated ones, whatever the picture's own space is.
fn in_space(colour: Retained<NSColor>, space: &objc2_app_kit::NSColorSpace) -> Retained<NSColor> {
    let mut parts = [0.; 4];
    if colour.numberOfComponents() != 4 || space.numberOfColorComponents() != 3 {
        return colour;
    }
    // SAFETY: the colour has the four components `parts` has room for, and the new one reads as many.
    unsafe {
        colour.getComponents(std::ptr::NonNull::from(&mut parts).cast());
        NSColor::colorWithColorSpace_components_count(space, std::ptr::NonNull::from(&parts).cast(), 4)
    }
}

/// The most frequent colour of the page's top row of pixels.
pub(crate) fn top_row(view: &WKWebView, done: impl Fn(Option<Retained<NSColor>>) + 'static) {
    const SAMPLES: isize = 128;
    let handler = RcBlock::new(move |image: *mut NSImage, _: *mut NSError| {
        // SAFETY: WebKit passes an image or null, read only for the duration of the call.
        let Some(rep) = (unsafe { image.as_ref() }).and_then(bitmap) else { return done(None) };
        let step = (rep.pixelsWide() / SAMPLES).max(1);
        let row: Vec<_> = (0..SAMPLES).filter_map(|n| rep.colorAtX_y(n * step, 0)).collect();
        done(crate::page_edge::usual(&row).cloned().map(|colour| in_space(colour, &rep.colorSpace())));
    });
    // SAFETY: main-thread calls on a live web view and a fresh configuration; WebKit copies the block.
    unsafe {
        let config = WKSnapshotConfiguration::new(view.mtm());
        config.setRect(NSRect::new(NSPoint::ZERO, NSSize::new(view.frame().size.width, 1.)));
        config.setAfterScreenUpdates(false);
        view.takeSnapshotWithConfiguration_completionHandler(Some(&config), &handler);
    }
}

pub(crate) fn blur(mtm: MainThreadMarker) -> Retained<NSVisualEffectView> {
    let blur = NSVisualEffectView::new(mtm);
    blur.setMaterial(NSVisualEffectMaterial::HUDWindow);
    blur.setBlendingMode(NSVisualEffectBlendingMode::WithinWindow);
    blur.setState(NSVisualEffectState::Active);
    blur
}

/// `size` but for a sheet that lies `inset` from three edges and reaches to the right one.
/// All of `size` but the sheet in it, which has `insets` at its left, top, right and bottom.
pub(crate) fn around_sheet(size: NSSize, [left, top, right, bottom]: [f64; 4], radius: f64) -> Retained<CAShapeLayer> {
    let path = NSBezierPath::bezierPathWithRect(NSRect::new(NSPoint::ZERO, size));
    let sheet = NSRect::new(NSPoint::new(left, bottom), NSSize::new((size.width - left - right).max(0.), (size.height - top - bottom).max(0.)));
    path.appendBezierPathWithRoundedRect_xRadius_yRadius(sheet, radius, radius);
    let shape = CAShapeLayer::new();
    shape.setPath(Some(&path.CGPath()));
    // SAFETY: a constant exported by Core Animation.
    shape.setFillRule(unsafe { kCAFillRuleEvenOdd });
    shape
}

/// The colours at the page's left edge, or at its right one, a row each, without the marks a text or a thin line leaves among them.
pub(crate) fn side_edge(view: &WKWebView, right: bool, done: impl Fn(Option<(Retained<NSBitmapImageRep>, Vec<crate::page_edge::Pixel>)>) + 'static) {
    const WIDTH: f64 = 12.;
    let handler = RcBlock::new(move |image: *mut NSImage, _: *mut NSError| {
        // SAFETY: WebKit passes an image or null, read only for the duration of the call.
        let rep = unsafe { image.as_ref() }.and_then(bitmap);
        done(rep.filter(|r| r.bitsPerPixel() == 32 && !r.isPlanar()).and_then(|rep| {
            let (rows, stride) = (rep.pixelsHigh() as usize, rep.bytesPerRow() as usize);
            // SAFETY: a meshed bitmap of 32-bit pixels owns `rows * stride` bytes, which nothing else uses meanwhile.
            let pixels = (!rep.bitmapData().is_null()).then(|| unsafe { std::slice::from_raw_parts_mut(rep.bitmapData(), rows * stride) })?;
            let edge = crate::page_edge::down_the_left(pixels, stride, rep.pixelsWide() as usize);
            for (row, colour) in pixels.chunks_exact_mut(stride).zip(&edge) {
                row.as_chunks_mut().0.fill(*colour);
            }
            Some((rep, edge))
        }));
    });
    // SAFETY: main-thread calls on a live web view and a fresh configuration; WebKit copies the block.
    unsafe {
        let config = WKSnapshotConfiguration::new(view.mtm());
        let page = view.frame().size;
        let from = if right { (page.width - WIDTH).max(0.) } else { 0. };
        config.setRect(NSRect::new(NSPoint::new(from, 0.), NSSize::new(WIDTH, page.height)));
        config.setAfterScreenUpdates(false);
        view.takeSnapshotWithConfiguration_completionHandler(Some(&config), &handler);
    }
}

fn observe(view: &WKWebView, delegate: &Delegate) {
    for key in observed(view) {
        // SAFETY: the WebView owns both objects and removes the observation in `Drop` before
        // either is released.
        unsafe {
            view.addObserver_forKeyPath_options_context(delegate, &NSString::from_str(key), NSKeyValueObservingOptions::empty(), std::ptr::null_mut());
        }
    }
}

fn detach(view: &WKWebView) {
    // SAFETY: main-thread teardown; clearing the delegates before the owner drops them.
    unsafe {
        view.stopLoading();
        view.setNavigationDelegate(None);
        view.setUIDelegate(None);
    }
    view.removeFromSuperview();
    // After an app's last window WebKit can hold the view on, and its page would run on with it.
    if view.respondsToSelector(sel!(_close)) {
        // SAFETY: a main-thread call without arguments or result, checked above.
        let () = unsafe { msg_send![view, _close] };
    }
}

fn item_url(item: Option<Retained<WKBackForwardListItem>>) -> Vec<Url> {
    // SAFETY: main-thread read of a live back-forward list item.
    item.and_then(|item| to_url(Some(unsafe { item.URL() }))).into_iter().collect()
}

pub(crate) fn load_url(view: &WKWebView, url: &Url) -> Option<Retained<objc2_web_kit::WKNavigation>> {
    let ns_url = NSURL::URLWithString(&NSString::from_str(url.as_str()))?;
    if url.scheme() == "file" {
        let folder = NSURL::fileURLWithPath(&NSString::from_str(nav_policy::file_read_access(url)?.to_str()?));
        // SAFETY: main-thread call with valid file URLs.
        return unsafe { view.loadFileURL_allowingReadAccessToURL(&ns_url, &folder) };
    }
    let request = NSURLRequest::requestWithURL(&ns_url);
    // SAFETY: main-thread call with a valid request.
    unsafe { view.loadRequest(&request) }
}

/// Local Web Inspector uses this preference, separate from the remote-inspection flag.
pub(crate) fn set_local_inspector(prefs: &WKPreferences, on: bool) {
    if prefs.respondsToSelector(sel!(_setDeveloperExtrasEnabled:)) {
        // SAFETY: the main-thread preferences object implements this WebKit setter taking a BOOL.
        unsafe {
            let _: () = msg_send![prefs, _setDeveloperExtrasEnabled: on];
        }
    }
}

pub(crate) fn configure_page_preferences(prefs: &WKPreferences, safe_browsing: bool) {
    // SAFETY: callers configure a new preferences object on the main thread.
    unsafe {
        prefs.setElementFullscreenEnabled(true);
        // Pop-ups need a user gesture; the delegate then applies the site's rule and the sets.
        prefs.setJavaScriptCanOpenWindowsAutomatically(false);
        prefs.setFraudulentWebsiteWarningEnabled(safe_browsing);
    }
    allow_picture_in_picture(prefs);
}

pub(crate) fn set_passkey_preferences(prefs: &WKPreferences, on: bool) {
    let class = WKPreferences::class();
    if !class.metaclass().responds_to(sel!(_features)) || !prefs.respondsToSelector(sel!(_setEnabled:forFeature:)) {
        return;
    }
    // SAFETY: `_features` (checked above) returns WebKit's `_WKFeature` objects, each with an NSString `key`.
    let features: Retained<NSArray<NSObject>> = unsafe { msg_send![class, _features] };
    for feature in features.iter() {
        // SAFETY: every `_WKFeature` answers `key` with a non-null NSString.
        let key: Retained<NSString> = unsafe { msg_send![&*feature, key] };
        if matches!(key.to_string().as_str(), "WebAuthenticationEnabled" | "WebAuthenticationASEnabled") {
            // SAFETY: every `_WKFeature` answers `defaultValue` with a BOOL; `_setEnabled:forFeature:`
            // (checked above) takes a BOOL and one of `_features`.
            let () = unsafe { msg_send![prefs, _setEnabled: on && msg_send![&*feature, defaultValue], forFeature: &*feature] };
        }
    }
}

/// macOS WebKit has no public switch for Picture in Picture, and video elements report it as
/// unsupported until WebKit's private preference is set; skipped where it does not exist.
fn allow_picture_in_picture(prefs: &objc2_web_kit::WKPreferences) {
    let set = sel!(_setAllowsPictureInPictureMediaPlayback:);
    if prefs.respondsToSelector(set) {
        // SAFETY: the selector exists on this WKPreferences (checked above) and takes a BOOL.
        unsafe {
            let _: () = msg_send![prefs, _setAllowsPictureInPictureMediaPlayback: objc2::runtime::Bool::YES];
        }
    }
}

/// `setInspectable:` alone only lets Safari inspect the page; Web Inspector in the app also needs
/// WebKit's private preference, of which every page has its own copy. Never on a page whose data
/// store is not permanent: the inspector's is.
fn allow_inspector(view: &WKWebView, on: bool) {
    // SAFETY: main-thread calls on a live web view, whose preferences are its own copy.
    unsafe {
        let on = on && view.configuration().websiteDataStore().isPersistent();
        view.setInspectable(on);
        set_local_inspector(&view.configuration().preferences(), on);
    }
}

/// Docked, WebKit's inspector would lay the page out itself, against the shell. It docks only
/// beside a view with room for it, which this one never has; WebKit holds it weakly.
fn undock_inspector(view: &WKWebView) -> Option<Retained<NSView>> {
    view.respondsToSelector(sel!(_setInspectorAttachmentView:)).then(|| {
        let undocked = NSView::new(view.mtm());
        // SAFETY: the setter exists on this view (checked above) and takes an NSView.
        let _: () = unsafe { msg_send![view, _setInspectorAttachmentView: &*undocked] };
        undocked
    })
}

fn bitmap(image: &NSImage) -> Option<Retained<NSBitmapImageRep>> {
    // SAFETY: a null rect and context ask for the image's best representation at its own size.
    let cg = unsafe { image.CGImageForProposedRect_context_hints(std::ptr::null_mut(), None, None) }?;
    Some(NSBitmapImageRep::initWithCGImage(MainThreadMarker::new()?.alloc(), &cg))
}

fn png(image: &NSImage) -> Option<Vec<u8>> {
    let rep = bitmap(image)?;
    rep.setSize(image.size());
    // SAFETY: an empty dictionary is a valid property list for PNG.
    let data = unsafe { rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) }?;
    Some(data.to_vec())
}

/// "Version/x Safari/y" so the user agent matches Safari's instead of standing out (S15).
pub(crate) fn safari_application_name() -> Option<Retained<NSString>> {
    let bundle = NSBundle::bundleWithPath(&NSString::from_str("/Applications/Safari.app"))?;
    let info = bundle.infoDictionary()?;
    let version = info.objectForKey(&NSString::from_str("CFBundleShortVersionString"))?;
    let version = version.downcast::<NSString>().ok()?;
    Some(NSString::from_str(&format!("Version/{version} Safari/605.1.15")))
}

/// WebKit can only remove all user scripts at once, so the others are added back.
fn remove_user_script(controller: &WKUserContentController, script: &WKUserScript) {
    // SAFETY: main thread (WebKit's navigation delegate calls run there); both objects are live.
    unsafe {
        let others: Vec<_> = controller.userScripts().iter().filter(|s| !std::ptr::eq(&**s, script)).collect();
        controller.removeAllUserScripts();
        for other in others {
            controller.addUserScript(&other);
        }
    }
}

impl crate::tarn_ext::ExtensionView for WebView {
    fn set_extension_gate(&self, gate: crate::tarn_ext::Gate) {
        crate::tarn_webkit::set_gate(&self.view, &self._delegate, gate);
    }

    fn set_extension_menu(&self, menu: crate::tarn_ext::ExtensionMenu) {
        self._delegate.set_extension_menu(menu);
    }

    fn add_extension_scripts(&self, scripts: Rc<crate::tarn_ext::WorldScripts>) {
        crate::tarn_webkit::add_scripts(&self.view, scripts);
    }

    fn remove_extension_scripts(&self, world: &crate::tarn_ext::World) {
        crate::tarn_webkit::remove_scripts(&self.view, world);
    }

    fn post_extension_message(&self, world: &crate::tarn_ext::World, frame: Option<crate::tarn_ext::FrameId>, json: &str) {
        crate::tarn_webkit::post(&self.view, world, frame, json);
    }

    fn run_extension_script(&self, world: &crate::tarn_ext::World, run: &crate::tarn_ext::ScriptRun, request: u64) {
        crate::tarn_webkit::run(&self.view, world, run, request);
    }
}

/// Whether ⌥ is down now, wherever the key events go.
pub fn option_held() -> bool {
    objc2_app_kit::NSEvent::modifierFlags_class().contains(objc2_app_kit::NSEventModifierFlags::Option)
}

/// Whether Shift is down now, also before any window has had a key event.
pub fn shift_held() -> bool {
    objc2_app_kit::NSEvent::modifierFlags_class().contains(objc2_app_kit::NSEventModifierFlags::Shift)
}

/// Whether ⌃, ⌥ or ⌘ is down now, also while a web view has the keyboard and takes its key events.
pub fn modifier_held() -> bool {
    use objc2_app_kit::NSEventModifierFlags as F;
    objc2_app_kit::NSEvent::modifierFlags_class().intersects(F::Control | F::Option | F::Command)
}

/// The `[left, top, right, bottom]` fractions of display `display` (its CGDirectDisplayID, which
/// GPUI uses as the display id) the menu bar and Dock cover.
pub fn screen_insets(display: u32) -> [f64; 4] {
    let Some(mtm) = MainThreadMarker::new() else { return [0.; 4] };
    let key = NSString::from_str("NSScreenNumber");
    let number =
        |s: &objc2_app_kit::NSScreen| s.deviceDescription().objectForKey(&key).and_then(|n| n.downcast::<NSNumber>().ok()).map(|n| n.unsignedIntValue());
    let Some(screen) = objc2_app_kit::NSScreen::screens(mtm).iter().find(|s| number(s) == Some(display)) else { return [0.; 4] };
    let (f, v) = (screen.frame(), screen.visibleFrame());
    let (w, h) = (f.size.width, f.size.height);
    if w <= 0. || h <= 0. {
        return [0.; 4];
    }
    // AppKit's y axis points up.
    [
        (v.origin.x - f.origin.x) / w,
        (f.origin.y + h - v.origin.y - v.size.height) / h,
        (f.origin.x + w - v.origin.x - v.size.width) / w,
        (v.origin.y - f.origin.y) / h,
    ]
}

/// How long ago the user last pressed a key, clicked, dragged or scrolled, in any app; moving the
/// pointer alone does not count.
pub fn input_idle() -> std::time::Duration {
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventSourceSecondsSinceLastEventType(state: i32, event_type: u32) -> f64;
    }
    // kCGEventLeftMouseDown, kCGEventRightMouseDown, kCGEventLeftMouseDragged, kCGEventRightMouseDragged,
    // kCGEventKeyDown, kCGEventScrollWheel, kCGEventOtherMouseDown, kCGEventOtherMouseDragged.
    const USED: [u32; 8] = [1, 3, 6, 7, 10, 22, 25, 27];
    let seconds = USED
        .iter()
        // SAFETY: both arguments are plain values, no pointer is passed: 0 is
        // kCGEventSourceStateCombinedSessionState and `kind` a CGEventType.
        .map(|&kind| unsafe { CGEventSourceSecondsSinceLastEventType(0, kind) })
        .fold(f64::INFINITY, f64::min);
    std::time::Duration::try_from_secs_f64(seconds).unwrap_or_default()
}

/// Whether Tarn is the frontmost app.
pub fn app_active() -> bool {
    objc2::MainThreadMarker::new().is_some_and(|mtm| objc2_app_kit::NSApplication::sharedApplication(mtm).isActive())
}

/// Shows a file in Finder without opening it.
pub fn reveal_in_finder(path: &std::path::Path) {
    let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
    NSWorkspace::sharedWorkspace().activateFileViewerSelectingURLs(&objc2_foundation::NSArray::from_retained_slice(&[url]));
}

/// The folder the system saves screenshots in when the user moved it from the Desktop (`com.apple.screencapture`).
pub fn screenshot_location() -> Option<std::path::PathBuf> {
    let defaults = NSUserDefaults::initWithSuiteName(NSUserDefaults::alloc(), Some(&NSString::from_str("com.apple.screencapture")))?;
    let location = defaults.stringForKey(&NSString::from_str("location"))?.to_string();
    let path = match location.strip_prefix("~/") {
        Some(rest) => std::env::home_dir()?.join(rest),
        None => std::path::PathBuf::from(location),
    };
    path.is_absolute().then_some(path)
}

/// The system "Reduce motion" accessibility setting.
pub fn reduce_motion() -> bool {
    NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
}

/// The running app bundle's identifier; `None` for a binary run outside a bundle.
pub fn bundle_identifier() -> Option<String> {
    NSBundle::mainBundle().bundleIdentifier().map(|id| id.to_string())
}

/// Whether another process of this app bundle runs.
pub fn runs_twice() -> bool {
    let Some(id) = NSBundle::mainBundle().bundleIdentifier() else { return false };
    // SAFETY: the class method takes a string and returns an array of `NSRunningApplication`.
    let running: Retained<NSArray<AnyObject>> = unsafe { msg_send![objc2::class!(NSRunningApplication), runningApplicationsWithBundleIdentifier: &*id] };
    running.iter().any(|app| {
        // SAFETY: `processIdentifier` is an `NSRunningApplication` property of type `pid_t`.
        let pid: i32 = unsafe { msg_send![&*app, processIdentifier] };
        u32::try_from(pid) != Ok(std::process::id())
    })
}

/// Whether macOS opens web links from other apps in this app bundle; false outside a bundle.
pub fn is_default_browser() -> bool {
    let bundle = NSBundle::mainBundle();
    if bundle.bundleIdentifier().is_none() {
        return false;
    }
    let Some(probe) = NSURL::URLWithString(&NSString::from_str("https://example.com/")) else { return false };
    let handler = NSWorkspace::sharedWorkspace().URLForApplicationToOpenURL(&probe);
    let path = |url: &NSURL| url.URLByStandardizingPath().and_then(|u| u.path()).map(|p| p.to_string());
    handler.as_deref().and_then(path).is_some_and(|h| Some(h) == path(&bundle.bundleURL()))
}

/// The icon macOS shows for the first installed app among `bundles`, as PNG, from the image size
/// nearest above `pixels`. Reads local files only.
pub fn app_icon_png(bundles: &[&str], pixels: isize) -> Option<Vec<u8>> {
    let workspace = NSWorkspace::sharedWorkspace();
    let app = bundles.iter().find_map(|id| workspace.URLForApplicationWithBundleIdentifier(&NSString::from_str(id)))?;
    let reps = NSBitmapImageRep::imageRepsWithData(&*workspace.iconForFile(&*app.path()?).TIFFRepresentation()?);
    let rep = reps.iter().filter_map(|r| r.downcast::<NSBitmapImageRep>().ok()).min_by_key(|r| {
        let w = r.pixelsWide();
        if w >= pixels { w - pixels } else { isize::MAX / 2 - w }
    })?;
    // SAFETY: an empty dictionary is a valid property list for PNG.
    let data = unsafe { rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) }?;
    Some(data.to_vec())
}

/// Asks macOS to make this app bundle the handler for `http` and `https`; macOS confirms with
/// the user first, so the result shows later in `is_default_browser`.
pub fn make_default_browser() {
    let bundle = NSBundle::mainBundle();
    if bundle.bundleIdentifier().is_none() {
        return;
    }
    let workspace = NSWorkspace::sharedWorkspace();
    for scheme in ["http", "https"] {
        workspace.setDefaultApplicationAtURL_toOpenURLsWithScheme_completionHandler(&bundle.bundleURL(), &NSString::from_str(scheme), None);
    }
}

/// A modal alert for when no window can show the message; returns once the user dismisses it.
pub fn alert(message: &str, detail: &str) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    objc2_app_kit::NSApplication::sharedApplication(mtm).activate();
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(message));
    alert.setInformativeText(&NSString::from_str(detail));
    alert.runModal();
}

/// Hands a URL to the app registered for its scheme. Callers must have asked the user first.
pub fn open_external(url: &Url) -> bool {
    NSURL::URLWithString(&NSString::from_str(url.as_str())).is_some_and(|u| NSWorkspace::sharedWorkspace().openURL(&u))
}

/// Runs `body` as an async function in the shell's isolated world and hands `done` its string
/// answer, empty for anything else.
pub(crate) fn run_isolated(view: &WKWebView, body: &str, done: impl Fn(String) + 'static) {
    let mtm = view.mtm();
    // SAFETY: main-thread call on a live web view; WebKit copies the block and passes a
    // retained result or null, which is only read as an NSString after a class check.
    unsafe {
        let world = WKContentWorld::defaultClientWorld(mtm);
        let handler = RcBlock::new(move |result: *mut objc2::runtime::AnyObject, _error: *mut objc2_foundation::NSError| {
            let text = result.as_ref().and_then(|r| r.downcast_ref::<NSString>()).map(|s| s.to_string()).unwrap_or_default();
            done(text);
        });
        view.callAsyncJavaScript_arguments_inFrame_inContentWorld_completionHandler(&NSString::from_str(body), None, None, &world, Some(&handler));
    }
}
