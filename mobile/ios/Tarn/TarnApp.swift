// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import SwiftUI

@main struct TarnApp: App {
    @UIApplicationDelegateAdaptor private var scenes: Scenes
    @Environment(\.scenePhase) private var phase
    @State private var keys: [JSON] = []

    init() {
        Core.shared.open()
    }

    var body: some Scene {
        WindowGroup {
            if let state = Core.shared.phone {
                PhoneView(state: state)
                    .onOpenURL { url in
                        guard url.isFileURL else { return _ = Core.shared.call(command("appLink", ["url": url.absoluteString])) }
                        Picker.handOver(url, 1 << 20) { path, _ in Core.shared.call(command("spaceFile", ["path": path])) }
                    }
                    .onReceive(NotificationCenter.default.publisher(for: UIScene.willDeactivateNotification)) { note in
                        if let cover = state.cover, let scene = note.object as? UIWindowScene { Cover.shared.show(on: scene, cover, state.look) }
                    }
                    .onReceive(NotificationCenter.default.publisher(for: UIScene.didActivateNotification)) { _ in Cover.shared.hide() }
                    .onReceive(NotificationCenter.default.publisher(for: UIApplication.didReceiveMemoryWarningNotification)) { _ in Core.shared.device("critical") }
            } else {
                Text("Tarn cannot open its data folder. Close Tarn and open it again.").multilineTextAlignment(.center).padding(24)
            }
        }
        .onChange(of: phase, initial: true) {
            Core.shared.front(phase == .active)
            if phase == .background {
                Core.shared.call(command("assistant", ["act": "voiceAway"]))
                Core.shared.call(command("away"))
            }
        }
        .onChange(of: Core.shared.screen, initial: true) { keys = (Core.shared.call(command("shortcuts")) as? JSON)?.list("pressed") ?? [] }
        .commands { Keys(keys: keys) }
    }
}

/// Tarn has one window. The mini window of a link from another app is a scene of its own, which `mini_window.rs` fills.
private final class Scenes: NSObject, UIApplicationDelegate {
    func application(_: UIApplication, didFinishLaunchingWithOptions _: [UIApplication.LaunchOptionsKey: Any]?) -> Bool {
        tarn_launched()
        return true
    }

    func application(_ app: UIApplication, configurationForConnecting session: UISceneSession, options: UIScene.ConnectionOptions) -> UISceneConfiguration {
        let scene = UISceneConfiguration(name: nil, sessionRole: session.role)
        if Bare.mini(session, options) || app.connectedScenes.contains(where: { !($0.delegate is Bare) && $0.session != session }) { scene.delegateClass = Bare.self }
        return scene
    }
}

/// A scene without a window of SwiftUI's. A second one of Tarn's own goes again, and the first comes to the front.
private final class Bare: NSObject, UIWindowSceneDelegate {
    static func mini(_ session: UISceneSession, _ options: UIScene.ConnectionOptions) -> Bool {
        let name = "de.quavon.tarn.mini"
        return session.userInfo?[name] != nil || options.userActivities.contains { $0.activityType == name }
    }

    func scene(_: UIScene, willConnectTo session: UISceneSession, options: UIScene.ConnectionOptions) {
        guard !Self.mini(session, options) else { return }
        let app = UIApplication.shared
        app.requestSceneSessionDestruction(session, options: nil)
        if let own = app.connectedScenes.first(where: { !($0.delegate is Bare) }) { app.activateSceneSession(for: UISceneSessionActivationRequest(session: own.session)) }
    }
}

/// Lies over everything while something of a private space or burner tab may show and Tarn is not in
/// front, so the app switcher and the picture the system keeps for it show none of it.
private final class Cover {
    static let shared = Cover()
    private var window: UIWindow?

    func show(on scene: UIWindowScene, _ mode: Mark, _ look: Look) {
        guard window == nil else { return }
        let cover = UIWindow(windowScene: scene)
        cover.windowLevel = .alert + 1
        cover.rootViewController = UIHostingController(rootView: Hidden(mode: mode, look: look))
        cover.isHidden = false
        window = cover
    }

    func hide() {
        window?.isHidden = true
        window = nil
    }

    private struct Hidden: View {
        let mode: Mark
        let look: Look

        var body: some View {
            VStack(spacing: 14) {
                Icon(mode.glyph, 44)
                Text(mode.note).font(.callout).multilineTextAlignment(.center)
            }
            .foregroundStyle(look.text)
            .padding(40)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(look.page.solid)
            .ignoresSafeArea()
        }
    }
}
