// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import SwiftUI

struct SettingsScreen: View {
    @Environment(Browser.self) private var browser
    @Environment(\.dismiss) private var dismiss
    @State private var confirmClear = false

    var body: some View {
        let s = browser.settings
        NavigationStack {
            Form {
                Section {
                    Picker(selection: Binding(get: { s.level }, set: { browser.setLevel($0) })) {
                        ForEach(ShieldLevel.allCases) { level in Text(level.title).tag(level) }
                    } label: {
                        SettingLabel("Shield", "checkmark.shield.fill", .tarn)
                    }
                    .pickerStyle(.navigationLink)
                    Toggle(isOn: Binding(get: { s.filterUpdates }, set: { browser.setPref("filter_updates", $0) })) {
                        SettingLabel("Update Filter Lists", "arrow.triangle.2.circlepath", .blue)
                    }
                } header: {
                    Text("Protection")
                } footer: {
                    Text("\(s.level.summary) \(filterStatus)")
                }

                Section("Search") {
                    Picker(selection: Binding(get: { s.engine }, set: { browser.setEngine($0) })) {
                        ForEach(Array(s.engines.enumerated()), id: \.offset) { i, name in Text(name).tag(i) }
                    } label: {
                        SettingLabel("Search Engine", "magnifyingglass", .orange)
                    }
                    Toggle(isOn: Binding(get: { s.suggestions }, set: { browser.setPref("suggestions", $0) })) {
                        SettingLabel("Suggest from History", "text.magnifyingglass", .indigo)
                    }
                }

                Section {
                    Toggle(isOn: Binding(get: { s.keepHistory }, set: { browser.setPref("keep_history", $0) })) {
                        SettingLabel("Keep History", "clock.fill", .purple)
                    }
                    NavigationLink { HistoryScreen() } label: { SettingLabel("History", "list.bullet", .indigo) }
                    Button(role: .destructive) { confirmClear = true } label: { SettingLabel("Clear History…", "trash.fill", .red) }
                } header: {
                    Text("Privacy")
                } footer: {
                    Text("History stays on this device. The private space keeps none.")
                }

                Section("Appearance") {
                    Picker(selection: Binding(get: { s.theme }, set: { browser.setPref("theme", $0) })) {
                        Text("System").tag("system")
                        Text("Light").tag("light")
                        Text("Dark").tag("dark")
                    } label: {
                        SettingLabel("Theme", "circle.lefthalf.filled", .purple)
                    }
                    Toggle(isOn: Binding(get: { s.collapseBar }, set: { browser.setPref("collapse_bar", $0) })) {
                        SettingLabel("Tuck Bar Away While Reading", "rectangle.bottomhalf.inset.filled", .teal)
                    }
                }

                Section("Spaces") {
                    Button { browser.newSpace(""); dismiss() } label: { SettingLabel("New Space", "plus.square.fill", .green) }
                    Button { browser.privateSpace(); dismiss() } label: { SettingLabel("Open Private Space", "eye.slash.fill", .purple) }
                }

                Section {
                    Button {
                        dismiss()
                        browser.setPref("onboarded", false)
                    } label: { SettingLabel("Show Onboarding", "sparkles", .indigo) }
                    LabeledContent { Text(Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "0.1") } label: { SettingLabel("Version", "info", .gray) }
                    LabeledContent { Text("GPL-3.0-or-later") } label: { SettingLabel("Licence", "doc.text.fill", .gray) }
                } header: {
                    Text("About")
                } footer: {
                    Text("Tarn sends no telemetry and has no accounts. The only request it makes on its own is the daily filter-list update, which you can turn off above.")
                }
            }
            .toggleStyle(SwitchToggleStyle(tint: .green))
            .navigationTitle("Settings")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    // The system already draws a capsule around toolbar buttons from iOS 26.
                    if #available(iOS 26.0, *) {
                        Button("Done") { dismiss() }.fontWeight(.semibold).tint(.primary)
                    } else {
                        DoneButton { dismiss() }
                    }
                }
            }
            .confirmationDialog("Clear all history of this profile?", isPresented: $confirmClear, titleVisibility: .visible) {
                Button("Clear History", role: .destructive) { browser.clearHistory() }
            }
        }
    }

    private var filterStatus: String {
        if let e = browser.filterError, browser.filterVersion == nil { return "Filter lists could not be loaded: \(e)" }
        if let v = browser.filterVersion { return "Filter lists from bundle \(v), verified. Checked once a day from GitHub Releases." }
        return browser.settings.filterUpdates ? "Loading filter lists…" : "Filter list updates are off; Tarn's built-in rules still apply."
    }
}

/// A settings row's label: its symbol white on a small colourful square.
struct SettingLabel: View {
    let title: String
    let symbol: String
    let tint: Color

    init(_ title: String, _ symbol: String, _ tint: Color = .gray) {
        self.title = title
        self.symbol = symbol
        self.tint = tint
    }

    var body: some View {
        Label {
            Text(title).foregroundStyle(.primary)
        } icon: {
            IconBadge(symbol: symbol, tint: tint)
        }
    }
}
