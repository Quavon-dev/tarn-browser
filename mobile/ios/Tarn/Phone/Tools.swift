// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import SwiftUI

/// What to do on the page, and the way to leave it, in the place of the bar.
struct Hint: View {
    let text, stop: String
    let look: Look
    let leave: () -> Void

    var body: some View {
        HStack(spacing: 14) {
            Text(text).font(.system(.callout, weight: .medium)).lineLimit(3)
            Button(action: leave) { Text(stop).font(.system(.callout, weight: .semibold)).padding(.horizontal, 18).frame(minHeight: 44).background(look.field, in: .capsule) }.buttonStyle(Sinks())
        }
        .foregroundStyle(look.text)
        .padding(.leading, 20).padding(.trailing, 6).padding(.vertical, 6)
        .surface(look, look.card, in: .rect(cornerRadius: fit(28)))
        .frame(maxWidth: 480)
        .padding(.horizontal, 16).padding(.bottom, Measure.below)
        .onAppear { AccessibilityNotification.Announcement(text).post() }
    }
}

/// Darkens the page, all but what a finger drags over.
struct Area: View {
    let tool: JSON
    let look: Look
    @State private var chosen: CGRect?

    var body: some View {
        let page = Core.shared.pages.placed
        ZStack(alignment: .bottom) {
            Canvas { drawing, size in
                var shade = Path(CGRect(origin: .zero, size: size))
                if let chosen { shade.addRect(chosen) }
                drawing.fill(shade, with: .color(.black.opacity(0.42)), style: FillStyle(eoFill: true))
                guard let chosen else { return }
                drawing.stroke(Path(chosen.insetBy(dx: -1.5, dy: -1.5)), with: .color(.black.opacity(0.55)), lineWidth: 1.5)
                drawing.stroke(Path(chosen), with: .color(.white), lineWidth: 1.5)
            }
            .contentShape(.rect)
            .gesture(DragGesture(minimumDistance: 0)
                .onChanged { chosen = span($0.startLocation, $0.location, page) }
                .onEnded { move in
                    let area = span(move.startLocation, move.location, page)
                    chosen = nil
                    Core.shared.call(command("captureArea", [
                        "width": page.width, "height": page.height, "x": area.minX - page.minX, "y": area.minY - page.minY, "wide": area.width, "high": area.height,
                    ]))
                })
            Hint(text: tool.text("hint"), stop: tool.text("leave"), look: look) { Core.shared.go("page") }
        }
        .accessibilityElement(children: .contain)
        .accessibilityLabel(tool.text("title"))
        .accessibilityAction(.escape) { Core.shared.go("page") }
    }
}

/// Rulers along the page and the size of what a finger drags over, in the page's own pixels.
struct Ruler: View {
    let tool: JSON
    let look: Look
    @State private var drag: (from: CGPoint, to: CGPoint)?

    var body: some View {
        let page = Core.shared.pages.placed
        let box = drag.map { span($0.from, $0.to, page) }
        let shown = Core.shared.ask(command("measure", fields(box ?? .zero, page))) as? JSON ?? [:]
        let thick = CGFloat(shown.number("ruler"))
        ZStack(alignment: .bottom) {
            Canvas { drawing, _ in
                for (name, across) in [("across", true), ("down", false)] {
                    drawing.fill(Path(CGRect(x: page.minX, y: page.minY, width: across ? page.width : thick, height: across ? thick : page.height)), with: .color(look.page.solid))
                    for tick in shown.list(name) {
                        let at = CGFloat(tick["at"] as? Double ?? 0)
                        let label = tick.words("label")
                        let long = label == nil ? thick * 0.25 : thick * 0.5
                        let mark = across ? CGRect(x: page.minX + at, y: page.minY + thick - long, width: 1, height: long) : CGRect(x: page.minX + thick - long, y: page.minY + at, width: long, height: 1)
                        drawing.fill(Path(mark), with: .color(look.muted))
                        if let label, at > 0 { drawing.draw(Text(label).font(.system(size: 9)).foregroundStyle(look.text), at: CGPoint(x: across ? mark.minX + 3 : page.minX + 2, y: across ? page.minY + 2 : mark.minY + 2), anchor: .topLeading) }
                    }
                }
                guard let box else { return }
                drawing.stroke(Path(box), with: .color(look.own.accent), lineWidth: 2)
                let label = drawing.resolve(Text(shown.text("label")).font(.system(.footnote, weight: .medium)).foregroundStyle(look.own.onAccent))
                let size = label.measure(in: page.size)
                let tag = CGRect(x: min(box.minX, page.maxX - size.width - 12), y: min(box.maxY + 4, page.maxY - size.height - 6), width: size.width + 12, height: size.height + 6)
                drawing.fill(Path(roundedRect: tag, cornerRadius: 6), with: .color(look.own.accent.solid))
                drawing.draw(label, in: tag.insetBy(dx: 6, dy: 3))
            }
            .contentShape(.rect)
            .gesture(DragGesture(minimumDistance: 0)
                .onChanged { drag = ($0.startLocation, $0.location) }
                .onEnded { if (Core.shared.ask(command("measure", fields(span($0.startLocation, $0.location, page), page))) as? JSON)?.on("click") == true { Core.shared.go("page") } })
            Hint(text: tool.text("hint"), stop: tool.text("leave"), look: look) { Core.shared.go("page") }
        }
        .accessibilityElement(children: .contain)
        .accessibilityLabel(tool.text("title"))
        .accessibilityAction(.escape) { Core.shared.go("page") }
    }

    private func fields(_ box: CGRect, _ page: CGRect) -> JSON {
        ["width": page.width, "height": page.height, "x": box.minX - page.minX, "y": box.minY - page.minY, "wide": box.width, "high": box.height]
    }
}

/// What a drag spans of the page.
private func span(_ from: CGPoint, _ to: CGPoint, _ page: CGRect) -> CGRect {
    let area = CGRect(x: min(from.x, to.x), y: min(from.y, to.y), width: abs(to.x - from.x), height: abs(to.y - from.y)).intersection(page)
    return area.isNull ? .zero : area
}

/// What plays in a tab off screen, and a swipe of the bar taught once.
struct Above: View {
    let state: PhoneState
    @Binding var high: CGFloat
    @Binding var writes: Bool

    var body: some View {
        let (look, media) = (state.look, state.media.at)
        VStack(spacing: 8) {
            if let tip = state.tip?.at {
                Button { Core.shared.call(tip.part("call")) } label: {
                    Text(tip.text("text")).font(.subheadline).foregroundStyle(look.text).padding(.horizontal, 16).padding(.vertical, 10).frame(minHeight: 44).surface(look, look.bar, in: .rect(cornerRadius: fit(20)))
                }
                .buttonStyle(Sinks())
                .onAppear { AccessibilityNotification.Announcement(tip.text("text")).post() }
            }
            if media.on("shown"), state.tablet?.sidebar != true {
                if let chat = media.shown("chat") { Chat(chat: chat, look: look, writes: $writes).id(chat.part("call").text("tab")) }
                Playing(media: media, look: look).surface(look, look.bar, in: .capsule)
            }
        }
        .frame(maxWidth: 432)
        .padding(.horizontal, 16)
        .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { high = $0 }
        .onDisappear { (high, writes) = (0, false) }
    }
}

/// What plays, and what can be done with it.
struct Playing: View {
    let media: JSON
    let look: Look

    var body: some View {
        HStack(spacing: 0) {
            Button { Core.shared.call(media.part("call")) } label: {
                HStack(spacing: 10) {
                    SiteIcon(site: Site(0, tile: media), look: look, size: 24, corner: 6)
                    Text(media.text("title")).font(.subheadline).lineLimit(1).keepsHost(media.text("title")).frame(maxWidth: .infinity, alignment: .leading)
                }
                .padding(.leading, 14).frame(minHeight: 48).contentShape(.rect)
            }
            .buttonStyle(Sinks()).accessibilityLabel(media.text("label"))
            ForEach(media.list("acts").map { json($0) }, id: \.self) { said in
                Button { Core.shared.call(object(said).part("call")) } label: { Icon(object(said).text("glyph"), 20).frame(width: 44, height: 48) }
                    .buttonStyle(Sinks()).accessibilityLabel(object(said).text("label"))
            }
        }
        .foregroundStyle(look.text)
        .padding(.trailing, 6)
    }
}

/// The last lines of a call's chat, and a field to answer.
private struct Chat: View {
    let chat: JSON
    let look: Look
    @Binding var writes: Bool
    @State private var text = ""
    @FocusState private var focus: Bool

    var body: some View {
        let hint = chat.text("hint")
        VStack(alignment: .leading, spacing: 6) {
            ForEach(Array((chat["lines"] as? [String] ?? []).enumerated()), id: \.offset) { Text($1).font(.footnote).foregroundStyle(look.text).lineLimit(2) }
            TextField(hint, text: $text, prompt: Text(hint).foregroundStyle(look.muted)).foregroundStyle(look.text).tint(look.accent)
                .submitLabel(.send).focused($focus)
                .padding(.horizontal, 14).frame(minHeight: 44).background(look.field, in: .capsule)
                .onSubmit {
                    Doing.send(chat.part("call"), ["text": text])
                    text = ""
                }
        }
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .surface(look, look.card, in: .rect(cornerRadius: fit(24)))
        .onChange(of: focus) { writes = $1 }
        .onDisappear { writes = false }
    }
}

/// Today's events, on a surface of their own or `bare` in the sidebar.
struct Agenda: View {
    let day: JSON
    let look: Look
    var bare = false

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(day.text("title")).font(.system(.footnote, weight: .semibold)).accessibilityAddTraits(.isHeader)
            if let note = day.words("note") { Text(note).font(.footnote) }
            if let ask = day.shown("ask") { Buttons(acts: [ask], look: look) }
            ForEach(day.list("rows").map { json($0) }, id: \.self) { said in
                let event = object(said)
                HStack(spacing: 10) {
                    HStack(spacing: 10) {
                        Text(event.text("time")).font(.system(.footnote, weight: event.on("now") ? .bold : .regular))
                        Text(event.text("title")).font(.subheadline).lineLimit(2).frame(maxWidth: .infinity, alignment: .leading)
                    }
                    .accessibilityElement(children: .combine)
                    .accessibilityValue(event.on("now") ? "Now" : "")
                    if let join = event.shown("join") {
                        Button { Core.shared.call(join.part("call")) } label: { Icon("arrow-up-right", 18).frame(width: 44, height: 44) }.buttonStyle(Sinks()).accessibilityLabel(join.text("spoken"))
                    }
                }
                .frame(minHeight: 32)
            }
        }
        .foregroundStyle(look.text)
        .padding(bare ? 9 : 14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .modifier(On(look: look, bare: bare))
    }

    private struct On: ViewModifier {
        let look: Look
        let bare: Bool

        func body(content: Content) -> some View { if bare { content } else { content.surface(look, look.card, in: .rect(cornerRadius: fit(24))) } }
    }
}

/// The site of a page and whether it is secure, on the opaque fill of security information.
struct Named: View {
    let host, spoken: String
    let warned: Bool
    var secure = false
    let look: Look
    var tall: CGFloat = 28

    var body: some View {
        HStack(spacing: 6) {
            if warned || secure { Icon(warned ? "shield-alert" : "lock", warned ? 15 : 13) }
            Text(host).font(.system(.footnote, weight: .medium)).lineLimit(1).keepsEnd(of: host)
        }
        .foregroundStyle(warned ? look.addressWarning : look.addressText)
        .padding(.horizontal, 14).padding(.vertical, 6).frame(minHeight: tall)
        .surface(look, look.chip, in: .capsule, solid: true)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(spoken)
    }
}

/// Names the site of a page over the tab's own, with the ways out: a held link or a sign-in.
struct Foot: View {
    let sheet: JSON
    let look: Look
    /// Room for the page above it, which `Pages` lays out.
    static let high = Measure.below + Measure.button + 12

    var body: some View {
        let (site, warned) = (sheet.text("site"), sheet.on("insecure"))
        let shown = site.isEmpty ? sheet.text("title") : site
        Together {
            HStack(spacing: 12) {
                round("close", "Close") { Core.shared.call(command("closeSheet")) }
                Named(host: shown, spoken: sheet.text("spoken"), warned: warned, look: look).dynamicTypeSize(...DynamicTypeSize.accessibility1).frame(maxWidth: .infinity)
                if let summarise = sheet.shown("summarise") { round(summarise.text("glyph"), summarise.text("label")) { Doing.run(summarise) } }
                if sheet.text("kind") == "peek" { round("external-link", "Open in New Tab") { Core.shared.call(command("openSheet")) } } else { Color.clear.frame(width: Measure.button, height: Measure.button) }
            }
        }
        .padding(.horizontal, 22)
        .frame(maxWidth: 560)
        .padding(.bottom, Measure.below)
    }

    private func round(_ glyph: String, _ name: String, _ press: @escaping () -> Void) -> some View {
        Button(action: press) { Icon(glyph, 20).foregroundStyle(look.text).frame(width: Measure.button, height: Measure.button).surface(look, look.bar, in: .circle) }.buttonStyle(Sinks()).accessibilityLabel(name)
    }
}

/// A button that does something else, called `name`, when it is held.
struct Holds<Face: View>: View {
    let name: String
    var fades = true
    let tap: () -> Void
    let hold: (() -> Void)?
    @ViewBuilder let face: Face
    @State private var held = false

    var body: some View {
        let button = Button { if !held { tap() } } label: { face }.buttonStyle(Style(held: $held, fades: fades, hold: hold))
        if let hold { button.accessibilityAction(named: name, hold) } else { button }
    }

    private struct Style: ButtonStyle {
        @Binding var held: Bool
        let fades: Bool
        let hold: (() -> Void)?

        func makeBody(configuration: Configuration) -> some View {
            Sinks(fades: fades).makeBody(configuration: configuration)
                .task(id: configuration.isPressed) {
                    guard configuration.isPressed else { return }
                    held = false
                    try? await Task.sleep(for: .milliseconds(450))
                    guard !Task.isCancelled, let hold else { return }
                    held = true
                    hold()
                }
        }
    }
}

/// The grip of a quick link or of a tab among the cards of all tabs.
struct Held: View {
    let held: JSON
    let title, spoken: String
    let open: () -> Void
    var chosen = false
    /// Whether the tabs lie below each other.
    var column = false

    var body: some View {
        let tab = held.words("tab")
        Grip(title: title, spoken: spoken, chosen: chosen, hold: tab.map(Grip.Hold.tab), drop: tab.map { Drop(target: $0, across: !column) }, menu: { Doing.menu(held, title) }, acts: { Doing.acts(held, title) }, open: open)
    }
}
