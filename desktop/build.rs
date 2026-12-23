/// Link arguments of a dependency do not reach this binary, so engine's Swift shims need them here
/// too: Swift Concurrency is named through @rpath, and the frameworks of optional features may be
/// missing on the macOS that runs this.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    println!("cargo:rustc-link-arg=-Wl,-rpath,/usr/lib/swift");
    for (feature, framework) in [("CARGO_FEATURE_TRANSLATION", "Translation"), ("CARGO_FEATURE_FOUNDATION_MODELS", "FoundationModels")] {
        if std::env::var_os(feature).is_some() {
            println!("cargo:rustc-link-arg=-Wl,-weak_framework,{framework}");
        }
    }
}
