// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

// Prints what the regular glass of this macOS makes of the eight extreme page colours (docs/themes.md).

import AppKit

let pages: [[CGFloat]] = [[1, 1, 1], [0, 1, 1], [1, 0, 1], [1, 1, 0], [0, 1, 0], [1, 0, 0], [0, 0, 1], [0, 0, 0]]
let sides: [CGFloat] = [36, 60, 80, 110, 700]

func panel(dark: Bool, side: CGFloat) -> NSWindow {
  let window = NSWindow(contentRect: NSRect(x: 40, y: 80, width: 740, height: side + 40), styleMask: .borderless, backing: .buffered, defer: false)
  window.appearance = NSAppearance(named: dark ? .darkAqua : .aqua)
  window.colorSpace = .sRGB
  let page = window.contentView!
  page.wantsLayer = true
  let glass = NSGlassEffectView(frame: page.bounds.insetBy(dx: 20, dy: 20))
  glass.style = .regular
  glass.cornerRadius = min(22, side / 2)
  page.addSubview(glass)
  window.orderBack(nil)
  return window
}

func seen(_ window: NSWindow) -> String {
  let file = NSTemporaryDirectory() + "tarn-glass-\(window.windowNumber).png"
  let shot = Process()
  shot.executableURL = URL(fileURLWithPath: "/usr/sbin/screencapture")
  shot.arguments = ["-x", "-o", "-l\(window.windowNumber)", file]
  guard (try? shot.run()) != nil else { return "??????" }
  shot.waitUntilExit()
  defer { try? FileManager.default.removeItem(atPath: file) }
  guard let data = try? Data(contentsOf: URL(fileURLWithPath: file)), let image = NSBitmapImageRep(data: data),
    let c = image.colorAt(x: image.pixelsWide / 2, y: image.pixelsHigh / 2)?.usingColorSpace(.sRGB)
  else { return "??????" }
  return [c.redComponent, c.greenComponent, c.blueComponent].map { String(format: "%02x", Int(($0 * 255).rounded())) }.joined()
}

NSApplication.shared.setActivationPolicy(.accessory)
let panels = [true, false].flatMap { dark in sides.map { (dark, $0, panel(dark: dark, side: $0)) } }
var rows = panels.map { _ in [String]() }
func measure(_ n: Int) {
  if n == pages.count {
    print("macOS", ProcessInfo.processInfo.operatingSystemVersionString)
    print("glass  side  white  cyan   magenta yellow green  red    blue   black")
    for ((dark, side, _), row) in zip(panels, rows) {
      print((dark ? "dark " : "light"), String(format: "%4.0f", side), "", row.joined(separator: " "))
    }
    exit(0)
  }
  for (_, _, window) in panels {
    window.contentView!.layer!.backgroundColor = CGColor(srgbRed: pages[n][0], green: pages[n][1], blue: pages[n][2], alpha: 1)
  }
  DispatchQueue.main.asyncAfter(deadline: .now() + 2) {
    for (i, (_, _, window)) in panels.enumerated() { rows[i].append(seen(window)) }
    measure(n + 1)
  }
}
measure(0)
NSApplication.shared.run()
