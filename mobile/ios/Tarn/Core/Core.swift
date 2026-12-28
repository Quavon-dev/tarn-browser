// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import SwiftUI

func command(_ name: String, _ fields: JSON = [:]) -> JSON {
    fields.merging(["do": name]) { $1 }
}

func json(_ value: Any) -> String {
    (try? JSONSerialization.data(withJSONObject: value, options: [.fragmentsAllowed, .sortedKeys])).map { String(decoding: $0, as: UTF8.self) } ?? "null"
}

/// The browser's state and its commands; everything is decided behind `tarn.h`.
@Observable final class Core {
    static let shared = Core()

    private(set) var phone: PhoneState?
    private(set) var talk = Talk()
    /// What lies over the page, `page` for nothing.
    private(set) var screen = "page"
    /// The pages of Settings gone through; none is its list.
    private(set) var stops: [Stop] = []
    var asked: Asked?
    @ObservationIgnored let pages = Pages()
    /// Where the button of the page menu lies, while the page is in front.
    @ObservationIgnored var menu: CGRect?
    /// Where a screen that fills the window leads back to, and whether Settings opened at a page of its own.
    @ObservationIgnored private var behind = "page"
    @ObservationIgnored private var direct = false
    @ObservationIgnored private var parts = Parts()
    @ObservationIgnored private var pictures = NSCache<NSString, UIImage>()
    @ObservationIgnored private var beats: Task<Void, Never>?

    private init() {}

    func open() {
        Picker.sweep()
        if let state = answer({ tarn_open(rung, tiled, $0, taken) }) {
            take(state)
            // The first launch opens with the setup, not with the page behind it.
            if let first = (state["effects"] as? [JSON] ?? []).first(where: { $0.text("do") == "show" }) { go(first.text("screen")) }
        }
    }

    /// Calls that can run a command that needs to know how large the page is drawn.
    private static let sized: Set = ["captureElement", "clipToEasel", "pick", "go", "rowCommand"]

    @discardableResult func call(_ command: JSON) -> Any? {
        let size = Self.sized.contains(command.text("do")) ? ["width": pages.visible.width, "height": pages.visible.height] : [:]
        guard let said = answer({ tarn_call(json(command.merging(size) { $1 }), $0, taken) }) else { return nil }
        take(said)
        return said["result"].flatMap { $0 is NSNull ? nil : $0 }
    }

    /// Asks while a view is drawn, when nothing may change.
    func ask(_ command: JSON) -> Any? {
        guard let said = answer({ tarn_call(json(command), $0, taken) }) else { return nil }
        if !(said["parts"] as? JSON ?? [:]).isEmpty || !(said["effects"] as? [JSON] ?? []).isEmpty { DispatchQueue.main.async { self.take(said) } }
        return said["result"]
    }

    /// The shapes of the backdrop, or of the first launch while it plays, at a moment.
    func frame(_ size: CGSize, _ seconds: Double, _ pointer: [Float], still: Bool) -> [Float] {
        var shapes: [Float] = []
        withUnsafeMutablePointer(to: &shapes) { to in
            pointer.withUnsafeBufferPointer { tarn_frame(Float(size.width), Float(size.height), Float(seconds), $0.baseAddress, $0.count, still, to, drawn) }
        }
        return shapes
    }

    struct Stop: Hashable {
        let id: String
        let row: String?
    }

    func go(_ id: String) {
        if id == "quickLink" { asked = .link([:], wrong: nil) }
        let card = id == "shortcuts" && phone?.tablet != nil
        let page = Self.settings(id == "shortcuts" && !card ? "settings:shortcuts" : id)
        let next = page != nil ? "settings" : card || id == "site" || Self.panels.contains(id) || Self.whole.contains(id) ? id : "page"
        if let page {
            (stops, direct) = (page.isEmpty ? [] : [Stop(id: page, row: nil)], !page.isEmpty)
            turned()
        }
        guard next != screen else { return }
        behind = screen == "tabs" && Self.whole.contains(next) ? "tabs" : "page"
        if screen == "settings" { call(command("settingsPage", ["id": NSNull()])) }
        screen = next
        call(command("front", ["screen": next, "page": next != "tabs"]))
        call(command("panel", ["id": Self.panels.contains(next) ? next : NSNull()]))
        guard Self.whole.contains(next) else { return }
        Task {
            // The page stays in view until the screen covers it.
            try? await Task.sleep(for: .milliseconds(600))
            if screen == next { call(command("front", ["screen": next, "page": false])) }
        }
    }

    /// Leaves a screen that fills the window.
    func leave() { go(behind) }

    /// `from` is the row that leads there, which is in view again on the way back.
    func turn(to page: String, row: String? = nil, from: String? = nil) {
        if let from, let last = stops.popLast() { stops.append(Stop(id: last.id, row: from)) }
        stops.append(Stop(id: page, row: row))
        turned()
    }

    func turnBack() {
        if stops.count == 1, direct { return leave() }
        _ = stops.popLast()
        turned()
    }

    private func turned() { call(command("settingsPage", ["id": stops.last?.id ?? NSNull()])) }

    /// The page of Settings a screen names, empty for its list.
    static func settings(_ id: String) -> String? {
        if id == "settings" { return "" }
        if id.hasPrefix("settings:") { return String(id.dropFirst(9)) }
        return id == "spaces" || id.hasPrefix("space:") ? id : nil
    }

    static let whole: Set = ["settings", "reader", "easels", "source", "setup"]
    static let panels: Set = [
        "menu", "tabs", "find", "findTabs", "history", "bookmarks", "readingList", "downloads", "qr", "reader", "easels", "insertSnippet", "pageHistory", "area", "measure", "source",
    ]

    /// The picture behind a name such as `icon:github.com#1a2b3c4d`.
    func picture(_ name: String?) -> UIImage? {
        guard let name, !name.hasPrefix("letter:") else { return nil }
        if let kept = pictures.object(forKey: name as NSString) { return kept }
        guard let image = bytes({ tarn_image(name, $0, taken) }).flatMap(UIImage.init) else { return nil }
        pictures.setObject(image, forKey: name as NSString)
        return image
    }

    func front(_ on: Bool) {
        beats?.cancel()
        call(command("tick", ["on": on]))
        beats = Task { [weak self] in
            var beat = 0
            while true {
                try? await Task.sleep(for: .seconds(on ? 1 : 60))
                guard !Task.isCancelled, let self else { return }
                beat += 1
                if !on || beat % 2 == 0 { call(command("tick", ["on": on])) }
                if on, beat % 2 == 0 { call(command("media")) }
                if on, beat % 5 == 0 {
                    device("normal")
                    call(command("extensions"))
                }
            }
        }
    }

    func device(_ pressure: String) {
        call(command("device", ["pressure": pressure, "saving": ProcessInfo.processInfo.isLowPowerModeEnabled]))
    }

    private func bytes(_ ask: (UnsafeMutableRawPointer) -> Void) -> Data? {
        var data: Data?
        withUnsafeMutablePointer(to: &data) { ask($0) }
        return data
    }

    private func answer(_ ask: (UnsafeMutableRawPointer) -> Void) -> JSON? {
        bytes(ask).flatMap { try? JSONSerialization.jsonObject(with: $0) } as? JSON
    }

    private func take(_ answer: JSON) {
        let changed = parts.take(answer)
        let next = PhoneState(parts.held)
        if next != phone {
            Finish.round = next.look.round
            phone = next
        }
        if ["assistant", "chat", "answer"].contains(where: { changed[$0] != nil }), case let next = Talk(parts.held), next != talk { talk = next }
        if let views = changed["views"] as? [JSON] { pages.show(views) }
        for effect in answer["effects"] as? [JSON] ?? [] { perform(effect) }
    }
}

nonisolated func taken(_ to: UnsafeMutableRawPointer, _ bytes: UnsafePointer<UInt8>, _ count: Int) {
    to.assumingMemoryBound(to: Data?.self).pointee = Data(bytes: bytes, count: count)
}

private nonisolated func drawn(_ to: UnsafeMutableRawPointer, _ numbers: UnsafePointer<Float>, _ count: Int) {
    to.assumingMemoryBound(to: [Float].self).pointee = Array(UnsafeBufferPointer(start: numbers, count: count))
}

/// A pinned app's icon until its first visit.
private nonisolated func tiled(_ slug: UnsafePointer<CChar>, _ rgb: UInt32, _ to: UnsafeMutableRawPointer, _ take: TarnTake) {
    let name = String(cString: slug)
    let png = MainActor.assumeIsolated {
        ImageRenderer(content: Icon(brand: name, 36).foregroundStyle(.white).frame(width: 64, height: 64).background(Color(hex: String(format: "#%06x", rgb)), in: .rect(cornerRadius: 14))).uiImage?.pngData()
    }
    png?.withUnsafeBytes { take(to, $0.bindMemory(to: UInt8.self).baseAddress!, $0.count) }
}

private nonisolated func rung() {
    DispatchQueue.main.async { Core.shared.call(command("wake")) }
}
