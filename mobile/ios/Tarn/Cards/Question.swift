// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import SwiftUI

/// A question or a warning in the core's words.
struct Question: View {
    let card: JSON
    let look: Look
    let tallest: CGFloat
    /// Whether it lies over the page and not in its place.
    let over: Bool
    @State private var typed: [String: String]
    @State private var always = false
    @State private var wait = Wait()
    @AccessibilityFocusState private var heard: Bool
    @Environment(\.verticalSizeClass) private var height
    @Environment(\.dynamicTypeSize) private var type

    init(card: JSON, look: Look, tallest: CGFloat, over: Bool) {
        (self.card, self.look, self.tallest, self.over) = (card, look, tallest, over)
        _typed = State(initialValue: Dictionary(card.list("fields").map { ($0.text("name"), $0.text("value")) }) { $1 })
    }

    private var buttons: [JSON] { card.list("buttons") }
    private var longest: Int { buttons.map { $0.number("waits") }.max() ?? 0 }

    var body: some View {
        let secure = look.secure
        // On a low screen the answers would lie below what is in view.
        let low = height == .compact && !type.isAccessibilitySize
        Card(look: look, fill: card.on("alarms") ? secure.warning : secure.question, about: json(card), waits: longest, wait: wait, tallest: tallest, foot: low ? AnyView(row) : nil) {
            HStack(spacing: 14) {
                Badge(glyph: card.text("glyph"), tint: secure.tint(card.text("tint")))
                VStack(alignment: .leading, spacing: 2) {
                    Text(card.text("title")).font(.system(.title3, weight: .semibold)).foregroundStyle(secure.text)
                    if !card.text("site").isEmpty { Text(card.text("site")).font(.subheadline).foregroundStyle(secure.muted) }
                }
            }
            .accessibilityElement()
            .accessibilityLabel(card.text("spoken"))
            .accessibilityAddTraits(.isHeader)
            .accessibilityFocused($heard)
            ForEach(Array(card.list("lines").enumerated()), id: \.offset) { Said(line: $1, secure: secure) }.accessibilityHidden(true)
            if !card.list("fields").isEmpty {
                VStack(spacing: 10) { ForEach(card.list("fields").map { $0.text("name") }, id: \.self, content: field) }
            }
            if card.on("lasts") {
                Segments(choices: [Choice(label: "This Time", chosen: !always) { always = false }, Choice(label: "Always", chosen: always) { always = true }], look: look)
            }
            if !low { row }
            if let details = card.shown("details") {
                Certificates(details: details, secure: secure)
                if let go = details.shown("go") { answer(go) }
            }
        }
        .accessibilityAddTraits(over ? .isModal : [])
        .accessibilityAction(.escape) { Core.shared.call(command("refuse")) }
        .onAppear { heard = true }
        .onDisappear { typed = [:] }
    }

    private var row: some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: 10) { answers }
            VStack(spacing: 10) { answers }
        }
    }

    private var answers: some View {
        ForEach(buttons.map { json($0) }, id: \.self) { said in answer(object(said)) }
    }

    private func held(_ button: JSON) -> Bool { !wait.ready && (button.number("waits") > 0 || always && longest > 0) }

    private func answer(_ button: JSON) -> some View {
        Push(label: button.text("label"), secure: look.secure, main: button.on("main")) { press(button) }.waits(held(button))
    }

    private func press(_ button: JSON) {
        guard !held(button) else { return }
        var call = button.part("call").merging(typed) { $1 }
        if card.on("lasts") { call["remember"] = always }
        Core.shared.call(call)
    }

    private func field(_ name: String) -> some View {
        let field = card.list("fields").first { $0.text("name") == name } ?? [:]
        let text = Binding { typed[name] ?? "" } set: { typed[name] = $0 }
        return Group {
            if field.on("secret") { SecureField(field.text("label"), text: text, prompt: prompt(field)) } else { TextField(field.text("label"), text: text, prompt: prompt(field)) }
        }
        .textInputAutocapitalization(.never)
        .autocorrectionDisabled()
        .foregroundStyle(look.secure.text)
        .tint(look.secure.link)
        .submitLabel(name == card.list("fields").last?.text("name") ? .go : .next)
        .onSubmit { if name == card.list("fields").last?.text("name"), let main = buttons.last(where: { $0.on("main") }) { press(main) } }
        .padding(.horizontal, 16)
        .frame(minHeight: 50)
        .background(look.secure.control, in: .rect(cornerRadius: fit(16)))
        .overlay(RoundedRectangle(cornerRadius: fit(16)).strokeBorder(look.secure.hairline))
    }

    private func prompt(_ field: JSON) -> Text { Text(field.text("label")).foregroundStyle(look.secure.muted) }
}

private struct Said: View {
    let line: JSON
    let secure: Guarded
    @State private var tall: CGFloat = 0

    var body: some View {
        let style = line.text("style")
        let words = Text(line.text("text")).font(style == "note" ? .footnote : .callout).foregroundStyle(style == "warning" ? secure.alert : secure.muted)
            .frame(maxWidth: .infinity, alignment: .leading)
        if style == "page" {
            // The page's own words scroll, so the site's name and the answers stay in view.
            ScrollView { words.onGeometryChange(for: CGFloat.self) { $0.size.height } action: { tall = $0 } }
                .scrollBounceBehavior(.basedOnSize)
                .frame(height: min(tall, 200))
        } else { words }
    }
}

private struct Certificates: View {
    let details: JSON
    let secure: Guarded

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(details.text("title")).font(.system(.callout, weight: .semibold)).foregroundStyle(secure.text)
            ForEach(Array(details.list("certificates").enumerated()), id: \.offset) { at, certificate in
                if at > 0 { secure.hairline.frame(height: 1) }
                Text(certificate.text("subject")).font(.system(.callout, weight: .semibold)).foregroundStyle(secure.text)
                fact("Organization", certificate.text("organization"))
                fact("Issued by", certificate.text("issuer"))
                fact("Valid", certificate.text("valid"))
                fact("Names", (certificate["names"] as? [String] ?? []).joined(separator: ", "))
                fact("SHA-256", certificate.text("fingerprint"))
                if let copy = certificate.shown("copy") { Push(label: "Copy SHA-256", secure: secure) { Core.shared.call(copy) } }
            }
        }
        .padding(14)
        .background(secure.control, in: .rect(cornerRadius: fit(16)))
    }

    @ViewBuilder private func fact(_ name: String, _ value: String) -> some View {
        if !value.isEmpty {
            VStack(alignment: .leading, spacing: 1) {
                Text(name).font(.footnote).foregroundStyle(secure.muted)
                Text(value).font(.footnote).foregroundStyle(secure.text)
            }
            .accessibilityElement(children: .combine)
        }
    }
}
