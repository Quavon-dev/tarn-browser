// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import UIKit
import WebKit

/// What UIKit draws beside the page lies above it and would keep the touches meant for it.
@available(iOS 26, *) private final class Running: UIBackgroundExtensionView {
    override func hitTest(_ point: CGPoint, with event: UIEvent?) -> UIView? {
        contentView.flatMap { $0.hitTest(convert(point, to: $0), with: event) }
    }
}

/// A web view the core asks for, with the props it gives it and no decision of its own.
private final class Page {
    let born: Int
    let kind: String
    let view: UIView
    /// Holds the view and, beneath what lies beside it, goes on with the edge of what it draws.
    let box: UIView
    var shown = false
    /// Where it lies in a split, as shares of the room, and whether it has risen into its place.
    var pane: [CGFloat]?
    var risen = false
    /// How tall an extension's pop-up asks to be.
    var tall: CGFloat?
    private let page: OpaquePointer

    init(_ name: String, _ kind: String, _ born: Int) {
        (self.born, self.kind) = (born, kind)
        page = tarn_page_new(kind, name, UInt64(born), reported)
        view = tarn_page_view(page)
        if #available(iOS 26, *), kind == "page", UIDevice.current.userInterfaceIdiom == .pad {
            let runs = Running()
            runs.automaticallyPlacesContentView = false
            runs.contentView = view
            box = runs
        } else { box = view }
    }

    /// Puts the page at `place`, with its box around it.
    func lie(_ place: CGRect, in around: CGRect? = nil) {
        box.frame = around ?? place
        if box !== view { view.frame = place.offsetBy(dx: -box.frame.minX, dy: -box.frame.minY) }
    }

    func set(_ name: String, _ value: Any) { tarn_page_set(page, name, json(value)) }
    func command(_ name: String, _ args: Any?) { tarn_page_command(page, name, json(args ?? NSNull())) }

    func drop() {
        box.removeFromSuperview()
        tarn_page_free(page)
    }
}

/// A page reports while it still holds its own state, so what it says is taken in afterwards.
private nonisolated func reported(_ page: UInt64, _ event: UnsafePointer<UInt8>, _ count: Int) {
    let said = Data(bytes: event, count: count)
    DispatchQueue.main.async {
        if let event = try? JSONSerialization.jsonObject(with: said) as? JSON { Core.shared.pages.tell(event, from: page) }
    }
}

/// Holds the web views. While a swipe lasts, the page of the tab beside it shows next to the open one.
final class Pages: UIView, UIGestureRecognizerDelegate {
    private var held: [String: Page] = [:]

    /// The page beside the open one, and on which side it lies.
    var beside: (tab: String, side: CGFloat)? {
        didSet { setNeedsLayout() }
    }

    /// How far the bar reaches into the page.
    var covered: CGFloat = 0 {
        didSet { setNeedsLayout() }
    }

    /// Where pages lie beside a sidebar, the gap between those of a split and how round these are.
    struct Desk: Equatable {
        let area: CGRect
        let gap, corner: CGFloat
        /// Whether a page goes on beneath what lies beside it.
        let runs: Bool
    }

    var desk: Desk? {
        didSet { if desk != oldValue { setNeedsLayout() } }
    }

    /// Told where a finger touches a page, which gets the touch all the same.
    var touched: ((CGPoint) -> Void)?

    /// The size a page is laid out at instead of the room it has, and drawn smaller to fit.
    var size: CGSize? {
        didSet { if size != oldValue { setNeedsLayout() } }
    }

    /// Where the open page is drawn, below the status bar and above the bar.
    var placed: CGRect {
        let open = held.values.first { $0.kind == "page" && $0.shown }?.view
        let web = open as? WKWebView ?? open?.subviews.lazy.compactMap { $0 as? WKWebView }.first
        // A page that asks for the whole screen begins behind the status bar.
        let top = web?.scrollView.contentInsetAdjustmentBehavior == .never ? 0 : window?.safeAreaInsets.top ?? 0
        let whole = desk?.area ?? bounds
        let above = max(whole.minY, top)
        let room = CGRect(x: whole.minX, y: above, width: whole.width, height: max(0, whole.maxY - above - covered))
        guard let size, size.width > 0, size.height > 0 else { return room }
        let by = min(1, room.width / size.width, room.height / size.height)
        return CGRect(x: room.midX - size.width * by / 2, y: room.midY - size.height * by / 2, width: size.width * by, height: size.height * by)
    }
    var visible: CGSize { placed.size }

    private let shade = UIView()

    override init(frame: CGRect) {
        super.init(frame: frame)
        let tap = UITapGestureRecognizer(target: self, action: #selector(tapped))
        // A touch held back here while it closes a menu of the system ends the app.
        (tap.cancelsTouchesInView, tap.delaysTouchesEnded, tap.delegate) = (false, false, self)
        addGestureRecognizer(tap)
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { nil }

    @objc private func tapped(_ tap: UITapGestureRecognizer) { touched?(tap.location(in: self)) }

    func gestureRecognizer(_: UIGestureRecognizer, shouldRecognizeSimultaneouslyWith _: UIGestureRecognizer) -> Bool { true }

    func show(_ views: [JSON]) {
        let wanted = Dictionary(views.compactMap { view in (view["view"] as? String).map { ($0, view) } }) { $1 }
        for (name, page) in held where wanted[name]?["born"] as? Int != page.born { held.removeValue(forKey: name)?.drop() }
        for (name, view) in wanted {
            let page = held[name] ?? make(name, view)
            for prop in view["props"] as? [[Any]] ?? [] {
                guard prop.count == 2, let name = prop[0] as? String else { continue }
                switch name {
                case "shown": page.shown = prop[1] as? Bool ?? false
                case "kind" where prop[1] as? String == "popup":
                    page.tall = page.tall ?? 480
                    page.set(name, prop[1])
                case "pane": page.pane = (prop[1] as? [Double])?.map { CGFloat($0) }
                default: page.set(name, prop[1])
                }
            }
        }
        setNeedsLayout()
    }

    func command(_ view: String, _ name: String, _ args: Any?) { held[view]?.command(name, args) }

    fileprivate func tell(_ event: JSON, from born: UInt64) {
        guard let name = event["view"] as? String, let page = held[name], page.born == Int(born) else { return }
        let answer = Core.shared.call(event)
        if page.tall != nil, let size = answer as? [Double], size.count == 2 {
            page.tall = size[1]
            setNeedsLayout()
        }
    }

    private func make(_ name: String, _ view: JSON) -> Page {
        let page = Page(name, view["kind"] as? String ?? "", view["born"] as? Int ?? 0)
        held[name] = page
        page.view.autoresizingMask = []
        // Laid out like any other, or it would not load, but nobody sees or reaches it.
        if page.kind == "browse" {
            page.view.isUserInteractionEnabled = false
        }
        if Self.floating.contains(page.kind) {
            page.view.layer.cornerRadius = 28
            page.view.layer.masksToBounds = true
        }
        addSubview(page.box)
        return page
    }

    private static let floating: Set = ["peek", "auth", "extension"]

    override func layoutSubviews() {
        super.layoutSubviews()
        var room = desk?.area ?? bounds
        // There the web view cannot run on beneath the bar.
        if #unavailable(iOS 26), desk == nil { room = room.inset(by: UIEdgeInsets(top: safeAreaInsets.top, left: 0, bottom: covered, right: 0)) }
        let (around, placed) = (window?.safeAreaInsets ?? .zero, placed)
        let over = held.values.first { Self.floating.contains($0.kind) && $0.shown }
        shadow(over != nil)
        for (name, page) in held {
            page.view.accessibilityElementsHidden = page.kind == "browse" || over != nil && over !== page
            if Self.floating.contains(page.kind) {
                page.view.isHidden = !page.shown
                let room = bounds.height - around.top - 8 - Foot.high
                let tall = min(page.tall ?? room, room)
                let home = desk?.area ?? bounds
                let wide = min(home.width - 16, 760)
                float(page, over === page, CGRect(x: home.midX - wide / 2, y: around.top + 8 + room - tall, width: wide, height: tall))
                continue
            }
            page.box.transform = .identity
            let paned = page.pane?.count == 4 && page.shown
            if !Self.floating.contains(page.kind) { page.view.layer.cornerRadius = desk.map { paned || $0.area.minX > 0 && $0.area.maxX < bounds.maxX ? $0.corner : 0 } ?? 0 }
            page.view.layer.masksToBounds = true
            page.view.layer.maskedCorners = Self.corners(left: true, top: true)
            if let pane = page.pane, pane.count == 4, page.shown {
                let place = Self.place(pane, in: room, gap: desk?.gap ?? Self.between)
                let name = desk == nil ? Self.name : 0
                let own = CGRect(x: place.minX, y: place.minY + name, width: place.width, height: max(0, place.height - name))
                let around = beneath(own)
                page.lie(own, in: around)
                // Where the page goes on there is no corner to round.
                page.view.layer.maskedCorners = Self.corners(left: around.minX == own.minX, top: around.minY == own.minY)
                page.box.isHidden = false
                page.set("covered", pane[1] + pane[3] > 0.999 ? covered : 0)
                continue
            }
            if let size, page.shown, page.kind == "page" {
                page.lie(CGRect(origin: .zero, size: size))
                page.box.center = CGPoint(x: placed.midX, y: placed.midY)
                page.box.transform = CGAffineTransform(scaleX: placed.width / size.width, y: placed.width / size.width)
                page.box.isHidden = false
                page.set("covered", 0)
                continue
            }
            let side = beside.flatMap { !page.shown && $0.tab == name ? $0.side : nil }
            let aside = page.kind == "browse" ? bounds.width * 10 : 0
            page.lie(room.offsetBy(dx: aside + (side ?? 0) * (bounds.width + Self.gap), dy: 0), in: page.shown ? beneath(room) : nil)
            page.box.isHidden = !page.shown && side == nil && page.kind != "browse"
            // The page works its insets out from where it now lies.
            if page.kind == "page" { page.set("covered", covered) }
        }
    }

    /// `place` and the glass at its left, up to the edge of the window.
    private func beneath(_ place: CGRect) -> CGRect {
        guard let desk, desk.runs else { return place }
        let left = place.minX > desk.area.minX + 1 ? place.minX : 0
        return CGRect(x: left, y: place.minY, width: place.maxX - left, height: place.height)
    }

    private static func corners(left: Bool, top: Bool) -> CACornerMask {
        var corners: CACornerMask = [.layerMaxXMaxYCorner]
        if left { corners.insert(.layerMinXMaxYCorner) }
        if top { corners.insert(.layerMaxXMinYCorner) }
        if left, top { corners.insert(.layerMinXMinYCorner) }
        return corners
    }

    /// Where the page of the pane in front lies in a split, below the strip that names it.
    static func front(_ panes: [Pane], in room: CGSize) -> CGRect? {
        panes.first(where: \.front).map { place($0.place, in: CGRect(origin: .zero, size: room)) }.map { CGRect(x: $0.minX, y: $0.minY + name, width: $0.width, height: max(0, $0.height - name)) }
    }

    /// Where a pane lies, with the strip above its page that names it.
    static func place(_ pane: [CGFloat], in room: CGRect, gap: CGFloat = between) -> CGRect {
        let gap = { (share: CGFloat) in share < 0.001 || share > 0.999 ? 0 : gap / 2 }
        let (left, top, right, bottom) = (pane[0], pane[1], pane[0] + pane[2], pane[1] + pane[3])
        let (x, y) = (left * room.width + gap(left), top * room.height + gap(top))
        return CGRect(x: room.minX + x, y: room.minY + y, width: right * room.width - gap(right) - x, height: bottom * room.height - gap(bottom) - y)
    }

    /// The page beneath a floating one darkens and takes no touch but one that closes it.
    private func shadow(_ on: Bool) {
        if shade.superview == nil {
            shade.backgroundColor = .black.withAlphaComponent(0.35)
            shade.alpha = 0
            shade.addGestureRecognizer(UITapGestureRecognizer(target: self, action: #selector(closeSheet)))
            addSubview(shade)
        }
        shade.frame = bounds
        if on { bringSubviewToFront(shade) }
        UIView.animate(withDuration: 0.2) { self.shade.alpha = on ? 1 : 0 }
    }

    @objc private func closeSheet() { Core.shared.call(["do": "closeSheet"]) }

    private func float(_ page: Page, _ over: Bool, _ place: CGRect) {
        page.view.transform = .identity
        page.view.frame = place
        page.set("covered", 0)
        guard over else { return }
        bringSubviewToFront(page.view)
        guard !page.risen else { return }
        page.risen = true
        page.view.alpha = 0
        if Core.shared.phone?.look.still != true { page.view.transform = CGAffineTransform(translationX: 0, y: 56) }
        UIView.animate(withDuration: 0.35, delay: 0, usingSpringWithDamping: 0.86, initialSpringVelocity: 0) {
            page.view.alpha = 1
            page.view.transform = .identity
        }
    }

    static let gap: CGFloat = 16
    static let between: CGFloat = 8
    static let name: CGFloat = 40
}
