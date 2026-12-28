// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import AVFoundation
import LocalAuthentication
import SwiftUI
import Translation
import UniformTypeIdentifiers

extension Core {
    /// What the core asks the system for.
    func perform(_ effect: JSON) {
        let text = { (name: String) in effect[name] as? String ?? "" }
        switch text("do") {
        case "command": pages.command(text("view"), text("name"), effect["args"])
        case "servers": for view in effect["views"] as? [String] ?? [] { pages.command(view, text("name"), effect["args"]) }
        case "later":
            guard let next = effect["call"] as? JSON else { return }
            let wait = effect["ms"] as? Int ?? 0
            Task {
                try? await Task.sleep(for: .milliseconds(wait))
                call(next)
            }
        case "open": if let url = URL(string: text("url")) { UIApplication.shared.open(url) }
        case "copy": UIPasteboard.general.string = text("text")
        case "haptic": haptic(text("kind"))
        case "say":
            var said = AttributedString(text("text"))
            said.accessibilitySpeechAnnouncementPriority = .low
            AccessibilityNotification.Announcement(said).post()
        case "ask": asked = .confirm(effect.part("question"), call: effect.part("call"))
        case "show": Task { go(text("screen")) }
        case "confirmOwner":
            LAContext().evaluatePolicy(.deviceOwnerAuthentication, localizedReason: text("reason")) { done, _ in
                Task { @MainActor in _ = Core.shared.call(command("trusted", ["on": done])) }
            }
        case "share": if let url = URL(string: text("url")) { share(url) }
        case "shareFile": if !share(URL(filePath: text("path"))) { later(command("shareFailed")) }
        case "translate":
            let (texts, source, target) = (effect["texts"] as? [String] ?? [], text("source"), text("target"))
            var said = command("translated", ["tab": text("tab"), "page": text("page"), "start": effect["start"] ?? 0])
            Task {
                said["answer"] = await translated(texts, source, target)
                call(said)
            }
        case "speech": voice.act(text("act"), text("text"))
        case "pickFile": Doing.run(effect)
        case "pickFolder":
            guard let next = effect["call"] as? JSON else { return }
            Picker.show([.folder]) { url in if let folder = Picker.grant(url) { self.call(next.merging(["folder": folder]) { $1 }) } }
        default: break
        }
    }

    @discardableResult private func share(_ url: URL) -> Bool {
        guard let top = topmost(), !url.isFileURL || FileManager.default.isReadableFile(atPath: url.path) else { return false }
        let sheet = UIActivityViewController(activityItems: [url], applicationActivities: nil)
        sheet.popoverPresentationController?.sourceView = top.view
        sheet.popoverPresentationController?.sourceRect = Core.shared.menu ?? CGRect(x: top.view.bounds.midX, y: top.view.bounds.maxY - 80, width: 0, height: 0)
        top.present(sheet, animated: true)
        return true
    }

    /// Not within the call that asks for it.
    private func later(_ next: JSON) {
        Task { _ = call(next) }
    }

    private func haptic(_ kind: String) {
        guard phone?.look.haptics != false else { return }
        switch kind {
        case "selection": UISelectionFeedbackGenerator().selectionChanged()
        case "success": UINotificationFeedbackGenerator().notificationOccurred(.success)
        case "error": UINotificationFeedbackGenerator().notificationOccurred(.error)
        default: UIImpactFeedbackGenerator(style: kind == "medium" ? .medium : .light).impactOccurred()
        }
    }
}

private let voice = Voice()

func topmost() -> UIViewController? {
    var top = UIApplication.shared.connectedScenes.compactMap { ($0 as? UIWindowScene)?.keyWindow }.first?.rootViewController
    while let next = top?.presentedViewController { top = next }
    return top
}

/// A JSON array of translations by the language packs on this device, or why there is none.
@concurrent private func translated(_ texts: [String], _ source: String, _ target: String) async -> String {
    guard #available(iOS 26, *), !source.isEmpty, !target.isEmpty else { return "" }
    let session = TranslationSession(installedSource: Locale.Language(identifier: source), target: Locale.Language(identifier: target))
    do {
        var out = texts
        for answer in try await session.translations(from: texts.enumerated().map { .init(sourceText: $1, clientIdentifier: String($0)) }) {
            if let at = answer.clientIdentifier.flatMap({ Int($0) }), out.indices.contains(at) { out[at] = answer.targetText }
        }
        return String(decoding: try JSONEncoder().encode(out), as: UTF8.self)
    } catch let error where TranslationError.notInstalled ~= error {
        return "not installed"
    } catch {
        return ""
    }
}

/// Reads an article aloud with the voices on this device.
@MainActor private final class Voice: NSObject, AVSpeechSynthesizerDelegate {
    private let speaker = AVSpeechSynthesizer()

    override init() {
        super.init()
        speaker.delegate = self
    }

    func act(_ act: String, _ text: String) {
        switch act {
        case "pause": speaker.pauseSpeaking(at: .word)
        case "resume": speaker.continueSpeaking()
        case "stop": speaker.stopSpeaking(at: .immediate)
        default:
            guard !AVSpeechSynthesisVoice.speechVoices().isEmpty else { return tell("failed") }
            speaker.stopSpeaking(at: .immediate)
            speaker.speak(AVSpeechUtterance(string: text))
        }
    }

    nonisolated func speechSynthesizer(_: AVSpeechSynthesizer, didFinish _: AVSpeechUtterance) {
        Task { @MainActor in tell("ended") }
    }

    private func tell(_ state: String) { Task { _ = Core.shared.call(command("speech", ["state": state])) } }
}

/// The system's picker for a file or folder. Files hands out what the user picks, and nothing else.
final class Picker: NSObject, UIDocumentPickerDelegate {
    private static var open: Picker?
    private let picked: (URL) -> Void

    private init(_ picked: @escaping (URL) -> Void) { self.picked = picked }

    static func show(_ types: [UTType], _ picked: @escaping (URL) -> Void) {
        let sheet = UIDocumentPickerViewController(forOpeningContentTypes: types)
        open = Picker(picked)
        sheet.delegate = open
        topmost()?.present(sheet, animated: true)
    }

    func documentPicker(_: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]) {
        Self.open = nil
        if let url = urls.first { picked(url) }
    }

    func documentPickerWasCancelled(_: UIDocumentPickerViewController) { Self.open = nil }

    /// What `folders.rs` finds the folder by again.
    static func grant(_ folder: URL) -> String? {
        let open = folder.startAccessingSecurityScopedResource()
        defer { if open { folder.stopAccessingSecurityScopedResource() } }
        return (try? folder.bookmarkData())?.map { String(format: "%02x", $0) }.joined()
    }

    /// Hands the core a copy of at most one byte more than `most`, so it sees that a file is too large. It deletes the copy.
    static func handOver(_ url: URL, _ most: Int, _ give: @escaping (_ path: String, _ name: String) -> Void) {
        Task {
            let copy = await copied(url, most)
            give(copy, copy.isEmpty ? "" : url.lastPathComponent)
        }
    }

    /// Copies the core did not come to delete, as Tarn ended before.
    static func sweep() {
        let files = FileManager.default
        for left in (try? files.contentsOfDirectory(at: .cachesDirectory, includingPropertiesForKeys: nil)) ?? [] where left.lastPathComponent.hasPrefix("picked-") {
            try? files.removeItem(at: left)
        }
    }

    @concurrent private static func copied(_ url: URL, _ most: Int) async -> String {
        let open = url.startAccessingSecurityScopedResource()
        defer { if open { url.stopAccessingSecurityScopedResource() } }
        let copy = URL.cachesDirectory.appending(path: "picked-\(UUID().uuidString)")
        do {
            let from = try FileHandle(forReadingFrom: url)
            defer { try? from.close() }
            try Data().write(to: copy, options: .completeFileProtection)
            let to = try FileHandle(forWritingTo: copy)
            defer { try? to.close() }
            var left = most + 1
            while left > 0, let bytes = try from.read(upToCount: min(left, 1 << 16)), !bytes.isEmpty {
                try to.write(contentsOf: bytes)
                left -= bytes.count
            }
            return copy.path
        } catch {
            try? FileManager.default.removeItem(at: copy)
            return ""
        }
    }
}
