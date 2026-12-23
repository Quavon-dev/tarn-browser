// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import SwiftUI
import WebKit

extension Color {
    /// Tarn's teal, as on desktop.
    static let tarn = Color(red: 0.13, green: 0.52, blue: 0.49)
}

@main
struct TarnApp: App {
    @State private var browser = Browser()

    var body: some Scene {
        WindowGroup {
            Root()
                .environment(browser)
                .tint(.tarn)
                .onAppear { if browser.spaces.isEmpty { browser.start() } }
        }
    }
}

struct Root: View {
    @Environment(Browser.self) private var browser

    var body: some View {
        Group {
            if browser.spaces.isEmpty {
                Color(.systemBackground)
            } else if !browser.settings.onboarded {
                Onboarding()
                    .transition(.opacity.combined(with: .scale(scale: 1.04)))
            } else {
                BrowserScreen()
                    .transition(.opacity.combined(with: .scale(scale: 0.97)))
            }
        }
        .animation(.smooth(duration: 0.55), value: browser.settings.onboarded)
        .preferredColorScheme(scheme)
    }

    private var scheme: ColorScheme? {
        if !browser.settings.onboarded { return .dark }
        switch browser.settings.theme {
        case "light": return .light
        case "dark": return .dark
        default: return browser.isPrivate ? .dark : nil
        }
    }
}

/// The page edge to edge, the controls floating at the bottom, everything else grown from them.
struct BrowserScreen: View {
    @Environment(Browser.self) private var browser

    var body: some View {
        @Bindable var browser = browser
        ZStack(alignment: .bottom) {
            Group {
                if let page = browser.activePage {
                    PageHost(page: page, revision: browser.pageRevision)
                        .ignoresSafeArea(edges: .bottom)
                } else {
                    StartPage()
                }
            }
            if browser.panel {
                Color.black.opacity(0.18)
                    .ignoresSafeArea()
                    .onTapGesture { browser.panel = false }
                    .transition(.opacity)
            }
            BottomChrome().ignoresSafeArea(.keyboard)
            if browser.showSearch {
                SearchScreen().zIndex(5).transition(.opacity)
            }
            if browser.showTabs {
                TabSwitcher().zIndex(6).transition(.opacity)
            }
            if let toast = browser.toast {
                Text(toast)
                    .font(.subheadline.weight(.medium))
                    .padding(.horizontal, 16).padding(.vertical, 10)
                    .glass(Capsule())
                    .padding(.bottom, 120)
                    .transition(.move(edge: .bottom).combined(with: .opacity))
            }
        }
        .animation(.spring(duration: 0.35), value: browser.panel)
        .sheet(isPresented: $browser.showPage) { PageSheet() }
        .sheet(isPresented: $browser.showSettings) { SettingsScreen() }
        .animation(Motion.dismiss, value: browser.showSearch)
        .animation(Motion.dismiss, value: browser.showTabs)
    }
}

/// Hosts the shown tab's web view; a new one (another tab, a rebuild for Shield) replaces it.
/// The page scrolls under the floating controls, with room to read its last line above them.
struct PageHost: UIViewRepresentable {
    let page: Page
    let revision: Int

    func makeUIView(context: Context) -> UIView {
        let host = UIView()
        host.backgroundColor = .systemBackground
        return host
    }

    func updateUIView(_ host: UIView, context: Context) {
        let web = page.webView
        guard web.superview !== host else { return }
        host.subviews.forEach { $0.removeFromSuperview() }
        web.frame = host.bounds
        web.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        web.scrollView.contentInsetAdjustmentBehavior = .automatic
        web.scrollView.contentInset.bottom = 70
        web.scrollView.verticalScrollIndicatorInsets.bottom = 70
        host.addSubview(web)
    }
}

/// What sits behind the start page: the system's own background, near-black with a hint of
/// violet in the private space. No decoration.
struct Backdrop: View {
    var isPrivate = false

    var body: some View {
        (isPrivate ? Color(red: 0.08, green: 0.07, blue: 0.11) : Color(.systemBackground))
            .ignoresSafeArea()
    }
}

/// Behind the tab switcher and search: the shown page itself, blurred and dimmed, as Arc does,
/// so you never lose where you were.
struct PageBackdrop: View {
    @Environment(Browser.self) private var browser
    var dim = 0.5

    var body: some View {
        ZStack {
            Color.black
            if let key = browser.active, let image = browser.snapshots[key] {
                Image(uiImage: image).resizable().scaledToFill()
                    .blur(radius: 40, opaque: true)
                    .opacity(1 - dim)
            }
        }
        .ignoresSafeArea()
    }
}

/// The new tab page: a calm backdrop, where to, Favorites, and the way into search.
struct StartPage: View {
    @Environment(Browser.self) private var browser

    /// Nothing to scroll and no field of its own: the + below opens search, as in Arc. Only
    /// Favorites, the faint mark, or the private space's notice sit in the middle.
    var body: some View {
        ZStack {
            Backdrop(isPrivate: browser.isPrivate)
            VStack(spacing: 12) {
                if browser.isPrivate {
                    Image(systemName: "eye.slash.fill")
                        .font(.system(size: 26, weight: .semibold))
                        .foregroundStyle(.white)
                        .frame(width: 56, height: 56)
                        .background(Color.white.opacity(0.12), in: RoundedRectangle(cornerRadius: 16, style: .continuous))
                    Text("Private")
                        .font(.system(size: 22, weight: .semibold))
                        .foregroundStyle(.white)
                    Text("Nothing from this space is kept after you close it.")
                        .font(.system(size: 15)).foregroundStyle(.white.opacity(0.65)).multilineTextAlignment(.center)
                } else if !browser.tiles.isEmpty {
                    FavoritesGrid(columns: 4)
                } else {
                    TarnMark(size: 52).saturation(0).opacity(0.18)
                }
            }
            .padding(.horizontal, Metric.margin)
            .padding(.bottom, 80)
        }
    }
}

/// Favorites: icon tiles that show in every space of the profile.
struct FavoritesGrid: View {
    @Environment(Browser.self) private var browser
    var columns: Int

    var body: some View {
        LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 12), count: columns), spacing: 14) {
            ForEach(browser.tiles) { tab in
                Button {
                    browser.select(tab.key)
                    browser.showTabs = false
                } label: {
                    VStack(spacing: 6) {
                        SiteIcon(tab: tab, size: 28)
                            .frame(maxWidth: .infinity).frame(height: 60)
                            .background(Color.controlFill, in: RoundedRectangle(cornerRadius: Metric.radius, style: .continuous))
                            .overlay {
                                if tab.key == browser.active {
                                    RoundedRectangle(cornerRadius: Metric.radius, style: .continuous).strokeBorder(Color.tarn, lineWidth: 2)
                                }
                            }
                        Text(tab.site).font(.system(size: 12, weight: .medium)).foregroundStyle(.secondary).lineLimit(1)
                    }
                }
                .buttonStyle(PressStyle())
                .contextMenu { TabMenu(tab: tab) }
            }
        }
    }
}

/// A site's icon as the page declares it; until it has one, a quiet globe rather than a made-up
/// letter tile.
struct SiteIcon: View {
    @Environment(Browser.self) private var browser
    let tab: TabItem
    var size: CGFloat = 18

    var body: some View {
        if let image = browser.icon(for: tab.host) {
            Image(uiImage: image)
                .resizable().interpolation(.high).scaledToFit()
                .frame(width: size, height: size)
                .clipShape(RoundedRectangle(cornerRadius: size * 0.22, style: .continuous))
        } else {
            Image(systemName: "globe")
                .font(.system(size: size * 0.72, weight: .regular))
                .foregroundStyle(.secondary)
                .frame(width: size, height: size)
        }
    }
}

/// What a long press on a tab offers, everywhere a tab shows.
struct TabMenu: View {
    @Environment(Browser.self) private var browser
    let tab: TabItem

    var body: some View {
        Button(tab.kind == .pinned ? "Unpin" : "Pin", systemImage: tab.kind == .pinned ? "pin.slash" : "pin") { browser.togglePin(tab.key) }
        Button(tab.kind == .tile ? "Remove from Favorites" : "Add to Favorites", systemImage: tab.kind == .tile ? "star.slash" : "star") {
            browser.toggleFavorite(tab.key)
        }
        Button("Copy Link", systemImage: "link") { UIPasteboard.general.string = tab.url }
        Button("Duplicate", systemImage: "plus.square.on.square") { browser.openInNewTab(tab.url) }
        Divider()
        Button(tab.kind == .tab ? "Close Tab" : "Put to Sleep", systemImage: "xmark", role: .destructive) { browser.close(tab.key) }
    }
}
