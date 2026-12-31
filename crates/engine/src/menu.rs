// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::RefCell;
use std::ptr::NonNull;
use std::sync::Arc;

use block2::RcBlock;
use objc2::ffi;
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, Bool, Imp, NSObjectProtocol, Sel};
use objc2::{AnyThread, ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSColor, NSControlStateValueOn, NSEvent, NSEventMask, NSEventModifierFlags, NSEventType, NSFloatingWindowLevel, NSImage,
    NSImageSymbolConfiguration, NSMenu, NSMenuItem, NSView,
};
use objc2_foundation::{NSArray, NSData, NSObject, NSPoint, NSRect, NSSize, NSString, NSUserDefaults};

use crate::Host;
pub use crate::menu_item::Item;

type Chosen = RefCell<Option<Box<dyn FnOnce(isize)>>>;

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "TarnMenuTarget"]
    #[ivars = Chosen]
    struct Target;

    unsafe impl NSObjectProtocol for Target {}

    impl Target {
        #[unsafe(method(choose:))]
        fn choose(&self, item: &NSMenuItem) {
            if let Some(chosen) = self.ivars().borrow_mut().take() {
                chosen(item.tag());
            }
        }
    }
);

/// macOS 27.0 leaves an empty view in the menu bar and asks it for its `menuItem` once the pointer
/// is over the bar, which ends the app. Every view answers "none" instead.
pub fn keep_menu_bar_from_crashing() {
    extern "C-unwind" fn none(_: &AnyObject, _: Sel) -> *mut AnyObject {
        std::ptr::null_mut()
    }
    // SAFETY: `none` has the signature `@@:` states, and a class that defines `menuItem` itself
    // keeps its own.
    unsafe {
        let none = std::mem::transmute::<extern "C-unwind" fn(&AnyObject, Sel) -> *mut AnyObject, Imp>(none);
        ffi::class_addMethod(std::ptr::from_ref(NSView::class()).cast_mut(), sel!(menuItem), none, c"@@:".as_ptr());
    }
}

/// Pops up `items` as a native menu in `host` at `at` (points from the top left, such as a
/// button's lower left corner) or else at the mouse location, and calls `chosen` with the value
/// of the entry the user picks. AppKit runs a modal tracking loop inside this call, so the caller
/// must not hold UI state borrowed across it.
pub fn show<T: 'static>(host: &Host, items: Vec<Item<T>>, at: Option<(f64, f64)>, chosen: impl FnOnce(T) + 'static) {
    show_at(host, items, at, false, chosen);
}

/// `show`, with the menu's bottom at `at` when `above`, for a button near the window's lower edge.
pub fn show_at<T: 'static>(host: &Host, items: Vec<Item<T>>, at: Option<(f64, f64)>, above: bool, chosen: impl FnOnce(T) + 'static) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let mut values = Vec::new();
    let target = Target::alloc(mtm).set_ivars(RefCell::new(None));
    // SAFETY: NSObject's designated initializer on a freshly allocated instance.
    let target: Retained<Target> = unsafe { msg_send![super(target), init] };
    let menu = build(mtm, &target, items, &mut values);
    *target.ivars().borrow_mut() = Some(Box::new(move |tag| {
        if let Some(value) = usize::try_from(tag).ok().and_then(|ix| values.into_iter().nth(ix)) {
            chosen(value);
        }
    }));
    let Some(window) = host.view.window() else { return };
    // GPUI puts its PopUp windows on the pop-up menu level, where they would cover this menu.
    let lowered: Vec<_> = NSApplication::sharedApplication(mtm)
        .windows()
        .into_iter()
        .filter(|w| w.level() > NSFloatingWindowLevel)
        .map(|w| {
            let level = w.level();
            w.setLevel(NSFloatingWindowLevel);
            (w, level)
        })
        .collect();
    let location = match at {
        Some((x, y)) => {
            let y = if above { y - menu.size().height } else { y };
            NSPoint::new(x, if host.view.isFlipped() { y } else { host.view.bounds().size.height - y })
        }
        None => host.view.convertPoint_fromView(window.mouseLocationOutsideOfEventStream(), None),
    };
    menu.popUpMenuPositioningItem_atLocation_inView(None, location, Some(&host.view));
    for (w, level) in lowered {
        w.setLevel(level);
    }
}

pub enum Image {
    Png(Arc<[u8]>),
    Template(Vec<u8>),
    Symbol(&'static str),
    Dot(u32),
}

/// What GPUI's menu items cannot carry: an image and a check mark.
pub struct Mark {
    pub title: String,
    pub image: Option<Image>,
    pub checked: bool,
}

/// Decorates entries of the app menu named `menu`. Marks are matched in order, depth first, to
/// the entries with their titles, so they must be listed in the order the menu shows them.
pub fn decorate(menu: &str, marks: &[Mark]) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let Some(top) = NSApplication::sharedApplication(mtm).mainMenu().and_then(|m| m.itemWithTitle(&NSString::from_str(menu))) else {
        return;
    };
    if let Some(submenu) = top.submenu() {
        mark_items(&submenu, &mut marks.iter().peekable());
    }
}

pub fn bring_all_to_front() {
    if let Some(mtm) = MainThreadMarker::new() {
        NSApplication::sharedApplication(mtm).arrangeInFront(None);
    }
}

/// Lists the app's open windows in the Window menu again; replacing the menu bar drops them.
pub fn list_windows() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let app = NSApplication::sharedApplication(mtm);
    for window in app.windows().into_iter().filter(|w| w.isVisible() && w.canBecomeMainWindow() && !w.isExcludedFromWindowsMenu()) {
        app.addWindowsItem_title_filename(&window, &window.title(), false);
    }
}

fn mark_items(menu: &NSMenu, marks: &mut std::iter::Peekable<std::slice::Iter<Mark>>) {
    for item in menu.itemArray() {
        if let Some(mark) = marks.next_if(|m| item.title().to_string() == m.title) {
            if mark.checked {
                item.setState(NSControlStateValueOn);
            }
            set_image(&item, mark.image.as_ref());
        }
        if let Some(submenu) = item.submenu() {
            mark_items(&submenu, marks);
        }
    }
}

fn set_image(item: &NSMenuItem, image: Option<&Image>) {
    item.setImage(image.and_then(self::image).as_deref());
    if item.respondsToSelector(sel!(setPreferredImageVisibility:)) {
        // SAFETY: macOS 27's `preferredImageVisibility` takes an NSInteger; 1 is
        // `NSMenuItemImageVisibilityVisible`, without which AppKit hides most item images.
        unsafe {
            let _: () = msg_send![item, setPreferredImageVisibility: 1isize];
        }
    }
}

fn image(image: &Image) -> Option<Retained<NSImage>> {
    let symbol = |name| NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str(name), None);
    let (image, side) = match image {
        // Decoded as its menu opens: a menu bar can list a thousand sites.
        Image::Png(bytes) => {
            let bytes = bytes.clone();
            let draw = RcBlock::new(move |at: NSRect| {
                let icon = NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(&bytes));
                Bool::new(icon.map(|icon| icon.drawInRect(at)).is_some())
            });
            (NSImage::imageWithSize_flipped_drawingHandler(NSSize::new(16., 16.), false, &draw), 16.)
        }
        Image::Template(bytes) => {
            let glyph = NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(bytes))?;
            glyph.setTemplate(true);
            (glyph, 16.)
        }
        Image::Symbol(name) => (symbol(name)?, 16.),
        Image::Dot(rgb) => {
            let channel = |shift: u32| f64::from((rgb >> shift) & 0xff) / 255.;
            let color = NSColor::colorWithSRGBRed_green_blue_alpha(channel(16), channel(8), channel(0), 1.);
            let config = NSImageSymbolConfiguration::configurationWithPaletteColors(&NSArray::from_retained_slice(&[color]));
            (symbol("circle.fill")?.imageWithSymbolConfiguration(&config)?, 10.)
        }
    };
    image.setSize(NSSize::new(side, side));
    Some(image)
}

/// Keeps AppKit from saving window state and snapshots in `~/Library/Saved Application State`,
/// which could hold a private window; Tarn restores its windows itself. Call before the app runs.
pub fn disable_saved_application_state() {
    let defaults = NSUserDefaults::standardUserDefaults();
    defaults.setBool_forKey(true, &NSString::from_str("ApplePersistenceIgnoreState"));
    defaults.setBool_forKey(false, &NSString::from_str("NSQuitAlwaysKeepsWindows"));
}

/// Whether "Natural scrolling" is on in System Settings, which is the default.
pub fn natural_scrolling() -> bool {
    let defaults = NSUserDefaults::standardUserDefaults();
    let key = NSString::from_str("com.apple.swipescrolldirection");
    defaults.objectForKey(&key).is_none() || defaults.boolForKey(&key)
}

/// Shows `icns` as the app's icon in the Dock and the app switcher while Tarn runs, or the
/// bundle's own icon for `None`.
pub fn set_app_icon(icns: Option<&'static [u8]>) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let image = icns.and_then(|bytes| NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(bytes)));
    // SAFETY: AppKit documents nil as restoring the app's default icon.
    unsafe { NSApplication::sharedApplication(mtm).setApplicationIconImage(image.as_deref()) };
}

fn build<T>(mtm: MainThreadMarker, target: &Retained<Target>, items: Vec<Item<T>>, values: &mut Vec<T>) -> Retained<NSMenu> {
    let menu = NSMenu::new(mtm);
    menu.setAutoenablesItems(false);
    for item in items {
        let entry = match item {
            Item::Separator => NSMenuItem::separatorItem(mtm),
            Item::Submenu(title, children) => {
                let entry = NSMenuItem::new(mtm);
                entry.setTitle(&NSString::from_str(&title));
                entry.setSubmenu(Some(&build(mtm, target, children, values)));
                entry
            }
            Item::Action { title, key, checked, enabled, value, image } => {
                let (equivalent, modifiers) = key_equivalent(&key);
                // SAFETY: `choose:` is implemented by `Target` with the `(id)sender` signature
                // AppKit sends. Menu items hold their target weakly; the represented object
                // keeps it alive for as long as AppKit holds the item, even past this call.
                let entry = unsafe {
                    let entry = NSMenuItem::initWithTitle_action_keyEquivalent(
                        NSMenuItem::alloc(mtm),
                        &NSString::from_str(&title),
                        Some(sel!(choose:)),
                        &NSString::from_str(&equivalent),
                    );
                    entry.setTarget(Some(target));
                    entry.setRepresentedObject(Some(target));
                    entry
                };
                entry.setKeyEquivalentModifierMask(modifiers);
                entry.setTag(values.len() as isize);
                entry.setEnabled(enabled);
                if checked {
                    entry.setState(NSControlStateValueOn);
                }
                if image.is_some() {
                    set_image(&entry, image.as_ref());
                }
                values.push(value);
                entry
            }
        };
        menu.addItem(&entry);
    }
    menu
}

/// A GPUI keystroke as an NSMenu key equivalent; named keys become AppKit's function-key
/// characters, and a key AppKit has no character for gets none.
fn key_equivalent(shortcut: &str) -> (String, NSEventModifierFlags) {
    let (mods, key) = match shortcut.strip_suffix("--") {
        Some(mods) => (mods, "-"),
        None => shortcut.rsplit_once('-').unwrap_or(("", shortcut)),
    };
    let parts: Vec<&str> = mods.split('-').collect();
    let key = match key {
        k if k.chars().count() == 1 => k.to_owned(),
        "space" => " ".to_owned(),
        "enter" => "\r".to_owned(),
        "tab" => "\t".to_owned(),
        "backspace" => "\u{8}".to_owned(),
        "escape" => "\u{1b}".to_owned(),
        "up" => "\u{f700}".to_owned(),
        "down" => "\u{f701}".to_owned(),
        "left" => "\u{f702}".to_owned(),
        "right" => "\u{f703}".to_owned(),
        "delete" => "\u{f728}".to_owned(),
        "home" => "\u{f729}".to_owned(),
        "end" => "\u{f72b}".to_owned(),
        "pageup" => "\u{f72c}".to_owned(),
        "pagedown" => "\u{f72d}".to_owned(),
        k => match k.strip_prefix('f').and_then(|n| n.parse::<u32>().ok()).filter(|n| (1..=20).contains(n)) {
            Some(n) => char::from_u32(0xf703 + n).map(String::from).unwrap_or_default(),
            None => String::new(),
        },
    };
    let modifiers = parts.into_iter().fold(NSEventModifierFlags::empty(), |flags, part| {
        flags
            | match part {
                "cmd" => NSEventModifierFlags::Command,
                "shift" => NSEventModifierFlags::Shift,
                "alt" => NSEventModifierFlags::Option,
                "ctrl" => NSEventModifierFlags::Control,
                _ => NSEventModifierFlags::empty(),
            }
    });
    (key, modifiers)
}

/// Removes the event monitor when dropped.
pub struct EventMonitor(Retained<AnyObject>);

impl EventMonitor {
    /// Shows `seen` each of the app's own events of `mask`, which go on unchanged.
    pub(crate) fn watching(mask: NSEventMask, seen: impl Fn(&NSEvent) + 'static) -> Option<Self> {
        let handler = RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
            // SAFETY: AppKit passes a valid event for the duration of the handler.
            seen(unsafe { event.as_ref() });
            event.as_ptr()
        });
        // SAFETY: as in `on_navigation_buttons`; the handler passes every event on unchanged.
        unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &handler) }.map(EventMonitor)
    }
}

impl Drop for EventMonitor {
    fn drop(&mut self) {
        // SAFETY: the object was returned by `addLocalMonitorForEventsMatchingMask:handler:`.
        unsafe { NSEvent::removeMonitor(&self.0) };
    }
}

/// Calls `used` when the user clicks in `page` or types into it. A key with ⌘ is the shell's.
pub(crate) fn on_page_use(page: &NSView, mask: NSEventMask, used: impl Fn() + 'static) -> Option<EventMonitor> {
    let page = Weak::new(page);
    let handler = RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
        // SAFETY: AppKit passes a valid event for the duration of the handler.
        let e = unsafe { event.as_ref() };
        if let Some(page) = page.load()
            && let Some(window) = page.window().filter(|w| w.windowNumber() == e.windowNumber())
        {
            let target = if e.r#type() == NSEventType::KeyDown {
                let typed = !e.modifierFlags().contains(NSEventModifierFlags::Command);
                window.firstResponder().filter(|_| typed).and_then(|r| r.downcast::<NSView>().ok())
            } else {
                window.contentView().and_then(|v| v.hitTest(e.locationInWindow()))
            };
            if target.is_some_and(|t| t.isDescendantOf(&page)) {
                used();
            }
        }
        event.as_ptr()
    });
    // SAFETY: as in `Host::on_navigation_buttons`.
    let monitor = unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &handler) }?;
    Some(EventMonitor(monitor))
}

/// Whether an entry of `menu` that `reserved` names, or Quit, has the keys of `event`.
fn has_keys(menu: &NSMenu, event: &NSEvent, reserved: &impl Fn(&str) -> bool) -> bool {
    let chord = NSEventModifierFlags::Command | NSEventModifierFlags::Control | NSEventModifierFlags::Option | NSEventModifierFlags::Shift;
    let held = event.modifierFlags() & chord;
    // As the layout types it with ⌘, and by itself: ⌘⇧= is "+" and "=".
    let typed = [event.characters(), event.charactersIgnoringModifiers(), event.charactersByApplyingModifiers(NSEventModifierFlags::empty())];
    let typed = typed.map(|c| c.map(|c| c.to_string().to_lowercase()).unwrap_or_default());
    (0..menu.numberOfItems()).filter_map(|i| menu.itemAtIndex(i)).any(|item| match item.submenu() {
        Some(menu) => has_keys(&menu, event, reserved),
        None => {
            let key = item.keyEquivalent().to_string().to_lowercase();
            !key.is_empty()
                && item.keyEquivalentModifierMask() & chord == held
                && typed.contains(&key)
                && (item.action() == Some(sel!(terminate:)) || reserved(&item.title().to_string()))
        }
    })
}

/// Gives Quit, the menu entries `reserved` names, and ⌘ or ⌃ with a digit, their key presses before the
/// page that has the keyboard, which could otherwise keep them. `has_keyboard` says whether the
/// focused view is in a page. Every other key press, and each while an input method composes, goes
/// to the page first.
pub fn shortcuts_before(has_keyboard: impl Fn(&NSView) -> bool + 'static, reserved: impl Fn(&str) -> bool + 'static) -> Option<EventMonitor> {
    let handler = RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
        // SAFETY: AppKit passes a valid event for the duration of the handler.
        let e = unsafe { event.as_ref() };
        let (command, control) = (NSEventModifierFlags::Command, NSEventModifierFlags::Control);
        let held = e.modifierFlags() & (command | control | NSEventModifierFlags::Option | NSEventModifierFlags::Shift);
        let Some(mtm) = MainThreadMarker::new().filter(|_| held.intersects(command | control)) else { return event.as_ptr() };
        let window = e.window(mtm);
        let focused = window.as_ref().and_then(|w| w.firstResponder()).and_then(|r| r.downcast::<NSView>().ok());
        if !focused.is_some_and(|view| has_keyboard(&view) && !crate::page_view::composing(&view)) {
            return event.as_ptr();
        }
        let digit = e.charactersIgnoringModifiers().is_some_and(|c| matches!(c.to_string().as_bytes(), [b'1'..=b'9']));
        if digit && (held == command || held == control) {
            if let Some(view) = window.and_then(|w| w.contentView()) {
                view.keyDown(e);
            }
            return std::ptr::null_mut();
        }
        let menu = NSApplication::sharedApplication(mtm).mainMenu();
        if menu.is_some_and(|menu| has_keys(&menu, e, &reserved) && menu.performKeyEquivalent(e)) { std::ptr::null_mut() } else { event.as_ptr() }
    });
    // SAFETY: as in `Host::on_navigation_buttons`.
    unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown, &handler) }.map(EventMonitor)
}

/// The character and flags the built-in keyboard sends for a caret or delete key, by key code.
fn caret_key(key_code: u16) -> Option<(char, NSEventModifierFlags)> {
    let arrow = NSEventModifierFlags::Function | NSEventModifierFlags::NumericPad;
    Some(match key_code {
        123 => ('\u{f702}', arrow),
        124 => ('\u{f703}', arrow),
        125 => ('\u{f701}', arrow),
        126 => ('\u{f700}', arrow),
        115 => ('\u{f729}', NSEventModifierFlags::Function),
        119 => ('\u{f72b}', NSEventModifierFlags::Function),
        116 => ('\u{f72c}', NSEventModifierFlags::Function),
        121 => ('\u{f72d}', NSEventModifierFlags::Function),
        117 => ('\u{f728}', NSEventModifierFlags::Function),
        _ => return None,
    })
}

/// A caret key press from Universal Control or some keyboards can carry the layout's control
/// character in its underlying event although the event shows the standard one; the text input
/// system types that character into the focused web view. Rebuilding the event from what it shows
/// drops it. Installed once for the app.
pub(crate) fn keep_caret_keys_standard() {
    thread_local! {
        static MONITOR: std::cell::OnceCell<Option<EventMonitor>> = const { std::cell::OnceCell::new() };
    }
    MONITOR.with(|m| {
        m.get_or_init(|| {
            let handler = RcBlock::new(standard_caret_event);
            // SAFETY: as in `on_navigation_buttons`.
            unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown | NSEventMask::KeyUp, &handler) }.map(EventMonitor)
        });
    });
}

/// The event the monitor passes on for `event`. WebKit sends a key press the page left unhandled
/// through the app again and knows it by identity, so an event rebuilt here passes unchanged;
/// rebuilding it again would hand the page the same key press over and over.
fn standard_caret_event(event: NonNull<NSEvent>) -> *mut NSEvent {
    thread_local! {
        static REBUILT: RefCell<Vec<objc2::rc::Weak<NSEvent>>> = const { RefCell::new(Vec::new()) };
    }
    // SAFETY: AppKit passes a valid event for the duration of the handler.
    let e = unsafe { event.as_ref() };
    let Some((character, standard)) = caret_key(e.keyCode()) else { return event.as_ptr() };
    REBUILT.with_borrow_mut(|rebuilt| {
        rebuilt.retain(|r| r.load().is_some());
        if rebuilt.iter().any(|r| r.load().is_some_and(|r| std::ptr::eq(Retained::as_ptr(&r), event.as_ptr()))) {
            return event.as_ptr();
        }
        let text = NSString::from_str(&character.to_string());
        let replaced = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
            e.r#type(),
            e.locationInWindow(),
            e.modifierFlags() | standard,
            e.timestamp(),
            e.windowNumber(),
            None,
            &text,
            &text,
            e.isARepeat(),
            e.keyCode(),
        );
        replaced.map_or(event.as_ptr(), |r| {
            rebuilt.push(objc2::rc::Weak::from_retained(&r));
            Retained::autorelease_ptr(r)
        })
    })
}

impl Host {
    /// Calls `navigate(true)` for the mouse's back button and `navigate(false)` for forward,
    /// anywhere in the host's window including over web views, which ignore those buttons.
    pub fn on_navigation_buttons(&self, navigate: impl Fn(bool) + 'static) -> Option<EventMonitor> {
        let window = self.view.window()?.windowNumber();
        let handler = RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
            // SAFETY: AppKit passes a valid event for the duration of the handler.
            let e = unsafe { event.as_ref() };
            let back = match e.buttonNumber() {
                3 => true,
                4 => false,
                _ => return event.as_ptr(),
            };
            if e.windowNumber() != window {
                return event.as_ptr();
            }
            navigate(back);
            std::ptr::null_mut()
        });
        // SAFETY: main-thread registration; AppKit copies the block and calls it on the main
        // thread with a valid event, and the monitor is removed when the returned guard drops.
        let monitor = unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::OtherMouseDown, &handler) }?;
        Some(EventMonitor(monitor))
    }

    /// Calls `moved(x, y, pressed)` for each pointer move the app sees, with the pointer in the
    /// host's top-left coordinates, over web views and the app's other windows too; `pressed`
    /// while any mouse button is down. Events name the window they started in, so the position is
    /// read from the screen instead.
    pub fn on_mouse_moved(&self, moved: impl Fn(f64, f64, bool) + 'static) -> Option<EventMonitor> {
        let host = self.view.clone();
        let handler = RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
            if let Some(window) = host.window() {
                let p = host.convertPoint_fromView(window.convertPointFromScreen(NSEvent::mouseLocation()), None);
                let y = if host.isFlipped() { p.y } else { host.bounds().size.height - p.y };
                moved(p.x, y, NSEvent::pressedMouseButtons() != 0);
            }
            event.as_ptr()
        });
        let mask = NSEventMask::MouseMoved | NSEventMask::LeftMouseDragged | NSEventMask::RightMouseDragged | NSEventMask::OtherMouseDragged;
        // SAFETY: as in `on_navigation_buttons`.
        let monitor = unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &handler) }?;
        Some(EventMonitor(monitor))
    }

    /// Calls `clicked` when a mouse button goes down over a web view in the host's window,
    /// which takes the click natively, so the shell never sees it.
    pub fn on_page_mouse_down(&self, clicked: impl Fn() + 'static) -> Option<EventMonitor> {
        let host = self.view.clone();
        let window = host.window()?.windowNumber();
        let handler = RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
            // SAFETY: AppKit passes a valid event for the duration of the handler.
            let e = unsafe { event.as_ref() };
            if e.windowNumber() != window {
                return event.as_ptr();
            }
            // SAFETY: the handler runs on the main thread, and the superview is returned retained.
            if let Some(frame) = unsafe { host.superview() } {
                let point = frame.convertPoint_fromView(e.locationInWindow(), None);
                if host.hitTest(point).is_some_and(|hit| !std::ptr::eq(Retained::as_ptr(&hit), Retained::as_ptr(&host))) {
                    clicked();
                }
            }
            event.as_ptr()
        });
        let mask = NSEventMask::LeftMouseDown | NSEventMask::RightMouseDown;
        // SAFETY: as in `on_navigation_buttons`.
        let monitor = unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &handler) }?;
        Some(EventMonitor(monitor))
    }

    /// Calls `pinched(None)` when a trackpad pinch starts over a page in the host's window, a
    /// WebKit view or Chromium's child window, and `pinched(Some(scale))` when it ends, `scale`
    /// being the fingers' last spread over their first. The page still gets every event.
    pub fn on_page_pinch(&self, pinched: impl Fn(Option<f64>) + 'static) -> Option<EventMonitor> {
        use objc2_app_kit::NSEventPhase;
        let host = self.view.clone();
        let window = host.window()?.windowNumber();
        let scale = std::cell::Cell::new(None::<f64>);
        let handler = RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
            // SAFETY: AppKit passes a valid event for the duration of the handler.
            let e = unsafe { event.as_ref() };
            let phase = e.phase();
            if phase == NSEventPhase::Began {
                let in_child = MainThreadMarker::new().and_then(|mtm| e.window(mtm)).and_then(|w| w.parentWindow()).is_some_and(|p| p.windowNumber() == window);
                // SAFETY: the handler runs on the main thread, and the superview is returned retained.
                let over_page = in_child
                    || (e.windowNumber() == window
                        && unsafe { host.superview() }.is_some_and(|frame| {
                            let point = frame.convertPoint_fromView(e.locationInWindow(), None);
                            host.hitTest(point).is_some_and(|hit| !std::ptr::eq(Retained::as_ptr(&hit), Retained::as_ptr(&host)))
                        }));
                scale.set(over_page.then_some(1.));
                if over_page {
                    pinched(None);
                }
            }
            if let Some(s) = scale.get() {
                scale.set(Some(s * (1. + e.magnification())));
            }
            if phase == NSEventPhase::Ended {
                if let Some(s) = scale.take() {
                    pinched(Some(s));
                }
            } else if phase == NSEventPhase::Cancelled {
                scale.set(None);
            }
            event.as_ptr()
        });
        // SAFETY: as in `on_navigation_buttons`.
        let monitor = unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::Magnify, &handler) }?;
        Some(EventMonitor(monitor))
    }

    /// Calls `pressed` for Esc in the host's window, also while a web view has keyboard focus,
    /// and keeps the key from the page.
    pub fn on_escape(&self, pressed: impl Fn() + 'static) -> Option<EventMonitor> {
        const ESCAPE: u16 = 53;
        let window = self.view.window()?.windowNumber();
        let handler = RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
            // SAFETY: AppKit passes a valid event for the duration of the handler.
            let e = unsafe { event.as_ref() };
            if e.windowNumber() != window || e.keyCode() != ESCAPE {
                return event.as_ptr();
            }
            pressed();
            std::ptr::null_mut()
        });
        // SAFETY: as in `on_navigation_buttons`.
        let monitor = unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown, &handler) }?;
        Some(EventMonitor(monitor))
    }

    /// Where the pointer is in the host's window (points, origin top-left).
    pub fn pointer(&self) -> Option<(f64, f64)> {
        let window = self.view.window()?;
        let at = window.mouseLocationOutsideOfEventStream();
        Some((at.x, window.contentView()?.bounds().size.height - at.y))
    }

    /// Calls `clicked(x, y)` for each left mouse-down in the host's window, in this view's
    /// coordinates (points, origin top-left); the click still reaches its target.
    pub fn on_mouse_down(&self, clicked: impl Fn(f64, f64) + 'static) -> Option<EventMonitor> {
        let window = self.view.window()?.windowNumber();
        let view = self.view.clone();
        let handler = RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
            // SAFETY: AppKit passes a valid event for the duration of the handler.
            let e = unsafe { event.as_ref() };
            if e.windowNumber() == window {
                let p = view.convertPoint_fromView(e.locationInWindow(), None);
                clicked(p.x, if view.isFlipped() { p.y } else { view.bounds().size.height - p.y });
            }
            event.as_ptr()
        });
        // SAFETY: as in `on_navigation_buttons`; the handler passes every event on unchanged.
        let monitor = unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::LeftMouseDown, &handler) }?;
        Some(EventMonitor(monitor))
    }
}

#[test]
fn key_equivalents_parse() {
    assert_eq!(key_equivalent("cmd-shift-t"), ("t".to_owned(), NSEventModifierFlags::Command | NSEventModifierFlags::Shift));
    assert_eq!(key_equivalent(""), (String::new(), NSEventModifierFlags::empty()));
    assert_eq!(key_equivalent("cmd--"), ("-".to_owned(), NSEventModifierFlags::Command));
    assert_eq!(key_equivalent("cmd-up").0, "\u{f700}");
    assert_eq!(key_equivalent("cmd-f5").0, "\u{f708}");
    assert_eq!(key_equivalent("cmd-tab").0, "\t");
    assert_eq!(key_equivalent("cmd-volumeup").0, "");
}

#[test]
fn caret_keys_get_the_built_in_keyboards_character_and_flags() {
    let arrow = NSEventModifierFlags::Function | NSEventModifierFlags::NumericPad;
    assert_eq!(caret_key(123), Some(('\u{f702}', arrow)));
    assert_eq!(caret_key(124), Some(('\u{f703}', arrow)));
    assert_eq!(caret_key(115), Some(('\u{f729}', NSEventModifierFlags::Function)), "Home is not on the numeric pad");
    assert_eq!(caret_key(117), Some(('\u{f728}', NSEventModifierFlags::Function)));
    assert_eq!(caret_key(0), None, "a letter key keeps its event");
}

#[test]
fn a_rebuilt_caret_key_passes_through_unchanged_when_resent() {
    objc2::rc::autoreleasepool(|_| {
        let text = NSString::from_str("\u{f703}");
        let original =
            NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
                objc2_app_kit::NSEventType::KeyDown,
                NSPoint::new(0., 0.),
                NSEventModifierFlags::empty(),
                0.,
                0,
                None,
                &text,
                &text,
                false,
                124,
            )
            .expect("key event");
        let rebuilt = standard_caret_event(NonNull::from(&*original));
        assert_ne!(rebuilt, Retained::as_ptr(&original).cast_mut(), "a caret key from the keyboard is rebuilt");
        let resent = standard_caret_event(NonNull::new(rebuilt).expect("rebuilt event"));
        assert_eq!(resent, rebuilt, "WebKit resends an unhandled key by identity; rebuilding it again would send it to the page again");
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn any_view_can_be_asked_for_its_menu_item() {
        keep_menu_bar_from_crashing();
        assert!(NSView::class().instance_method(sel!(menuItem)).is_some());
    }

    #[test]
    fn a_site_icon_is_drawn_when_its_entry_shows() {
        let png = crate::favicon::png_from_premultiplied(1, 1, vec![255, 0, 0, 255]).unwrap();
        let shown = image(&Image::Png(png.into())).unwrap().TIFFRepresentation().unwrap();
        let pixel = objc2_app_kit::NSBitmapImageRep::imageRepWithData(&shown).unwrap().colorAtX_y(8, 8).unwrap();
        assert!(pixel.redComponent() > 0.9 && pixel.blueComponent() < 0.2 && pixel.alphaComponent() > 0.9, "{pixel:?}");
    }
}
