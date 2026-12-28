// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import SwiftUI

/// Settings and what lives in it, notes and spaces among them: a list that opens pages.
struct Settings: View {
    let state: PhoneState
    @State private var query = ""

    var body: some View {
        if let stop = Core.shared.stops.last {
            if let page = state.turned?.at, page.text("id") == stop.id { Turned(page: page, stop: stop, look: state.look).id(stop) }
        } else { list }
    }

    private var list: some View {
        let look = state.look
        let found = query.isEmpty ? state.settings.at.list("sections") : Core.shared.ask(command("settingsSearch", ["text": query])) as? [JSON] ?? []
        return VStack(spacing: 0) {
            Head(title: "Settings", look: look, back: nil)
            ScrollView {
                VStack(spacing: 14) {
                    Field(field: ["label": "Search settings", "hint": "Search settings", "value": query], look: look, glyph: "search") { query = $0 }
                    if found.isEmpty { Text("Nothing found.").font(.callout).foregroundStyle(look.muted).padding(.top, 30) }
                    Group {
                        Rows(look: look, fill: look.group) {
                            ForEach(found.map { json($0) }, id: \.self) { said in
                                let row = object(said)
                                Button { Core.shared.turn(to: row.text("opens"), row: row.words("row")) } label: {
                                    Line(look: look, glyph: row.text("glyph"), label: row.words("name") ?? row.text("label"), badge: row.words("color").map(Color.init(hex:))) {
                                        if let note = row.words("note") { Text(note).font(.footnote).foregroundStyle(look.muted) }
                                        Icon("chevron-right", 16).foregroundStyle(look.muted)
                                    }
                                }
                                .buttonStyle(Sinks())
                            }
                        }
                    }
                }
                .padding(.horizontal, 16).padding(.bottom, 24)
                .frame(maxWidth: 720).frame(maxWidth: .infinity)
            }
        }
    }
}

/// The name of a screen that fills the window, with the ways out of it.
struct Head<More: View>: View {
    let title: String
    let look: Look
    let back: (() -> Void)?
    @ViewBuilder var more: More

    var body: some View {
        HStack(spacing: 4) {
            if let back { Button(action: back) { Icon("chevron-left", 22).frame(width: 44, height: 48) }.buttonStyle(Sinks()).accessibilityLabel("Back") }
            Text(title).font(.system(back == nil ? .title : .title2, weight: .bold)).lineLimit(2).keepsHost(title).minimumScaleFactor(0.75).padding(.leading, back == nil ? 8 : 0).accessibilityAddTraits(.isHeader)
            Spacer(minLength: 8)
            more
            Button("Done") { Core.shared.leave() }.font(.system(.body, weight: .semibold)).tint(look.accent).frame(minHeight: 48).padding(.horizontal, 8)
        }
        .foregroundStyle(look.text)
        .padding(.horizontal, 8)
    }
}

extension Head where More == EmptyView {
    init(title: String, look: Look, back: (() -> Void)?) { self.init(title: title, look: look, back: back) {} }
}

/// One page: blocks of rows, each with its title and note.
private struct Turned: View {
    let page: JSON
    let stop: Core.Stop
    let look: Look

    var body: some View {
        let blocks = page.list("blocks")
        VStack(spacing: 0) {
            Head(title: page.text("title"), look: look, back: { Core.shared.turnBack() }) {
                if let cancel = page.shown("cancel") { Button("Cancel") { Doing.send(cancel) }.tint(look.muted).frame(minHeight: 48).padding(.horizontal, 8) }
            }
            ScrollViewReader { place in
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 8) {
                        if let message = page.shown("message") {
                            Text(message.text("text")).font(.callout).foregroundStyle(message.text("tone") == "warning" ? look.secure.alert : look.secure.text)
                                .padding(14).frame(maxWidth: .infinity, alignment: .leading).background(look.secure.question, in: .rect(cornerRadius: fit(16))).id("message")
                                .onAppear { AccessibilityNotification.Announcement(message.text("text")).post() }
                        }
                        ForEach(blocks.indices, id: \.self) { at in
                            let (block, rows) = (blocks[at], blocks[at].list("rows"))
                            if let title = block.words("title") { Text(title).font(.headline).foregroundStyle(look.text).padding(.leading, 4).padding(.top, 14).accessibilityAddTraits(.isHeader) }
                            if !rows.isEmpty {
                                Rows(look: look, fill: look.group) { ForEach(rows.map(Row.init)) { SettingsRow(row: $0.at, look: look).id($0.id) } }
                            }
                            if let note = block.words("note") { Text(note).font(.footnote).foregroundStyle(look.muted).padding(.horizontal, 14).padding(.bottom, 6) }
                        }
                    }
                    .padding(.horizontal, 16).padding(.top, 6).padding(.bottom, 32)
                    .frame(maxWidth: 720).frame(maxWidth: .infinity)
                }
                .scrollDismissesKeyboard(.interactively)
                .onAppear {
                    guard let row = stop.row, let at = blocks.firstIndex(where: { $0.list("rows").contains { $0.text("key") == row } }) else { return }
                    // The lazy stack knows a row only once its block is laid out.
                    place.scrollTo(at)
                    Task { place.scrollTo(row, anchor: .center) }
                }
                .onChange(of: page.shown("message").map(json)) { _, now in if now != nil { withAnimation(motion(look.still)) { place.scrollTo("message", anchor: .top) } } }
            }
        }
    }

    private struct Row: Identifiable {
        let at: JSON
        var id: String { at.text("key") }
    }
}

/// One row of a page, whichever kind the core makes it.
struct SettingsRow: View {
    let row: JSON
    let look: Look

    var body: some View {
        switch row.text("kind") {
        case "switch":
            Toggle(isOn: Binding { row.on("on") } set: { _ in run(row) }) { words }.tint(look.own.accent).padding(.horizontal, 16).padding(.vertical, 10).frame(minHeight: 56)
        case "choice":
            if row.on("menu") { menu } else { stacked { Segments(choices: choices, look: look, colors: look.own) } }
        case "open": open
        case "item": item
        case "acts": stacked { Buttons(acts: row.list("acts"), look: look, press: run, can: Self.can) }
        case "text":
            let warns = row.text("tone") == "warning"
            Text(row.text("label")).font(.subheadline).foregroundStyle(warns ? look.secure.alert : row.text("tone") == "muted" ? look.muted : look.text)
                .padding(.horizontal, 16).padding(.vertical, 10).frame(maxWidth: .infinity, alignment: .leading).background(warns ? look.secure.question : .clear)
        case "form": Form(row: row, look: look)
        case "swatches", "icons": stacked { Flow(gap: 0) { ForEach(row.list("options").map { json($0) }, id: \.self) { mark(object($0)) } } }
        case "colors": VStack(spacing: 10) { ForEach(row.list("fields").map { $0.text("name") }, id: \.self, content: color) }.padding(16)
        case "themes": LazyVGrid(columns: [GridItem(.adaptive(minimum: 140), spacing: 14)], spacing: 14) { ForEach(row.list("cards").map { json($0) }, id: \.self) { said in ThemeCard(card: object(said), look: look) { run(object(said)) } } }.padding(14)
        case "shield": numbers
        case "week": Week(row: row, look: look)
        case "question": Pending(row: row, look: look)
        default: EmptyView()
        }
    }

    /// Within Settings an act opens a page of it.
    private static func can(_ act: JSON) -> Bool { act["opens"] is String || Doing.can(act) }

    private func run(_ act: JSON) {
        if let page = act.words("opens") { Core.shared.turn(to: page, row: act.words("row"), from: row.words("key")) } else { Doing.run(act) }
    }

    @ViewBuilder private var words: some View {
        if row.words("label") != nil || row.words("note") != nil {
            VStack(alignment: .leading, spacing: 2) {
                if let label = row.words("label") { Text(label).font(.callout).foregroundStyle(look.text) }
                if let note = row.words("note") { Text(note).font(.footnote).foregroundStyle(look.muted) }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    private func stacked(@ViewBuilder _ control: () -> some View) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            words
            control()
        }
        .padding(.horizontal, 16).padding(.vertical, 10).frame(maxWidth: .infinity, alignment: .leading)
    }

    private var choices: [Choice] { row.list("options").map { option in Choice(label: option.text("label"), chosen: option.on("chosen")) { run(option) } } }

    private var menu: some View {
        HStack(spacing: 12) {
            words
            Menu {
                ForEach(row.list("options").map { json($0) }, id: \.self) { said in
                    let option = object(said)
                    Button { run(option) } label: { if option.on("chosen") { Label(option.text("label"), systemImage: "checkmark") } else { Text(option.text("label")) } }
                }
            } label: {
                HStack(spacing: 6) {
                    Text(row.list("options").first { $0.on("chosen") }?.text("label") ?? "").font(.callout).lineLimit(2).multilineTextAlignment(.trailing)
                    Icon("chevrons-up-down", 14)
                }
                .foregroundStyle(look.text).frame(minHeight: 48)
            }
            .accessibilityLabel(row.text("label"))
        }
        .padding(.horizontal, 16).padding(.vertical, 4)
    }

    private var open: some View {
        HStack(spacing: 0) {
            Button { run(row) } label: {
                HStack(spacing: 12) {
                    let color = row.words("color").map(Color.init(hex:))
                    if let glyph = row.words("glyph") {
                        Icon(glyph, color == nil ? 20 : 16).foregroundStyle(color == nil ? look.text : .white).frame(width: 28, height: 28).background(color ?? .clear, in: .rect(cornerRadius: fit(8)))
                    } else if let color { Circle().fill(color).frame(width: 14, height: 14) }
                    words
                    if let value = row.words("value") { Text(value).font(.subheadline).foregroundStyle(look.muted).multilineTextAlignment(.trailing) }
                    if row["opens"] != nil { Icon("chevron-right", 16).foregroundStyle(look.muted) }
                }
                .padding(.leading, 16).padding(.trailing, 12).padding(.vertical, 10).frame(minHeight: 56).contentShape(.rect)
            }
            .buttonStyle(Sinks())
            small(row.list("acts"))
        }
    }

    private var item: some View {
        let acts = row.list("acts").filter(Self.can)
        return VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 0) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(row.text("label")).font(.callout).foregroundStyle(look.text)
                    if let detail = row.words("detail"), !detail.isEmpty { Text(detail).font(.footnote).foregroundStyle(look.muted) }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                small(acts.filter { $0["glyph"] != nil })
            }
            if case let wide = acts.filter({ $0["glyph"] == nil }), !wide.isEmpty { Buttons(acts: wide, look: look, press: run, can: Self.can) }
            if !choices.isEmpty { Segments(choices: choices, look: look, colors: look.own) }
        }
        .padding(.leading, 16).padding(.trailing, acts.contains { $0["glyph"] != nil } ? 6 : 16).padding(.vertical, 10).frame(minHeight: 56)
    }

    private func small(_ acts: [JSON]) -> some View {
        ForEach(acts.map { json($0) }, id: \.self) { said in
            Button { run(object(said)) } label: { Icon(object(said).words("glyph") ?? "ellipsis", 19).foregroundStyle(look.muted).frame(width: 44, height: 48) }
                .buttonStyle(Sinks()).accessibilityLabel(object(said).text("label"))
        }
    }

    /// A colour or a symbol to choose.
    private func mark(_ option: JSON) -> some View {
        let (chosen, color) = (option.on("chosen"), option.words("color").map(Color.init(hex:)))
        return Button { run(option) } label: {
            Group {
                if let glyph = option.words("glyph") {
                    Icon(glyph, 21).foregroundStyle(chosen ? look.own.onAccent : look.text).frame(width: 44, height: 44).background(chosen ? look.own.accent : .clear, in: .rect(cornerRadius: fit(12)))
                } else {
                    Circle().fill(color ?? look.own.control).frame(width: 28, height: 28)
                        .overlay { if color == nil { Icon(option.text("id") == "custom" ? "plus" : "close", 14).foregroundStyle(look.muted) } }
                        .padding(5).overlay { if chosen { Circle().strokeBorder(look.accent, lineWidth: 2.5) } }
                }
            }
            .frame(width: 48, height: 48)
        }
        .buttonStyle(Sinks()).accessibilityLabel(option.text("label")).accessibilityAddTraits(chosen ? .isSelected : [])
    }

    private func color(_ name: String) -> some View {
        let field = row.list("fields").first { $0.text("name") == name } ?? [:]
        return HStack(spacing: 12) {
            Circle().fill(field.color("color")).frame(width: 28, height: 28)
            Text(field.text("label")).font(.subheadline).foregroundStyle(look.text).frame(maxWidth: .infinity, alignment: .leading)
            Field(field: field, look: look, done: { Doing.send(field.part("call"), ["text": $0]) }) { _ in }
        }
    }

    private var numbers: some View {
        VStack(spacing: 12) {
            ShieldCard(faces: row, still: look.still)
            HStack(alignment: .top) {
                ForEach(row.list("numbers").map { json($0) }, id: \.self) { said in
                    VStack(spacing: 2) {
                        Text(object(said).text("value")).font(.system(.title3, weight: .semibold)).foregroundStyle(look.text)
                        Text(object(said).text("label")).font(.footnote).foregroundStyle(look.muted)
                    }
                    .frame(maxWidth: .infinity)
                }
            }
            if let since = row.words("since") { Text(since).font(.footnote).foregroundStyle(look.muted) }
        }
        .padding(16)
    }
}

/// Acts side by side, below each other where they do not fit.
struct Buttons: View {
    let acts: [JSON]
    let look: Look
    var press: @MainActor (JSON) -> Void = Doing.run
    var can: @MainActor (JSON) -> Bool = Doing.can

    var body: some View {
        Flow(gap: 8) {
            ForEach(acts.filter(can).map { json($0) }, id: \.self) { said in
                let act = object(said)
                let on = act["enabled"] as? Bool ?? true
                if act.part("pick").text("kind") == "clipboard" {
                    // The system's own button reads the clipboard without asking.
                    PasteButton(payloadType: String.self) { copied in Task { @MainActor in _ = Doing.send(object(said).part("call"), ["text": copied.first ?? ""]) } }
                        .labelStyle(.titleOnly).buttonBorderShape(.capsule).controlSize(.large).tint(look.own.accent).accessibilityLabel(act.text("label"))
                } else {
                    Button { press(act) } label: {
                        Text(act.text("label")).font(.system(.callout, weight: .medium))
                            .foregroundStyle(act.on("danger") ? look.secure.danger : act.on("main") ? look.own.onAccent : look.text)
                            .padding(.horizontal, 16).padding(.vertical, 8).frame(minHeight: 44)
                            .background(act.on("danger") ? look.secure.question : act.on("main") ? look.own.accent : look.own.control, in: .rect(cornerRadius: fit(22)))
                    }
                    .buttonStyle(Sinks()).disabled(!on).opacity(on ? 1 : 0.45)
                }
            }
        }
    }
}

private struct Week: View {
    let row: JSON
    let look: Look

    var body: some View {
        let days = row.list("days")
        let most = max(1, days.map { $0.number("value") }.max() ?? 1)
        VStack(alignment: .leading, spacing: 12) {
            Group {
                if let label = row.words("label") { Text(label).font(.callout) }
                Text(row.text("total")).font(.system(.title2, weight: .semibold))
            }
            .accessibilityHidden(true)
            HStack(spacing: 8) {
                ForEach(days.indices, id: \.self) { at in
                    VStack(spacing: 4) {
                        RoundedRectangle(cornerRadius: fit(6)).fill(look.own.control).frame(width: 18, height: 72)
                            .overlay(alignment: .bottom) { RoundedRectangle(cornerRadius: fit(6)).fill(look.own.accent).frame(height: days[at].number("value") > 0 ? 72 * max(0.06, CGFloat(days[at].number("value")) / CGFloat(most)) : 0) }
                        Text(days[at].text("label")).font(.caption).foregroundStyle(look.muted)
                    }
                    .frame(maxWidth: .infinity)
                }
            }
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(row.text("spoken"))
            ForEach(row.list("sites").map { json($0) }, id: \.self) { said in
                VStack(spacing: 4) {
                    HStack {
                        Text(object(said).text("host"))
                        Spacer()
                        Text(object(said).text("value")).foregroundStyle(look.muted)
                    }
                    .font(.subheadline)
                    Capsule().fill(look.own.control).frame(height: 4)
                        .overlay { GeometryReader { Capsule().fill(look.own.accent).frame(width: $0.size.width * min(1, max(0, object(said)["share"] as? Double ?? 0))) } }
                }
                .accessibilityElement(children: .combine)
            }
        }
        .foregroundStyle(look.text)
        .padding(16)
    }
}

/// A question of the core's that stands on the page, in the colours no theme reaches.
private struct Pending: View {
    let row: JSON
    let look: Look
    @State private var wait = Wait()
    @AccessibilityFocusState private var heard: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            VStack(alignment: .leading, spacing: 8) {
                Text(row.text("title")).font(.headline).foregroundStyle(look.secure.text)
                ForEach(row["lines"] as? [String] ?? [], id: \.self) { Text($0).font(.subheadline).foregroundStyle(look.secure.muted) }
            }
            .accessibilityElement(children: .combine)
            .accessibilityFocused($heard)
            ForEach(row.list("acts").map { json($0) }, id: \.self) { said in
                let act = object(said)
                Push(label: act.text("label"), secure: look.secure, main: act.on("main")) { Doing.run(act) }
                    .waits(act.number("waits") > 0 && !wait.ready)
                    .disabled(!(act["enabled"] as? Bool ?? true))
            }
        }
        .padding(16)
        .background(look.secure.question)
        .onChange(of: json(row), initial: true) { wait.stand($1, row.list("acts").map { $0.number("waits") }.max() ?? 0) }
        .onAppear { heard = true }
    }
}

/// Fields that go together. A secret stays here until its act takes it, never in a draft.
private struct Form: View {
    let row: JSON
    let look: Look
    @State private var secrets: [String: String] = [:]

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            if let label = row.words("label") { Text(label).font(.callout).foregroundStyle(look.text) }
            if let note = row.words("note") { Text(note).font(.footnote).foregroundStyle(look.muted) }
            ForEach(row.list("fields").map { $0.text("name") }, id: \.self) { name in
                let field = row.list("fields").first { $0.text("name") == name } ?? [:]
                if let label = field.words("label"), label != field.words("hint") { Text(label).font(.footnote).foregroundStyle(look.muted).accessibilityHidden(true) }
                if field.on("secret") {
                    SecureField(field.text("label"), text: Binding { secrets[name] ?? "" } set: { secrets[name] = $0 }).textContentType(.init(rawValue: "")).modifier(Framed(look: look))
                        .submitLabel(.done).onSubmit { if let main = row.list("acts").first(where: { $0.on("main") }) { press(main) } }
                } else {
                    Field(field: field, look: look) { Core.shared.call(command("settingsDraft", ["key": row.text("draft"), "name": name, "text": $0])) }
                }
            }
            if !row.list("acts").isEmpty {
                Buttons(acts: row.list("acts"), look: look, press: press)
            }
        }
        .padding(.horizontal, 16).padding(.vertical, 10)
        .onDisappear { secrets = [:] }
    }

    private func press(_ act: JSON) {
        if let account = act.words("account") { return keep(account, act) }
        if Doing.send(act.part("call"), secrets).on("clear") { secrets = [:] }
    }

    /// The core learns only that something changed.
    private func keep(_ account: String, _ act: JSON) {
        var key: String?
        if let field = act.words("keeps") {
            key = secrets.removeValue(forKey: field)?.trimmingCharacters(in: .whitespacesAndNewlines)
            if key?.isEmpty ?? true { return }
        }
        Task {
            let failed = await kept(account, key)
            Doing.send(act.part("call"), ["failed": failed ?? NSNull()])
        }
    }
}

/// Puts the key of an account in the Keychain, or takes it out; why that failed, else null.
@concurrent private func kept(_ account: String, _ key: String?) async -> String? {
    var failed: Data?
    withUnsafeMutablePointer(to: &failed) { tarn_key(account, key, $0, taken) }
    return failed.map { String(decoding: $0, as: UTF8.self) }
}

private struct Framed: ViewModifier {
    let look: Look

    func body(content: Content) -> some View {
        content.foregroundStyle(look.text).tint(look.accent).textInputAutocapitalization(.never).autocorrectionDisabled()
            .padding(.horizontal, 14).padding(.vertical, 12).frame(minHeight: 48)
            .background(look.own.control, in: .rect(cornerRadius: fit(14))).overlay(RoundedRectangle(cornerRadius: fit(14)).strokeBorder(look.hairline))
    }
}

/// A field that shows what is typed at once and takes the core's text when that is another one than it was told.
struct Field: View {
    let field: JSON
    let look: Look
    var glyph: String?
    var done: ((String) -> Void)?
    let typed: (String) -> Void
    @State private var text = ""
    @State private var told: String?

    var body: some View {
        let value = field.text("value")
        HStack(spacing: 10) {
            if let glyph { Icon(glyph, 18).foregroundStyle(look.muted) }
            TextField(field.text("label"), text: $text, prompt: Text(field.text("hint")).foregroundStyle(look.muted), axis: field.on("lines") ? .vertical : .horizontal)
                .lineLimit(field.on("lines") ? 4...40 : 1...1)
                .submitLabel(field.on("lines") ? .return : .done)
                .onSubmit { done?(text) }
        }
        .modifier(Framed(look: look))
        .onChange(of: value, initial: true) { if value != told { (text, told) = (value, value) } }
        .onChange(of: text) {
            guard text != told else { return }
            told = text
            typed(text)
        }
    }
}

/// Lays views out in lines, as text is.
struct Flow: Layout {
    let gap: CGFloat
    /// Whether each line lies in the middle.
    var middle = false

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache _: inout ()) -> CGSize { place(subviews, proposal.width ?? .infinity).size }

    func placeSubviews(in bounds: CGRect, proposal _: ProposedViewSize, subviews: Subviews, cache _: inout ()) {
        for (view, at) in zip(subviews, place(subviews, bounds.width).spots) { view.place(at: CGPoint(x: bounds.minX + at.minX, y: bounds.minY + at.minY), proposal: .init(at.size)) }
    }

    private func place(_ views: Subviews, _ width: CGFloat) -> (spots: [CGRect], size: CGSize) {
        var (spots, x, y, tall, wide) = ([CGRect](), CGFloat(0), CGFloat(0), CGFloat(0), CGFloat(0))
        for view in views {
            let size = view.sizeThatFits(.init(width: width, height: nil))
            if x > 0, x + size.width > width { (x, y, tall) = (0, y + tall + gap, 0) }
            spots.append(CGRect(origin: CGPoint(x: x, y: y), size: size))
            (x, tall, wide) = (x + size.width + gap, max(tall, size.height), max(wide, x + size.width))
        }
        if middle {
            spots = spots.map { spot in spot.offsetBy(dx: (wide - spots.filter { $0.minY == spot.minY }.map(\.maxX).max()!) / 2, dy: 0) }
        }
        return (spots, CGSize(width: wide, height: y + tall))
    }
}
