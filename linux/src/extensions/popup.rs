// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::rc::Rc;

use nsh_core::JsonValue;
use nsh_platform_linux::gtk4 as gtk;
use nsh_platform_linux::gtk4::prelude::*;
use nsh_platform_linux::{ComponentContext, NativeComponent};

use crate::webview::ext;

pub const NAME: &str = "tarn.extpopup";
/// The popup's size until its page says how big it is.
const POPUP_SIZE: (f32, f32) = (360., 480.);

pub struct Popup {
    container: gtk::Box,
    page: Option<u64>,
    context: ComponentContext,
    /// With the `fits` prop the component takes the size its page asks for, as a toolbar popup does.
    fits: Rc<Cell<bool>>,
}

impl Popup {
    pub fn new(context: ComponentContext) -> Self {
        let container = gtk::Box::new(gtk::Orientation::Vertical, 0);
        container.set_hexpand(true);
        container.set_vexpand(true);
        Popup { container, page: None, context, fits: Rc::default() }
    }
}

impl NativeComponent for Popup {
    fn widget(&self) -> gtk::Widget {
        self.container.clone().upcast()
    }

    fn set_prop(&mut self, name: &str, value: Option<&JsonValue>) {
        if name == "fits" {
            self.fits.set(value.and_then(JsonValue::as_bool) == Some(true));
            if self.fits.get() {
                self.context.set_size(POPUP_SIZE.0, POPUP_SIZE.1);
            }
            return;
        }
        if name != "page" {
            return;
        }
        let page = value.and_then(JsonValue::as_u64);
        if page == self.page {
            return;
        }
        while let Some(child) = self.container.first_child() {
            self.container.remove(&child);
        }
        self.page = page;
        if let Some(page) = page {
            let (context, fits) = (self.context.clone(), self.fits.clone());
            ext::on_size(page, move |width, height| {
                if fits.get() {
                    context.set_size(width as f32, height as f32);
                }
            });
            ext::show_page(page, &self.container);
        }
    }

    fn command(&mut self, _name: &str, _args: &JsonValue) {}
}
