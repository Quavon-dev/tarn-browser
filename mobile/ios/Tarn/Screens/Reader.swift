// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import SwiftUI

/// A screen that fills the window. It keeps what it showed until it has gone.
struct Whole: View {
    let state: PhoneState
    let screen: String
    @State private var panel: JSON = [:]
    @State private var setup: JSON = [:]

    var body: some View {
        ZStack {
            switch screen {
            case "reader": if panel.text("id") == screen { Reader(panel: panel, look: state.look) }
            case "source": if panel.text("id") == screen { Source(panel: panel, look: state.look) }
            case "setup": Setup(setup: (state.setup?.at ?? setup), look: state.look)
            case "easels": if panel.text("id") == screen { Easels(panel: panel, look: state.look) }
            default: Settings(state: state)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        .background { state.look.page.solid.ignoresSafeArea() }
        .onChange(of: state.panel, initial: true) { if let now = state.panel?.at { panel = now } }
        .onChange(of: state.setup, initial: true) { if let now = state.setup?.at { setup = now } }
        .accessibilityElement(children: .contain)
        .accessibilityAddTraits(.isModal)
        .accessibilityAction(.escape) { if screen == "setup" { Core.shared.call(setup.part("close").part("call")) } else if screen == "settings", !Core.shared.stops.isEmpty { Core.shared.turnBack() } else { Core.shared.leave() } }
    }
}

/// The page's article on its own, with the size of its text and Read Aloud.
private struct Reader: View {
    let panel: JSON
    let look: Look
    @ScaledMetric private var body_: CGFloat = 18

    var body: some View {
        let (article, size) = (panel.part("article"), body_ + 2 * CGFloat(panel.number("size")))
        VStack(spacing: 0) {
            Head(title: "Reader", look: look, back: nil) {
                ForEach([("smaller", CGFloat(15)), ("larger", 22)], id: \.0) { name, size in
                    let act = panel.part(name)
                    Button { Doing.run(act) } label: { Text("A").font(.system(size: size, weight: .medium)).frame(width: 44, height: 48) }
                        .buttonStyle(Sinks()).disabled(!act.on("enabled")).opacity(act.on("enabled") ? 1 : 0.4).accessibilityLabel(act.text("label"))
                }
                Button { Doing.run(panel.part("save")) } label: { Icon("bookmark", 20).frame(width: 44, height: 48) }.buttonStyle(Sinks()).accessibilityLabel(panel.part("save").text("label"))
            }
            ScrollView {
                LazyVStack(alignment: .leading, spacing: size) {
                    VStack(alignment: .leading, spacing: 10) {
                        Text(article.text("title")).font(.system(size: size * 1.6, weight: .bold)).accessibilityAddTraits(.isHeader)
                        if !article.text("byline").isEmpty { Text(article.text("byline")).font(.subheadline).foregroundStyle(look.muted) }
                        Buttons(acts: panel.list("speech"), look: look)
                    }
                    let blocks = article.list("blocks")
                    ForEach(blocks.indices, id: \.self) { at in
                        let heading = blocks[at].on("heading")
                        Text(blocks[at].text("text")).font(.system(size: heading ? size * 1.2 : size, weight: heading ? .semibold : .regular)).lineSpacing(size * 0.35)
                            .accessibilityAddTraits(heading ? .isHeader : [])
                    }
                }
                .foregroundStyle(look.text)
                .textSelection(.enabled)
                .padding(.horizontal, 24).padding(.bottom, 32)
                .frame(maxWidth: 720).frame(maxWidth: .infinity)
            }
        }
    }
}

/// The easels of the profile: the one shown, with its notes and page clips where they were put.
private struct Easels: View {
    let panel: JSON
    let look: Look

    var body: some View {
        let easel = panel.shown("easel")
        VStack(spacing: 0) {
            Head(title: panel.text("title"), look: look, back: nil) {
                if let easel, !easel.list("acts").isEmpty {
                    Menu { ForEach(easel.list("acts").map { json($0) }, id: \.self) { act(object($0)) } } label: { Icon("ellipsis", 20).foregroundStyle(look.text).frame(width: 44, height: 48) }
                        .accessibilityLabel(easel.text("more"))
                }
            }
            VStack(alignment: .leading, spacing: 10) {
                Text(panel.text("note")).font(.footnote).foregroundStyle(look.muted)
                Buttons(acts: panel.list("acts"), look: look)
                if !panel.list("easels").isEmpty {
                    Buttons(acts: panel.list("easels").map { $0.merging(["main": $0.on("on")]) { $1 } }, look: look)
                } else if let easel { Text(easel.text("title")).font(.headline).foregroundStyle(look.text) }
                if let empty = panel.words("empty") { Text(empty).font(.callout).foregroundStyle(look.muted) }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, 16).padding(.bottom, 12)
            if let easel { Board(easel: easel, look: look).id(easel.text("title")) } else { Spacer() }
        }
    }

    private func act(_ act: JSON) -> some View { Button(act.text("label"), role: act.on("danger") ? .destructive : nil) { Doing.run(act) } }
}

/// Where things lie is the same in every language, so the board always runs from left to right.
private struct Board: View {
    let easel: JSON
    let look: Look

    var body: some View {
        let items = easel.list("items").map(Item.init)
        let most = easel["canvas"] as? [Double] ?? [0, 0]
        let end = { (far: (CGRect) -> CGFloat, most: Double) in min(CGFloat(most), (items.map { far($0.frame) }.max() ?? 0) + 240) }
        ScrollViewReader { place in
            ScrollView([.horizontal, .vertical]) {
                ZStack(alignment: .topLeading) {
                    ForEach(items) { item in Pinned(item: item.at, frame: item.frame, look: look).offset(x: item.frame.minX, y: item.frame.minY).id(item.id) }
                }
                .frame(width: max(end(\.maxX, most[0]), 320), height: max(end(\.maxY, most[1]), 320), alignment: .topLeading)
            }
            .onAppear { if let first = items.min(by: { $0.frame.minX + $0.frame.minY < $1.frame.minX + $1.frame.minY }) { place.scrollTo(first.id, anchor: .topLeading) } }
        }
        .environment(\.layoutDirection, .leftToRight)
        .background(look.group, in: .rect(cornerRadius: fit(16)))
        .clipShape(.rect(cornerRadius: fit(16)))
        .padding(.horizontal, 16).padding(.bottom, 14)
    }

    private struct Item: Identifiable {
        let at: JSON
        var id: String { at.text("key") }
        var frame: CGRect { (at["frame"] as? [Double]).flatMap { $0.count == 4 ? CGRect(x: $0[0], y: $0[1], width: $0[2], height: $0[3]) : nil } ?? .zero }
    }
}

private struct Pinned: View {
    let item: JSON
    let frame: CGRect
    let look: Look
    @State private var by = CGSize.zero

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 0) {
                Text(item.text("name")).font(.footnote).foregroundStyle(look.muted).lineLimit(2).padding(.leading, 12).frame(maxWidth: .infinity, alignment: .leading)
                ForEach(item.list("acts").map { json($0) }, id: \.self) { said in
                    let act = object(said)
                    Button { Doing.run(act) } label: { Icon(act.text("glyph"), 17).foregroundStyle(act.on("on") ? look.accent : look.muted).frame(width: 44, height: 44) }
                        .buttonStyle(Sinks()).accessibilityLabel(act.text("spoken"))
                }
            }
            .contentShape(.rect)
            .gesture(DragGesture(coordinateSpace: .global).onChanged { by = $0.translation }.onEnded { move in
                Doing.send(item.part("move"), ["x": move.translation.width, "y": move.translation.height])
                by = .zero
            })
            .accessibilityActions { ForEach(item.list("moves").map { json($0) }, id: \.self) { said in Button(object(said).text("label")) { Doing.send(object(said).part("call")) } } }
            if let picture = Core.shared.picture(item.words("image")) {
                Color.clear.overlay(alignment: .top) { Image(uiImage: picture).resizable().scaledToFill() }.clipped().opacity(item.on("busy") ? 0.5 : 1)
            }
            if let text = item.words("text") {
                ScrollView { Text(text).font(.subheadline).foregroundStyle(look.text).frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, 12).padding(.bottom, 10) }
            }
        }
        .frame(width: frame.width, height: frame.height, alignment: .top)
        .background(look.own.site.solid, in: .rect(cornerRadius: fit(14)))
        .clipShape(.rect(cornerRadius: fit(14)))
        .overlay(RoundedRectangle(cornerRadius: fit(14)).strokeBorder(look.hairline))
        .offset(by)
    }
}
