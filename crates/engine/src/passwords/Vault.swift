// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import AppKit
import LocalAuthentication
import Security

typealias AccountRule = @convention(c) (UnsafePointer<UInt8>?, Int, UnsafePointer<UInt8>?, Int, UnsafeMutablePointer<UInt8>?, Int) -> Int
typealias ExportRow = @convention(c) (UnsafeMutableRawPointer, UnsafePointer<UInt8>, Int, UnsafePointer<UInt8>, Int) -> Void
typealias ExportRule = @convention(c) (UnsafePointer<UInt8>?, Int, UnsafeMutableRawPointer, ExportRow) -> Int
typealias ImportRule = @convention(c) (UnsafePointer<CChar>) -> Int32

// The shared rules in `engine::logins`, set before the first vault opens. Without them nothing
// is a login.
enum PasswordRules {
    static var account: AccountRule?
    static var export: ExportRule?
    // Whether the vault's profile still takes imported logins. Asked on the main thread.
    static var mayImport: ImportRule?
}

struct Login: Hashable {
    let origin: String
    let name: String
    var key: String { origin + " " + name }
    var site: String { String(origin.dropFirst(8)) }
    var label: String { name.isEmpty ? "Password" : name }

    static func canonical(_ address: String) -> String? { Login(address, "")?.origin }

    init?(_ site: String, _ username: String) {
        guard let rule = PasswordRules.account else { return nil }
        let site = Array(site.utf8)
        let name = Array(username.utf8)
        var out = [UInt8](repeating: 0, count: 1024)
        let length = rule(site, site.count, name, name.count, &out, out.count)
        guard length > 0, let key = String(bytes: out[..<length], encoding: .utf8), let space = key.utf8.firstIndex(of: 32)
        else { return nil }
        self.origin = String(key[..<space])
        self.name = String(key[key.utf8.index(after: space)...])
    }
    init?(key: String) {
        guard let space = key.utf8.firstIndex(of: 32) else { return nil }
        self.init(String(key[..<space]), String(key[key.utf8.index(after: space)...]))
        guard self.key == key else { return nil }
    }
}

enum PasswordFailure: Error {
    case keychain, invalid, tooLarge, archive, cancelled, refused
    var message: String {
        switch self {
        case .keychain: return "Could not access this Mac’s Keychain."
        case .invalid: return "Choose a password export from Safari or Passwords."
        case .tooLarge: return "This export is too large."
        case .archive: return "Could not read a password file in the ZIP file."
        case .cancelled: return "Cancelled."
        case .refused: return "This profile no longer takes imported passwords."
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
    // The main thread never waits for this queue: an import asks it whether to go on.
    static let queue = DispatchQueue(label: "tarn.passwords", qos: .userInitiated)
    private static let retired = RetiredVaults()
    let id: String
    var isRetired: Bool { Self.retired.contains(id) }

    func retire() { Self.retired.insert(id) }

    @MainActor var takesImport: Bool {
        guard let rule = PasswordRules.mayImport else { return false }
        return id.withCString { rule($0) == 1 }
    }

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

// VoiceOver keeps its place on the page, so it is told what the picker shows.
@MainActor
func announce(_ text: String, from window: NSWindow) {
    NSAccessibility.post(
        element: window, notification: .announcementRequested,
        userInfo: [.announcement: text, .priority: NSAccessibilityPriorityLevel.high.rawValue])
}

// A sheet holds its own window only. With no window open there is none to hold up.
@MainActor
func present(
    _ alert: NSAlert, on parent: NSWindow? = nil, then: @escaping @MainActor (NSApplication.ModalResponse) -> Void = { _ in }
) {
    let front = parent ?? NSApp.keyWindow ?? NSApp.mainWindow ?? NSApp.orderedWindows.first { $0.isVisible && $0.canBecomeMain }
    guard let window = front?.sheetParent ?? front else {
        then(alert.runModal())
        return
    }
    alert.beginSheetModal(for: window) { response in
        alert.window.orderOut(nil)
        then(response)
    }
}

@MainActor
func notice(_ message: String, _ detail: String = "") {
    let alert = NSAlert()
    alert.messageText = message
    alert.informativeText = detail
    present(alert)
}
