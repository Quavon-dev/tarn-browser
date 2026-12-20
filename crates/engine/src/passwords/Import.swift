// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import AppKit
import Foundation
import UniformTypeIdentifiers

// Apple's CSV may have quoted newlines in Notes and escaped quotes in passwords.
// Keep one record at a time. Never include a field, filename or parse error in logs.
struct SafariCSV {
    private enum State { case start, unquoted, quoted, closingQuote }
    private var state = State.start
    private var cell = [UInt8]()
    private var row = [String]()
    private var cr = false
    static let maxBytes = 16 * 1024 * 1024
    private var size = 0
    private var prefix = [UInt8]()
    private var delimiter: UInt8?
    private var columns: (count: Int, site: Int, name: Int, password: Int)?
    private(set) var rows = 0
    private(set) var skipped = 0
    typealias Visit = (Login, String) throws -> Void

    mutating func append(_ bytes: Data, visit: Visit) throws {
        size += bytes.count
        guard size <= Self.maxBytes else { throw PasswordFailure.tooLarge }
        for b in bytes {
            if prefix.count < 3 {
                prefix.append(b)
                guard prefix.count == 3 else { continue }
                if prefix != [0xef, 0xbb, 0xbf] {
                    for byte in prefix { try consume(byte, visit) }
                }
            } else {
                try consume(b, visit)
            }
        }
    }

    private mutating func consume(_ byte: UInt8, _ visit: Visit) throws {
        guard byte != 0, cell.count < 256 * 1024, row.count < 64 else { throw PasswordFailure.invalid }
        if cr {
            cr = false
            if byte == 10 { return }
        }
        if state == .quoted {
            if byte == 34 { state = .closingQuote } else { cell.append(byte) }
            return
        }
        if byte == 34 {
            if state == .closingQuote { cell.append(34) } else if state != .start { throw PasswordFailure.invalid }
            state = .quoted
            return
        }
        if delimiter == nil && (byte == 44 || byte == 59 || byte == 9) { delimiter = byte }
        if byte == delimiter {
            try endCell()
            return
        }
        if byte == 10 || byte == 13 {
            cr = byte == 13
            try endRow(visit)
            return
        }
        guard state != .closingQuote else { throw PasswordFailure.invalid }
        state = .unquoted
        cell.append(byte)
    }

    private mutating func endCell() throws {
        guard let value = String(bytes: cell, encoding: .utf8) else { throw PasswordFailure.invalid }
        row.append(value)
        cell.removeAll(keepingCapacity: true)
        state = .start
    }

    private mutating func endRow(_ visit: Visit) throws {
        try endCell()
        defer { row.removeAll(keepingCapacity: true) }
        if row.count == 1 && row[0].isEmpty { return }
        guard let columns else {
            let headings = row.map { $0.lowercased().trimmingCharacters(in: .whitespaces) }
            func column(_ names: [String]) throws -> Int {
                let found = headings.indices.filter { names.contains(headings[$0]) }
                guard found.count == 1 else { throw PasswordFailure.invalid }
                return found[0]
            }
            self.columns = try (
                row.count, column(["url", "website", "сайт", "веб-сайт", "адрес сайта"]),
                column(["username", "user name", "имя пользователя", "логин"]), column(["password", "пароль"])
            )
            return
        }
        rows += 1
        guard rows <= 10000 else { throw PasswordFailure.tooLarge }
        guard row.count == columns.count else { throw PasswordFailure.invalid }
        let secret = row[columns.password]
        guard let login = Login(row[columns.site], row[columns.name]), !secret.isEmpty, secret.utf8.count <= 4096
        else {
            skipped += 1
            return
        }
        try visit(login, secret)
    }

    mutating func finish(visit: Visit) throws {
        guard state != .quoted else { throw PasswordFailure.invalid }
        if state != .start || !row.isEmpty { try endRow(visit) }
        guard columns != nil else { throw PasswordFailure.invalid }
    }
}

struct ImportReport {
    var added = 0
    var existing = 0
    var skipped = 0
    var failed = 0
    var detail: String { "Added \(added)  ·  Existing \(existing)  ·  Skipped \(skipped)  ·  Failed \(failed)" }
}

enum SafariExport {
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
            task.arguments = ["-p", "-C", file.path, "Passwords.csv", "*/Passwords.csv", "Пароли.csv", "*/Пароли.csv"]
            task.environment = ["LANG": "en_US.UTF-8"]
            task.standardInput = FileHandle.nullDevice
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
        var bytes = Data()
        while let chunk = try stream.read(upToCount: 32768), !chunk.isEmpty {
            guard bytes.count <= SafariCSV.maxBytes - chunk.count else { throw PasswordFailure.tooLarge }
            bytes.append(chunk)
        }
        if let unpack {
            unpack.waitUntilExit()
            // Info-ZIP also returns 11 if one of several requested filenames isn't present.
            guard unpack.terminationReason == .exit && [0, 11].contains(unpack.terminationStatus) else {
                throw PasswordFailure.archive
            }
        }
        return bytes
    }

    static func parse(_ bytes: Data, visit: SafariCSV.Visit) throws -> Int {
        var reader = SafariCSV()
        try reader.append(bytes, visit: visit)
        try reader.finish(visit: visit)
        return reader.skipped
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
                Vault.queue.async {
                    var report = ImportReport()
                    do {
                        try vault.requireActive()
                        // Both passes use the same bounded data, even if the file is replaced.
                        let bytes = try snapshot(url)
                        _ = try parse(bytes) { _, _ in }
                        report.skipped = try parse(bytes) { login, password in
                            try vault.requireActive()
                            do {
                                if try vault.save(login, password) { report.added += 1 } else { report.existing += 1 }
                            } catch { report.failed += 1 }
                        }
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
