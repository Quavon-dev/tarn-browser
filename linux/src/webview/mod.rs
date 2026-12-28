// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::rc::Rc;

use nsh_core::JsonValue;
use nsh_platform_linux::gtk4 as gtk;
use nsh_platform_linux::{ComponentContext, NativeComponent};
pub use tarn_webkit::{browse, ext, filters, hand_off, input_idle, policy, session};

pub const NAME: &str = "tarn.webview";

/// `set_dark` (`docs/shared-core.md` §1). WebKitGTK takes `prefers-color-scheme` from GTK's
/// settings, which NSH sets from the app's colour scheme, so it is set for every view at once.
/// While the theme follows the system the system's scheme is the theme's, and stays followed so
/// NSH keeps reporting the system's appearance.
pub fn set_dark(follows_system: bool, dark: bool) {
    use nsh_core::platform::Appearance;
    nsh_core::prelude::set_color_scheme(match (follows_system, dark) {
        (true, _) => Appearance::System,
        (false, true) => Appearance::Dark,
        (false, false) => Appearance::Light,
    });
}

pub struct TarnWebView(tarn_webkit::TarnWebView);

impl TarnWebView {
    pub fn new(context: ComponentContext) -> Self {
        TarnWebView(tarn_webkit::TarnWebView::new(Rc::new(move |name, data| context.emit(name, data))))
    }
}

impl NativeComponent for TarnWebView {
    fn widget(&self) -> gtk::Widget {
        self.0.widget()
    }

    fn set_prop(&mut self, name: &str, value: Option<&JsonValue>) {
        self.0.set_prop(name, value);
    }

    fn command(&mut self, name: &str, args: &JsonValue) {
        self.0.command(name, args);
    }
}

#[derive(Default)]
pub struct Slot(browse::Slot);

impl NativeComponent for Slot {
    fn widget(&self) -> gtk::Widget {
        self.0.widget()
    }

    fn set_prop(&mut self, name: &str, value: Option<&JsonValue>) {
        self.0.set_prop(name, value);
    }
}
