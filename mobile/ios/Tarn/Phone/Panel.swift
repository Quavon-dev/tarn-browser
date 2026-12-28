// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import SwiftUI

/// The page menu, a list or find, on a sheet that grows out of the bar.
struct PanelSheet: View {
    let state: PhoneState
    let panel: JSON
    let from: CGRect
    let still: Bool
    let room: CGSize
    let top, presence: CGFloat
    /// On a tablet it lies beside its button instead of at the lower edge.
    let floats: Bool
    /// How tall find is, which the name of the page above it makes room for.
    @Binding var finds: CGFloat
    @State private var down: CGFloat = 0
    @State private var tall: CGFloat = 0
    @Environment(\.dynamicTypeSize) private var type

    var body: some View {
        let look = state.look
        let id = panel.text("id")
        let find = id == "find"
        let width = floats && !type.isAccessibilitySize ? 360 : min(room.width - 16, 560)
        let height = find ? finds : min(floats ? tall + 16 : max(tall + 26, 180), room.height - top - (floats ? 24 : 12))
        let rest = floats ? beside(CGSize(width: width, height: height), find) : CGRect(x: (room.width - width) / 2, y: room.height - 8 - height + down, width: width, height: height)
        Grown(look: look, from: from, to: rest, origin: nil, corner: floats ? Side.corner : 32, still: still, presence: presence, content: Group {
            if id == "find" { Find(panel: panel, look: look, close: close).onGeometryChange(for: CGFloat.self) { $0.size.height } action: { finds = max(56, $0) } } else {
                VStack(spacing: 0) {
                    if !floats { Grabber(look: look, down: $down, still: still, close: close) }
                    ScrollView {
                        Group {
                            switch id {
                            case "menu": PageMenu(panel: panel, page: state.page.at, address: state.address, look: look)
                            case "qr": Code(panel: panel, look: look)
                            default: Shelf(panel: panel, look: look)
                            }
                        }
                        .padding(.horizontal, floats ? 12 : 16)
                        .padding(.top, floats ? 12 : 0)
                        .padding(.bottom, floats ? 4 : 20)
                        .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { tall = $0 }
                    }
                    .scrollBounceBehavior(.basedOnSize)
                    .id(id)
                }
            }
        })
        .animation(still ? nil : motion(still), value: height)
        .accessibilityElement(children: .contain)
        .accessibilityLabel(id == "menu" ? "Page Menu" : panel.words("title") ?? panel.text("hint"))
        .accessibilityAddTraits(id == "find" ? [] : .isModal)
        .accessibilityAction(.escape, close)
    }

    /// Below what it is for, or above it where there is more room.
    private func beside(_ size: CGSize, _ find: Bool) -> CGRect {
        let (x, below) = (min(max(12, from.midX - size.width / 2), room.width - 12 - size.width), from.maxY + 8)
        let up = below + size.height > room.height - 12 && from.minY - top > room.height - from.maxY
        let y = min(max(top + 12, up ? from.minY - 8 - size.height : below), room.height - 12 - size.height)
        return CGRect(origin: CGPoint(x: x, y: find ? from.minY : y), size: size)
    }

    private func close() { Core.shared.go("page") }
}

/// What a sheet is pulled down by.
struct Grabber: View {
    let look: Look
    @Binding var down: CGFloat
    let still: Bool
    let close: () -> Void

    var body: some View {
        Capsule().fill(look.text.opacity(look.light ? 0.24 : 0.36))
            .frame(width: 38, height: 5).padding(.top, 10)
            .frame(maxWidth: .infinity, minHeight: 26, alignment: .top)
            .contentShape(.rect)
            .gesture(DragGesture(coordinateSpace: .global)
                .onChanged { down = max(0, $0.translation.height) }
                .onEnded { move in
                    if down > 90 || move.velocity.height > 450 { close() } else { withAnimation(motion(still)) { down = 0 } }
                })
            .accessibilityHidden(true)
    }
}

/// Rows that belong together, on a tile of the sheet.
struct Rows<Content: View>: View {
    let look: Look
    var fill: Color?
    @ViewBuilder let content: Content

    var body: some View {
        VStack(spacing: 0) {
            // The line above the first row lies outside the tile, which cuts it off.
            Group { content }.overlay(alignment: .top) { look.text.opacity(0.14).frame(height: 0.5).offset(y: -0.5) }
        }
        .background(fill ?? look.tile, in: .rect(cornerRadius: fit(16)))
        .clipShape(.rect(cornerRadius: fit(16)))
    }
}

private struct PageMenu: View {
    let panel, page: JSON
    let address: Address?
    let look: Look
    @State private var more = false
    @Environment(\.dynamicTypeSize) private var type

    var body: some View {
        let tiles = panel.list("tiles").filter(Doing.can)
        VStack(spacing: 14) {
            steps(tiles.first { $0.text("id") == "copyLink" })
            LazyVGrid(columns: Array(repeating: GridItem(spacing: 9, alignment: .top), count: type.isAccessibilitySize ? 2 : 4), spacing: 9) {
                if let find = tiles.first(where: { $0.text("id") == "find" }) { square(find, "Find in Page") }
                ForEach(["pin", "favorite"], id: \.self) { name in if let act = panel.shown(name) { square(act) } }
                if let share = tiles.first(where: { $0.text("id") == "share" }) { square(share) }
            }
            Rows(look: look) {
                if page.shown("site") != nil {
                    row(["label": "Site Settings", "glyph": "shield", "opens": "site"], badge: Color(hex: "#2f5bb8"), value: page.list("levels").first { $0.text("id") == page.text("level") }?.text("name"))
                }
                row(["label": "Settings", "glyph": "gear", "opens": "settings"], badge: Color(hex: "#6b7179"))
                if !more {
                    Button { withAnimation(motion(look.still)) { more = true } } label: { Line(look: look, glyph: "ellipsis", label: "More", badge: Color(hex: "#6b7179")) { Icon("chevron-down", 18) } }.buttonStyle(Sinks())
                }
            }
            if more { rest }
        }
    }

    @ViewBuilder private var rest: some View {
        Rows(look: look) {
            if let save = panel.shown("save") { row(save) }
            if let reader = panel.list("tiles").first(where: { $0.text("id") == "reader" }), reader.on("enabled") { row(reader) }
            if let dark = panel.shown("dark") {
                Line(look: look, glyph: dark.text("glyph"), label: dark.text("label")) {
                    Toggle(dark.text("label"), isOn: Binding { dark.on("on") } set: { _ in Core.shared.call(dark.part("call")) }).labelsHidden().tint(look.accent)
                }
            }
            if let zoom = panel.shown("zoom") {
                Line(look: look, glyph: "zoom-in", label: zoom.text("label")) {
                    ForEach([("out", "minus"), ("reset", ""), ("in", "plus")], id: \.0) { name, glyph in
                        let step = zoom.part(name)
                        Button { Core.shared.call(step.part("call")) } label: {
                            Group { if glyph.isEmpty { Text(zoom.text("value")).font(.callout).monospacedDigit() } else { Icon(glyph, 18) } }.frame(minWidth: 44, minHeight: 44)
                        }
                        .buttonStyle(Sinks()).accessibilityLabel(step.text("label")).accessibilityValue(glyph.isEmpty ? zoom.text("value") : "")
                    }
                }
            }
            if let size = panel.shown("responsive") { row(["label": size.text("label"), "glyph": "smartphone", "call": size.part("call")], value: size.text("value")) }
        }
        ForEach(["capture", "acts", "extensions", "library", "more"], id: \.self) { name in
            // Settings has its row above.
            let acts = panel.list(name).filter { Doing.can($0) && $0.text("opens") != "settings" }.map { json($0) }
            if !acts.isEmpty { Rows(look: look) { ForEach(Array(acts.enumerated()), id: \.offset) { _, said in row(object(said), value: object(said).words("count")) } } }
        }
    }

    private func steps(_ link: JSON?) -> some View {
        let steps = panel.list("steps")
        return VStack(spacing: 4) {
            // The page chose this title itself, so it is no part of the address.
            if panel.words("host") != nil { Text(panel.text("title")).font(.system(.subheadline, weight: .semibold)).lineLimit(1).padding(.horizontal, 12) }
            HStack(spacing: 0) {
                ForEach(Array(steps.prefix(2).enumerated()), id: \.offset) { step($1, $1.text("glyph")) }
                Button { Core.shared.go("page"); Core.shared.call(command("field", ["new": false])) } label: {
                    site.padding(.horizontal, 14).frame(maxWidth: 190, minHeight: 40).background(address.map { $0.glass && $0.secure && !$0.warned } == true ? look.address : look.address.solid, in: .capsule).frame(minHeight: 44)
                }
                .buttonStyle(Sinks(fades: false)).accessibilityLabel(panel.text("edits")).frame(maxWidth: .infinity)
                if let link { step(link, "link") }
                if steps.count > 2 { step(steps[2], steps[2].text("glyph")) }
            }
        }
        .foregroundStyle(look.text)
        .padding(.horizontal, -8)
    }

    /// The host as the address shows it.
    private var site: some View {
        HStack(spacing: 6) {
            if let address, address.warned || address.secure { Icon(address.warned ? "shield-alert" : "lock", address.warned ? 15 : 13) }
            Text(address?.host ?? panel.text("title")).font(.system(.subheadline, weight: .medium)).lineLimit(1).keepsEnd(of: address?.host ?? "")
        }
        .foregroundStyle(address?.warned == true ? look.addressWarning : look.addressText)
    }

    private func step(_ act: JSON, _ glyph: String) -> some View {
        Holds(name: "Page History", tap: { run(act) }, hold: act.shown("held").map { held in { Doing.run(held) } }) { Icon(glyph, 21).frame(width: 46, height: 44) }.modifier(Usable(act: act)).accessibilityLabel(act.text("label"))
    }

    private func square(_ act: JSON, _ name: String? = nil) -> some View {
        Button { run(act) } label: {
            VStack(spacing: 5) {
                Icon(act.text("glyph"), 22).frame(maxWidth: .infinity, minHeight: 58).background(act.on("on") ? look.accent.opacity(0.24) : look.tile, in: .rect(cornerRadius: fit(16)))
                Text(name ?? act.text("label")).font(.caption).lineLimit(2).multilineTextAlignment(.center)
            }
            .foregroundStyle(look.text)
        }
        .buttonStyle(Sinks()).modifier(Usable(act: act)).accessibilityAddTraits(act.on("on") ? .isSelected : [])
    }

    private func row(_ act: JSON, badge: Color? = nil, value: String? = nil) -> some View {
        Button { run(act) } label: {
            Line(look: look, glyph: act.text("glyph"), label: act.text("label"), badge: badge, ring: act.shown("ring")) { if let value { Text(value).font(.subheadline) } }
        }
        .buttonStyle(Sinks()).modifier(Usable(act: act)).accessibilityLabel(act.part("ring").words("label") ?? [act.text("label"), value ?? ""].filter { !$0.isEmpty }.joined(separator: ", "))
    }

    /// The menu makes room for what a call does to the page.
    private func run(_ act: JSON) {
        if act.words("opens") == nil { Core.shared.go("page") }
        Doing.run(act)
    }
}

private struct Usable: ViewModifier {
    let act: JSON

    func body(content: Content) -> some View {
        let on = act["enabled"] as? Bool ?? true
        content.disabled(!on).opacity(on ? 1 : 0.35)
    }
}

/// A row of a sheet: its glyph, on a badge of its own colour or plain, its name and what is at its end.
struct Line<End: View>: View {
    let look: Look
    let glyph, label: String
    var badge: Color?
    /// How far the downloads are, around the glyph.
    var ring: JSON?
    @ViewBuilder let end: End
    @Environment(\.dynamicTypeSize) private var type

    var body: some View {
        HStack(spacing: 12) {
            Group { if glyph == Loads.glyph { Loads(ring: ring, look: look) } else { Icon(glyph, badge == nil ? 20 : 16) } }.foregroundStyle(badge == nil ? look.text : .white)
                .frame(width: 28, height: 28).background(badge ?? .clear, in: .rect(cornerRadius: fit(8)))
            // Large text leaves no room for both beside each other.
            (type.isAccessibilitySize ? AnyLayout(VStackLayout(alignment: .leading)) : AnyLayout(HStackLayout(spacing: 12))) {
                Text(label).font(.system(.callout, weight: .medium)).frame(maxWidth: .infinity, alignment: .leading)
                end
            }
        }
        .foregroundStyle(look.text)
        .padding(.horizontal, 14)
        .frame(minHeight: 50)
        .contentShape(.rect)
    }
}

/// History, bookmarks, the reading list, downloads or what a search of the tabs found.
private struct Shelf: View {
    let panel: JSON
    let look: Look

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack(spacing: 4) {
                if let up = panel.shown("up") { button("chevron-left", "Back") { Core.shared.call(up) } }
                Text(panel.text("title")).font(.system(.title2, weight: .bold)).foregroundStyle(look.text).accessibilityAddTraits(.isHeader)
                Spacer(minLength: 8)
                ForEach(panel.list("acts").map { json($0) }, id: \.self) { said in
                    let act = object(said)
                    button(act.text("glyph"), act.text("label")) { Doing.run(act) }
                }
                button("close", "Close") { Core.shared.go("page") }
            }
            if let search = panel.shown("search") { Search(hint: search.text("hint"), given: search.text("text"), look: look, now: panel.text("id") == "findTabs") }
            if let note = panel.words("note") { Text(note).font(.footnote).foregroundStyle(look.muted) }
            if let empty = panel.words("empty"), !empty.isEmpty { Text(empty).font(.callout).foregroundStyle(look.muted).frame(maxWidth: .infinity, minHeight: 120) }
            ForEach(Array(panel.list("sections").enumerated()), id: \.offset) { _, section in
                if !section.text("title").isEmpty || !section.list("acts").isEmpty {
                    HStack {
                        Text(section.text("title")).font(.system(.subheadline, weight: .semibold)).foregroundStyle(look.text).accessibilityAddTraits(.isHeader)
                        Spacer()
                        ForEach(section.list("acts").map { json($0) }, id: \.self) { said in
                            Button(object(said).text("label")) { Doing.run(object(said)) }.font(.subheadline).tint(look.text).frame(minHeight: 44)
                        }
                    }
                }
                Rows(look: look) { ForEach(section.list("rows").map { json($0) }, id: \.self) { Entry(row: object($0), look: look, marks: panel.text("id") == "bookmarks") } }
            }
        }
        .onChange(of: fresh?.text("key"), initial: true) { if let form = fresh?.list("acts").first(where: { $0["form"] != nil }) { Doing.run(form) } }
    }

    /// The row just made, whose name is asked for.
    private var fresh: JSON? { panel.list("sections").flatMap { $0.list("rows") }.first { $0.on("renaming") } }

    private func button(_ glyph: String, _ name: String, _ press: @escaping () -> Void) -> some View {
        Button(action: press) { Icon(glyph, 19).foregroundStyle(look.text).frame(width: 44, height: 44) }.buttonStyle(Sinks()).accessibilityLabel(name)
    }

    private struct Entry: View {
        let row: JSON
        let look: Look
        let marks: Bool

        var body: some View {
            let site = Site(0, tile: ["label": row.text("label"), "host": row.words("status") ?? row.text("detail"), "icon": row["icon"] ?? NSNull(), "call": row.part("call")])
            let acts = row.list("acts")
            HStack(spacing: 0) {
                Button { if let call = row.shown("call") { Doing.send(call) } } label: {
                    HStack(spacing: 12) {
                        SiteIcon(site: site, look: look, size: 30, corner: 8, glyph: row.text("glyph"))
                        VStack(alignment: .leading, spacing: 1) {
                            Text(site.title).font(.callout).foregroundStyle(look.text).lineLimit(2).keepsHost(site.title)
                            if !site.detail.isEmpty { Text(site.detail).font(.footnote).foregroundStyle(row.on("failed") ? look.text : look.muted) }
                            if let share = row["share"] as? Double { ProgressView(value: share).tint(look.accent).padding(.top, 3) }
                        }
                        .multilineTextAlignment(.leading)
                        Spacer(minLength: 0)
                    }
                    .padding(.leading, 14).padding(.vertical, 8)
                    .frame(minHeight: 56)
                    .contentShape(.rect)
                }
                .buttonStyle(Sinks())
                .disabled(row.shown("call") == nil)
                .overlay { if marks, row.part("call").text("do") == "link" { Commanded { Doing.send(row.part("call"), ["stays": true]) } } }
                if acts.count > 2 {
                    Menu { ForEach(acts.map { json($0) }, id: \.self) { act(object($0)) } } label: { face("ellipsis") }.accessibilityLabel(row.text("more"))
                } else {
                    ForEach(acts.map { json($0) }, id: \.self) { said in
                        Button { Doing.run(object(said)) } label: { face(object(said).text("glyph")) }.buttonStyle(Sinks()).accessibilityLabel(object(said).text("label"))
                    }
                }
            }
        }

        private func act(_ act: JSON) -> some View { Button(act.text("label"), role: act.on("danger") ? .destructive : nil) { Doing.run(act) } }
        private func face(_ glyph: String) -> some View { Icon(glyph, 18).foregroundStyle(look.text).frame(width: 44, height: 48) }
    }
}

/// Takes a click made with ⌘ held and leaves every other touch to what lies beneath.
private struct Commanded: UIViewRepresentable {
    let press: () -> Void

    func makeUIView(context _: Context) -> Area { Area() }
    func updateUIView(_ area: Area, context _: Context) { area.press = press }

    final class Area: UIControl {
        var press: () -> Void = {}

        init() {
            super.init(frame: .zero)
            isAccessibilityElement = false
            addAction(UIAction { [weak self] _ in self?.press() }, for: .touchUpInside)
        }

        @available(*, unavailable) required init?(coder _: NSCoder) { nil }

        override func hitTest(_ point: CGPoint, with event: UIEvent?) -> UIView? { event?.modifierFlags.contains(.command) == true ? super.hitTest(point, with: event) : nil }
    }
}

/// A search field whose text the core keeps.
struct Search: View {
    let hint, given: String
    let look: Look
    var now = false
    @State private var text = ""
    @FocusState private var focus: Bool

    var body: some View {
        HStack(spacing: 10) {
            Icon("search", 18).foregroundStyle(look.text)
            TextField(hint, text: $text, prompt: Text(hint).foregroundStyle(look.muted)).foregroundStyle(look.text).tint(look.accent)
                .textInputAutocapitalization(.never).autocorrectionDisabled().submitLabel(.search).focused($focus)
            if !text.isEmpty { Button { text = "" } label: { Icon("close", 16).foregroundStyle(look.text).frame(width: 44, height: 44) }.buttonStyle(Sinks()).accessibilityLabel("Clear") }
        }
        .padding(.leading, 14)
        .frame(minHeight: 46)
        .background(look.field, in: .capsule)
        .onAppear { (text, focus) = (given, now) }
        .onChange(of: text) { if text != given { Core.shared.call(command("panelText", ["text": text])) } }
    }
}

/// Searches the page, over the keyboard, while the page stays in reach.
private struct Find: View {
    let panel: JSON
    let look: Look
    let close: () -> Void
    @State private var text = ""
    @FocusState private var focus: Bool
    @Environment(\.dynamicTypeSize) private var type

    var body: some View {
        let line = type.isAccessibilitySize ? AnyLayout(VStackLayout(alignment: .leading, spacing: 0)) : AnyLayout(HStackLayout(spacing: 0))
        line {
            TextField(panel.text("hint"), text: $text, prompt: Text(panel.text("hint")).foregroundStyle(look.muted)).foregroundStyle(look.text).tint(look.accent)
                .textInputAutocapitalization(.never).autocorrectionDisabled().submitLabel(.search).focused($focus)
                .onSubmit { step("next") }
            HStack(spacing: 0) {
                Text(panel.text("count")).font(.footnote).foregroundStyle(look.text).lineLimit(1).minimumScaleFactor(0.6).padding(.trailing, 6)
                if type.isAccessibilitySize { Spacer(minLength: 0) }
                ForEach(["previous", "next"], id: \.self) { name in
                    let act = panel.part(name)
                    Button { step(name) } label: { Icon(act.text("glyph"), 20).foregroundStyle(look.text).frame(width: 44, height: 48) }.buttonStyle(Sinks()).accessibilityLabel(act.text("label"))
                }
                Button(action: close) { Icon("close", 19).foregroundStyle(look.text).frame(width: 44, height: 48) }.buttonStyle(Sinks()).accessibilityLabel("Close")
            }
            .layoutPriority(1)
        }
        .padding(.leading, 20).padding(.trailing, 6).padding(.vertical, 4)
        .fixedSize(horizontal: false, vertical: true)
        .onAppear { (text, focus) = (panel.text("text"), panel.text("text").isEmpty) }
        .onChange(of: text) { if text != panel.text("text") { Core.shared.call(command("panelText", ["text": text])) } }
    }

    private func step(_ name: String) { Core.shared.call(panel.part(name).part("call")) }
}

/// The page's address as a code another device's camera reads, dark on white in every theme.
private struct Code: View {
    let panel: JSON
    let look: Look

    var body: some View {
        VStack(spacing: 14) {
            Text(panel.text("title")).font(.headline).foregroundStyle(look.text).accessibilityAddTraits(.isHeader)
            if let rows = panel["modules"] as? [String] {
                Canvas { drawing, size in
                    let each = size.width / CGFloat(rows.count + 8)
                    for (y, row) in rows.enumerated() {
                        for (x, dark) in row.enumerated() where dark == "1" {
                            drawing.fill(Path(CGRect(x: CGFloat(x + 4) * each, y: CGFloat(y + 4) * each, width: each + 0.5, height: each + 0.5)), with: .color(.black))
                        }
                    }
                }
                .frame(width: 230, height: 230)
                .background(.white, in: .rect(cornerRadius: fit(16)))
                .accessibilityLabel(panel.text("spoken"))
                .accessibilityAddTraits(.isImage)
            }
            if let host = panel.words("host") { Text(host).font(.subheadline.weight(.medium)).foregroundStyle(look.text) }
            Text(panel.text("note")).font(.footnote).foregroundStyle(look.muted).multilineTextAlignment(.center)
        }
        .frame(maxWidth: .infinity)
    }
}
