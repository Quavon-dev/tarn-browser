// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Arc;

use browser_core::theme_library;
use mobile_core::data::Memory;
use mobile_core::session::Session;
use serde_json::{Value, json};

#[test]
fn a_new_start_page_draws_the_themes_backdrop_until_the_lake_is_chosen() {
    theme_library::set_lake(true);
    theme_library::set_lake_without_glass(true);
    let dir = tempfile::tempdir().unwrap();
    let mut session: Session<Memory> = Session::open(dir.path(), Arc::new(|| {}));
    let shown = |session: &mut Session<Memory>, act: &str, value: Value| {
        let mut call = json!({ "do": "setting", "act": act });
        call.as_object_mut().unwrap().extend(value.as_object().unwrap().clone());
        session.call(&call.to_string());
        session.all()["parts"]["start"].clone()
    };
    for theme in ["builtin:tarn", "builtin:tarn-light"] {
        let start = shown(&mut session, "theme", json!({ "id": theme }));
        assert_eq!((&start["lake"], &start["backdrop"]["layers"]), (&json!(false), &json!(4)), "{theme}");
    }
    assert_eq!(shown(&mut session, "backdrop", json!({ "choice": "lake" }))["lake"], true);
    assert_eq!(shown(&mut session, "glass", json!({ "on": false }))["lake"], true, "the switch changes no picture");
    assert_eq!(shown(&mut session, "theme", json!({ "id": "builtin:high-contrast" }))["lake"], false, "a theme without glass stays plain");
}
