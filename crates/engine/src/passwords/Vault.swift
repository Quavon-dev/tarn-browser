// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import AppKit
import LocalAuthentication
import Security

struct Login: Hashable {
    let origin: String
    let name: String
    var key: String { origin + " " + name }
    var site: String { String(origin.dropFirst(8)) }
    var label: String { name.isEmpty ? "Password" : name }

    static func canonical(_ value: String) -> String? {
        guard value.utf8.count <= 8192, !value.contains("\\"),
            !value.unicodeScalars.contains(where: CharacterSet.controlCharacters.contains),
            let url = URL(string: value), url.scheme?.lowercased() == "https",
            url.user == nil, url.password == nil, var host = url.host?.lowercased(),
            !host.isEmpty, host.utf8.count <= 253, !host.hasSuffix("."),
            host.utf8.allSatisfy({ (97...122).contains($0) || (48...57).contains($0) || [45, 46, 58, 91, 93].contains($0) })
        else { return nil }
        if let port = url.port, port != 443 {
            guard (1...65535).contains(port) else { return nil }
            host += ":\(port)"
        }
        return "https://" + host
    }

    init?(_ site: String, _ username: String) {
        guard let origin = Self.canonical(site), username.utf8.count <= 512,
            !username.unicodeScalars.contains(where: {
                CharacterSet.controlCharacters.contains($0) || $0.properties.isBidiControl || CharacterSet.newlines.contains($0)
            })
        else { return nil }
        self.origin = origin
        name = username
    }
    init?(key: String) {
        guard let i = key.firstIndex(of: " ") else { return nil }
        self.init(String(key[..<i]), String(key[key.index(after: i)...]))
        guard self.key == key else { return nil }
    }
}

enum PasswordFailure: Error {
    case keychain, invalid, tooLarge, archive, cancelled
    var message: String {
        switch self {
        case .keychain: return "Could not access this Mac’s Keychain."
        case .invalid: return "Choose a password export from Safari or Passwords."
        case .tooLarge: return "This export is too large."
        case .archive: return "Could not open Passwords.csv in the ZIP file."
        case .cancelled: return "Cancelled."
        }
    }
}

// Revocation happens on the main thread, before the queued purge. A file panel,
// owner prompt or editor can outlive its profile. All copies share this check.
private final class RetiredVaults: @unchecked Sendable {
    private let lock = NSLock()
    private var ids = Set<String>()

    func insert(_ id: String) {
        lock.lock()
        defer { lock.unlock() }
        ids.insert(id)
    }

    func contains(_ id: String) -> Bool {
        lock.lock()
        defer { lock.unlock() }
        return ids.contains(id)
    }
}

// One service per saved profile in the login Keychain. No synchronisable items or
// shared access groups. Only the native selection path asks for kSecReturnData.
struct Vault {
    static let queue = DispatchQueue(label: "tarn.passwords", qos: .userInitiated)
    private static let retired = RetiredVaults()
    let id: String
    var isRetired: Bool { Self.retired.contains(id) }

    func retire() { Self.retired.insert(id) }

    func requireActive() throws {
        if isRetired { throw PasswordFailure.cancelled }
    }

    private var query: [CFString: Any] {
        [
            kSecClass: kSecClassGenericPassword, kSecAttrService: "local.tarn.passwords.v1." + id,
            kSecUseDataProtectionKeychain: false,
        ]
    }
    func accounts(_ origin: String? = nil) throws -> [Login] {
        try requireActive()
        var q = query
        // Filter by origin in the Keychain too. A field click should not cost
        // an allocation per saved login in a large imported profile.
        if let origin { q[kSecAttrLabel] = "Tarn · " + origin.dropFirst(8) }
        q[kSecMatchLimit] = kSecMatchLimitAll
        q[kSecReturnAttributes] = true
        var item: CFTypeRef?
        let status = SecItemCopyMatching(q as CFDictionary, &item)
        if status == errSecItemNotFound { return [] }
        guard status == errSecSuccess, let rows = item as? [[CFString: Any]] else { throw PasswordFailure.keychain }
        return rows.compactMap { row -> Login? in
            guard let value = row[kSecAttrAccount] as? String,
                origin == nil || value.hasPrefix((origin ?? "") + " "),
                let login = Login(key: value), origin == nil || origin == login.origin
            else { return nil }
            return login
        }.sorted { $0.key.localizedStandardCompare($1.key) == .orderedAscending }
    }
    func read(_ login: Login) throws -> String {
        try requireActive()
        var q = query
        q[kSecAttrAccount] = login.key
        q[kSecReturnData] = true
        q[kSecMatchLimit] = kSecMatchLimitOne
        var item: CFTypeRef?
        guard SecItemCopyMatching(q as CFDictionary, &item) == errSecSuccess, let value = item as? Data,
            value.count <= 4096, let password = String(data: value, encoding: .utf8), !password.isEmpty
        else { throw PasswordFailure.keychain }
        return password
    }
    func save(_ login: Login, _ password: String, replace: Bool = false) throws -> Bool {
        try requireActive()
        guard !password.isEmpty, password.utf8.count <= 4096 else { throw PasswordFailure.invalid }
        var q = query
        q[kSecAttrAccount] = login.key
        let value = Data(password.utf8)
        if replace {
            guard SecItemUpdate(q as CFDictionary, [kSecValueData: value] as CFDictionary) == errSecSuccess
            else { throw PasswordFailure.keychain }
            return true
        }
        q[kSecValueData] = value
        q[kSecAttrLabel] = "Tarn · " + login.site
        let status = SecItemAdd(q as CFDictionary, nil)
        if status == errSecDuplicateItem { return false }
        guard status == errSecSuccess else { throw PasswordFailure.keychain }
        return true
    }
    func remove(_ login: Login? = nil) throws {
        var q = query
        if let login {
            try requireActive()
            q[kSecAttrAccount] = login.key
        } else {
            guard isRetired else { throw PasswordFailure.cancelled }
            q[kSecMatchLimit] = kSecMatchLimitAll
        }
        let status = SecItemDelete(q as CFDictionary)
        guard status == errSecSuccess || status == errSecItemNotFound else { throw PasswordFailure.keychain }
    }
}

@MainActor
enum Owner {
    static var prompt: LAContext?
    static var request = UUID()
    static func confirm(
        _ reason: String, cancelled: @escaping @MainActor () -> Void = {}, then: @escaping @MainActor () -> Void
    ) {
        guard prompt == nil else { cancelled(); return }
        let auth = LAContext()
        auth.touchIDAuthenticationAllowableReuseDuration = 0
        guard auth.canEvaluatePolicy(.deviceOwnerAuthentication, error: nil) else {
            cancelled()
            notice("Set up Touch ID or a login password first.")
            return
        }
        let token = UUID()
        request = token
        prompt = auth
        auth.evaluatePolicy(.deviceOwnerAuthentication, localizedReason: reason) { ok, _ in
            DispatchQueue.main.async {
                guard request == token, let auth = prompt else { return }
                prompt = nil
                auth.invalidate()
                if ok { then() } else { cancelled() }
            }
        }
    }
    static func cancel() {
        prompt?.invalidate()
        prompt = nil
    }
}

@MainActor
func notice(_ message: String, _ detail: String = "") {
    let alert = NSAlert()
    alert.messageText = message
    alert.informativeText = detail
    alert.runModal()
}
