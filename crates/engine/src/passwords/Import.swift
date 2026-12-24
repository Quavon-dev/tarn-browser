// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import AppKit
import Foundation
import UniformTypeIdentifiers

private final class ExportRows {
    var logins = [(login: Login, password: String)]()
}

struct ImportReport {
    var added = 0
    var existing = 0
    var skipped = 0
    var failed = 0
    var detail: String { "Added \(added)  ·  Existing \(existing)  ·  Skipped \(skipped)  ·  Failed \(failed)" }
}

enum SafariExport {
    static let maxBytes = 16 * 1024 * 1024

    // Read a single CSV stream. A ZIP never gets extracted to a directory.
    static func snapshot(_ file: URL) throws -> Data {
        let attr = try file.resourceValues(forKeys: [.isRegularFileKey, .fileSizeKey])
        guard attr.isRegularFile == true, let count = attr.fileSize, count <= 32 * 1024 * 1024
        else { throw PasswordFailure.tooLarge }
        let stream: FileHandle
        var unpack: Process?
        if file.pathExtension.lowercased() == "zip" {
            let task = Process()
            let pipe = Pipe()
            task.executableURL = URL(fileURLWithPath: "/usr/bin/unzip")
            // As a path, `unzip` would take `[`, `*` and `?` in the name as a pattern.
            task.arguments = ["-p", "-C", "/dev/stdin", "*.csv", "-x", "__MACOSX/*"]
            task.environment = ["LANG": "en_US.UTF-8"]
            task.standardInput = try FileHandle(forReadingFrom: file)
            task.standardError = FileHandle.nullDevice
            task.standardOutput = pipe
            try task.run()
            unpack = task
            stream = pipe.fileHandleForReading
        } else {
            guard file.pathExtension.lowercased() == "csv" else { throw PasswordFailure.invalid }
            stream = try FileHandle(forReadingFrom: file)
        }
        defer {
            try? stream.close()
            if let unpack, unpack.isRunning { unpack.terminate() }
        }
        // One buffer at full size, so no growth or chunk leaves a copy that cannot be wiped.
        var bytes = Data(count: maxBytes + 1)
        var used = 0
        do {
            while true {
                let count = bytes.withUnsafeMutableBytes { Darwin.read(stream.fileDescriptor, $0.baseAddress! + used, $0.count - used) }
                if count < 0 && errno == EINTR { continue }
                guard count >= 0 else { throw PasswordFailure.invalid }
                if count == 0 { break }
                used += count
                guard used <= maxBytes else { throw PasswordFailure.tooLarge }
            }
            if let unpack {
                unpack.waitUntilExit()
                guard unpack.terminationReason == .exit && unpack.terminationStatus == 0 else {
                    throw PasswordFailure.archive
                }
            }
        } catch {
            bytes.resetBytes(in: 0..<used)
            throw error
        }
        bytes.count = used
        return bytes
    }

    static func parse(_ bytes: Data) throws -> (logins: [(login: Login, password: String)], skipped: Int) {
        guard let rule = PasswordRules.export else { throw PasswordFailure.invalid }
        let rows = ExportRows()
        let skipped = bytes.withUnsafeBytes { raw in
            let buffer = raw.bindMemory(to: UInt8.self)
            return rule(buffer.baseAddress, buffer.count, Unmanaged.passUnretained(rows).toOpaque()) { context, key, keyLength, secret, secretLength in
                let key = String(decoding: UnsafeBufferPointer(start: key, count: keyLength), as: UTF8.self)
                let secret = String(decoding: UnsafeBufferPointer(start: secret, count: secretLength), as: UTF8.self)
                guard let login = Login(key: key) else { return }
                Unmanaged<ExportRows>.fromOpaque(context).takeUnretainedValue().logins.append((login, secret))
            }
        }
        guard skipped >= 0 else { throw skipped == -2 ? PasswordFailure.tooLarge : PasswordFailure.invalid }
        return (rows.logins, skipped)
    }

    // Asks before each login, as the profile can change while the earlier ones are written.
    static func store(
        _ logins: [(login: Login, password: String)], into report: inout ImportReport,
        allowed: () -> Bool, save: (Login, String) throws -> Bool
    ) throws {
        for (login, password) in logins {
            guard allowed() else { throw PasswordFailure.refused }
            do {
                if try save(login, password) { report.added += 1 } else { report.existing += 1 }
            } catch { report.failed += 1 }
        }
    }

    @MainActor static func choose(_ vault: Vault) {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.commaSeparatedText, .zip]
        panel.allowsMultipleSelection = false
        panel.canChooseDirectories = false
        panel.title = "Import from Safari"
        panel.message = "Choose a Passwords CSV or Safari ZIP. Existing logins won’t change."
        panel.prompt = "Import"
        panel.begin { response in
            guard response == .OK, !vault.isRetired, let url = panel.url else { return }
            Owner.confirm("Import Safari passwords into this Mac’s Keychain") {
                guard vault.takesImport else {
                    notice(PasswordFailure.refused.message, "Nothing was imported.")
                    return
                }
                Vault.queue.async {
                    var report = ImportReport()
                    do {
                        try vault.requireActive()
                        // The whole file is read and checked before the first login is saved.
                        var bytes = try snapshot(url)
                        defer { bytes.resetBytes(in: 0..<bytes.count) }
                        let export = try parse(bytes)
                        report.skipped = export.skipped
                        try store(
                            export.logins, into: &report,
                            allowed: { !vault.isRetired && DispatchQueue.main.sync { MainActor.assumeIsolated { vault.takesImport } } },
                            save: { try vault.save($0, $1) })
                        let detail = report.detail
                        DispatchQueue.main.async {
                            guard !vault.isRetired else { return }
                            notice(
                                "Password import finished",
                                detail + "\n\nOnly logins and passwords were imported. Remove the unencrypted export when done.")
                        }
                    } catch {
                        let description = (error as? PasswordFailure ?? .invalid).message
                        let detail = report.detail
                        DispatchQueue.main.async {
                            guard !vault.isRetired else { return }
                            notice(description, detail)
                        }
                    }
                }
            }
        }
    }
}
