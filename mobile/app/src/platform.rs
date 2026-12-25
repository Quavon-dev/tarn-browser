// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::Duration;

use browser_core::github::{FetchError, Hop, Reply};
#[cfg(target_os = "ios")]
use nsh_core::prelude::blocking;
use nsh_core::prelude::{run_on_main_thread, timer};
#[cfg(target_os = "android")]
use tarn_mobile_android::system;
#[cfg(target_os = "ios")]
use tarn_mobile_ios::system;
use url::Url;

#[cfg(not(any(target_os = "ios", target_os = "android")))]
mod system {
    use std::cell::RefCell;

    thread_local! {
        pub static SPOKEN: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    }

    pub fn share(_: &str) -> bool {
        false
    }

    pub fn speak(text: &str) -> bool {
        SPOKEN.with(|s| s.borrow_mut().push(text.to_owned()));
        true
    }

    pub fn speech_started() -> Option<bool> {
        Some(true)
    }

    pub fn stop_speaking() {
        SPOKEN.with(|s| s.borrow_mut().clear());
    }

    pub fn pause_speaking() {}

    pub fn resume_speaking() {}

    pub fn confirm_owner(_: &str) -> u64 {
        0
    }

    pub fn owner_answer(_: u64) -> Option<bool> {
        Some(false)
    }

    pub fn fetch(_: &str, _: u64) -> Result<(u16, Option<String>, Vec<u8>), String> {
        Err("This build has no network transport.".to_owned())
    }

    pub fn device_state() -> (browser_core::settings::Pressure, bool) {
        Default::default()
    }
}

#[cfg(all(target_os = "ios", feature = "foundation-models"))]
const ON_DEVICE: Option<(&dyn ai::LocalModel, &str)> = Some((&engine::foundation_models::FoundationModel, browser_core::assistant::settings::ON_DEVICE));

#[cfg(all(target_os = "ios", not(feature = "foundation-models")))]
const ON_DEVICE: Option<(&dyn ai::LocalModel, &str)> = None;

#[cfg(target_os = "ios")]
pub static ASSISTANT: tarn_nsh_shared::assistant::Platform = tarn_nsh_shared::assistant::Platform {
    secrets: &ai::secrets::Keyring,
    transport: || std::sync::Arc::new(ai::UreqTransport),
    keyring: "the Keychain on this device",
    ollama_gap: Some("Ollama does not run on iOS."),
    on_device: ON_DEVICE,
    link_preview: true,
};

#[cfg(target_os = "android")]
pub static ASSISTANT: tarn_nsh_shared::assistant::Platform = tarn_nsh_shared::assistant::Platform {
    secrets: &tarn_mobile_android::Keystore,
    transport: || std::sync::Arc::new(tarn_mobile_android::HostTransport),
    keyring: "the Android Keystore",
    ollama_gap: Some("Android sends assistant requests over HTTPS only, and Ollama answers over plain HTTP."),
    on_device: None,
    link_preview: true,
};

/// A build for neither phone keeps no key and sends nothing.
#[cfg(not(any(target_os = "ios", target_os = "android")))]
pub static ASSISTANT: tarn_nsh_shared::assistant::Platform = tarn_nsh_shared::assistant::Platform {
    secrets: &Unavailable,
    transport: || std::sync::Arc::new(Unavailable),
    keyring: "this build's secret store",
    ollama_gap: Some("This build has no network transport."),
    on_device: None,
    link_preview: false,
};

#[cfg(not(any(target_os = "ios", target_os = "android")))]
#[derive(Debug)]
struct Unavailable;

#[cfg(not(any(target_os = "ios", target_os = "android")))]
impl ai::Secrets for Unavailable {
    fn get(&self, _: &str, _: &str) -> Result<Option<String>, ai::AiError> {
        Err(ai::AiError::Secrets("this build has none".into()))
    }

    fn set(&self, _: &str, _: &str, _: &str) -> Result<(), ai::AiError> {
        Err(ai::AiError::Secrets("this build has none".into()))
    }

    fn delete(&self, _: &str, _: &str) -> Result<(), ai::AiError> {
        Ok(())
    }
}

#[cfg(not(any(target_os = "ios", target_os = "android")))]
impl ai::Transport for Unavailable {
    fn post<'a>(
        &self,
        _: &str,
        _: &[(&str, &str)],
        _: &[u8],
        _: u64,
        _: &'a std::sync::atomic::AtomicBool,
    ) -> Result<ai::transport::Response<'a>, ai::AiError> {
        Err(ai::AiError::Network("This build has no network transport.".into()))
    }
}

#[cfg(target_os = "ios")]
pub static CALENDAR: tarn_nsh_shared::calendar::Source = tarn_nsh_shared::calendar::Source {
    access: tarn_mobile_ios::calendar::access,
    request: tarn_mobile_ios::calendar::request,
    events: tarn_mobile_ios::calendar::events,
    utc_offset: tarn_mobile_ios::calendar::utc_offset,
    denied: "Tarn may not read your calendar. Allow it in Settings › Privacy & Security › Calendars.",
};

#[cfg(target_os = "android")]
pub static CALENDAR: tarn_nsh_shared::calendar::Source = tarn_nsh_shared::calendar::Source {
    access: tarn_mobile_android::calendar::access,
    request: tarn_mobile_android::calendar::request,
    events: tarn_mobile_android::calendar::events,
    utc_offset: tarn_mobile_android::calendar::utc_offset,
    denied: "Tarn may not read your calendar. Allow it in Settings › Apps › Tarn › Permissions.",
};

/// A build for neither phone has no calendar to read.
#[cfg(not(any(target_os = "ios", target_os = "android")))]
pub static CALENDAR: tarn_nsh_shared::calendar::Source = tarn_nsh_shared::calendar::Source {
    access: || browser_core::calendar::Access::Unavailable,
    request: |done| done(false),
    events: |_, _| Vec::new(),
    utc_offset: |_| 0,
    denied: "",
};

pub struct Transport;

impl Hop for Transport {
    fn request(&self, url: &Url, max: u64) -> Result<Reply, FetchError> {
        if url.scheme() != "https" {
            return Err(FetchError::Refused("only HTTPS is allowed".into()));
        }
        let (status, location, body) = system::fetch(url.as_str(), max).map_err(FetchError::Failed)?;
        if body.len() as u64 > max {
            return Err(FetchError::Failed("The answer is too large.".into()));
        }
        Ok(Reply { status, location, body })
    }
}

const SPEECH_POLL: Duration = Duration::from_millis(100);

pub async fn share(url: String) -> bool {
    run_on_main_thread(move || system::share(&url)).await.unwrap_or(false)
}

#[cfg(target_os = "android")]
pub async fn share_file(path: std::path::PathBuf) -> bool {
    run_on_main_thread(move || system::share_file(&path)).await.unwrap_or(false)
}

#[cfg(not(target_os = "android"))]
pub async fn share_file(path: std::path::PathBuf) -> bool {
    if !cfg!(target_os = "ios") {
        return false;
    }
    match Url::from_file_path(&path) {
        Ok(url) => share(url.to_string()).await,
        Err(()) => false,
    }
}

pub async fn speak(text: String) -> bool {
    if !run_on_main_thread(move || system::speak(&text)).await.unwrap_or(false) {
        return false;
    }
    loop {
        match run_on_main_thread(system::speech_started).await.unwrap_or(Some(false)) {
            Some(started) => return started,
            None => timer(SPEECH_POLL).await,
        }
    }
}

/// Asks the device's owner to confirm with biometrics or the device passcode; `reason` completes
/// "Tarn is trying to …" where the system shows it.
pub async fn confirm_owner(reason: String) -> bool {
    let request = run_on_main_thread(move || system::confirm_owner(&reason)).await.unwrap_or(0);
    if request == 0 {
        return false;
    }
    loop {
        match run_on_main_thread(move || system::owner_answer(request)).await.unwrap_or(Some(false)) {
            Some(ok) => return ok,
            None => timer(SPEECH_POLL).await,
        }
    }
}

/// The sync folder (threat model S19): a security-scoped bookmark on iOS, a Storage Access
/// Framework tree on Android, a path in a build for neither phone.
pub mod folders {
    #[cfg(target_os = "ios")]
    pub use tarn_mobile_ios::folders::{Dir, pick, picked};

    #[cfg(target_os = "android")]
    pub use tarn_mobile_android::folders::{Dir, pick, picked, release};

    #[cfg(target_os = "ios")]
    pub fn release(_: &str) {}

    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    pub use host::*;

    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    mod host {
        use std::io;

        use browser_core::sync::{FsDir, SyncDir};

        pub struct Dir(FsDir);

        impl Dir {
            pub fn new(folder: &str) -> io::Result<Self> {
                std::fs::create_dir_all(folder)?;
                Ok(Dir(FsDir(folder.into())))
            }

            pub fn name(&self) -> io::Result<String> {
                Ok(self.0.0.display().to_string())
            }

            pub fn packed(&self) -> io::Result<Vec<u8>> {
                browser_core::ext_package::zip_folder(&self.0.0).map_err(io::Error::other)
            }
        }

        impl SyncDir for Dir {
            fn list(&self) -> io::Result<Vec<String>> {
                self.0.list()
            }

            fn read(&self, name: &str) -> io::Result<Vec<u8>> {
                self.0.read(name)
            }

            fn write_atomic(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
                self.0.write_atomic(name, bytes)
            }
        }

        pub fn pick() -> u64 {
            0
        }

        pub fn picked(_: u64) -> Option<Option<String>> {
            Some(None)
        }

        pub fn release(_: &str) {}
    }
}

/// Lets the user pick the sync folder; what `folders::Dir::new` reaches it with, or `None`.
pub async fn pick_folder() -> Option<String> {
    let request = run_on_main_thread(folders::pick).await.unwrap_or(0);
    if request == 0 {
        return None;
    }
    loop {
        match run_on_main_thread(move || folders::picked(request)).await.unwrap_or(Some(None)) {
            Some(folder) => return folder,
            None => timer(SPEECH_POLL).await,
        }
    }
}

pub fn stop_speaking() {
    drop(run_on_main_thread(system::stop_speaking));
}

pub fn pause_speaking() {
    drop(run_on_main_thread(system::pause_speaking));
}

pub fn resume_speaking() {
    drop(run_on_main_thread(system::resume_speaking));
}

/// Whether a page saves straight to a PDF; Android's WebView prints only through the system dialog
/// (`docs/mobile-plan.md`).
pub const SAVES_PDF: bool = !cfg!(target_os = "android");

/// Whether a page's video can float in Picture in Picture; Android's WebView cannot (`docs/mobile-plan.md`).
pub const PICTURE_IN_PICTURE: bool = !cfg!(target_os = "android");

/// Whether Tarn's Meet script can read a call's chat (S37): it must run in an isolated world, and
/// Android's WebView runs no script there on demand (`docs/mobile-plan.md`).
pub const MEET_CHAT: bool = !cfg!(target_os = "android");

/// What may show behind the chrome: the wallpaper on Android (`ShellActivity`); nothing behind a
/// full-screen iOS app (`docs/mobile-plan.md`).
pub const BACKING: browser_core::theme::Backing =
    if cfg!(target_os = "android") { browser_core::theme::Backing::Clear } else { browser_core::theme::Backing::Opaque };

/// Lets the wallpaper show behind the chrome, or not; only Android has one to show.
pub fn set_see_through(on: bool) {
    #[cfg(target_os = "android")]
    drop(run_on_main_thread(move || system::set_see_through(on)));
    #[cfg(not(target_os = "android"))]
    let _ = on;
}

/// Deletes a persistent website data store; whether it is gone, or on Android on the list the host
/// saved of the stores it deletes at the next launch.
pub async fn delete_store(uuid: String) -> bool {
    #[cfg(target_os = "ios")]
    {
        let asked = uuid.clone();
        if run_on_main_thread(move || tarn_mobile_ios::remove_store(&asked)).await.is_err() {
            return false;
        }
        loop {
            match tarn_mobile_ios::store_removed(&uuid) {
                Some(gone) => return gone,
                None => timer(SPEECH_POLL).await,
            }
        }
    }
    #[cfg(target_os = "android")]
    return run_on_main_thread(move || system::delete_store(&uuid)).await.unwrap_or(false);
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    {
        <crate::data::Data as browser_core::WebsiteData>::wipe_persistent(&uuid);
        true
    }
}

/// Starts a page process for the store's pages ahead of its first tab; only Android's WebView offers it.
pub fn warm_up(store: String) {
    #[cfg(target_os = "android")]
    drop(run_on_main_thread(move || system::warm_up(&store)));
    #[cfg(not(target_os = "android"))]
    let _ = store;
}

/// Whether pages translate on this device: iOS 26 in builds with the `translation` feature, or
/// Android 12 and later with the system's translator.
pub fn translates() -> bool {
    #[cfg(any(target_os = "ios", target_os = "android"))]
    return system::translates();
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    false
}

/// The user's preferred languages, first the one pages are translated into.
pub fn preferred_languages() -> Vec<String> {
    #[cfg(any(target_os = "ios", target_os = "android"))]
    return system::preferred_languages();
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    vec!["en".to_owned()]
}

/// `code`'s name in the user's language, such as "German" for `de`.
pub fn language_name(code: &str) -> String {
    #[cfg(any(target_os = "ios", target_os = "android"))]
    return system::language_name(code);
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    code.to_owned()
}

/// Translates `texts` with the language packs already on the device; nothing is downloaded.
pub async fn translate(texts: Vec<String>, source: String, target: String) -> Result<Vec<String>, engine::translation::TranslateError> {
    use engine::translation::TranslateError;
    #[cfg(target_os = "ios")]
    return blocking(move || system::translate(&texts, &source, &target)).await.unwrap_or(Err(TranslateError::Failed));
    #[cfg(target_os = "android")]
    {
        let (Ok(json), Some(source), Some(target)) =
            (serde_json::to_string(&texts), engine::translation::language(&source), engine::translation::language(&target))
        else {
            return Err(TranslateError::Failed);
        };
        let Some(request) = run_on_main_thread(move || system::start_translation(&json, &source, &target)).await.ok().flatten() else {
            return Err(TranslateError::Failed);
        };
        let deadline = std::time::Instant::now() + TRANSLATION_WAIT;
        while std::time::Instant::now() < deadline {
            let asked = request.clone();
            match run_on_main_thread(move || system::translation(&asked)).await {
                Ok(Some(answer)) => return engine::translation::parse(&answer),
                Ok(None) => timer(SPEECH_POLL).await,
                Err(_) => break,
            }
        }
        Err(TranslateError::Failed)
    }
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    {
        let _ = (texts, source, target);
        Err(TranslateError::Failed)
    }
}

/// Whether the device recognises speech on the device for the voice question (S41): iOS only.
pub const LISTENS: bool = cfg!(target_os = "ios");

pub fn listen() {
    #[cfg(target_os = "ios")]
    system::listen();
}

pub fn stop_listening() {
    #[cfg(target_os = "ios")]
    system::stop_listening();
}

/// What the recogniser reported since the last call.
pub fn take_heard() -> Vec<engine::listen::Heard> {
    #[cfg(target_os = "ios")]
    return system::take_heard();
    #[cfg(not(target_os = "ios"))]
    Vec::new()
}

/// Longer than the host's own limit on one batch, so its answer arrives first.
#[cfg(target_os = "android")]
const TRANSLATION_WAIT: Duration = Duration::from_secs(35);

/// Whether other apps hand Tarn web links: only on Android.
pub const RECEIVES_LINKS: bool = cfg!(target_os = "android");

/// The links other apps handed Tarn since the last call; only Android receives web links.
pub fn take_links() -> Vec<String> {
    #[cfg(target_os = "android")]
    return std::iter::from_fn(system::take_link).take(browser_core::incoming::MAX_INCOMING * 2).collect();
    #[cfg(not(target_os = "android"))]
    Vec::new()
}

/// Whether the device shows a link from another app in a window of its own: an iPad, or an
/// Android tablet. UIKit answers only on the main thread.
pub async fn mini_windows() -> bool {
    #[cfg(target_os = "ios")]
    return run_on_main_thread(system::mini_windows).await.unwrap_or(false);
    #[cfg(target_os = "android")]
    return system::mini_windows();
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    false
}

/// Shows the original icon in the launcher, or Tarn's own (`prefs::ORIGINAL_LOGO`); Android only until
/// the iOS bundle can declare the alternate icon (`docs/port-backlog.md`).
pub fn set_app_icon(original: bool) {
    #[cfg(target_os = "android")]
    drop(run_on_main_thread(move || system::set_app_icon(original)));
    #[cfg(not(target_os = "android"))]
    let _ = original;
}

/// Reads a `.tarnspace` file the system opened Tarn with (`next_open_files`).
pub fn read_space_file(path: &std::path::Path) -> Result<Vec<browser_core::space_share::Shared>, &'static str> {
    #[cfg(any(target_os = "ios", target_os = "android"))]
    return system::read_opened(path);
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    browser_core::space_share::read_file(path)
}

pub fn release_free() {
    #[cfg(target_os = "android")]
    system::release_free();
}

/// The memory pressure the system reported since the last call, and whether it saves power.
pub async fn device_state() -> (browser_core::settings::Pressure, bool) {
    run_on_main_thread(system::device_state).await.unwrap_or_default()
}

#[cfg(target_os = "android")]
pub use tarn_mobile_android::tarn_ext as ext;
#[cfg(target_os = "ios")]
pub use tarn_mobile_ios::tarn_ext as ext;

#[cfg(not(any(target_os = "ios", target_os = "android")))]
pub mod ext {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::rc::Rc;

    use engine::tarn_ext::{FrameNav, Resources, World, WorldScripts};

    pub type Gate = Rc<dyn Fn(&str, &str, &World, &FrameNav<'_>) -> Vec<usize>>;

    thread_local! {
        pub static GATE: RefCell<Option<Gate>> = RefCell::new(None);
        pub static SCRIPTS: RefCell<HashMap<String, Vec<Rc<WorldScripts>>>> = RefCell::new(HashMap::new());
        pub static RULES: RefCell<HashMap<String, Vec<(String, String)>>> = RefCell::new(HashMap::new());
        pub static SERVED: RefCell<HashMap<String, Resources>> = RefCell::new(HashMap::new());
        pub static LOADS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    }

    pub fn set_gate(gate: Gate) {
        GATE.with(|g| *g.borrow_mut() = Some(gate));
    }

    pub fn set_scripts(store_id: &str, worlds: Vec<Rc<WorldScripts>>) {
        SCRIPTS.with(|s| s.borrow_mut().insert(store_id.to_owned(), worlds));
    }

    pub fn set_rule_lists(store_id: &str, lists: Vec<(String, String)>) {
        LOADS.with(|l| l.borrow_mut().push(format!("rules {store_id}")));
        RULES.with(|r| r.borrow_mut().insert(store_id.to_owned(), lists));
    }

    pub fn hold_loads(store_id: &str, installs: std::collections::HashSet<String>) {
        LOADS.with(|l| l.borrow_mut().push(format!("hold {store_id} {}", installs.len())));
    }

    pub fn release_loads(store_id: &str) {
        LOADS.with(|l| l.borrow_mut().push(format!("release {store_id}")));
    }

    pub fn serve(store_id: &str, resources: Resources) {
        SERVED.with(|s| s.borrow_mut().insert(store_id.to_owned(), resources));
    }

    pub fn worlds_supported() -> bool {
        true
    }

    pub fn frame_event(_: &serde_json::Value) {}

    pub const COOKIES: bool = true;

    pub fn run_scripts(run: &engine::tarn_ext::ScriptRun) -> Vec<String> {
        engine::tarn_ext::run_scripts(run, "")
    }

    pub fn subframe_scripts(sources: &[String]) -> Vec<String> {
        engine::tarn_ext::subframe_scripts(sources, None)
    }
}

pub mod lists {
    use browser_core::site::Sets;
    use shield::Category;
    use shield::matcher::Matcher;

    pub const RULE_LISTS: bool = cfg!(target_os = "ios");

    #[cfg(target_os = "ios")]
    pub use tarn_mobile_ios::filter_lists::{commit, compile, discard, look_up, sets_live};

    #[cfg(not(target_os = "ios"))]
    pub fn look_up(_: &str, _: &str, _: usize) -> Result<(), String> {
        Err("no rule lists here".into())
    }

    #[cfg(not(target_os = "ios"))]
    pub fn compile(_: &str, _: &str, _: Vec<String>) -> Result<(), String> {
        Err("no rule lists here".into())
    }

    #[cfg(not(target_os = "ios"))]
    pub fn commit() {}

    #[cfg(not(target_os = "ios"))]
    pub fn discard() {}

    #[cfg(not(target_os = "ios"))]
    pub fn sets_live() -> Result<(), String> {
        Ok(())
    }

    pub fn install_matcher(matcher: Option<Matcher>) {
        #[cfg(target_os = "android")]
        tarn_mobile_android::install_filters(matcher);
        #[cfg(not(target_os = "android"))]
        drop(matcher);
    }

    pub fn install_sets(sets: Sets, keep: &[Category]) {
        #[cfg(target_os = "ios")]
        tarn_mobile_ios::filter_lists::install_sets(sets, keep.to_vec());
        #[cfg(target_os = "android")]
        tarn_mobile_android::install_sets(sets, keep);
        #[cfg(not(any(target_os = "ios", target_os = "android")))]
        drop((sets, keep));
    }
}
