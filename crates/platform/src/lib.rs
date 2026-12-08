// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

#[cfg(any(target_os = "macos", windows))]
pub mod calendar;
#[cfg(windows)]
pub mod credentials;
#[cfg(any(target_os = "macos", windows))]
pub mod file_drag;
#[cfg(target_os = "macos")]
pub mod haptics;
#[cfg(any(target_os = "macos", windows))]
pub mod memory;
#[cfg(windows)]
pub mod process;
pub mod updater;
#[cfg(target_os = "macos")]
pub mod xpc;
