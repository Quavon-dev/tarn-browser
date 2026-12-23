// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import SwiftUI

/// A site's settings, grown from the panel's Site Settings row: how much Shield does here, and
/// how the page shows. Rows carry colourful badges, as in Settings.
struct PageSheet: View {
    @Environment(Browser.self) private var browser
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 22) {
                    titleBar
                    if let page = browser.activePage, let tab = browser.activeTab {
                        header(tab)
                        ShieldControls(page: page, stopped: browser.site(for: tab.key, url: tab.url).stopped)
                        display(page)
                    } else {
                        ContentUnavailableView("No page", systemImage: "globe")
                    }
                    RowGroup {
                        NavigationLink { HistoryScreen() } label: {
                            ActionRow(title: "History", symbol: "clock.fill", tint: .indigo)
                        }
                        .buttonStyle(.plain)
                    }
                }
                .padding(.horizontal, Metric.margin)
                .padding(.top, 14)
                .padding(.bottom, 28)
            }
            .toolbar(.hidden, for: .navigationBar)
        }
        .presentationDetents([.medium, .large])
        .presentationDragIndicator(.visible)
        .presentationBackground(.regularMaterial)
        .presentationCornerRadius(Metric.surfaceRadius)
    }

    private var titleBar: some View {
        ZStack {
            Text("Site Settings").font(.system(size: 17, weight: .semibold))
            HStack {
                Spacer()
                DoneButton { dismiss() }
            }
        }
        .frame(height: 36)
    }

    private func header(_ tab: TabItem) -> some View {
        let secure = tab.url.hasPrefix("https://")
        return HStack(spacing: 12) {
            SiteIcon(tab: tab, size: 26)
                .frame(width: 44, height: 44)
                .background(Color.controlFill, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
            VStack(alignment: .leading, spacing: 3) {
                Text(tab.site.isEmpty ? tab.title : tab.site).font(.system(size: 18, weight: .semibold)).lineLimit(1)
                HStack(spacing: 4) {
                    Image(systemName: secure ? "lock.fill" : "exclamationmark.triangle.fill").font(.system(size: 10, weight: .semibold))
                    Text(secure ? "Secure connection" : "Not secure")
                }
                .font(.system(size: 13))
                .foregroundStyle(secure ? AnyShapeStyle(.secondary) : AnyShapeStyle(Color.red))
            }
            Spacer(minLength: 8)
        }
    }

    private func display(_ page: Page) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            SectionTitle("Display")
            RowGroup {
                HStack(spacing: 8) {
                    IconBadge(symbol: "textformat.size", tint: .blue)
                    Text("Page Zoom").font(.system(size: 16, weight: .medium)).padding(.leading, 4)
                    Spacer()
                    stepButton("minus", label: "Zoom Out", enabled: page.zoom > 0.51) { page.setZoom(page.zoom - 0.1) }
                    Text("\(Int((page.zoom * 100).rounded()))%")
                        .font(.system(size: 15, weight: .semibold)).monospacedDigit()
                        .frame(width: 52)
                        .contentTransition(.numericText())
                        .animation(.snappy, value: page.zoom)
                    stepButton("plus", label: "Zoom In", enabled: page.zoom < 2.99) { page.setZoom(page.zoom + 0.1) }
                }
                .padding(.leading, 12).padding(.trailing, 10)
                .frame(height: Metric.row)
                RowDivider(inset: 53)
                ToggleRow(title: "Desktop Site", symbol: "desktopcomputer", tint: .purple, isOn: Binding(get: { page.desktopSite }, set: { page.setDesktopSite($0) }))
            }
        }
    }

    private func stepButton(_ symbol: String, label: String, enabled: Bool, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: symbol).font(.system(size: 13, weight: .bold))
                .frame(width: 34, height: 34)
                .background(Color.controlFill, in: Circle())
                .contentShape(Circle())
        }
        .buttonStyle(PressStyle())
        .disabled(!enabled)
        .opacity(enabled ? 1 : 0.35)
        .accessibilityLabel(label)
    }
}

/// The site's Shield: the level as three choices (the profile's unless set here), whether the
/// filter lists run, and what that means.
struct ShieldControls: View {
    @Environment(Browser.self) private var browser
    let page: Page
    var stopped: String?

    var body: some View {
        let site = page.site
        VStack(alignment: .leading, spacing: 8) {
            SectionTitle("Shield") {
                if let stopped {
                    Text("\(stopped) stopped")
                        .font(.system(size: 12, weight: .semibold)).monospacedDigit()
                        .foregroundStyle(Color.tarn)
                        .accessibilityLabel("\(stopped) stopped on this site")
                }
            }
            HStack(spacing: 8) {
                ForEach(ShieldLevel.allCases) { level in
                    let on = site.level == level
                    Button {
                        browser.setSiteLevel(level == site.profileLevel ? nil : level)
                    } label: {
                        VStack(spacing: 8) {
                            IconBadge(symbol: level.symbol, tint: on ? level.tint : .gray, size: 32)
                            Text(level.title).font(.system(size: 13, weight: .semibold))
                        }
                        .foregroundStyle(.primary)
                        .frame(maxWidth: .infinity).frame(height: 78)
                        .background(Color.controlFill, in: RoundedRectangle(cornerRadius: Metric.radius, style: .continuous))
                        .overlay(RoundedRectangle(cornerRadius: Metric.radius, style: .continuous).strokeBorder(on ? level.tint : .clear, lineWidth: 2))
                        .animation(.spring(duration: 0.3, bounce: 0.25), value: on)
                        .contentShape(RoundedRectangle(cornerRadius: Metric.radius, style: .continuous))
                    }
                    .buttonStyle(PressStyle())
                    .sensoryFeedback(.selection, trigger: on)
                    .accessibilityAddTraits(on ? .isSelected : [])
                }
            }
            Text(caption(site))
                .font(.system(size: 13)).foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.horizontal, 4).padding(.bottom, 4)
            RowGroup {
                ToggleRow(
                    title: "Block Ads and Trackers",
                    detail: site.filtered ? "On for this site" : "Paused for this site. Malware protection stays on.",
                    symbol: "hand.raised.fill", tint: .red,
                    isOn: Binding(get: { site.filtered }, set: { browser.setPaused(!$0) })
                )
            }
            if let blocked = site.blocked {
                Label("Listed as \(blocked.lowercased()). Tarn warns before loading it.", systemImage: "exclamationmark.octagon.fill")
                    .font(.system(size: 13, weight: .medium)).foregroundStyle(.red)
                    .padding(.horizontal, 4)
            }
        }
    }

    private func caption(_ site: SiteInfo) -> String {
        let source = site.override == nil ? "Your default." : "Set for this site; pick \(site.profileLevel.title) to follow your default again."
        return "\(site.level.summary) \(source)"
    }
}

/// Search or an address: the typed place first, then open tabs and history as you type.
/// It rises over the page with the keyboard while the page blurs behind it, instead of covering it.
struct SearchScreen: View {
    @Environment(Browser.self) private var browser
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var shown = false
    @State private var text = ""
    @State private var results: [Suggestion] = []
    @FocusState private var focused: Bool

    var body: some View {
        ZStack {
            backdrop.opacity(shown ? 1 : 0)
            content
                .offset(y: shown || reduceMotion ? 0 : 90)
                .opacity(shown ? 1 : 0)
        }
        // An overlay now, not a cover: keep VoiceOver (and taps by label) off the page beneath.
        .accessibilityAddTraits(.isModal)
        .onAppear {
            if browser.searchEditsCurrent, let url = browser.activeTab?.url { text = url }
            withAnimation(Motion.present) { shown = true }
            focused = true
        }
        .onChange(of: text) { _, q in
            withAnimation(.snappy(duration: 0.2)) { results = browser.suggestions(q) }
        }
    }

    @ViewBuilder private var backdrop: some View {
        if browser.activeTab == nil {
            Backdrop(isPrivate: browser.isPrivate)
                .onTapGesture { close() }
        } else {
            ZStack {
                Rectangle().fill(.ultraThinMaterial)
                Color.black.opacity(0.12)
            }
            .ignoresSafeArea()
            .onTapGesture { close() }
        }
    }

    private func close() {
        focused = false
        withAnimation(Motion.dismiss) { shown = false }
        Task { @MainActor in
            try? await Task.sleep(for: .milliseconds(280))
            browser.showSearch = false
        }
    }

    private var content: some View {
        VStack(spacing: 0) {
            GeometryReader { g in
                ScrollView {
                    VStack(alignment: .leading, spacing: 20) {
                        Spacer(minLength: 0)
                        if text.isEmpty && !browser.tiles.isEmpty {
                            VStack(alignment: .leading, spacing: 10) {
                                SectionTitle("Favorites")
                                FavoritesGrid(columns: 4)
                            }
                        }
                        if !results.isEmpty {
                            // The best match sits nearest the field.
                            RowGroup {
                                ForEach(Array(results.reversed().enumerated()), id: \.element.id) { i, s in
                                    if i > 0 { RowDivider(inset: 58) }
                                    Button { pick(s) } label: { suggestionRow(s) }
                                        .buttonStyle(.plain)
                                }
                            }
                        }
                    }
                    .padding(.horizontal, 16).padding(.vertical, 12)
                    .frame(minHeight: g.size.height, alignment: .bottom)
                }
                .defaultScrollAnchor(.bottom)
                .scrollDismissesKeyboard(.interactively)
            }
            field
        }
    }

    private var field: some View {
        HStack(spacing: 12) {
            HStack(spacing: 8) {
                Image(systemName: "magnifyingglass").font(.system(size: 16, weight: .medium)).foregroundStyle(.secondary)
                TextField("Search or enter address", text: $text)
                    .font(.system(size: 17))
                    .focused($focused)
                    .keyboardType(.webSearch)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .submitLabel(.go)
                    .onSubmit { go() }
                if !text.isEmpty {
                    Button { text = "" } label: { Image(systemName: "xmark.circle.fill").foregroundStyle(.tertiary) }
                        .buttonStyle(.plain)
                        .accessibilityLabel("Clear")
                }
            }
            .padding(.horizontal, 16).frame(height: Metric.control)
            .background(.regularMaterial, in: Capsule())
            .overlay(Capsule().strokeBorder(Color.primary.opacity(0.08), lineWidth: 0.5))
            .shadow(color: .black.opacity(0.12), radius: 12, y: 4)
            Button("Cancel") { close() }.font(.system(size: 16, weight: .medium))
        }
        .padding(.horizontal, 16).padding(.top, 8).padding(.bottom, 10)
    }

    private func suggestionRow(_ s: Suggestion) -> some View {
        HStack(spacing: 12) {
            Image(systemName: s.kind == .go ? (s.url.contains("search") ? "magnifyingglass" : "arrow.up.right") : s.kind == .tab ? "square.on.square" : "clock")
                .font(.system(size: 14, weight: .semibold))
                .foregroundStyle(s.kind == .go ? Color.tarn : .secondary)
                .frame(width: 32, height: 32)
                .background(s.kind == .go ? Color.selectedFill : Color.controlFill, in: RoundedRectangle(cornerRadius: 9, style: .continuous))
            VStack(alignment: .leading, spacing: 2) {
                Text(s.title.isEmpty ? s.url : s.title).font(.system(size: 16, weight: s.kind == .go ? .semibold : .regular)).lineLimit(1)
                if s.kind != .go {
                    Text(s.url).font(.system(size: 13)).foregroundStyle(.secondary).lineLimit(1)
                }
            }
            Spacer(minLength: 8)
            if s.kind == .tab {
                Text("Switch").font(.system(size: 12, weight: .semibold)).foregroundStyle(Color.tarn)
                    .padding(.horizontal, 10).frame(height: 24)
                    .background(Color.selectedFill, in: Capsule())
            }
        }
        .padding(.horizontal, 13).frame(minHeight: 56)
        .contentShape(Rectangle())
    }

    private func pick(_ s: Suggestion) {
        switch s.kind {
        case .tab:
            if let key = s.tab { browser.select(key) }
            close()
        case .visit:
            browser.open(s.url, inNewTab: !browser.searchEditsCurrent)
        case .go:
            go()
        }
    }

    private func go() {
        let q = text.trimmingCharacters(in: .whitespaces)
        guard !q.isEmpty else { return }
        browser.open(q, inNewTab: !browser.searchEditsCurrent)
    }
}

struct HistoryScreen: View {
    @Environment(Browser.self) private var browser
    @State private var query = ""
    @State private var rows: [HistoryRow] = []
    @State private var confirm = false

    var body: some View {
        List(rows) { r in
            Button {
                browser.showPage = false
                browser.open(r.url, inNewTab: true)
            } label: {
                VStack(alignment: .leading, spacing: 2) {
                    Text(r.title.isEmpty ? r.url : r.title).lineLimit(1)
                    Text(r.url).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                }
            }
            .buttonStyle(.plain)
        }
        .overlay { if rows.isEmpty { ContentUnavailableView("No history", systemImage: "clock") } }
        .searchable(text: $query)
        .navigationTitle("History")
        .toolbar {
            Button("Clear", role: .destructive) { confirm = true }.disabled(rows.isEmpty)
        }
        .confirmationDialog("Clear all history of this profile?", isPresented: $confirm, titleVisibility: .visible) {
            Button("Clear History", role: .destructive) {
                browser.clearHistory()
                rows = []
            }
        }
        .onAppear { rows = browser.history("") }
        .onChange(of: query) { _, q in rows = browser.history(q) }
    }
}
