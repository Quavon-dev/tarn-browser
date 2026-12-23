// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import Observation
import SwiftUI
import WebKit

struct TabKey: Hashable {
    var id: Int64
    var isPrivate: Bool

    init(id: Int64, isPrivate: Bool) {
        self.id = id
        self.isPrivate = isPrivate
    }

    init?(_ json: Any?) {
        guard let d = json as? [String: Any], let id = (d["id"] as? NSNumber)?.int64Value, let p = d["private"] as? Bool else { return nil }
        self.init(id: id, isPrivate: p)
    }

    var json: [String: Any] { ["id": id, "private": isPrivate] }
}

enum TabKind: String {
    case tile, pinned, tab
}

struct TabItem: Identifiable, Hashable {
    var key: TabKey
    var title: String
    var url: String
    var host: String
    var kind: TabKind
    var id: TabKey { key }

    init?(_ json: Any?) {
        guard let d = json as? [String: Any], let key = TabKey(json) else { return nil }
        self.key = key
        title = d["title"] as? String ?? ""
        url = d["url"] as? String ?? ""
        host = d["host"] as? String ?? ""
        kind = TabKind(rawValue: d["kind"] as? String ?? "") ?? .tab
    }

    /// The host without `www.`, as the bar and cards show it.
    var site: String { host.hasPrefix("www.") ? String(host.dropFirst(4)) : host }
}

struct SpaceItem: Identifiable, Hashable {
    var index: Int
    var name: String
    var hue: Double
    var isPrivate: Bool
    var id: Int { index }

    var color: Color { isPrivate ? .purple : Color(hue: hue / 360, saturation: 0.45, brightness: 0.75) }
}

enum ShieldLevel: String, CaseIterable, Identifiable {
    case standard, strict, lockdown
    var id: String { rawValue }

    var title: String {
        switch self {
        case .standard: "Standard"
        case .strict: "Strict"
        case .lockdown: "Lockdown"
        }
    }

    var summary: String {
        switch self {
        case .standard: "Blocks ads, trackers and malware sites."
        case .strict: "Also upgrades every page to HTTPS and trims referrers."
        case .lockdown: "Also turns JavaScript off and keeps no website data."
        }
    }

    var symbol: String {
        switch self {
        case .standard: "shield.lefthalf.filled"
        case .strict: "checkmark.shield.fill"
        case .lockdown: "lock.shield.fill"
        }
    }
}

struct Settings: Equatable {
    var engine = 0
    var engines: [String] = []
    var level = ShieldLevel.standard
    var keepHistory = true
    var suggestions = true
    var filterUpdates = true
    var theme = "system"
    var onboarded = true
    var collapseBar = true
}

/// What a page is built with and what its site sheet shows (`Browser::site` in the core).
struct SiteInfo: Equatable {
    var level = ShieldLevel.standard
    var javascript = true
    var filtered = true
    var lists: [String] = []
    var store = ""
    var host = ""
    var override: ShieldLevel?
    var profileLevel = ShieldLevel.standard
    var blocked: String?
    /// What Tarn stopped on the site so far, formatted ("1,280"); nil for nothing.
    var stopped: String?

    init() {}

    init?(_ json: Any?) {
        guard let d = json as? [String: Any] else { return nil }
        level = ShieldLevel(rawValue: d["level"] as? String ?? "") ?? .standard
        javascript = d["javascript"] as? Bool ?? true
        filtered = d["filtered"] as? Bool ?? true
        lists = d["lists"] as? [String] ?? []
        store = d["store"] as? String ?? ""
        host = d["host"] as? String ?? ""
        override = ShieldLevel(rawValue: d["override"] as? String ?? "")
        profileLevel = ShieldLevel(rawValue: d["profile_level"] as? String ?? "") ?? .standard
        blocked = d["blocked"] as? String
        stopped = d["stopped"] as? String
    }

    /// Views built with a different one are rebuilt before they load.
    /// Lists change in place, without a new view.
    var signature: String { "\(javascript)|\(store)" }
}

struct Suggestion: Identifiable, Hashable {
    enum Kind: String { case go, tab, visit }
    var kind: Kind
    var title: String
    var url: String
    var tab: TabKey?
    var id: String { kind.rawValue + url + title }
}

struct HistoryRow: Identifiable, Hashable {
    var title: String
    var url: String
    var at: Int64
    var id: String { "\(at)\(url)" }
}

@MainActor
@Observable
final class Browser {
    var spaces: [SpaceItem] = []
    var space = 0
    var isPrivate = false
    var tiles: [TabItem] = []
    var pinned: [TabItem] = []
    var tabs: [TabItem] = []
    var active: TabKey?
    var canReopen = false
    var settings = Settings()
    var filterVersion: Int?
    var filterError: String?
    /// Whether the core has read the cached filter bundle.
    var filtersRead = false

    // What the shell shows over the page.
    var showSearch = false
    var searchEditsCurrent = false
    var showTabs = false
    var showPage = false
    /// The bar grown into the page's panel.
    var panel = false
    var showSettings = false
    var barCollapsed = false
    var toast: String?
    /// Bumped when a page's web view is replaced, so the page host shows the new one.
    var pageRevision = 0
    /// The tab switcher's pictures of each page, kept after a page sleeps.
    var snapshots: [TabKey: UIImage] = [:]
    /// Site icons by host, as the core keeps them.
    var icons: [String: UIImage] = [:]

    let pages = Pages()
    let rules = RuleLists()

    var allTabs: [TabItem] { tiles + pinned + tabs }
    var activeTab: TabItem? { allTabs.first { $0.key == active } }
    var activePage: Page? { active.flatMap { pages.page(for: $0) } }
    var currentSpace: SpaceItem? { spaces.indices.contains(space) ? spaces[space] : nil }

    func start() {
        Core.start()
        Core.onWake = { [weak self] in self?.poll() }
        AppState.browser = self
        pages.browser = self
        apply(Core.call(["cmd": "state"]))
        loadIcons()
        rules.load(Core.call(["cmd": "rules"]), prune: filterVersion != nil) { [weak self] in self?.pages.rulesChanged() }
        if filtersRead { rules.release() }
        if let key = active, let tab = activeTab {
            pages.show(key, url: tab.url)
        }
    }

    func poll() {
        let before = filterVersion
        apply(Core.call(["cmd": "poll"]))
        if filterVersion != before {
            rules.load(Core.call(["cmd": "rules"]), prune: filterVersion != nil) { [weak self] in self?.pages.rulesChanged() }
        }
        if filtersRead { rules.release() }
    }

    /// Takes a core answer: the new state, and a page to load when it names one.
    func apply(_ answer: Any?) {
        guard let d = answer as? [String: Any] else { return }
        if let s = d["state"] as? [String: Any] { take(s) }
        if let load = d["load"] as? [String: Any], let key = TabKey(load["tab"]), let url = load["url"] as? String {
            pages.load(key, url: url)
        }
    }

    private func take(_ s: [String: Any]) {
        spaces = (s["spaces"] as? [[String: Any]] ?? []).enumerated().map { i, sp in
            SpaceItem(index: i, name: sp["name"] as? String ?? "", hue: (sp["hue"] as? NSNumber)?.doubleValue ?? 0, isPrivate: sp["private"] as? Bool ?? false)
        }
        space = (s["space"] as? NSNumber)?.intValue ?? 0
        isPrivate = s["private"] as? Bool ?? false
        tiles = (s["tiles"] as? [Any] ?? []).compactMap(TabItem.init)
        pinned = (s["pinned"] as? [Any] ?? []).compactMap(TabItem.init)
        tabs = (s["tabs"] as? [Any] ?? []).compactMap(TabItem.init)
        active = TabKey(s["active"])
        canReopen = s["can_reopen"] as? Bool ?? false
        if let st = s["settings"] as? [String: Any] {
            settings = Settings(
                engine: (st["engine"] as? NSNumber)?.intValue ?? 0,
                engines: st["engines"] as? [String] ?? [],
                level: ShieldLevel(rawValue: st["level"] as? String ?? "") ?? .standard,
                keepHistory: st["keep_history"] as? Bool ?? true,
                suggestions: st["suggestions"] as? Bool ?? true,
                filterUpdates: st["filter_updates"] as? Bool ?? true,
                theme: st["theme"] as? String ?? "system",
                onboarded: st["onboarded"] as? Bool ?? false,
                collapseBar: st["collapse_bar"] as? Bool ?? true
            )
        }
        if let f = s["filters"] as? [String: Any] {
            filterVersion = (f["version"] as? NSNumber)?.intValue
            filterError = f["error"] as? String
            filtersRead = f["read"] as? Bool ?? true
        }
        pages.keep(Set(allTabs.map(\.key)))
    }

    func send(_ cmd: String, _ extra: [String: Any] = [:]) {
        var req = extra
        req["cmd"] = cmd
        apply(Core.call(req))
    }

    // MARK: Tabs

    func open(_ text: String, inNewTab: Bool) {
        var req: [String: Any] = ["text": text, "new": inNewTab]
        if let active, !inNewTab { req["tab"] = active.json }
        send("open", req)
        showSearch = false
        showTabs = false
        barCollapsed = false
    }

    func openInNewTab(_ url: String) {
        send("new_tab", ["url": url])
    }

    func select(_ key: TabKey) {
        send("select", ["tab": key.json])
        if let tab = activeTab { pages.show(key, url: tab.url) }
        barCollapsed = false
    }

    func close(_ key: TabKey) {
        let kind = allTabs.first { $0.key == key }?.kind
        send("close", ["tab": key.json])
        if kind == .tab { pages.drop(key) } else { pages.sleep(key) }
        if let a = active, let tab = activeTab { pages.show(a, url: tab.url) }
    }

    func closeAll() {
        send("close_all")
        flash("Tabs closed")
    }

    func reopen() { send("reopen") }
    func togglePin(_ key: TabKey) { send("pin", ["tab": key.json]) }
    func toggleFavorite(_ key: TabKey) { send("tile", ["tab": key.json]) }

    func move(_ key: TabKey, to zone: TabKind, index: Int) {
        let name = switch zone {
        case .tile: "tiles"
        case .pinned: "pinned"
        case .tab: "tabs"
        }
        send("move", ["tab": key.json, "zone": name, "index": index])
    }

    /// Puts `key` where `target` is in `zone`: after it when moving later in the same list, else
    /// before it.
    func move(_ key: TabKey, to zone: TabKind, before target: TabKey) {
        let list = switch zone {
        case .tile: tiles
        case .pinned: pinned
        case .tab: tabs
        }
        let from = list.firstIndex { $0.key == key }
        let rest = list.filter { $0.key != key }
        guard let at = rest.firstIndex(where: { $0.key == target }) else { return }
        let to = list.firstIndex { $0.key == target } ?? at
        move(key, to: zone, index: from.map { $0 < to } == true ? at + 1 : at)
    }

    /// Steps to the tab before or after the shown one, as a swipe along the bar does.
    func step(_ by: Int) {
        let list = allTabs
        guard !list.isEmpty else { return }
        let i = list.firstIndex { $0.key == active } ?? 0
        let next = list[(i + by + list.count) % list.count]
        select(next.key)
    }

    // MARK: Spaces

    func switchSpace(_ index: Int) {
        send("switch_space", ["index": index])
        if let a = active, let tab = activeTab { pages.show(a, url: tab.url) }
    }

    func newSpace(_ name: String) { send("new_space", ["name": name]) }
    func privateSpace() { send("private_space") }

    // MARK: Shield

    func site(for key: TabKey, url: String) -> SiteInfo {
        SiteInfo(Core.call(["cmd": "site", "tab": key.json, "url": url])) ?? SiteInfo()
    }

    func setLevel(_ level: ShieldLevel) {
        send("set_level", ["level": level.rawValue])
        pages.rebuildAll()
    }

    func setSiteLevel(_ level: ShieldLevel?) {
        guard let key = active, let tab = activeTab else { return }
        send("set_site_level", ["tab": key.json, "url": tab.url, "level": level?.rawValue ?? ""])
        pages.rebuild(key)
    }

    func setPaused(_ paused: Bool) {
        guard let key = active, let tab = activeTab else { return }
        send("set_paused", ["tab": key.json, "url": tab.url, "paused": paused])
        pages.rebuild(key)
    }

    // MARK: Settings and history

    func setEngine(_ index: Int) { send("set_engine", ["index": index]) }
    func setPref(_ name: String, _ value: Any) { send("set_pref", ["name": name, "value": value]) }

    func suggestions(_ q: String) -> [Suggestion] {
        (Core.call(["cmd": "suggest", "q": q]) as? [[String: Any]] ?? []).compactMap { d in
            guard let kind = Suggestion.Kind(rawValue: d["kind"] as? String ?? "") else { return nil }
            return Suggestion(kind: kind, title: d["title"] as? String ?? "", url: d["url"] as? String ?? "", tab: TabKey(d["tab"]))
        }
    }

    func history(_ q: String) -> [HistoryRow] {
        (Core.call(["cmd": "history", "q": q]) as? [[String: Any]] ?? []).map {
            HistoryRow(title: $0["title"] as? String ?? "", url: $0["url"] as? String ?? "", at: ($0["at"] as? NSNumber)?.int64Value ?? 0)
        }
    }

    func clearHistory() {
        send("clear_history")
        flash("History cleared")
    }

    func flash(_ text: String) {
        withAnimation(.snappy) { toast = text }
        Task { @MainActor in
            try? await Task.sleep(for: .seconds(1.6))
            withAnimation(.snappy) { if toast == text { toast = nil } }
        }
    }

    // MARK: Site icons

    func loadIcons() {
        let stored = Core.call(["cmd": "icons"]) as? [String: String] ?? [:]
        for (host, b64) in stored {
            if let data = Data(base64Encoded: b64), let image = UIImage(data: data) { icons[host] = image }
        }
    }

    func icon(for host: String) -> UIImage? {
        icons[host] ?? icons[host.hasPrefix("www.") ? String(host.dropFirst(4)) : "www." + host]
    }

    /// Reads the page's declared icons and fetches the best one from inside the page, with the
    /// scripts the desktop uses; the core checks and keeps it.
    func fetchIcon(_ page: Page) {
        guard let url = page.webView.url?.absoluteString, let host = page.webView.url?.host(), icon(for: host) == nil,
              let links = Core.call(["cmd": "icon_links", "tab": page.key.json, "url": url]) as? [String: Any],
              let linksScript = links["script"] as? String else { return }
        let key = page.key
        page.webView.callAsyncJavaScript(linksScript, arguments: [:], in: nil, in: .defaultClient) { [weak self, weak page] result in
            guard let self, let page, case .success(let value) = result, let found = value as? String, !found.isEmpty,
                  let fetch = Core.call(["cmd": "icon_fetch", "url": url, "links": found]) as? [String: Any],
                  let fetchScript = fetch["script"] as? String else { return }
            page.webView.callAsyncJavaScript(fetchScript, arguments: [:], in: nil, in: .defaultClient) { [weak self] result in
                guard let self, case .success(let value) = result, let data = value as? String, !data.isEmpty,
                      let answer = Core.call(["cmd": "icon_data", "tab": key.json, "url": url, "data": data]) as? [String: Any],
                      let host = answer["host"] as? String, let b64 = answer["png"] as? String,
                      let png = Data(base64Encoded: b64), let image = UIImage(data: png) else { return }
                self.icons[host] = image
            }
        }
    }

    // Page events from the web views.

    func committed(_ key: TabKey, url: String, title: String) {
        send("committed", ["tab": key.json, "url": url, "title": title])
    }

    func retitled(_ key: TabKey, url: String, title: String) {
        send("title", ["tab": key.json, "url": url, "title": title])
    }
}
