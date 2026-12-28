// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::Duration;

#[cfg(target_os = "ios")]
use nsh_core::prelude::blocking;
use nsh_core::prelude::{run_on_main_thread, timer};
#[cfg(target_os = "ios")]
use tarn_mobile_ios::system;
use url::Url;

#[cfg(not(target_os = "ios"))]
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

/// A build for no phone keeps no key and sends nothing.
#[cfg(not(target_os = "ios"))]
pub static ASSISTANT: tarn_nsh_shared::assistant::Platform = tarn_nsh_shared::assistant::Platform {
    secrets: &Unavailable,
    transport: || std::sync::Arc::new(Unavailable),
    keyring: "this build's secret store",
    ollama_gap: Some("This build has no network transport."),
    on_device: None,
    link_preview: false,
};

#[cfg(not(target_os = "ios"))]
#[derive(Debug)]
struct Unavailable;

#[cfg(not(target_os = "ios"))]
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

#[cfg(not(target_os = "ios"))]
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

/// A build for no phone has no calendar to read.
#[cfg(not(target_os = "ios"))]
pub static CALENDAR: tarn_nsh_shared::calendar::Source = tarn_nsh_shared::calendar::Source {
    access: || browser_core::calendar::Access::Unavailable,
    request: |done| done(false),
    events: |_, _| Vec::new(),
    utc_offset: |_| 0,
    denied: "",
};

const SPEECH_POLL: Duration = Duration::from_millis(100);

pub async fn share(url: String) -> bool {
    run_on_main_thread(move || system::share(&url)).await.unwrap_or(false)
}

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

/// The sync folder (threat model S19): a security-scoped bookmark on iOS, a path in a
/// build for no phone.
pub mod folders {
    #[cfg(target_os = "ios")]
    pub use tarn_mobile_ios::folders::{Dir, pick, picked};

    #[cfg(not(target_os = "ios"))]
    pub use host::*;

    #[cfg(not(target_os = "ios"))]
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

/// Translates `texts` with the language packs already on the device; nothing is downloaded.
pub async fn translate(texts: Vec<String>, source: String, target: String) -> Result<Vec<String>, engine::translation::TranslateError> {
    use engine::translation::TranslateError;
    #[cfg(target_os = "ios")]
    return blocking(move || system::translate(&texts, &source, &target)).await.unwrap_or(Err(TranslateError::Failed));
    #[cfg(not(target_os = "ios"))]
    {
        let _ = (texts, source, target);
        Err(TranslateError::Failed)
    }
}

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
/// Whether the device shows a link from another app in a window of its own: an iPad.
/// UIKit answers only on the main thread.
pub async fn mini_windows() -> bool {
    #[cfg(target_os = "ios")]
    return run_on_main_thread(system::mini_windows).await.unwrap_or(false);
    #[cfg(not(target_os = "ios"))]
    false
}

/// Reads a `.tarnspace` file the system opened Tarn with (`next_open_files`).
pub fn read_space_file(path: &std::path::Path) -> Result<Vec<browser_core::space_share::Shared>, &'static str> {
    #[cfg(target_os = "ios")]
    return system::read_opened(path);
    #[cfg(not(target_os = "ios"))]
    browser_core::space_share::read_file(path)
}

/// The memory pressure the system reported since the last call, and whether it saves power.
pub async fn device_state() -> (browser_core::settings::Pressure, bool) {
    run_on_main_thread(system::device_state).await.unwrap_or_default()
}

/// Whether the system is dark, asked of iOS; elsewhere the chrome never leaves the system's look.
pub async fn system_dark() -> Option<bool> {
    #[cfg(target_os = "ios")]
    return run_on_main_thread(system::is_dark).await.ok().flatten();
    #[cfg(not(target_os = "ios"))]
    None
}

#[cfg(target_os = "ios")]
pub use tarn_mobile_ios::tarn_ext as ext;

#[cfg(not(target_os = "ios"))]
pub use crate::device::ext;
pub use crate::device::{BACKING, LISTENS, PICTURE_IN_PICTURE, RECEIVES_LINKS, SAVES_PDF};

pub type Transport = crate::device::Transport<<crate::data::Data as crate::data::Platform>::Device>;
