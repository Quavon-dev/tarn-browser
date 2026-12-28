// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

pub use mobile_core::data::{Memory, Platform};

#[cfg(target_os = "ios")]
pub use tarn_mobile_ios::Data;
#[cfg(not(target_os = "ios"))]
pub type Data = Memory;
