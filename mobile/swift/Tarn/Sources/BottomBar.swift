// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import SwiftUI

extension View {
    /// A floating control's surface: frosted, not Liquid Glass, so it sits quietly on the page as
    /// Arc's controls do instead of refracting it.
    func glass<S: Shape>(_ shape: S, tint: Color? = nil) -> some View {
        self
            .background((tint ?? .primary).opacity(tint == nil ? 0.05 : 0.18), in: shape)
            .background(.thinMaterial, in: shape)
            .overlay(shape.stroke(Color.primary.opacity(0.08), lineWidth: 0.5))
    }
}

/// No bar: the page fades into a soft blur at the bottom and three controls float on it. A
/// swipe up (or ⌃) grows them into the page's panel; a swipe sideways moves between tabs.
struct BottomChrome: View {
    @Environment(Browser.self) private var browser
    @Namespace private var morph
    @Environment(\.colorScheme) private var envScheme
    private var scheme: UIUserInterfaceStyle { envScheme == .dark ? .dark : .light }
    @GestureState private var drag: CGSize = .zero

    var body: some View {
        let collapsed = browser.barCollapsed && browser.activePage != nil && !browser.panel
        ZStack(alignment: .bottom) {
            fade(collapsed: collapsed)
            if browser.panel {
                PagePanel(morph: morph, tint: pageTint)
                    .transition(.move(edge: .bottom).combined(with: .opacity))
            } else {
                VStack(spacing: 8) {
                    if let tab = browser.activeTab { hostPill(tab, compact: collapsed) }
                    if !collapsed {
                        controls.transition(.offset(y: 60).combined(with: .opacity))
                    }
                }
                .padding(.bottom, collapsed ? 2 : 4)
                .offset(x: drag.width * 0.12)
                .contentShape(Rectangle())
                .gesture(swipes)
            }
        }
        .environment(\.colorScheme, chromeScheme)
        .animation(browser.panel ? Motion.present : Motion.dismiss, value: browser.panel)
        .animation(.spring(duration: 0.3, bounce: 0.1), value: collapsed)
        .sensoryFeedback(.selection, trigger: browser.active)
    }

    /// The page blurs into the bottom edge and takes on the page's own colour, as Arc's does, so
    /// the controls need no bar.
    private func fade(collapsed: Bool) -> some View {
        ZStack(alignment: .top) {
            Rectangle().fill(.ultraThinMaterial)
            LinearGradient(colors: [pageTint.opacity(0.35), pageTint.opacity(0.75)], startPoint: .top, endPoint: .bottom)
                .animation(.easeInOut(duration: 0.4), value: pageTint)
            if let page = browser.activePage, page.loading {
                LoadingGlow(progress: page.progress)
            }
        }
        .mask(LinearGradient(stops: [.init(color: .clear, location: 0), .init(color: .black.opacity(0.85), location: 0.4), .init(color: .black, location: 1)], startPoint: .top, endPoint: .bottom))
        // Runs on past the safe area to the screen's edge.
        .frame(height: browser.panel ? 0 : (collapsed ? 70 : 150) + 60)
        .padding(.bottom, browser.panel ? 0 : -60)
        .allowsHitTesting(false)
    }

    /// The page's colour softened toward the system background, so text on it keeps its contrast.
    /// The page's own colour, and whether it is light: the chrome takes the page's scheme, so a
    /// white page gets light controls even in dark mode, and text keeps its contrast.
    private var pageColor: (color: Color, light: Bool)? {
        guard let tint = browser.activePage?.tint else { return nil }
        var r: CGFloat = 0, g: CGFloat = 0, b: CGFloat = 0, a: CGFloat = 0
        tint.resolvedColor(with: UITraitCollection(userInterfaceStyle: scheme)).getRed(&r, green: &g, blue: &b, alpha: &a)
        guard a > 0.5 else { return nil }
        return (Color(red: r, green: g, blue: b), 0.2126 * r + 0.7152 * g + 0.0722 * b > 0.5)
    }

    private var pageTint: Color { pageColor?.color ?? Color(.systemBackground) }

    private var chromeScheme: ColorScheme {
        guard let page = pageColor, browser.activeTab != nil else { return envScheme }
        return page.light ? .light : .dark
    }

    private var controls: some View {
        HStack(alignment: .center) {
            TabStackButton()
            Spacer()
            Button {
                browser.searchEditsCurrent = false
                browser.showSearch = true
            } label: {
                ChromeIcon(symbol: "plus", width: 96)
                    .matchedGeometryEffect(id: "field", in: morph)
            }
            .buttonStyle(PressStyle())
            .accessibilityLabel("New tab")
            Spacer()
            Button { openPanel() } label: { ChromeIcon(symbol: "chevron.up", width: 40) }
                .buttonStyle(PressStyle())
                .disabled(browser.activeTab == nil)
                .opacity(browser.activeTab == nil ? 0 : 1)
                .accessibilityLabel("Page actions")
        }
        .padding(.horizontal, Metric.margin)
    }

    private func hostPill(_ tab: TabItem, compact: Bool) -> some View {
        Button {
            if compact { browser.barCollapsed = false } else { openPanel() }
        } label: {
            HStack(spacing: 5) {
                if browser.activePage?.site.level == .lockdown {
                    Image(systemName: "lock.shield.fill").foregroundStyle(.orange)
                } else if !tab.url.hasPrefix("https://") {
                    Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.red)
                }
                Text(tab.site.isEmpty ? tab.title : tab.site).lineLimit(1)
            }
            .font(.system(size: 12, weight: .medium))
            .foregroundStyle(.secondary)
            .padding(.horizontal, 10).frame(height: 22)
            .background(Color.primary.opacity(0.07), in: Capsule())
            .contentShape(Capsule())
        }
        .buttonStyle(PressStyle())
        .accessibilityLabel("Site, \(tab.site)")
    }

    private func openPanel() {
        guard browser.activeTab != nil else { return }
        browser.barCollapsed = false
        browser.panel = true
    }

    private var swipes: some Gesture {
        DragGesture(minimumDistance: 14)
            .updating($drag) { v, state, _ in state = v.translation }
            .onEnded { v in
                let t = v.translation
                if t.height < -36, abs(t.height) > abs(t.width) {
                    if browser.barCollapsed { browser.barCollapsed = false } else { openPanel() }
                } else if abs(t.width) > 60, abs(t.width) > abs(t.height) {
                    browser.step(t.width < 0 ? 1 : -1)
                }
            }
    }
}

/// The tabs, as a small tilted stack of their last pictures; a tap opens the switcher.
struct TabStackButton: View {
    @Environment(Browser.self) private var browser

    var body: some View {
        Button {
            browser.activePage?.snapshot()
            browser.showTabs = true
        } label: {
            ZStack {
                ForEach(Array(stack.enumerated().reversed()), id: \.offset) { i, tab in
                    card(tab)
                        .rotationEffect(.degrees(Double(i) * -9 - 4))
                        .offset(x: CGFloat(i) * -3, y: CGFloat(i) * 1)
                }
                if stack.isEmpty {
                    RoundedRectangle(cornerRadius: 6, style: .continuous)
                        .strokeBorder(.secondary, lineWidth: 1.5)
                        .frame(width: 26, height: 34)
                        .rotationEffect(.degrees(-6))
                }
            }
            .frame(width: Metric.control, height: Metric.control)
            .contentShape(Rectangle())
        }
        .buttonStyle(PressStyle(scale: 0.88))
        .accessibilityLabel("Tabs, \(browser.allTabs.count) open")
    }

    /// The shown tab on top, then the next two.
    private var stack: [TabItem] {
        let all = browser.allTabs
        guard let i = all.firstIndex(where: { $0.key == browser.active }) else { return Array(all.prefix(3)) }
        return Array((all[i...] + all[..<i]).prefix(3))
    }

    private func card(_ tab: TabItem) -> some View {
        Group {
            if let image = browser.snapshots[tab.key] {
                Image(uiImage: image).resizable().scaledToFill()
            } else {
                ZStack { Color(.secondarySystemBackground); SiteIcon(tab: tab, size: 14) }
            }
        }
        .frame(width: 28, height: 38, alignment: .top)
        .clipShape(RoundedRectangle(cornerRadius: 6, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 6, style: .continuous).strokeBorder(.white.opacity(0.7), lineWidth: 1))
        .shadow(color: .black.opacity(0.22), radius: 3, y: 2)
    }
}

/// While a page loads, a thin line along the top of the fade shows how far it got.
struct LoadingGlow: View {
    let progress: Double

    var body: some View {
        GeometryReader { g in
            Capsule().fill(Color.tarn)
                .frame(width: max(12, g.size.width * progress), height: 2)
                .animation(.easeOut(duration: 0.25), value: progress)
        }
        .frame(height: 2)
        .padding(.top, 66)
    }
}

/// The bar grown upward: the + pill becomes the address, with getting around beside it and the
/// page's actions under it. A swipe down or a tap outside folds it back.
struct PagePanel: View {
    @Environment(Browser.self) private var browser
    var morph: Namespace.ID
    /// The page's colour; the panel is a frosted wash of it, as Arc's is.
    var tint: Color
    @State private var dragY: CGFloat = 0

    var body: some View {
        VStack(spacing: 14) {
            Capsule().fill(.secondary.opacity(0.45)).frame(width: 36, height: 5).padding(.top, 8)
            if let page = browser.activePage, let tab = browser.activeTab {
                addressRow(page, tab)
                tiles(page, tab)
                rows
            }
        }
        .padding(.horizontal, 16)
        .padding(.bottom, 8)
        .frame(maxWidth: .infinity)
        // Grounded: it rests on the screen's bottom edge, full width, rounded only at the top.
        .background {
            let shape = UnevenRoundedRectangle(topLeadingRadius: 28, topTrailingRadius: 28, style: .continuous)
            ZStack {
                Rectangle().fill(.regularMaterial)
                LinearGradient(colors: [tint.opacity(0.25), tint.opacity(0.55)], startPoint: .top, endPoint: .bottom)
            }
            .clipShape(shape)
            .overlay(shape.stroke(Color.primary.opacity(0.06), lineWidth: 0.5))
            .shadow(color: .black.opacity(0.12), radius: 16, y: -2)
            .ignoresSafeArea(edges: .bottom)
        }
        .offset(y: max(0, dragY))
        .gesture(
            DragGesture()
                .onChanged { dragY = $0.translation.height }
                .onEnded { v in
                    if v.translation.height > 70 || v.predictedEndTranslation.height > 160 { close() }
                    withAnimation(.spring(duration: 0.3)) { dragY = 0 }
                }
        )
    }

    private func close() {
        browser.panel = false
    }

    private func addressRow(_ page: Page, _ tab: TabItem) -> some View {
        HStack(spacing: 2) {
            iconButton("chevron.left", label: "Back", enabled: page.canGoBack) { page.webView.goBack(); close() }
            iconButton("chevron.right", label: "Forward", enabled: page.canGoForward) { page.webView.goForward(); close() }
            Button {
                close()
                browser.searchEditsCurrent = true
                browser.showSearch = true
            } label: {
                Text(tab.title.isEmpty ? tab.site : tab.title)
                    .font(.system(size: 15, weight: .semibold))
                    .lineLimit(1)
                    .padding(.horizontal, 16)
                    .frame(maxWidth: .infinity).frame(height: 44)
                    .background(Color.controlFill, in: Capsule())
                    .matchedGeometryEffect(id: "field", in: morph)
            }
            .buttonStyle(.plain)
            .padding(.horizontal, 4)
            iconButton("link", label: "Copy Link", enabled: true) {
                UIPasteboard.general.string = tab.url
                browser.flash("Link copied")
            }
            iconButton(page.loading ? "xmark" : "arrow.clockwise", label: page.loading ? "Stop" : "Reload", enabled: true) {
                if page.loading { page.webView.stopLoading() } else { page.webView.reload() }
                close()
            }
        }
    }

    private func iconButton(_ symbol: String, label: String, enabled: Bool, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: symbol).font(.system(size: 17, weight: .semibold)).frame(width: 40, height: 44).contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(!enabled)
        .opacity(enabled ? 1 : 0.28)
        .accessibilityLabel(label)
    }

    private func tiles(_ page: Page, _ tab: TabItem) -> some View {
        HStack(alignment: .top, spacing: 12) {
            PanelTile(title: "Find on Page", symbol: "doc.text.magnifyingglass") {
                close()
                Task { @MainActor in
                    try? await Task.sleep(for: .milliseconds(300))
                    page.find()
                }
            }
            .accessibilityLabel("Find on Page")
            PanelTile(title: tab.kind == .pinned ? "Unpin" : "Pin", symbol: tab.kind == .pinned ? "pin.slash.fill" : "pin", on: tab.kind == .pinned) {
                browser.togglePin(tab.key)
            }
            PanelTile(title: "Favorite", symbol: tab.kind == .tile ? "star.fill" : "star", on: tab.kind == .tile) { browser.toggleFavorite(tab.key) }
            if let url = URL(string: tab.url) {
                ShareLink(item: url) { PanelTileLabel(title: "Share", symbol: "square.and.arrow.up", on: false) }
                    .buttonStyle(PressStyle())
            }
        }
    }

    private var rows: some View {
        RowGroup {
            Button {
                browser.showPage = true
            } label: {
                ActionRow(title: "Site Settings", symbol: browser.activePage?.site.level.symbol ?? "shield",
                          tint: browser.activePage?.site.filtered == false ? .gray : (browser.activePage?.site.level.tint ?? .tarn), value: shieldValue)
            }
            .buttonStyle(.plain)
            RowDivider(inset: 54)
            Button {
                close()
                browser.showSettings = true
            } label: {
                ActionRow(title: "Settings", symbol: "gearshape.fill", tint: .gray)
            }
            .buttonStyle(.plain)
        }
    }

    private var shieldValue: String? {
        guard let site = browser.activePage?.site else { return nil }
        return site.filtered ? site.level.title : "Paused"
    }
}

private struct PanelTile: View {
    let title: String
    let symbol: String
    var on = false
    let action: () -> Void

    var body: some View {
        Button(action: action) { PanelTileLabel(title: title, symbol: symbol, on: on) }
            .buttonStyle(PressStyle())
    }
}

private struct PanelTileLabel: View {
    let title: String
    let symbol: String
    let on: Bool

    var body: some View {
        VStack(spacing: 6) {
            Image(systemName: symbol)
                .font(.system(size: 20, weight: .regular))
                .contentTransition(.symbolEffect(.replace))
                .foregroundStyle(on ? Color.tarn : .primary)
                .frame(maxWidth: .infinity).frame(height: 64)
                .background(on ? Color.selectedFill : Color.controlFill, in: RoundedRectangle(cornerRadius: 16, style: .continuous))
            Text(title).font(.system(size: 11, weight: .medium)).foregroundStyle(.secondary).lineLimit(1).minimumScaleFactor(0.85)
        }
        .frame(maxWidth: .infinity)
        .contentShape(Rectangle())
    }
}

/// A control in the bottom chrome: a quiet tinted capsule or circle, lighter than glass so the
/// page's colour shows through.
struct ChromeIcon: View {
    let symbol: String
    var width: CGFloat = 40

    var body: some View {
        Image(systemName: symbol)
            .font(.system(size: 17, weight: .semibold))
            .foregroundStyle(.primary.opacity(0.85))
            .frame(width: width, height: 40)
            .background(.thinMaterial, in: Capsule())
            .background(Color.primary.opacity(0.06), in: Capsule())
            .overlay(Capsule().strokeBorder(Color.primary.opacity(0.06), lineWidth: 0.5))
            .contentShape(Capsule())
    }
}
