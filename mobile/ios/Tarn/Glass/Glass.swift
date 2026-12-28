// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import SwiftUI

/// A surface over the page, in the core's `fill`. That fill lies above the glass, so what the core
/// promises of a text's contrast holds whatever the glass lets through.
private struct Surface<S: InsettableShape>: ViewModifier {
    let look: Look
    let fill: Color
    let shape: S
    let solid, shown, water: Bool
    @Environment(\.accessibilityReduceTransparency) private var unclear
    @Environment(\.colorSchemeContrast) private var contrast

    func body(content: Content) -> some View {
        // A glass in a container is drawn whatever the opacity around it.
        if !shown {
            content.hidden()
        } else if solid || unclear || contrast == .increased || !look.glass {
            content
                .background { shadowed(fill.solid) }
                .overlay(shape.strokeBorder(look.light ? .black.opacity(0.1) : .white.opacity(0.2), lineWidth: 1))
        } else if #available(iOS 26, *) {
            // Clear glass brightens Tarn's own lake; the shade gives white its contrast back.
            if water { content.background(shade, in: shape).glassEffect(.clear, in: shape) } else {
                // The system's glass alone leaves letters of the page to be made out.
                content.background(fill, in: shape).background(.ultraThinMaterial, in: shape).glassEffect(look.clear ? .clear : .regular, in: shape)
            }
        } else {
            content
                .background(water ? shade : fill, in: shape)
                .background { shadowed(.ultraThinMaterial) }
                .overlay(shape.strokeBorder(.white.opacity(look.light ? 0.77 : 0.2), lineWidth: 1))
        }
    }

    private var shade: Color { .black.opacity(0.25) }

    /// Only the shape casts a shadow, not the text on it.
    private func shadowed(_ fill: some ShapeStyle) -> some View {
        shape.fill(fill).shadow(color: .black.opacity(look.light ? 0.17 : 0.47), radius: 12, y: 8)
    }
}

extension View {
    /// Cuts `text`, or the host itself, where the core's `cuts_start` does: a host keeps the end that says whose it is.
    func keepsEnd(of host: String, in text: String? = nil) -> some View {
        truncationMode(text ?? host == host && !host.hasPrefix("[") ? .head : .tail)
    }

    /// The same for a title that may be a bare host, which has no space and no path.
    func keepsHost(_ title: String) -> some View { keepsEnd(of: title.contains(where: { $0 == " " || $0 == "/" }) ? "" : title, in: title) }

    func surface(_ look: Look, _ fill: Color, in shape: some InsettableShape, solid: Bool = false, shown: Bool = true, water: Bool = false) -> some View {
        modifier(Surface(look: look, fill: fill, shape: shape, solid: solid, shown: shown, water: water))
    }
}

/// Holds the surfaces that are one piece of glass.
struct Together<Content: View>: View {
    @ViewBuilder let content: Content

    var body: some View {
        if #available(iOS 26, *) { GlassEffectContainer(spacing: 8) { content } } else { content }
    }
}

/// A control that sinks a little while held. On security UI nothing `fades`, so its text stays readable.
struct Sinks: ButtonStyle {
    var fades = true
    @Environment(\.accessibilityReduceMotion) private var still

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .contentShape(.rect)
            .scaleEffect(configuration.isPressed && !(still && fades) ? 0.97 : 1)
            .opacity(configuration.isPressed && fades ? 0.7 : 1)
    }
}

func motion(_ still: Bool) -> Animation {
    still ? .easeOut(duration: 0.13) : .interpolatingSpring(stiffness: 420, damping: 2 * 0.86 * 420.squareRoot())
}
