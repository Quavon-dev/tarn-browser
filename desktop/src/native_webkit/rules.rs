// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a profile's pages are told of its choices, as `linux/webkit` takes it by name.

use browser_core::site::set_categories;
use store::Id;
use tarn_webkit::serde_json::{Map, Value, json};

use crate::state::Core;

/// Every property of a page that follows from its profile's stored choices.
pub fn of(core: &Core, private: bool, profile: Id) -> Option<Vec<(&'static str, Value)>> {
    let setting = |key: &str| core.disk.setting(key).ok().flatten();
    let profiles = core.profiles.borrow();
    let rt = profiles.get(&(private, profile))?;
    let mut levels: Map<String, Value> = rt.overrides.borrow().iter().map(|(host, level)| (host.clone(), level.as_str().into())).collect();
    levels.insert(engine::view_policy::DEFAULT_LEVEL_KEY.to_owned(), rt.profile.shield_level.as_str().into());
    let mut blocking = rt.rules.to_json();
    blocking["sets"] = set_categories(setting).into_iter().map(shield::Category::as_str).collect();
    let mut zaps = Map::new();
    for (host, selector) in core.disk.zapped_elements(profile).unwrap_or_default().into_iter().filter(|_| !private) {
        if let Value::Array(list) = zaps.entry(host).or_insert_with(|| json!([])) {
            list.push(selector.into());
        }
    }
    let sheets = crate::themes::page_sheets(&core.disk, private, profile);
    let store = core.store(private);
    let styles = engine::page_scripts::site_styles(store.site_css(profile).unwrap_or_default(), store.dark_sites(profile).unwrap_or_default());
    Some(vec![
        ("levels", Value::Object(levels)),
        ("lists", shield::groups::switched_on(setting).into()),
        ("youtube", browser_core::site::blocks(&core.disk, shield::groups::YOUTUBE_SETTING).into()),
        ("blocking", blocking),
        ("zaps", Value::Object(zaps)),
        ("themeStyles", sheets.into_iter().map(|(hosts, css)| json!([hosts, css])).collect()),
        ("styles", Value::Object(styles.into_iter().map(|(host, css)| (host, css.into())).collect())),
        ("siteScripts", browser_core::settings::site_scripts_prop(&core.disk, store, profile, private)),
        ("sortDownloads", browser_core::prefs::SORT_DOWNLOADS.on(&core.disk).into()),
    ])
}
