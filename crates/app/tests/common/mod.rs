// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

/// A new data folder for the app. On Windows Chromium signs in with an empty password once per new
/// folder, which counts towards the account's lockout, unless its answer is there already.
pub fn data_dir() -> tempfile::TempDir {
    let data = tempfile::tempdir().unwrap();
    if cfg!(windows) {
        std::fs::create_dir(data.path().join("Chromium")).unwrap();
        let state = r#"{"password_manager":{"os_password_blank":false,"os_password_last_changed":"90000000000000000"}}"#;
        std::fs::write(data.path().join("Chromium/Local State"), state).unwrap();
    }
    data
}
