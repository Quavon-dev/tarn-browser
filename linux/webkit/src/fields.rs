// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The dialogs of a page's file and colour fields. GTK's would open on the display a shell draws
//! its pages from, where nobody sees them, so that shell asks the user instead.

use webkit6::gdk;

use super::*;

pub(super) const NO_COLOUR_HERE: &str = "Tarn cannot show a colour picker for an extension's page.";
const NO_COLOUR_CODE: &str = "That is not a colour code. Use one such as #3366CC.";
const COLOUR_ENDED: &str = "The page closed its colour field. Click it again.";
const COLOUR: &str = "This field takes a colour. Enter its code, such as #3366CC.";

/// The file field of a page that waits for the user's pick; one at a time.
#[derive(Default)]
pub(super) struct Files {
    last: Cell<u64>,
    open: RefCell<Option<(u64, FileChooserRequest)>>,
}

impl Files {
    /// Keeps `request` and says what the shell is to ask; a second one is cancelled.
    pub(super) fn ask(&self, request: &FileChooserRequest) -> Option<JsonValue> {
        if self.open.borrow().is_some() {
            request.cancel();
            return None;
        }
        let id = self.last.get() + 1;
        self.last.set(id);
        self.open.replace(Some((id, request.clone())));
        let types: Vec<String> = request.mime_types().iter().map(|t| t.to_string()).collect();
        Some(json!({ "id": id, "multiple": request.selects_multiple(), "types": types }))
    }

    /// The user's pick for request `id`; none is a cancel.
    pub(super) fn answer(&self, args: &JsonValue) {
        let Some((_, request)) = self.open.borrow_mut().take_if(|(id, _)| args["id"].as_u64() == Some(*id)) else { return };
        let files: Vec<&str> = args["files"].as_array().into_iter().flatten().filter_map(|f| f.as_str()).collect();
        if files.is_empty() { request.cancel() } else { request.select_files(&files) }
    }

    /// Forgets the request, which GTK's own dialog answers.
    pub(super) fn leave(&self) {
        self.open.take();
    }

    pub(super) fn decline(&self) {
        if let Some((_, request)) = self.open.take() {
            request.cancel();
        }
    }
}

/// A colour field that waits for the user's answer.
pub(super) struct Colour {
    request: ColorChooserRequest,
    view: glib::WeakRef<WebView>,
    /// WebKit ended it, as when the user scrolls the page; setting its colour is unsound from then on.
    ended: Rc<Cell<bool>>,
}

impl Colour {
    pub(super) fn give(self, state: &State, text: &str) {
        let colour = text.trim().starts_with('#').then(|| gdk::RGBA::parse(text.trim()).ok()).flatten();
        match colour {
            _ if self.ended.get() => state.emit("notice", json!({ "message": COLOUR_ENDED })),
            Some(colour) => self.request.set_rgba(&colour),
            None => state.emit("notice", json!({ "message": NO_COLOUR_CODE })),
        }
        self.end();
    }

    pub(super) fn end(self) {
        if let Some(view) = self.view.upgrade().filter(|_| !self.ended.get()) {
            end_colour(&view);
        }
    }
}

/// Has WebKit close the page's colour field. After `finish` or `cancel` of its request WebKitGTK
/// 2.54 opens nothing at the next click on the field; it does once a change of the zoom ended it.
pub(super) fn end_colour(view: &WebView) {
    let view = view.clone();
    glib::idle_add_local_once(move || {
        let zoom = view.zoom_level();
        view.set_zoom_level(zoom * (1.0 + 1e-9));
        view.set_zoom_level(zoom);
    });
}

pub(super) fn ask_colour(state: &Rc<State>, view: &WebView, request: &ColorChooserRequest) {
    let asked = state.prompts.borrow().values().any(|p| matches!(p, Pending::Colour(_)));
    if asked || state.silenced.get() || state.opener.borrow().is_some() {
        return end_colour(view);
    }
    let colour = Colour { request: request.clone(), view: view.downgrade(), ended: Rc::default() };
    let ended = colour.ended.clone();
    request.connect_finished(move |_| ended.set(true));
    let data = json!({ "kind": "text", "origin": state.origin(), "message": COLOUR, "default": code(&request.rgba()) });
    prompt(state, Pending::Colour(colour), data);
}

fn code(colour: &gdk::RGBA) -> String {
    let part = |of: f32| (of * 255.0).round() as u8;
    format!("#{:02X}{:02X}{:02X}", part(colour.red()), part(colour.green()), part(colour.blue()))
}
