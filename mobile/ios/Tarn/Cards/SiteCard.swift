// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import SwiftUI

/// How the open site is reached and what it may do.
struct SiteCard: View {
    let state: PhoneState
    let tallest: CGFloat
    @State private var wait = Wait()
    @AccessibilityFocusState private var heard: Bool

    var body: some View {
        let (page, look, secure) = (state.page.at, state.look, state.look.secure)
        if let site = page.shown("site") {
            let about = site.text("about")
            let connection = site.part("connection")
            let warned = connection.text("tone") == "warning"
            Card(look: look, fill: secure.site, about: site.text("host"), waits: 0, wait: wait, tallest: tallest) {
                if warned { insecure(connection, trusted: page.words("trusted") != nil, about: about) }
                HStack(spacing: 14) {
                    if let icon = Core.shared.picture(page.words("icon")) {
                        Image(uiImage: icon).resizable().scaledToFill().frame(width: 44, height: 44).clipShape(.rect(cornerRadius: fit(12))).accessibilityHidden(true)
                    } else { Badge(glyph: "globe", tint: secure.muted, size: 44) }
                    VStack(alignment: .leading, spacing: 2) {
                        Text(site.text("host")).font(.system(.title3, weight: .semibold)).foregroundStyle(secure.text)
                        if !warned, !connection.isEmpty {
                            HStack(spacing: 6) {
                                Icon("lock", 14)
                                Text(connection.text("text")).font(.subheadline)
                            }
                            .foregroundStyle(secure.muted)
                        }
                    }
                }
                .accessibilityElement(children: .combine)
                .accessibilityAddTraits(.isHeader)
                .accessibilityFocused($heard)
                VStack(alignment: .leading, spacing: 8) {
                    Segments(choices: site.list("choices").map { choice in Choice(label: choice.text("label"), chosen: choice.on("chosen")) { Core.shared.call(choice.part("call")) } }, look: look)
                    Text(site.text("line")).font(.footnote).foregroundStyle(secure.muted)
                }
                VStack(spacing: 0) {
                    turn("shield-check", "Block ads and trackers", site.on("blocking")) { command("siteBlocking", ["on": $0, "about": about]) }
                    popups(site)
                    turn("moon", "Dark mode", page.on("dark")) { command("siteDark", ["on": $0, "about": about]) }
                    if let muted = page["muted"] as? Bool { turn("volume-x", "Mute", muted) { _ in command("siteMute", ["about": about]) } }
                    zoom(page["zoom"] as? Double ?? 1)
                }
                VStack(spacing: 0) {
                    ForEach([("settings", "settings"), ("privacy", "shield")], id: \.0) { name, glyph in
                        let act = site.part(name)
                        Button { Doing.run(act) } label: { line(glyph, act.text("label")) { Icon("chevron-right", 16).foregroundStyle(secure.muted) }.contentShape(.rect) }.buttonStyle(Sinks(fades: false))
                    }
                }
                ForEach(site.list("permissions").map { json($0) }, id: \.self) { permission(object($0)) }
                if let clear = site.shown("clear") { Push(label: clear.text("label"), secure: secure, ink: secure.danger) { Doing.run(clear) } }
            }
            .accessibilityAddTraits(.isModal)
            .onAppear { heard = true }
            .accessibilityAction(.escape) { Core.shared.go("page") }
        }
    }

    private func insecure(_ connection: JSON, trusted: Bool, about: String) -> some View {
        let secure = state.look.secure
        return VStack(alignment: .leading, spacing: 10) {
            HStack(alignment: .top, spacing: 12) {
                Icon("shield-alert", 24).foregroundStyle(secure.alert)
                VStack(alignment: .leading, spacing: 2) {
                    Text(connection.text("text")).font(.system(.title3, weight: .semibold)).foregroundStyle(secure.alert)
                    Text(connection.text("note")).font(.subheadline).foregroundStyle(secure.text)
                }
            }
            .accessibilityElement(children: .combine)
            if trusted { Push(label: "Remove", secure: secure) { Core.shared.call(command("forgetCertificate", ["about": about])) }.accessibilityLabel("Remove the certificate") }
        }
    }

    private func line(_ glyph: String, _ label: String, @ViewBuilder _ end: () -> some View) -> some View {
        HStack(spacing: 12) {
            Icon(glyph, 20).foregroundStyle(state.look.secure.muted)
            Text(label).font(.callout).foregroundStyle(state.look.secure.text).frame(maxWidth: .infinity, alignment: .leading)
            end()
        }
        .frame(minHeight: 48)
    }

    private func turn(_ glyph: String, _ label: String, _ on: Bool, _ call: @escaping (Bool) -> JSON) -> some View {
        line(glyph, label) {
            Toggle(label, isOn: Binding { on } set: { Core.shared.call(call($0)) }).labelsHidden().tint(state.look.secure.accent)
        }
    }

    private func popups(_ site: JSON) -> some View {
        VStack(spacing: 0) {
            line("app-window", "Pop-ups") {}
            Segments(choices: (site["popupRules"] as? [String] ?? []).map { rule in
                Choice(label: rule, chosen: rule == site.text("popups")) { Core.shared.call(command("sitePopups", ["rule": rule, "about": site.text("about")])) }
            }, look: state.look)
        }
        .padding(.bottom, 6)
    }

    private func zoom(_ zoom: Double) -> some View {
        let shown = "\(Int((zoom * 100).rounded()))%"
        return line("zoom-in", "Zoom") {
            HStack(spacing: 0) {
                step("Zoom Out", -0.1) { Icon("minus", 18) }
                step("Actual Size", 0) { Text(shown).font(.callout).monospacedDigit().padding(.horizontal, 4) }.accessibilityValue(shown)
                step("Zoom In", 0.1) { Icon("plus", 18) }
            }
        }
    }

    private func step(_ name: String, _ by: Double, @ViewBuilder _ face: () -> some View) -> some View {
        Button { Core.shared.call(command("zoom", ["step": by])) } label: { face().foregroundStyle(state.look.secure.text).frame(minWidth: 44, minHeight: 44) }
            .buttonStyle(Sinks(fades: false)).accessibilityLabel(name)
    }

    private func permission(_ permission: JSON) -> some View {
        VStack(spacing: 6) {
            HStack {
                VStack(alignment: .leading, spacing: 1) {
                    Text(permission.text("label")).font(.callout).foregroundStyle(state.look.secure.text)
                    Text(permission.text("origin")).font(.footnote).foregroundStyle(state.look.secure.muted)
                }
                Spacer()
                if let remove = permission.shown("remove") {
                    Button { Core.shared.call(remove) } label: { Icon("trash", 18).foregroundStyle(state.look.secure.muted).frame(width: 44, height: 44) }
                        .buttonStyle(Sinks(fades: false)).accessibilityLabel(permission.text("removes"))
                }
            }
            Segments(choices: permission.list("options").map { option in Choice(label: option.text("label"), chosen: option.on("chosen")) { Core.shared.call(option.part("call")) } }, look: state.look)
        }
    }
}
