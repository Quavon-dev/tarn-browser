// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

/// Link arguments of a dependency do not reach this binary, so engine's Swift shims need them here
/// too: Swift Concurrency is named through @rpath, and the frameworks of optional features may be
/// missing on the macOS that runs this.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let system = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if system == "windows" {
        // As crates/app/build.rs: Chromium's processes need this manifest and an 8 MiB stack.
        let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../packaging/windows/tarn.manifest");
        println!("cargo::rerun-if-changed={}", manifest.display());
        println!("cargo::rustc-link-arg-bins=/STACK:0x800000");
        println!("cargo::rustc-link-arg-bins=/MANIFEST:EMBED");
        println!("cargo::rustc-link-arg-bins=/MANIFESTINPUT:{}", manifest.display());
    }
    if system != "macos" {
        return;
    }
    println!("cargo:rustc-link-arg=-Wl,-rpath,/usr/lib/swift");
    for (feature, framework) in [("CARGO_FEATURE_TRANSLATION", "Translation"), ("CARGO_FEATURE_FOUNDATION_MODELS", "FoundationModels")] {
        if std::env::var_os(feature).is_some() {
            println!("cargo:rustc-link-arg=-Wl,-weak_framework,{framework}");
        }
    }
}
