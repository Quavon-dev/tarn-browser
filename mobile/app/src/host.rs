// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::rc::Rc;

use nsh_platform_ios::{ComponentContext, Components, NativeComponent};
use objc2_ui_kit::UIView;
use serde_json::Value;
use tarn_mobile_ios::host::{PageContext, PageHost, make, prepare};

struct Element(Box<dyn PageHost>);

impl NativeComponent for Element {
    fn view(&self) -> &UIView {
        self.0.view()
    }

    fn set_prop(&mut self, name: &str, value: Option<&Value>) {
        self.0.set_prop(name, value);
    }

    fn command(&mut self, name: &str, args: &Value) {
        self.0.command(name, args);
    }
}

pub fn register(components: &Components) {
    prepare();
    for (name, kind) in [("tarn.webview", "page"), ("tarn.extpage", "extension"), ("tarn.miniwebview", "mini")] {
        let made = move |context: ComponentContext| -> Box<dyn NativeComponent> {
            Box::new(Element(make(kind, PageContext::new(move |name, data| context.emit(name, data)))))
        };
        components.register(name, Rc::new(made));
    }
}
