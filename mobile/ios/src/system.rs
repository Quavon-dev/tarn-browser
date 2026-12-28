// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::RefCell;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use block2::RcBlock;
use browser_core::settings::Pressure;
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyClass, AnyObject, Bool};
use objc2::{MainThreadMarker, msg_send};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{NSArray, NSError, NSString, NSURL};

#[link(name = "AVFoundation", kind = "framework")]
unsafe extern "C" {}

#[link(name = "LocalAuthentication", kind = "framework")]
unsafe extern "C" {}

const BOUNDARY_IMMEDIATE: isize = 0;
const DEVICE_OWNER_AUTHENTICATION: isize = 2;
const OWNER_ASKING: u8 = 0;
const OWNER_CONFIRMED: u8 = 1;
const OWNER_REFUSED: u8 = 2;

/// The number of the last owner check and its state: one check runs at a time, and an answer
/// reaches only the check with its number.
static OWNER: Mutex<(u64, u8)> = Mutex::new((0, OWNER_REFUSED));

fn owner() -> std::sync::MutexGuard<'static, (u64, u8)> {
    OWNER.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

thread_local! {
    static SYNTHESIZER: RefCell<Option<Retained<AnyObject>>> = const { RefCell::new(None) };
}

pub(crate) fn top_controller() -> Option<Retained<AnyObject>> {
    let app_class = AnyClass::get(c"UIApplication")?;
    // SAFETY: main thread (checked by the callers); UIApplication's shared instance and its key window's
    // controllers are plain UIKit getters that return retained objects or nil.
    unsafe {
        let app: Option<Retained<AnyObject>> = msg_send![app_class, sharedApplication];
        let window: Option<Retained<AnyObject>> = msg_send![&*app?, keyWindow];
        let mut controller: Retained<AnyObject> = msg_send![&*window?, rootViewController];
        loop {
            let presented: Option<Retained<AnyObject>> = msg_send![&*controller, presentedViewController];
            match presented {
                Some(next) => controller = next,
                None => return Some(controller),
            }
        }
    }
}

pub fn share(url: &str) -> bool {
    if MainThreadMarker::new().is_none() {
        return false;
    }
    let (Some(link), Some(class), Some(controller)) =
        (NSURL::URLWithString(&NSString::from_str(url)), AnyClass::get(c"UIActivityViewController"), top_controller())
    else {
        return false;
    };
    let item: &AnyObject = &link;
    let items = NSArray::from_slice(&[item]);
    // SAFETY: main thread (marker); UIActivityViewController takes an array of activity items and no
    // custom activities; on iPad its popover is anchored to the presenting view before presenting.
    unsafe {
        let alloc: Allocated<AnyObject> = msg_send![class, alloc];
        let sheet: Retained<AnyObject> = msg_send![alloc, initWithActivityItems: &*items, applicationActivities: std::ptr::null::<AnyObject>()];
        let popover: Option<Retained<AnyObject>> = msg_send![&*sheet, popoverPresentationController];
        let view: Option<Retained<AnyObject>> = msg_send![&*controller, view];
        if let (Some(popover), Some(view)) = (popover, view) {
            let bounds: CGRect = msg_send![&*view, bounds];
            let anchor = CGRect { origin: CGPoint { x: bounds.size.width / 2., y: bounds.size.height - 60. }, size: CGSize { width: 1., height: 1. } };
            let _: () = msg_send![&*popover, setSourceView: &*view];
            let _: () = msg_send![&*popover, setSourceRect: anchor];
        }
        let _: () = msg_send![&*controller, presentViewController: &*sheet, animated: true, completion: std::ptr::null::<AnyObject>()];
    }
    true
}

pub fn speak(text: &str) -> bool {
    let (Some(_), Some(synthesizer), Some(utterance)) = (MainThreadMarker::new(), AnyClass::get(c"AVSpeechSynthesizer"), AnyClass::get(c"AVSpeechUtterance"))
    else {
        return false;
    };
    SYNTHESIZER.with(|s| {
        let mut s = s.borrow_mut();
        // SAFETY: main thread (marker); AVSpeechSynthesizer speaks on the device with the system voice,
        // and the utterance is a fresh object made from an owned string.
        unsafe {
            if s.is_none() {
                let made: Option<Retained<AnyObject>> = msg_send![synthesizer, new];
                *s = made;
            }
            let Some(speaker) = s.as_ref() else { return false };
            let _: bool = msg_send![&**speaker, stopSpeakingAtBoundary: BOUNDARY_IMMEDIATE];
            let spoken: Option<Retained<AnyObject>> = msg_send![utterance, speechUtteranceWithString: &*NSString::from_str(text)];
            let Some(spoken) = spoken else { return false };
            let _: () = msg_send![&**speaker, speakUtterance: &*spoken];
            true
        }
    })
}

pub fn speech_started() -> Option<bool> {
    Some(true)
}

pub fn stop_speaking() {
    let _ = SYNTHESIZER.try_with(|s| {
        if let Some(speaker) = s.borrow().as_ref() {
            // SAFETY: the synthesizer was made on this (main) thread and lives in its thread-local.
            let _: bool = unsafe { msg_send![&**speaker, stopSpeakingAtBoundary: BOUNDARY_IMMEDIATE] };
        }
    });
}

pub fn pause_speaking() {
    let _ = SYNTHESIZER.try_with(|s| {
        if let Some(speaker) = s.borrow().as_ref() {
            // SAFETY: the synthesizer was made on this (main) thread and lives in its thread-local.
            let _: bool = unsafe { msg_send![&**speaker, pauseSpeakingAtBoundary: BOUNDARY_IMMEDIATE] };
        }
    });
}

pub fn resume_speaking() {
    let _ = SYNTHESIZER.try_with(|s| {
        if let Some(speaker) = s.borrow().as_ref() {
            // SAFETY: the synthesizer was made on this (main) thread and lives in its thread-local.
            let _: bool = unsafe { msg_send![&**speaker, continueSpeaking] };
        }
    });
}

/// Asks the device's owner with Face ID, Touch ID or the passcode; the check's number for
/// `owner_answer`, or 0 when it could not start.
pub fn confirm_owner(reason: &str) -> u64 {
    let (Some(_), Some(class)) = (MainThreadMarker::new(), AnyClass::get(c"LAContext")) else { return 0 };
    let request = {
        let mut state = owner();
        if state.1 == OWNER_ASKING {
            return 0;
        }
        *state = (state.0 + 1, OWNER_ASKING);
        state.0
    };
    // SAFETY: main thread (marker); a fresh LAContext evaluates the device-owner policy and calls
    // the reply once, on a queue of its own; the block holds the context until then.
    unsafe {
        let context: Option<Retained<AnyObject>> = msg_send![class, new];
        let Some(context) = context else {
            owner().1 = OWNER_REFUSED;
            return 0;
        };
        let held = context.clone();
        let reply = RcBlock::new(move |ok: Bool, _: *mut NSError| {
            let _ = &held;
            let mut state = owner();
            if *state == (request, OWNER_ASKING) {
                state.1 = if ok.as_bool() { OWNER_CONFIRMED } else { OWNER_REFUSED };
            }
        });
        let _: () = msg_send![&*context, evaluatePolicy: DEVICE_OWNER_AUTHENTICATION, localizedReason: &*NSString::from_str(reason), reply: &*reply];
    }
    request
}

/// `None` while check `request` runs; a newer check refuses it.
pub fn owner_answer(request: u64) -> Option<bool> {
    match *owner() {
        (number, _) if number != request => Some(false),
        (_, OWNER_ASKING) => None,
        (_, state) => Some(state == OWNER_CONFIRMED),
    }
}

static MEMORY_WARNED: AtomicBool = AtomicBool::new(false);

fn watch_memory_warnings() {
    static WATCHING: std::sync::Once = std::sync::Once::new();
    WATCHING.call_once(|| {
        let Some(class) = AnyClass::get(c"NSNotificationCenter") else { return };
        let warned = RcBlock::new(|_: *mut AnyObject| MEMORY_WARNED.store(true, Ordering::Relaxed));
        // SAFETY: the default center is a plain getter; the observer block is copied by the center, which keeps
        // it and its token for the life of the process, and it only sets an atomic flag, on whichever thread posts.
        unsafe {
            let center: Option<Retained<AnyObject>> = msg_send![class, defaultCenter];
            let Some(center) = center else { return };
            let _: Option<Retained<AnyObject>> = msg_send![
                &*center,
                addObserverForName: &*NSString::from_str("UIApplicationDidReceiveMemoryWarningNotification"),
                object: std::ptr::null::<AnyObject>(),
                queue: std::ptr::null::<AnyObject>(),
                usingBlock: &*warned
            ];
        }
    });
}

/// The system's memory warning since the last call, which iOS gives at one level (`Critical`), and whether Low
/// Power Mode is on.
pub fn device_state() -> (Pressure, bool) {
    watch_memory_warnings();
    let pressure = if MEMORY_WARNED.swap(false, Ordering::Relaxed) { Pressure::Critical } else { Pressure::Normal };
    let Some(class) = AnyClass::get(c"NSProcessInfo") else { return (pressure, false) };
    // SAFETY: processInfo is a plain getter on a shared object, and isLowPowerModeEnabled reads one flag from it.
    let low_power = unsafe {
        let info: Option<Retained<AnyObject>> = msg_send![class, processInfo];
        info.is_some_and(|info| {
            let on: Bool = msg_send![&*info, isLowPowerModeEnabled];
            on.as_bool()
        })
    };
    (pressure, low_power)
}

pub use crate::fetch::fetch;

/// Reads a `.tarnspace` file Files or another app opened Tarn with, inside the security scope the
/// system granted for it when it lies outside the app's container.
pub fn read_opened(path: &std::path::Path) -> Result<Vec<browser_core::space_share::Shared>, &'static str> {
    let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
    // SAFETY: a plain call on a valid file URL; it is balanced below whenever it returns true.
    let scoped = unsafe { url.startAccessingSecurityScopedResource() };
    let read = browser_core::space_share::read_file(path);
    if scoped {
        // SAFETY: balances the successful start above on the same URL.
        unsafe { url.stopAccessingSecurityScopedResource() };
    }
    read
}

/// Whether this is an iPad, where a link from another app may open in a mini window of its own
/// scene (`mini_window`).
pub fn mini_windows() -> bool {
    MainThreadMarker::new().is_some_and(crate::mini_window::supported)
}

/// Set by the native app, whose own code reaches the system's translator.
pub(crate) static TRANSLATOR: AtomicBool = AtomicBool::new(cfg!(feature = "translation"));

/// `TranslationSession(installedSource:target:)` exists from iOS 26, in builds with the `translation` feature.
pub fn translates() -> bool {
    use objc2_foundation::{NSOperatingSystemVersion, NSProcessInfo};
    TRANSLATOR.load(Ordering::Relaxed)
        && NSProcessInfo::processInfo().isOperatingSystemAtLeastVersion(NSOperatingSystemVersion { majorVersion: 26, minorVersion: 0, patchVersion: 0 })
}

pub fn preferred_languages() -> Vec<String> {
    objc2_foundation::NSLocale::preferredLanguages().iter().map(|l| l.to_string()).collect()
}

pub fn language_name(code: &str) -> String {
    objc2_foundation::NSLocale::currentLocale()
        .localizedStringForLanguageCode(&NSString::from_str(code))
        .map_or_else(|| code.to_owned(), |name| name.to_string())
}

/// Waits for Apple's Translation framework; called off the main thread.
pub fn translate(texts: &[String], source: &str, target: &str) -> Result<Vec<String>, engine::translation::TranslateError> {
    #[cfg(feature = "translation")]
    {
        let (tx, rx) = std::sync::mpsc::channel();
        engine::translation::translate(texts, source, target, move |result| drop(tx.send(result)));
        rx.recv().unwrap_or(Err(engine::translation::TranslateError::Failed))
    }
    #[cfg(not(feature = "translation"))]
    {
        let _ = (texts, source, target);
        Err(engine::translation::TranslateError::Failed)
    }
}

static HEARD: std::sync::Mutex<(u64, Vec<engine::listen::Heard>)> = std::sync::Mutex::new((0, Vec::new()));

/// Starts the on-device recogniser for the voice question; reports wait in `take_heard`. A newer
/// press drops what an earlier one still reports.
pub fn listen() {
    let round = HEARD.lock().map(|mut h| {
        h.0 += 1;
        h.1.clear();
        h.0
    });
    let Ok(round) = round else { return };
    engine::listen::listen(move |heard| {
        if let Ok(mut h) = HEARD.lock()
            && h.0 == round
        {
            h.1.push(heard);
        }
    });
}

pub fn stop_listening() {
    engine::listen::stop();
}

pub fn take_heard() -> Vec<engine::listen::Heard> {
    HEARD.lock().map(|mut h| std::mem::take(&mut h.1)).unwrap_or_default()
}

/// Whether the system itself is dark, whatever appearance Tarn shows over the page; `None` before
/// the window is up.
pub fn is_dark() -> Option<bool> {
    MainThreadMarker::new()?;
    let class = AnyClass::get(c"UIApplication")?;
    // SAFETY: main thread (marker); plain UIKit getters that return retained objects or nil, and the
    // style is an NSInteger.
    unsafe {
        let app: Option<Retained<AnyObject>> = msg_send![class, sharedApplication];
        let window: Option<Retained<AnyObject>> = msg_send![&*app?, keyWindow];
        let scene: Option<Retained<AnyObject>> = msg_send![&*window?, windowScene];
        let traits: Retained<AnyObject> = msg_send![&*scene?, traitCollection];
        let style: isize = msg_send![&*traits, userInterfaceStyle];
        Some(style == 2)
    }
}
