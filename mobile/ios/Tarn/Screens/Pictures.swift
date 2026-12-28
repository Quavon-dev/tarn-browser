// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import SwiftUI

/// A theme as the start page looks in it: its own lake, tiles and bar.
struct ThemeCard: View {
    let card: JSON
    let look: Look
    let press: () -> Void
    @State private var lake = ""

    var body: some View {
        let (chosen, text, bar) = (card.on("chosen"), card.color("text"), card.color("bar"))
        let accent = card.words("accent").map(Color.init(hex:)) ?? text
        let edge = card.words("edge").map(Color.init(hex:)) ?? look.hairline
        let tags = [card.text("badge"), card.text("tags")].filter { !$0.isEmpty }
        Button(action: press) {
            VStack(alignment: .leading, spacing: 4) {
                card.color("ground").overlay { if !lake.isEmpty { Drawn(svg: lake) } }
                    .aspectRatio(1.6, contentMode: .fit)
                    .overlay {
                        HStack(spacing: 6) { ForEach(Array([accent, text, accent.opacity(0.7), text.opacity(0.7)].enumerated()), id: \.offset) { RoundedRectangle(cornerRadius: 3).fill($1).frame(width: 11, height: 11) } }
                            .padding(.top, 22)
                    }
                    .overlay(alignment: .bottom) {
                        HStack {
                            Circle().fill(text).frame(width: 5, height: 5)
                            Spacer()
                            Capsule().fill(text).frame(width: 44, height: 4)
                            Spacer()
                            Circle().fill(accent).frame(width: 5, height: 5)
                        }
                        .padding(.horizontal, 6).frame(height: 16).background(bar, in: .capsule).overlay(Capsule().strokeBorder(edge, lineWidth: 0.5)).padding(8)
                    }
                    .clipShape(.rect(cornerRadius: fit(14)))
                    .overlay(RoundedRectangle(cornerRadius: fit(14)).strokeBorder(edge, lineWidth: 0.5))
                    .padding(5).overlay { if chosen { RoundedRectangle(cornerRadius: fit(18)).strokeBorder(look.accent, lineWidth: 2.5) } }
                VStack(alignment: .leading, spacing: 0) {
                    Text(card.text("name")).font(.system(.subheadline, weight: .medium)).foregroundStyle(look.text)
                    if !tags.isEmpty { Text(tags.joined(separator: " · ")).font(.footnote).foregroundStyle(look.muted) }
                }
                .multilineTextAlignment(.leading).padding(.horizontal, 6)
            }
            .frame(maxHeight: .infinity, alignment: .top)
        }
        .buttonStyle(Sinks())
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(([card.text("name")] + tags).joined(separator: ", "))
        .accessibilityAddTraits(chosen ? [.isButton, .isSelected] : .isButton)
        .accessibilityAction(.default, press)
        .onAppear { if lake.isEmpty { lake = Core.shared.ask(command("lake", ["theme": card.text("id"), "width": 320, "height": 200])) as? String ?? "" } }
    }
}

/// The Shield card, which turns when tapped.
struct ShieldCard: View {
    let faces: JSON
    let still: Bool
    /// Whether it shows its back once by itself.
    var turns = false
    @State private var turned = false

    var body: some View {
        Button { withAnimation(still ? nil : .easeInOut(duration: 0.42)) { turned.toggle() } } label: { Face(front: faces.text("picture"), back: faces.text("back"), angle: turned ? 180 : 0) }
            .buttonStyle(Sinks())
            .frame(maxWidth: 400)
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(faces.text(turned ? "spokenBack" : "spoken"))
            .accessibilityAddTraits(.isButton)
            .accessibilityAction { turned.toggle() }
            .task {
                guard turns, !still else { return }
                for (wait, back) in [(2.6, true), (3, false)] {
                    guard (try? await Task.sleep(for: .seconds(wait))) != nil else { return }
                    withAnimation(.easeInOut(duration: 1.1)) { turned = back }
                }
            }
    }

    private struct Face: View, Animatable {
        let front, back: String
        var angle: Double

        var animatableData: Double {
            get { angle }
            set { angle = newValue }
        }

        var body: some View {
            ZStack {
                Drawn(svg: front).opacity(angle > 90 ? 0 : 1)
                Drawn(svg: back).opacity(angle > 90 ? 1 : 0)
            }
            .aspectRatio(5 / 3, contentMode: .fit)
                .rotation3DEffect(.degrees(angle > 90 ? angle - 180 : angle), axis: (0, 1, 0), perspective: 0.4)
        }
    }
}
