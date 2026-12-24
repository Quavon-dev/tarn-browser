// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import AppKit

struct Palette {
    let background, text, muted, accent, selection: NSColor
    let radius, body, small: CGFloat
    init(_ p: UnsafePointer<Float>) {
        func colour(_ i: Int) -> NSColor {
            NSColor(srgbRed: CGFloat(p[i]), green: CGFloat(p[i + 1]), blue: CGFloat(p[i + 2]), alpha: 1)
        }
        background = colour(0)
        text = colour(3)
        muted = colour(6)
        accent = colour(9)
        selection = colour(12)
        radius = CGFloat(p[15])
        body = CGFloat(p[16])
        small = CGFloat(p[17])
    }
}

private final class Suggestion: NSButton {
    var hover: (() -> Void)?
    private let shown = ProcessInfo.processInfo.systemUptime
    func settled(at time: TimeInterval) -> Bool { time - shown >= 0.3 }
    // The second press of a double-click on the page must not pick a row that just appeared.
    override func mouseDown(with event: NSEvent) {
        if settled(at: event.timestamp) { super.mouseDown(with: event) }
    }
    override func hitTest(_ point: NSPoint) -> NSView? {
        frame.contains(point) ? self : nil
    }
    override func mouseEntered(with event: NSEvent) { hover?() }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
}

@MainActor
final class PasswordMenu: NSObject {
    private let panel: NSPanel
    private let colour: Palette
    private var buttons = [Suggestion]()
    private var selected = -1
    private let titles: [String]
    private let choose: (Int) -> Void
    var window: NSWindow { panel }

    init(
        parent: NSWindow, field: NSRect, origin: String, accounts: [Login], fresh: Bool,
        colours: Palette, choose: @escaping (Int) -> Void
    ) {
        self.colour = colours
        self.choose = choose
        let site = String(origin.dropFirst(8))
        titles = accounts.map(\.label) + [fresh ? "Use a strong password…" : "Add a login…"]
        let screen = parent.screen?.visibleFrame ?? parent.frame
        let width = min(max(field.width, 270), 370)
        let row: CGFloat = 34
        let header: CGFloat = 30
        let height = header + CGFloat(min(accounts.count, 5) + 1) * row + 8
        let x = min(max(field.minX, screen.minX + 6), screen.maxX - width - 6)
        let y = field.minY - height - 5 >= screen.minY ? field.minY - height - 5 : field.maxY + 5
        let frame = NSRect(x: x, y: min(y, screen.maxY - height), width: width, height: height)
        panel = NSPanel(contentRect: frame, styleMask: [.nonactivatingPanel, .borderless], backing: .buffered, defer: false)
        super.init()
        panel.isFloatingPanel = false
        panel.becomesKeyOnlyIfNeeded = true
        panel.isOpaque = false
        panel.backgroundColor = .clear
        panel.hidesOnDeactivate = true
        panel.isReleasedWhenClosed = false
        panel.hasShadow = true
        let card = NSView(frame: NSRect(origin: .zero, size: frame.size))
        card.wantsLayer = true
        card.layer?.backgroundColor = colours.background.cgColor
        card.layer?.cornerRadius = colours.radius
        card.layer?.borderWidth = 0.7
        card.layer?.borderColor = colours.muted.withAlphaComponent(0.28).cgColor
        card.layer?.masksToBounds = true
        panel.contentView = card
        let heading = NSTextField(labelWithString: site)
        heading.font = .systemFont(ofSize: colours.small, weight: .medium)
        heading.textColor = colours.muted
        heading.lineBreakMode = .byTruncatingMiddle
        heading.frame = NSRect(x: 14, y: height - 25, width: width - 28, height: 18)
        card.addSubview(heading)
        let scroll = NSScrollView(frame: NSRect(x: 5, y: 5, width: width - 10, height: height - header - 5))
        scroll.drawsBackground = false
        scroll.hasVerticalScroller = accounts.count > 5
        scroll.autohidesScrollers = true
        scroll.scrollerStyle = .overlay
        let rows = NSView(frame: NSRect(x: 0, y: 0, width: width - 10, height: CGFloat(accounts.count + 1) * row))
        for (index, title) in titles.enumerated() {
            let item = Suggestion(
                frame: NSRect(x: 0, y: rows.frame.height - CGFloat(index + 1) * row, width: width - 10, height: row))
            let add = index == accounts.count
            let icon = add ? (fresh ? "wand.and.stars" : "plus") : "key.fill"
            item.tag = index
            item.target = self
            item.action = #selector(pick(_:))
            item.title = ""
            item.isBordered = false
            item.wantsLayer = true
            item.layer?.cornerRadius = min(colours.radius, 8)
            item.setAccessibilityLabel(title)
            item.hover = { [weak self] in self?.select(index) }
            item.addTrackingArea(
                NSTrackingArea(rect: item.bounds, options: [.activeAlways, .mouseEnteredAndExited], owner: item, userInfo: nil))
            let image = NSImageView(frame: NSRect(x: 10, y: 9, width: 16, height: 16))
            image.image = NSImage(systemSymbolName: icon, accessibilityDescription: nil)
            image.contentTintColor = colours.accent
            item.addSubview(image)
            let label = NSTextField(labelWithString: title)
            label.font = .systemFont(ofSize: colours.body, weight: .medium)
            label.lineBreakMode = .byTruncatingMiddle
            label.textColor = colours.text
            label.frame = NSRect(x: 36, y: 6, width: width - 62, height: 21)
            item.addSubview(label)
            rows.addSubview(item)
            buttons.append(item)
        }
        scroll.documentView = rows
        card.addSubview(scroll)
        buttons.first?.scrollToVisible(buttons[0].bounds)
        if parent.isVisible {
            parent.addChildWindow(panel, ordered: .above)
            panel.orderFront(nil)
            let count = fresh && accounts.isEmpty ? "New password" : accounts.count == 1 ? "1 saved login" : "\(accounts.count) saved logins"
            announce("\(count) for \(site). Choose with the up and down arrow keys, then press Return.", from: parent)
        }
    }

    private func select(_ i: Int) {
        if buttons.indices.contains(selected) { buttons[selected].layer?.backgroundColor = nil }
        selected = i
        buttons[i].layer?.backgroundColor = colour.selection.cgColor
    }
    func key(_ code: UInt16, at time: TimeInterval) -> Bool {
        if code == 125 || code == 126 {
            let next =
                selected == -1
                ? (code == 125 ? 0 : buttons.count - 1) : (selected + (code == 125 ? 1 : -1) + buttons.count) % buttons.count
            select(next)
            buttons[next].scrollToVisible(buttons[next].bounds)
            if let parent = panel.parent { announce(titles[next], from: parent) }
            return true
        }
        if code == 36 && selected >= 0 {
            if buttons[selected].settled(at: time) { choose(selected) }
            return true
        }
        return false
    }
    @objc private func pick(_ sender: NSButton) { choose(sender.tag) }
    func hide() {
        panel.parent?.removeChildWindow(panel)
        panel.orderOut(nil)
    }
}

@MainActor
enum Editor {
    static func generate() -> String {
        let alphabet = Array("ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789!@#$%_-")
        var rng = SystemRandomNumberGenerator()
        return String((0..<24).map { _ in alphabet.randomElement(using: &rng)! })
    }

    // Only the native editor receives new credentials. No password is read back from a page.
    static func edit(
        vault: Vault, on parent: NSWindow? = nil, origin: String? = nil, existing: Login? = nil, generate: Bool = false,
        valid: @escaping @MainActor () async -> Bool = { true }, saved: @escaping @MainActor (Login, String) async -> Bool = { _, _ in true },
        refused: String = "The page or profile changed. Click the field again."
    ) {
        let dialog = NSAlert()
        guard !vault.isRetired else { return }
        dialog.messageText = existing == nil ? "Save login" : "Update password"
        dialog.addButton(withTitle: "Save")
        dialog.addButton(withTitle: "Cancel")
        let site = NSTextField(string: existing?.origin ?? origin ?? "")
        site.placeholderString = "https://example.com"
        site.isEditable = existing == nil && origin == nil
        let name = NSTextField(string: existing?.name ?? "")
        name.placeholderString = "Username or email"
        name.isEditable = existing == nil
        let secret = NSSecureTextField(frame: .zero)
        secret.placeholderString = "Password"
        if generate { secret.stringValue = self.generate() }
        let box = NSStackView(views: [site, name, secret])
        box.orientation = .vertical
        box.spacing = 8
        for input in [site, name, secret] { input.widthAnchor.constraint(equalToConstant: 320).isActive = true }
        box.frame.size = box.fittingSize
        dialog.accessoryView = box
        dialog.window.initialFirstResponder = site.isEditable ? site : (name.isEditable ? name : secret)
        present(dialog, on: parent) { response in
            let password = secret.stringValue
            secret.stringValue = ""
            guard response == .alertFirstButtonReturn else { return }
            guard let login = Login(site.stringValue, name.stringValue),
                origin == nil || origin == login.origin, !password.isEmpty, password.utf8.count <= 4096
            else {
                notice("Check the HTTPS site and password.")
                return
            }
            save(login, password, in: vault, replace: existing != nil, valid: valid, saved: saved, refused: refused)
        }
    }

    private static func save(
        _ login: Login, _ password: String, in vault: Vault, replace: Bool,
        valid: @escaping @MainActor () async -> Bool, saved: @escaping @MainActor (Login, String) async -> Bool, refused: String
    ) {
        let changed: @MainActor () -> Void = { notice("Login not saved", refused) }
        Task { @MainActor in
            guard !vault.isRetired else { return }
            guard await valid() else { changed(); return }
            Owner.confirm("Save a password for " + login.site) {
                Task { @MainActor in
                    guard !vault.isRetired else { return }
                    guard await valid() else { changed(); return }
                    let success: Bool? = await withCheckedContinuation { done in
                        Vault.queue.async { done.resume(returning: try? vault.save(login, password, replace: replace)) }
                    }
                    guard !vault.isRetired else { return }
                    guard success != nil else {
                        notice(PasswordFailure.keychain.message)
                        return
                    }
                    guard success == true else {
                        notice("Already saved. Choose Manage to update it.")
                        return
                    }
                    if await valid(), await saved(login, password) { return }
                    notice("Login saved, but not filled", "Click the login field again and choose it from the list.")
                }
            }
        }
    }

    enum Action: String { case update = "Update…", delete = "Delete…", add = "Add…" }

    static func actions(saved: Bool, writable: Bool) -> [Action] {
        (saved && writable ? [.update] : []) + (saved ? [.delete] : []) + (writable ? [.add] : [])
    }

    static func manage(_ vault: Vault) {
        Owner.confirm("Manage saved passwords") {
            Vault.queue.async {
                let accounts = try? vault.accounts()
                DispatchQueue.main.async {
                    guard !vault.isRetired else { return }
                    guard let accounts else {
                        notice(PasswordFailure.keychain.message)
                        return
                    }
                    let dialog = NSAlert()
                    dialog.messageText = "Passwords"
                    let writable = vault.takesImport
                    let refused = "This profile takes no new logins now."
                    if !writable { dialog.informativeText = refused + " Saved ones can be deleted." }
                    let list = NSPopUpButton(frame: NSRect(x: 0, y: 0, width: 350, height: 28))
                    if !accounts.isEmpty {
                        // addItems(withTitles:) drops equal titles, which would shift the rows.
                        for login in accounts {
                            list.menu?.addItem(withTitle: login.site + "   ·   " + login.label, action: nil, keyEquivalent: "")
                        }
                        list.selectItem(at: 0)
                        dialog.accessoryView = list
                    }
                    let actions = Self.actions(saved: !accounts.isEmpty, writable: writable)
                    for action in actions { dialog.addButton(withTitle: action.rawValue) }
                    dialog.addButton(withTitle: "Done").keyEquivalent = "\u{1b}"
                    present(dialog) { response in
                        guard !vault.isRetired else { return }
                        let button = response.rawValue - NSApplication.ModalResponse.alertFirstButtonReturn.rawValue
                        guard actions.indices.contains(button) else { return }
                        let valid: @MainActor () async -> Bool = { vault.takesImport }
                        if actions[button] == .add {
                            edit(vault: vault, valid: valid, refused: refused)
                            return
                        }
                        guard accounts.indices.contains(list.indexOfSelectedItem) else { return }
                        let login = accounts[list.indexOfSelectedItem]
                        if actions[button] == .update { edit(vault: vault, existing: login, valid: valid, refused: refused) }
                        if actions[button] == .delete { delete(login, from: vault) }
                    }
                }
            }
        }
    }

    private static func delete(_ login: Login, from vault: Vault) {
        let confirm = NSAlert()
        confirm.messageText = "Delete login for " + login.site + "?"
        confirm.informativeText = login.label
        confirm.addButton(withTitle: "Cancel")
        confirm.addButton(withTitle: "Delete").hasDestructiveAction = true
        present(confirm) { response in
            guard response == .alertSecondButtonReturn else { return }
            Vault.queue.async {
                do { try vault.remove(login) } catch {
                    DispatchQueue.main.async { notice(PasswordFailure.keychain.message) }
                }
            }
        }
    }
}
