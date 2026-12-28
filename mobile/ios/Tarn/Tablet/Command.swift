// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import SwiftUI

/// The field for an address, a search or a command, and what matches it.
struct CommandCard: View {
    let look: Look
    let tablet: Tablet
    let field: Entry
    let open: Bool
    let from: CGRect
    /// Where the page lies, less what the keyboard hides.
    let room: CGRect
    let presence: CGFloat
    let close: () -> Void
    @State private var chosen = 0
    @State private var found: [Finds] = []
    @State private var tall: CGFloat = 0
    @ScaledMetric(relativeTo: .body) private var line: CGFloat = 22
    private var head: CGFloat { line + 34 }

    var body: some View {
        let rows = found.flatMap(\.rows)
        let width = min(640, room.width - 24)
        let bottom = room.maxY - 12
        let height = min(head + (field.rejected > 0 ? 44 : 0) + (rows.isEmpty ? 0 : tall + 1), bottom - room.minY - 12)
        let top = min(max(112, room.minY + 12), bottom - height)
        Grown(look: look, from: from, to: CGRect(x: room.midX - width / 2, y: top, width: width, height: height), origin: nil, corner: Side.corner, still: look.still, presence: presence, content: VStack(spacing: 0) {
            entry(rows)
            if field.rejected > 0 {
                Text(field.rejection).font(.footnote).foregroundStyle(look.error).padding(.horizontal, 12).padding(.vertical, 5).background(look.chip, in: .rect(cornerRadius: fit(12))).padding(.bottom, 8)
            }
            if !rows.isEmpty {
                look.hairline.frame(height: 1)
                list(rows)
            }
        })
        .animation(look.still ? nil : motion(false), value: height)
        .accessibilityElement(children: .contain)
        .accessibilityLabel(field.new ? "New Tab" : "Address")
        .accessibilityAddTraits(.isModal)
        .accessibilityAction(.escape, close)
        // What it listed stays while it leaves.
        .onChange(of: tablet.found, initial: true) { was, now in
            if open { found = now }
            if was.map({ $0.rows.map(\.id) }) != now.map({ $0.rows.map(\.id) }) || field.typed.isEmpty { chosen = 0 }
        }
    }

    private func entry(_ rows: [Found]) -> some View {
        HStack(spacing: 0) {
            Icon("search", 19).foregroundStyle(look.text)
            Input(field: field, look: look, open: open, close: close, hint: tablet.hint, keys: Input.Steps(step: { by in
                if !rows.isEmpty { chosen = (chosen + by + rows.count) % rows.count }
            }, enter: {
                if rows.indices.contains(chosen) { pick(rows[chosen]) } else { Core.shared.call(command("go")) }
            }))
            .padding(.horizontal, 14)
            if !field.typed.isEmpty {
                Tool(glyph: "close", name: "Clear", look: look) { Core.shared.call(command("type", ["text": ""])) }
            } else if field.editable {
                Tool(glyph: "pencil", name: "Edit This Address", look: look) { Core.shared.call(command("editUrl")) }
            }
        }
        .padding(.leading, 19).padding(.trailing, 6)
        .frame(height: head)
        .background { SearchEffect(look: look, corner: Side.corner) }
        .modifier(Shake(at: CGFloat(field.rejected)))
        .animation(look.still ? nil : .linear(duration: 0.24), value: field.rejected)
    }

    private func list(_ rows: [Found]) -> some View {
        ScrollViewReader { list in
            ScrollView {
                VStack(spacing: 0) {
                    ForEach(Array(found.enumerated()), id: \.offset) { _, section in
                        if let title = section.title {
                            Text(title).font(.system(.footnote, weight: .semibold)).foregroundStyle(look.muted).padding(.leading, 12).padding(.bottom, 6)
                                .frame(maxWidth: .infinity, minHeight: 40, alignment: .bottomLeading).accessibilityAddTraits(.isHeader)
                        }
                        ForEach(section.rows) { row in match(row, rows.firstIndex(of: row) == chosen).id(row.id) }
                    }
                }
                .padding(7)
                .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { tall = $0 }
            }
            .scrollBounceBehavior(.basedOnSize)
            .onChange(of: chosen) { if rows.indices.contains(chosen) { withAnimation(look.still ? nil : motion(false)) { list.scrollTo(rows[chosen].id) } } }
        }
    }

    private func pick(_ row: Found) { Doing.send(object(row.site.call)) }

    @ViewBuilder private func match(_ row: Found, _ chosen: Bool) -> some View {
        let face = Button { pick(row) } label: {
            HStack(spacing: 12) {
                SiteIcon(site: row.site, look: look, size: 20, corner: 5)
                HStack(spacing: 10) {
                    Name(text: row.site.title).font(.system(.subheadline, weight: chosen ? .semibold : .regular)).foregroundStyle(look.text).layoutPriority(1)
                    if !row.site.detail.isEmpty { Text(row.site.detail).font(.footnote).foregroundStyle(look.muted).lineLimit(1).keepsHost(row.site.detail) }
                }
                Spacer(minLength: 0)
                Text(row.does).font(.system(.footnote, weight: .medium)).foregroundStyle(chosen ? look.text : look.muted).lineLimit(1).fixedSize()
            }
            .padding(.horizontal, 12)
            .frame(minHeight: 48)
            .background { if chosen { RoundedRectangle(cornerRadius: fit(12)).fill(look.glass ? look.field : look.raised.solid) } }
            .contentShape(.rect)
        }
        .buttonStyle(Sinks()).hoverEffect(.highlight).accessibilityAddTraits(chosen ? .isSelected : [])
        if row.more {
            face.contextMenu {
                ForEach((Core.shared.ask(command("rowMenu", ["id": row.id])) as? [JSON] ?? []).map { json($0) }, id: \.self) { said in
                    Button(object(said).text("label")) { Doing.send(command("rowCommand", ["id": row.id, "act": object(said).text("id")])) }.disabled(!object(said).on("enabled"))
                }
            }
        } else { face }
    }
}
