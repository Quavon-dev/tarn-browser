// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import GameController
import SwiftUI

/// The keys Tarn takes from a hardware keyboard, as the user set them; holding ⌘ lists them. What each does is the core's.
struct Keys: Commands {
    let keys: [JSON]

    var body: some Commands {
        let state = Core.shared.phone
        let over = state?.field != nil || Core.shared.screen != "page" || state?.prompts.at.shown("card") != nil || state?.prompts.at.shown("sheet") != nil
        CommandGroup(replacing: .undoRedo) {
            Button("Undo") { if !typed({ $0.canUndo }, { $0.undo() }) { press("cmd+z") } }.keyboardShortcut("z")
            Button("Redo") { _ = typed({ $0.canRedo }, { $0.redo() }) }.keyboardShortcut("z", modifiers: [.command, .shift])
        }
        CommandMenu("Tarn") {
            ForEach(keys.indices, id: \.self) { at in
                if let shortcut = Self.shortcut(keys[at].text("keys")) { Button(keys[at].text("label")) { press(keys[at].text("keys")) }.keyboardShortcut(shortcut) }
            }
            // Else it belongs to the page.
            if over { Button("Back", action: back).keyboardShortcut(.escape, modifiers: []) }
        }
    }

    private static let held: [String: [GCKeyCode]] = ["cmd": [.leftGUI, .rightGUI], "ctrl": [.leftControl, .rightControl], "alt": [.leftAlt, .rightAlt]]

    private func press(_ keys: String) {
        guard Core.shared.call(command("key", ["keys": keys])) as? String == "held" else { return }
        let held = Self.held.filter { keys.contains($0.key) }.flatMap(\.value)
        // The phone shows no cards to go through while the key is held.
        guard Core.shared.phone?.tablet != nil, let board = GCKeyboard.coalesced?.keyboardInput, held.contains(where: { board.button(forKeyCode: $0)?.isPressed == true }) else { return _ = Core.shared.call(command("switch")) }
        board.keyChangedHandler = { board, _, key, down in
            if key == .escape, down {
                board.keyChangedHandler = nil
                Core.shared.call(command("key", ["keys": "escape"]))
                return
            }
            if held.contains(where: { board.button(forKeyCode: $0)?.isPressed == true }) { return }
            board.keyChangedHandler = nil
            Core.shared.call(command("switch"))
        }
    }

    /// Undo belongs to the text field or the page that has the keyboard, as long as it has something to undo.
    private func typed(_ can: (UndoManager) -> Bool, _ act: (UndoManager) -> Void) -> Bool {
        let front = Responding.first
        if let own = front?.undoManager, can(own) {
            act(own)
            return true
        }
        return front is UITextField || front is UITextView
    }

    private func back() {
        if Core.shared.call(command("back")) as? String == "screen" { Core.shared.stops.isEmpty ? Core.shared.leave() : Core.shared.turnBack() }
    }

    private static func shortcut(_ keys: String) -> KeyboardShortcut? {
        let plus = keys.hasSuffix("++")
        let parts = (plus ? String(keys.dropLast(2)) : keys).split(separator: "+").map(String.init)
        let name = plus ? "+" : parts.last ?? ""
        let named: [String: KeyEquivalent] = [
            "left": .leftArrow, "right": .rightArrow, "up": .upArrow, "down": .downArrow, "tab": .tab, "enter": .return, "return": .return, "space": .space, "escape": .escape,
            "backspace": .delete, "delete": .deleteForward, "home": .home, "end": .end, "pageup": .pageUp, "pagedown": .pageDown,
        ]
        guard let key = named[name] ?? (name.count == 1 ? name.first.map { KeyEquivalent($0) } : nil) else { return nil }
        let held: [String: EventModifiers] = ["cmd": .command, "ctrl": .control, "alt": .option, "shift": .shift]
        return KeyboardShortcut(key, modifiers: parts.compactMap { held[$0] }.reduce([]) { $0.union($1) })
    }
}

private extension UIResponder {
    @objc func respond() { Responding.first = self }
}

/// What the keyboard writes to.
private enum Responding {
    private weak static var found: UIResponder?

    static var first: UIResponder? {
        get {
            found = nil
            UIApplication.shared.sendAction(#selector(UIResponder.respond), to: nil, from: nil, for: nil)
            return found
        }
        set { found = newValue }
    }
}
