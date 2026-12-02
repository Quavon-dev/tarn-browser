#[cfg(windows)]
pub mod credentials;
#[cfg(any(target_os = "macos", windows))]
pub mod memory;
#[cfg(windows)]
pub mod process;
pub mod updater;
#[cfg(target_os = "macos")]
pub mod xpc;
