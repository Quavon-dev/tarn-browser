// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import SwiftUI

private struct Tab: Identifiable, Equatable {
    let id, title, host, spoken, closes: String
    let icon, still: String?
    let kind: String
    let muted, asleep, unread: Bool
    /// The group or folder it is in.
    let place: Place?

    struct Place: Hashable {
        let id: Int
        let folder: Bool
    }

    init(_ tab: JSON) {
        (id, title, host, spoken, closes, kind) = (tab.text("id"), tab.text("title"), tab.text("host"), tab.text("spoken"), tab.text("closes"), tab.text("kind"))
        (icon, still) = (tab.words("icon"), tab.words("still"))
        (muted, asleep, unread) = (tab.on("muted"), tab.on("asleep"), tab.on("unread"))
        place = (tab["folder"] as? Int).map { Place(id: $0, folder: true) } ?? (tab["group"] as? Int).map { Place(id: $0, folder: false) }
    }

    var held: JSON { ["tab": id] }
    var marks: [String] { [kind == "pinned" ? "pin" : "", muted ? "volume-x" : "", asleep ? "moon" : ""].filter { !$0.isEmpty } }

    var site: Site { Site(0, tile: ["label": title, "host": host, "icon": icon ?? NSNull(), "call": command("activate", ["tab": id])]) }
}

/// A group or folder of tabs, with what the core calls it.
private struct Cluster: Equatable {
    let place: Tab.Place
    let name, icon, spoken: String
    let tint: Color?
    let collapsed: Bool

    init(_ said: JSON, folder: Bool) {
        place = Tab.Place(id: said.number("id"), folder: folder)
        (name, icon, spoken, collapsed) = (said.text("name"), said.text("icon"), said.text("spoken"), said.on("collapsed"))
        tint = said.words("fill").map(Color.init(hex:))
    }

    func change(_ fields: JSON) -> JSON { command("group", fields.merging(["id": place.id, "folder": place.folder]) { $1 }) }
}

/// Tabs that follow each other in one group or folder, or in none.
private struct Run: Identifiable {
    let cluster: Cluster?
    var tabs: [Tab]
    var id: String { tabs[0].id }
}

/// The tabs of a space as a row of cards, a grid or a list, its favourites and the other spaces above. The page shrinks
/// into its card and grows out of the chosen one.
struct Overview: View {
    let state: PhoneState
    let size: CGSize
    let top, side, presence: CGFloat
    /// Whether the page is on its way.
    let moving, still: Bool
    @State private var front: String?
    @State private var searching = false

    var body: some View {
        let look = state.look
        let tabs = state.deck.at.list("tabs").map(Tab.init)
        let tiles = state.deck.at.list("tiles").map(Tab.init)
        let view = state.deck.at.text("view")
        let cards = view != "grid" && view != "list"
        let clusters = clusters
        let active = state.tab
        let above: CGFloat = top + 48 + (tiles.isEmpty ? 0 : 56)
        let high: CGFloat = max(120, size.height - above - 166)
        let card = CGSize(width: min(size.width - 112, high * 0.56), height: min(high, (size.width - 112) * 1.9))
        let gap: CGFloat = max(0, size.height - above - 46 - card.height - Measure.below - Measure.button) / 2
        ZStack(alignment: .top) {
            ground.opacity(presence)
            VStack(spacing: 0) {
                spaces.frame(height: 48)
                if !tiles.isEmpty { favourites(tiles).frame(height: 56) }
                if searching { found } else if tabs.isEmpty {
                    Text("No Open Tabs").font(.system(.subheadline, weight: .medium)).foregroundStyle(look.text).frame(maxWidth: .infinity, maxHeight: .infinity)
                } else if !cards {
                    ScrollView { runs(tabs, clusters, list: view == "list").padding(.horizontal, 18 + side).padding(.top, 8).padding(.bottom, Measure.covered + 16) }.scrollIndicators(.hidden)
                } else {
                    row(tabs, clusters, card).padding(.top, gap).frame(maxHeight: .infinity, alignment: .top)
                }
            }
            .padding(.top, top)
            .opacity(presence)
            foot.frame(maxHeight: .infinity, alignment: .bottom).opacity(presence)
            if cards, moving, !still, !searching, let tab = tabs.first(where: { $0.id == active }) {
                travelling(tab, CGRect(x: (size.width - card.width) / 2, y: above + gap + 46, width: card.width, height: card.height))
            }
        }
        .frame(width: size.width, height: size.height)
        .onAppear { front = active }
        .onChange(of: active) { front = active }
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Tabs")
        .accessibilityAddTraits(.isModal)
        .accessibilityAction(.escape) { Core.shared.go("page") }
    }

    private func row(_ tabs: [Tab], _ clusters: [Cluster], _ card: CGSize) -> some View {
        ScrollView(.horizontal) {
            LazyHStack(spacing: 16) {
                ForEach(tabs) { tab in
                    let active = tab.id == state.tab
                    Leaf(tab: tab, look: state.look, size: card, chosen: active, still: still, gone: moving && active && !still, flung: true)
                        .overlay(alignment: .bottomLeading) { if let cluster = clusters.first(where: { $0.place == tab.place }) { head(cluster).surface(state.look, state.look.chip, in: .capsule, solid: true).padding(12) } }
                        .scrollTransition(.interactive, axis: .horizontal) { leaf, phase in leaf.scaleEffect(1 - 0.06 * min(1, abs(phase.value))) }
                }
            }
            .scrollTargetLayout()
        }
        .scrollClipDisabled()
        .scrollIndicators(.hidden)
        .contentMargins(.horizontal, (size.width - card.width) / 2, for: .scrollContent)
        .scrollTargetBehavior(.viewAligned)
        .scrollPosition(id: $front, anchor: .center)
        .frame(height: 46 + card.height)
    }

    /// The page between the whole screen and its card.
    private func travelling(_ tab: Tab, _ rest: CGRect) -> some View {
        func mix(_ a: CGFloat, _ b: CGFloat) -> CGFloat { a + (b - a) * presence }
        return Picture(tab: tab, look: state.look)
            .frame(width: mix(size.width, rest.width), height: mix(size.height, rest.height))
            .clipShape(.rect(cornerRadius: mix(44, 26)))
            .shadow(color: .black.opacity(0.2 * presence), radius: 14, y: 8)
            .position(x: mix(size.width / 2, rest.midX), y: mix(size.height / 2, rest.midY))
            .allowsHitTesting(false)
            .accessibilityHidden(true)
    }

    private var ground: some View {
        ZStack {
            state.look.page
            ZStack {
                Ground(look: state.look)
                if state.lake { Lake(size: size, names: size.height * 0.76, look: state.look) } else { Backdrop(state: state, live: false) }
            }
            .compositingGroup()
            .blur(radius: 24, opaque: true)
            Color(hex: state.look.light ? "#eef2f7a0" : "#0d1219b0")
        }
        .clipped()
        .contentShape(.rect)
    }

    private var spaces: some View {
        ScrollView(.horizontal) {
            HStack(spacing: 8) {
                ForEach(state.spaces.at.list("spaces").filter { !$0.on("hidden") || $0.on("shown") }.map { json($0) }, id: \.self) { said in
                    let space = object(said)
                    let shown = space.on("shown")
                    Button { Core.shared.call(command("space", ["ix": space.number("ix")])) } label: {
                        HStack(spacing: 8) {
                            if space.on("private") || space.on("burner") { Icon(space.on("burner") ? "flame" : "hand", 15) } else if shown {
                                Circle().fill(space.words("fill").map(Color.init(hex:)) ?? state.look.accent).frame(width: 8, height: 8)
                            }
                            Text(space.text("name")).font(.system(.subheadline, weight: .semibold)).lineLimit(1)
                        }
                        .foregroundStyle(state.look.text.opacity(shown ? 1 : 0.78))
                        .padding(.horizontal, 15)
                        .frame(minHeight: 38)
                        .modifier(Shown(look: state.look, on: shown))
                        .frame(minHeight: 44)
                    }
                    .buttonStyle(Sinks())
                    .contextMenu { if !space.on("private"), !space.on("burner") { Button("Edit Space") { Core.shared.go(space.text("opens")) } } }
                    .accessibilityLabel(space.text("spoken"))
                    .accessibilityAddTraits(shown ? .isSelected : [])
                }
            }
            .padding(.horizontal, 18 + side)
        }
        .scrollIndicators(.hidden)
        .scrollClipDisabled()
    }

    private struct Shown: ViewModifier {
        let look: Look
        let on: Bool

        func body(content: Content) -> some View { if on { content.surface(look, look.bar, in: .capsule) } else { content } }
    }

    private func favourites(_ tiles: [Tab]) -> some View {
        ScrollView(.horizontal) {
            HStack(spacing: 9) {
                ForEach(tiles) { tab in
                    SiteIcon(site: tab.site, look: state.look, size: 22, corner: 5)
                        .frame(width: 44, height: 44)
                        .surface(state.look, state.look.bar, in: .circle)
                        .overlay { if tab.id == state.tab { Circle().strokeBorder(state.look.accent, lineWidth: 2) } }
                        .overlay { Held(held: tab.held, title: tab.title, spoken: tab.spoken, open: tab.site.open, chosen: tab.id == state.tab) }
                }
            }
            .padding(.horizontal, 18 + side)
        }
        .scrollIndicators(.hidden)
        .scrollClipDisabled()
    }

    private var found: some View {
        let panel = state.panel?.at ?? [:]
        return VStack(spacing: 12) {
            HStack(spacing: 8) {
                Search(hint: panel.part("search").text("hint"), given: panel.part("search").text("text"), look: state.look, now: true)
                Button("Cancel") { Core.shared.call(command("panelText", ["text": ""])); searching = false }.tint(state.look.text).frame(minHeight: 44)
            }
            if let empty = panel.words("empty") { Text(empty).font(.callout).foregroundStyle(state.look.text).padding(.top, 40) }
            ScrollView {
                Rows(look: state.look) {
                    ForEach((panel["found"] as? [JSON] ?? state.deck.at.list("tabs")).map(Tab.init)) { tab in
                        TabLine(tab: tab, look: state.look, shown: false)
                    }
                }
            }
        }
        .padding(.horizontal, 18 + side)
        .frame(maxHeight: .infinity, alignment: .top)
    }

    private var clusters: [Cluster] {
        state.deck.at.list("groups").map { Cluster($0, folder: false) } + state.deck.at.list("folders").map { Cluster($0, folder: true) }
    }

    private func runs(_ tabs: [Tab], _ clusters: [Cluster], list: Bool) -> some View {
        var runs: [Run] = []
        for tab in tabs {
            if let last = runs.last, last.tabs[0].place == tab.place { runs[runs.count - 1].tabs.append(tab) } else {
                runs.append(Run(cluster: clusters.first { $0.place == tab.place }, tabs: [tab]))
            }
        }
        let wide = (size.width - 2 * (18 + side) - 14) / 2
        return LazyVStack(alignment: .leading, spacing: 14) {
            ForEach(runs) { run in
                VStack(alignment: .leading, spacing: 4) {
                    if let cluster = run.cluster { head(cluster) }
                    if run.cluster?.collapsed != true {
                        if list {
                            Rows(look: state.look) { ForEach(run.tabs) { TabLine(tab: $0, look: state.look, shown: $0.id == state.tab) } }
                        } else {
                            LazyVGrid(columns: [GridItem(.adaptive(minimum: min(wide, 160), maximum: 240), spacing: 14)], spacing: 10) {
                                ForEach(run.tabs) { tab in
                                    Leaf(tab: tab, look: state.look, size: CGSize(width: min(wide, 240), height: min(wide, 240) * 1.2), chosen: tab.id == state.tab, still: still, gone: false, flung: false)
                                        .overlay { if tab.id == state.tab { RoundedRectangle(cornerRadius: fit(26)).strokeBorder(state.look.accent, lineWidth: 2).padding(.top, 46).allowsHitTesting(false) } }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    /// A group's or folder's name, whose menu changes it.
    private func head(_ cluster: Cluster) -> some View {
        Menu {
            Button("Rename\u{2026}") { Core.shared.asked = .type(title: "Rename", label: "Name", value: cluster.name, call: cluster.change([:]), field: "name") }
            Menu("Icon") {
                Button("None") { Core.shared.call(cluster.change(["icon": ""])) }
                Button("Emoji\u{2026}") { Core.shared.asked = .type(title: "Icon", label: "One emoji", value: "", call: cluster.change([:]), field: "icon") }
                ForEach(state.panel?.at["symbols"] as? [String] ?? [], id: \.self) { symbol in
                    Button(symbol.replacingOccurrences(of: "-", with: " ").capitalized) { Core.shared.call(cluster.change(["icon": symbol])) }
                }
            }
            if !cluster.place.folder {
                Button(cluster.collapsed ? "Expand" : "Collapse") { Core.shared.call(cluster.change(["collapsed": !cluster.collapsed])) }
                Button("Close Group", role: .destructive) { Doing.send(command("closeGroup", ["id": cluster.place.id])) }
            }
        } label: {
            HStack(spacing: 8) {
                if cluster.icon.isEmpty {
                    if cluster.place.folder { Icon("folder", 16) } else { Circle().fill(cluster.tint ?? state.look.accent).frame(width: 9, height: 9) }
                } else if cluster.icon.allSatisfy(\.isASCII) { Icon(cluster.icon, 16) } else { Text(cluster.icon) }
                Text(cluster.name).lineLimit(1)
                if cluster.collapsed { Icon("chevron-right", 14) }
            }
            .font(.system(.subheadline, weight: .semibold))
            .foregroundStyle(state.look.text)
            .padding(.horizontal, 12)
            .frame(minHeight: 44)
        }
        .accessibilityLabel(cluster.spoken)
    }

    private var foot: some View {
        let look = state.look
        return Together {
            HStack {
                if state.leftHanded { round.opacity(0) } else { actions }
                Spacer()
                Button { Core.shared.call(command("newTab")) } label: {
                    Icon("plus", 20).foregroundStyle(look.text).frame(width: 104, height: Measure.button).surface(look, look.bar, in: .capsule)
                }
                .buttonStyle(Sinks())
                .accessibilityLabel("New Tab")
                Spacer()
                if state.leftHanded { actions } else { round.opacity(0) }
            }
        }
        .padding(.horizontal, 22)
        .frame(maxWidth: 560)
        .padding(.bottom, Measure.below)
    }

    private var round: some View { Color.clear.frame(width: Measure.button, height: Measure.button).accessibilityHidden(true) }

    private var actions: some View {
        let panel = state.panel?.at ?? [:]
        let private_ = state.spaces.at.shown("leave") ?? state.spaces.at.shown("private")
        return Menu {
            Button("Search Tabs") { searching = true }
            Button("Find in Tabs") { Core.shared.go("findTabs") }
            let closed = panel.list("closed")
            if !closed.isEmpty { Menu("Recently Closed") { ForEach(closed.map { json($0) }, id: \.self) { act(object($0)) } } }
            ForEach((panel.list("acts") + (private_.map { [$0] } ?? [])).map { json($0) }, id: \.self) { act(object($0)) }
            Menu("Library") { ForEach(panel.list("library").filter(Doing.can).map { json($0) }, id: \.self) { act(object($0)) } }
            Button("Spaces and Profiles") { Core.shared.go("spaces") }
            Button("Settings") { Core.shared.go("settings") }
        } label: {
            Icon("ellipsis", 20).foregroundStyle(state.look.text).frame(width: Measure.button, height: Measure.button).surface(state.look, state.look.bar, in: .circle)
        }
        .accessibilityLabel("Search and Actions")
    }

    private func act(_ act: JSON) -> some View { Button(act.text("label"), role: act.on("danger") ? .destructive : nil) { Doing.run(act) } }
}

private struct Picture: View {
    let tab: Tab
    let look: Look

    var body: some View {
        Color.clear.overlay(alignment: .top) {
            if let still = Core.shared.picture(tab.still) { Image(uiImage: still).resizable().scaledToFill() } else {
                look.page.overlay { SiteIcon(site: tab.site, look: look, size: 56, corner: 14) }
            }
        }
        .clipped()
    }
}

private struct Leaf: View {
    let tab: Tab
    let look: Look
    let size: CGSize
    /// `flung` lets a drag upwards close it.
    let chosen, still, gone, flung: Bool
    @State private var up: CGFloat = 0

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 8) {
                SiteIcon(site: tab.site, look: look, size: 20, corner: 5)
                Text(tab.title).font(.system(.subheadline, weight: .semibold)).lineLimit(1).keepsEnd(of: tab.host, in: tab.title).accessibilityHidden(true)
                if tab.unread { Circle().fill(look.accent).frame(width: 8, height: 8) }
                ForEach(tab.marks, id: \.self) { Icon($0, 14) }
                Spacer(minLength: 0)
                Button(action: close) { Icon("close", 17).frame(width: 44, height: 44) }.buttonStyle(Sinks()).accessibilityLabel(tab.closes).padding(.trailing, -10)
            }
            .foregroundStyle(look.text)
            .padding(.leading, 6)
            .frame(width: size.width).frame(minHeight: 46)
            Picture(tab: tab, look: look)
                .frame(width: size.width, height: size.height)
                .clipShape(.rect(cornerRadius: fit(26)))
                .overlay(RoundedRectangle(cornerRadius: fit(26)).strokeBorder(look.text.opacity(0.12), lineWidth: 0.5))
                .shadow(color: .black.opacity(0.2), radius: 14, y: 8)
                .overlay { Held(held: tab.held, title: tab.title, spoken: tab.spoken, open: tab.site.open, chosen: chosen) }
                .simultaneousGesture(DragGesture(minimumDistance: 14, coordinateSpace: .global)
                    .onChanged { if abs($0.translation.height) > abs($0.translation.width) || up < 0 { up = min(0, $0.translation.height) } }
                    .onEnded { move in
                        if up < -size.height * 0.22 || move.velocity.height < -900 && up < 0 { close() } else { withAnimation(motion(still)) { up = 0 } }
                    }, isEnabled: flung)
                .opacity(gone ? 0 : 1)
        }
        .offset(y: up)
        .opacity(1 + up / size.height * 0.7)
    }

    private func close() {
        withAnimation(motion(still)) { up = still ? 0 : -size.height * 1.2 } completion: {
            Core.shared.call(command("close", ["tab": tab.id]))
            // The store gives a freed id to the next tab, whose card is then this one.
            up = 0
        }
    }
}

/// A tab as a row.
private struct TabLine: View {
    let tab: Tab
    let look: Look
    let shown: Bool

    var body: some View {
        HStack(spacing: 12) {
            SiteIcon(site: tab.site, look: look, size: 30, corner: 8)
            VStack(alignment: .leading, spacing: 1) {
                Text(tab.title).font(.system(.callout, weight: shown ? .semibold : .regular)).keepsEnd(of: tab.host, in: tab.title)
                if !tab.host.isEmpty, tab.host != tab.title { Text(tab.host).font(.footnote).keepsEnd(of: tab.host) }
            }
            .lineLimit(1)
            Spacer(minLength: 0)
            if tab.unread { Circle().fill(look.accent).frame(width: 8, height: 8) }
            ForEach(tab.marks, id: \.self) { Icon($0, 14) }
            Color.clear.frame(width: 34)
        }
        .accessibilityHidden(true)
        .foregroundStyle(look.text)
        .padding(.leading, 14)
        .frame(minHeight: 56)
        .overlay { Held(held: tab.held, title: tab.title, spoken: tab.spoken, open: tab.site.open, chosen: shown, column: true) }
        .overlay(alignment: .trailing) {
            Button(action: close) { Icon("close", 17).foregroundStyle(look.text).frame(width: 48, height: 48) }.buttonStyle(Sinks()).accessibilityLabel(tab.closes)
        }
    }

    private func close() { Core.shared.call(command("close", ["tab": tab.id])) }
}
