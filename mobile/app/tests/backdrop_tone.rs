// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use browser_core::theme::Selection;
use browser_core::theme_library::{BackdropChoice, add_backdrop, set_backdrop_choice, set_glass_on, set_lake};
use mobile_core::data::Memory;
use mobile_core::shell::Shell;
use tarn_nsh_shared::theme::Theme;

fn show(shell: &mut Shell<Memory>) {
    if let Some(look) = shell.take_look() {
        tarn_mobile::theme::show(look);
    }
}

#[test]
fn the_chrome_turns_dark_over_a_dark_backdrop_and_pages_are_not_told() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = Shell::<Memory>::open(dir.path());
    Selection { match_system: true, ..Selection::load(&shell.core.disk) }.save(&shell.core.disk).unwrap();
    let css = "@tarn-backdrop { name: Pond; } @tarn-layer gradient { colors: #06070c, #06070c; }";
    add_backdrop(&shell.core.disk, css, 1).unwrap();
    shell.follow_appearance(true, false);
    show(&mut shell);
    shell.apply_theme();
    show(&mut shell);
    assert!(Theme::is_light());
    shell.follow_appearance(true, true);
    show(&mut shell);
    assert!(!Theme::is_light(), "the start page's chrome is as dark as its backdrop");
    assert!(!shell.themes.dark, "pages keep the chosen scheme");
    shell.follow_appearance(true, false);
    show(&mut shell);
    assert!(Theme::is_light(), "a page, the tab overview and Settings keep the chosen theme");
    set_lake(true);
    set_glass_on(&shell.core.disk, true).unwrap();
    set_backdrop_choice(&shell.core.disk, BackdropChoice::Lake).unwrap();
    shell.apply_theme();
    show(&mut shell);
    assert!(shell.themes.lake);
    shell.follow_appearance(true, true);
    show(&mut shell);
    assert!(Theme::is_light(), "the lake follows the theme");
}
