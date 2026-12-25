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
    // The real rules are tested in `engine::logins`. These only join the two parts.
    static func rules() {
        PasswordRules.account = { site, siteLength, name, nameLength, out, capacity in
            guard let site, let name, let out, siteLength + nameLength < capacity else { return -1 }
            out.update(from: site, count: siteLength)
            out[siteLength] = 32
            (out + siteLength + 1).update(from: name, count: nameLength)
            return siteLength + nameLength + 1
        }
        PasswordRules.export = { bytes, length, context, row in
            guard let bytes, length > 0 else { return -1 }
            let key = Array("https://example.test one".utf8)
            row(context, key, key.count, bytes, length)
            return 2
        }
    }

    @MainActor static func files() throws {
        try check(Login("https://example.test", "one") == nil, "no login without the shared rules")
        do {
            _ = try SafariExport.parse(Data("x".utf8))
            throw Failure.check("imported without the shared rules")
        } catch PasswordFailure.invalid {}
        rules()
        let login = Login("https://example.test", "one two")
        try check(login?.origin == "https://example.test" && login?.name == "one two", "origin and username")
        try check(login.flatMap { Login(key: $0.key) } == login, "identity")
        let sample = "Title,URL,Username,Password\n" + String(repeating: "x,https://example.test,one,тест\n", count: 5000)
        let export = try SafariExport.parse(Data(sample.utf8))
        try check(export.skipped == 2 && export.logins.count == 1, "row counts")
        try check(export.logins[0].login.name == "one" && export.logins[0].password == sample, "row bytes")
        do {
            _ = try SafariExport.parse(Data())
            throw Failure.check("accepted an empty export")
        } catch PasswordFailure.invalid {}
        let temporary = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: temporary, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: temporary) }
        let input = temporary.appendingPathComponent("Passwörter.csv")
        let zipped = temporary.appendingPathComponent("Test[1].zip")
        try Data("another file".utf8).write(to: temporary.appendingPathComponent("Test1.zip"))
        try Data(sample.utf8).write(to: input)
        let zip = Process()
        zip.executableURL = URL(fileURLWithPath: "/usr/bin/zip")
        zip.arguments = ["-q", "-j", zipped.path, input.path]
        try zip.run()
        zip.waitUntilExit()
        for file in [input, zipped] {
            let bytes = try SafariExport.snapshot(file)
            try Data("invalid".utf8).write(to: file, options: .atomic)
            try check(bytes == Data(sample.utf8), "CSV and ZIP are read once")
        }
        try Data(count: SafariExport.maxBytes + 1).write(to: input)
        do {
            _ = try SafariExport.snapshot(input)
            throw Failure.check("accepted a table over the limit")
        } catch PasswordFailure.tooLarge {}
        let vault = Vault(id: UUID().uuidString)
        try check(!vault.takesImport, "no import without the app's rule")
        PasswordRules.mayImport = { $0.pointee == 0 ? 1 : 0 }
        try check(!vault.takesImport && Vault(id: "").takesImport, "the app's rule decides by vault")
        try check(Editor.actions(saved: true, writable: true) == [.update, .delete, .add], "every action on saved logins")
        try check(Editor.actions(saved: false, writable: true) == [.add], "only adding to an empty list")
        try check(Editor.actions(saved: true, writable: false) == [.delete], "only deletion where no login is taken")
        var report = ImportReport()
        var saved = 0
        do {
            try SafariExport.store(
                Array(repeating: export.logins[0], count: 3), into: &report, allowed: { saved < 2 },
                save: { _, _ in
                    saved += 1
                    return saved == 1
                })
            throw Failure.check("an import went on after the profile refused it")
        } catch PasswordFailure.refused {}
        try check(saved == 2 && report.added == 1 && report.existing == 1, "logins written before the refusal are counted")
        do {
            try SafariExport.store(export.logins, into: &report, allowed: { false }, save: { _, _ in throw Failure.check("written") })
            throw Failure.check("an import began after the profile refused it")
        } catch PasswordFailure.refused {}
        try check(report.failed == 0, "nothing is written once refused")
        let editor = Vault(id: vault.id)
        try editor.requireActive()
        vault.retire()
        do {
            try editor.requireActive()
            throw Failure.check("a pending editor retained access after retirement")
        } catch PasswordFailure.cancelled {}
        print("PASS  CSV, ZIP, shared rules and retired vaults")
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
        _ = try await page("box.querySelector('button').remove(); p.focus()")
        _ = try await request("inspect")
        _ = try await page("box.insertAdjacentHTML('beforeend', '<input type=image formaction=https://other.test/>')")
        try check(try await request("fill") as? Bool == false, "cross-origin image button")
        try check(try await request("inspect") as? Bool == false, "no picker beside a cross-origin image button")
        _ = try await page("box.querySelector('[type=image]').remove(); p.name='password'; p.focus()")
        _ = try await request("inspect")
        _ = try await page("box.method='get'")
        try check(try await request("fill") as? Bool == false, "refuse a password in the URL")
        _ = try await page("box.removeAttribute('method'); u.value='someone else'; p.focus()")
        _ = try await request("inspect")
        try check(try await request("fill") as? Bool == true, "a form that names no method")
        try check(try await page("u.value==='fixture'") as? Bool == true, "the picked login replaces the username")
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
        try check(try await request("fill") as? Bool == true, "a login on a lone new-password field")
        for tag in ["div", "form method=post"] {
            _ = try await page("""
                document.getElementById('signup')?.remove();
                document.body.insertAdjacentHTML('beforeend', '<\(tag) id=signup><p><input id=mail1 type=email></p><p><input id=now type=password ' +
                    'autocomplete=current-password hidden></p><p><input id=one type=password autocomplete=new-password></p>' +
                    '<p><input id=two type=password autocomplete=new-password></p></\(tag.prefix(4).trimmingCharacters(in: .whitespaces))>');
                """)
            for start in ["mail1", "one", "two"] {
                _ = try await page("one.value=two.value=''; \(start).focus()")
                let info = try await request("inspect") as? [String: NSNumber]
                try check(info?["fresh"] == true && info?["hasPassword"] == true, "sign-up from \(start)")
                try check(try await request("fill") as? Bool == true, "generated password from \(start)")
                try check(try await page("one.value==='test-only' && two.value==='test-only' && now.value===''") as? Bool == true, "password and confirmation")
            }
        }
        _ = try await page("one.value=two.value=''; two.hidden=true; one.focus()")
        _ = try await request("inspect")
        try check(try await request("fill") as? Bool == true, "a confirmation that is not shown yet")
        _ = try await page("two.hidden=false; two.focus()")
        _ = try await request("inspect")
        try check(try await request("fill") as? Bool == true, "the saved login on the confirmation shown later")
        try check(try await page("one.value==='test-only' && two.value==='test-only'") as? Bool == true, "both hold the saved password")
        _ = try await page("one.value=two.value=''; now.hidden=false; mail1.focus()")
        _ = try await request("inspect")
        try check(try await request("fill") as? Bool == true, "a change form from its username")
        try check(try await page("now.value==='test-only' && !one.value && !two.value") as? Bool == true, "the saved password is the current one")
        _ = try await page("document.getElementById('signup').remove()")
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
        let headers = ["Content-Type": "text/html", "Content-Security-Policy": "sandbox allow-scripts"]
        view.loadSimulatedRequest(
            URLRequest(url: start), response: HTTPURLResponse(url: start, statusCode: 200, httpVersion: nil, headerFields: headers)!,
            responseData: Data("<input id=boxed autocomplete=username autofocus>".utf8))
        for _ in 0..<100 {
            if !view.isLoading { break }
            try await Task.sleep(nanoseconds: 50_000_000)
        }
        try check(try await page("boxed.focus(); location.origin + self.origin") as? String == start.scheme! + "://" + start.host! + "null",
                  "a sandboxed document keeps its address")
        try check(try await request("inspect") as? Bool == false, "sandboxed document")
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
        func rowLabels(_ menu: PasswordMenu) -> [String] {
            let scroll = menu.window.contentView?.subviews.compactMap { $0 as? NSScrollView }.first
            let rows = scroll?.documentView?.subviews.compactMap { $0 as? NSButton } ?? []
            return rows.map { $0.accessibilityLabel() ?? "" }
        }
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
            let start = ProcessInfo.processInfo.systemUptime
            let menu = PasswordMenu(parent:parent,field:NSRect(x:120,y:550,width:330,height:42),
                origin:origin,accounts:logins,fresh:false,colours:palette){choice=$0}
            try check(!menu.key(36, at: start) && choice == nil, "no default selection")
            func press(_ type: NSEvent.EventType) -> NSEvent {
                NSEvent.mouseEvent(
                    with: type, location: NSPoint(x: 60, y: 60), modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
                    windowNumber: menu.window.windowNumber, context: nil, eventNumber: 0, clickCount: 2, pressure: 1)!
            }
            NSApp.postEvent(press(.leftMouseUp), atStart: false)
            let row = menu.window.contentView?.hitTest(NSPoint(x: 60, y: 60)) as? NSButton
            row?.mouseDown(with: press(.leftMouseDown))
            try check(row != nil && choice == nil, "a press right after the menu appears")
            try check(menu.key(125, at: start) && menu.key(36, at: start) && choice == nil, "Return right after the menu appears")
            try check(menu.key(36, at: start + 60) && choice == 0, "keyboard selection")
            try check(rowLabels(menu) == ["alex@example.test", "work@example.test", "Add a login…"], "accessible login rows")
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
            let fresh = PasswordMenu(parent:parent,field:NSRect(x:120,y:550,width:330,height:42),
                origin:origin,accounts:logins,fresh:true,colours:palette){choice=$0}
            try check(rowLabels(fresh) == ["alex@example.test", "work@example.test", "Use a strong password…"], "accessible registration rows")
            choice = nil
            let later = ProcessInfo.processInfo.systemUptime + 1
            try check(fresh.key(126, at: later) && choice == nil, "up moves to the last row without activating it")
            try check(fresh.key(36, at: later) && choice == 2, "Return chooses the labelled action")
            fresh.hide()
        }
        print("PASS  dark and light native menus, dimensions and keyboard selection")
    }
    @MainActor static func main() async {
        do {
            try files()
            try await web()
            try menus()
        } catch {
            print("FAIL  \(error)")
            exit(1)
        }
    }
}
