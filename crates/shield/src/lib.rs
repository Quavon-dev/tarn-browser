// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

#![forbid(unsafe_code)]

pub mod bundle;
pub mod cache;
pub mod catalog;
mod category;
pub mod dnr;
pub mod domains;
pub mod groups;
pub mod keeper;
pub mod lists;
pub mod matcher;
mod policy;
pub mod revocations;
pub mod rules;
pub mod update;
pub mod url_clean;
pub mod youtube;

pub use category::Category;
pub use policy::{Policy, ShieldLevel};
