// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a screen reader is told of a page that the shell draws itself: one tree over all of the
//! page's frames, kept from Chromium's reports. Those come from the page's process, so every count
//! and length is limited here, and what does not fit is left out.

use std::collections::{HashMap, HashSet};

use serde_json::Value;

/// Nodes kept for a frame, frames of a page, and items told of a page.
const NODES: usize = 20_000;
const FRAMES: usize = 64;
const ITEMS: usize = 5_000;
/// Characters of a name or value, and how many nodes lie within one another.
const TEXT: usize = 4_000;
const DEEP: usize = 400;

/// A node of a page: its frame's number and its own in that frame, which is that of its element in
/// DevTools where it has one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NodeId(pub u32, pub i32);

/// What is said of one thing in a page, and what is in it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    pub id: Option<NodeId>,
    /// An ARIA role, or `text` and `document`.
    pub role: &'static str,
    pub name: String,
    pub description: String,
    pub value: Option<String>,
    /// Left, top, width and height in the view, in points.
    pub place: [f32; 4],
    /// The number, its least and its most of a slider or a progress bar.
    pub range: Option<[f64; 3]>,
    pub level: Option<u32>,
    pub position: Option<(usize, usize)>,
    /// On, off or, as `None`, in between.
    pub checked: Option<Option<bool>>,
    pub expanded: Option<bool>,
    pub selected: Option<bool>,
    pub focusable: bool,
    pub pressable: bool,
    pub editable: bool,
    pub multiline: bool,
    pub password: bool,
    pub disabled: bool,
    pub read_only: bool,
    pub required: bool,
    pub invalid: bool,
    pub busy: bool,
    pub live: Option<bool>,
    pub children: Vec<Item>,
}

#[derive(Default)]
struct Node {
    role: String,
    states: Vec<String>,
    attributes: serde_json::Map<String, Value>,
    children: Vec<i32>,
    within: Option<i32>,
    bounds: [f32; 4],
}

#[derive(Default)]
struct Frame {
    number: u32,
    parent: Option<String>,
    root: i32,
    focus: i32,
    nodes: HashMap<i32, Node>,
}

/// The tree of one page.
#[derive(Default)]
pub struct PageTree {
    frames: HashMap<String, Frame>,
    main: Option<String>,
    numbers: u32,
}

impl PageTree {
    /// Takes in a report of `OnAccessibilityTreeChange`.
    pub fn changed(&mut self, report: &Value) {
        let Some(id) = report["ax_tree_id"].as_str() else { return };
        for update in list(&report["updates"]) {
            let data = &update["tree_data"];
            let known = self.frames.contains_key(id);
            let main = !known && data.is_object() && data["parent_tree_id"].as_str().is_none();
            if main {
                self.frames.retain(|_, frame| frame.parent.as_deref() == Some(id));
                self.main = Some(id.to_owned());
            }
            if !known && self.frames.len() >= FRAMES {
                return;
            }
            let numbers = &mut self.numbers;
            let frame = self.frames.entry(id.to_owned()).or_insert_with(|| {
                *numbers += 1;
                Frame { number: *numbers, ..Frame::default() }
            });
            frame.update(update);
        }
    }

    /// Takes in a report of `OnAccessibilityLocationChange`.
    pub fn moved(&mut self, report: &Value) {
        for change in list(report) {
            let node = change["ax_tree_id"].as_str().and_then(|id| self.frames.get_mut(id)).zip(int(&change["id"])).and_then(|(f, id)| f.nodes.get_mut(&id));
            let Some(node) = node else { continue };
            node.within = int(&change["new_location"]["offset_container_id"]);
            node.bounds = bounds(&change["new_location"]["bounds"]);
        }
    }

    /// The top frame was scrolled to `x` and `y`, which Chromium leaves out of its reports.
    pub fn scrolled(&mut self, x: f64, y: f64) {
        let root = self.main.as_ref().and_then(|id| self.frames.get_mut(id)).and_then(|f| f.nodes.get_mut(&f.root));
        if let Some(root) = root {
            root.attributes.extend([("scrollX".to_owned(), x.into()), ("scrollY".to_owned(), y.into())]);
        }
    }

    fn find(&self, NodeId(number, id): NodeId) -> Option<(&Frame, &Node)> {
        let frame = self.frames.values().find(|f| f.number == number)?;
        Some((frame, frame.nodes.get(&id)?))
    }

    /// The DevTools number of `node`'s element, and whether that is in the page's top frame: another
    /// frame's may be in another process, where the number means something else.
    pub fn element(&self, node: NodeId) -> Option<(i32, bool)> {
        let main = self.main.as_ref().and_then(|id| self.frames.get(id))?;
        self.find(node).filter(|_| node.1 > 0).map(|_| (node.1, main.number == node.0))
    }

    /// The middle of `node` in the view, in points.
    pub fn middle(&self, node: NodeId, scale: f32) -> Option<[f32; 2]> {
        let (mut frame, node) = self.find(node)?;
        let [mut x, mut y, width, height] = frame.place(node);
        for _ in 0..FRAMES {
            let Some(parent) = frame.parent.as_ref().and_then(|id| self.frames.get(id)) else { break };
            let holds = |n: &&Node| n.text("childTreeId").and_then(|id| self.frames.get(id)).is_some_and(|f| f.number == frame.number);
            let [left, top, ..] = parent.place(parent.nodes.values().find(holds)?);
            (x, y, frame) = (x + left, y + top, parent);
        }
        Some([(x + width / 2.) / scale, (y + height / 2.) / scale])
    }

    /// What has the keyboard in the page.
    pub fn focused(&self) -> Option<NodeId> {
        let mut frame = self.frames.get(self.main.as_ref()?)?;
        for _ in 0..FRAMES {
            let inner = frame.nodes.get(&frame.focus).and_then(|n| self.frames.get(n.text("childTreeId")?));
            let Some(inner) = inner else { break };
            frame = inner;
        }
        (frame.focus != 0 && frame.focus != frame.root).then_some(NodeId(frame.number, frame.focus))
    }

    /// The page as it is told, `scale` being Chromium's pixels a point.
    pub fn items(&self, scale: f32) -> Vec<Item> {
        let Some(frame) = self.main.as_ref().and_then(|id| self.frames.get(id)) else { return Vec::new() };
        let mut walk = Walk { tree: self, scale, left: ITEMS, frames: HashSet::from([frame.number]) };
        let mut out = Vec::new();
        walk.visit(frame, frame.root, [0.; 2], (0, false), &mut out);
        out
    }
}

impl Frame {
    fn update(&mut self, update: &Value) {
        let data = &update["tree_data"];
        if data.is_object() {
            self.parent = data["parent_tree_id"].as_str().map(str::to_owned);
            self.focus = int(&data["focus_id"]).unwrap_or(0);
        }
        let mut lost = false;
        if let Some(cleared) = int(&update["node_id_to_clear"]).and_then(|id| self.nodes.get_mut(&id)) {
            cleared.children.clear();
            lost = true;
        }
        if let Some(root) = int(&update["root_id"]) {
            lost |= root != self.root;
            self.root = root;
        }
        for node in list(&update["nodes"]) {
            let Some(id) = int(&node["id"]) else { continue };
            let (new, room) = (Node::read(node), self.nodes.len() < NODES);
            match self.nodes.get_mut(&id) {
                Some(old) => {
                    lost |= old.children != new.children;
                    *old = new;
                }
                None if room => {
                    self.nodes.insert(id, new);
                }
                None => {}
            }
        }
        if lost {
            let (mut kept, mut next) = (HashSet::new(), vec![self.root]);
            while let Some(id) = next.pop() {
                if let Some(node) = self.nodes.get(&id).filter(|_| kept.insert(id)) {
                    next.extend(&node.children);
                }
            }
            self.nodes.retain(|id, _| kept.contains(id));
        }
    }

    /// Where `node` is in its frame.
    fn place(&self, node: &Node) -> [f32; 4] {
        let ([mut x, mut y, width, height], mut within) = (node.bounds, node.within);
        for _ in 0..DEEP {
            let Some(around) = within.and_then(|id| self.nodes.get(&id)) else { break };
            x += around.bounds[0] - around.number("scrollX").unwrap_or(0.) as f32;
            y += around.bounds[1] - around.number("scrollY").unwrap_or(0.) as f32;
            within = around.within;
        }
        [x, y, width, height]
    }
}

impl Node {
    fn read(node: &Value) -> Self {
        const KEPT: [&str; 23] = [
            "name",
            "nameFrom",
            "description",
            "value",
            "placeholder",
            "childTreeId",
            "scrollX",
            "scrollY",
            "hierarchicalLevel",
            "posInSet",
            "setSize",
            "checkedState",
            "restriction",
            "invalidState",
            "valueForRange",
            "minValueForRange",
            "maxValueForRange",
            "selected",
            "busy",
            "liveStatus",
            "clickable",
            "defaultActionVerb",
            "ariaValueText",
        ];
        let attributes = KEPT.iter().filter_map(|key| {
            let value = node["attributes"].get(*key)?;
            Some(((*key).to_owned(), value.as_str().map_or_else(|| value.clone(), |text| text.chars().take(TEXT).collect::<String>().into())))
        });
        Node {
            role: node["role"].as_str().unwrap_or_default().to_owned(),
            states: list(&node["state"]).iter().take(32).filter_map(|s| s.as_str()).map(str::to_owned).collect(),
            attributes: attributes.collect(),
            children: list(&node["child_ids"]).iter().take(NODES).filter_map(int).collect(),
            within: int(&node["offset_container_id"]),
            bounds: bounds(&node["location"]),
        }
    }

    fn text(&self, key: &str) -> Option<&str> {
        self.attributes.get(key)?.as_str().filter(|text| !text.trim().is_empty())
    }

    fn number(&self, key: &str) -> Option<f64> {
        self.attributes.get(key)?.as_f64().filter(|n| n.is_finite())
    }

    fn yes(&self, key: &str) -> Option<bool> {
        self.attributes.get(key)?.as_bool()
    }

    fn is(&self, state: &str) -> bool {
        self.states.iter().any(|s| s == state)
    }
}

struct Walk<'a> {
    tree: &'a PageTree,
    scale: f32,
    left: usize,
    frames: HashSet<u32>,
}

impl Walk<'_> {
    /// Adds what is told of `id` to `out`. `at` is where its frame lies, `deep` how far down it is
    /// and whether the name of what is around it says its text already.
    fn visit(&mut self, frame: &Frame, id: i32, at: [f32; 2], (deep, said): (usize, bool), out: &mut Vec<Item>) {
        let Some(node) = frame.nodes.get(&id).filter(|_| deep < DEEP && self.left > 0) else { return };
        let hidden = node.is("ignored") || node.is("invisible");
        let role = role(&node.role).filter(|_| !hidden);
        if hidden && node.is("invisible") || role == Some("text") && said || node.role == "inlineTextBox" {
            return;
        }
        let place = frame.place(node);
        let mut item = role.map(|role| self.item(frame, id, node, role, [place[0] + at[0], place[1] + at[1], place[2], place[3]]));
        // A box without a name of its own only holds what is in it.
        item = item.filter(|item| !matches!(item.role, "group" | "region" | "paragraph") || !item.name.is_empty() || item.focusable || item.pressable);
        self.left -= usize::from(item.is_some());
        let said = said
            || item.as_ref().is_some_and(|item| item.role != "document" && node.text("nameFrom") == Some("contents") && !item.name.is_empty() || item.editable);
        let mut inside = Vec::new();
        let into = if item.is_some() { &mut inside } else { &mut *out };
        for child in &node.children {
            self.visit(frame, *child, at, (deep + 1, said), into);
        }
        if let Some(inner) = node.text("childTreeId").and_then(|id| self.tree.frames.get(id)).filter(|inner| self.frames.insert(inner.number)) {
            self.visit(inner, inner.root, [place[0] + at[0], place[1] + at[1]], (deep + 1, false), into);
        }
        if let Some(mut item) = item {
            item.children = inside;
            out.push(item);
        }
    }

    fn item(&self, frame: &Frame, id: i32, node: &Node, role: &'static str, place: [f32; 4]) -> Item {
        let word = |key| node.text(key).unwrap_or_default().to_owned();
        let value = node.text("ariaValueText").or(node.text("value")).map(str::to_owned);
        let editable = matches!(role, "textbox" | "searchbox" | "combobox" | "spinbutton") && (node.is("editable") || role == "textbox");
        let restricted = node.text("restriction");
        Item {
            id: Some(NodeId(frame.number, id)),
            role,
            name: node.text("name").or(node.text("placeholder")).unwrap_or_default().to_owned(),
            description: word("description"),
            // Of a password only its length is told, whatever the report says.
            value: if node.is("protected") { value.map(|v| "•".repeat(v.chars().count())) } else { value },
            place: place.map(|n| n / self.scale),
            range: node
                .number("valueForRange")
                .map(|now| [now, node.number("minValueForRange").unwrap_or(0.), node.number("maxValueForRange").unwrap_or(100.)]),
            level: node.number("hierarchicalLevel").map(|n| n as u32).filter(|n| *n > 0),
            position: node.number("posInSet").zip(node.number("setSize")).map(|(at, of)| (at as usize, of as usize)),
            checked: node.text("checkedState").map(|state| if state == "mixed" { None } else { Some(state == "true") }),
            expanded: if node.is("expanded") { Some(true) } else { node.is("collapsed").then_some(false) },
            selected: node.yes("selected"),
            focusable: node.is("focusable") && role != "document",
            pressable: node.yes("clickable") == Some(true) || node.text("defaultActionVerb").is_some(),
            editable,
            multiline: node.is("multiline"),
            password: node.is("protected"),
            disabled: restricted == Some("disabled"),
            read_only: restricted == Some("readOnly"),
            required: node.is("required"),
            invalid: node.text("invalidState") == Some("true"),
            busy: node.yes("busy") == Some(true),
            live: node.text("liveStatus").and_then(|how| match how {
                "assertive" => Some(true),
                "polite" => Some(false),
                _ => None,
            }),
            children: Vec::new(),
        }
    }
}

/// The ARIA role of a Chromium one; `None` for what only holds other things.
fn role(role: &str) -> Option<&'static str> {
    Some(match role {
        "rootWebArea" | "document" | "pdfRoot" => "document",
        "staticText" | "labelText" => "text",
        "alert" => "alert",
        "alertDialog" => "alertdialog",
        "article" => "article",
        "audio" | "video" | "details" | "group" | "embeddedObject" | "pluginObject" => "group",
        "banner" | "header" => "banner",
        "blockquote" => "blockquote",
        "button" | "popUpButton" | "toggleButton" | "disclosureTriangle" | "disclosureTriangleGrouped" | "colorWell" => "button",
        "canvas" => "canvas",
        "cell" => "cell",
        "gridCell" => "gridcell",
        "checkBox" => "checkbox",
        "code" => "code",
        "columnHeader" => "columnheader",
        "comboBoxGrouping" | "comboBoxMenuButton" | "comboBoxSelect" | "textFieldWithComboBox" => "combobox",
        "complementary" => "complementary",
        "contentInfo" | "footer" => "contentinfo",
        "date" | "dateTime" | "inputTime" | "textField" => "textbox",
        "searchBox" => "searchbox",
        "definition" => "definition",
        "descriptionList" => "description-list",
        "dialog" => "dialog",
        "feed" => "feed",
        "figure" => "figure",
        "form" => "form",
        "grid" => "grid",
        "heading" => "heading",
        "image" | "graphicsDocument" | "graphicsObject" | "graphicsSymbol" | "svgRoot" => "image",
        "link" | "docBackLink" | "docBiblioRef" | "docGlossref" | "docNoteRef" => "link",
        "list" => "list",
        "listItem" => "listitem",
        "listBox" => "listbox",
        "listBoxOption" | "menuListOption" => "option",
        "log" => "log",
        "main" => "main",
        "mark" => "mark",
        "math" | "mathMLMath" => "image",
        "menu" | "menuListPopup" => "menu",
        "menuBar" => "menubar",
        "menuItem" => "menuitem",
        "menuItemCheckBox" => "menuitemcheckbox",
        "menuItemRadio" => "menuitemradio",
        "meter" => "meter",
        "navigation" => "navigation",
        "note" => "note",
        "paragraph" => "paragraph",
        "progressIndicator" => "progressbar",
        "radioButton" => "radio",
        "radioGroup" => "radiogroup",
        "region" | "section" => "region",
        "row" => "row",
        "rowGroup" => "rowgroup",
        "rowHeader" => "rowheader",
        "search" => "search",
        "slider" => "slider",
        "spinButton" => "spinbutton",
        "splitter" | "menuItemSeparator" => "separator",
        "status" => "status",
        "switch" => "switch",
        "tab" => "tab",
        "tabList" => "tablist",
        "tabPanel" => "tabpanel",
        "table" => "table",
        "term" => "term",
        "timer" => "timer",
        "toolbar" => "toolbar",
        "tooltip" => "tooltip",
        "tree" => "tree",
        "treeGrid" => "treegrid",
        "treeItem" => "treeitem",
        _ => return None,
    })
}

fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

fn int(value: &Value) -> Option<i32> {
    value.as_i64().and_then(|n| i32::try_from(n).ok())
}

fn bounds(value: &Value) -> [f32; 4] {
    ["x", "y", "width", "height"].map(|key| value[key].as_f64().map_or(0., |n| n.clamp(-1e7, 1e7) as f32))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn node(id: i32, role: &str, name: &str, children: &[i32], place: [i32; 4]) -> Value {
        let [x, y, width, height] = place;
        json!({
            "id": id, "role": role, "child_ids": children, "offset_container_id": 1, "state": [],
            "location": { "x": x, "y": y, "width": width, "height": height }, "attributes": { "name": name, "nameFrom": "contents" },
        })
    }

    fn with(mut node: Value, state: &[&str], attributes: &Value) -> Value {
        node["state"] = json!(state);
        for (key, value) in attributes.as_object().unwrap() {
            node["attributes"][key] = value.clone();
        }
        node
    }

    fn report(tree: &str, parent: Option<&str>, focus: i32, mut nodes: Vec<Value>) -> Value {
        nodes[0]["offset_container_id"] = json!(-1);
        json!({ "ax_tree_id": tree, "updates": [{
            "root_id": nodes[0]["id"], "nodes": nodes, "tree_data": { "parent_tree_id": parent, "focus_id": focus },
        }] })
    }

    fn page() -> PageTree {
        let mut tree = PageTree::default();
        tree.changed(&report(
            "a",
            None,
            4,
            vec![
                with(node(1, "rootWebArea", "River", &[2, 3, 4, 6], [0, 0, 800, 600]), &["focusable"], &json!({ "scrollY": 100 })),
                with(node(2, "heading", "Elbe", &[5], [20, 200, 400, 40]), &[], &json!({ "hierarchicalLevel": 2 })),
                node(3, "genericContainer", "", &[7], [0, 300, 800, 100]),
                with(node(4, "textField", "Code", &[8], [20, 420, 200, 30]), &["editable", "focusable", "protected"], &json!({ "value": "secret" })),
                node(5, "staticText", "Elbe", &[], [20, 200, 100, 40]),
                with(node(6, "iframe", "", &[], [100, 500, 300, 200]), &[], &json!({ "childTreeId": "b" })),
                with(node(7, "button", "Go", &[], [20, 300, 80, 30]), &["focusable"], &json!({ "defaultActionVerb": "press" })),
                node(8, "staticText", "secret", &[], [20, 420, 100, 30]),
            ],
        ));
        tree.changed(&report("b", Some("a"), 0, vec![node(1, "rootWebArea", "", &[2], [0, 0, 300, 200]), node(2, "button", "Inner", &[], [10, 20, 60, 20])]));
        tree
    }

    fn told(items: &[Item]) -> Vec<(&'static str, String)> {
        items.iter().flat_map(|item| [vec![(item.role, item.name.clone())], told(&item.children)].concat()).collect()
    }

    #[test]
    fn a_page_is_told_with_its_frames_and_each_text_once() {
        let items = page().items(2.);
        let names = told(&items);
        let names: Vec<_> = names.iter().map(|(role, name)| (*role, name.as_str())).collect();
        assert_eq!(names, [("document", "River"), ("heading", "Elbe"), ("button", "Go"), ("textbox", "Code"), ("document", ""), ("button", "Inner")]);
        let [heading, go, _, frame] = items[0].children.as_slice() else { panic!("{items:?}") };
        assert_eq!((heading.level, go.pressable), (Some(2), true));
        assert_eq!(go.place, [10., 100., 40., 15.]);
        assert_eq!(frame.children[0].place, [55., 210., 30., 10.]);
    }

    #[test]
    fn a_password_is_told_by_its_length_only() {
        let items = page().items(1.);
        assert!(!format!("{items:?}").contains("secret"));
        assert_eq!(items[0].children[2].value.as_deref(), Some("••••••"));
    }

    #[test]
    fn a_place_follows_scrolling_and_the_frames_around_it() {
        let mut tree = page();
        let inner = tree.items(1.)[0].children[3].children[0].id.unwrap();
        assert_eq!(tree.middle(inner, 1.), Some([140., 430.]));
        tree.scrolled(0., 150.);
        assert_eq!(tree.middle(inner, 1.), Some([140., 380.]));
        tree.moved(
            &json!([{ "ax_tree_id": "b", "id": 2, "new_location": { "offset_container_id": 1, "bounds": { "x": 10, "y": 40, "width": 60, "height": 20 } } }]),
        );
        assert_eq!(tree.middle(inner, 1.), Some([140., 400.]));
        assert_eq!(tree.element(inner).map(|(_, top)| top), Some(false));
        assert_eq!(tree.focused().and_then(|id| tree.element(id)), Some((4, true)));
    }

    #[test]
    fn a_new_page_replaces_the_old_and_what_is_gone_is_forgotten() {
        let mut tree = page();
        tree.changed(&json!({ "ax_tree_id": "a", "updates": [{ "nodes": [node(1, "rootWebArea", "River", &[2], [0, 0, 800, 600])] }] }));
        assert_eq!(told(&tree.items(1.)).len(), 2);
        assert_eq!(tree.frames["a"].nodes.len(), 3);
        tree.changed(&report("c", None, 0, vec![node(1, "rootWebArea", "Sea", &[], [0, 0, 800, 600])]));
        assert_eq!(told(&tree.items(1.)), [("document", "Sea".to_owned())]);
        assert_eq!(tree.frames.len(), 1);
    }

    #[test]
    fn what_a_page_reports_is_bounded() {
        let mut tree = PageTree::default();
        let ids: Vec<i32> = (2..=NODES as i32 + 10).collect();
        let mut nodes = vec![node(1, "rootWebArea", "", &ids, [0; 4])];
        nodes.extend(ids.iter().map(|id| node(*id, "button", &"x".repeat(TEXT + 5), &[1, *id], [0; 4])));
        tree.changed(&report("a", None, 0, nodes));
        assert!(tree.frames["a"].nodes.len() <= NODES);
        let items = tree.items(1.);
        assert!(told(&items).len() <= ITEMS);
        assert!(told(&items).iter().all(|(_, name)| name.len() <= TEXT));
        for n in 0..FRAMES * 2 {
            tree.changed(&report(&format!("f{n}"), Some("a"), 0, vec![node(1, "rootWebArea", "", &[], [0; 4])]));
        }
        assert_eq!(tree.frames.len(), FRAMES);
        for odd in [json!(null), json!({ "ax_tree_id": "a", "updates": [{ "nodes": [{ "id": "x" }, 3], "root_id": 1.5 }] })] {
            tree.changed(&odd);
            tree.moved(&odd);
        }
    }
}
