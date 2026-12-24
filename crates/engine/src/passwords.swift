// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import AppKit
import WebKit

typealias PasswordPolicy = @convention(c) (UnsafeRawPointer, UnsafePointer<CChar>) -> Int32

// A successful LAContext reply can arrive while the system still owns the
// keyboard. Only wait for that handoff, never focus a view on the user's behalf.
@MainActor
enum PasswordReturn {
    enum State { case ready, restoring, invalid }

    static func wait(_ state: () -> State) async -> Bool {
        // Bounded, only after an explicit selection. No timers in idle tabs.
        for delay: UInt64 in [0, 16, 32, 64, 100, 150, 200, 300, 450] {
            if delay > 0 {
                do { try await Task.sleep(nanoseconds: delay * 1_000_000) } catch { return false }
            }
            if Task.isCancelled { return false }
            switch state() {
            case .ready: return true
            case .invalid: return false
            case .restoring: continue
            }
        }
        return false
    }
}

@MainActor
private final class Binding {
    weak var view: WKWebView?
    weak var delegate: AnyObject?
    let vault: Vault
    var palette: Palette
    var documentRevision: UInt64 = 0
    let policy: PasswordPolicy

    init(_ view: WKWebView, _ delegate: AnyObject, _ id: String, _ palette: Palette, _ policy: @escaping PasswordPolicy) {
        self.view = view
        self.delegate = delegate
        self.vault = Vault(id: id)
        self.palette = palette
        self.policy = policy
    }

    func state(_ url: URL, in parent: NSWindow) -> PasswordReturn.State {
        guard !vault.isRetired, let view, let delegate, view.window === parent, parent.isVisible, view.url == url,
            !view.isLoading, !view.isHiddenOrHasHiddenAncestor, view.alphaValue > 0.9,
            view.hasOnlySecureContent,
            url.absoluteString.withCString({ policy(Unmanaged.passUnretained(delegate).toOpaque(), $0) == 1 })
        else { return .invalid }
        if let key = NSApp.keyWindow, key !== parent, key.sheetParent !== parent { return .invalid }
        guard NSApp.isActive, parent.isKeyWindow,
            let responder = parent.firstResponder as? NSView, responder === view || responder.isDescendant(of: view)
        else { return .restoring }
        return .ready
    }

    func permit(_ url: URL) -> Bool {
        guard let parent = view?.window else { return false }
        return state(url, in: parent) == .ready
    }
}

@MainActor
private final class Passwords {
    static var instance: Passwords?
    static var shared: Passwords {
        if let instance { return instance }
        let value = Passwords()
        instance = value
        return value
    }
    func updateColours(_ colours: Palette) {
        guard let items = views.objectEnumerator() else { return }
        for case let binding as Binding in items { binding.palette = colours }
        if menu != nil { close() }
    }
    private let views = NSMapTable<WKWebView, Binding>.weakToStrongObjects()
    private let world = WKContentWorld.world(name: "tarn-local-passwords-v1")
    private var script = ""
    private var observer: Any?
    private var resign: NSObjectProtocol?
    private var menu: PasswordMenu?
    private weak var active: Binding?
    private var revision: UInt64 = 0
    private var authenticating = false

    func bind(_ view: WKWebView, to binding: Binding?, source: UnsafePointer<CChar>) {
        dismiss(view)
        if let binding {
            views.setObject(binding, forKey: view)
            if observer == nil {
                script = String(cString: source)
                // No global input tap, injected form observer, timers or page messaging API.
                observer = NSEvent.addLocalMonitorForEvents(matching: [
                    .leftMouseUp, .leftMouseDown, .rightMouseDown, .scrollWheel, .keyUp, .keyDown,
                ]) { event in
                    MainActor.assumeIsolated { self.event(event) != nil } ? event : nil
                }
                resign = NotificationCenter.default.addObserver(
                    forName: NSWindow.didResignKeyNotification, object: nil, queue: .main
                ) { [weak self] notification in
                    MainActor.assumeIsolated {
                        if let self, notification.object as? NSWindow === self.active?.view?.window, !self.authenticating {
                            self.close()
                        }
                    }
                }
            }
        } else {
            views.removeObject(forKey: view)
            if views.count == 0 {
                if let observer {
                    NSEvent.removeMonitor(observer)
                    self.observer = nil
                }
                if let resign {
                    NotificationCenter.default.removeObserver(resign)
                    self.resign = nil
                }
                script = ""
            }
        }
    }

    func dismiss(_ view: WKWebView) {
        // A same-URL reload must cancel an editor even while AppKit owns focus.
        if let binding = views.object(forKey: view) { binding.documentRevision &+= 1 }
        if active?.view === view { close() }
    }

    func close() {
        revision &+= 1
        menu?.hide()
        menu = nil
        active = nil
        if authenticating {
            Owner.cancel()
            authenticating = false
        }
    }

    // The Fill Password command, for the field that already has the focus.
    func show(_ view: WKWebView) {
        guard let binding = views.object(forKey: view), let parent = view.window else { return }
        close()
        active = binding
        let request = revision
        Task { @MainActor in
            // The command bar hands the keyboard back to the page first.
            let ready = await PasswordReturn.wait {
                guard self.revision == request, let url = view.url else { return .invalid }
                return binding.state(url, in: parent)
            }
            var failure: PasswordFailure?
            if ready, let url = view.url, let origin = Login.canonical(url.absoluteString) {
                failure = await self.inspect(binding, url: url, origin: origin, click: nil, request: request)
            }
            guard self.revision == request, self.menu == nil else { return }
            self.close()
            if let failure {
                notice(failure.message)
                return
            }
            notice("No login field to fill", "Put the cursor in a username or password field on a secure page, then try again.")
        }
    }

    private func event(_ event: NSEvent) -> NSEvent? {
        if let menu, event.window === menu.window { return event }
        switch event.type {
        case .keyDown:
            if let menu {
                if event.keyCode == 53 {
                    close()
                    return nil
                }
                if menu.key(event.keyCode, at: event.timestamp) { return nil }
            }
            if active != nil { close() }
            return event
        case .leftMouseDown, .rightMouseDown, .scrollWheel:
            if active != nil { close() }
            return event
        case .keyUp:
            guard event.keyCode == 48 else { return event }
        case .leftMouseUp:
            guard event.clickCount == 1 else { return event }
        default: return event
        }
        guard let window = event.window, window.isKeyWindow, NSApp.modalWindow == nil,
            event.modifierFlags.intersection([.command, .control, .option]).isEmpty
        else { return event }
        var node = window.firstResponder as? NSView
        while let current = node, !(current is WKWebView) { node = current.superview }
        guard let view = node as? WKWebView, let binding = views.object(forKey: view),
            let url = view.url, binding.permit(url), let origin = Login.canonical(url.absoluteString)
        else { return event }
        let click = event.type == .leftMouseUp ? view.convert(event.locationInWindow, from: nil) : nil
        if let click, !view.bounds.contains(click) { return event }
        close()
        active = binding
        let request = revision
        Task { @MainActor in
            await self.inspect(binding, url: url, origin: origin, click: click, request: request)
        }
        return event
    }

    private func valid(_ binding: Binding, _ url: URL, _ request: UInt64) -> Bool {
        active === binding && revision == request && binding.permit(url)
    }

    // Opens the picker, or tells why it cannot where the reason is not the page.
    @discardableResult
    private func inspect(
        _ binding: Binding, url: URL, origin: String, click: NSPoint?, request: UInt64
    ) async -> PasswordFailure? {
        guard valid(binding, url, request), let view = binding.view, let parent = view.window else { return nil }
        let nonce = UUID().uuidString
        let args = ["origin": origin, "nonce": nonce, "operation": "inspect"]
        guard
            let info = try? await view.callAsyncJavaScript(script, arguments: args, in: nil, contentWorld: world)
                as? [String: NSNumber],
            valid(binding, url, request), let x = info["x"], let y = info["y"], let w = info["w"], let h = info["h"],
            let viewport = info["width"], viewport.doubleValue > 0
        else { return nil }
        let scale = view.bounds.width / viewport.doubleValue
        let top = CGFloat(y.doubleValue) * scale
        let height = CGFloat(h.doubleValue) * scale
        let rect = NSRect(
            x: x.doubleValue * scale, y: view.isFlipped ? top : view.bounds.height - top - height,
            width: w.doubleValue * scale, height: height)
        if let click, !rect.insetBy(dx: -5, dy: -5).contains(click) { return nil }
        let field = parent.convertToScreen(view.convert(rect, to: nil))
        let fresh = info["fresh"]?.boolValue == true
        let needsSecret = info["hasPassword"]?.boolValue == true
        let found: [Login]? = await withCheckedContinuation { done in
            Vault.queue.async { done.resume(returning: try? binding.vault.accounts(origin)) }
        }
        guard valid(binding, url, request) else { return nil }
        guard let logins = found ?? (fresh ? [] : nil) else { return .keychain }
        // The page of this picker, whatever is open in other windows meanwhile.
        let document = binding.documentRevision
        let place: @MainActor () -> PasswordReturn.State = { [weak self, weak binding, weak parent] in
            guard let self, let binding, let parent, binding.documentRevision == document,
                let view = binding.view, self.views.object(forKey: view) === binding
            else { return .invalid }
            return binding.state(url, in: parent)
        }
        let state: @MainActor () -> PasswordReturn.State = { [weak self, weak binding] in
            guard let self, self.revision == request, self.active === binding else { return .invalid }
            return place()
        }
        let stillValid = { state() == .ready }
        let fill: @MainActor (Login, String) async -> Bool = { [weak self, weak view] login, secret in
            guard let self, let view, place() == .ready, login.origin == origin else { return false }
            let values = [
                "origin": origin, "nonce": nonce, "operation": "fill",
                "username": login.name, "secret": needsSecret ? secret : "",
            ]
            let filled = try? await view.callAsyncJavaScript(self.script, arguments: values, in: nil, contentWorld: self.world)
            return (filled as? Bool) == true
        }
        let finish: @MainActor (Login, String) -> Void = { [weak self, weak binding] login, secret in
            guard let self, let binding, stillValid() else { return }
            Task { @MainActor in
                guard stillValid() else { return }
                let filled = await fill(login, secret)
                guard self.revision == request else { return }
                self.close()
                if !filled, binding.permit(url) {
                    notice("AutoFill stopped", "Click the login field again. The page or its fields may have changed.")
                }
            }
        }
        menu = PasswordMenu(
            parent: parent, field: field, origin: origin, accounts: logins, fresh: fresh, colours: binding.palette
        ) { [weak self] index in
            guard let self, stillValid() else { return }
            self.menu?.hide()
            self.menu = nil
            if !logins.indices.contains(index) {
                // The editor outlives this click, and clicks in other windows. Only navigation,
                // hiding the view or disabling AutoFill during editing ends it.
                self.close()
                DispatchQueue.main.async {
                    guard place() == .ready else { return }
                    Editor.edit(
                        vault: binding.vault, on: parent, origin: origin, generate: fresh,
                        valid: { await PasswordReturn.wait(place) }, saved: fill)
                }
                return
            }
            let login = logins[index]
            self.authenticating = true
            let stop: @MainActor () -> Void = { [weak self] in
                guard let self, self.revision == request else { return }
                self.close()
            }
            Owner.confirm("Fill the login for " + login.site, cancelled: stop) {
                Task { @MainActor in
                    guard await PasswordReturn.wait(state), stillValid() else { stop(); return }
                    if !needsSecret {
                        self.authenticating = false
                        finish(login, "")
                        return
                    }
                    // A Keychain access prompt may also take the key window.
                    let password: String? = await withCheckedContinuation { done in
                        Vault.queue.async { done.resume(returning: try? binding.vault.read(login)) }
                    }
                    guard await PasswordReturn.wait(state), stillValid() else { stop(); return }
                    self.authenticating = false
                    guard let password else {
                        stop()
                        notice(PasswordFailure.keychain.message)
                        return
                    }
                    finish(login, password)
                }
            }
        }
        return nil
    }
}

@_cdecl("tarn_passwords_rules")
func givePasswordRules(_ account: @escaping AccountRule, _ export: @escaping ExportRule, _ mayImport: @escaping ImportRule) {
    PasswordRules.account = account
    PasswordRules.export = export
    PasswordRules.mayImport = mayImport
}

@MainActor @_cdecl("tarn_passwords_set")
func setPasswords(
    _ raw: UnsafeRawPointer, _ delegate: UnsafeRawPointer, _ vault: UnsafePointer<CChar>?,
    _ palette: UnsafePointer<Float>?, _ policy: @escaping PasswordPolicy, _ source: UnsafePointer<CChar>
) {
    if vault == nil && Passwords.instance == nil { return }
    let view = Unmanaged<WKWebView>.fromOpaque(raw).takeUnretainedValue()
    var binding: Binding?
    if let vault, let palette {
        binding = Binding(
            view, Unmanaged<AnyObject>.fromOpaque(delegate).takeUnretainedValue(), String(cString: vault), Palette(palette),
            policy)
    }
    Passwords.shared.bind(view, to: binding, source: source)
}

@MainActor @_cdecl("tarn_passwords_dismiss")
func dismissPasswords(_ raw: UnsafeRawPointer) {
    Passwords.instance?.dismiss(Unmanaged<WKWebView>.fromOpaque(raw).takeUnretainedValue())
}

@MainActor @_cdecl("tarn_passwords_show")
func showPasswords(_ raw: UnsafeRawPointer) {
    Passwords.instance?.show(Unmanaged<WKWebView>.fromOpaque(raw).takeUnretainedValue())
}

@MainActor @_cdecl("tarn_passwords_theme")
func themePasswords(_ values: UnsafePointer<Float>) {
    Passwords.instance?.updateColours(Palette(values))
}

@MainActor @_cdecl("tarn_passwords_open")
func openPasswords(_ raw: UnsafePointer<CChar>, _ action: Int32) {
    let vault = Vault(id: String(cString: raw))
    if action == 2 {
        vault.retire()
        return
    }
    DispatchQueue.main.async {
        guard !vault.isRetired else { return }
        switch action {
        case 0: Editor.manage(vault)
        case 1: SafariExport.choose(vault)
        default: break
        }
    }
}

// Called on a background executor. An in-flight save must finish before the purge.
@_cdecl("tarn_passwords_purge")
func purgePasswords(_ raw: UnsafePointer<CChar>) -> Int32 {
    let vault = Vault(id: String(cString: raw))
    return Vault.queue.sync {
        do {
            try vault.remove()
            return 1
        } catch {
            DispatchQueue.main.async {
                notice("Password removal is pending.", "Tarn will retry when it next starts. Check access to this Mac’s Keychain.")
            }
            return 0
        }
    }
}
