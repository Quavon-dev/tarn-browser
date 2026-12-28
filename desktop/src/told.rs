// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a screen reader finds in a page this shell draws itself: elements without a look over the
//! page's picture, from the tree Chromium reports (`engine::page_tree`).

use std::rc::Rc;
use std::time::{Duration, Instant};

use engine::osr::OsrView;
use engine::page_tree::{Item, NodeId};
use rune::a11y::Action;
use rune::{El, LiveRegion, el};

use crate::state::State;

/// Between two looks at what changed in a page, which its pictures come faster than.
const EVERY: Duration = Duration::from_millis(100);

/// What a page told last.
#[derive(Default)]
pub struct Told {
    /// The view that tells it.
    of: Option<u64>,
    items: Vec<Item>,
    focus: Option<NodeId>,
    version: u64,
    looked: Option<Instant>,
}

impl Told {
    /// Has `view` report its tree while something reads the window; whether the page changed.
    pub fn follow(&mut self, view: &OsrView, heard: bool) -> bool {
        let (now, of) = (Instant::now(), heard.then(|| view.id()));
        if of != self.of {
            view.tell(heard);
            *self = Told { of, version: self.version + 1, ..Told::default() };
        }
        if !heard || self.looked.is_some_and(|at| now.duration_since(at) < EVERY) {
            return false;
        }
        let Some((items, focus)) = view.take_told() else { return false };
        let changed = items != self.items || focus != self.focus;
        *self = Told { of, items, focus, version: self.version + u64::from(changed), looked: Some(now) };
        changed
    }

    /// The tree over the page's picture; `view` finds the page again when the reader does something.
    pub fn over(&self, on: &str, view: impl Fn(&State) -> Option<Rc<OsrView>> + 'static) -> Option<El> {
        let name = format!("told-{on}");
        (!self.items.is_empty()).then(|| {
            rune::memo(name.clone(), (self.version, &name), || {
                let whole = el().key(name.clone()).pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).clip_rounded(0.0).a11y_clip();
                whole.children(self.items.iter().map(|item| element(item, [0.0; 2], self.focus))).on_a11y_action(move |s: &mut State, at, action, _| {
                    let Some((view, node)) = view(s).zip(node(at)) else { return false };
                    match action {
                        Action::Click => view.press_told(node),
                        Action::Focus => view.focus_told(node),
                        Action::ScrollIntoView => view.show_told(node),
                        _ => return false,
                    }
                    true
                })
            })
        })
    }
}

fn name(NodeId(frame, id): NodeId) -> String {
    format!("told-{frame}:{id}")
}

fn node(key: &str) -> Option<NodeId> {
    let (frame, id) = key.strip_prefix("told-")?.split_once(':')?;
    Some(NodeId(frame.parse().ok()?, id.parse().ok()?))
}

fn element(item: &Item, [left, top]: [f32; 2], focus: Option<NodeId>) -> El {
    let [x, y, width, height] = item.place;
    // Rune takes the pointer for what has the role of a text field, and the page is to get it: a
    // field is a group that says what it is.
    let field = match (item.role, item.password) {
        ("textbox", true) => Some("password field"),
        ("textbox", false) if item.multiline => Some("text area"),
        ("textbox", false) => Some("text field"),
        ("searchbox", _) => Some("search field"),
        _ => None,
    };
    let mut at = el().role(if field.is_some() { "group" } else { item.role }).absolute(x - left, y - top).size(width.max(0.0), height.max(0.0));
    if let Some(id) = item.id {
        at = at.key(name(id));
    }
    if item.role == "text" {
        at = at.a11y_value(item.name.clone());
    } else if !item.name.is_empty() {
        at = at.label(item.name.clone());
    }
    let about: Vec<&str> = field.into_iter().chain(Some(item.description.as_str())).filter(|text| !text.is_empty()).collect();
    if !about.is_empty() {
        at = at.description(about.join(", "));
    }
    if let Some(value) = &item.value {
        at = at.a11y_value(value.clone());
    }
    if let Some([now, least, most]) = item.range {
        at = at.range_value(now, least, most);
    }
    if let Some(level) = item.level {
        at = at.level(level);
    }
    if let Some((position, size)) = item.position {
        at = at.position_in_set(position, size);
    }
    at = match item.checked {
        Some(Some(on)) => at.checked(on),
        Some(None) => at.checked_mixed(),
        None => at,
    };
    if let Some(open) = item.expanded {
        at = at.expanded(open);
    }
    if let Some(on) = item.selected {
        at = at.a11y_selected(on);
    }
    if let Some(urgent) = item.live {
        at = at.live_region(if urgent { LiveRegion::Assertive } else { LiveRegion::Polite });
    }
    let actions = [(item.pressable, Action::Click), (item.focusable, Action::Focus)];
    let actions: Vec<Action> = actions.into_iter().filter(|(can, _)| *can && !item.disabled).map(|(_, action)| action).collect();
    at = at.a11y_actions(&actions).aria_disabled(item.disabled).read_only(item.read_only).required(item.required).invalid(item.invalid).busy(item.busy);
    if item.id.is_some() && item.id == focus {
        at = at.a11y_focused();
    }
    let written = item.value.as_ref().filter(|v| !v.is_empty() && (field.is_some() || item.role == "combobox"));
    at = at.children(written.map(|value| el().role("text").a11y_value(value.clone()).size(width.max(0.0), height.max(0.0))));
    at.children(item.children.iter().map(|child| element(child, [x, y], focus)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_node_of_a_page_is_found_again_by_the_name_of_its_element() {
        for id in [NodeId(1, 7), NodeId(12, -3)] {
            assert_eq!(node(&name(id)), Some(id));
        }
        assert_eq!(node("told-d1"), None);
    }

    #[test]
    fn a_reader_hears_texts_and_fields_and_the_page_keeps_the_pointer() {
        let item = |n, role, name: &str| Item { id: Some(NodeId(1, n)), role, name: name.into(), place: [0.0, 0.0, 100.0, 40.0], ..Item::default() };
        let field = Item { value: Some("Elbe".into()), editable: true, focusable: true, ..item(3, "textbox", "Name") };
        let page = Item { children: vec![item(2, "text", "Long and short"), field], ..item(1, "document", "Rivers") };
        let view = |(_, page): &(u32, Item), _: &mut rune::Cx<(u32, Item)>| {
            let over = el().key("over").size(100.0, 40.0).child(element(page, [0.0; 2], None));
            el().key("page").size(100.0, 40.0).on_press(|s: &mut (u32, Item)| s.0 += 1).child(over)
        };
        let mut rt = rune::Runtime::new((0, page), view, (100.0, 40.0), rune::Env::new(true, 1.0));
        rt.frame(0.016);
        let told = rt.accessibility_json().to_string();
        for part in ["Rivers", "Long and short", "Name", "text field", "Elbe"] {
            assert!(told.contains(part), "{part} in {told}");
        }
        rt.pointer_move(50.0, 20.0);
        rt.pointer_down(50.0, 20.0);
        rt.pointer_up(50.0, 20.0);
        rt.frame(0.016);
        assert_eq!(rt.state.0, 1);
    }
}
