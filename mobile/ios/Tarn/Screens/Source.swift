// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import SwiftUI

/// The markup of the page in front.
struct Source: View {
    let panel: JSON
    let look: Look
    @State private var text = ""

    var body: some View {
        VStack(spacing: 0) {
            Head(title: panel.text("title"), look: look, back: nil) {
                Button { UIPasteboard.general.string = text } label: { Icon("copy", 20).frame(width: 44, height: 48) }.buttonStyle(Sinks()).accessibilityLabel("Copy")
            }
            if let host = panel.words("host") { Text(host).font(.footnote).foregroundStyle(look.muted).frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, 16).padding(.bottom, 8) }
            Code(text: text, look: look)
        }
        .onAppear { text = Core.shared.call(command("sourceText")) as? String ?? "" }
    }
}

/// Text of any length to read and select, which no `Text` lays out in time.
private struct Code: UIViewRepresentable {
    let text: String
    let look: Look

    func makeUIView(context _: Context) -> UITextView {
        let view = UITextView()
        view.isEditable = false
        view.font = UIFontMetrics(forTextStyle: .footnote).scaledFont(for: .monospacedSystemFont(ofSize: 13, weight: .regular))
        view.adjustsFontForContentSizeCategory = true
        view.textContainerInset = UIEdgeInsets(top: 8, left: 12, bottom: 24, right: 12)
        view.backgroundColor = .clear
        view.dataDetectorTypes = []
        return view
    }

    func updateUIView(_ view: UITextView, context _: Context) {
        if view.text != text { view.text = text }
        view.textColor = UIColor(look.text)
        view.tintColor = UIColor(look.accent)
    }
}

/// A JSON document in place of its page, as a tree or as its text, indented.
struct Document: View {
    let document: JSON
    let look: Look
    let top, covered: CGFloat
    @State private var answer: JSON = [:]

    var body: some View {
        // What was read of another document never stands under this one's address.
        let shown = answer.text("id") == document.text("id") ? answer : [:]
        VStack(spacing: 0) {
            Segments(choices: document.list("views").map { view in Choice(label: view.text("label"), chosen: view.on("on")) { answer = ask(["raw": view.part("call").on("raw")]) } }, look: look, colors: look.own)
                .frame(maxWidth: 240).padding(.top, top + 8).padding(.bottom, 8)
            if let note = document.words("note") { Text(note).font(.footnote).foregroundStyle(look.muted).padding(.bottom, 6) }
            if let text = shown.words("text") { Code(text: text, look: look).padding(.bottom, covered) } else {
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 0) {
                        let rows = shown.list("rows")
                        ForEach(rows.indices, id: \.self) { row(rows[$0]) }
                    }
                    .padding(.horizontal, 8).padding(.bottom, covered + 16)
                }
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        .background(look.page.solid)
        .onChange(of: document.text("id"), initial: true) { answer = ask([:]) }
    }

    private func ask(_ more: JSON) -> JSON { Core.shared.call(command("json", more)) as? JSON ?? [:] }

    private func row(_ row: JSON) -> some View {
        let open = row["open"] as? Bool
        return Button { answer = ask(["path": row["path"] ?? []]) } label: {
            HStack(alignment: .firstTextBaseline, spacing: 6) {
                Icon("chevron-right", 12).rotationEffect(.degrees(open == true ? 90 : 0)).foregroundStyle(look.muted).opacity(open == nil ? 0 : 1).alignmentGuide(.firstTextBaseline) { $0[.bottom] - 1 }
                (Text(row.text("label")).foregroundStyle(look.accent) + Text(row.text("label").isEmpty || row.text("value").isEmpty ? "" : ": ").foregroundStyle(look.muted) + Text(row.text("value")).foregroundStyle(tint(row.text("kind"))))
                    .multilineTextAlignment(.leading)
            }
            .font(.system(.footnote, design: .monospaced)).fontDesign(nil)
            .padding(.leading, CGFloat(min(row.number("depth"), 12)) * 14)
            .frame(maxWidth: .infinity, minHeight: open == nil ? 28 : 44, alignment: .leading)
            .contentShape(.rect)
        }
        .buttonStyle(Sinks()).disabled(open == nil)
        .accessibilityValue(open.map { $0 ? "Open" : "Closed" } ?? "")
    }

    private func tint(_ kind: String) -> Color { ["string", "number", "bool", "null"].contains(kind) ? look.text : look.muted }
}
