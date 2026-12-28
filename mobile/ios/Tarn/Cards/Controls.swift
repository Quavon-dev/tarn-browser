// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import SwiftUI

/// A button of a card.
struct Push: View {
    let label: String
    let secure: Guarded
    var main = false
    var ink: Color?
    let press: () -> Void
    @Environment(\.isEnabled) private var enabled

    var body: some View {
        Button(action: press) {
            Text(label).font(.system(.body, weight: .medium)).multilineTextAlignment(.center)
                .foregroundStyle(main ? secure.onAccent : ink ?? secure.text)
                .padding(.horizontal, 14).padding(.vertical, 8)
                .frame(maxWidth: .infinity, minHeight: 50)
                .background(main ? secure.accent : secure.control, in: .rect(cornerRadius: fit(25)))
                .opacity(enabled ? 1 : 0.45)
        }
        .buttonStyle(Sinks(fades: false))
    }
}

struct Choice: Identifiable {
    let label: String
    let chosen: Bool
    let press: () -> Void
    var id: String { label }
}

/// One of a few, side by side, or below each other where they do not fit.
struct Segments: View {
    let choices: [Choice]
    let look: Look
    var colors: Guarded?

    private var secure: Guarded { colors ?? look.secure }

    var body: some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: 0) { ForEach(choices, content: segment) }
            VStack(spacing: 0) { ForEach(choices, content: segment) }
        }
        .padding(3)
        .background(secure.control, in: .rect(cornerRadius: fit(22)))
    }

    private func segment(_ choice: Choice) -> some View {
        Button(action: choice.press) {
            Text(choice.label).font(.system(.subheadline, weight: choice.chosen ? .semibold : .medium)).fixedSize()
                .foregroundStyle(secure.text)
                .padding(.horizontal, 8)
                .frame(maxWidth: .infinity, minHeight: 44)
                .background {
                    if choice.chosen {
                        RoundedRectangle(cornerRadius: fit(19)).fill(look.light ? secure.site : secure.control).shadow(color: .black.opacity(0.16), radius: 2, y: 1)
                    }
                }
                .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(choice.chosen ? .isSelected : [])
    }
}

/// A glyph on a tile of its own colour.
struct Badge: View {
    let glyph: String
    let tint: Color
    var size: CGFloat = 56

    var body: some View {
        Icon(glyph, size * 0.43).foregroundStyle(tint)
            .frame(width: size, height: size)
            .background(tint.opacity(0.16), in: .rect(cornerRadius: size * 0.29))
    }
}

/// What an allowing answer waits for: the card has stood still in front of the user for a while.
@Observable final class Wait {
    private var about = ""
    private var due: Task<Void, Never>?
    private(set) var ready = false

    /// Starts anew with other content, another place or another front window.
    func stand(_ now: String, _ milliseconds: Int) {
        guard now != about else { return }
        about = now
        ready = false
        due?.cancel()
        due = Task {
            try? await Task.sleep(for: .milliseconds(milliseconds))
            if !Task.isCancelled { ready = true }
        }
    }
}

extension View {
    /// Takes no press yet, and says so.
    func waits(_ held: Bool) -> some View {
        disabled(held).accessibilityValue(held ? Core.shared.phone?.prompts.at.text("waiting") ?? "" : "")
    }
}

/// A card that asks or warns, opaque, and scrolling where it is taller than its place.
struct Card<Content: View>: View {
    let look: Look
    let fill: Color
    let about: String
    let waits: Int
    let wait: Wait
    let tallest: CGFloat
    var inset: CGFloat = 20
    /// What stays in view below what scrolls.
    var foot: AnyView?
    @ViewBuilder let content: Content
    @State private var place = CGRect.zero
    @State private var tall: CGFloat = 0
    @State private var kept: CGFloat = 0
    @Environment(\.scenePhase) private var phase

    var body: some View {
        VStack(spacing: 0) {
            ScrollView {
                VStack(alignment: .leading, spacing: 16) { content }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(inset)
                    .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { tall = $0 }
            }
            .scrollBounceBehavior(.basedOnSize)
            .frame(height: min(tall, max(120, tallest) - kept))
            if let foot { foot.padding(.horizontal, inset).padding(.top, 8).padding(.bottom, 12).onGeometryChange(for: CGFloat.self) { $0.size.height } action: { kept = $0 } }
        }
        .clipShape(.rect(cornerRadius: fit(32)))
        .surface(look, fill, in: .rect(cornerRadius: fit(32)), solid: true)
        .onGeometryChange(for: CGRect.self) { $0.frame(in: .global).integral } action: { place = $0 }
        .onChange(of: "\(about) \(place) \(phase == .active)", initial: true) { wait.stand($1, waits) }
        .accessibilityElement(children: .contain)
    }
}
