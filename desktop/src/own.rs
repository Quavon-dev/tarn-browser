// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What keeps a development build away from the installed Tarn: its own data folder, its own entries
//! in the system's secret store and, on macOS, its own app id, after which WebKit names its store.

use std::path::PathBuf;

use ai::AiError;
use ai::secrets::Secrets;

#[cfg(target_os = "macos")]
const APP_ID: &str = browser_core::container::BUNDLE_ID;

/// Whether this is the Tarn people install: a release build, on macOS in the app with Tarn's id.
pub fn installed() -> bool {
    #[cfg(target_os = "macos")]
    let named = engine::bundle_identifier().as_deref() == Some(APP_ID);
    #[cfg(not(target_os = "macos"))]
    let named = true;
    browser_core::release_build() && named
}

/// Why a development build must not start: with the installed Tarn's id, macOS would give it that
/// app's WebKit store and permissions.
#[cfg(target_os = "macos")]
pub fn refused() -> Option<&'static str> {
    refuses(browser_core::release_build(), engine::bundle_identifier().as_deref())
}

#[cfg(target_os = "macos")]
fn refuses(release: bool, id: Option<&str>) -> Option<&'static str> {
    (!release && id.is_some_and(|id| id.eq_ignore_ascii_case(APP_ID))).then_some("A development build cannot start with the app id of the installed Tarn.")
}

/// `browser_core::data_dir`, beside the installed Tarn's for a development build that was given none.
pub fn data_dir() -> Option<PathBuf> {
    browser_core::data_dir(None).map(|dir| if given() || installed() { dir } else { beside(dir) })
}

/// Whether the data folder was chosen from outside, so other apps' folders may be in it.
pub fn given() -> bool {
    std::env::var_os("TARN_DATA_DIR").is_some() || browser_core::portable_dir().is_some()
}

fn beside(dir: PathBuf) -> PathBuf {
    let mut name = dir.file_name().unwrap_or_default().to_owned();
    name.push("-development");
    dir.with_file_name(name)
}

fn entries(service: &str, installed: bool) -> String {
    if installed { service.to_owned() } else { format!("{service}.development") }
}

/// The system's secret store, with entries of its own for a development build.
pub struct Keyring;

impl Secrets for Keyring {
    fn get(&self, service: &str, account: &str) -> Result<Option<String>, AiError> {
        ai::secrets::Keyring.get(&entries(service, installed()), account)
    }

    fn set(&self, service: &str, account: &str, secret: &str) -> Result<(), AiError> {
        ai::secrets::Keyring.set(&entries(service, installed()), account, secret)
    }

    fn delete(&self, service: &str, account: &str) -> Result<(), AiError> {
        ai::secrets::Keyring.delete(&entries(service, installed()), account)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_development_build_keeps_its_data_and_secrets_apart() {
        let home = tempfile::tempdir().unwrap();
        let usual = home.path().join("Tarn");
        std::fs::create_dir(&usual).unwrap();
        std::fs::write(usual.join("tarn.db"), "installed").unwrap();
        let own = beside(usual.clone());
        assert_eq!(own, home.path().join("Tarn-development"));
        std::fs::create_dir(&own).unwrap();
        drop(crate::state::State::open(&own));
        assert!(own.join("tarn.db").is_file());
        assert_eq!(std::fs::read_to_string(usual.join("tarn.db")).unwrap(), "installed");
        assert_eq!(std::fs::read_dir(&usual).unwrap().count(), 1);

        let service = ai::secrets::SERVICE;
        assert_eq!((entries(service, true).as_str(), entries(service, false).as_str()), ("de.quavon.tarn", "de.quavon.tarn.development"));
        assert!(!installed(), "a test is no installed Tarn");
    }

    #[test]
    fn nothing_else_asks_for_the_installed_tarns_data_or_secrets() {
        fn check(dir: &std::path::Path) {
            for entry in std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()) {
                if entry.is_dir() {
                    check(&entry);
                } else if entry.extension().is_some_and(|e| e == "rs") && !entry.ends_with("src/own.rs") {
                    let code = std::fs::read_to_string(&entry).unwrap();
                    for passed_by in ["browser_core::data_dir(", "ai::secrets::Keyring", "ai::secrets::{Keyring"] {
                        assert!(!code.contains(passed_by), "{} uses {passed_by}", entry.display());
                    }
                }
            }
        }
        check(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn only_a_release_build_may_carry_the_installed_tarns_id() {
        assert!(refuses(false, Some("de.quavon.tarn")).is_some() && refuses(false, Some("de.quavon.Tarn")).is_some());
        assert_eq!((refuses(true, Some("de.quavon.tarn")), refuses(false, Some("de.quavon.tarn.desktop.dev")), refuses(false, None)), (None, None, None));

        let bundle = |profile: &str, set: &[(&str, &str)]| {
            let script = concat!(env!("CARGO_MANIFEST_DIR"), "/scripts/bundle.sh");
            let run =
                std::process::Command::new("/bin/bash").args([script, profile]).env_clear().env("PATH", "/usr/bin:/bin").envs(set.iter().copied()).output();
            let run = run.unwrap();
            assert!(!run.status.success());
            String::from_utf8(run.stderr).unwrap()
        };
        let id = ("TARN_BUNDLE_ID", "de.quavon.tarn");
        for profile in ["debug", "release"] {
            assert!(bundle(profile, &[id]).contains("only a release build"));
            assert!(bundle(profile, &[("TARN_BUNDLE_ID", "de.quavon.tarn.helper")]).contains("only a release build"));
            assert!(bundle(profile, &[]).contains("CEF_PATH"), "a development id goes on");
        }
        assert!(bundle("debug", &[id, ("TARN_RELEASE_BUILD", "1")]).contains("only a release build"));
        assert!(bundle("release", &[id, ("TARN_RELEASE_BUILD", "1")]).contains("TARN_BUILD_VERSION"));
        assert!(bundle("release", &[id, ("TARN_RELEASE_BUILD", "1"), ("TARN_BUILD_VERSION", "9.9.9")]).contains("CEF_PATH"));
    }
}
