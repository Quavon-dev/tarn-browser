// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import SwiftUI
import UniformTypeIdentifiers

/// What an act of the core needs from the user before it runs.
enum Asked {
    case confirm(JSON, call: JSON)
    case choose(JSON)
    case type(title: String, label: String, value: String, call: JSON, field: String = "text", wrong: String? = nil)
    /// A quick link, and what was wrong with it as typed before.
    case link(JSON, wrong: String?)
}

/// Carries out the acts the core offers: what one opens, chooses or asks for comes first, then its call.
enum Doing {
    static func can(_ act: JSON) -> Bool {
        act.words("opens").map { $0 == "site" || Core.panels.contains($0) || Core.settings($0) != nil } ?? true
    }

    static func run(_ act: JSON) {
        if let opens = act.words("opens") { Core.shared.go(opens) } else if let menu = act.shown("menu") { Core.shared.asked = .choose(menu) } else if let form = act.shown("form") {
            Core.shared.asked = .type(title: act.text("label"), label: form.text("label"), value: form.text("value"), call: act.part("call"))
        } else if let pick = act.shown("pick") {
            Picker.show((pick["types"] as? [String] ?? []).map { $0 == "*/*" ? .item : UTType(mimeType: $0) ?? .item }) { url in
                Picker.handOver(url, pick.number("max")) { path, name in send(act.part("call"), ["path": path, "name": name]) }
            }
        } else { send(act.part("call")) }
    }

    @discardableResult static func send(_ call: JSON, _ more: JSON = [:]) -> JSON {
        let whole = call.merging(more) { $1 }
        let answer = Core.shared.call(whole) as? JSON ?? [:]
        if let question = answer.shown("confirm") { Core.shared.asked = .confirm(question, call: whole) }
        if answer.on("back") { Core.shared.turnBack() }
        return answer
    }

    /// The menu behind `held`: a tab's or a quick link's.
    static func menu(_ held: JSON, _ title: String) -> [UIMenuElement] { menu(rows(held)) { choose($0, held, title) } }

    /// The same with what a drag does, as actions of their own.
    static func acts(_ held: JSON, _ title: String) -> [UIAccessibilityCustomAction] {
        let drags = held["tab"] == nil ? [] : Core.shared.ask(held.merging(["do": "tabActs"]) { $1 }) as? [JSON] ?? []
        let names = Set(drags.map { $0.text("label") })
        return drags.map { act in said(act.text("label")) { Core.shared.call(act.part("call")) } }
            + rows(held).filter { $0.words("id") != nil && $0.on("enabled") && !names.contains($0.text("label")) }.map { row in
                said(row.text("label")) { choose(row.text("id"), held, title) }
            }
    }

    /// The menu of a header, a folder, a group or a bookmark of the sidebar.
    static func side(_ named: JSON, _ title: String) -> [UIMenuElement] {
        sided(named).map { row in
            let id = row.text("id")
            if id == "icon" { return UIMenu(title: row.text("label"), children: [UIDeferredMenuElement.uncached { $0(icons(named)) }]) }
            return UIAction(title: row.text("label"), attributes: row.on("enabled") ? [] : .disabled) { _ in side(named, title, row) }
        }
    }

    static func sideActs(_ named: JSON, _ title: String) -> [UIAccessibilityCustomAction] {
        sided(named).filter { $0.on("enabled") && $0.text("id") != "icon" }.map { row in said(row.text("label")) { side(named, title, row) } }
    }

    private static func sided(_ named: JSON) -> [JSON] { Core.shared.ask(named.merging(["do": "sidebarMenu"]) { $1 }) as? [JSON] ?? [] }

    private static func edit(_ named: JSON) -> JSON { command("group", ["id": named["id"] ?? NSNull(), "folder": named.text("on") == "folder"]) }

    private static func side(_ named: JSON, _ title: String, _ row: JSON) {
        let call = named.merging(["do": "sidebarCommand", "act": row.text("id")]) { $1 }
        let answer = Core.shared.call(call)
        if answer as? String == "rename" { Core.shared.asked = .type(title: "Rename", label: "Name", value: title, call: edit(named), field: "name") }
        let asks = answer as? JSON ?? [:]
        if let hint = asks.words("source") { Core.shared.asked = .type(title: row.text("label").replacingOccurrences(of: "\u{2026}", with: ""), label: hint, value: "", call: call, field: "source") }
        if let question = asks.shown("confirm") { Core.shared.asked = .confirm(question, call: call) }
    }

    private static func icons(_ named: JSON) -> [UIMenuElement] {
        let symbols = (Core.shared.call(named.merging(["do": "sidebarCommand", "act": "icon"]) { $1 }) as? JSON)?["icons"] as? [String] ?? []
        let pick = { (icon: String) in _ = Core.shared.call(edit(named).merging(["icon": icon]) { $1 }) }
        return [
            UIAction(title: "None") { _ in pick("") },
            UIAction(title: "Emoji\u{2026}") { _ in Core.shared.asked = .type(title: "Emoji", label: "Emoji", value: "", call: edit(named), field: "icon") },
            UIMenu(options: [.displayInline, .displayAsPalette], children: symbols.map { name in UIAction(title: name, image: Icon.image(name)) { _ in pick(name) } }),
        ]
    }

    private static func said(_ name: String, _ act: @escaping () -> Void) -> UIAccessibilityCustomAction {
        UIAccessibilityCustomAction(name: name) { _ in act(); return true }
    }

    private static func name(_ held: JSON) -> String { held["link"] == nil ? "tab" : "link" }

    private static func rows(_ held: JSON) -> [JSON] { Core.shared.ask(held.merging(["do": name(held) + "Menu"]) { $1 }) as? [JSON] ?? [] }

    private static func choose(_ id: String, _ held: JSON, _ title: String) {
        let answer = Core.shared.call(held.merging(["do": name(held) + "Command", "id": id]) { $1 })
        if answer as? String == "rename" { Core.shared.asked = .type(title: "Rename", label: "Name", value: title, call: command("rename", held)) }
        if let link = (answer as? JSON)?.shown("edit") { Core.shared.asked = .link(link, wrong: nil) }
    }

    private static func menu(_ rows: [JSON], _ choose: @escaping (String) -> Void) -> [UIMenuElement] {
        rows.split { $0.on("separator") }.map { group in
            UIMenu(options: .displayInline, children: group.map { row in
                if row["items"] != nil { return UIMenu(title: row.text("label"), children: menu(row.list("items"), choose)) }
                return UIAction(title: row.text("label"), attributes: row.on("enabled") ? [] : .disabled, state: row.on("checked") ? .on : .off) { _ in choose(row.text("id")) }
            })
        }
    }
}

/// Shows what an act asks, in the system's own dialogs.
struct Asking: ViewModifier {
    @State private var text = ""
    @State private var address = ""

    func body(content: Content) -> some View {
        let asked = Core.shared.asked
        content
            .confirmationDialog(menu.text("title"), isPresented: on("choose"), titleVisibility: .visible) {
                ForEach(menu.list("acts").map { json($0) }, id: \.self) { said in
                    let act = object(said)
                    Button(act.text("label"), role: act.on("danger") ? .destructive : nil) { Doing.run(act) }
                }
            } message: { if let detail = menu.words("detail") { Text(detail) } }
            .alert(question.text("title"), isPresented: on("confirm")) {
                Button("Cancel", role: .cancel) {}
                Button(question.text("act"), role: question.on("danger") ? .destructive : nil) { if case .confirm(_, let call) = asked { Doing.send(call, ["confirmed": true]) } }
            } message: { Text(question.text("detail")) }
            .alert(form.title, isPresented: on("type")) {
                TextField(form.label, text: $text)
                Button("Cancel", role: .cancel) {}
                Button("Save", action: type)
            } message: { if case .type(_, _, _, _, _, let wrong?) = asked { Text(wrong) } }
            .alert(link["link"] is Int ? "Edit Link" : "Add Quick Link", isPresented: on("link")) {
                TextField("Name", text: $text)
                TextField("URL", text: $address).keyboardType(.URL).textInputAutocapitalization(.never).autocorrectionDisabled()
                Button("Cancel", role: .cancel) {}
                Button("Save", action: save)
            } message: { if case .link(_, let wrong?) = asked { Text(wrong) } }
            .onChange(of: form.title + form.value) { if kind == "type" { text = form.value } }
            .onChange(of: kind + json(link)) { if kind == "link" { (text, address) = (link.text("name"), link.text("url")) } }
    }

    private var kind: String {
        switch Core.shared.asked {
        case .choose: "choose"
        case .confirm: "confirm"
        case .type: "type"
        case .link: "link"
        case nil: ""
        }
    }

    private var menu: JSON { if case .choose(let menu) = Core.shared.asked { menu } else { [:] } }
    private var question: JSON { if case .confirm(let question, _) = Core.shared.asked { question } else { [:] } }
    private var form: (title: String, label: String, value: String) {
        if case .type(let title, let label, let value, _, _, _) = Core.shared.asked { (title, label, value) } else { ("", "", "") }
    }

    private var link: JSON { if case .link(let link, _) = Core.shared.asked { link } else { [:] } }

    private func type() {
        guard case .type(let title, let label, _, let call, let field, _) = Core.shared.asked else { return }
        let typed = text
        Core.shared.asked = nil
        if field != "source" { return _ = Doing.send(call, [field: typed]) }
        if let wrong = Core.shared.call(call.merging([field: typed]) { $1 }) as? String { again(.type(title: title, label: label, value: typed, call: call, field: field, wrong: wrong)) }
    }

    /// What is wrong is asked about again, with what was typed.
    private func save() {
        let typed = link.merging(["name": text, "url": address]) { $1 }
        Core.shared.asked = nil
        if let wrong = Core.shared.call(command("saveLink", typed)) as? String { again(.link(typed, wrong: wrong)) }
    }

    /// The system shows the same dialog again only once the one before has gone.
    private func again(_ next: Asked) {
        Task {
            try? await Task.sleep(for: .milliseconds(600))
            if Core.shared.asked == nil { Core.shared.asked = next }
        }
    }

    /// A dialog that closes leaves alone what its button asked next.
    private func on(_ mine: String) -> Binding<Bool> {
        Binding { kind == mine } set: { if !$0, kind == mine { Core.shared.asked = nil } }
    }
}
