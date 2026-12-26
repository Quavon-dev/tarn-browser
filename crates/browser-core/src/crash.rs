// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What is kept of an internal error that ends Tarn.

/// Panics abort (release builds and the toolkits' AppKit callbacks), and an app started from Finder
/// has no stderr, so the last panic is kept in the data folder (PRIVACY.md: crash reports stay local).
/// Release backtraces are unsymbolized; the message and location still name the cause. The folder
/// is never created here: one made before the container move would block that move for good.
/// Only a literal message is kept: a formatted one may carry a page address (S8).
pub fn record_panics(dir: std::path::PathBuf) {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let location = info.location().map(|l| l.to_string()).unwrap_or_default();
        let message = info.payload().downcast_ref::<&'static str>().copied().unwrap_or("<formatted message left out>");
        let report = format!("{}\npanicked at {location}:\n{message}\n{}", crate::now(), std::backtrace::Backtrace::force_capture());
        std::fs::write(dir.join("last-panic.txt"), report).ok();
        previous(info);
    }));
}

#[cfg(test)]
mod tests {
    #[test]
    fn panics_are_kept_in_the_data_folder() {
        let dir = tempfile::tempdir().unwrap();
        super::record_panics(dir.path().to_owned());
        let caught = std::panic::catch_unwind(|| panic!("tab click went wrong"));
        drop(std::panic::take_hook());
        assert!(caught.is_err());
        let report = std::fs::read_to_string(dir.path().join("last-panic.txt")).unwrap();
        assert!(report.contains("tab click went wrong") && report.contains("crash.rs"), "{report}");
        let url = url::Url::parse("https://bank.test/a?x=1").unwrap();
        super::record_panics(dir.path().to_owned());
        for message in [format!("{url} failed"), format!("no tab for {url:?}")] {
            std::panic::catch_unwind(|| panic!("{message}")).ok();
            let report = std::fs::read_to_string(dir.path().join("last-panic.txt")).unwrap();
            assert!(!report.contains("bank.test") && report.contains("crash.rs"), "{report}");
        }
        drop(std::panic::take_hook());

        let missing = dir.path().join("missing");
        super::record_panics(missing.clone());
        std::panic::catch_unwind(|| panic!("before the data folder exists")).ok();
        drop(std::panic::take_hook());
        assert!(!missing.exists(), "the hook created the data folder");
    }
}
