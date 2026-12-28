// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use block2::RcBlock;
use engine::page_scripts::{self, PICKER, PipMode};
use engine::view_policy::SnapshotArea;
use objc2::MainThreadOnly;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{NSData, NSDataBase64EncodingOptions, NSError, NSString};
use objc2_ui_kit::{UIImage, UIPasteboard, UIPrintInfo, UIPrintInteractionController};
use objc2_web_kit::{WKContentRuleList, WKContentRuleListStore, WKContentWorld, WKSnapshotConfiguration, WKUserScript, WKUserScriptInjectionTime};
use serde_json::{Value, json};
use shield::ShieldLevel;

use crate::component::Inner;
use crate::webkit::WebView;

const CANCEL_PICK: &str = "if (window.tarnPick) window.tarnPick();";
const TAPPABLE: &str = "const tarnRoot = document.documentElement, tarnTap = () => {};\ntarnRoot.addEventListener('click', tarnTap, true);\ntry {\n";
const TAPPABLE_END: &str = "\n} finally { tarnRoot.removeEventListener('click', tarnTap, true); }";
const ZAP_LISTS_KEPT: usize = 8;
const MAX_TEXT: usize = 4 * 1024;

thread_local! {
    static ZAP_LISTS: RefCell<HashMap<String, Retained<WKContentRuleList>>> = RefCell::new(HashMap::new());
}

pub fn host_map(value: Option<&Value>) -> Vec<(String, Value)> {
    value.and_then(Value::as_object).cloned().unwrap_or_default().into_iter().map(|(h, v)| (h.to_ascii_lowercase(), v)).collect()
}

fn save_download(name: &str, data: &NSData) -> Result<String, String> {
    let dir = crate::transfers::downloads_dir().ok_or_else(|| "The Downloads folder could not be found".to_owned())?;
    std::fs::create_dir_all(&dir)
        .and_then(|()| browser_core::capture::save_new(&dir, name, &data.to_vec()))
        .map(|path| path.to_string_lossy().into_owned())
        .map_err(|e| e.to_string())
}

/// `WKMediaPlaybackStatePlaying` and `WKMediaPlaybackStatePaused`.
const MEDIA_PLAYING: isize = 1;
const MEDIA_PAUSED: isize = 2;

fn run_in_shell_world(web: &WebView, body: &str, done: impl Fn(String) + 'static) {
    // SAFETY: main thread (the web view is main-thread only); the script runs in the shell's isolated world, not the page's.
    let world = unsafe { WKContentWorld::defaultClientWorld(web.mtm()) };
    let block = RcBlock::new(move |value: *mut AnyObject, _error: *mut NSError| {
        // SAFETY: WebKit passes the script's result, or null, on the main thread for the duration of the call.
        let text = unsafe { value.as_ref() }.and_then(|v| v.downcast_ref::<NSString>()).map(|s| s.to_string()).unwrap_or_default();
        done(text);
    });
    web.call_async(&NSString::from_str(body), None, None, &world, Some(&block));
}

pub(crate) fn fnv(text: &str) -> u64 {
    engine::agent_socket::fnv(text.as_bytes())
}

impl Inner {
    pub(crate) fn locked(&self) -> bool {
        let built = self.built.borrow();
        let Some(built) = built.as_ref() else { return true };
        built.level == ShieldLevel::Lockdown || self.page_shown(&built.web).is_none_or(|u| self.props.borrow().site(&u) == ShieldLevel::Lockdown)
    }

    /// A page already open starts to remember the field with it; one that no longer needs to ends with its next load.
    pub(crate) fn set_last_field(&self, on: bool) {
        if let Some(built) = self.built.borrow_mut().as_mut().filter(|b| b.last_field != on) {
            built.last_field = on;
            crate::ext_view::install_scripts(built, self.mtm);
        } else {
            return;
        }
        if on {
            self.run(Some(page_scripts::LAST_FIELD.to_owned()), |_| {});
        }
    }

    fn run(&self, body: Option<String>, done: impl Fn(String) + 'static) {
        let web = self.web().filter(|_| !self.locked());
        let (Some(web), Some(body)) = (web, body) else { return done(String::new()) };
        run_in_shell_world(&web, &body, done);
    }

    /// Entering asks WebKit first whether the page plays, so a page that plays nothing gets no
    /// script, and with it no gesture, when its tab leaves the screen. A page WebKit calls paused
    /// answers "paused"; the shell asks again with `playing` once the page's media said it plays.
    fn picture_in_picture(&self, args: &Value, done: impl Fn(String) + 'static) {
        let mode = match args.get("mode").and_then(Value::as_str) {
            Some("enter") => PipMode::Enter,
            Some("exit") => PipMode::Exit,
            _ => PipMode::Toggle,
        };
        if mode != PipMode::Enter {
            return self.run(Some(page_scripts::picture_in_picture_script(mode)), done);
        }
        let Some(web) = self.web().filter(|_| !self.locked()) else { return done(String::new()) };
        let (page, done, playing) = (web.clone(), Rc::new(done), args.get("playing").and_then(Value::as_bool) == Some(true));
        let handler = RcBlock::new(move |state: isize| match state {
            MEDIA_PAUSED if !playing => done("paused".into()),
            MEDIA_PLAYING | MEDIA_PAUSED => {
                let done = done.clone();
                run_in_shell_world(&page, &page_scripts::picture_in_picture_script(PipMode::Enter), move |text| done(text));
            }
            _ => done("none".into()),
        });
        web.request_playback_state(&handler);
    }

    /// In the shell's world, so the page cannot lift the password and card field guard.
    pub(crate) fn ask_selection(&self, command: Option<String>) {
        self.send_selection("assistantSelection", json!({ "command": command }));
    }

    /// In the shell's world, so the page cannot lift the password and card field guard.
    pub(crate) fn search_selection(&self) {
        self.send_selection("searchSelection", json!({}));
    }

    fn send_selection(&self, event: &'static str, data: Value) {
        let shown = self.web().and_then(|w| self.page_shown(&w)).map(|u| u.to_string()).unwrap_or_default();
        let context = self.context();
        self.run(Some(page_scripts::SELECTED_TEXT.to_owned()), move |text| {
            let mut data = data.clone();
            (data["url"], data["text"]) = (json!(shown), json!(browser_core::page_ops::selection_answer(&text)));
            context.emit(event, data)
        });
    }

    /// An extension entry of a page menu was chosen: the shell hears it with the selection's text,
    /// read in the shell's world while the page still shows the origin the menu opened on.
    pub(crate) fn extension_menu(&self, install: String, id: String, ctx: engine::tarn_ext::MenuContext) {
        let context = self.context();
        let tell = move |ctx: &engine::tarn_ext::MenuContext| context.emit("extensionMenu", json!({ "install": install, "id": id, "ctx": ctx.to_json() }));
        if self.locked() {
            return;
        }
        if ctx.selection.is_none() {
            return tell(&ctx);
        }
        let read = page_scripts::split_address(move |read, text| {
            if url::Url::parse(&read).ok().map(|u| u.origin()) == ctx.page.as_ref().map(url::Url::origin) {
                tell(&ctx.clone().with_selection(Some(&text)));
            }
        });
        self.run(Some(page_scripts::with_address(page_scripts::SELECTED_TEXT)), read);
    }

    pub(crate) fn script_command(&self, name: &str, args: &Value) -> bool {
        let seq = args.get("seq").cloned().unwrap_or(Value::Null);
        let url = self.web().and_then(|w| self.page_shown(&w));
        let shown = url.as_ref().map(|u| u.to_string()).unwrap_or_default();
        let context = self.context();
        match name {
            "readArticle" => {
                let probe = args.get("probe").and_then(Value::as_bool).unwrap_or(false);
                let body = url.as_ref().map(|u| engine::reader::script(&u.origin().ascii_serialization(), probe));
                self.run(body, move |text| context.emit("article", json!({ "seq": seq, "url": shown, "text": text })));
            }
            "readText" => {
                let max = args.get("maxChars").and_then(Value::as_u64).map_or(MAX_TEXT, |m| (m as usize).min(MAX_TEXT));
                let body = url.as_ref().and_then(|u| page_scripts::page_text_script(u, max));
                self.run(body, move |text| context.emit("pageText", json!({ "seq": seq, "url": shown, "text": text })));
            }
            "readResultLinks" => {
                let body = url.as_ref().and_then(page_scripts::result_links_script);
                self.run(body, move |text| context.emit("resultLinks", json!({ "seq": seq, "url": shown, "text": text })));
            }
            "readSource" => {
                let body = url.as_ref().and_then(|u| page_scripts::page_source_script(u, page_scripts::SOURCE_MAX_CHARS));
                self.run(body, move |text| context.emit("pageSource", json!({ "seq": seq, "url": shown, "text": text })));
            }
            "readJson" => {
                let body = url.as_ref().and_then(|u| page_scripts::json_text_script(u, devkit::json_view::MAX_BYTES));
                self.run(body, move |text| context.emit("jsonText", json!({ "seq": seq, "url": shown, "text": text })));
            }
            "readIconLinks" => {
                let body = url.as_ref().and_then(page_scripts::icon_links_script);
                self.run(body, move |text| context.emit("iconLinks", json!({ "seq": seq, "url": shown, "text": text })));
            }
            "fetchIcon" => {
                let urls = engine::favicon::fetch_urls(args.get("urls").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str));
                let asked = args.get("page").and_then(Value::as_str).and_then(|p| url::Url::parse(p).ok());
                let body = asked.and_then(|p| page_scripts::fetch_icon_script(&p, &urls, engine::favicon::MAX_BYTES));
                self.run(body, move |text| context.emit("iconData", json!({ "seq": seq, "url": shown, "text": text })));
            }
            "findText" => {
                let query = args.get("query").and_then(Value::as_str).unwrap_or_default();
                let body = (!query.is_empty()).then(|| page_scripts::find_text_script(query));
                self.run(body, move |text| context.emit("textFound", json!({ "seq": seq, "url": shown, "snippets": page_scripts::find_snippets(&text) })));
            }
            "readLiveItems" => {
                let body = url.as_ref().and_then(page_scripts::live_items_script);
                self.run(body, move |text| context.emit("liveItems", json!({ "seq": seq, "url": shown, "text": text })));
            }
            "ping" => self.run(Some(page_scripts::PING.to_owned()), move |_| context.emit("pong", json!({ "seq": seq }))),
            "readSelection" => self.run(Some(page_scripts::SELECTED_TEXT.to_owned()), move |text| {
                context.emit("selection", json!({ "seq": seq, "url": shown, "text": browser_core::page_ops::selection_answer(&text) }))
            }),
            "readMedia" => self.run(Some(page_scripts::media_state_script()), move |text| {
                context.emit("mediaState", json!({ "seq": seq, "url": shown, "text": browser_core::page_ops::media_answer(&text) }))
            }),
            "readKeep" => {
                self.run(Some(page_scripts::PAGE_KEEP.to_owned()), move |text| context.emit("pageKeep", json!({ "seq": seq, "url": shown, "text": text })))
            }
            "scrollTo" => {
                let offset = |field: &str| args.get(field).and_then(Value::as_f64).unwrap_or_default();
                self.run(Some(page_scripts::scroll_script((offset("x"), offset("y")))), |_| {});
            }
            "insertText" => {
                let body =
                    args.get("text").and_then(Value::as_str).filter(|t| t.len() <= browser_core::snippets::MAX_SNIPPET).map(page_scripts::insert_text_script);
                self.run(body, move |answer| context.emit("textInserted", json!({ "seq": seq, "inserted": browser_core::snippets::inserted(&answer) })));
            }
            "translationStep" => self.run(engine::translation::Step::from_args(args).map(|step| step.script()), move |text| {
                context.emit("translationStep", json!({ "seq": seq, "url": shown, "text": text }))
            }),
            "pictureInPicture" => {
                self.picture_in_picture(args, move |text| context.emit("pictureInPicture", json!({ "seq": seq, "url": shown, "text": text })))
            }
            "media" => self.run(browser_core::page_ops::media_command(args).map(page_scripts::media_command_script), |_| {}),
            "readMeet" => self.run(Some(page_scripts::meet_chat_script()), move |text| {
                context.emit("meetChat", json!({ "seq": seq, "url": shown, "text": browser_core::page_ops::meet_answer(&text) }))
            }),
            "sendMeet" => {
                let body =
                    args.get("text").and_then(Value::as_str).and_then(browser_core::page_ops::meet_line).map(|line| page_scripts::meet_send_script(&line));
                self.run(body, move |text| context.emit("meetChat", json!({ "seq": seq, "url": shown, "text": browser_core::page_ops::meet_answer(&text) })))
            }
            "mute" => self.run(Some(page_scripts::mute_script(args.get("muted").and_then(Value::as_bool) == Some(true))), |_| {}),
            "snapshotRect" => self.snapshot_rect(args, move |png| context.emit("snapshotRect", json!({ "seq": seq, "png": png }))),
            "screenshot" => self.screenshot(args, move |saved| {
                context.emit(
                    "screenshot",
                    match saved {
                        Ok(path) => json!({ "seq": seq, "path": path }),
                        Err(message) => json!({ "seq": seq, "message": message }),
                    },
                )
            }),
            "pdf" => self.save_pdf(args, move |saved| {
                context.emit(
                    "pdf",
                    match saved {
                        Ok(path) => json!({ "seq": seq, "path": path }),
                        Err(message) => json!({ "seq": seq, "message": message }),
                    },
                )
            }),
            "print" => self.print(args.get("title").and_then(Value::as_str).unwrap_or_default()),
            "pick" if args.get("rect").and_then(Value::as_bool) == Some(true) => self
                .run(Some(format!("{TAPPABLE}{}{TAPPABLE_END}", page_scripts::pick_rect_script())), move |rect| {
                    context.emit("picked", json!({ "seq": seq, "url": shown, "rect": rect }))
                }),
            "pick" => self.run(Some(format!("{TAPPABLE}{PICKER}{TAPPABLE_END}")), move |selector| {
                context.emit("picked", json!({ "seq": seq, "url": shown, "selector": selector }))
            }),
            "pickCancel" => {
                if let Some(web) = self.web() {
                    // SAFETY: main thread (marker); the picker lives in the shell's isolated world.
                    let world = unsafe { WKContentWorld::defaultClientWorld(self.mtm) };
                    web.evaluate(&NSString::from_str(CANCEL_PICK), None, &world, None);
                }
            }
            _ => return false,
        }
        true
    }

    fn snapshot_rect(&self, args: &Value, done: impl Fn(Option<String>) + 'static) {
        let Some(area) = browser_core::page_ops::snapshot_area(args, self.device_scale()) else { return done(None) };
        self.snapshot_png(Some(area), move |data| {
            done(data.map(|d| format!("data:image/png;base64,{}", d.base64EncodedStringWithOptions(NSDataBase64EncodingOptions(0)))))
        });
    }

    /// Never copied for a private space, whose pasteboard item could reach another device.
    fn screenshot(&self, args: &Value, done: impl Fn(Result<String, String>) + 'static) {
        let area = browser_core::page_ops::snapshot_area(args, self.device_scale());
        if area.is_none() && (args.get("fullPage").is_some() || args.get("x").is_some()) {
            return done(Err("Nothing to capture in that area".into()));
        }
        let name = engine::downloads::sanitize_filename(args.get("name").and_then(Value::as_str).unwrap_or_default());
        let copy = args.get("copy").and_then(Value::as_bool) == Some(true);
        self.snapshot_png(area, move |data| {
            done(data.ok_or_else(|| "WebKit could not capture the page".to_owned()).and_then(|data| {
                if copy {
                    UIPasteboard::generalPasteboard().setData_forPasteboardType(&data, &NSString::from_str("public.png"));
                }
                save_download(&name, &data)
            }))
        });
    }

    fn save_pdf(&self, args: &Value, done: impl Fn(Result<String, String>) + 'static) {
        let Some(web) = self.web() else { return done(Err("There is no page to save".into())) };
        let name = engine::downloads::sanitize_filename(args.get("name").and_then(Value::as_str).unwrap_or_default());
        let handler = RcBlock::new(move |data: *mut NSData, _: *mut NSError| {
            // SAFETY: WebKit passes PDF data or null, valid for the call's duration.
            let data = unsafe { data.as_ref() };
            done(data.ok_or_else(|| "WebKit could not make a PDF of the page".to_owned()).and_then(|data| save_download(&name, data)))
        });
        web.create_pdf(None, &handler);
    }

    fn print(&self, title: &str) {
        let Some(web) = self.web() else { return };
        let controller = UIPrintInteractionController::sharedPrintController(self.mtm);
        let info = UIPrintInfo::printInfo(self.mtm);
        info.setJobName(&NSString::from_str(title));
        controller.setPrintInfo(Some(&info));
        controller.setPrintFormatter(Some(&web.viewPrintFormatter()));
        // SAFETY: main thread (marker); a null completion handler is allowed.
        unsafe { controller.presentAnimated_completionHandler(true, std::ptr::null_mut()) };
    }

    fn device_scale(&self) -> f64 {
        self.web().map_or(1., |web| web.scroll_view().zoomScale() * web.page_zoom() * web.contentScaleFactor())
    }

    /// WKWebView on iOS draws only the visible page, so a full page (or none named) is that.
    fn snapshot_png(&self, area: Option<SnapshotArea>, done: impl Fn(Option<Retained<NSData>>) + 'static) {
        let Some(web) = self.web() else { return done(None) };
        // SAFETY: main thread (marker); plain getters and setters on a live view and a fresh
        // configuration; WebKit copies the block and passes an image or null for the call's duration.
        unsafe {
            let config = WKSnapshotConfiguration::new(self.mtm);
            if let Some(SnapshotArea::Rect { x, y, width, height }) = area {
                let scale = web.scroll_view().zoomScale() * web.page_zoom();
                let top = web.scroll_view().adjustedContentInset().top;
                config.setRect(CGRect::new(CGPoint::new(x * scale, top + y * scale), CGSize::new(width * scale, height * scale)));
            }
            config.setAfterScreenUpdates(true);
            let handler = RcBlock::new(move |image: *mut UIImage, _: *mut NSError| done(image.as_ref().and_then(|image| image.png_representation())));
            web.take_snapshot(Some(&config), &handler);
        }
    }

    pub(crate) fn apply_content(self: &Rc<Self>) {
        let props = self.props.borrow().clone();
        let (styles, zaps, user) = {
            let built = self.built.borrow();
            let Some(built) = built.as_ref() else { return };
            if built.level == ShieldLevel::Lockdown {
                return;
            }
            let zaps = shield::lists::compile_zaps(props.zaps.iter().map(|(h, s)| (h.as_str(), s.as_str()))).unwrap_or_default();
            let sheets: Vec<(String, String)> = props.theme_styles.iter().chain(&props.styles).cloned().collect();
            let user = page_scripts::site_scripts(&props.site_scripts, &built.levels);
            (
                (built.styles.as_ref() != Some(&sheets)).then_some(sheets),
                (built.zaps.as_ref() != Some(&zaps)).then_some(zaps),
                (built.user_scripts.as_ref() != Some(&user)).then_some(user),
            )
        };
        if let Some(user) = user {
            let mut built = self.built.borrow_mut();
            let Some(built) = built.as_mut() else { return };
            // SAFETY: main thread (marker); each script is the user's own, at document start in the
            // main frame of its host only, in a world of its own apart from the page and the shell.
            built.user_script_list = user
                .iter()
                .map(|(_, source)| unsafe {
                    let world = WKContentWorld::worldWithName(&NSString::from_str(page_scripts::SITE_SCRIPT_WORLD), self.mtm);
                    WKUserScript::initWithSource_injectionTime_forMainFrameOnly_inContentWorld(
                        WKUserScript::alloc(self.mtm),
                        &NSString::from_str(source),
                        WKUserScriptInjectionTime::AtDocumentStart,
                        true,
                        &world,
                    )
                })
                .collect();
            built.user_scripts = Some(user);
            crate::ext_view::install_scripts(built, self.mtm);
        }
        if let Some(sheets) = styles {
            let mut built = self.built.borrow_mut();
            let Some(built) = built.as_mut() else { return };
            // SAFETY: main thread (marker); the script is a start-of-document user script in the shell's
            // isolated world for the main frame only, holding the style sheets as JS string literals.
            built.site_script = page_scripts::site_styles_script(&sheets).map(|source| unsafe {
                let world = WKContentWorld::defaultClientWorld(self.mtm);
                WKUserScript::initWithSource_injectionTime_forMainFrameOnly_inContentWorld(
                    WKUserScript::alloc(self.mtm),
                    &NSString::from_str(&source),
                    WKUserScriptInjectionTime::AtDocumentStart,
                    true,
                    &world,
                )
            });
            crate::ext_view::install_scripts(built, self.mtm);
            built.styles = Some(sheets);
        }
        if let Some(zaps) = zaps {
            self.apply_zaps(zaps);
        }
    }

    fn apply_zaps(self: &Rc<Self>, zaps: String) {
        if let Some(built) = self.built.borrow_mut().as_mut() {
            built.zaps = Some(zaps.clone());
        }
        if zaps.is_empty() {
            return self.use_zaps(&zaps, None);
        }
        if let Some(list) = ZAP_LISTS.with(|l| l.borrow().get(&zaps).cloned()) {
            return self.use_zaps(&zaps, Some(list));
        }
        // SAFETY: main thread (marker); the default store exists in an app container.
        let Some(store) = (unsafe { WKContentRuleListStore::defaultStore(self.mtm) }) else { return };
        let this = Rc::downgrade(self);
        let key = zaps.clone();
        let done = RcBlock::new(move |list: *mut WKContentRuleList, _error: *mut NSError| {
            // SAFETY: WebKit passes a valid rule list or null, retained for the duration of the call.
            let Some(list) = (unsafe { Retained::retain(list) }) else { return };
            ZAP_LISTS.with(|l| {
                let mut lists = l.borrow_mut();
                if lists.len() >= ZAP_LISTS_KEPT {
                    lists.clear();
                }
                lists.insert(key.clone(), list.clone());
            });
            if let Some(inner) = this.upgrade() {
                inner.use_zaps(&key, Some(list));
            }
        });
        let id = NSString::from_str(&format!("tarn.zaps.{:016x}", fnv(&zaps)));
        // SAFETY: main thread; the arguments are valid and WebKit copies the block.
        unsafe { store.compileContentRuleListForIdentifier_encodedContentRuleList_completionHandler(Some(&id), Some(&NSString::from_str(&zaps)), Some(&done)) };
    }

    fn use_zaps(&self, zaps: &str, list: Option<Retained<WKContentRuleList>>) {
        let mut built = self.built.borrow_mut();
        let Some(built) = built.as_mut().filter(|b| b.zaps.as_deref() == Some(zaps)) else { return };
        // SAFETY: main thread; the controller belongs to this view and takes effect from the next load.
        unsafe {
            if let Some(old) = built.zap_list.take() {
                built.controller.removeContentRuleList(&old);
            }
            if let Some(list) = &list {
                built.controller.addContentRuleList(list);
            }
        }
        built.zap_list = list;
    }
}
