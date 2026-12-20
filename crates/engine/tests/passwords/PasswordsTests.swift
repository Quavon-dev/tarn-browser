// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

// A synthetic, non-persistent WebKit document. No Keychain operation or external page.
import AppKit
import WebKit

enum Failure: Error { case check(String) }
func check(_ value: Bool, _ label: String) throws {
    if !value { throw Failure.check(label) }
}
@main
struct Tests {
    static func csv() throws {
        let header = "Title,URL,Username,Password,Notes,OTPAuth\r\n"
        let sample =
            "\u{feff}" + header + "x,https://EXAMPLE.test:443/login,one,\"a,\"\"b\",\"line1\r\nline2\",\r\n"
            + "y,https://example.test:9443/,two,тест,,\r\n" + "z,http://example.test/,three,x,,\r\n"
            + "z,https://example.test/,t,,,\r\n" + "z,https://other.invalid/,,no-name,,"
        for stride in [1, 2, 3, 7, 256, 1024] {
            var reader = SafariCSV()
            var found = [(Login, String)]()
            let add: SafariCSV.Visit = { found.append(($0, $1)) }
            let bytes = Data(sample.utf8)
            for i in Swift.stride(from: 0, to: bytes.count, by: stride) {
                try reader.append(bytes.subdata(in: i..<min(i + stride, bytes.count)), visit: add)
            }
            try reader.finish(visit: add)
            try check(found.count == 3 && reader.skipped == 2, "row counts")
            try check(found[0].0.origin == "https://example.test" && found[0].1 == "a,\"b", "quoted field")
            try check(found[1].0.site == "example.test:9443" && found[1].1 == "тест", "unicode and port")
            try check(found[2].0.name == "", "empty username")
            try check(Login(key: found[0].0.key) == found[0].0, "identity")
        }
        let invalid = [
            "", "not a CSV", "URL,Username,Password,Password\n", header + "\"unfinished", header + "a,b",
            header + "a,b,c,\u{0},e,f",
        ]
        for text in invalid {
            var parser = SafariCSV()
            do {
                try parser.append(Data(text.utf8)) { _, _ in }
                try parser.finish { _, _ in }
                throw Failure.check("accepted invalid export")
            } catch is PasswordFailure {}
        }
        for site in [
            "file:///tmp/x", "javascript:1", "https://u@bad.test", "http://example.test", "https://bad.test./",
            "https://example.test\\@other.test",
        ] {
            try check(Login.canonical(site) == nil, "reject origin")
        }
        try check(Login("https://example.test", "name\u{202e}") == nil, "reject bidi")
        let temporary = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: temporary, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: temporary) }
        let input = temporary.appendingPathComponent("Passwords.csv")
        let zipped = temporary.appendingPathComponent("Test.zip")
        try Data(sample.utf8).write(to: input)
        let zip = Process()
        zip.executableURL = URL(fileURLWithPath: "/usr/bin/zip")
        zip.arguments = ["-q", "-j", zipped.path, input.path]
        try zip.run()
        zip.waitUntilExit()
        for file in [input, zipped] {
            var count = 0
            let bytes = try SafariExport.snapshot(file)
            _ = try SafariExport.parse(bytes) { _, _ in }
            try Data("invalid".utf8).write(to: file, options: .atomic)
            let skipped = try SafariExport.parse(bytes) { _, _ in count += 1 }
            try check(count == 3 && skipped == 2, "CSV and ZIP use the validated snapshot")
        }
        let vault = Vault(id: UUID().uuidString)
        let editor = Vault(id: vault.id)
        try editor.requireActive()
        vault.retire()
        do {
            try editor.requireActive()
            throw Failure.check("a pending editor retained access after retirement")
        } catch PasswordFailure.cancelled {}
        print("PASS  CSV, ZIP, malformed exports, HTTPS and account boundaries")
    }

    @MainActor static func web() async throws {
        _ = NSApplication.shared
        let config = WKWebViewConfiguration()
        config.websiteDataStore = .nonPersistent()
        let view = WKWebView(frame: NSRect(x: 0, y: 0, width: 700, height: 540), configuration: config)
        let start = URL(string: "https://accounts.example.test/login")!
        let html = """
            <!doctype html><meta http-equiv="Content-Security-Policy" content="default-src 'none';style-src 'unsafe-inline'">
            <form id="box" method="post"><input id="u" autocomplete="username"><input id="p" type="password" autocomplete="current-password"></form>
            <input id="otp" autocomplete="one-time-code"><input id="new" type="password" autocomplete="new-password">
            <input id="email" type="email"><input id="search" type="search">
            """
        view.loadHTMLString(html, baseURL: start)
        for _ in 0..<100 {
            if !view.isLoading { break }
            try await Task.sleep(nanoseconds: 50_000_000)
        }
        let script = try String(contentsOfFile: "crates/engine/src/passwords/fields.js", encoding: .utf8)
        let world = WKContentWorld.world(name: "tarn-local-passwords-v1")
        func page(_ body: String) async throws -> Any? {
            try await view.evaluateJavaScript(body)
        }
        func request(_ action: String, _ nonce: String = "sample", _ origin: String = "https://accounts.example.test")
            async throws -> Any?
        {
            try await view.callAsyncJavaScript(
                script,
                arguments: ["operation": action, "origin": origin, "nonce": nonce, "username": "fixture", "secret": "test-only"],
                in: nil, contentWorld: world)
        }
        _ = try await page("document.getElementById('u').focus()")
        try check(try await request("inspect") is [String: NSNumber], "focus login")
        try check(try await page("typeof window.tarnFields") as? String == "undefined", "isolation")
        try check(try await request("fill") as? Bool == true, "fill")
        try check(try await page("u.value==='fixture' && p.value==='test-only'") as? Bool == true, "both fields")
        try check(try await request("fill") as? Bool == false, "single use")
        _ = try await request("inspect")
        _ = try await page("p.focus()")
        try check(try await request("fill") as? Bool == false, "changed focus")
        _ = try await request("inspect")
        try check(try await request("fill", "other") as? Bool == false, "wrong nonce")
        try check(try await request("inspect", "sample", "https://other.test") as? Bool == false, "wrong origin")
        _ = try await request("inspect")
        _ = try await page("box.action='https://other.test/'")
        try check(try await request("fill") as? Bool == false, "changed form destination")
        _ = try await page("""
            box.insertAdjacentHTML('beforeend', '<input type=hidden name=action>');
            p.focus()
            """)
        try check(try await request("inspect") as? Bool == false, "native form properties are authoritative")
        _ = try await page("box.querySelectorAll('input[type=hidden]').forEach(e => e.remove()); box.action='/'; p.focus()")
        _ = try await request("inspect")
        _ = try await page("box.insertAdjacentHTML('beforeend', '<button formaction=https://other.test/>Go</button>')")
        try check(try await request("fill") as? Bool == false, "cross-origin submit override")
        _ = try await page("box.querySelector('button').remove(); p.name='password'; p.focus()")
        _ = try await request("inspect")
        _ = try await page("box.method='get'")
        try check(try await request("fill") as? Bool == false, "refuse a password in the URL")
        _ = try await page("box.method='post'; p.focus()")
        _ = try await request("inspect")
        _ = try await page("p.replaceWith(p.cloneNode()); document.getElementById('p').focus()")
        try check(try await request("fill") as? Bool == false, "replaced input")
        _ = try await request("inspect")
        _ = try await page("p.style.opacity=0")
        try check(try await request("fill") as? Bool == false, "hidden field")
        for id in ["otp", "search"] {
            _ = try await page("document.getElementById('\(id)').focus()")
            try check(try await request("inspect") as? Bool == false, "unrelated input")
        }
        _ = try await page("document.getElementById('new').focus()")
        _ = try await request("inspect")
        try check(try await request("fill") as? Bool == false, "no saved login on registration")
        _ = try await request("inspect")
        try check(try await request("new") as? Bool == true, "generated password")
        _ = try await page("document.getElementById('email').focus()")
        let email = try await request("inspect") as? [String: NSNumber]
        try check(email?["hasPassword"]?.boolValue == false, "username only step")
        // A two-field JS card like the one in the regression report. The app
        // is not yet key at the simulated owner reply. No real LA or Keychain.
        _ = try await page("""
            document.body.innerHTML = '<div id="card"><div><input id="mail" type="email" placeholder="name@example.com"></div>' +
                '<div><input id="pw" type="password"><button type="button">Show</button></div><button>Sign in</button></div>';
            window.inputCount=0;
            document.addEventListener('input', e => { if (e instanceof InputEvent) ++inputCount; });
            document.getElementById('mail').focus();
            """)
        let pair = try await request("inspect") as? [String: NSNumber]
        try check(pair?["hasPassword"]?.boolValue == true, "recognise a JS login card")
        try check(try await page("Object.getOwnPropertySymbols(mail).includes(Symbol.for('tarn.local-password-field'))") as? Bool == false,
                  "no page-world markers")
        var probes = 0
        let returned = await PasswordReturn.wait {
            probes += 1
            return probes < 5 ? .restoring : .ready
        }
        try check(returned && probes == 5, "delayed window reactivation")
        try check(try await request("fill") as? Bool == true, "fill after delayed return")
        try check(try await page("mail.value==='fixture' && pw.value==='test-only' && inputCount===2") as? Bool == true,
                  "both controls and their input events")
        _ = try await page("mail.value=''; pw.value=''; pw.focus()")
        _ = try await request("inspect")
        try check(try await request("fill") as? Bool == true, "start from password")
        try check(try await page("mail.value==='fixture' && pw.value==='test-only'") as? Bool == true, "pair in both directions")
        _ = try await page("pw.value=''; mail.value=''; mail.focus()")
        _ = try await request("inspect")
        _ = try await page("pw.replaceWith(pw.cloneNode())")
        try check(try await request("fill") as? Bool == false, "refuse replaced companion control")
        _ = try await page("card.insertAdjacentHTML('beforeend','<input type=password>')")
        let ambiguous = try await request("inspect") as? [String: NSNumber]
        try check(ambiguous?["hasPassword"]?.boolValue == false, "do not infer ambiguous password")
        _ = try await page("""
            document.body.innerHTML = '<div id="host"></div>';
            const outer = document.getElementById('host').attachShadow({mode:'open'});
            const inner = outer.appendChild(document.createElement('div')).attachShadow({mode:'open'});
            inner.innerHTML = '<form method="post"><input autocomplete="username"><input type="password"></form>';
            inner.querySelector('input').focus()
            """)
        try check(try await request("inspect") is [String: NSNumber], "nested open shadow input")
        try check(try await request("fill") as? Bool == true, "fill in open shadow form")
        try check(try await page("inner.querySelector('input[type=password]').value === 'test-only'") as? Bool == true, "shadow pair")
        _ = try await request("inspect")
        _ = try await page("document.getElementById('host').setAttribute('aria-hidden', 'true')")
        try check(try await request("fill") as? Bool == false, "hidden shadow host")
        probes = 0
        let cancelled = await PasswordReturn.wait {
            probes += 1
            return probes == 1 ? .restoring : (probes == 2 ? .invalid : .ready)
        }
        try check(!cancelled && probes == 2, "invalidated request stays cancelled")
        try check(!(await PasswordReturn.wait { .restoring }), "no indefinite pending request")
        print("PASS  delayed owner return, JS cards, paired inputs, cancellation, timeout, replacement, ambiguity")
        print("PASS  isolated WKWebView, login, registration, two-step, focus, replay, origin, visibility, OTP")
    }
    @MainActor static func menus() throws {
        let parent = NSWindow(contentRect:NSRect(x:0,y:0,width:650,height:600),styleMask:.borderless,backing:.buffered,defer:true)
        let themes = [
            [0x121820,0xe8eef5,0xa4aebb,0x89b4f8,0x272f3a],
            [0xf4f6f9,0x0f1b28,0x434f60,0x2563c4,0xe2e6eb]
        ]
        for (index, colours) in themes.enumerated() {
            var tokens = [Float]()
            for colour in colours {
                for shift in [16,8,0] { tokens.append(Float((colour >> shift) & 255) / 255) }
            }
            tokens += [12,14,12]
            let palette = tokens.withUnsafeBufferPointer { Palette($0.baseAddress!) }
            let origin = "https://accounts.example.test"
            let logins = ["alex@example.test","work@example.test"].compactMap { Login(origin,$0) }
            var choice:Int?
            let menu = PasswordMenu(parent:parent,field:NSRect(x:120,y:550,width:330,height:42),
                origin:origin,accounts:logins,fresh:false,colours:palette){choice=$0}
            try check(!menu.key(36) && choice == nil, "no default selection")
            try check(menu.key(125) && menu.key(36) && choice == 0, "keyboard selection")
            let card = menu.window.contentView!
            card.layoutSubtreeIfNeeded()
            try check(card.bounds.width == 330 && card.bounds.height == 140, "compact card")
            if let folder = ProcessInfo.processInfo.environment["TARN_MENU_RENDER"] {
                let bitmap=card.bitmapImageRepForCachingDisplay(in:card.bounds)!
                card.cacheDisplay(in:card.bounds,to:bitmap)
                let picture = bitmap.representation(using:.png,properties:[:])!
                try picture.write(to:URL(fileURLWithPath:folder + "/passwords-\(index).png"))
            }
            menu.hide()
        }
        print("PASS  dark and light native menus, dimensions and keyboard selection")
    }
    @MainActor static func main() async {
        do {
            try csv()
            try await web()
            try menus()
        } catch {
            print("FAIL  \(error)")
            exit(1)
        }
    }
}
