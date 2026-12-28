// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import SwiftUI

/// The measures of the bar, in points from the screen's lower edge.
enum Measure {
    static let below: CGFloat = 32
    static let button: CGFloat = 48
    static let pill: CGFloat = 28
    static let above: CGFloat = 58
    static let covered = below + above + pill + 8
}

private struct Stage: UIViewRepresentable {
    let covered: CGFloat
    let beside: (tab: String, side: CGFloat)?
    let size: CGSize?
    let desk: Pages.Desk?
    let hidden: Bool
    let touched: (CGPoint) -> Void

    func makeUIView(context _: Context) -> Pages { Core.shared.pages }

    func updateUIView(_ pages: Pages, context _: Context) {
        pages.covered = covered
        pages.beside = beside
        (pages.size, pages.desk, pages.touched) = (size, desk, touched)
        if hidden, !pages.accessibilityElementsHidden {
            fold(pages)
            // A field of the app that opens now takes the keyboard over by itself. Taken from the page
            // before that, WebKit's late answer would end the typing in the new field.
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.3) { if pages.accessibilityElementsHidden { release(pages) } }
        }
        // A page whose own dialog waits does not answer a screen reader, so it is never asked beneath one.
        pages.accessibilityElementsHidden = hidden
    }

    /// Takes the keyboard from the page, which can take it back by itself only as long as it has not lost it.
    private func release(_ view: UIView) {
        if view.isFirstResponder { view.resignFirstResponder() } else { view.subviews.forEach(release) }
    }

    /// Closes the menu of a selection, which the system draws above everything of the app.
    private func fold(_ view: UIView) {
        for menu in view.interactions.compactMap({ $0 as? UIEditMenuInteraction }) { menu.dismissMenu() }
        view.subviews.forEach(fold)
    }
}

/// A tab lying beside the open one; one without a page of its own shows as a plain card.
struct Neighbour {
    let tab: String
    let page: Bool

    init?(_ answer: Any?, _ side: String) {
        guard let beside = (answer as? JSON)?[side] as? JSON else { return nil }
        (tab, page) = (beside.text("tab"), beside.on("page"))
    }
}

/// The screen: the page, the bar over it and the sheet that grows from the bar. A window with room for it has the
/// sidebar or the toolbar in the bar's place.
struct PhoneView: View {
    let state: PhoneState
    @State private var drag: CGFloat = 0
    @State private var neighbours: (previous: Neighbour?, next: Neighbour?)?
    /// What a finger on the bar does: it goes sideways or not, on the address or beside it.
    @State private var swiped: (across: Bool, address: Bool)?
    @GestureState private var swiping = false
    @State private var grower = Grower.plus
    @State private var spots: [Grower: CGRect] = [:]
    @State private var sheet: Entry?
    @State private var presence: CGFloat = 0
    @State private var keyboard: CGFloat = 0
    /// What the status bar hides.
    @State private var top: CGFloat = 0
    @State private var panel: JSON?
    @State private var notch: CGFloat = 0
    @State private var raised: CGFloat = 0
    @State private var tabs: CGFloat = 0
    @State private var overview = false
    @State private var finds: CGFloat = 56
    @State private var moving = false
    /// How tall what stands above the bar is, and whether the user writes there.
    @State private var above: CGFloat = 0
    @State private var writes = false
    /// The pane whose address shows, until when it does.
    @State private var named: String?
    @State private var fades: Task<Void, Never>?
    @ScaledMetric(relativeTo: .body) private var wide: CGFloat = 272
    @Environment(\.accessibilityReduceTransparency) private var unclear
    @Environment(\.colorSchemeContrast) private var contrast
    @Environment(\.colorScheme) private var scheme
    @Environment(\.accessibilityReduceMotion) private var reduced
    @Environment(\.accessibilityVoiceOverEnabled) private var spoken

    private var opaque: Bool { unclear || contrast == .increased }
    private var still: Bool { state.look.still }
    private var beside: Neighbour? { drag > 0 ? neighbours?.previous : drag < 0 ? neighbours?.next : nil }

    private var whole: String? { Core.whole.contains(Core.shared.screen) ? Core.shared.screen : nil }

    /// What is done on the page itself, in the place of the bar.
    private var tool: String? { ["area", "measure"].first { $0 == Core.shared.screen } }

    /// Large text makes the address taller than the bar allows for.
    private var covered: CGFloat {
        if state.tablet != nil { return 0 }
        let tall = state.address == nil ? 0 : spots[.address]?.height ?? 0
        return state.bare || !state.panes.isEmpty ? Measure.below + max(Measure.button, state.bare ? tall : 0) + 8 : Measure.covered + max(0, tall - Measure.pill)
    }

    var body: some View {
        ZStack {
            browser.coordinateSpace(.named(Self.space)).ignoresSafeArea().accessibilityHidden(whole != nil || asks)
            if let whole { Whole(state: state, screen: whole).accessibilityHidden(asks).transition(still ? .opacity : .offset(y: 40).combined(with: .opacity)) }
            GeometryReader { room in
                if sheet == nil, state.prompts.at.shown("sheet") == nil || state.prompts.at.shown("card") != nil {
                    let desk = desk(room.size)
                    CardLayer(state: state, site: Core.shared.screen == "site", still: still, size: room.size, top: top, covered: desk == nil ? covered : 16, above: above, keyboard: keyboard, pane: desk.map { front($0) } ?? Pages.front(state.panes, in: room.size), hangs: desk != nil, field: state.tablet?.over == true && state.panes.isEmpty ? spots[.address] : nil)
                }
            }
            .ignoresSafeArea()
        }
        // The glass is as light as the look, which may follow the page and not the system.
        .environment(\.colorScheme, state.look.light ? .light : .dark)
        .fontDesign(state.look.font)
        .animation(motion(still), value: whole)
        .animation(motion(still), value: state.folded)
        .modifier(Asking())
        .onChange(of: [scheme == .light, opaque, reduced, spoken], initial: true) { Core.shared.call(command("appearance", ["light": scheme == .light, "opaque": opaque, "still": reduced, "reads": spoken])) }
        .onChange(of: Core.shared.screen) { was, now in
            if now == "tabs" { (overview, moving) = (true, true) } else if was == "tabs" { moving = true }
            withAnimation(motion(still)) { tabs = now == "tabs" ? 1 : 0 } completion: {
                moving = false
                if Core.shared.screen != "tabs" { overview = false }
            }
            show(now)
        }
        .onChange(of: state.panel) { show(Core.shared.screen) }
        .onGeometryChange(for: CGFloat.self) { $0.safeAreaInsets.top } action: { top = $0 }
        .onGeometryChange(for: CGFloat.self) { max($0.safeAreaInsets.leading, $0.safeAreaInsets.trailing) } action: { notch = $0 }
        .onChange(of: state.field, initial: true) { was, now in
            if let now { sheet = now }
            guard (was != nil) != (now != nil) || presence == 0 && now != nil else { return }
            withAnimation(motion(still)) { presence = now == nil ? 0 : 1 } completion: { if state.field == nil { sheet = nil } }
        }
        .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardWillChangeFrameNotification)) { note in
            guard let end = note.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? CGRect else { return }
            withAnimation(motion(still)) { keyboard = max(0, UIScreen.main.bounds.height - end.minY) }
        }
    }

    /// Whether a question or the site card lies over everything else, and not in the page's place.
    private var asks: Bool {
        sheet == nil && (Core.shared.screen == "site" || state.prompts.at.shown("card").map { !CardLayer.stands($0) } ?? false)
    }

    /// The page and everything that grows out of its bar.
    private var browser: some View {
        GeometryReader { room in
            let size = room.size
            let desk = desk(size)
            let pane = desk == nil ? Pages.front(state.panes, in: size) : nil
            let home = desk.map { front($0) } ?? pane ?? CGRect(origin: .zero, size: size)
            let (page, over) = (state.page.at, state.prompts.at.shown("sheet"))
            let picking = page.shown("picking")
            let aside = over != nil || picking != nil || tool != nil
            let named = desk == nil && presence == 0 && (picking != nil || panel?.text("id") == "find") ? state.address : nil
            let fold: CGFloat = state.folded && !spoken && state.field == nil ? 1 : 0
            ZStack(alignment: .bottom) {
                Group {
                    state.look.page
                    if let desk, desk.runs, state.panes.isEmpty, state.start == nil, let ground = state.ground { ground.frame(height: desk.area.minY).frame(maxHeight: .infinity, alignment: .top) }
                    Stage(covered: covered, beside: beside.flatMap { $0.page ? ($0.tab, drag > 0 ? -1 : 1) : nil },
                          size: page.shown("size").map { CGSize(width: $0.number("width"), height: $0.number("height")) },
                          desk: desk, hidden: asks || sheet != nil || overview || whole != nil, touched: { point in desk.map { touch(point, $0) } })
                    if let start = state.start, let desk, state.panes.isEmpty { WideStart(state: state, start: start, size: size, area: desk.area, hidden: presence, spots: $spots) { grower = $0 } }
                    ZStack {
                        if let start = state.start {
                            if desk == nil { StartPage(state: state, start: start) } else if !state.panes.isEmpty {
                                WideStart(state: state, start: start, size: home.size, area: CGRect(origin: .zero, size: home.size), hidden: presence, spots: $spots) { grower = $0 }
                            }
                        }
                        if let document = state.document?.at { Document(document: document, look: state.look, top: pane == nil ? top : 0, covered: max(0, covered - (size.height - home.maxY))).id(state.tab) }
                    }
                    .frame(width: home.width, height: home.height).clipped().position(x: home.midX, y: home.midY)
                    // A sheet over the page lies in the stage beneath them.
                    if over == nil { if let desk, let tablet = state.tablet { Tiled(state: state, tablet: tablet, area: desk.area, named: self.named, grows: { grower = $0 }, spots: $spots) } else { Panes(state: state, size: size, spots: $spots) { grower = $0 } } }
                    if let beside, !beside.page {
                        state.look.page.offset(x: (drag > 0 ? -1 : 1) * (size.width + Pages.gap))
                    }
                }
                .offset(x: drag)
                .accessibilityHidden(sheet != nil || overview || whole != nil)
                if !aside, tabs == 0, presence == 0, raised == 0 { Above(state: state, high: $above, writes: $writes).padding(.bottom, max(fold > 0 ? 22 + Measure.pill + 14 : covered, writes ? keyboard + 8 : 0, desk == nil ? 0 : 16)).offset(x: home.midX - size.width / 2).transition(.scale(scale: 0.86, anchor: .bottom).combined(with: .opacity)) }
                if let tablet = state.tablet, let desk {
                    around(tablet, desk, size).accessibilityHidden(sheet != nil || overview || whole != nil || asks).allowsHitTesting(!aside || tool == nil)
                } else { Bar(state: state, fold: fold, hidden: aside ? 1 : max(presence, raised, tabs), lent: sheet == nil || still ? nil : grower, covered: sheet != nil || panel != nil || overview || aside || whole != nil, spots: $spots) { grower = $0 }
                    .disabled(swiped != nil)
                    // A swipe the system takes away ends without a word.
                    .onChange(of: swiping) { if !swiping, swiped != nil { settle() } }
                    .simultaneousGesture(swipe(size.width))
                    .allowsHitTesting(!aside) }
                if let over { Foot(sheet: over, look: state.look).frame(width: desk?.area.width).offset(x: (desk?.area.midX ?? size.width / 2) - size.width / 2).transition(.opacity) }
                // The bar is away here, but the page stays in reach and can move on.
                if let named {
                    Named(host: named.host, spoken: named.spoken, warned: named.warned, secure: named.secure, look: state.look).padding(.horizontal, 22)
                        .padding(.bottom, picking != nil ? covered : max(keyboard, 0) + 8 + finds + 8)
                        .opacity(picking != nil ? 1 : raised)
                }
                if let picking { Hint(text: picking.text("label"), stop: picking.part("stop").text("label"), look: state.look) { Core.shared.call(picking.part("stop").part("call")) }.transition(.offset(y: 40).combined(with: .opacity)) }
                if tool == "measure" { Ruler(tool: state.panel?.at ?? [:], look: state.look).transition(.opacity) }
                if tool == "area" { Area(tool: state.panel?.at ?? [:], look: state.look).transition(.opacity) }
                if overview { Overview(state: state, size: size, top: top, side: notch, presence: tabs, moving: moving, still: still) }
                let assistant = AssistantSheet(look: state.look, from: spots[.menu] ?? .zero, still: still, room: CGSize(width: size.width, height: size.height - max(keyboard, 0)), top: top,
                                               aside: desk.map { CGRect(x: size.width - Side.edge - 380, y: max($0.area.minY, top) + Side.edge, width: 380, height: size.height - max(keyboard, 0) - max($0.area.minY, top) - 2 * Side.edge) })
                // It stays open beside the page on a tablet, where a panel lies over it.
                if desk != nil { assistant }
                if let panel {
                    if panel.text("id") != "find" {
                        Color.black.opacity(0.133 * raised).contentShape(.rect).onTapGesture { Core.shared.go("page") }.accessibilityHidden(true)
                    }
                    PanelSheet(state: state, panel: panel, from: desk.map { spot(panel.text("id"), $0) } ?? spots[grower == .plus ? .menu : grower] ?? .zero, still: still,
                               room: CGSize(width: size.width, height: size.height - max(keyboard, 0)), top: top, presence: raised, floats: desk != nil, finds: $finds)
                }
                if desk == nil { assistant }
                if let shown = state.field ?? sheet {
                    Color.clear.contentShape(.rect).onTapGesture(perform: cancel).accessibilityHidden(true)
                    if let tablet = state.tablet, let desk {
                        let above = max(desk.area.minY, top)
                        CommandCard(look: state.look, tablet: tablet, field: shown, open: state.field != nil, from: spots[state.start == nil ? grower : .start] ?? spot("", desk),
                                    room: CGRect(x: desk.area.minX, y: above, width: desk.area.width, height: size.height - max(keyboard, 0) - above), presence: presence, close: cancel)
                    } else { Sheet(look: state.look, field: shown, open: state.field != nil, from: spots[grower] ?? .zero, plus: grower == .plus, still: still,
                          room: CGSize(width: size.width, height: size.height - max(keyboard, 34)), top: top, presence: presence, close: cancel) }
                }
                if let tablet = state.tablet, Core.shared.screen == "shortcuts" || tablet.switcher != nil {
                    Color.black.opacity(0.133).contentShape(.rect).onTapGesture { Core.shared.go("page") }.accessibilityHidden(true)
                    Group { if let switcher = tablet.switcher?.at { Recent(state: state, tablet: tablet, switcher: switcher) } else { Shortcuts(look: state.look, size: size) } }
                        .frame(maxHeight: .infinity).transition(still ? .opacity : .scale(scale: 0.96).combined(with: .opacity))
                }
            }
            .frame(width: size.width, height: size.height)
            .animation(motion(still), value: [aside, state.tip != nil, state.media.at.on("shown"), state.tablet?.sidebar, state.tablet?.peeking, state.tablet?.over, state.tablet?.strip == nil, state.tablet?.switcher == nil, Core.shared.screen == "shortcuts"])
            .onContinuousHover(coordinateSpace: .named(Self.space)) { moved($0, desk, size) }
            .task(id: [state.tab, state.address?.host, state.loading ? "loading" : nil, Core.shared.screen]) {
                guard state.address != nil, !state.loading, Core.shared.screen == "page" else { return }
                try? await Task.sleep(for: .milliseconds(600))
                if !Task.isCancelled { Core.shared.call(command("still", ["tab": state.tab ?? "", "width": home.width, "height": home.height])) }
            }
        }
        .onChange(of: whole == nil && !overview ? spots[.menu] : nil, initial: true) { Core.shared.menu = $1 }
        .onGeometryChange(for: CGSize.self) { $0.size } action: { Core.shared.call(command("size", ["width": $0.width, "height": $0.height])) }
    }

    nonisolated static let space = "phone"

    private var side: CGFloat { min(wide, 340) }
    private var tall: CGFloat { (state.tablet?.style.slim == true ? 58 : 68) - (state.tablet?.strip == nil ? 0 : state.tablet?.style.slim == true ? 11 : 21) + (state.tablet?.strip == nil ? 0 : 50) }

    /// Where the page lies in a window of `size` with room for the sidebar.
    private func desk(_ size: CGSize) -> Pages.Desk? {
        guard let tablet = state.tablet else { return nil }
        let frame = tablet.style.page
        let left = tablet.sidebar ? Side.edge + side + max(Side.edge, frame) : frame
        let above = tablet.over ? top + tall + 2 * Side.edge : frame > 0 ? max(top, frame) : 0
        return Pages.Desk(area: CGRect(x: left, y: above, width: max(0, size.width - left - frame), height: max(0, size.height - above - frame)), gap: tablet.style.panes, corner: tablet.style.corner, runs: frame == 0)
    }

    /// The page in front, one of a split or alone.
    private func front(_ desk: Pages.Desk) -> CGRect { state.panes.first(where: \.front).map { Pages.place($0.place, in: desk.area, gap: desk.gap) } ?? desk.area }

    /// The button a panel belongs to, else the top of the page.
    private func spot(_ panel: String, _ desk: Pages.Desk) -> CGRect {
        let least = max(desk.area.minY, top)
        if panel == "find" { return CGRect(x: desk.area.maxX - 12 - 360, y: least + 12, width: 360, height: 56) }
        let own: Grower = panel == "pageHistory" ? .trail : panel == "downloads" ? .downloads : panel.isEmpty ? .plus : .menu
        return spots[own] ?? CGRect(x: desk.area.midX - 60, y: least + 4, width: 120, height: 40)
    }

    /// Takes places only from what `stands`, and none from what is on its way out or only looks in.
    private func told(_ stands: KeyPath<Tablet, Bool>) -> Binding<[Grower: CGRect]> {
        Binding { spots } set: { told in
            guard let tablet = Core.shared.phone?.tablet, tablet[keyPath: stands] else { return }
            let moved: [Grower] = stands == \.over && tablet.sidebar ? [.trail, .downloads] : []
            spots = told.merging(spots.filter { moved.contains($0.key) }) { $1 }
        }
    }

    @ViewBuilder private func around(_ tablet: Tablet, _ desk: Pages.Desk, _ size: CGSize) -> some View {
        let docked = tablet.sidebar
        ZStack(alignment: .topLeading) {
            Color.clear.allowsHitTesting(false)
            if tablet.over {
                let left = docked ? 2 * Side.edge + side : Side.edge
                Toolbar(state: state, tablet: tablet, spots: told(\.over)) { grower = $0 }.frame(width: size.width - left - Side.edge).offset(x: left, y: top + Side.edge)
                    .transition(.offset(y: -80).combined(with: .opacity))
            }
            if docked || tablet.peeking {
                Sidebar(state: state, tablet: tablet, spots: told(\.sidebar)) { grower = $0 }.frame(width: side, height: size.height - top - 2 * Side.edge).offset(x: Side.edge, y: top + Side.edge)
                    .transition(still ? .opacity : .offset(x: -side - Side.edge))
            }
            if let card = tablet.card?.at { Peek(state: state, card: card, at: spots[.plus] ?? .zero, under: tablet.strip != nil, room: size).transition(.opacity) }
        }
        .animation(.easeOut(duration: 0.12), value: tablet.card)
    }

    /// Tells the core of a pointer at the edge where a hidden sidebar waits, and names the pane whose top it is on.
    private func moved(_ phase: HoverPhase, _ desk: Pages.Desk?, _ size: CGSize) {
        guard let desk, let tablet = state.tablet else { return }
        let at = if case .active(let point) = phase { point } else { CGPoint(x: -1, y: -1) }
        let reach = tablet.peeking ? Side.edge + side : Side.edge
        if tablet.peeking || tablet.style.autoHide && !tablet.sidebar && at.x < Side.edge * 2 {
            Core.shared.call(command("edge", ["x": at.x, "y": at.y, "pressed": false, "reach": reach, "top": 0, "bottom": size.height]))
        }
        guard !state.panes.isEmpty else { return }
        if let over = top(at, desk) { name(over, nil) } else if named != nil, fades == nil { name(named, .milliseconds(300)) }
    }

    private func touch(_ point: CGPoint, _ desk: Pages.Desk) { if let over = top(point, desk) { name(over, .seconds(4)) } }

    private func top(_ point: CGPoint, _ desk: Pages.Desk) -> String? {
        state.panes.first { pane in
            let place = Pages.place(pane.place, in: desk.area, gap: desk.gap)
            return place.contains(point) && point.y < place.minY + 56
        }?.id
    }

    /// Shows the address of `pane`, for as long as `stays` or until the pointer leaves.
    private func name(_ pane: String?, _ stays: Duration?) {
        fades?.cancel()
        (named, fades) = (pane, nil)
        guard let stays else { return }
        fades = Task {
            try? await Task.sleep(for: stays)
            if !Task.isCancelled { (named, fades) = (nil, nil) }
        }
    }

    private func show(_ screen: String) {
        let open = !["page", "site", "tabs", "area", "measure", "shortcuts"].contains(screen) && !Core.whole.contains(screen)
        if open, let now = state.panel?.at, now.text("id") == screen { panel = now }
        guard (raised == 1) != open, panel != nil else { return }
        withAnimation(motion(still)) { raised = open ? 1 : 0 } completion: { if raised == 0 { panel = nil } }
    }

    private func cancel() {
        Core.shared.call(command("cancel"))
    }

    /// Over the bar the page follows the finger to the tab beside it, on the address along its own
    /// history; upwards lie the tabs. The core decides where it ends.
    private func swipe(_ width: CGFloat) -> some Gesture {
        DragGesture(minimumDistance: 12, coordinateSpace: .named(Self.space))
            .updating($swiping) { _, on, _ in on = true }
            .onChanged { move in
                let far = move.translation.width
                if swiped == nil {
                    guard state.field == nil, state.swipes else { return }
                    let across = abs(far) > abs(move.translation.height)
                    swiped = (across, spots[.address]?.insetBy(dx: -4, dy: -10).contains(move.startLocation) ?? false)
                    if swiped! == (true, false) {
                        let answer = Core.shared.call(command("beside"))
                        neighbours = (Neighbour(answer, "previous"), Neighbour(answer, "next"))
                    }
                }
                guard swiped?.across == true else { return }
                drag = (far > 0 ? neighbours?.previous : neighbours?.next) == nil ? far * 0.25 : far
            }
            .onEnded { move in
                guard let swiped else { return }
                let side: CGFloat = drag > 0 ? 1 : -1
                let fields: JSON = [
                    "address": swiped.address, "x": move.translation.width, "y": move.translation.height, "vx": move.velocity.width, "vy": move.velocity.height, "width": width,
                ]
                if let to = Core.shared.call(command("swipe", fields)) as? String {
                    Core.shared.call(command("activate", ["tab": to]))
                    // The tab beside is the open one now, so it goes on from where it lies.
                    drag -= side * (width + Pages.gap)
                }
                settle()
            }
    }

    private func settle() {
        (neighbours, swiped) = (nil, nil)
        withAnimation(motion(still)) { drag = 0 }
    }
}
