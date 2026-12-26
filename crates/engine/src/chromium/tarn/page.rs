// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! An install's own page in a Chromium view: what it runs, loads and is served.

use std::sync::{Mutex, PoisonError};

use super::*;
use crate::tarn_ext::SCHEME;

/// The browsers of extension page views, by CEF's browser id, with the origin each may load.
static PAGE_BROWSERS: Mutex<BTreeMap<i32, String>> = Mutex::new(BTreeMap::new());

/// The page view's main world, in its top document of its own origin only.
fn page_setup(spec: &PageSpec) -> String {
    format!(
        "(() => {{ const tarnBind = globalThis.{b}; try {{ delete globalThis.{b}; }} catch (e) {{}} \
         if (typeof tarnBind !== 'function' || window !== window.top || location.origin !== {origin}) return; \
         globalThis.__tarnExtPost = s => tarnBind(String(s));\n{boot}}})();",
        b = binding(&spec.world),
        origin = js_string(&format!("{SCHEME}://{}", spec.origin)),
        boot = spec.bootstrap,
    )
}

/// Everything for the tab's first page, sent before the steps its first load waits for.
pub(crate) fn first(tab: &Rc<impl Channel>, host: &BrowserHost) -> bool {
    let worlds: Vec<World> = tab.tarn().borrow().worlds.keys().cloned().collect();
    for world in &worlds {
        bind(tab, host, world);
        register(tab, host, world);
    }
    let page = tab.tarn().borrow().page.clone();
    if let Some(spec) = &page {
        enable(tab, host);
        call(tab, host, "Runtime.addBinding", &format!("{{\"name\":{}}}", js_string(&binding(&spec.world))), |_| {});
        call(tab, host, ADD_SCRIPT, &format!("{{\"source\":{}}}", js_string(&page_setup(spec))), |_| {});
    }
    !worlds.is_empty() || page.is_some()
}

/// Whether an extension page view may load `url`: its own origin only, or a blank frame in it.
pub(crate) fn page_allows(tab: &impl Channel, url: &Url, main_frame: bool) -> Option<bool> {
    let tarn = tab.tarn().borrow();
    let spec = tarn.page.as_ref()?;
    Some(crate::tarn_ext::page_loads(url, &spec.origin, main_frame))
}

/// The browser of an extension page view was made: it alone may load its origin.
pub(crate) fn page_created(tab: &impl Channel, browser: &Browser) {
    if let Some(spec) = tab.tarn().borrow().page.as_ref() {
        PAGE_BROWSERS.lock().unwrap_or_else(PoisonError::into_inner).insert(browser.identifier(), spec.origin.clone());
    }
}

pub(crate) fn page_closed(browser: &Browser) {
    PAGE_BROWSERS.lock().unwrap_or_else(PoisonError::into_inner).remove(&browser.identifier());
}

/// `tarn-extension://` as a standard, secure scheme whose pages may fetch their own files, so an
/// extension page has an origin of its own; every process of Chromium must be told. Only extension
/// page views serve it, and as a display-isolated one no web page can frame or link to it.
#[cfg(not(target_os = "macos"))]
pub(crate) fn declare_scheme(registrar: Option<&mut SchemeRegistrar>) {
    if let Some(registrar) = registrar {
        let options = SchemeOptions::STANDARD.get_raw()
            | SchemeOptions::SECURE.get_raw()
            | SchemeOptions::CORS_ENABLED.get_raw()
            | SchemeOptions::FETCH_ENABLED.get_raw()
            | SchemeOptions::DISPLAY_ISOLATED.get_raw();
        registrar.add_custom_scheme(Some(&CefString::from(SCHEME)), options as _);
    }
}

/// Serves an extension page view's own origin from its profile's handler, off the UI thread, to
/// that view's browser only: the request context is the profile's, shared with its web tabs.
pub(crate) fn register_scheme(context: &mut RequestContext, spec: &PageSpec) {
    let mut factory = TarnSchemeFactory::new(spec.origin.clone(), spec.resources.clone());
    context.register_scheme_handler_factory(Some(&CefString::from(SCHEME)), Some(&CefString::from(spec.origin.as_str())), Some(&mut factory));
}

wrap_scheme_handler_factory! {
    struct TarnSchemeFactory {
        origin: String,
        resources: crate::tarn_ext::Resources,
    }

    impl SchemeHandlerFactory {
        fn create(&self, browser: Option<&mut Browser>, _frame: Option<&mut Frame>, _scheme_name: Option<&CefString>, request: Option<&mut Request>) -> Option<ResourceHandler> {
            let viewer = browser.and_then(|b| PAGE_BROWSERS.lock().unwrap_or_else(PoisonError::into_inner).get(&b.identifier()).cloned());
            let url = request.and_then(|r| Url::parse(&CefString::from(&r.url()).to_string()).ok());
            let resource = match url.filter(|u| u.scheme() == SCHEME && u.host_str() == Some(self.origin.as_str()) && viewer.as_deref() == Some(self.origin.as_str())) {
                Some(url) => (self.resources)(&url),
                None => crate::tarn_ext::Resource { status: 404, mime: "text/plain", csp: None, body: Vec::new() },
            };
            Some(TarnResource::new(resource, std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0))))
        }
    }
}

wrap_resource_handler! {
    struct TarnResource {
        resource: crate::tarn_ext::Resource,
        sent: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    }

    impl ResourceHandler {
        fn open(&self, _request: Option<&mut Request>, handle_request: Option<&mut ::std::os::raw::c_int>, _callback: Option<&mut Callback>) -> ::std::os::raw::c_int {
            if let Some(handle) = handle_request {
                *handle = 1;
            }
            1
        }

        fn response_headers(&self, response: Option<&mut Response>, response_length: Option<&mut i64>, _redirect_url: Option<&mut CefString>) {
            if let Some(response) = response {
                response.set_status(i32::from(self.resource.status));
                response.set_mime_type(Some(&CefString::from(self.resource.mime)));
                if self.resource.mime.starts_with("text/") || self.resource.mime == "application/json" {
                    response.set_charset(Some(&CefString::from("utf-8")));
                }
                let mut headers = vec![("Cache-Control", "no-store"), ("X-Content-Type-Options", "nosniff")];
                headers.extend(self.resource.csp.map(|csp| ("Content-Security-Policy", csp)));
                for (name, value) in headers {
                    response.set_header_by_name(Some(&CefString::from(name)), Some(&CefString::from(value)), 1);
                }
            }
            if let Some(length) = response_length {
                *length = i64::try_from(self.resource.body.len()).unwrap_or(i64::MAX);
            }
        }

        fn read(&self, data_out: *mut u8, bytes_to_read: ::std::os::raw::c_int, bytes_read: Option<&mut ::std::os::raw::c_int>, _callback: Option<&mut ResourceReadCallback>) -> ::std::os::raw::c_int {
            use std::sync::atomic::Ordering;
            let start = self.sent.load(Ordering::Relaxed);
            let rest = self.resource.body.get(start..).unwrap_or_default();
            let n = rest.len().min(usize::try_from(bytes_to_read).unwrap_or(0));
            if n == 0 || data_out.is_null() {
                if let Some(read) = bytes_read {
                    *read = 0;
                }
                return 0;
            }
            // SAFETY: CEF hands a buffer of `bytes_to_read` writable bytes; `n` is at most that and
            // at most what is left of the body, and the two never overlap.
            unsafe { std::ptr::copy_nonoverlapping(rest.as_ptr(), data_out, n) };
            self.sent.store(start + n, Ordering::Relaxed);
            if let Some(read) = bytes_read {
                *read = i32::try_from(n).unwrap_or(0);
            }
            1
        }
    }
}
