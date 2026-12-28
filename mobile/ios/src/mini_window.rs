// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The mini window on an iPad: a link from another app in a scene of its own, with its title, its
//! site, Open in Tarn and close over the page. The shell renders the page as `tarn.miniwebview`, a
//! web view whose view this scene's window holds.

use std::cell::RefCell;
use std::ptr::NonNull;
use std::rc::{Rc, Weak};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread, MainThreadMarker, MainThreadOnly};
use objc2_foundation::{NSArray, NSDictionary, NSError, NSNotification, NSNotificationCenter, NSNumber, NSString, NSUserActivity};
use objc2_ui_kit::{
    NSLayoutConstraint, NSObjectUIAccessibility, UIAction, UIApplication, UIButton, UIButtonType, UIColor, UIControlState, UIDevice, UIFont, UIImage, UILabel,
    UILayoutConstraintAxis, UIScene, UISceneDidDisconnectNotification, UISceneSession, UISceneSessionActivationRequest, UISceneWillConnectNotification,
    UIStackView, UIStackViewAlignment, UIUserInterfaceIdiom, UIUserInterfaceStyle, UIView, UIViewController, UIWindow, UIWindowScene,
    UIWindowSceneActivationRequestOptions, UIWindowSceneProminentPlacement,
};
use serde_json::{Value, json};

use crate::component::{Inner, TarnWebView};
use crate::host::{PageContext, PageHost};

const ACTIVITY: &str = "de.quavon.tarn.mini";
/// `mini_window::EVENT` of the shell: what the buttons report.
const EVENT: &str = "mini";

struct Shown {
    window: Retained<UIWindow>,
    session: Retained<UISceneSession>,
    title: Retained<UILabel>,
    site: Retained<UILabel>,
}

struct Mini {
    page: Retained<UIView>,
    inner: Weak<Inner>,
    heading: (String, String, bool),
    warning: Option<String>,
    shown: Option<Shown>,
    /// Open in Tarn was asked for, so the page moves into a tab when the shell drops the window.
    opening: bool,
}

thread_local! {
    static MINI: RefCell<Option<Mini>> = const { RefCell::new(None) };
    /// The sessions of Tarn's own windows, which the mini window's scene leaves alone.
    static MAIN: RefCell<Vec<Retained<UISceneSession>>> = const { RefCell::new(Vec::new()) };
    static OBSERVERS: RefCell<Vec<Retained<ProtocolObject<dyn NSObjectProtocol>>>> = const { RefCell::new(Vec::new()) };
}

/// Whether this is an iPad that shows several scenes; it then starts watching the scenes that
/// connect, for the mini window's.
pub fn supported(mtm: MainThreadMarker) -> bool {
    let app = UIApplication::sharedApplication(mtm);
    if UIDevice::currentDevice(mtm).userInterfaceIdiom() != UIUserInterfaceIdiom::Pad || !app.supportsMultipleScenes() {
        return false;
    }
    if OBSERVERS.with(|o| o.borrow().is_empty()) {
        for session in app.openSessions() {
            // A mini window left from an earlier run goes.
            if is_mini(&session) {
                app.requestSceneSessionDestruction_options_errorHandler(&session, None, None);
            } else {
                MAIN.with(|m| m.borrow_mut().push(session));
            }
        }
        let center = NSNotificationCenter::defaultCenter();
        let watch = |name, f: fn(MainThreadMarker, &UIScene)| {
            let block = RcBlock::new(move |note: NonNull<NSNotification>| {
                // SAFETY: UIKit posts scene notifications on the main thread, with a live notification.
                let (mtm, note) = (unsafe { MainThreadMarker::new_unchecked() }, unsafe { note.as_ref() });
                if let Some(scene) = note.object().and_then(|o| o.downcast::<UIScene>().ok()) {
                    f(mtm, &scene);
                }
            });
            // SAFETY: the block is retained by the notification center and only runs on the main thread.
            unsafe { center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &block) }
        };
        // SAFETY: reading immutable UIKit constants.
        let (connect, disconnect) = unsafe { (UISceneWillConnectNotification, UISceneDidDisconnectNotification) };
        OBSERVERS.with(|o| o.borrow_mut().extend([watch(connect, connected), watch(disconnect, disconnected)]));
    }
    true
}

fn is_mini(session: &UISceneSession) -> bool {
    session.userInfo().is_some_and(|info| info.objectForKey(&NSString::from_str(ACTIVITY)).is_some())
}

fn is_main(session: &UISceneSession) -> bool {
    MAIN.with(|m| m.borrow().iter().any(|s| s.isEqual(Some(session))))
}

/// A scene connects: the mini window's, while one waits for its scene. Any other scene not marked
/// as a mini window is Tarn's own window; a marked one left from earlier goes.
fn connected(mtm: MainThreadMarker, scene: &UIScene) {
    let session = scene.session();
    if is_main(&session) {
        return;
    }
    let waiting = MINI.with(|m| m.borrow().as_ref().is_some_and(|m| m.shown.is_none()));
    if !waiting && !is_mini(&session) {
        MAIN.with(|m| m.borrow_mut().push(session));
        return;
    }
    let Some(scene) = scene.downcast_ref::<UIWindowScene>().filter(|_| waiting) else {
        UIApplication::sharedApplication(mtm).requestSceneSessionDestruction_options_errorHandler(&session, None, None);
        return;
    };
    let window = UIWindow::initWithWindowScene(UIWindow::alloc(mtm), scene);
    let controller = UIViewController::new(mtm);
    let Some(root) = controller.view() else { return };
    root.setBackgroundColor(Some(&UIColor::systemBackgroundColor()));
    let (title, site) = (UILabel::new(mtm), UILabel::new(mtm));
    // SAFETY: UILabel's setters on the main thread, with fonts and a colour UIKit made.
    unsafe {
        title.setFont(Some(&UIFont::boldSystemFontOfSize(16.)));
        site.setFont(Some(&UIFont::systemFontOfSize(13.)));
        site.setTextColor(Some(&UIColor::secondaryLabelColor()));
    }
    let heading =
        UIStackView::initWithArrangedSubviews(UIStackView::alloc(mtm), &NSArray::from_retained_slice(&[title.clone().into_super(), site.clone().into_super()]));
    heading.setAxis(UILayoutConstraintAxis::Vertical);
    let open = button(mtm, "open");
    open.setTitle_forState(Some(&NSString::from_str("Open in Tarn")), UIControlState::Normal);
    let close = button(mtm, "close");
    close.setImage_forState(UIImage::systemImageNamed(&NSString::from_str("xmark.circle.fill")).as_deref(), UIControlState::Normal);
    close.setAccessibilityLabel(Some(&NSString::from_str("Close")), mtm);
    let header = UIStackView::initWithArrangedSubviews(
        UIStackView::alloc(mtm),
        &NSArray::from_retained_slice(&[heading.into_super(), open.into_super().into_super(), close.into_super().into_super()]),
    );
    header.setAxis(UILayoutConstraintAxis::Horizontal);
    header.setAlignment(UIStackViewAlignment::Center);
    header.setSpacing(12.);
    header.setLayoutMargins(objc2_ui_kit::UIEdgeInsets { top: 8., left: 16., bottom: 8., right: 12. });
    header.setLayoutMarginsRelativeArrangement(true);
    let Some(page) = MINI.with(|m| m.borrow().as_ref().map(|m| m.page.clone())) else { return };
    page.removeFromSuperview();
    let column = UIStackView::initWithArrangedSubviews(UIStackView::alloc(mtm), &NSArray::from_retained_slice(&[header.into_super(), page]));
    column.setAxis(UILayoutConstraintAxis::Vertical);
    column.setTranslatesAutoresizingMaskIntoConstraints(false);
    root.addSubview(&column);
    let guide = root.safeAreaLayoutGuide();
    NSLayoutConstraint::activateConstraints(
        &NSArray::from_retained_slice(&[
            column.topAnchor().constraintEqualToAnchor(&guide.topAnchor()),
            column.bottomAnchor().constraintEqualToAnchor(&root.bottomAnchor()),
            column.leadingAnchor().constraintEqualToAnchor(&root.leadingAnchor()),
            column.trailingAnchor().constraintEqualToAnchor(&root.trailingAnchor()),
        ]),
        mtm,
    );
    let mark = NSNumber::new_bool(true);
    // SAFETY: a dictionary of NSString keys to objects, the type `userInfo` holds.
    unsafe { session.setUserInfo(Some(&NSDictionary::from_slices(&[&*NSString::from_str(ACTIVITY)], &[mark.as_ref()]))) };
    window.setRootViewController(Some(&controller));
    window.makeKeyAndVisible();
    MINI.with(|m| {
        if let Some(mini) = m.borrow_mut().as_mut() {
            mini.shown = Some(Shown { window, session, title, site });
            show(mini);
        }
    });
}

/// The user dismissed the mini window's scene: the shell drops its page.
fn disconnected(_: MainThreadMarker, scene: &UIScene) {
    let session = scene.session();
    let ours = MINI.with(|m| {
        let mut mini = m.borrow_mut();
        let shown = mini.as_mut().and_then(|m| m.shown.take_if(|s| s.session.isEqual(Some(&session))))?;
        shown.window.setHidden(true);
        mini.as_ref().map(|m| m.inner.clone())
    });
    if let Some(inner) = ours.and_then(|i| i.upgrade()) {
        inner.emit(EVENT, json!({ "action": "close" }));
    }
}

fn button(mtm: MainThreadMarker, action: &'static str) -> Retained<UIButton> {
    let handler = RcBlock::new(move |_: NonNull<UIAction>| {
        let inner = MINI.with(|m| m.borrow().as_ref().map(|m| m.inner.clone()));
        if let Some(inner) = inner.and_then(|i| i.upgrade()) {
            emit_action(&inner, action);
        }
    });
    // SAFETY: UIAction copies the handler block, which only runs on the main thread.
    let action = unsafe { UIAction::actionWithHandler(RcBlock::as_ptr(&handler), mtm) };
    UIButton::buttonWithType_primaryAction(UIButtonType::System, Some(&action), mtm)
}

fn emit_action(inner: &Rc<Inner>, action: &str) {
    if action == "open" {
        MINI.with(|m| m.borrow_mut().as_mut().filter(|m| m.inner.ptr_eq(&Rc::downgrade(inner))).map(|m| m.opening = true));
    }
    inner.emit(EVENT, json!({ "action": action }));
}

fn show(mini: &Mini) {
    let Some(shown) = &mini.shown else { return };
    let (title, site, dark) = &mini.heading;
    shown.title.setText(Some(&NSString::from_str(title)));
    let named = mini.warning.as_ref().map_or_else(|| site.clone(), |warning| format!("{warning} \u{b7} {site}"));
    shown.site.setText(Some(&NSString::from_str(&named)));
    let ink = if mini.warning.is_some() { UIColor::labelColor() } else { UIColor::secondaryLabelColor() };
    // SAFETY: a label's setter on the main thread, with a colour UIKit made.
    unsafe { shown.site.setTextColor(Some(&ink)) };
    shown.window.setOverrideUserInterfaceStyle(if *dark { UIUserInterfaceStyle::Dark } else { UIUserInterfaceStyle::Light });
    if let Some(scene) = shown.window.windowScene() {
        scene.setTitle(Some(&NSString::from_str(title)));
    }
}

/// Asks for the mini window's scene; when the system refuses one, the page opens in a tab.
fn open(mtm: MainThreadMarker, inner: &Rc<Inner>) {
    close(None);
    MINI.with(|m| {
        *m.borrow_mut() =
            Some(Mini { page: inner.root.clone(), inner: Rc::downgrade(inner), heading: Default::default(), warning: None, shown: None, opening: false });
    });
    let request = UISceneSessionActivationRequest::request();
    let activity = NSUserActivity::initWithActivityType(NSUserActivity::alloc(), &NSString::from_str(ACTIVITY));
    request.setUserActivity(Some(&activity));
    let options = UIWindowSceneActivationRequestOptions::new(mtm);
    options.setPlacement(Some(&UIWindowSceneProminentPlacement::prominentPlacement()));
    request.setOptions(Some(&options));
    let weak = Rc::downgrade(inner);
    let refused = RcBlock::new(move |_: NonNull<NSError>| {
        if let Some(inner) = weak.upgrade() {
            emit_action(&inner, "open");
        }
    });
    UIApplication::sharedApplication(mtm).activateSceneSessionForRequest_errorHandler(&request, Some(&refused));
}

/// Closes the mini window of `of`, or any; whether Open in Tarn was asked for.
fn close(of: Option<&Weak<Inner>>) -> bool {
    let Some(mini) = MINI.with(|m| m.borrow_mut().take_if(|m| of.is_none_or(|of| of.ptr_eq(&m.inner)))) else { return false };
    mini.page.removeFromSuperview();
    if let Some(shown) = mini.shown {
        shown.window.setHidden(true);
        let mtm = shown.window.mtm();
        UIApplication::sharedApplication(mtm).requestSceneSessionDestruction_options_errorHandler(&shown.session, None, None);
    }
    mini.opening
}

/// The shell's element for the mini window's page; its own view in Tarn's window is empty.
pub(crate) struct MiniWebView {
    page: TarnWebView,
    placeholder: Retained<UIView>,
}

impl MiniWebView {
    pub(crate) fn new(context: PageContext) -> Self {
        let inner = crate::component::inner(context);
        let mtm = inner.mtm;
        open(mtm, &inner);
        Self { page: TarnWebView(inner), placeholder: UIView::new(mtm) }
    }
}

impl PageHost for MiniWebView {
    fn view(&self) -> &UIView {
        &self.placeholder
    }

    fn set_prop(&mut self, name: &str, value: Option<&Value>) {
        let text = || value.and_then(Value::as_str).unwrap_or_default().to_owned();
        MINI.with(|m| {
            if let Some(mini) = m.borrow_mut().as_mut() {
                match name {
                    "miniTitle" => mini.heading.0 = text(),
                    "miniSite" => mini.heading.1 = text(),
                    "miniWarning" => mini.warning = value.and_then(Value::as_str).map(str::to_owned),
                    "dark" => mini.heading.2 = value.and_then(Value::as_bool).unwrap_or(false),
                    _ => return,
                }
                show(mini);
            }
        });
        if !name.starts_with("mini") {
            self.page.set_prop(name, value);
        }
    }

    fn command(&mut self, name: &str, args: &Value) {
        self.page.command(name, args);
    }
}

impl Drop for MiniWebView {
    fn drop(&mut self) {
        if close(Some(&Rc::downgrade(&self.page.0))) {
            crate::component::park(&self.page.0);
        }
    }
}
