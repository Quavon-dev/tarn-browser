// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::Duration;

use browser_core::github::{FetchError, Hop, Reply};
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
};

#[cfg(target_os = "android")]
pub static ASSISTANT: tarn_nsh_shared::assistant::Platform = tarn_nsh_shared::assistant::Platform {
    secrets: &tarn_mobile_android::Keystore,
    transport: || std::sync::Arc::new(tarn_mobile_android::HostTransport),
    keyring: "the Android Keystore",
    ollama_gap: Some("Android sends assistant requests over HTTPS only, and Ollama answers over plain HTTP."),
    on_device: None,
};

/// A build for neither phone keeps no key and sends nothing.
#[cfg(not(any(target_os = "ios", target_os = "android")))]
pub static ASSISTANT: tarn_nsh_shared::assistant::Platform = tarn_nsh_shared::assistant::Platform {
    secrets: &Unavailable,
    transport: || std::sync::Arc::new(Unavailable),
    keyring: "this build's secret store",
    ollama_gap: Some("This build has no network transport."),
    on_device: None,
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

pub fn stop_speaking() {
    drop(run_on_main_thread(system::stop_speaking));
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
