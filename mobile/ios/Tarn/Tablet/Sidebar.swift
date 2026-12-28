// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import SwiftUI

/// A name on one line that fades out where it does not fit. A bare host keeps the end that says whose it is.
struct Name: View {
    let text: String

    var body: some View {
        if text.contains(where: { $0 == " " || $0 == "/" }) || !text.contains(".") {
            ViewThatFits(in: .horizontal) {
                Text(text).lineLimit(1)
                Text(verbatim: " ").frame(maxWidth: .infinity)
                    .overlay(alignment: .leading) { Text(text).lineLimit(1).fixedSize() }
                    .clipped()
                    .mask { HStack(spacing: 0) { Color.black; LinearGradient(colors: [.black, .clear], startPoint: .leading, endPoint: .trailing).frame(width: 28) } }
            }
        } else { Text(text).lineLimit(1).keepsHost(text) }
    }
}

extension View {
    /// What lies raised on the glass of the sidebar and the toolbar: the tab in front and the address.
    @ViewBuilder func raised(_ look: Look, _ corner: CGFloat, on: Bool = true) -> some View {
        let shape = RoundedRectangle(cornerRadius: corner, style: .continuous)
        if !on { self } else {
            background { shape.fill(look.glass ? look.lifted : look.raised.solid).shadow(color: .black.opacity(look.glass ? 0 : look.light ? 0.16 : 0.4), radius: 1.5, y: 0.5) }
                .background { if look.glass, look.clear { shape.fill(.ultraThinMaterial) } }
                .overlay { shape.strokeBorder(look.glass ? .white.opacity(look.light ? 0.7 : 0.14) : look.hairline, lineWidth: 0.75).allowsHitTesting(false) }
        }
    }
}

/// A button around a glyph.
struct Tool: View {
    let glyph, name: String
    let look: Look
    var ink: Color?
    var on = true
    var hold: (() -> Void)?
    let press: () -> Void

    var body: some View {
        Holds(name: "Page History", tap: press, hold: on ? hold : nil) {
            Icon(glyph, 20)
                .foregroundStyle(ink ?? look.text).frame(width: Side.touch, height: Side.touch)
        }
        .accessibilityLabel(name).disabled(!on).opacity(on ? 1 : 0.35)
        .hoverEffect(.highlight)
    }
}

struct SideTool: View {
    let tablet: Tablet
    let look: Look

    var body: some View { Tool(glyph: "sidebar", name: tablet.sidebar ? "Hide Sidebar" : "Show Sidebar", look: look) { Core.shared.call(command("sidebar")) } }
}

/// Back and forward, which open the page history when held, and reload.
struct Moves: View {
    let state: PhoneState
    @Binding var spots: [Grower: CGRect]
    let grows: (Grower) -> Void

    var body: some View {
        let look = state.look
        HStack(spacing: 0) {
            Tool(glyph: "back", name: "Back", look: look, on: state.back, hold: trail) { Core.shared.call(command("pageBack")) }.spot(.trail, $spots)
            Tool(glyph: "forward", name: "Forward", look: look, on: state.forward, hold: trail) { Core.shared.call(command("forward")) }
            if state.loading { Tool(glyph: "close", name: "Stop", look: look) { Core.shared.call(command("stop")) } } else {
                Tool(glyph: "reload", name: "Reload", look: look, on: state.address != nil) { Core.shared.call(command("reload")) }
            }
        }
    }

    private func trail() {
        grows(.trail)
        Core.shared.go("pageHistory")
    }
}

/// The address of the page, raised like the tab in front.
struct AddressField: View {
    let state: PhoneState
    let tablet: Tablet
    /// Whether the host lies in the middle, as above the page.
    var middle = false
    @Binding var spots: [Grower: CGRect]
    let grows: (Grower) -> Void

    var body: some View {
        if let address = state.address {
            let look = state.look
            let ink = address.warned ? look.addressWarning : look.addressText
            let glass = address.glass && address.secure && !address.warned
            HStack(spacing: 0) {
                if address.warned || address.secure {
                    Button { Core.shared.go("site") } label: { Icon(address.warned ? "shield-alert" : "lock", address.warned ? 19 : 17).foregroundStyle(ink).frame(width: Side.touch, height: Side.touch) }
                        .buttonStyle(Sinks(fades: false)).accessibilityLabel(state.shield)
                }
                Button {
                    grows(.address)
                    Core.shared.call(command("field", ["new": false]))
                } label: {
                    HStack(spacing: 6) {
                        if let mode = state.mode { Icon(mode.glyph, 14) }
                        // The end of a host names its owner, so a long one loses its start.
                        Text(tablet.host).font(.subheadline).lineLimit(1).keepsEnd(of: tablet.host)
                    }
                    .foregroundStyle(ink)
                    .padding(.leading, address.warned || address.secure ? 0 : 14)
                    .frame(maxWidth: .infinity, minHeight: Side.touch, alignment: middle ? .center : .leading)
                    .contentShape(.rect)
                }
                .buttonStyle(Sinks(fades: false)).accessibilityLabel(address.spoken).accessibilityValue(state.loading ? "Loading" : "")
                if !address.warned {
                    let shield = tablet.shield.at
                    Tool(glyph: shield.text("glyph"), name: shield.text("label"), look: look, ink: shield.text("tint") == "shield" ? look.shield : look.addressText) { Core.shared.go("site") }
                }
                Tool(glyph: "ellipsis", name: "Page Menu", look: look, ink: look.addressText) {
                    grows(.menu)
                    Core.shared.go("menu")
                }
                .spot(.menu, $spots)
            }
            .background {
                Color.clear.modifier(Lies(look: look, glass: glass, corner: middle ? Side.field / 2 : Side.tab)).padding(.vertical, (Side.touch - Side.field) / 2)
            }
            .dynamicTypeSize(...DynamicTypeSize.accessibility2)
            .spot(.address, $spots)
        }
    }

    /// Glass only while the page is secure and the core allows it, else opaque.
    private struct Lies: ViewModifier {
        let look: Look
        let glass: Bool
        let corner: CGFloat
        @Environment(\.accessibilityReduceTransparency) private var unclear
        @Environment(\.colorSchemeContrast) private var contrast

        func body(content: Content) -> some View {
            if glass, !unclear, contrast != .increased { content.raised(look, corner) } else {
                content.background(look.address.solid, in: .rect(cornerRadius: corner, style: .continuous)).overlay(RoundedRectangle(cornerRadius: corner, style: .continuous).strokeBorder(look.hairline, lineWidth: 0.75))
            }
        }
    }
}

/// The glass beside the page: its controls, the kept tabs, the rows and the spaces.
struct Sidebar: View {
    let state: PhoneState
    let tablet: Tablet
    @Binding var spots: [Grower: CGRect]
    let grows: (Grower) -> Void
    @State private var over = false
    /// Where a swipe has moved the lists, and the space beside that it blends in.
    @State private var slid: CGFloat = 0
    @State private var pull: Pull?
    @State private var beside: JSON?
    @State private var settling: Task<Void, Never>?
    @State private var wide: CGFloat = 300

    struct Pull: Equatable {
        let ix: Int
        /// Which way its dot lies.
        let step: Int
        var share: CGFloat
    }

    var body: some View {
        let (look, side) = (state.look, tablet.side.at)
        VStack(spacing: 0) {
            HStack(spacing: 0) {
                SideTool(tablet: tablet, look: look)
                Spacer(minLength: 0)
                if tablet.sidebar || !tablet.over { Moves(state: state, spots: $spots, grows: grows) }
            }
            .padding(.top, 4)
            .modifier(Clear())
            if !tablet.over, state.address != nil {
                AddressField(state: state, tablet: tablet, spots: $spots, grows: grows).padding(.bottom, 5).transition(.opacity)
            }
            VStack(spacing: 0) {
                Tiles(state: state, tablet: tablet)
                ScrollView {
                    LazyVStack(spacing: 0) { rows(side) }.padding(.bottom, 12)
                }
                .scrollBounceBehavior(.basedOnSize).scrollIndicators(.hidden)
                .background { Land(drop: Drop(kind: "tab")) }
            }
            .offset(x: slid)
            .background { Sideways(on: free, moved: drag, ended: drop) }
            .padding(8).clipped().padding(-8)
            .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { wide = $0 }
            if state.media.at.on("shown") { Playing(media: state.media.at, look: look).raised(look, Side.tab).padding(.top, 6) }
            foot
        }
        .padding(.horizontal, 8)
        .dynamicTypeSize(...DynamicTypeSize.accessibility2)
        .background { Color.clear.contentShape(.rect).onTapGesture {}.accessibilityHidden(true) }
        .surface(look, look.bar, in: .rect(cornerRadius: fit(Side.corner), style: .continuous))
        .animation(slid == 0 ? motion(look.still) : nil, value: tablet.side)
        .onHover { over = $0 }
        .onDisappear {
            settling?.cancel()
            blend(nil)
        }
        .accessibilityElement(children: .contain)
    }

    /// The space shown, by its place among all.
    private var shown: Int? { state.spaces.at.list("spaces").first { $0.on("shown") }?.number("ix") }

    /// Whether nothing lies over the sidebar or is being dragged through it.
    private var free: Bool {
        let prompts = state.prompts.at
        return state.field == nil && Core.shared.screen == "page" && Core.shared.asked == nil && Carry.shared.tab == nil && Carry.shared.mark == nil
            && prompts.shown("sheet") == nil && prompts.shown("card").map(CardLayer.stands) != false
    }

    /// The lists follow the finger towards a space beside, whose colours blend in as far as it has come.
    private func drag(_ x: CGFloat) {
        guard !state.look.still else { return }
        settling?.cancel()
        let beside = beside ?? Core.shared.ask(command("spacesBeside")) as? JSON ?? [:]
        self.beside = beside
        let next = beside[x < 0 ? "next" : "previous"] as? Int
        slid = next == nil ? 0 : max(-wide, min(wide, x))
        blend(next.map { Pull(ix: $0, step: x < 0 ? 1 : -1, share: abs(slid) / wide) })
    }

    private func blend(_ next: Pull?) {
        let next = next.map { Pull(ix: $0.ix, step: $0.step, share: ($0.share * 50).rounded() / 50) }
        guard next != pull else { return }
        pull = next
        Core.shared.call(command("spacePull", ["ix": next?.ix ?? NSNull(), "share": next?.share ?? 0]))
    }

    private func drop(_ x: CGFloat, _ speed: CGFloat) {
        beside = nil
        let before = shown
        if let to = Core.shared.ask(command("spaceSwipe", ["x": x, "vx": speed, "width": wide])) as? Int { Core.shared.call(command("space", ["ix": to])) }
        guard !state.look.still, slid != 0 else { return }
        if let before, Core.shared.phone?.spaces.at.list("spaces").first(where: { $0.on("shown") })?.number("ix") != before {
            let step = slid < 0 ? 1 : -1
            // The lists of the space now shown come from the side they lie on.
            slid += wide * CGFloat(step)
            pull = nil
            blend(Pull(ix: before, step: -step, share: abs(slid) / wide))
        }
        settle()
    }

    private func settle() {
        let (from, blends, began) = (slid, pull, ContinuousClock.now)
        withAnimation(.easeOut(duration: Self.settles)) { slid = 0 }
        settling = Task {
            while !Task.isCancelled {
                let gone = min(1, (ContinuousClock.now - began) / .seconds(Self.settles))
                if gone == 1 { return blend(nil) }
                blends.map { blend(Pull(ix: $0.ix, step: $0.step, share: abs(from) / wide * pow(1 - gone, 3))) }
                try? await Task.sleep(for: .milliseconds(12))
            }
        }
    }

    private static let settles = 0.18

    @ViewBuilder private func rows(_ side: JSON) -> some View {
        if state.calendar.at.on("shown") { Agenda(day: state.calendar.at, look: state.look, bare: true) }
        let first = side.list("pinned").first { $0.text("kind") != "folder" }.flatMap { ($0["tabs"] as? [String])?.first }
        title(side, first.map { Drop(target: $0, first: true) } ?? Drop(kind: "pinned"))
        lines(side.list("pinned"))
        if let top = side.shown("top") { group(top) }
        ForEach(side.list("lists").map { json($0) }, id: \.self) { Listed(list: object($0), look: state.look, style: tablet.style) }
        divider(side)
        fresh(side)
        ForEach(side.list("groups").map { json($0) }, id: \.self) { group(object($0)) }
        lines(side.list("loose"))
    }

    private func title(_ side: JSON, _ drop: Drop) -> some View {
        let name = side.text("title")
        return Name(text: name).font(.system(.footnote, weight: .semibold)).foregroundStyle(state.look.muted)
            .padding(.horizontal, 9).padding(.bottom, 5)
            .frame(maxWidth: .infinity, minHeight: 40, alignment: .bottomLeading)
            .accessibilityHidden(true)
            .lands(drop, state.look)
            .overlay { Grip(on: "space", id: nil, title: name, spoken: name, open: nil, heading: true, drop: drop) {} }
    }

    @ViewBuilder private func lines(_ lines: [JSON], within: Int = 0) -> some View {
        ForEach(lines.map { json($0) }, id: \.self) { said in
            let line = object(said)
            if line.text("kind") == "folder" { Fold(line: line, folder: true, state: state, tablet: tablet, depth: line.number("depth") + within) } else {
                Cells(ids: line["tabs"] as? [String] ?? [], depth: line.number("depth") + within, state: state, tablet: tablet)
            }
        }
    }

    @ViewBuilder private func group(_ group: JSON) -> some View {
        Fold(line: group, folder: false, state: state, tablet: tablet, depth: 0)
        lines(group.list("rows"), within: 1)
    }

    /// Between what is kept and what is not, with Tidy and Clear for a pointer; a finger finds them in its menu.
    private func divider(_ side: JSON) -> some View {
        let (acts, look) = (side.list("acts"), state.look)
        return HStack(spacing: 0) {
            look.text.opacity(0.16).frame(height: 1)
            if over, Carry.shared.tab == nil {
                ForEach(acts.map { json($0) }, id: \.self) { said in
                    Button(object(said).text("label")) { Doing.run(object(said)) }.font(.system(.footnote, weight: .medium)).foregroundStyle(look.muted).padding(.horizontal, 10).buttonStyle(Sinks())
                }
            }
        }
        .padding(.horizontal, 9)
        .frame(minHeight: 30)
        .contentShape(.rect)
        .background { Land(drop: Drop(kind: "pinned")) }
        .contextMenu { ForEach(acts.map { json($0) }, id: \.self) { said in Button(object(said).text("label")) { Doing.run(object(said)) } } }
        .lands(Drop(kind: "pinned"), look, takes: true)
    }

    private func fresh(_ side: JSON) -> some View {
        let (look, on) = (state.look, side.on("fresh"))
        let loose = side.list("loose").first { $0.text("kind") != "folder" }.flatMap { ($0["tabs"] as? [String])?.first }
        let drop = loose.map { Drop(target: $0, first: true) } ?? Drop(kind: "tab")
        return Button {
            grows(.plus)
            Core.shared.call(command("newTab"))
        } label: {
            HStack(spacing: 12) {
                Icon("plus", 20)
                Text("New Tab").font(.system(.subheadline, weight: on ? .semibold : .regular)).lineLimit(1)
                Spacer(minLength: 0)
            }
            .foregroundStyle(look.text)
            .padding(.horizontal, 9)
            .frame(minHeight: tablet.style.pill)
            .raised(look, Side.tab, on: on)
            .frame(minHeight: tablet.style.step)
            .contentShape(.rect)
        }
        .buttonStyle(Sinks()).accessibilityAddTraits(on ? .isSelected : [])
        .spot(.plus, $spots)
        .background { Land(drop: drop) }
        .lands(drop, look, takes: loose == nil)
    }

    private var foot: some View {
        let look = state.look
        return HStack(spacing: 0) {
            Downloads(tablet: tablet, look: look, ink: look.muted, spots: $spots)
            Spaces(state: state, tablet: tablet, pull: pull).frame(maxWidth: .infinity)
            Tool(glyph: "person", name: "Profile and Settings", look: look, ink: look.muted) { Core.shared.go("settings") }
        }
        .padding(.bottom, 4)
    }
}

/// Keeps clear of the system's window controls in the corner.
struct Clear: ViewModifier {
    func body(content: Content) -> some View {
        if #available(iOS 26, *) { content.containerCornerOffset(.leading, sizeToFit: true) } else { content }
    }
}

/// The button of the downloads, with a ring that fills as they arrive.
struct Downloads: View {
    let tablet: Tablet
    let look: Look
    var ink: Color?
    @Binding var spots: [Grower: CGRect]

    var body: some View {
        let ring = tablet.side.at.shown("ring")
        Button { Core.shared.go("downloads") } label: {
            Loads(ring: ring, look: look).foregroundStyle(ink ?? look.text).frame(width: Side.touch, height: Side.touch).contentShape(.rect)
        }
        .buttonStyle(Sinks())
        .accessibilityLabel(ring?.text("label") ?? "Downloads")
        .accessibilityValue((ring?["share"] as? Double).map { $0.formatted(.percent.precision(.fractionLength(0))) } ?? "")
        .hoverEffect(.highlight)
        .spot(.downloads, $spots)
    }
}

/// The sign of the downloads, whose circle fills as they arrive and holds a check mark once the last one is saved.
struct Loads: View {
    static let glyph = "circle-arrow-down"
    let ring: JSON?
    let look: Look

    var body: some View {
        let saved = ring?.on("saved") == true
        ZStack {
            if let ring {
                Circle().stroke(ring.on("unknown") ? look.accent.opacity(0.45) : look.text.opacity(0.16), lineWidth: 2)
                Circle().trim(from: 0, to: saved ? 1 : ring["share"] as? Double ?? 0).stroke(look.accent, style: StrokeStyle(lineWidth: 2, lineCap: .round)).rotationEffect(.degrees(-90))
                if saved { Icon("check", 12).transition(.scale(scale: 0.7).combined(with: .opacity)) } else {
                    Path { arrow in
                        arrow.addLines([CGPoint(x: 10, y: 6.2), CGPoint(x: 10, y: 13.8)])
                        arrow.addLines([CGPoint(x: 6.7, y: 10.5), CGPoint(x: 10, y: 13.8), CGPoint(x: 13.3, y: 10.5)])
                    }
                    .stroke(style: StrokeStyle(lineWidth: 1.6, lineCap: .round, lineJoin: .round)).transition(.opacity)
                }
            } else { Icon(Self.glyph, 20) }
        }
        .frame(width: 20, height: 20)
        .animation(look.still ? nil : .easeOut(duration: 0.18), value: json(ring ?? [:]))
    }
}

/// The spaces as dots, the one shown in blue; pressing them lists the spaces.
struct Spaces: View {
    let state: PhoneState
    let tablet: Tablet
    var pull: Sidebar.Pull?

    var body: some View {
        let (look, spaces, dots) = (state.look, state.spaces.at, tablet.side.at.part("dots"))
        let count = (dots["spaces"] as? [Int])?.count ?? 0
        Menu {
            ForEach(spaces.list("spaces").filter { !$0.on("hidden") || $0.on("shown") }.map { json($0) }, id: \.self) { said in
                let space = object(said)
                Toggle(space.text("label"), isOn: Binding { space.on("shown") } set: { _ in Core.shared.call(command("space", ["ix": space.number("ix")])) })
            }
            Divider()
            ForEach(["leave", "private", "new"], id: \.self) { name in if let act = spaces.shown(name) { Button(act.text("label")) { Doing.run(act) } } }
            let more = spaces.part("menu")
            Section { ForEach(more.list("acts").map { json($0) }, id: \.self) { said in Button(object(said).text("label")) { Doing.run(object(said)) } } }
            if let profiles = more.shown("profiles") {
                Menu(profiles.text("label")) {
                    ForEach(profiles.list("items").map { json($0) }, id: \.self) { said in
                        let item = object(said)
                        if item.on("checked") { Label(item.text("label"), systemImage: "checkmark") } else { Button(item.text("label")) { Doing.run(item) } }
                    }
                }
            }
        } label: {
            Group {
                if let mode = state.mode { Icon(mode.glyph, 18).foregroundStyle(look.text) } else {
                    HStack(spacing: 6) {
                        ForEach(0..<max(1, count), id: \.self) { at in
                            let shown = lit(at, count, dots.number("current"))
                            Circle().fill(look.text.opacity(0.24 * (1 - shown))).overlay { Circle().fill(look.accent.opacity(shown)) }.frame(width: 7, height: 7)
                        }
                    }
                }
            }
            .frame(minWidth: Side.touch, minHeight: Side.touch).contentShape(.rect)
        }
        .accessibilityLabel("Spaces").accessibilityValue(tablet.side.at.text("title"))
    }

    /// How much of its blue the dot `at` shows.
    private func lit(_ at: Int, _ count: Int, _ current: Int) -> CGFloat {
        let share = pull?.share ?? 0
        return count < 2 ? 1 : at == current ? 1 - share : at == current + (pull?.step ?? 0) ? share : 0
    }
}

/// The favourites as tiles, with a place for one more while a tab is in the hand.
private struct Tiles: View {
    let state: PhoneState
    let tablet: Tablet

    var body: some View {
        let (look, side, style) = (state.look, tablet.side.at, tablet.style)
        let tiles = side["tiles"] as? [String] ?? []
        let opens = side.on("pins") && Carry.shared.tab.map { !tiles.contains($0) } ?? false
        LazyVGrid(columns: Array(repeating: GridItem(spacing: Side.gap), count: style.across + (opens ? 1 : 0)), spacing: Side.gap) {
            ForEach(tiles, id: \.self) { if let tab = tablet.tabs[$0] { tile($0, tab) } }
            if opens {
                let drop = Drop(kind: "tile")
                let over = Carry.shared.over?.drop == drop
                RoundedRectangle(cornerRadius: fit(Side.tab)).fill(look.text.opacity(over ? 0.16 : 0.08)).overlay(RoundedRectangle(cornerRadius: fit(Side.tab)).strokeBorder(look.accent.opacity(over ? 1 : 0.5), lineWidth: over ? 2 : 1))
                    .frame(height: style.tile).overlay { Land(drop: drop) }.accessibilityHidden(true)
            }
        }
        .animation(motion(look.still), value: opens)
    }

    private func tile(_ id: String, _ tab: TabRow) -> some View {
        let (look, front) = (state.look, id == state.tab)
        let shape = RoundedRectangle(cornerRadius: fit(Side.tab), style: .continuous)
        let drop = Drop(target: id, across: true)
        return TabIcon(tab: tab, style: tablet.style, look: look, size: tablet.style.tiles == "compact" ? 17 : 20)
            .frame(maxWidth: .infinity, minHeight: tablet.style.tile)
            .background { if !front, !look.glass { shape.fill(look.field) } }
            .overlay { if !front, look.glass { shape.strokeBorder(.white.opacity(look.light ? 0.6 : 0.12), lineWidth: 0.75) } }
            .raised(look, fit(Side.tab), on: front)
            .overlay(alignment: .topTrailing) { if tab.unread, tablet.style.dots { Circle().fill(look.accent).frame(width: 7, height: 7).padding(7).accessibilityHidden(true) } }
            .opacity(Carry.shared.tab == id ? 0.35 : 1)
            .lands(drop, look)
            .overlay { Grip(tab, chosen: front, drop: drop) }
            .modifier(Rests(tab: id))
    }
}

/// Tells the core of a pointer that rests on `tab`, whose card it then shows.
struct Rests: ViewModifier {
    let tab: String
    @State private var on = false

    func body(content: Content) -> some View {
        content.onHover(perform: tell).onDisappear { tell(false) }
    }

    private func tell(_ now: Bool) {
        guard now != on else { return }
        on = now
        Core.shared.call(command("hover", ["tab": tab, "on": now]))
    }
}

/// A tab's icon, faint while it loads and, where the user wants that, grey while it sleeps.
struct TabIcon: View {
    let tab: TabRow
    let style: Style
    let look: Look
    var size: CGFloat = 20

    var body: some View {
        let dims = tab.asleep && style.dim
        SiteIcon(site: tab.site, look: look, size: size, corner: 5).grayscale(dims ? 1 : 0).opacity(dims ? 0.45 : tab.loading ? 0.6 : 1)
    }
}

/// The line of a folder or a group, which opens or closes it.
private struct Fold: View {
    let line: JSON
    let folder: Bool
    let state: PhoneState
    let tablet: Tablet
    let depth: Int

    var body: some View {
        let (id, look, open) = (line.number("id"), state.look, line.on("open"))
        let (icon, tint) = (line.text("icon"), folder ? nil : tablet.tints[id])
        let drop = folder ? Drop(kind: "pinned", folder: id) : Drop(kind: "tab", group: id)
        let otherwise = folder ? (open ? "folder-open" : "folder") : "group"
        HStack(spacing: 12) {
            Group {
                if !icon.isEmpty, !icon.allSatisfy(\.isASCII) { Text(icon).font(.system(size: 15)) } else { Icon(icon.isEmpty ? otherwise : icon, 19).foregroundStyle(tint ?? look.muted) }
            }
            .frame(width: 20, height: 20)
            Name(text: line.text("name")).font(.system(.subheadline, weight: .semibold)).foregroundStyle(look.text).frame(maxWidth: .infinity, alignment: .leading)
            if tablet.style.cards, let holds = line.shown("holds"), holds.number("count") > 0 {
                HStack(spacing: 4) {
                    ForEach(Array((holds["sites"] as? [String] ?? []).enumerated()), id: \.offset) { SiteIcon(site: Site(0, tile: ["icon": $1]), look: look, size: 15, corner: 4) }
                    Text("\(holds.number("count"))").font(.footnote).foregroundStyle(look.muted)
                }
            }
        }
        .padding(.leading, 9 + 14 * CGFloat(depth)).padding(.trailing, 9)
        .frame(minHeight: tablet.style.pill)
        .lands(drop, look, takes: true)
        .frame(minHeight: tablet.style.step)
        .accessibilityHidden(true)
        .overlay {
            Grip(on: folder ? "folder" : "group", id: id, title: line.text("name"), spoken: tablet.spoken[(folder ? "folder" : "group") + String(id)] ?? line.text("name"), open: open, drop: drop) {
                Core.shared.call(command("group", ["id": id, "folder": folder, "collapsed": open]))
            }
        }
    }
}

/// A tab, or the tabs of a split side by side.
struct Cells: View {
    let ids: [String]
    let depth: Int
    let state: PhoneState
    let tablet: Tablet
    /// Whether tabs lie side by side in the strip across the top.
    var across = false

    var body: some View {
        let (look, style) = (state.look, tablet.style)
        HStack(spacing: 0) {
            ForEach(Array(ids.enumerated()), id: \.element) { at, id in
                if at > 0 { look.text.opacity(0.16).frame(width: 1).padding(.vertical, 10) }
                if let tab = tablet.tabs[id] { Cell(id: id, tab: tab, depth: at == 0 ? depth : 0, small: ids.count > 1, state: state, tablet: tablet, across: across) }
            }
        }
        .frame(minHeight: across ? 38 : style.pill)
        .raised(look, across ? 19 : fit(Side.tab), on: state.tab.map(ids.contains) ?? false)
        .frame(minHeight: across ? 44 : style.step)
    }
}

private struct Cell: View {
    let id: String
    let tab: TabRow
    let depth: Int
    let small: Bool
    let state: PhoneState
    let tablet: Tablet
    let across: Bool
    @State private var over = false

    var body: some View {
        let (look, front, style) = (state.look, id == state.tab, tablet.style)
        let drop = Drop(target: id, across: across)
        let closes = over && !small && Carry.shared.tab == nil
        HStack(spacing: 12) {
            TabIcon(tab: tab, style: style, look: look)
            Name(text: tab.site.title).font(.system(.subheadline, weight: front ? .semibold : .regular)).foregroundStyle(look.text).frame(maxWidth: .infinity, alignment: .leading)
            if tab.asleep, style.dim { Icon("moon", 14).foregroundStyle(look.muted) }
            if tab.muted || tab.playing { Icon(tab.muted ? "volume-x" : "volume-2", 16).foregroundStyle(look.muted) }
            if tab.unread, style.dots { Circle().fill(look.accent).frame(width: 7, height: 7) }
            if closes { Color.clear.frame(width: 28, height: 1) }
        }
        .padding(.leading, 9 + 14 * CGFloat(depth)).padding(.trailing, 9)
        .frame(maxHeight: .infinity)
        .background { if over, !front { RoundedRectangle(cornerRadius: fit(Side.tab)).fill(look.text.opacity(0.06)) } }
        .opacity(Carry.shared.tab == id ? 0.35 : 1)
        .accessibilityHidden(true)
        .lands(drop, look)
        .overlay { Grip(tab, chosen: front, drop: drop) }
        .overlay(alignment: .trailing) {
            if closes {
                Button { Core.shared.call(command("close", ["tab": id])) } label: { Icon("close", 15).foregroundStyle(look.muted).frame(width: 36, height: 36) }
                    .buttonStyle(Sinks()).accessibilityHidden(true).padding(.trailing, 2)
            }
        }
        .onHover { over = $0 }
        .modifier(Rests(tab: id))
    }
}

/// The latest chats or the bookmarks, beneath a header that folds them.
private struct Listed: View {
    let list: JSON
    let look: Look
    let style: Style

    var body: some View {
        let fold = list.part("fold")
        let marks = fold.text("on") == "marks"
        HStack(spacing: 0) {
            HStack(spacing: 6) {
                Name(text: list.text("title")).font(.system(.footnote, weight: .semibold))
                Icon(list.on("open") ? "chevron-down" : "chevron-right", 14)
                Spacer(minLength: 0)
            }
            .foregroundStyle(look.muted)
            .padding(.horizontal, 9)
            .frame(minHeight: Side.touch)
            .accessibilityHidden(true)
            .overlay { if marks, let onto = Carry.shared.onto, onto.target == nil { Taking(look: look) } }
            .overlay {
                Grip(on: fold.text("on"), id: nil, title: list.text("title"), spoken: list.text("title"), open: list.on("open"), takes: marks ? .some(nil) : nil) { Core.shared.call(fold) }
            }
            let more = list.part("more")
            Tool(glyph: more.text("glyph"), name: more.text("label"), look: look, ink: look.muted) { Doing.run(more) }
        }
        ForEach(list.list("rows").map { json($0) }, id: \.self) { row(object($0)) }
    }

    @ViewBuilder private func row(_ row: JSON) -> some View {
        let mark = row["mark"] as? Int
        let site = Site(0, tile: ["label": row.text("title"), "host": row.text("detail"), "icon": row["icon"] ?? NSNull(), "call": row.part("call")])
        let face = HStack(spacing: 12) {
            if site.icon != nil { SiteIcon(site: site, look: look, size: 20, corner: 5) } else { Icon(row.text("glyph"), 18).foregroundStyle(look.muted).frame(width: 20, height: 20) }
            Name(text: site.title).font(.subheadline).foregroundStyle(look.text).frame(maxWidth: .infinity, alignment: .leading)
            if !site.detail.isEmpty { Text(site.detail).font(.footnote).foregroundStyle(look.muted).lineLimit(1) }
        }
        .padding(.leading, 9 + 14 * CGFloat(row.number("depth"))).padding(.trailing, 9)
        .frame(minHeight: style.pill)
        if let mark {
            face
                .overlay { if let onto = Carry.shared.onto, onto.target == mark { if onto.place == "into" { Taking(look: look) } else { Landing(look: look, after: onto.place == "after") } } }
                .opacity(Carry.shared.mark == mark ? 0.35 : 1)
                .frame(minHeight: style.step)
                .accessibilityHidden(true)
                .overlay { Grip(on: "mark", id: mark, title: site.title, spoken: site.title, open: row["open"] as? Bool, hold: .mark(mark), takes: .some(mark), icon: site, press: site.open) }
        } else {
            Button { Doing.run(["call": row.part("call")]) } label: { face.frame(minHeight: style.step).contentShape(.rect) }.buttonStyle(Sinks())
        }
    }
}

/// A place that takes a tab and is nothing else.
struct Land: UIViewRepresentable {
    let drop: Drop

    func makeUIView(context _: Context) -> Grip.Area {
        let area = Grip.Area()
        area.addInteraction(UIDropInteraction(delegate: area))
        return area
    }

    func updateUIView(_ area: Grip.Area, context _: Context) {
        area.shown = Grip(title: "", spoken: "", drop: drop, menu: { [] }, open: {})
    }
}

/// Follows a swipe sideways over what it lies behind, by finger or trackpad.
private struct Sideways: UIViewRepresentable {
    let on: Bool
    let moved: (CGFloat) -> Void
    let ended: (_ by: CGFloat, _ speed: CGFloat) -> Void

    final class Area: UIView, UIGestureRecognizerDelegate {
        var shown: Sideways?
        private lazy var pan: UIPanGestureRecognizer = {
            let pan = UIPanGestureRecognizer(target: self, action: #selector(follow))
            (pan.delegate, pan.allowedScrollTypesMask) = (self, .continuous)
            return pan
        }()

        // The rows lie in front of this view, so the window tells of the fingers on them.
        override func willMove(toWindow window: UIWindow?) {
            super.willMove(toWindow: window)
            pan.view?.removeGestureRecognizer(pan)
            window?.addGestureRecognizer(pan)
        }

        override func gestureRecognizerShouldBegin(_: UIGestureRecognizer) -> Bool {
            let by = pan.translation(in: self)
            let at = pan.location(in: self)
            return shown?.on == true && bounds.contains(CGPoint(x: at.x - by.x, y: at.y - by.y)) && abs(by.x) >= 2 * abs(by.y)
        }

        @objc private func follow() {
            let by = pan.translation(in: self).x
            switch pan.state {
            case .began, .changed: shown?.moved(by)
            case .ended: shown?.ended(by, pan.velocity(in: self).x)
            case .cancelled, .failed: shown?.ended(0, 0)
            default: break
            }
        }
    }

    func makeUIView(context _: Context) -> Area { Area() }

    func updateUIView(_ area: Area, context _: Context) { area.shown = self }
}
