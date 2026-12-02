// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

#[cfg(windows)]
pub mod credentials;
#[cfg(any(target_os = "macos", windows))]
pub mod memory;
pub mod updater;
#[cfg(target_os = "macos")]
pub mod xpc;
