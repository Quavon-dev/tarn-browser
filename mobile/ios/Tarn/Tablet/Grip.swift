// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import SwiftUI

/// Where a dragged tab can go: beside the tab `target`, only before it with `first`, or to the end of a zone of its `kind`.
struct Drop: Equatable {
    var target: String?
    var kind: String?
    var folder: Int?
    var group: Int?
    var first = false
    /// Whether tabs lie side by side there.
    var across = false

    func call(_ tab: String, below: Bool) -> JSON {
        if let target { return command("drop", ["tab": tab, "target": target, "below": below && !first]) }
        return command("drop", ["tab": tab, "kind": kind ?? "tab", "folder": folder ?? NSNull(), "group": group ?? NSNull()])
    }
}

/// What is in the hand: a tab or a bookmark, and where letting go would put it.
@Observable final class Carry {
    static let shared = Carry()
    fileprivate(set) var tab: String?
    fileprivate(set) var mark: Int?
    private(set) var over: (drop: Drop, below: Bool)?
    /// The bookmark, or the header above them all, a dragged one lands on: before, after or into it.
    private(set) var onto: (target: Int?, place: String)?

    fileprivate func aim(_ drop: Drop, _ share: CGFloat) -> Bool {
        guard let tab, drop.target != tab else { return false }
        stays()
        if over?.drop != drop { Core.shared.call(command("dragOver", ["drop": drop.call(tab, below: share > 0.5)])) }
        over = (drop, share > 0.5)
        return true
    }

    fileprivate func aim(mark target: Int?, _ share: CGFloat) -> Bool {
        guard let mark, let place = Core.shared.ask(Self.placed("over", mark, target, share)) as? String else { return false }
        stays()
        onto = (target, place)
        return true
    }

    fileprivate func left(_ drop: Drop) { if over?.drop == drop { over = nil; leaves() } }
    fileprivate func left(mark target: Int?) { if let onto, onto.target == target { self.onto = nil; leaves() } }

    fileprivate func done() {
        (tab, mark, over, onto) = (nil, nil, nil, nil)
        leaves()
    }

    @ObservationIgnored private var leaving: Task<Void, Never>?

    func stays() { leaving?.cancel() }

    /// Tells the core that the hand is over nothing, unless the next row takes over at once.
    func leaves() {
        leaving?.cancel()
        leaving = Task {
            try? await Task.sleep(for: .milliseconds(80))
            if !Task.isCancelled { Core.shared.call(command("dragOver", ["drop": NSNull()])) }
        }
    }

    fileprivate static func placed(_ act: String, _ mark: Int, _ target: Int?, _ share: CGFloat) -> JSON {
        command("sidebarCommand", ["on": "mark", "act": act, "id": mark, "target": target ?? NSNull(), "share": share])
    }
}

/// Opens what lies beneath it at a tap, shows its menu while held, and can be dragged. The core lists the menu when it opens.
struct Grip: UIViewRepresentable {
    enum Hold: Equatable {
        case tab(String), mark(Int)
    }

    let title, spoken: String
    var value: String?
    var chosen = false
    var heading = false
    var hold: Hold?
    /// Where a tab let go over it goes.
    var drop: Drop?
    /// The bookmark a dragged one lands on; `.some(nil)` is the header above them.
    var takes: Int??
    var icon: Site?
    let menu: () -> [UIMenuElement]
    var acts: () -> [UIAccessibilityCustomAction] = { [] }
    let open: () -> Void

    final class Area: UIView, UIContextMenuInteractionDelegate, UIDragInteractionDelegate, UIDropInteractionDelegate {
        var shown: Grip?
        private var at = CGPoint.zero

        @objc func press() { shown?.open() }

        override func accessibilityActivate() -> Bool { press(); return true }
        override var accessibilityCustomActions: [UIAccessibilityCustomAction]? {
            get { shown?.acts() }
            set { }
        }

        func contextMenuInteraction(_: UIContextMenuInteraction, configurationForMenuAtLocation location: CGPoint) -> UIContextMenuConfiguration? {
            at = location
            let menu = shown?.menu() ?? []
            return menu.isEmpty ? nil : UIContextMenuConfiguration(actionProvider: { _ in UIMenu(children: menu) })
        }

        /// A menu beside the whole of a tall card would have little room.
        func contextMenuInteraction(_: UIContextMenuInteraction, configuration _: UIContextMenuConfiguration, highlightPreviewForItemWithIdentifier _: any NSCopying) -> UITargetedPreview? {
            UITargetedPreview(view: UIView(frame: CGRect(x: 0, y: 0, width: 1, height: 1)), parameters: Self.bare, target: UIPreviewTarget(container: self, center: at))
        }

        private static var bare: UIPreviewParameters {
            let look = UIPreviewParameters()
            look.backgroundColor = .clear
            look.shadowPath = UIBezierPath()
            return look
        }

        /// What is dragged names the tab in Tarn only; another app gets nothing.
        func dragInteraction(_: UIDragInteraction, itemsForBeginning _: any UIDragSession) -> [UIDragItem] {
            guard let hold = shown?.hold else { return [] }
            let item = UIDragItem(itemProvider: NSItemProvider())
            item.localObject = hold
            return [item]
        }

        func dragInteraction(_: UIDragInteraction, previewForLifting _: UIDragItem, session _: any UIDragSession) -> UITargetedDragPreview? {
            guard let site = shown?.icon, let look = Core.shared.phone?.look else { return nil }
            let drawing = ImageRenderer(content: Lifted(site: site, look: look).environment(\.colorScheme, look.light ? .light : .dark))
            drawing.scale = traitCollection.displayScale
            guard let image = drawing.uiImage else { return nil }
            let bare = UIDragPreviewParameters()
            (bare.backgroundColor, bare.shadowPath) = (.clear, UIBezierPath())
            return UITargetedDragPreview(view: UIImageView(image: image), parameters: bare, target: UIDragPreviewTarget(container: self, center: CGPoint(x: bounds.midX, y: bounds.midY)))
        }

        func dragInteraction(_: UIDragInteraction, sessionWillBegin _: any UIDragSession) {
            switch shown?.hold {
            case .tab(let tab): Carry.shared.tab = tab
            case .mark(let mark): Carry.shared.mark = mark
            case nil: break
            }
        }

        func dragInteraction(_: UIDragInteraction, session _: any UIDragSession, didEndWith _: UIDropOperation) { Carry.shared.done() }

        func dragInteraction(_: UIDragInteraction, sessionIsRestrictedToDraggingApplication _: any UIDragSession) -> Bool { true }

        private func share(_ session: any UIDropSession) -> CGFloat {
            let at = session.location(in: self)
            return shown?.drop?.across == true ? at.x / max(1, bounds.width) : at.y / max(1, bounds.height)
        }

        func dropInteraction(_: UIDropInteraction, sessionDidUpdate session: any UIDropSession) -> UIDropProposal {
            let takes = switch session.localDragSession?.items.first?.localObject as? Hold {
            case .tab: shown?.drop.map { Carry.shared.aim($0, share(session)) } ?? false
            case .mark: shown?.takes.map { Carry.shared.aim(mark: $0, share(session)) } ?? false
            case nil: false
            }
            if !takes { leave() }
            return UIDropProposal(operation: takes ? .move : .cancel)
        }

        private func leave() {
            if let drop = shown?.drop { Carry.shared.left(drop) }
            if let takes = shown?.takes { Carry.shared.left(mark: takes) }
        }

        func dropInteraction(_: UIDropInteraction, sessionDidExit _: any UIDropSession) { leave() }

        func dropInteraction(_: UIDropInteraction, performDrop session: any UIDropSession) {
            switch session.localDragSession?.items.first?.localObject as? Hold {
            case .tab(let tab): if let drop = shown?.drop { Core.shared.call(drop.call(tab, below: share(session) > 0.5)) }
            case .mark(let mark): if let takes = shown?.takes { Core.shared.call(Carry.placed("drop", mark, takes, share(session))) }
            case nil: break
            }
            Carry.shared.done()
        }
    }

    func makeUIView(context _: Context) -> Area {
        let area = Area()
        area.addInteraction(UIContextMenuInteraction(delegate: area))
        if hold != nil {
            let drag = UIDragInteraction(delegate: area)
            drag.isEnabled = true
            area.addInteraction(drag)
        }
        if drop != nil || takes != nil { area.addInteraction(UIDropInteraction(delegate: area)) }
        let tap = UITapGestureRecognizer(target: area, action: #selector(Area.press))
        tap.delaysTouchesEnded = false
        area.addGestureRecognizer(tap)
        area.isAccessibilityElement = true
        return area
    }

    func updateUIView(_ area: Area, context _: Context) {
        area.shown = self
        area.accessibilityLabel = spoken
        area.accessibilityValue = value
        area.accessibilityTraits = (chosen ? [.button, .selected] : heading ? .header : .button)
    }
}

extension Grip {
    /// The grip of the tab `row`.
    init(_ row: TabRow, chosen: Bool, drop: Drop?) {
        let held = object(row.site.held ?? "{}")
        self.init(title: row.site.title, spoken: row.spoken, chosen: chosen, hold: .tab(held.text("tab")), drop: drop, icon: row.site, menu: { Doing.menu(held, row.site.title) },
                  acts: { Doing.acts(held, row.site.title) }, open: row.site.open)
    }

    /// The grip of a header or a bookmark, whose menu the core has under `on` and `id`.
    init(on: String, id: Int?, title: String, spoken: String, open: Bool?, heading: Bool = false, hold: Hold? = nil, drop: Drop? = nil, takes: Int?? = nil, icon: Site? = nil, press: @escaping () -> Void) {
        let named: JSON = ["on": on, "id": id ?? NSNull()]
        self.init(title: title, spoken: spoken, value: open.map { $0 ? "Open" : "Closed" }, heading: heading, hold: hold, drop: drop, takes: takes, icon: icon, menu: { Doing.side(named, title) },
                  acts: { Doing.sideActs(named, title) }, open: press)
    }
}

/// The tab in the hand, a little tilted.
private struct Lifted: View {
    let site: Site
    let look: Look

    var body: some View {
        HStack(spacing: 10) {
            SiteIcon(site: site, look: look, size: 20, corner: 6)
            Text(site.title).font(.system(size: 15, weight: .semibold)).foregroundStyle(look.text).lineLimit(1).frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(.horizontal, 11)
        .frame(width: 168, height: 40)
        .background(look.raised.solid, in: .rect(cornerRadius: fit(12)))
        .overlay(RoundedRectangle(cornerRadius: fit(12)).strokeBorder(look.hairline, lineWidth: 0.5))
        .rotationEffect(.degrees(-2))
        .padding(8)
    }
}

extension View {
    /// The line where the tab in the hand would go, before or after what this shows, or the mark of a row that takes it.
    func lands(_ drop: Drop, _ look: Look, takes: Bool = false) -> some View {
        overlay {
            if let over = Carry.shared.over, over.drop == drop {
                if takes { Taking(look: look) } else { Landing(look: look, across: drop.across, after: over.below && !drop.first) }
            }
        }
    }
}

struct Landing: View {
    let look: Look
    var across = false
    let after: Bool

    var body: some View {
        Capsule().fill(look.accent)
            .frame(width: across ? 3 : nil, height: across ? nil : 3)
            .padding(across ? .vertical : .horizontal, across ? 4 : 10)
            .offset(x: across ? (after ? 1.5 : -1.5) : 0, y: across ? 0 : (after ? 1.5 : -1.5))
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: across ? (after ? .trailing : .leading) : (after ? .bottom : .top))
            .allowsHitTesting(false).accessibilityHidden(true)
    }
}

/// Marks a row that takes what is in the hand.
struct Taking: View {
    let look: Look

    var body: some View {
        RoundedRectangle(cornerRadius: fit(12)).fill(look.accent.opacity(0.16)).overlay(RoundedRectangle(cornerRadius: fit(12)).strokeBorder(look.accent, lineWidth: 2))
            .allowsHitTesting(false).accessibilityHidden(true)
    }
}
