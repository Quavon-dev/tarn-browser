// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import SwiftUI

/// A surface on its way from the button at `from` to its place at `to`, and what is on it.
struct Grown<Content: View>: View, Animatable {
    let look: Look
    let from, to: CGRect
    let origin: String?
    var corner: CGFloat = 32
    let still: Bool
    var presence: CGFloat
    let content: Content

    var animatableData: CGFloat {
        get { presence }
        set { presence = newValue }
    }

    var body: some View {
        let at = still ? 1 : presence
        let mix = { (a: CGFloat, b: CGFloat) in a + (b - a) * at }
        let size = CGSize(width: max(0, mix(from.width, to.width)), height: max(0, mix(from.height, to.height)))
        let shape = RoundedRectangle(cornerRadius: min(size.height / 2, mix(24, corner)), style: .continuous)
        content
            .frame(width: to.width, height: to.height)
            .opacity(still ? 1 : part(presence, 0.35, 0.9))
            .frame(width: size.width, height: size.height, alignment: .top)
            .overlay {
                if let origin, !still { Icon(origin, 20).foregroundStyle(look.text).opacity(1 - part(presence, 0, 0.3)) }
            }
            .clipShape(shape)
            .surface(look, look.card, in: shape)
            .opacity(still ? presence : origin == nil ? part(presence, 0, 0.12) : 1)
            .position(x: mix(from.midX, to.midX), y: mix(from.midY, to.midY))
    }
}

/// The field for a new tab or the page's address, with what matches below it.
struct Sheet: View {
    let look: Look
    let field: Entry
    let open: Bool
    let from: CGRect
    let plus, still: Bool
    /// What the keyboard leaves of the screen.
    let room: CGSize
    let top: CGFloat
    let presence: CGFloat
    let close: () -> Void
    @State private var down: CGFloat = 0
    @ScaledMetric private var tall: CGFloat = 284

    var body: some View {
        let width = min(room.width - 16, 560)
        let height = min(max(284, tall), room.height - top - 16)
        let rest = CGRect(x: (room.width - width) / 2, y: room.height - 8 - height + down, width: width, height: height)
        Grown(look: look, from: from, to: rest, origin: plus ? "plus" : nil, still: still, presence: presence, content: content)
            .accessibilityElement(children: .contain)
            .accessibilityLabel(field.new ? "New Tab" : "Address")
            .accessibilityAddTraits(.isModal)
            .accessibilityAction(.escape, close)
            .onChange(of: open) { if open { down = 0 } }
    }

    private var content: some View {
        VStack(spacing: 0) {
            Grabber(look: look, down: $down, still: still, close: close)
            box
            if field.rejected > 0 {
                Text(field.rejection).font(.footnote).foregroundStyle(look.error)
                    .padding(.horizontal, 12).padding(.vertical, 5)
                    .background(look.chip, in: .rect(cornerRadius: fit(12)))
                    .padding(.top, 6)
            }
            ScrollView {
                VStack(spacing: 0) {
                    if !field.tiles.isEmpty {
                        Links(sites: field.tiles, look: look, ink: look.text, size: 54, corner: 14, gap: 6, shaded: false).padding(.top, 18).padding(.bottom, 12)
                    }
                    ForEach(field.rows) { site in
                        if site.id > 0 { look.hairline.frame(height: 0.5) }
                        row(site)
                    }
                }
                .padding(.bottom, 10)
            }
            .scrollBounceBehavior(.basedOnSize)
        }
        .padding(.horizontal, 14)
    }

    private var box: some View {
        HStack(spacing: 10) {
            Icon("search", 20).foregroundStyle(look.text)
            Input(field: field, look: look, open: open, close: close)
            if !field.typed.isEmpty {
                button("close", "Clear") { Core.shared.call(command("type", ["text": ""])) }
            } else if field.editable {
                button("pencil", "Edit This Address") { Core.shared.call(command("editUrl")) }
            }
        }
        .padding(.leading, 16)
        .frame(height: 48)
        .background { SearchEffect(look: look, corner: 24).clipShape(.capsule) }
        .background(look.field, in: .capsule)
        .overlay(Capsule().strokeBorder(.white.opacity(look.light ? 0.82 : 0.24), lineWidth: 0.5))
        .modifier(Shake(at: CGFloat(field.rejected)))
        .animation(still ? nil : .linear(duration: 0.24), value: field.rejected)
    }

    private func button(_ icon: String, _ name: String, _ act: @escaping () -> Void) -> some View {
        Button(action: act) { Icon(icon, 17).foregroundStyle(look.text).frame(width: 48, height: 48) }.buttonStyle(Sinks()).accessibilityLabel(name)
    }

    /// The path of an address gives way before its host does. Other words, as a title's, stay in one piece.
    @ViewBuilder private func address(_ address: String) -> some View {
        if address.contains(" ") { Text(address) } else { parts(address) }
    }

    private func parts(_ address: String) -> some View {
        let after = address.range(of: "://")?.upperBound ?? address.startIndex
        let end = address[after...].firstIndex(of: "/") ?? address.endIndex
        return HStack(spacing: 0) {
            Text(address[..<end]).keepsEnd(of: String(address[after..<end])).layoutPriority(1)
            Text(address[end...])
        }
    }

    private func row(_ site: Site) -> some View {
        Button(action: site.open) {
            HStack(spacing: 13) {
                SiteIcon(site: site, look: look, size: 34, corner: 9)
                VStack(alignment: .leading, spacing: 1) {
                    address(site.title).font(.subheadline).foregroundStyle(look.text)
                    if !site.detail.isEmpty { address(site.detail).font(.footnote).foregroundStyle(look.muted) }
                }
                .lineLimit(1)
                Spacer(minLength: 0)
                Icon("chevron-right", 16).foregroundStyle(look.muted)
            }
            .padding(.horizontal, 6)
            .frame(minHeight: 60)
        }
        .buttonStyle(Sinks())
    }

}

struct Shake: GeometryEffect {
    var at: CGFloat

    var animatableData: CGFloat {
        get { at }
        set { at = newValue }
    }

    func effectValue(size _: CGSize) -> ProjectionTransform {
        ProjectionTransform(CGAffineTransform(translationX: 8 * sin(at * 4 * .pi), y: 0))
    }
}

/// The text of the field. The core's completion shows after it and is no part of it until it is opened.
struct Input: UIViewRepresentable {
    let field: Entry
    let look: Look
    let open: Bool
    let close: () -> Void
    var hint: String?
    var keys: Steps?

    /// What the arrows and Return do in a list beneath the field.
    struct Steps {
        let step: (Int) -> Void
        let enter: () -> Void
    }

    final class Box: UITextField, UITextFieldDelegate {
        var close: () -> Void = {}
        var keys: Steps?
        /// Glass made anew while the field closes makes it anew too.
        var open = true
        let rest = UILabel()

        override func layoutSubviews() {
            super.layoutSubviews()
            let end = caretRect(for: endOfDocument)
            rest.frame = CGRect(x: end.minX, y: 0, width: max(0, bounds.width - end.minX), height: bounds.height)
            rest.isHidden = offset(from: endOfDocument, to: selectedTextRange?.end ?? endOfDocument) != 0
        }

        /// The first delete takes the completion away, the next one a letter.
        override func deleteBackward() {
            if rest.text?.isEmpty == false, !rest.isHidden { edited() } else { super.deleteBackward() }
        }

        override func didMoveToWindow() {
            super.didMoveToWindow()
            if window != nil, open { becomeFirstResponder() }
        }

        override var keyCommands: [UIKeyCommand]? {
            let steps = keys == nil ? [] : [(UIKeyCommand.inputUpArrow, #selector(up)), (UIKeyCommand.inputDownArrow, #selector(down))]
            return ([(UIKeyCommand.inputEscape, #selector(escape))] + steps).map { input, act in
                let key = UIKeyCommand(input: input, modifierFlags: [], action: act)
                key.wantsPriorityOverSystemBehavior = true
                return key
            }
        }

        @objc func up() { keys?.step(-1) }
        @objc func down() { keys?.step(1) }

        @objc func escape() { close() }

        @objc func edited() {
            // Text still being composed is no address yet, and a completion would end the composing.
            if markedTextRange == nil { Core.shared.call(command("type", ["text": text ?? ""])) }
        }

        func textFieldShouldReturn(_: UITextField) -> Bool {
            if let keys { keys.enter() } else { Core.shared.call(command("go")) }
            return false
        }
    }

    func makeUIView(context _: Context) -> Box {
        let box = Box()
        box.delegate = box
        box.addTarget(box, action: #selector(Box.edited), for: .editingChanged)
        box.font = UIFontMetrics(forTextStyle: .body).scaledFont(for: .systemFont(ofSize: 17), maximumPointSize: 34)
        (box.autocorrectionType, box.spellCheckingType, box.autocapitalizationType) = (.no, .no, .none)
        (box.smartQuotesType, box.smartDashesType, box.smartInsertDeleteType, box.inlinePredictionType) = (.no, .no, .no, .no)
        (box.keyboardType, box.returnKeyType) = (.webSearch, .go)
        box.rest.font = box.font
        (box.adjustsFontForContentSizeCategory, box.rest.adjustsFontForContentSizeCategory) = (true, true)
        box.rest.isAccessibilityElement = false
        box.addSubview(box.rest)
        box.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        return box
    }

    func updateUIView(_ box: Box, context _: Context) {
        (box.close, box.keys, box.open) = (close, keys, open)
        box.textColor = UIColor(look.text)
        box.tintColor = UIColor(look.accent)
        box.attributedPlaceholder = NSAttributedString(string: hint ?? field.hint, attributes: [.foregroundColor: UIColor(look.muted)])
        if !open { box.resignFirstResponder() }
        guard box.markedTextRange == nil else { return }
        if box.text != field.typed { box.text = field.typed }
        box.rest.text = String(field.text.dropFirst(field.typed.count))
        box.rest.lineBreakMode = field.text.contains("/") ? .byTruncatingTail : .byTruncatingHead
        box.rest.textColor = UIColor(look.muted).withAlphaComponent(0.6)
        box.accessibilityValue = field.text
        box.setNeedsLayout()
    }
}
