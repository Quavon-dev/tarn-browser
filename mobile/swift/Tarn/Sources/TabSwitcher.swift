// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import SwiftUI

/// The space's tabs as a deck of cards, swiped through and swiped up to close; the spaces along
/// the top, Favorites and Pinned above the cards. It opens by shrinking the page into its card
/// and closes by growing the chosen card back into the page.
struct TabSwitcher: View {
    @Environment(Browser.self) private var browser
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var focused: TabKey?
    @State private var shown = false
    @State private var hero: Hero?
    @State private var frames = CardFrames()
    @State private var screen = CGRect.zero
    @State private var confirmClose = false
    @State private var naming = false
    @State private var newName = ""

    var body: some View {
        GeometryReader { g in
            ZStack {
                PageBackdrop(dim: browser.isPrivate ? 0.85 : 0.72)
                    .opacity(shown ? 1 : 0)
                VStack(spacing: 16) {
                    VStack(spacing: 16) {
                        spacesBar
                        if !browser.tiles.isEmpty || !browser.pinned.isEmpty { keptRow }
                    }
                    .opacity(shown ? 1 : 0)
                    .offset(y: shown || reduceMotion ? 0 : -16)
                    cards
                        .opacity(shown ? 1 : 0)
                        .scaleEffect(shown || reduceMotion ? 1 : 1.06)
                    bottomBar
                        .opacity(shown ? 1 : 0)
                        .offset(y: shown || reduceMotion ? 0 : 24)
                }
                if let hero { heroView(hero) }
            }
            .coordinateSpace(.named(CardFrames.space))
            .onAppear {
                // The page fills the screen below the status bar, to the bottom edge.
                screen = CGRect(x: 0, y: 0, width: g.size.width, height: g.size.height + g.safeAreaInsets.bottom)
            }
        }
        .environment(\.colorScheme, .dark)
        .accessibilityAddTraits(.isModal)
        .task { await present() }
        .confirmationDialog("Close all tabs in this space? Pinned tabs and Favorites stay.", isPresented: $confirmClose, titleVisibility: .visible) {
            Button("Close \(browser.tabs.count) Tabs", role: .destructive) { browser.closeAll() }
        }
        .alert("New Space", isPresented: $naming) {
            TextField("Name", text: $newName)
            Button("Create") {
                browser.newSpace(newName)
                newName = ""
            }
            Button("Cancel", role: .cancel) { newName = "" }
        }
    }

    // MARK: Top

    private var spacesBar: some View {
        HStack(spacing: 8) {
            ScrollView(.horizontal) {
                HStack(spacing: 4) {
                    ForEach(browser.spaces) { sp in
                        let on = sp.index == browser.space
                        Button {
                            withAnimation(.spring(duration: 0.35)) { browser.switchSpace(sp.index) }
                            focused = browser.active
                        } label: {
                            HStack(spacing: 7) {
                                if sp.isPrivate {
                                    Image(systemName: "eye.slash.fill").font(.system(size: 12, weight: .semibold))
                                } else {
                                    Circle().fill(sp.color).frame(width: 8, height: 8)
                                }
                                Text(sp.isPrivate ? "Private" : sp.name).font(.system(size: 15, weight: .semibold))
                            }
                            .foregroundStyle(on ? .white : .white.opacity(0.55))
                            .padding(.horizontal, 14).frame(height: 36)
                            .modifier(SpaceChip(on: on))
                        }
                        .buttonStyle(.plain)
                    }
                }
                .padding(.horizontal, 16)
            }
            .scrollIndicators(.hidden)
            .edgeFade()
            Menu {
                Button("New Space", systemImage: "plus") { naming = true }
                Button("Private Space", systemImage: "eye.slash") { withAnimation(.spring(duration: 0.35)) { browser.privateSpace() } }
            } label: {
                Image(systemName: "plus").font(.system(size: 15, weight: .semibold)).foregroundStyle(.white)
                    .frame(width: 36, height: 36)
                    .glass(Circle())
            }
            .accessibilityLabel("New Space")
            .padding(.trailing, 16)
        }
        .padding(.top, 6)
    }

    /// Favorites as glass circles, then the pinned tabs as chips: what stays, in one row.
    private var keptRow: some View {
        ScrollView(.horizontal) {
            HStack(spacing: 8) {
                ForEach(browser.tiles) { tab in
                    Button { open(tab.key) } label: {
                        SiteIcon(tab: tab, size: 22)
                            .frame(width: 44, height: 44)
                            .glass(Circle())
                            .overlay { if tab.key == browser.active { Circle().strokeBorder(Color.tarn, lineWidth: 2) } }
                    }
                    .buttonStyle(PressStyle())
                    .contextMenu { TabMenu(tab: tab) }
                    .reorderable(tab, onto: .tile)
                }
                if !browser.tiles.isEmpty && !browser.pinned.isEmpty {
                    Capsule().fill(.white.opacity(0.18)).frame(width: 1, height: 22).padding(.horizontal, 4)
                }
                ForEach(browser.pinned) { tab in
                    Button { open(tab.key) } label: {
                        HStack(spacing: 8) {
                            SiteIcon(tab: tab, size: 18)
                            Text(tab.title).font(.system(size: 14, weight: .medium)).lineLimit(1).frame(maxWidth: 120, alignment: .leading).fixedSize()
                        }
                        .foregroundStyle(.white)
                        .padding(.leading, 13).padding(.trailing, 16).frame(height: 44)
                        .glass(Capsule())
                        .overlay { if tab.key == browser.active { Capsule().strokeBorder(Color.tarn, lineWidth: 2) } }
                    }
                    .buttonStyle(PressStyle())
                    .contextMenu { TabMenu(tab: tab) }
                    .reorderable(tab, onto: .pinned)
                }
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 2)
        }
        .scrollIndicators(.hidden)
        .edgeFade()
    }

    // MARK: Cards

    private var cards: some View {
        GeometryReader { g in
            let width = g.size.width * 0.76
            ScrollViewReader { proxy in
                ScrollView(.horizontal) {
                    LazyHStack(spacing: 12) {
                        ForEach(browser.tabs) { tab in
                            SwitcherCard(tab: tab, active: tab.key == browser.active, size: CGSize(width: width, height: g.size.height),
                                         hidden: hero?.key == tab.key, frames: frames, behind: isBehind(tab.key)) {
                                open(tab.key)
                            } onClose: {
                                withAnimation(.spring(duration: 0.35)) { browser.close(tab.key) }
                            }
                            .id(tab.key)
                            .reorderable(tab, onto: .tab)
                            .visualEffect { content, proxy in
                                content.deck(proxy.frame(in: .scrollView(axis: .horizontal)), viewport: g.size.width, width: width, spacing: 12)
                            }
                        }
                    }
                    .scrollTargetLayout()
                    .padding(.horizontal, (g.size.width - width) / 2)
                }
                .scrollTargetBehavior(.viewAligned)
                .scrollPosition(id: $focused, anchor: .center)
                .scrollIndicators(.hidden)
                .overlay {
                    if browser.tabs.isEmpty {
                        VStack(spacing: 12) {
                            Image(systemName: browser.isPrivate ? "eye.slash" : "square.on.square")
                                .font(.system(size: 28, weight: .medium))
                                .frame(width: 64, height: 64)
                                .background(.white.opacity(0.08), in: RoundedRectangle(cornerRadius: 18, style: .continuous))
                            Text(browser.isPrivate ? "Nothing here is kept" : "No open tabs").font(.system(size: 20, weight: .semibold))
                            Text("Tap + to search or open a site.").font(.system(size: 15)).foregroundStyle(.white.opacity(0.6))
                        }
                        .foregroundStyle(.white)
                    }
                }
                .animation(.spring(duration: 0.35), value: browser.tabs.map(\.key))
                // A reorder moves cards under the scroll position; centre the focused one again.
                .onChange(of: browser.tabs.map(\.key)) {
                    guard let key = focused ?? browser.active, browser.tabs.contains(where: { $0.key == key }) else { return }
                    withAnimation(.spring(duration: 0.35)) { proxy.scrollTo(key, anchor: .center) }
                }
            }
        }
    }

    private var bottomBar: some View {
        HStack {
            Menu {
                Button("Reopen Closed Tab", systemImage: "arrow.uturn.backward") { browser.reopen() }.disabled(!browser.canReopen)
                Button("Close All Tabs", systemImage: "xmark", role: .destructive) { confirmClose = true }.disabled(browser.tabs.isEmpty)
            } label: {
                FloatingIcon(symbol: "ellipsis")
            }
            .tint(.white)
            .accessibilityLabel("More")
            Spacer()
            Button {
                browser.searchEditsCurrent = false
                fadeOut { browser.showSearch = true }
            } label: {
                FloatingIcon(symbol: "plus", width: 112)
            }
            .buttonStyle(PressStyle())
            .accessibilityLabel("New tab")
            Spacer()
            Button {
                fadeOut { browser.showSettings = true }
            } label: {
                FloatingIcon(symbol: "gearshape")
            }
            .buttonStyle(PressStyle())
            .accessibilityLabel("Settings")
        }
        .padding(.horizontal, Metric.margin).padding(.bottom, 6)
    }

    private func isBehind(_ key: TabKey) -> Bool {
        let keys = browser.tabs.map(\.key)
        guard let front = keys.firstIndex(of: focused ?? browser.active ?? key), let i = keys.firstIndex(of: key) else { return false }
        return i < front
    }

    // MARK: Hero

    private func present() async {
        focused = browser.active
        guard !reduceMotion, let key = browser.active, browser.tabs.contains(where: { $0.key == key }) else {
            withAnimation(.easeOut(duration: 0.25)) { shown = true }
            return
        }
        hero = Hero(key: key, rect: screen, radius: 0)
        // Wait for the deck to lay out and centre the card.
        for _ in 0..<10 where frames.rects[key] == nil {
            try? await Task.sleep(for: .milliseconds(16))
        }
        try? await Task.sleep(for: .milliseconds(16))
        guard let target = frames.rects[key] else {
            hero = nil
            withAnimation(.easeOut(duration: 0.25)) { shown = true }
            return
        }
        withAnimation(Motion.hero) {
            hero?.rect = target
            hero?.radius = Metric.largeRadius
            shown = true
        } completion: {
            hero = nil
        }
    }

    private func open(_ key: TabKey) {
        browser.select(key)
        guard !reduceMotion, let from = frames.rects[key] else {
            fadeOut()
            return
        }
        hero = Hero(key: key, rect: from, radius: Metric.largeRadius)
        withAnimation(Motion.hero) {
            hero?.rect = screen
            hero?.radius = 0
            shown = false
        } completion: {
            browser.showTabs = false
        }
    }

    private func fadeOut(then: (() -> Void)? = nil) {
        withAnimation(Motion.dismiss) { shown = false } completion: {
            browser.showTabs = false
            then?()
        }
    }

    private func heroView(_ hero: Hero) -> some View {
        Group {
            if let image = browser.snapshots[hero.key] {
                Image(uiImage: image).resizable().scaledToFill()
            } else {
                Color(.systemBackground)
            }
        }
        .frame(width: hero.rect.width, height: hero.rect.height, alignment: .top)
        .clipShape(RoundedRectangle(cornerRadius: hero.radius, style: .continuous))
        .shadow(color: .black.opacity(0.3), radius: 20, y: 10)
        .position(x: hero.rect.midX, y: hero.rect.midY)
        .allowsHitTesting(false)
    }
}

private struct Hero {
    var key: TabKey
    var rect: CGRect
    var radius: CGFloat
}

/// Where each card's picture sits, written as they lay out and read only when a hero starts, so
/// scrolling does not redraw the switcher.
final class CardFrames {
    static let space = "switcher"
    var rects: [TabKey: CGRect] = [:]
}

extension VisualEffect {
    /// Cards left of the centred one slide under it into a deck, smaller and darker the further
    /// back; cards to the right wait at their place.
    func deck(_ frame: CGRect, viewport: CGFloat, width: CGFloat, spacing: CGFloat) -> some VisualEffect {
        let stride = width + spacing
        let d = (frame.midX - viewport / 2) / stride
        let t = max(min(d, 0), -3)
        let scale = d < 0 ? 1 + t * 0.06 : 1 - min(d, 1) * 0.04
        let offset = d < 0 ? -width / 2 + scale * width / 2 + t * 16 - d * stride : 0
        return self
            .scaleEffect(scale)
            .offset(x: offset)
            .brightness(d < 0 ? t * 0.12 : 0)
            .opacity(d < -3.4 ? 0 : 1)
    }
}

extension TabKey {
    /// A tab as a drag carries it inside the app.
    var dragText: String { "tarn-tab:\(id):\(isPrivate)" }

    init?(dragText: String) {
        let parts = dragText.split(separator: ":")
        guard parts.count == 3, parts[0] == "tarn-tab", let id = Int64(parts[1]) else { return nil }
        self.init(id: id, isPrivate: parts[2] == "true")
    }
}

extension View {
    /// Long-press and drag a tab onto another to put it there: reorders within Favorites, Pinned
    /// or the tabs, and moves it between them.
    func reorderable(_ tab: TabItem, onto zone: TabKind) -> some View {
        modifier(Reorderable(tab: tab, zone: zone))
    }
}

private struct Reorderable: ViewModifier {
    @Environment(Browser.self) private var browser
    let tab: TabItem
    let zone: TabKind
    @State private var targeted = false

    func body(content: Content) -> some View {
        content
            .draggable(tab.key.dragText) { preview(browser.icon(for: tab.host)) }
            .dropDestination(for: String.self) { items, _ in
                guard let key = items.first.flatMap(TabKey.init(dragText:)), key != tab.key else { return false }
                withAnimation(.spring(duration: 0.35)) { browser.move(key, to: zone, before: tab.key) }
                return true
            } isTargeted: { targeted = $0 }
            .scaleEffect(targeted ? 1.06 : 1)
            .animation(.spring(duration: 0.25), value: targeted)
    }

    /// Drawn outside the view tree, so it takes the icon itself, not the environment.
    private func preview(_ icon: UIImage?) -> some View {
        Group {
            if let icon {
                Image(uiImage: icon).resizable().scaledToFit().clipShape(RoundedRectangle(cornerRadius: 6, style: .continuous))
            } else {
                Image(systemName: "globe").font(.system(size: 22)).foregroundStyle(.white)
            }
        }
        .frame(width: 28, height: 28)
        .padding(12)
        .background(.ultraThinMaterial, in: Circle())
    }
}

private struct SpaceChip: ViewModifier {
    let on: Bool

    func body(content: Content) -> some View {
        if on {
            content.glass(Capsule())
        } else {
            content
        }
    }
}

/// One tab as a big card: its icon and title above its last picture. Swipe it up to close it.
struct SwitcherCard: View {
    @Environment(Browser.self) private var browser
    let tab: TabItem
    let active: Bool
    let size: CGSize
    var hidden = false
    var frames: CardFrames?
    var behind = false
    let onOpen: () -> Void
    let onClose: () -> Void
    @State private var lift: CGFloat = 0

    private var pictureHeight: CGFloat { max(120, size.height - 40) }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 8) {
                SiteIcon(tab: tab, size: 16)
                Text(tab.title.isEmpty ? tab.site : tab.title)
                    .font(.system(size: 13, weight: .semibold)).foregroundStyle(.white.opacity(0.9)).lineLimit(1)
                Spacer(minLength: 4)
                Button(action: onClose) {
                    Image(systemName: "xmark").font(.system(size: 10, weight: .bold)).foregroundStyle(.white.opacity(0.75))
                        .frame(width: 24, height: 24)
                        .background(.white.opacity(0.12), in: Circle())
                        .contentShape(Circle().inset(by: -8))
                }
                .buttonStyle(.plain)
                .accessibilityHidden(true)
            }
            .frame(height: 32)
            .padding(.horizontal, 6)
            // Cards under the deck drop their title row, so only the front one's shows.
            .opacity(behind ? 0 : 1)
            .animation(.easeOut(duration: 0.2), value: behind)
            picture
                .frame(width: size.width, height: pictureHeight)
                .clipShape(RoundedRectangle(cornerRadius: Metric.largeRadius, style: .continuous))
                .overlay(RoundedRectangle(cornerRadius: Metric.largeRadius, style: .continuous).strokeBorder(.white.opacity(active ? 0.4 : 0.1), lineWidth: active ? 1.5 : 1))
                .shadow(color: .black.opacity(0.45), radius: 24, x: -6, y: 10)
                .opacity(hidden ? 0 : 1)
                .onGeometryChange(for: CGRect.self) { $0.frame(in: .named(CardFrames.space)) } action: { frames?.rects[tab.key] = $0 }
        }
        .frame(width: size.width)
        .offset(y: min(0, lift))
        .opacity(1 - Double(min(-min(0, lift) / 400, 0.8)))
        .onTapGesture(perform: onOpen)
        .simultaneousGesture(
            DragGesture(minimumDistance: 18)
                .onChanged { v in
                    if v.translation.height < 0, abs(v.translation.height) > abs(v.translation.width) { lift = v.translation.height }
                }
                .onEnded { v in
                    if lift < -140 || v.predictedEndTranslation.height < -400 {
                        withAnimation(.spring(duration: 0.3)) { lift = -900 }
                        onClose()
                    } else {
                        withAnimation(.spring(duration: 0.35, bounce: 0.25)) { lift = 0 }
                    }
                }
        )
        .contextMenu { TabMenu(tab: tab) }
        .accessibilityElement(children: .combine)
        .accessibilityLabel(tab.title)
        .accessibilityAction(named: "Close") { onClose() }
    }

    /// The page's last picture; a page asleep since launch has none, so it shows as a quiet
    /// card naming the site instead of an empty frame.
    @ViewBuilder private var picture: some View {
        if let image = browser.snapshots[tab.key] {
            Image(uiImage: image).resizable().scaledToFill().frame(width: size.width, height: pictureHeight, alignment: .top).clipped()
        } else {
            ZStack {
                Color(white: 0.16)
                VStack(spacing: 16) {
                    SiteIcon(tab: tab, size: 34)
                        .frame(width: 68, height: 68)
                        .background(.white.opacity(0.08), in: RoundedRectangle(cornerRadius: 18, style: .continuous))
                    VStack(spacing: 4) {
                        Text(tab.title.isEmpty ? tab.site : tab.title)
                            .font(.system(size: 17, weight: .semibold)).foregroundStyle(.white)
                            .multilineTextAlignment(.center).lineLimit(2)
                        Text(tab.site).font(.system(size: 14)).foregroundStyle(.white.opacity(0.5)).lineLimit(1)
                    }
                }
                .padding(28)
            }
        }
    }
}
