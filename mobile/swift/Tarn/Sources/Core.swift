// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import Foundation
import WebKit

/// The Rust core: tabs, spaces, Shield, filter lists and history, shared with the desktop.
/// Every call runs on the main thread and answers with JSON.
@MainActor
enum Core {
    /// Called when the core has news (a filter bundle is ready); the model polls then.
    static var onWake: (() -> Void)?

    static func start() {
        let dir = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0].appendingPathComponent("Tarn", isDirectory: true)
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        dir.path.withCString { path in
            tarn_start(path, fetchBody, wake, wipe)
        }
    }

    @discardableResult
    static func call(_ request: [String: Any]) -> Any? {
        guard let data = try? JSONSerialization.data(withJSONObject: request),
              let text = String(data: data, encoding: .utf8) else { return nil }
        guard let answer = text.withCString({ tarn_call($0) }) else { return nil }
        defer { tarn_free(answer) }
        let out = Data(bytes: answer, count: strlen(answer))
        return try? JSONSerialization.jsonObject(with: out, options: [.fragmentsAllowed])
    }
}

/// The filter-list update (PRIVACY.md, "Filter lists"): a plain GET without cookies or cache,
/// on the core's worker thread; the core verifies the signature before using any of it.
private let fetchBody: tarn_fetch_fn = { url, max, ctx, deliver in
    guard let url, let deliver, let target = URL(string: String(cString: url)), target.scheme == "https" else {
        deliver?(ctx, nil, 0, false)
        return
    }
    let config = URLSessionConfiguration.ephemeral
    config.httpCookieStorage = nil
    config.urlCache = nil
    config.timeoutIntervalForRequest = 30
    config.timeoutIntervalForResource = 120
    let session = URLSession(configuration: config)
    let done = DispatchSemaphore(value: 0)
    nonisolated(unsafe) var body: Data?
    nonisolated(unsafe) var failure: String?
    session.dataTask(with: target) { data, response, error in
        if let error {
            failure = error.localizedDescription
        } else if let http = response as? HTTPURLResponse, !(200..<300).contains(http.statusCode) {
            failure = "HTTP \(http.statusCode)"
        } else if let data, UInt64(data.count) <= max {
            body = data
        } else {
            failure = "response too large"
        }
        done.signal()
    }.resume()
    done.wait()
    session.finishTasksAndInvalidate()
    if let body {
        body.withUnsafeBytes { raw in
            deliver(ctx, raw.bindMemory(to: UInt8.self).baseAddress, body.count, true)
        }
    } else {
        let message = Array((failure ?? "download failed").utf8)
        message.withUnsafeBufferPointer { deliver(ctx, $0.baseAddress, $0.count, false) }
    }
}

private let wake: tarn_wake_fn = {
    DispatchQueue.main.async {
        MainActor.assumeIsolated { Core.onWake?() }
    }
}

/// Lockdown empties a profile's persistent store when it opens (`WebsiteData::wipe_persistent`).
private let wipe: tarn_wipe_fn = { uuid in
    guard let uuid, let id = UUID(uuidString: String(cString: uuid)) else { return }
    DispatchQueue.main.async {
        WKWebsiteDataStore.remove(forIdentifier: id) { _ in }
    }
}
