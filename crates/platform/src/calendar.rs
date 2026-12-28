// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Today's events from the operating system's calendar store, read only, for the sidebar calendar
//! (threat model S36). macOS reads EventKit after its own permission prompt; Windows offers its
//! calendar store only to packaged apps, so it has none (`docs/windows-plan.md` §8), and nor does Linux here.

/// An event as the calendar store holds it; times are seconds since the epoch.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Event {
    pub title: String,
    pub start: i64,
    pub end: i64,
    pub all_day: bool,
    pub location: String,
    pub url: String,
    pub notes: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// The system has not asked the user yet.
    Unasked,
    Granted,
    Denied,
    /// This system has no calendar store Tarn can read.
    Unavailable,
}

#[cfg(target_os = "macos")]
mod imp {
    use std::sync::Mutex;

    use block2::RcBlock;
    use objc2::msg_send;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    use objc2_foundation::{NSArray, NSBundle, NSDate, NSString, NSTimeZone};

    use super::{Access, Event};

    #[link(name = "EventKit", kind = "framework")]
    unsafe extern "C" {}

    /// `EKEntityTypeEvent`, and `EKAuthorizationStatus`'s full access (also `authorized` before
    /// macOS 14).
    const EVENTS: usize = 0;
    const FULL_ACCESS: isize = 3;
    const NOT_DETERMINED: isize = 0;
    const USAGE: &str = "NSCalendarsFullAccessUsageDescription";

    fn store_class() -> Option<&'static AnyClass> {
        AnyClass::get(c"EKEventStore")
    }

    /// Without the usage description in Tarn's bundle, as in a development build, the system
    /// would end the process at the first request, so there is no calendar to read.
    fn described() -> bool {
        NSBundle::mainBundle().objectForInfoDictionaryKey(&NSString::from_str(USAGE)).is_some()
    }

    pub fn available() -> bool {
        store_class().is_some() && described()
    }

    /// Asks the system's calendar service and waits for its answer, however long that takes.
    pub fn access() -> Access {
        let Some(class) = store_class().filter(|_| described()) else { return Access::Unavailable };
        // SAFETY: `authorizationStatusForEntityType:` is a class method of EKEventStore taking an
        // NSUInteger entity type and returning an NSInteger status.
        let status: isize = unsafe { msg_send![class, authorizationStatusForEntityType: EVENTS] };
        match status {
            FULL_ACCESS => Access::Granted,
            NOT_DETERMINED => Access::Unasked,
            _ => Access::Denied,
        }
    }

    fn new_store() -> Option<Retained<AnyObject>> {
        let class = store_class()?;
        // SAFETY: EKEventStore is an NSObject subclass whose `new` returns a retained instance.
        unsafe { msg_send![class, new] }
    }

    /// Shows the system's prompt; `done` gets whether the user allowed it, on some thread.
    pub fn request(done: impl FnOnce(bool) + Send + 'static) {
        let Some(store) = new_store().filter(|_| access() == Access::Unasked) else { return done(false) };
        let done = Mutex::new(Some(done));
        let asking = store.clone();
        let block = RcBlock::new(move |granted: Bool, _error: *mut AnyObject| {
            let _ = &asking;
            if let Some(done) = done.lock().ok().and_then(|mut d| d.take()) {
                done(granted.as_bool());
            }
        });
        // SAFETY: `requestFullAccessToEventsWithCompletion:` (macOS 14, Tarn's minimum) takes a
        // completion block of (BOOL granted, NSError *error), which `block` matches; EventKit
        // keeps the block until it has called it.
        unsafe {
            let _: () = msg_send![&*store, requestFullAccessToEventsWithCompletion: &*block];
        }
    }

    fn text(value: Option<Retained<NSString>>) -> String {
        value.map(|s| s.to_string()).unwrap_or_default()
    }

    fn seconds(date: Option<Retained<NSDate>>) -> i64 {
        date.map_or(0, |d| d.timeIntervalSince1970() as i64)
    }

    /// The events overlapping `[from, to)` in every calendar the user lets Tarn read; none without
    /// access. Safe to call off the main thread.
    pub fn events(from: i64, to: i64) -> Vec<Event> {
        objc2::rc::autoreleasepool(|_| read_events(from, to))
    }

    fn read_events(from: i64, to: i64) -> Vec<Event> {
        if access() != Access::Granted {
            return Vec::new();
        }
        let Some(store) = new_store() else { return Vec::new() };
        let (start, end) = (NSDate::dateWithTimeIntervalSince1970(from as f64), NSDate::dateWithTimeIntervalSince1970(to as f64));
        // SAFETY: `predicateForEventsWithStartDate:endDate:calendars:` takes two NSDates and an
        // optional NSArray of calendars (nil for all) and returns an NSPredicate;
        // `eventsMatchingPredicate:` returns an NSArray of EKEvent or nil. Each EKEvent property
        // read below is an NSString, NSDate or NSURL object or nil, or a BOOL.
        unsafe {
            let none: *const AnyObject = std::ptr::null();
            let predicate: Option<Retained<AnyObject>> = msg_send![&*store, predicateForEventsWithStartDate: &*start, endDate: &*end, calendars: none];
            let Some(predicate) = predicate else { return Vec::new() };
            let found: Option<Retained<NSArray<AnyObject>>> = msg_send![&*store, eventsMatchingPredicate: &*predicate];
            found
                .map(|found| {
                    found
                        .iter()
                        .map(|event| {
                            let url: Option<Retained<AnyObject>> = msg_send![&*event, URL];
                            let url: Option<Retained<NSString>> = url.and_then(|u| msg_send![&*u, absoluteString]);
                            let all_day: bool = msg_send![&*event, isAllDay];
                            Event {
                                title: text(msg_send![&*event, title]),
                                start: seconds(msg_send![&*event, startDate]),
                                end: seconds(msg_send![&*event, endDate]),
                                all_day,
                                location: text(msg_send![&*event, location]),
                                url: text(url),
                                notes: text(msg_send![&*event, notes]),
                            }
                        })
                        .collect()
                })
                .unwrap_or_default()
        }
    }

    /// Seconds the local clock is east of UTC at `at`, seconds since the epoch.
    pub fn utc_offset(at: i64) -> i64 {
        NSTimeZone::localTimeZone().secondsFromGMTForDate(&NSDate::dateWithTimeIntervalSince1970(at as f64)) as i64
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    use super::{Access, Event};

    pub fn available() -> bool {
        false
    }

    pub fn access() -> Access {
        Access::Unavailable
    }

    pub fn request(done: impl FnOnce(bool) + Send + 'static) {
        done(false)
    }

    pub fn events(_from: i64, _to: i64) -> Vec<Event> {
        Vec::new()
    }

    pub fn utc_offset(_at: i64) -> i64 {
        0
    }
}

pub use imp::{access, available, events, request, utc_offset};
