// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import SwiftUI

/// The card of the tab a pointer rests on, beside its row in the sidebar or below it on top.
struct Peek: View {
    let state: PhoneState
    let card: JSON
    let at: CGRect
    let under: Bool
    let room: CGSize
    @State private var high: CGFloat = 0

    var body: some View {
        let look = state.look
        let picture = Core.shared.picture(card.words("still"))
        VStack(alignment: .leading, spacing: 3) {
            if let picture { Image(uiImage: picture).resizable().scaledToFill().frame(width: 224, height: 135, alignment: .top).clipShape(.rect(cornerRadius: fit(14))) }
            VStack(alignment: .leading, spacing: 3) {
                Text(card.text("title")).font(.system(.subheadline, weight: .semibold)).foregroundStyle(look.text).lineLimit(2).keepsHost(card.text("title"))
                if !card.text("detail").isEmpty { Text(card.text("detail")).font(.footnote).foregroundStyle(look.muted).lineLimit(1).keepsHost(card.text("detail")) }
                if let note = card.words("note") { Text(note).font(.footnote).foregroundStyle(look.muted) }
            }
            .padding(.horizontal, 6).padding(.vertical, 5)
        }
        .padding(8)
        .frame(width: 240, alignment: .leading)
        .surface(look, look.card, in: .rect(cornerRadius: fit(Side.corner)))
        .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { high = $0 }
        .offset(x: min(max(12, under ? at.midX - 120 : at.maxX + 12), room.width - 252), y: min(max(12, under ? at.maxY + 12 : at.minY), room.height - 12 - high))
        .allowsHitTesting(false).accessibilityHidden(true)
    }
}

/// The recent tabs while the key is held. Letting go shows the marked one.
struct Recent: View {
    let state: PhoneState
    let tablet: Tablet
    let switcher: JSON

    var body: some View {
        let (look, at) = (state.look, switcher.number("at"))
        let tabs = switcher["tabs"] as? [String] ?? []
        VStack(spacing: 6) {
            LazyVGrid(columns: Array(repeating: GridItem(.fixed(124), spacing: 0), count: min(5, max(1, tabs.count))), spacing: 0) {
                ForEach(Array(tabs.enumerated()), id: \.element) { ix, id in
                    if let tab = tablet.tabs[id] {
                        Button { Core.shared.call(command("switch", ["tab": id])) } label: {
                            VStack(spacing: 9) {
                                SiteIcon(site: tab.site, look: look, size: 40, corner: 10)
                                Text(tab.site.title).font(.system(.footnote, weight: ix == at ? .semibold : .regular)).lineLimit(1).keepsHost(tab.site.title).foregroundStyle(look.text)
                            }
                            .padding(.horizontal, 10).padding(.vertical, 14).frame(maxWidth: .infinity)
                            .background { if ix == at { RoundedRectangle(cornerRadius: fit(14)).fill(look.glass ? look.field : look.raised.solid) } }
                        }
                        .buttonStyle(Sinks()).accessibilityLabel(tab.spoken).accessibilityAddTraits(ix == at ? .isSelected : [])
                    }
                }
            }
            Text(switcher.text("hint")).font(.footnote).foregroundStyle(look.muted).dynamicTypeSize(...DynamicTypeSize.accessibility2).padding(.bottom, 4)
        }
        .fixedSize()
        .padding(10)
        .surface(look, look.card, in: .rect(cornerRadius: fit(Side.corner)))
        .onChange(of: at, initial: true) { if let tab = tabs.indices.contains(at) ? tablet.tabs[tabs[at]] : nil { AccessibilityNotification.Announcement(tab.spoken).post() } }
    }
}

/// The keys of a hardware keyboard and what they do.
struct Shortcuts: View {
    let look: Look
    let size: CGSize
    @State private var list: JSON = [:]

    var body: some View {
        let width = min(760, size.width - 48)
        ScrollView {
            VStack(spacing: 0) {
                HStack {
                    Text(list.text("title")).font(.system(.title3, weight: .semibold)).accessibilityAddTraits(.isHeader)
                    Spacer()
                    Button("Change\u{2026}") { Core.shared.go("settings:shortcuts") }.font(.system(.subheadline, weight: .medium)).foregroundStyle(look.accent).frame(minHeight: 44)
                    Tool(glyph: "close", name: "Close", look: look) { Core.shared.go("page") }
                }
                let sections = list.list("sections")
                let half = halves(sections)
                (width < 560 ? AnyLayout(VStackLayout(alignment: .leading, spacing: 0)) : AnyLayout(HStackLayout(alignment: .top, spacing: 32))) {
                    column(Array(sections[..<half]))
                    column(Array(sections[half...]))
                }
            }
            .foregroundStyle(look.text)
            .padding(.horizontal, 22).padding(.vertical, 14)
        }
        .scrollBounceBehavior(.basedOnSize)
        .frame(width: width).frame(maxHeight: size.height - 96).fixedSize(horizontal: false, vertical: true)
        .surface(look, look.card, in: .rect(cornerRadius: fit(Side.corner)))
        .accessibilityElement(children: .contain).accessibilityLabel(list.text("title")).accessibilityAddTraits(.isModal)
        .accessibilityAction(.escape) { Core.shared.go("page") }
        .onAppear { list = Core.shared.ask(command("shortcuts")) as? JSON ?? [:] }
    }

    /// Where the list is cut into two parts that are about as long.
    private func halves(_ list: [JSON]) -> Int {
        let tall = list.map { $0.list("rows").count + 2 }
        let all = tall.reduce(0, +)
        return (0...list.count).min { abs(all - 2 * tall[..<$0].reduce(0, +)) < abs(all - 2 * tall[..<$1].reduce(0, +)) } ?? 0
    }

    private func column(_ sections: [JSON]) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            ForEach(Array(sections.enumerated()), id: \.offset) { _, section in
                Text(section.text("title")).font(.system(.footnote, weight: .semibold)).foregroundStyle(look.muted).padding(.top, 18).padding(.bottom, 4).accessibilityAddTraits(.isHeader)
                ForEach(Array(section.list("rows").enumerated()), id: \.offset) { _, row in
                    HStack(spacing: 12) {
                        Text(row.text("label")).font(.subheadline).frame(maxWidth: .infinity, alignment: .leading)
                        Text(row.text("keys")).font(.system(.footnote, weight: .medium)).padding(.horizontal, 9).padding(.vertical, 4).background(look.text.opacity(0.08), in: .rect(cornerRadius: fit(7)))
                    }
                    .frame(minHeight: 34)
                    .accessibilityElement(children: .combine)
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}
