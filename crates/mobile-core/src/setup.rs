// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use browser_core::layout::TabPlacement;
use browser_core::onboarding::{self, APPS, Follow};
use url::Url;

use crate::data::Platform;
use crate::shell::Shell;

impl<D: Platform> Shell<D> {
    pub fn setup_target(&self) -> Option<(store::Id, store::Id)> {
        self.model.current_space().filter(|s| !s.private).map(|s| (s.space.profile_id, s.space.id))
    }

    /// Catches the shell up with what a setup action wrote; the Shield level goes through the confirm path.
    pub fn follow_setup(&mut self, tabs: TabPlacement, apps: &[usize], follow: &Follow, tile: fn(&str, u32) -> Option<Vec<u8>>) {
        if follow.tabs && self.tab_placement != tabs {
            self.toggle_tabs_on_top();
        }
        if follow.theme || follow.prefs {
            self.apply_theme();
        }
        if follow.space {
            self.model.reload_space(&self.core);
            self.seed_pin_icons(apps, tile);
        }
        for &switch in &follow.privacy {
            self.set_choice(switch, switch.on(&self.core.disk));
        }
    }

    /// Pinned apps show their brand's tile until their first visit stores the site's own icon.
    fn seed_pin_icons(&mut self, apps: &[usize], tile: fn(&str, u32) -> Option<Vec<u8>>) {
        let Some((profile, _)) = self.setup_target().filter(|(profile, _)| self.core.keeps_records(false, *profile)) else { return };
        for &ix in apps {
            let Some(((_, url, colour), slug)) = APPS.get(ix).zip(onboarding::app_brand(ix)) else { continue };
            let Some(host) = Url::parse(url).ok().and_then(|u| u.host_str().map(str::to_owned)) else { continue };
            if let Some(png) = tile(slug, *colour) {
                self.core.disk.seed_favicon(profile, &host, &png).ok();
            }
        }
        self.icons.forget(&(false, profile));
    }
}
