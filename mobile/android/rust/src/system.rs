// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

/// Deletes a persistent store; whether it is gone or saved as due at the next launch. On the main thread.
pub fn delete_store(uuid: &str) -> bool {
    crate::data::canonical_uuid(uuid).is_some_and(|uuid| crate::host::call_bool("deleteStore", &uuid))
}

pub fn share(url: &str) -> bool {
    crate::host::call_bool("share", url)
}

pub fn share_file(path: &std::path::Path) -> bool {
    path.to_str().is_some_and(|path| crate::host::call_bool("shareFile", path))
}

pub fn speak(text: &str) -> bool {
    crate::host::call_string("speak", text)
}

pub fn speech_started() -> Option<bool> {
    match crate::host::call_int("speechState") {
        Some(0) => None,
        state => Some(state == Some(1)),
    }
}

/// Asks the device's owner with biometrics or the screen lock; the check's number for
/// `owner_answer`, or 0 when it could not start.
pub fn confirm_owner(reason: &str) -> u64 {
    crate::host::call_string_int("confirmOwner", reason).and_then(|n| u64::try_from(n).ok()).unwrap_or(0)
}

/// `None` while check `request` runs; a newer check refuses it.
pub fn owner_answer(request: u64) -> Option<bool> {
    match crate::host::call_string_int("ownerState", &request.to_string()) {
        Some(0) => None,
        state => Some(state == Some(1)),
    }
}

/// The memory pressure the system reported since the last call, from `onTrimMemory`, and whether Battery Saver is on.
pub fn device_state() -> (browser_core::settings::Pressure, bool) {
    use browser_core::settings::Pressure;
    let state = crate::host::call_int("deviceState").unwrap_or(0);
    let pressure = match state & 3 {
        2 => Pressure::Critical,
        1 => Pressure::Warning,
        _ => Pressure::Normal,
    };
    (pressure, state & 4 != 0)
}

pub fn release_free() {
    #[cfg(target_os = "android")]
    {
        const M_PURGE: std::ffi::c_int = -101;
        unsafe extern "C" {
            fn mallopt(param: std::ffi::c_int, value: std::ffi::c_int) -> std::ffi::c_int;
        }
        // SAFETY: bionic's mallopt(M_PURGE) only returns unused memory to the system (API 28) and may be called from any thread.
        unsafe { mallopt(M_PURGE, 0) };
    }
}

pub fn stop_speaking() {
    crate::host::call_string("stopSpeaking", "");
}

pub fn pause_speaking() {
    crate::host::call_string("pauseSpeaking", "");
}

pub fn resume_speaking() {
    crate::host::call_string("resumeSpeaking", "");
}

pub fn fetch(url: &str, max: u64) -> crate::host::Fetched {
    use browser_core::github::{CONNECT_TIMEOUT_SECS, TIMEOUT_SECS, USER_AGENT};
    crate::host::fetch(url, max, USER_AGENT, CONNECT_TIMEOUT_SECS * 1000, TIMEOUT_SECS * 1000)
}

/// Whether pages translate here: Android 12 and later, with the system's translator and WebView's script worlds.
pub fn translates() -> bool {
    crate::host::call_int("translates") == Some(1)
}

pub fn preferred_languages() -> Vec<String> {
    crate::host::call_text("preferredLanguages", &[]).map(|tags| tags.split(',').filter(|t| !t.is_empty()).map(str::to_owned).collect()).unwrap_or_default()
}

pub fn language_name(code: &str) -> String {
    crate::host::call_text("languageName", &[code]).unwrap_or_else(|| code.to_owned())
}

/// Starts translating `texts` (a JSON array) with an installed language pair; the request to poll.
pub fn start_translation(texts: &str, source: &str, target: &str) -> Option<String> {
    crate::host::call_text("startTranslation", &[texts, source, target])
}

/// `None` while `request` runs, then its answer as `engine::translation::parse` reads it.
pub fn translation(request: &str) -> Option<String> {
    crate::host::call_text("translation", &[request])
}

/// The next link another app handed Tarn (`ACTION_VIEW`), if one waits.
pub fn take_link() -> Option<String> {
    let read = |env: &mut jni::JNIEnv<'_>, value: jni::objects::JValueOwned<'_>| -> jni::errors::Result<Option<String>> {
        let object = value.l()?;
        if object.is_null() { Ok(None) } else { Ok(Some(env.get_string(&jni::objects::JString::from(object))?.into())) }
    };
    crate::host::throwing("takeLink", "()Ljava/lang/String;", |_| Ok(Vec::new()), read).ok().flatten()
}

/// Reads a `.tarnspace` file another app opened Tarn with: `BrowserActivity` copied its content into
/// the app's cache for this one read, so the copy goes.
pub fn read_opened(path: &std::path::Path) -> Result<Vec<browser_core::space_share::Shared>, &'static str> {
    let read = browser_core::space_share::read_file(path);
    std::fs::remove_file(path).ok();
    read
}

/// Whether the device is a tablet, where a link from another app may open in a mini window
/// (`MiniActivity`).
pub fn mini_windows() -> bool {
    crate::host::call_int("miniWindows") == Some(1)
}

/// Starts the renderer of the store's WebView profile ahead of its first page.
pub fn warm_up(store: &str) {
    crate::host::call_string("warmUp", store);
}

/// Shows the wallpaper behind the window while the See-through window look asks for it.
pub fn set_see_through(on: bool) {
    crate::host::call_string("setSeeThrough", if on { "on" } else { "" });
}

/// Chooses the launcher entry with the original icon, or the one with Tarn's own; Android switches
/// it once the user leaves Tarn.
pub fn set_app_icon(original: bool) {
    crate::host::call_string("setAppIcon", if original { "original" } else { "" });
}
