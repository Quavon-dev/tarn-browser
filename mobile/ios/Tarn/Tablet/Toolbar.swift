// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import SwiftUI

/// The page's controls above it, and the tabs in a row where they lie on top.
struct Toolbar: View {
    let state: PhoneState
    let tablet: Tablet
    @Binding var spots: [Grower: CGRect]
    let grows: (Grower) -> Void

    var body: some View {
        let (look, docked) = (state.look, tablet.sidebar)
        VStack(spacing: 0) {
            if let strip = tablet.strip?.at { Strip(strip: strip, state: state, tablet: tablet).padding(.top, 3).modifier(Clear()) }
            Middle {
                HStack(spacing: 0) {
                    if !docked {
                        SideTool(tablet: tablet, look: look)
                        Moves(state: state, spots: $spots, grows: grows)
                    }
                }
                AddressField(state: state, tablet: tablet, middle: true, spots: $spots, grows: grows)
                HStack(spacing: 0) {
                    if tablet.strip == nil {
                        Tool(glyph: "plus", name: "New Tab", look: look) {
                            grows(.plus)
                            Core.shared.call(command("newTab"))
                        }
                        .spot(.plus, $spots)
                    }
                    if !docked {
                        Downloads(tablet: tablet, look: look, spots: $spots)
                        Tool(glyph: "person", name: "Profile and Settings", look: look) { Core.shared.go("settings") }
                    }
                    if tablet.strip != nil { Spaces(state: state, tablet: tablet).padding(.horizontal, 12) }
                }
            }
            .frame(minHeight: tablet.strip == nil ? (tablet.style.slim ? 58 : 68) : Side.touch)
            .padding(.bottom, tablet.strip == nil ? 0 : 3)
            .modifier(Cleared(on: tablet.strip == nil && !docked))
        }
        .padding(.horizontal, 5)
        .background { Color.clear.contentShape(.rect).onTapGesture {}.accessibilityHidden(true) }
        .surface(look, look.bar, in: .rect(cornerRadius: fit(Side.corner), style: .continuous))
        .accessibilityElement(children: .contain)
    }

    private struct Cleared: ViewModifier {
        let on: Bool

        func body(content: Content) -> some View { if on { content.modifier(Clear()) } else { content } }
    }
}

/// The second of three in the centre of the row, moved aside only where the others leave no room for it there.
private struct Middle: Layout {
    private static let most: CGFloat = 600
    private static let gap: CGFloat = 8

    private func sizes(_ width: CGFloat, _ views: Subviews) -> [CGSize] {
        let (first, last) = (views[0].sizeThatFits(.unspecified), views[views.count - 1].sizeThatFits(.unspecified))
        guard views.count == 3 else { return [first, .zero, last] }
        let room = min(Self.most, max(0, width - first.width - last.width - 2 * Self.gap))
        return [first, CGSize(width: room, height: views[1].sizeThatFits(ProposedViewSize(width: room, height: nil)).height), last]
    }

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache _: inout ()) -> CGSize {
        let width = proposal.width ?? 1024
        return CGSize(width: width, height: sizes(width, subviews).map(\.height).max() ?? 0)
    }

    func placeSubviews(in bounds: CGRect, proposal _: ProposedViewSize, subviews: Subviews, cache _: inout ()) {
        let sizes = sizes(bounds.width, subviews)
        subviews[0].place(at: CGPoint(x: bounds.minX, y: bounds.midY), anchor: .leading, proposal: .unspecified)
        subviews[subviews.count - 1].place(at: CGPoint(x: bounds.maxX, y: bounds.midY), anchor: .trailing, proposal: .unspecified)
        guard subviews.count == 3 else { return }
        let least = sizes[0].width + Self.gap
        let left = min(max((bounds.width - sizes[1].width) / 2, least), max(least, bounds.width - sizes[2].width - Self.gap - sizes[1].width))
        subviews[1].place(at: CGPoint(x: bounds.minX + left, y: bounds.midY), anchor: .leading, proposal: ProposedViewSize(sizes[1]))
    }
}

/// The kept tabs as icons, then the others as wide as there is room for, then the button for a new one.
private struct Strip: View {
    let strip: JSON
    let state: PhoneState
    let tablet: Tablet
    @State private var width: CGFloat = 0

    var body: some View {
        let look = state.look
        let tabs = strip["tabs"] as? [[String]] ?? []
        let count = CGFloat(max(1, tabs.map(\.count).reduce(0, +)))
        let each = min(240, max(120, (width - Side.touch) / count))
        HStack(spacing: 0) {
            ForEach(strip["pinned"] as? [String] ?? [], id: \.self) { if let tab = tablet.tabs[$0] { kept($0, tab) } }
            HStack(spacing: 0) {
                ScrollViewReader { list in
                    ScrollView(.horizontal) {
                        LazyHStack(spacing: 0) {
                            ForEach(tabs, id: \.self) { ids in
                                Cells(ids: ids, depth: 0, state: state, tablet: tablet, across: true).padding(.horizontal, 2).frame(width: each * CGFloat(ids.count)).id(ids.first)
                            }
                        }
                        .animation(motion(look.still), value: tabs)
                    }
                    .scrollIndicators(.hidden).scrollBounceBehavior(.basedOnSize)
                    .frame(maxWidth: each * count)
                    .background { Land(drop: Drop(kind: "tab")) }
                    .onChange(of: state.tab, initial: true) { withAnimation(look.still ? nil : motion(false)) { list.scrollTo(tabs.first { $0.contains(state.tab ?? "") }?.first) } }
                }
                Tool(glyph: "plus", name: "New Tab", look: look) { Core.shared.call(command("newTab")) }
                Spacer(minLength: 0)
            }
            .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width = $0 }
        }
        .frame(height: 44)
        .dynamicTypeSize(...DynamicTypeSize.xxxLarge)
        .accessibilityElement(children: .contain)
    }

    private func kept(_ id: String, _ tab: TabRow) -> some View {
        let (look, front, drop) = (state.look, id == state.tab, Drop(target: id, across: true))
        return TabIcon(tab: tab, style: tablet.style, look: look)
            .frame(width: 38, height: 38)
            .raised(look, fit(Side.tab), on: front)
            .overlay(alignment: .topTrailing) { if tab.unread, tablet.style.dots { Circle().fill(look.accent).frame(width: 7, height: 7).padding(2).accessibilityHidden(true) } }
            .frame(width: 44, height: 44)
            .opacity(Carry.shared.tab == id ? 0.35 : 1)
            .lands(drop, look)
            .overlay { Grip(tab, chosen: front, drop: drop) }
            .modifier(Rests(tab: id))
    }
}
