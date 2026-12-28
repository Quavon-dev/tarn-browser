// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import SwiftUI

/// What the core says of the assistant, apart from the rest of the screen, which an answer that streams leaves as it is.
struct Talk: Equatable {
    var panel = Part(at: [:])
    var chat = Part(at: [:])
    var answer = Part(at: [:])

    var open: Bool { panel.at.on("open") }

    init(_ parts: JSON = [:]) {
        (panel, chat, answer) = (Part(at: parts.part("assistant")), Part(at: parts.part("chat")), Part(at: parts.part("answer")))
    }
}

/// The chat with the assistant, on a sheet that grows out of the bar. Everything it says and offers is the core's.
struct AssistantSheet: View {
    let look: Look
    let from: CGRect
    let still: Bool
    let room: CGSize
    let top: CGFloat
    /// Where it lies beside the page, which stays in use, on a tablet.
    let aside: CGRect?
    @Environment(\.dynamicTypeSize) private var words
    @State private var shown = Talk()
    @State private var presence: CGFloat = 0
    @State private var down: CGFloat = 0

    var body: some View {
        let talk = Core.shared.talk
        ZStack {
            if shown.open {
                let width = min(room.width - 16, 560)
                let height = min(max(560, room.height * 0.72), room.height - top - 12)
                if aside == nil { Color.black.opacity(0.133 * presence).contentShape(.rect).onTapGesture(perform: close).accessibilityHidden(true) }
                Grown(look: look, from: from, to: aside ?? CGRect(x: (room.width - width) / 2, y: room.height - 8 - height + down, width: width, height: height), origin: nil, corner: aside == nil ? 32 : Side.corner, still: still, presence: presence,
                      content: VStack(spacing: 0) {
                          if aside == nil { Grabber(look: look, down: $down, still: still, close: close) } else { Color.clear.frame(height: 8) }
                          content(shown.panel.at)
                      })
                      .accessibilityElement(children: .contain)
                      .accessibilityLabel("Assistant")
                      .accessibilityAddTraits(aside != nil || Core.whole.contains(Core.shared.screen) ? [] : .isModal)
                      .accessibilityAction(.escape) { Core.shared.call(command("back")) }
            }
        }
        .onChange(of: talk, initial: true) { was, now in
            if now.open { shown = now }
            guard now.open != (presence == 1) else { return }
            if now.open { down = 0 }
            withAnimation(motion(still)) { presence = now.open ? 1 : 0 } completion: { if !Core.shared.talk.open { shown = Talk() } }
        }
    }

    private func close() { Doing.run(shown.panel.at.part("close")) }

    private func content(_ panel: JSON) -> some View {
        VStack(spacing: 0) {
            HStack(spacing: 0) {
                Text(panel.text("title")).font(.system(.headline)).lineLimit(words.isAccessibilitySize ? 2 : 1).dynamicTypeSize(...DynamicTypeSize.accessibility1).frame(maxWidth: .infinity, alignment: .leading).padding(.leading, 8).accessibilityAddTraits(.isHeader)
                ForEach((panel.list("head") + [panel.part("close")]).map { json($0) }, id: \.self) { Tap(act: object($0), look: look) }
            }
            if let closed = panel.words("closed") {
                Text(closed).font(.callout).frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading).padding(8)
            } else {
                Group {
                    if let pane = panel.shown("pane") { Choosing(pane: pane, look: look).id(pane.text("id")) } else if let commands = panel.shown("commands") { Listed(rows: commands.list("rows"), empty: commands.words("empty"), look: look) } else { Said(panel: panel, talk: shown, look: look) }
                }
                .frame(maxHeight: .infinity)
                Composer(panel: panel, look: look)
            }
        }
        .foregroundStyle(look.text)
        .padding(.horizontal, 12).padding(.bottom, 12)
    }
}

/// An act as its glyph alone, tinted while what it opens is open.
private struct Tap: View {
    let act: JSON
    let look: Look
    var size: CGFloat = 20

    var body: some View {
        Button { Doing.run(act) } label: { Icon(act.text("glyph"), size).foregroundStyle(look.text).frame(width: 44, height: 48).background(act.on("on") ? look.tile : .clear, in: .rect(cornerRadius: fit(22))) }
            .buttonStyle(Sinks()).accessibilityLabel(act.text("label")).accessibilityAddTraits(act.on("on") ? .isSelected : [])
    }
}

private struct Pills: View {
    let acts: [JSON]
    let look: Look

    var body: some View {
        Flow(gap: 8) {
            ForEach(acts.map { json($0) }, id: \.self) { said in
                let act = object(said)
                Button { Doing.run(act) } label: {
                    HStack(spacing: 7) {
                        if let glyph = act.words("glyph") { Icon(glyph, 16) }
                        Text(act.text("label")).font(.system(.subheadline, weight: .medium))
                    }
                    .foregroundStyle(look.text).padding(.horizontal, 14).frame(minHeight: 44).background(look.tile, in: .rect(cornerRadius: fit(22)))
                }
                .buttonStyle(Sinks())
            }
        }
    }
}

/// The questions and answers with the newest in view, or what one can ask and what that sends.
private struct Said: View {
    let panel: JSON
    let talk: Talk
    let look: Look

    var body: some View {
        let rows = talk.chat.at.list("rows")
        if let empty = panel.shown("empty") {
            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    Text(empty.text("text")).font(.callout)
                    Pills(acts: empty.list("pills"), look: look)
                    Text(empty.text("sent")).font(.footnote).foregroundStyle(look.muted)
                }
                .frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, 8).padding(.vertical, 10)
            }
            .scrollBounceBehavior(.basedOnSize).scrollDismissesKeyboard(.interactively)
        } else {
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 16) {
                    ForEach(rows.indices, id: \.self) { at in
                        let row = rows[at]
                        if row.on("you") {
                            Text(row.text("text")).font(.callout).padding(.horizontal, 14).padding(.vertical, 10).background(look.tile, in: .rect(cornerRadius: fit(20)))
                                .frame(maxWidth: .infinity, alignment: .trailing).padding(.leading, 40)
                        } else { Answer(row: row, blocks: (row.on("streaming") ? talk.answer.at : row).list("blocks"), look: look) }
                    }
                    if !panel.list("last").isEmpty { Pills(acts: panel.list("last"), look: look) }
                }
                .padding(.horizontal, 8).padding(.vertical, 10)
            }
            .defaultScrollAnchor(.bottom).scrollDismissesKeyboard(.interactively).id(rows.count)
        }
    }
}

private struct Answer: View {
    let row: JSON
    let blocks: [JSON]
    let look: Look

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            ForEach(blocks.indices, id: \.self) { Block(block: blocks[$0], look: look) }
            ForEach(row.list("links").map { json($0) }, id: \.self) { said in
                Button { Doing.run(object(said)) } label: { Text(object(said).text("label")).font(.footnote).underline().multilineTextAlignment(.leading).frame(minHeight: 44) }.buttonStyle(Sinks())
            }
            if let note = row.words("note") { Text(note).font(.footnote).foregroundStyle(look.muted) }
            if row.words("by") != nil || row.shown("copy") != nil {
                HStack {
                    Text(row.text("by")).font(.footnote).foregroundStyle(look.muted).frame(maxWidth: .infinity, alignment: .leading)
                    if let copy = row.shown("copy") { Tap(act: copy, look: look, size: 18) }
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .opacity(row.on("faded") ? 0.75 : 1)
        .onChange(of: row.on("streaming")) { if !$1 { AccessibilityNotification.Announcement(String(written(blocks.first ?? [:]).characters)).post() } }
    }
}

/// A line of an answer. A link in it asks as every link of an answer does.
private func written(_ block: JSON) -> AttributedString {
    block.list("spans").enumerated().reduce(into: AttributedString()) { line, next in
        let span = next.element
        var part = AttributedString(span.text("text"))
        let marks: [(String, InlinePresentationIntent)] = [("bold", .stronglyEmphasized), ("italic", .emphasized), ("strike", .strikethrough)]
        part.inlinePresentationIntent = marks.reduce(into: []) { if span.on($1.0) { $0.insert($1.1) } }
        if span.on("code") { part.font = .system(.callout, design: .monospaced) }
        if span.shown("link") != nil {
            part.link = URL(string: "span:\(next.offset)")
            part.underlineStyle = .single
        }
        line += part
    }
}

private struct Block: View {
    let block: JSON
    let look: Look

    var body: some View {
        let words = Text(written(block))
        let text = words.font(.callout)
        Group {
            switch block.text("kind") {
            case "heading": words.font(.system(block.number("level") == 1 ? .title3 : .headline, weight: .semibold)).padding(.top, 4).accessibilityAddTraits(.isHeader)
            case "item":
                HStack(alignment: .firstTextBaseline, spacing: 9) {
                    Text(block["number"] is Int ? "\(block.number("number"))." : "•").font(.callout)
                    text
                }
                .padding(.leading, CGFloat(min(block.number("depth") * 18, 72)))
            case "quote": text.padding(.leading, 15).overlay(alignment: .leading) { Capsule().fill(look.muted).frame(width: 3) }
            case "code":
                ScrollView(.horizontal) { Text(block.text("text").trimmingCharacters(in: .newlines)).font(.system(.footnote, design: .monospaced)).fontDesign(nil).fixedSize().padding(12) }
                    .background(look.tile, in: .rect(cornerRadius: fit(14))).environment(\.layoutDirection, .leftToRight)
            case "rule": look.hairline.frame(height: 1)
            default: text
            }
        }
        .tint(look.text)
        .environment(\.openURL, OpenURLAction { url in
            let spans = block.list("spans")
            if let at = Int(url.absoluteString.dropFirst(5)), spans.indices.contains(at) { Doing.send(spans[at].part("link")) }
            return .handled
        })
    }
}

/// What lies in the place of the chat while one picks from it: saved chats, tabs, notes or the model.
private struct Choosing: View {
    let pane: JSON
    let look: Look

    var body: some View {
        if case let choices = pane["choices"] as? [[JSON]] ?? [], !choices.isEmpty {
            ScrollView {
                VStack(spacing: 12) { ForEach(choices.indices, id: \.self) { at in Rows(look: look) { ForEach(choices[at].map { json($0) }, id: \.self) { Pick(row: object($0), look: look).padding(.horizontal, 6) } } } }.padding(.vertical, 8)
            }
        } else {
            VStack(spacing: 8) {
                if let rename = pane.shown("rename") { Rename(rename: rename, look: look).id(rename.number("id")) } else if let search = pane.shown("search") {
                    Field(field: ["label": search.text("hint"), "hint": search.text("hint"), "value": search.text("text")], look: look, glyph: "search") { Core.shared.call(search.part("call").merging(["text": $0]) { $1 }) }
                }
                Listed(rows: pane.list("rows"), empty: pane.words("empty"), look: look)
            }
            .padding(.top, 8)
        }
    }

    private struct Rename: View {
        let rename: JSON
        let look: Look
        @State private var text = ""
        @State private var settled = false
        @FocusState private var writes: Bool

        var body: some View {
            VStack(alignment: .leading, spacing: 8) {
                Text(rename.text("title")).font(.headline).padding(.leading, 8).accessibilityAddTraits(.isHeader)
                Field(field: ["label": rename.text("label"), "value": rename.text("text")], look: look, done: { _ in save() }) { text = $0 }.focused($writes)
                if let error = rename.words("error") { Text(error).font(.footnote).foregroundStyle(look.error).padding(.leading, 8) }
                Buttons(acts: [["label": "Cancel", "call": command("back")], ["label": "Save", "main": true]], look: look) { act in
                    if act.on("main") { return save() }
                    settled = true
                    Doing.run(act)
                }
            }
            .onAppear { (text, writes) = (rename.text("text"), true) }
            .onDisappear { if !settled, text != rename.text("text") { save() } }
        }

        private func save() {
            settled = true
            Doing.send(rename.part("call"), ["text": text])
        }
    }
}

private struct Listed: View {
    let rows: [JSON]
    let empty: String?
    let look: Look

    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 0) {
                if let empty { Text(empty).font(.subheadline).foregroundStyle(look.muted).padding(8) }
                ForEach(rows.map { json($0) }, id: \.self) { Pick(row: object($0), look: look) }
            }
        }
        .scrollDismissesKeyboard(.interactively)
    }
}

private struct Pick: View {
    let row: JSON
    let look: Look

    var body: some View {
        HStack(spacing: 0) {
            Button { Doing.run(row) } label: {
                HStack(spacing: 10) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(row.text("label")).font(.callout).lineLimit(2).keepsHost(row.text("label"))
                        if let detail = row.words("detail") { Text(detail).font(.footnote).foregroundStyle(look.muted).lineLimit(2) }
                    }
                    .multilineTextAlignment(.leading).frame(maxWidth: .infinity, alignment: .leading)
                    if row.on("chosen") { Icon("check", 18) }
                }
                .foregroundStyle(look.text).padding(.horizontal, 8).padding(.vertical, 6).frame(minHeight: 52).contentShape(.rect)
            }
            .buttonStyle(Sinks()).disabled(row.shown("call") == nil).opacity(row.shown("call") == nil ? 0.6 : 1).accessibilityAddTraits(row.on("chosen") ? .isSelected : [])
            ForEach(row.list("acts").map { json($0) }, id: \.self) { Tap(act: object($0), look: look, size: 18) }
        }
    }
}

/// Listens while it is held. An activation that is no touch starts it, and the next one ends it.
private struct Microphone: View {
    let voice: JSON
    let look: Look
    @GestureState private var held = false

    var body: some View {
        let on = voice.on("on")
        Icon(voice.text("glyph"), 20).foregroundStyle(on ? look.secure.question.solid : look.text).frame(width: 44, height: 44).background(on ? look.secure.danger.solid : .clear, in: .circle).frame(height: 48).contentShape(.rect)
            .gesture(DragGesture(minimumDistance: 0).updating($held) { _, held, _ in held = true })
            .onChange(of: held) { Doing.send(voice.part($1 ? "press" : "lift")) }
            .accessibilityElement().accessibilityLabel(voice.text("label")).accessibilityAddTraits(on ? [.isButton, .isSelected] : .isButton)
            .accessibilityAction { Doing.send(voice.part("toggle")) }
    }
}

/// The question, what goes with it and the button that sends it.
private struct Composer: View {
    let panel: JSON
    let look: Look
    @State private var text = ""
    @State private var placed = -1
    @FocusState private var focus: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            if let notice = panel.shown("notice") {
                VStack(alignment: .leading, spacing: 0) {
                    Text(notice.text("text")).font(.footnote)
                    if let act = notice.shown("act") { Button { Doing.run(act) } label: { Text(act.text("label")).font(.system(.footnote, weight: .semibold)).frame(minHeight: 44) }.buttonStyle(Sinks()) }
                }
                .foregroundStyle(look.secure.text).padding(.horizontal, 14).padding(.vertical, 8).frame(maxWidth: .infinity, alignment: .leading).background(look.secure.question.solid, in: .rect(cornerRadius: fit(16)))
                .onChange(of: notice.text("text"), initial: true) { AccessibilityNotification.Announcement($1).post() }
            }
            if let voice = panel.shown("voice"), let said = voice.words("text") {
                HStack(spacing: 8) {
                    if voice.on("on") { Circle().fill(look.secure.danger).frame(width: 8, height: 8) }
                    Text(said).frame(maxWidth: .infinity, alignment: .leading)
                    if let left = voice.words("left") { Text(left).monospacedDigit() }
                }
                .font(.footnote).padding(.horizontal, 8)
                .onChange(of: said, initial: true) { AccessibilityNotification.Announcement($1).post() }
            }
            if let sends = panel.words("willSend") { Text(sends).font(.caption).foregroundStyle(look.muted).lineLimit(6).fixedSize(horizontal: false, vertical: true).dynamicTypeSize(...DynamicTypeSize.accessibility1).padding(.horizontal, 8).padding(.top, 6) }
            VStack(alignment: .leading, spacing: 0) {
                if !panel.list("chips").isEmpty {
                    ScrollView(.horizontal) { HStack(spacing: 6) { ForEach(panel.list("chips").map { json($0) }, id: \.self) { chip(object($0)) } }.padding(.horizontal, 10) }.scrollIndicators(.hidden)
                }
                question(panel.part("question"))
                HStack(spacing: 0) {
                    ScrollView(.horizontal) {
                        HStack(spacing: 0) {
                            ForEach(panel.list("attach").map { json($0) }, id: \.self) { Tap(act: object($0), look: look) }
                            model(panel.part("model"))
                        }
                    }
                    .scrollIndicators(.hidden).scrollBounceBehavior(.basedOnSize, axes: .horizontal)
                    if let voice = panel.shown("voice") { Microphone(voice: voice, look: look) }
                    let (send, ready) = (panel.part("send"), panel.on("ready"))
                    Button { Doing.run(send) } label: { Icon(send.text("glyph"), 18).foregroundStyle(look.own.onAccent).frame(width: 36, height: 36).background(look.own.accent, in: .circle).frame(width: 48, height: 48) }
                        .buttonStyle(Sinks()).disabled(!ready).opacity(ready ? 1 : 0.4).accessibilityLabel(send.text("label"))
                }
                .padding(.horizontal, 4).padding(.bottom, 4)
            }
            .background(look.field, in: .rect(cornerRadius: fit(24)))
            .overlay(RoundedRectangle(cornerRadius: fit(24)).strokeBorder(look.hairline))
        }
    }

    private func chip(_ chip: JSON) -> some View {
        Button { Doing.run(chip.part("remove")) } label: {
            HStack(spacing: 6) {
                Text(chip.text("label")).font(.footnote).lineLimit(1).keepsHost(chip.text("label"))
                Icon("close", 13)
            }
            .foregroundStyle(look.text).padding(.horizontal, 11).padding(.vertical, 6).background(look.tile, in: .capsule).frame(minHeight: 44)
        }
        .buttonStyle(Sinks()).accessibilityLabel(chip.part("remove").text("label"))
    }

    private func model(_ model: JSON) -> some View {
        Button { Doing.run(model) } label: {
            HStack(spacing: 4) {
                Text(model.text("name")).font(.footnote).dynamicTypeSize(...DynamicTypeSize.accessibility1)
                Icon("chevron-down", 14)
            }
            .foregroundStyle(look.muted).padding(.horizontal, 10).frame(minHeight: 48).background(model.on("on") ? look.tile : .clear, in: .rect(cornerRadius: fit(22)))
        }
        .buttonStyle(Sinks()).accessibilityLabel(model.text("label")).accessibilityAddTraits(model.on("on") ? .isSelected : [])
    }

    private func question(_ question: JSON) -> some View {
        TextField(question.text("hint"), text: $text, prompt: Text(question.text("hint")).foregroundStyle(look.muted), axis: .vertical)
            .lineLimit(1...6).foregroundStyle(look.text).tint(look.accent).focused($focus).accessibilityLabel(question.text("hint"))
            .padding(.horizontal, 16).padding(.vertical, 12)
            // A key on a keyboard sends; the one on the screen starts a new line.
            .onKeyPress(keys: [.return]) { key in
                guard !key.modifiers.contains(.shift) else { return .ignored }
                if panel.on("ready") { Doing.run(panel.part("send")) }
                return .handled
            }
            .onChange(of: question.number("placed"), initial: true) {
                let first = placed < 0
                (placed, text) = ($1, question.text("text"))
                if !first, question.on("typing") { focus = true }
            }
            .onChange(of: panel.shown("pane") != nil) { if $1 { focus = false } }
            .onChange(of: text) { if text != panel.part("question").text("text") { Core.shared.call(question.part("call").merging(["text": text]) { $1 }) } }
    }
}
