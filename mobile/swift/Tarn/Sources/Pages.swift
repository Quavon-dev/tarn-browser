// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import Observation
import UIKit
import WebKit

/// The content rule lists the core hands over, compiled once by WebKit and cached on disk under
/// identifiers that change with their content.
///
/// A page waits for lists that are only being looked up in WebKit's cache, and for the built-in
/// ones, which compile in a moment; it does not wait for a new bundle's groups, which take seconds
/// to compile, but keeps the group's earlier lists until they are ready and then takes them
/// without a reload.
@MainActor
final class RuleLists {
    private(set) var compiled: [String: WKContentRuleList] = [:]
    private(set) var youtube = ""
    /// Lists a page waits for before it loads.
    private var gating: Set<String> = []
    private var waiting: [() -> Void] = []

    /// Held until the core has read the cached filter bundle, whose lists every page waits for.
    private var held = true

    func gates(_ ids: [String]) -> Bool { held || ids.contains { gating.contains($0) } }

    /// Runs `then` once no list a page would wait for is pending.
    func whenReady(_ then: @escaping () -> Void) {
        if gating.isEmpty && !held { then() } else { waiting.append(then) }
    }

    func release() {
        guard held else { return }
        held = false
        flush()
    }

    private func ungate(_ id: String) {
        guard gating.remove(id) != nil else { return }
        flush()
    }

    private func flush() {
        guard gating.isEmpty, !held else { return }
        let run = waiting
        waiting = []
        run.forEach { $0() }
    }

    /// Compiles what `answer` names that is not compiled yet. With `prune`, which only a list set
    /// that includes the bundle's groups may ask for, lists it no longer names leave WebKit's store.
    func load(_ answer: Any?, prune: Bool, done: @escaping () -> Void) {
        guard let d = answer as? [String: Any], let lists = d["lists"] as? [[String: Any]] else { return }
        youtube = d["youtube"] as? String ?? ""
        guard let store = WKContentRuleListStore.default() else { return }
        let wanted = lists.compactMap { l -> (String, String?)? in
            guard let id = l["id"] as? String else { return nil }
            return (id, l["json"] as? String)
        }
        if prune { self.prune(keep: Set(wanted.map(\.0)), in: store) }
        let missing = wanted.filter { compiled[$0.0] == nil }
        if missing.isEmpty { return done() }
        gating.formUnion(missing.map(\.0))
        var left = missing.count
        for (id, json) in missing {
            store.lookUpContentRuleList(forIdentifier: id) { [weak self] found, _ in
                let finish: (WKContentRuleList?) -> Void = { list in
                    guard let self else { return }
                    if let list { self.compiled[id] = list }
                    self.ungate(id)
                    left -= 1
                    if left == 0 { done() }
                }
                if let found { return finish(found) }
                if !id.hasPrefix("tarn-builtin-") { self?.ungate(id) }
                // A group the core did not convert again, since WebKit had it, is converted now.
                guard let json = json ?? Core.call(["cmd": "rule_json", "id": id]) as? String else { return finish(nil) }
                store.compileContentRuleList(forIdentifier: id, encodedContentRuleList: json) { list, error in
                    if let error { NSLog("Tarn: rule list %@ did not compile: %@", id, error.localizedDescription) }
                    finish(list)
                }
            }
        }
    }

    private func prune(keep: Set<String>, in store: WKContentRuleListStore) {
        store.getAvailableContentRuleListIdentifiers { ids in
            for id in ids ?? [] where id.hasPrefix("tarn-") && !keep.contains(id) {
                store.removeContentRuleList(forIdentifier: id) { _ in }
            }
        }
    }

    /// The lists to attach for `ids`: each one compiled, else the lists of its group attached
    /// before (`tarn-{group}-…`), so a bundle update never leaves a gap while it compiles.
    func lists(for ids: [String], attached: [String]) -> [String] {
        var out: [String] = []
        for id in ids {
            if compiled[id] != nil {
                out.append(id)
            } else if !id.hasPrefix("tarn-builtin-") {
                let group = id.split(separator: "-").prefix(2).joined(separator: "-") + "-"
                out += attached.filter { $0.hasPrefix(group) && !out.contains($0) }
            }
        }
        return out
    }
}

/// The live pages, one web view per tab that has been shown; the rest sleep.
@MainActor
final class Pages {
    weak var browser: Browser?
    private var live: [TabKey: Page] = [:]
    private var order: [TabKey] = []
    private var privateStores: [String: WKWebsiteDataStore] = [:]
    private let limit = 6

    func page(for key: TabKey) -> Page? { live[key] }

    func store(_ name: String) -> WKWebsiteDataStore {
        if name.hasPrefix("private:") {
            if let s = privateStores[name] { return s }
            let s = WKWebsiteDataStore.nonPersistent()
            privateStores[name] = s
            return s
        }
        if let id = UUID(uuidString: name) { return WKWebsiteDataStore(forIdentifier: id) }
        return .default()
    }

    /// Shows `key`'s page, waking it with `url` when it sleeps.
    func show(_ key: TabKey, url: String) {
        if live[key] == nil, let browser {
            let page = Page(key: key, browser: browser)
            live[key] = page
            if !url.isEmpty { page.load(url) }
        }
        touch(key)
    }

    func load(_ key: TabKey, url: String) {
        guard let browser else { return }
        let page = live[key] ?? Page(key: key, browser: browser)
        live[key] = page
        page.load(url)
        touch(key)
    }

    private func touch(_ key: TabKey) {
        order.removeAll { $0 == key }
        order.append(key)
        while order.count > limit {
            let old = order.removeFirst()
            live[old]?.snapshot()
            live[old]?.tearDown()
            live[old] = nil
        }
    }

    func drop(_ key: TabKey) {
        live[key]?.tearDown()
        live[key] = nil
        browser?.snapshots[key] = nil
        order.removeAll { $0 == key }
    }

    func sleep(_ key: TabKey) {
        live[key]?.snapshot()
        live[key]?.tearDown()
        live[key] = nil
        order.removeAll { $0 == key }
    }

    /// Forgets pages of tabs that are gone (another space's stay asleep with their snapshot).
    func keep(_ keys: Set<TabKey>) {
        for key in live.keys where !keys.contains(key) && key.isPrivate {
            drop(key)
        }
    }

    func rebuild(_ key: TabKey) { live[key]?.rebuild() }
    func rebuildAll() { live.values.forEach { $0.rebuild() } }
    func rulesChanged() { live.values.forEach { $0.refreshLists() } }
}

/// One tab's web view: built for its site's Shield verdict, rebuilt before a load whose verdict
/// differs, reporting what it shows back to the core.
@MainActor
@Observable
final class Page: NSObject {
    let key: TabKey
    @ObservationIgnored weak var browser: Browser?
    private(set) var webView: WKWebView
    private(set) var site = SiteInfo()
    var progress = 0.0
    var loading = false
    var canGoBack = false
    var canGoForward = false
    var url = ""
    var title = ""
    var desktopSite = false
    var zoom: CGFloat = 1
    /// The page's own colour (its theme colour, else what shows past its edges), for the chrome to pick up.
    var tint: UIColor?
    @ObservationIgnored private var watchers: [NSKeyValueObservation] = []
    @ObservationIgnored private var lastOffset: CGFloat = 0
    /// Whether the view was built for a verdict yet; the placeholder from `init` was not.
    @ObservationIgnored private var built = false
    /// The content rule lists the view has now.
    @ObservationIgnored private var attached: [String] = []
    @ObservationIgnored private var youtube = ""
    /// An address waiting for its rule lists before it loads.
    @ObservationIgnored private var deferred: String?

    init(key: TabKey, browser: Browser) {
        self.key = key
        self.browser = browser
        webView = WKWebView(frame: .zero)
        super.init()
    }

    private func build(for target: String) {
        guard let browser else { return }
        let verdict = browser.site(for: key, url: target)
        let config = WKWebViewConfiguration()
        config.websiteDataStore = browser.pages.store(verdict.store)
        let controller = WKUserContentController()
        attached = []
        youtube = ""
        config.userContentController = controller
        attach(verdict, to: controller)
        let prefs = WKWebpagePreferences()
        prefs.allowsContentJavaScript = verdict.javascript
        prefs.preferredContentMode = desktopSite ? .desktop : .mobile
        config.defaultWebpagePreferences = prefs
        config.preferences.javaScriptCanOpenWindowsAutomatically = false
        config.preferences.isFraudulentWebsiteWarningEnabled = true
        config.allowsInlineMediaPlayback = true
        config.applicationNameForUserAgent = safariName()
        let old = webView
        let web = WKWebView(frame: old.frame, configuration: config)
        web.navigationDelegate = self
        web.uiDelegate = self
        web.allowsBackForwardNavigationGestures = true
        web.isFindInteractionEnabled = true
        web.scrollView.delegate = self
        web.pageZoom = zoom
        #if DEBUG
        web.isInspectable = true
        #endif
        tearDown()
        webView = web
        site = verdict
        built = true
        watch(web)
        browser.pageRevision &+= 1
    }

    /// Gives the view the lists `verdict` names, as far as they are compiled, and Tarn's YouTube
    /// script. WebKit applies both to the view's next requests without a reload. True when a
    /// group the view had no lists of at all (a first bundle) came in.
    @discardableResult
    private func attach(_ verdict: SiteInfo, to controller: WKUserContentController) -> Bool {
        let groups = { (ids: [String]) in Set(ids.map { $0.split(separator: "-").prefix(2).joined(separator: "-") }) }
        let had = groups(attached)
        guard let browser else { return false }
        let lists = browser.rules.lists(for: verdict.lists, attached: attached)
        if lists != attached {
            controller.removeAllContentRuleLists()
            for id in lists { if let list = browser.rules.compiled[id] { controller.add(list) } }
            attached = lists
        }
        let script = browser.rules.youtube
        if script != youtube {
            controller.removeAllUserScripts()
            if !script.isEmpty {
                controller.addUserScript(WKUserScript(source: script, injectionTime: .atDocumentStart, forMainFrameOnly: false))
            }
            youtube = script
        }
        site = verdict
        return !groups(lists).isSubset(of: had)
    }

    /// Takes the lists the site's verdict names now: new filter lists, a pause, another level.
    /// A view whose JavaScript or data store would change is built again instead.
    func refreshLists() {
        guard built, let browser else { return }
        let target = webView.url?.absoluteString ?? url
        let verdict = browser.site(for: key, url: target)
        if verdict.signature != site.signature { return rebuild() }
        // A page shown before the first filter lists were ready loads again with them.
        if attach(verdict, to: webView.configuration.userContentController), webView.url != nil {
            webView.reload()
        }
    }

    private func safariName() -> String {
        let v = UIDevice.current.systemVersion.split(separator: ".").prefix(2).joined(separator: ".")
        return UIDevice.current.userInterfaceIdiom == .pad ? "Version/\(v) Safari/605.1.15" : "Version/\(v) Mobile/15E148 Safari/604.1"
    }

    private func watch(_ web: WKWebView) {
        watchers = [
            web.observe(\.estimatedProgress) { [weak self] w, _ in MainActor.assumeIsolated { self?.progress = w.estimatedProgress } },
            web.observe(\.isLoading) { [weak self] w, _ in MainActor.assumeIsolated { self?.loading = w.isLoading } },
            web.observe(\.canGoBack) { [weak self] w, _ in MainActor.assumeIsolated { self?.canGoBack = w.canGoBack } },
            web.observe(\.canGoForward) { [weak self] w, _ in MainActor.assumeIsolated { self?.canGoForward = w.canGoForward } },
            web.observe(\.themeColor) { [weak self] w, _ in MainActor.assumeIsolated { self?.tint = w.themeColor ?? w.underPageBackgroundColor } },
            web.observe(\.underPageBackgroundColor) { [weak self] w, _ in MainActor.assumeIsolated { self?.tint = w.themeColor ?? w.underPageBackgroundColor } },
            web.observe(\.title) { [weak self] w, _ in
                MainActor.assumeIsolated {
                    guard let self, let t = w.title, !t.isEmpty, t != self.title else { return }
                    self.title = t
                    self.browser?.retitled(self.key, url: w.url?.absoluteString ?? self.url, title: t)
                }
            },
        ]
    }

    func load(_ target: String) {
        guard let u = URL(string: target), let browser else { return }
        url = target
        let verdict = browser.site(for: key, url: target)
        // The level's own rules and lists WebKit has cached are ready in a moment; a page never
        // loads before them.
        if browser.rules.gates(verdict.lists) {
            if deferred == nil {
                browser.rules.whenReady { [weak self] in
                    guard let self, let next = self.deferred else { return }
                    self.deferred = nil
                    self.load(next)
                }
            }
            deferred = target
            loading = true
            return
        }
        if !built || site.signature != verdict.signature {
            build(for: target)
        } else {
            attach(verdict, to: webView.configuration.userContentController)
        }
        webView.load(URLRequest(url: u))
    }

    /// Builds the view again for its current address (a Shield change), then reloads it.
    func rebuild() {
        let target = webView.url?.absoluteString ?? url
        guard !target.isEmpty else { return }
        build(for: target)
        if let u = URL(string: target) { webView.load(URLRequest(url: u)) }
    }

    func setDesktopSite(_ on: Bool) {
        desktopSite = on
        rebuild()
    }

    func setZoom(_ z: CGFloat) {
        zoom = min(max(z, 0.5), 3)
        webView.pageZoom = zoom
    }

    func snapshot() {
        let key = key
        let config = WKSnapshotConfiguration()
        config.snapshotWidth = 400
        webView.takeSnapshot(with: config) { [weak self] image, _ in
            MainActor.assumeIsolated {
                if let image { self?.browser?.snapshots[key] = image }
            }
        }
    }

    func tearDown() {
        watchers = []
        webView.navigationDelegate = nil
        webView.uiDelegate = nil
        webView.scrollView.delegate = nil
        webView.stopLoading()
        webView.removeFromSuperview()
    }

    func find() {
        webView.findInteraction?.presentFindNavigator(showingReplace: false)
    }
}

extension Page: WKNavigationDelegate {
    func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction, preferences: WKWebpagePreferences) async -> (WKNavigationActionPolicy, WKWebpagePreferences) {
        guard action.targetFrame?.isMainFrame ?? true, let target = action.request.url, ["http", "https"].contains(target.scheme ?? "") else {
            return (.allow, preferences)
        }
        // A site whose verdict differs (its level, a pause, Lockdown's JavaScript) loads in a
        // view built for it.
        guard let browser else { return (.allow, preferences) }
        _ = Core.call(["cmd": "navigate", "tab": key.json, "url": target.absoluteString])
        let verdict = browser.site(for: key, url: target.absoluteString)
        if verdict.signature != site.signature {
            let request = action.request
            DispatchQueue.main.async { [weak self] in
                guard let self else { return }
                self.build(for: target.absoluteString)
                self.url = target.absoluteString
                self.webView.load(request)
                self.browser?.pages.objectsChanged()
            }
            return (.cancel, preferences)
        }
        attach(verdict, to: webView.configuration.userContentController)
        return (.allow, preferences)
    }

    func webView(_ webView: WKWebView, decidePolicyFor response: WKNavigationResponse) async -> WKNavigationResponsePolicy {
        response.canShowMIMEType ? .allow : .download
    }

    func webView(_ webView: WKWebView, navigationResponse: WKNavigationResponse, didBecome download: WKDownload) {
        download.delegate = Downloads.shared
    }

    func webView(_ webView: WKWebView, navigationAction: WKNavigationAction, didBecome download: WKDownload) {
        download.delegate = Downloads.shared
    }

    func webView(_ webView: WKWebView, didCommit navigation: WKNavigation!) {
        let u = webView.url?.absoluteString ?? url
        url = u
        browser?.committed(key, url: u, title: webView.title ?? "")
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        // A reload keeps the title it had, so the title watcher stays quiet; tell the core again.
        if let t = webView.title, !t.isEmpty {
            title = t
            browser?.retitled(key, url: webView.url?.absoluteString ?? url, title: t)
        }
        snapshot()
        browser?.fetchIcon(self)
    }
}

extension Page: WKUIDelegate {
    /// Links that ask for a new window open in a new tab of the same space.
    func webView(_ webView: WKWebView, createWebViewWith configuration: WKWebViewConfiguration, for action: WKNavigationAction, windowFeatures: WKWindowFeatures) -> WKWebView? {
        if action.targetFrame == nil, let u = action.request.url?.absoluteString {
            browser?.openInNewTab(u)
        }
        return nil
    }
}

extension Page: UIScrollViewDelegate {
    /// Scrolling down tucks the bar away to the page's host, as reading wants; scrolling up or
    /// reaching the top brings it back.
    func scrollViewDidScroll(_ scrollView: UIScrollView) {
        guard scrollView.isDragging || scrollView.isDecelerating, let browser, browser.settings.collapseBar else { return }
        let y = scrollView.contentOffset.y
        let dy = y - lastOffset
        lastOffset = y
        if y <= 0 {
            if browser.barCollapsed { browser.barCollapsed = false }
        } else if dy > 6, !browser.barCollapsed {
            browser.barCollapsed = true
        } else if dy < -10, browser.barCollapsed {
            browser.barCollapsed = false
        }
    }
}

extension Pages {
    /// Views read the page's web view through observation; a rebuilt view replaces it.
    func objectsChanged() { browser?.pageRevision &+= 1 }
}

/// Files a page offers for download go to the app's Documents, which the Files app shows.
final class Downloads: NSObject, WKDownloadDelegate {
    static let shared = Downloads()

    func download(_ download: WKDownload, decideDestinationUsing response: URLResponse, suggestedFilename: String) async -> URL? {
        let dir = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
        var target = dir.appendingPathComponent(suggestedFilename)
        var n = 1
        while FileManager.default.fileExists(atPath: target.path) {
            let base = (suggestedFilename as NSString).deletingPathExtension
            let ext = (suggestedFilename as NSString).pathExtension
            target = dir.appendingPathComponent(ext.isEmpty ? "\(base) \(n)" : "\(base) \(n).\(ext)")
            n += 1
        }
        return target
    }

    func downloadDidFinish(_ download: WKDownload) {
        Task { @MainActor in AppState.browser?.flash("Downloaded to Files › Tarn") }
    }

    func download(_ download: WKDownload, didFailWithError error: Error, resumeData: Data?) {
        Task { @MainActor in AppState.browser?.flash("Download failed") }
    }
}

@MainActor
enum AppState {
    static weak var browser: Browser?
}
