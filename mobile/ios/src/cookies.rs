// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! An extension's `cookies` calls on the `WKHTTPCookieStore` of its profile, which the tab's space
//! may not use. The router has already decided what the install may see or change; this only reads
//! and writes.

use std::cell::RefCell;
use std::ptr::NonNull;
use std::rc::Rc;

use block2::RcBlock;
use engine::cookies::{Cookie, SameSite};
use objc2::Message;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_foundation::{
    NSArray, NSDate, NSDictionary, NSHTTPCookie, NSHTTPCookieDomain, NSHTTPCookieExpires, NSHTTPCookieName, NSHTTPCookiePath, NSHTTPCookieSameSiteLax,
    NSHTTPCookieSameSitePolicy, NSHTTPCookieSameSiteStrict, NSHTTPCookieSecure, NSHTTPCookieValue, NSNumber, NSString,
};
use serde_json::{Value, json};

use crate::component::Inner;
use crate::data::{StoreKind, store_kind};
use crate::ext_scripts::COOKIES;

/// Carries out `COOKIES` in the profile's `store` and answers with an event of the same name: `jar` for
/// a read, `ok` for a write or delete. A view of a private space or burner tab touches no jar.
pub(crate) fn command(view: &Rc<Inner>, args: &Value) {
    let request = args.get("request").cloned();
    let answer = {
        let view = Rc::downgrade(view);
        let request = request.clone();
        move |mut data: Value| {
            data["request"] = request.clone().unwrap_or(Value::Null);
            if let Some(view) = view.upgrade() {
                view.emit(COOKIES, data);
            }
        }
    };
    let profile = args.get("store").and_then(Value::as_str).unwrap_or_default();
    if [profile, view.profile().as_str()].iter().any(|store| !matches!(store_kind(store), StoreKind::Persistent(_))) {
        return answer(json!({ "ok": false }));
    }
    // SAFETY: main thread (the view's marker); the profile's data store outlives the call.
    let store = unsafe { crate::stores::live_store(profile, view.mtm).httpCookieStore() };
    let cookie = args.get("cookie").and_then(Cookie::from_json);
    match (args.get("op").and_then(Value::as_str), cookie) {
        (Some("read"), _) => {
            let answer = RefCell::new(Some(answer));
            let handler = RcBlock::new(move |cookies: NonNull<NSArray<NSHTTPCookie>>| {
                // SAFETY: WebKit passes a valid array for the duration of the call.
                let cookies = unsafe { cookies.as_ref() };
                let jar: Vec<Value> = cookies.iter().map(|c| from_ns(&c).to_json()).collect();
                if let Some(answer) = answer.take() {
                    answer(json!({ "jar": jar }));
                }
            });
            // SAFETY: main thread (the store is main-thread only); WebKit copies the block.
            unsafe { store.getAllCookies(&handler) };
        }
        (Some("write"), Some(cookie)) => {
            let Some(ns) = to_ns(&cookie).filter(|ns| from_ns(ns) == cookie) else { return answer(json!({ "ok": false })) };
            let handler = RcBlock::new(move || answer(json!({ "ok": true })));
            // SAFETY: main thread; the cookie is valid and WebKit copies the block.
            unsafe { store.setCookie_completionHandler(&ns, Some(&handler)) };
        }
        (Some("delete"), Some(cookie)) => {
            let Some(ns) = to_ns(&cookie) else { return answer(json!({ "ok": true })) };
            let handler = RcBlock::new(move || answer(json!({ "ok": true })));
            // SAFETY: main thread; WebKit matches the cookie by name, domain and path and copies the block.
            unsafe { store.deleteCookie_completionHandler(&ns, Some(&handler)) };
        }
        _ => answer(json!({ "ok": false })),
    }
}

fn from_ns(c: &NSHTTPCookie) -> Cookie {
    let domain = c.domain().to_string().to_ascii_lowercase();
    let strict = c.sameSitePolicy().is_some_and(|p| p.to_string().eq_ignore_ascii_case("strict"));
    let partitioned = c.properties().is_some_and(|p| p.allKeys().iter().any(|k| k.to_string().to_ascii_lowercase().contains("partition")));
    Cookie {
        name: c.name().to_string(),
        value: c.value().to_string(),
        host_only: !domain.starts_with('.'),
        domain: domain.trim_start_matches('.').to_owned(),
        path: c.path().to_string(),
        secure: c.isSecure(),
        http_only: c.isHTTPOnly(),
        // WebKit reports a cookie without SameSite as none, as it does an explicit SameSite=None.
        same_site: if strict { SameSite::Strict } else { SameSite::Lax },
        expires: (!c.isSessionOnly()).then(|| c.expiresDate().map(|d| d.timeIntervalSince1970() as i64)).flatten(),
        partitioned,
    }
}

/// `HttpOnly` has no public property key; WebKit's own conversion uses this one, and a write is
/// refused when the cookie does not read back with every attribute it was given.
fn to_ns(c: &Cookie) -> Option<Retained<NSHTTPCookie>> {
    let domain = if c.host_only { c.domain.clone() } else { format!(".{}", c.domain) };
    let yes = || -> Retained<AnyObject> { NSNumber::new_bool(true).into() };
    // SAFETY: Foundation's exported constant strings.
    let mut pairs: Vec<(&NSString, Retained<AnyObject>)> = unsafe {
        vec![
            (NSHTTPCookieName, NSString::from_str(&c.name).into()),
            (NSHTTPCookieValue, NSString::from_str(&c.value).into()),
            (NSHTTPCookieDomain, NSString::from_str(&domain).into()),
            (NSHTTPCookiePath, NSString::from_str(&c.path).into()),
        ]
    };
    let http_only = NSString::from_str("HttpOnly");
    // SAFETY: as above.
    unsafe {
        if c.secure {
            pairs.push((NSHTTPCookieSecure, yes()));
        }
        if let Some(expires) = c.expires {
            pairs.push((NSHTTPCookieExpires, NSDate::dateWithTimeIntervalSince1970(expires as f64).into()));
        }
        match c.same_site {
            SameSite::Lax => pairs.push((NSHTTPCookieSameSitePolicy, NSHTTPCookieSameSiteLax.retain().into())),
            SameSite::Strict => pairs.push((NSHTTPCookieSameSitePolicy, NSHTTPCookieSameSiteStrict.retain().into())),
            SameSite::None => {}
        }
    }
    if c.http_only {
        pairs.push((&http_only, yes()));
    }
    let keys: Vec<&NSString> = pairs.iter().map(|(k, _)| *k).collect();
    let values: Vec<Retained<AnyObject>> = pairs.into_iter().map(|(_, v)| v).collect();
    let properties = NSDictionary::<NSString, AnyObject>::from_retained_objects(&keys, &values);
    // SAFETY: the dictionary holds only NSHTTPCookie property keys with values of the documented types.
    unsafe { NSHTTPCookie::cookieWithProperties(&properties) }
}
