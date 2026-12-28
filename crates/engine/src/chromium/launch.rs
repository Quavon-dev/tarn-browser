// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! How Chromium starts in every view: Tarn's switches, the ones it refuses and the preferences it
//! holds fixed.

use std::cell::Cell;
#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::Path;

use cef::*;

const SWITCHES: &[&str] = &[
    "disable-search-engine-choice-screen",
    "disable-background-networking",
    "disable-component-update",
    "disable-sync",
    "disable-breakpad",
    "disable-domain-reliability",
    "disable-client-side-phishing-detection",
    "disable-default-apps",
    "no-first-run",
    "no-default-browser-check",
    "no-pings",
    "metrics-recording-only",
    // CEF is no official Chrome build, so Chromium would run its stack-sampling profiler after each
    // start; it only feeds metrics, which Tarn never uploads.
    "disable-stack-profiler",
    // Tarn's runtime is the only extension runtime in Chromium tabs (S18); component extensions
    // such as the PDF viewer still load.
    "disable-extensions",
    // Chrome's print preview draws in a `chrome://print` frame, which no Chromium page may load
    // (`nav_policy::chromium_subframe_allowed`); printing opens the system's own dialog instead.
    "disable-print-preview",
];

/// Switches on Tarn's own argv that would turn off a sandbox, site isolation or web security, run
/// another program in front of a child, or open a debugging channel; Chromium passes some of the
/// browser's switches on to every child process. Removed even
/// though `command_line_args_disabled` already drops argv, should a CEF update stop doing so.
pub(super) const REFUSED: &[&str] = &[
    "no-sandbox",
    "disable-gpu-sandbox",
    "single-process",
    "disable-web-security",
    "ignore-certificate-errors",
    "disable-site-isolation-trials",
    "renderer-cmd-prefix",
    "utility-cmd-prefix",
    "gpu-launcher",
    "browser-subprocess-path",
    "remote-debugging-port",
    "remote-debugging-pipe",
];

/// Chromium preferences Tarn holds fixed, by dotted path. CEF's preference API refuses them at run
/// time, so they are written before Chromium starts. Permissions that ask default to "block", so Chrome
/// never asks or counts dismissals, and device choosers (USB, HID, serial, Bluetooth) never open.
/// Location alone is asked for, through Tarn's prompt (`location`).
const LOCKED: &[(&str, i64)] = &[
    ("profile.cookie_controls_mode", 1),
    ("net.network_prediction_options", 2),
    ("profile.default_content_setting_values.geolocation", 3),
    ("profile.default_content_setting_values.notifications", 2),
    ("profile.default_content_setting_values.media_stream_camera", 2),
    ("profile.default_content_setting_values.media_stream_mic", 2),
    ("profile.default_content_setting_values.usb_guard", 2),
    ("profile.default_content_setting_values.hid_guard", 2),
    ("profile.default_content_setting_values.serial_guard", 2),
    ("profile.default_content_setting_values.bluetooth_guard", 2),
    ("profile.default_content_setting_values.bluetooth_scanning", 2),
    ("profile.default_content_setting_values.midi_sysex", 2),
    ("profile.default_content_setting_values.automatic_downloads", 2),
    ("profile.default_content_setting_values.file_system_write_guard", 2),
    ("profile.default_content_setting_values.window_placement", 2),
    ("profile.default_content_setting_values.local_fonts", 2),
    ("profile.default_content_setting_values.idle_detection", 2),
    ("profile.default_content_setting_values.clipboard", 2),
    ("profile.default_content_setting_values.sensors", 2),
    ("profile.default_content_setting_values.storage_access", 2),
    ("profile.default_content_setting_values.ar", 2),
    ("profile.default_content_setting_values.vr", 2),
    ("profile.default_content_setting_values.local_network_access", 2),
    ("profile.default_content_setting_values.local_network", 2),
    ("profile.default_content_setting_values.loopback_network", 2),
];

/// Held off like `LOCKED`: a way past certificate errors other than Tarn's, Chrome's download
/// bubble, as Tarn lists downloads itself, Chromium's requests to Google about downloads and after a
/// page fails to load, and Chrome's form history and address and card autofill, as the WebKit
/// clients keep none. Outside macOS also the spelling check, whose dictionary comes from Google.
const OFF: &[&str] = &[
    "ssl.error_override_allowed",
    "download_bubble.partial_view_enabled",
    "alternate_error_pages.enabled",
    "safebrowsing.enabled",
    "autofill.profile_enabled",
    "autofill.credit_card_enabled",
    #[cfg(not(target_os = "macos"))]
    "browser.enable_spellchecking",
];

const DICTIONARIES: &str = "spellcheck.dictionaries";
const OLD_DICTIONARY: &str = "spellcheck.dictionary";

/// `preferences` with every `LOCKED` and `OFF` value set and no site's own yes to location;
/// unreadable preferences start fresh, as Chromium itself would.
fn lock_preferences(preferences: &str) -> String {
    let mut prefs = serde_json::from_str::<serde_json::Value>(preferences).ok().filter(serde_json::Value::is_object).unwrap_or_else(|| serde_json::json!({}));
    let values = LOCKED.iter().map(|(path, v)| (*path, serde_json::Value::from(*v))).chain(OFF.iter().map(|path| (*path, false.into())));
    let values = values.chain([("profile.content_settings.exceptions.geolocation", serde_json::json!({}))]);
    // Chromium fetches the dictionaries listed even with its spelling check off, and moves the older
    // setting for one, which starts as the system's language, into an empty list.
    let dictionaries = [(DICTIONARIES, serde_json::json!([])), (OLD_DICTIONARY, "".into())];
    let values = values.chain(dictionaries.into_iter().filter(|_| cfg!(not(target_os = "macos"))));
    for (path, value) in values {
        let (parents, leaf) = path.rsplit_once('.').expect("a dotted path");
        let mut node = &mut prefs;
        for key in parents.split('.') {
            let object = node.as_object_mut().expect("an object");
            node = object.entry(key).or_insert_with(|| serde_json::json!({}));
            if !node.is_object() {
                *node = serde_json::json!({});
            }
        }
        node.as_object_mut().expect("an object").insert(leaf.into(), value);
    }
    prefs.to_string()
}

/// Writes Tarn's locked preferences into the Chromium profile at `profile` before Chromium opens it.
pub(crate) fn lock_profile(profile: &Path) -> bool {
    let file = profile.join("Preferences");
    let current = match std::fs::read_to_string(&file) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(_) => return false,
    };
    let staged = profile.join("Preferences.tarn");
    let (mut dir, mut options) = (std::fs::DirBuilder::new(), std::fs::OpenOptions::new());
    #[cfg(unix)]
    {
        dir.mode(0o700);
        options.mode(0o600);
    }
    dir.recursive(true).create(profile).is_ok()
        && options
            .write(true)
            .create(true)
            .truncate(true)
            .open(&staged)
            .and_then(|mut f| std::io::Write::write_all(&mut f, lock_preferences(&current).as_bytes()).and_then(|()| f.sync_all()))
            .and_then(|()| std::fs::rename(&staged, &file))
            .is_ok()
}

/// Whether Chromium knows every locked preference and holds it at Tarn's value in the profile of
/// `context`; one it renamed or dropped would otherwise be lost without a sign.
pub(crate) fn preferences_hold(context: &RequestContext) -> bool {
    let holds = |path: &str, wanted: &dyn Fn(&Value) -> bool| {
        let held = context.preference(Some(&CefString::from(path))).is_some_and(|v| wanted(&v));
        if !held {
            eprintln!("tarn: Chromium does not hold the preference {path}");
        }
        held
    };
    LOCKED.iter().all(|(path, wanted)| holds(path, &|v| i64::from(v.int()) == *wanted))
        && OFF.iter().all(|path| holds(path, &|v| v.get_type() == ValueType::BOOL && v.bool() == 0))
        && (cfg!(target_os = "macos")
            || holds(DICTIONARIES, &|v| v.list().is_some_and(|l| l.size() == 0))
                && holds(OLD_DICTIONARY, &|v| v.get_type() == ValueType::STRING && CefString::from(&v.string()).to_string().is_empty()))
}

thread_local! {
    /// Whether the user allowed Chromium's time check with Google (`set_google_time_check`).
    static GOOGLE_TIME: Cell<bool> = const { Cell::new(false) };
    /// Whether pages may use WebAuthn (`set_passkeys_at_start`).
    static PASSKEYS: Cell<bool> = const { Cell::new(true) };
}

/// Sets whether Chromium may check the time with `clients2.google.com`; read when Chromium starts.
/// Its AI Mode check with `www.google.com`, which carries the user's language and country, is
/// always off.
pub fn set_google_time_check(allowed: bool) {
    GOOGLE_TIME.set(allowed);
}

/// Gives the offscreen Chromium of the Rune shell (`crate::osr`) the same command line as Tarn's
/// own: the refused switches removed, Tarn's quiet switches, the disk cache under `root` and the
/// requests to Google turned off.
pub(crate) fn quiet_command_line(line: &mut CommandLine, root: &str) {
    for switch in REFUSED {
        line.remove_switch(Some(&CefString::from(*switch)));
    }
    tune(line, root);
    if cfg!(not(target_os = "macos")) {
        let name = CefString::from("enable-features");
        let value = format!("{},OverlayScrollbar", CefString::from(&line.switch_value(Some(&name))));
        line.append_switch_with_value(Some(&name), Some(&CefString::from(value.as_str())));
    }
}

/// Deletes the usage records an earlier version let Chromium keep under `root`; before Chromium starts.
pub(crate) fn drop_usage_records(root: &Path) {
    if let Err(e) = std::fs::remove_dir_all(root.join("segmentation_platform"))
        && e.kind() != std::io::ErrorKind::NotFound
    {
        eprintln!("tarn: Chromium's old usage records could not be deleted: {e}");
    }
}

/// Adds Tarn's switches to a command line rid of the refused ones.
pub(super) fn tune(line: &mut CommandLine, root: &str) {
    for switch in SWITCHES {
        line.append_switch(Some(&CefString::from(*switch)));
    }
    system_location_only(line);
    // Chrome moves the disk cache of a profile under `~/Library/Application Support` to
    // `~/Library/Caches`, outside the folder a wipe deletes. With it, each profile's
    // cache is `<root>/<profile folder name>`, which on Windows is the profile folder.
    line.append_switch_with_value(Some(&CefString::from("disk-cache-dir")), Some(&CefString::from(root)));
    // CEF disables features of its own here, which Chromium's children need.
    let name = CefString::from("disable-features");
    let old = CefString::from(&line.switch_value(Some(&name))).to_string();
    let value = disabled_features(&old, GOOGLE_TIME.get());
    if value != old {
        line.append_switch_with_value(Some(&name), Some(&CefString::from(value.as_str())));
    }
    if !PASSKEYS.get() {
        line.append_switch_with_value(Some(&CefString::from("disable-blink-features")), Some(&CefString::from("WebAuth")));
    }
}

/// Sets whether pages may ask for a passkey or security key; read when Chromium starts, as CEF
/// has no per-view switch for WebAuthn.
pub fn set_passkeys_at_start(on: bool) {
    PASSKEYS.set(on);
}

/// CEF's `disable-features` list `old` with Tarn's: the requests to Google (the time check unless
/// `time_check`, the model Chrome's translation fetches with the first page and the question what
/// each form's fields are for) and, on Windows, the back-forward cache.
fn disabled_features(old: &str, time_check: bool) -> String {
    // With the back-forward cache a navigation moves the page into a new view, which Chrome
    // paints in its theme's new-tab colour: dark grey behind every page without a background
    // of its own. Without it a navigation keeps its view, and a page left is not kept in memory.
    let ours = [
        (cfg!(windows), "BackForwardCache"),
        (!time_check, "NetworkTimeServiceQuerying"),
        (true, "TranslateRankerQuery,TranslateRankerEnforcement,AutofillServerCommunication"),
        // Tarn uses none of its usage records.
        (true, "SegmentationPlatform,SegmentationPlatformUkmEngine"),
        // A page then asks for one kind of location, which `location` answers and takes back.
        (true, "ApproximateGeolocationPermission"),
        (true, "AimServerRequestOnStartupEnabled,AimServerRequestOnIdentityChangeEnabled,AimUrlNavigationFetchEnabled"),
    ];
    let ours = ours.into_iter().filter_map(|(on, features)| on.then_some(features));
    std::iter::once(old).filter(|old| !old.is_empty()).chain(ours).collect::<Vec<_>>().join(",")
}

/// Keeps location to the operating system's own service: Chromium's other source sends the Wi-Fi
/// networks around the user to Google.
fn system_location_only(line: &mut CommandLine) {
    let name = CefString::from("enable-features");
    let old = CefString::from(&line.switch_value(Some(&name))).to_string();
    let value = enabled_features(&old);
    line.append_switch_with_value(Some(&name), Some(&CefString::from(value.as_str())));
}

fn enabled_features(old: &str) -> String {
    std::iter::once(old).filter(|old| !old.is_empty()).chain(["LocationProviderManager:LocationProviderManagerMode/PlatformOnly"]).collect::<Vec<_>>().join(",")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_to_google_stay_off_unless_allowed_and_cef_keeps_its_own_features() {
        let off = disabled_features("CefOwn", false);
        assert!(off.starts_with("CefOwn,"), "{off}");
        assert!(off.split(',').any(|f| f == "NetworkTimeServiceQuerying"));
        assert!(off.split(',').any(|f| f == "AimServerRequestOnStartupEnabled"));
        assert!(off.split(',').any(|f| f == "TranslateRankerQuery"));
        assert!(off.split(',').any(|f| f == "AutofillServerCommunication"));
        let time_only = disabled_features("", true);
        assert!(!time_only.contains("NetworkTime") && time_only.contains("AimServerRequestOnStartupEnabled") && !time_only.starts_with(','));
    }

    #[test]
    fn usage_records_are_off_and_old_ones_go() {
        let off = disabled_features("", true);
        assert!(["SegmentationPlatform", "SegmentationPlatformUkmEngine"].iter().all(|f| off.split(',').any(|o| o == *f)), "{off}");
        let root = tempfile::tempdir().unwrap();
        let old = root.path().join("segmentation_platform");
        std::fs::create_dir(&old).unwrap();
        std::fs::write(old.join("ukm_db"), "x").unwrap();
        std::fs::write(root.path().join("Local State"), "{}").unwrap();
        drop_usage_records(root.path());
        drop_usage_records(root.path());
        assert!(!old.exists() && root.path().join("Local State").exists());
    }

    #[test]
    fn location_never_comes_from_google() {
        assert_eq!(super::enabled_features(""), "LocationProviderManager:LocationProviderManagerMode/PlatformOnly");
        assert!(super::enabled_features("CefOwn").starts_with("CefOwn,"));
    }

    #[test]
    fn tarn_never_adds_a_switch_it_refuses() {
        assert!(SWITCHES.iter().all(|switch| !REFUSED.contains(switch)));
        assert!(REFUSED.iter().all(|switch| !switch.starts_with('-') && *switch == switch.to_ascii_lowercase()));
    }

    #[test]
    fn chromes_own_extension_system_stays_off() {
        assert!(SWITCHES.contains(&"disable-extensions"), "Tarn's runtime must stay the only extension runtime in Chromium tabs (S18)");
    }

    fn parsed(s: &str) -> serde_json::Value {
        serde_json::from_str(&lock_preferences(s)).unwrap()
    }

    #[test]
    fn locked_preferences_are_set_and_others_kept() {
        let all = parsed("");
        for (path, value) in LOCKED {
            let got = path.split('.').fold(&all, |node, key| &node[key]);
            assert_eq!(got, value, "{path}");
        }
        for path in OFF {
            assert_eq!(path.split('.').fold(&all, |node, key| &node[key]), false, "{path}");
        }
        let spelling = &parsed(r#"{"spellcheck":{"dictionaries":["en-US"]}}"#)["spellcheck"]["dictionaries"];
        assert_eq!(spelling.as_array().unwrap().is_empty(), cfg!(not(target_os = "macos")));
        assert_eq!(all["spellcheck"]["dictionary"] == "", cfg!(not(target_os = "macos")));
        assert_eq!(parsed(r#"{"profile":{"default_content_setting_values":7}}"#)["profile"]["default_content_setting_values"]["usb_guard"], 2);
        assert_eq!(parsed("")["profile"]["cookie_controls_mode"], 1);
        let given = parsed(r#"{"profile":{"content_settings":{"exceptions":{"geolocation":{"https://a.test:443,*":{"setting":1}}}}}}"#);
        assert_eq!(given["profile"]["content_settings"]["exceptions"]["geolocation"], serde_json::json!({}), "Chromium keeps no yes of its own");
        let kept = parsed(r#"{"profile":{"cookie_controls_mode":2,"name":"x"},"other":true}"#);
        assert_eq!(kept["profile"]["cookie_controls_mode"], 1);
        assert_eq!((kept["profile"]["name"].as_str(), kept["other"].as_bool()), (Some("x"), Some(true)));
        for broken in ["not json", "[]", r#"{"profile":3}"#, "{\"profile\":{"] {
            assert_eq!(parsed(broken)["profile"]["cookie_controls_mode"], 1, "{broken}");
        }
    }

    #[test]
    fn preferences_are_written_privately_and_replaced_whole() {
        let dir = tempfile::tempdir().unwrap();
        let profile = dir.path().join("Default");
        assert!(lock_profile(&profile));
        let file = profile.join("Preferences");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
            assert_eq!(std::fs::metadata(&profile).unwrap().permissions().mode() & 0o777, 0o700);
        }
        std::fs::write(&file, "{\"profile\":{").unwrap();
        assert!(lock_profile(&profile));
        assert!(std::fs::read_to_string(&file).unwrap().contains("\"cookie_controls_mode\":1"));
        assert!(!profile.join("Preferences.tarn").exists());
    }
}
