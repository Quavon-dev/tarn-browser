// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Arc;

use objc2::MainThreadMarker;
use objc2_ui_kit::UIView;
use serde_json::Value;

use crate::component::{TarnWebView, inner};

/// A page's view as a shell holds it. Main thread only.
pub trait PageHost {
    /// Fills the place the shell gives it.
    fn view(&self) -> &UIView;

    /// `None` where the shell no longer sets it. `profile` and `level` come before `load`.
    fn set_prop(&mut self, name: &str, value: Option<&Value>);

    fn command(&mut self, name: &str, args: &Value);
}

type Emit = dyn Fn(&str, Value) + Send + Sync;

/// What a page reports to its shell. The shell takes it in later, never within the call: the page
/// may still hold its own state.
#[derive(Clone)]
pub struct PageContext(Arc<Emit>);

impl PageContext {
    pub fn new(emit: impl Fn(&str, Value) + Send + Sync + 'static) -> Self {
        PageContext(Arc::new(emit))
    }

    pub fn emit(&self, name: &str, data: Value) {
        (self.0)(name, data);
    }
}

/// Compiles the built-in rules ahead of the first page.
pub fn prepare() {
    if let Some(mtm) = MainThreadMarker::new() {
        crate::stores::prepare_builtin_rules(mtm);
    }
}

/// The view of a page of the kind `mobile_core`'s `views` part names.
pub fn make(kind: &str, context: PageContext) -> Box<dyn PageHost> {
    match kind {
        "extension" => Box::new(crate::extpage::TarnExtPage::new(context)),
        "mini" => Box::new(crate::mini_window::MiniWebView::new(context)),
        _ => Box::new(TarnWebView(inner(context))),
    }
}
