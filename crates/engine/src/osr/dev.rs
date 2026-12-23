// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Developer tools of a Chromium page in the Rune shell: DevTools in a window of its own, the
//! page's source and its JSON document. The shell decides where DevTools may open
//! (`browser_core::devtools::inspectable`). Everything runs in process: no port, no pipe.

use super::*;
use crate::page_scripts::{json_text_script, page_source_script};

thread_local! {
    /// Open DevTools windows, for the shell's Close command.
    static INSPECTORS: RefCell<Vec<(u64, Browser)>> = RefCell::default();
}

// DevTools shows its own pages only and sends no request to the web (`view::InspectorRequests`); a
// link it opens is offered in the inspected page's tab, and nothing downloads.
wrap_client! {
    struct InspectorClient {
        id: u64,
    }

    impl Client {
        fn request_handler(&self) -> Option<RequestHandler> {
            Some(view::InspectorRequests::new(0))
        }

        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(InspectorLife::new(self.id))
        }

        fn download_handler(&self) -> Option<DownloadHandler> {
            Some(view::NoDownloads::new())
        }

        fn command_handler(&self) -> Option<CommandHandler> {
            Some(Commands::new())
        }
    }
}

wrap_life_span_handler! {
    struct InspectorLife {
        id: u64,
    }

    impl LifeSpanHandler {
        fn on_before_popup(&self, _browser: Option<&mut Browser>, _frame: Option<&mut Frame>, _popup_id: i32, target_url: Option<&CefString>, _target_frame_name: Option<&CefString>, _target_disposition: WindowOpenDisposition, user_gesture: i32, _popup_features: Option<&PopupFeatures>, _window_info: Option<&mut WindowInfo>, _client: Option<&mut Option<Client>>, _settings: Option<&mut BrowserSettings>, _extra_info: Option<&mut Option<DictionaryValue>>, _no_javascript_access: Option<&mut i32>) -> i32 {
            if let (Some(page), Ok(url)) = (page(self.id), Url::parse(&view::string(target_url)))
                && user_gesture == 1
                && nav_policy::decide_chromium(&url, Source::Popup) == Decision::Allow
                && within_burst(&page.recent_popups, POPUP_BURST)
            {
                page.emit(Event::PopupOffered(url));
            }
            1
        }

        fn on_after_created(&self, browser: Option<&mut Browser>) {
            if let Some(browser) = browser {
                INSPECTORS.with_borrow_mut(|all| all.push((self.id, browser.clone())));
            }
        }

        fn on_before_close(&self, _browser: Option<&mut Browser>) {
            INSPECTORS.with_borrow_mut(|all| all.retain(|(id, _)| *id != self.id));
        }
    }
}

/// The open DevTools windows, which close in `on_before_close`.
pub(super) fn inspectors() -> Vec<Browser> {
    INSPECTORS.with_borrow(|all| all.iter().map(|(_, b)| b.clone()).collect())
}

/// Closes the DevTools window that has the keyboard; false when none does.
pub fn close_key_inspector() -> bool {
    #[cfg(target_os = "macos")]
    {
        let host = INSPECTORS.with_borrow(|all| {
            all.iter().filter_map(|(_, browser)| browser.host()).find(|host| {
                let view = host.window_handle().cast::<objc2_app_kit::NSView>();
                // SAFETY: CEF gives DevTools' own `NSView`, or null, on the main thread; it lives
                // while its browser is listed, which ends in `on_before_close`.
                unsafe { view.as_ref() }.and_then(|v| v.window()).is_some_and(|w| w.isKeyWindow())
            })
        });
        if let Some(host) = host {
            host.close_browser(1);
            return true;
        }
    }
    false
}

impl OsrView {
    /// Opens DevTools in a window of its own, or closes it.
    pub fn toggle_inspector(&self) {
        match self.host() {
            Some(host) if host.has_dev_tools() == 1 => host.close_dev_tools(),
            Some(_) => self.open_inspector(None),
            None => {}
        }
    }

    /// Opens DevTools, or brings it forward, on the element at this point of the page.
    pub fn inspect_at(&self, x: f32, y: f32) {
        self.open_inspector(Some(Point { x: x as i32, y: y as i32 }));
    }

    pub fn close_inspector(&self) {
        if let Some(host) = self.host().filter(|h| h.has_dev_tools() == 1) {
            host.close_dev_tools();
        }
    }

    fn open_inspector(&self, at: Option<Point>) {
        let Some(host) = self.host() else { return };
        let info = WindowInfo {
            runtime_style: if cfg!(target_os = "macos") { RuntimeStyle::ALLOY } else { RuntimeStyle::CHROME },
            window_name: CefString::from("Developer Tools"),
            bounds: Rect { x: 120, y: 120, width: 1000, height: 700 },
            ..Default::default()
        };
        host.show_dev_tools(Some(&info), Some(&mut InspectorClient::new(self.id)), None, at.as_ref());
    }

    /// The page's markup as it is now (`page_scripts::page_source_script`).
    pub fn page_source(&self, origin: &Url, max_chars: usize, done: impl FnOnce(String) + 'static) {
        self.read(page_source_script(origin, max_chars), done);
    }

    /// The text of the JSON document shown at `origin`, empty for any other document.
    pub fn json_text(&self, origin: &Url, max_bytes: usize, done: impl FnOnce(String) + 'static) {
        self.read(json_text_script(origin, max_bytes), done);
    }

    fn read(&self, script: Option<String>, done: impl FnOnce(String) + 'static) {
        match script {
            Some(script) => self.run_isolated(&script, false, done),
            None => done(String::new()),
        }
    }
}
