import SwiftUI

/// Запись в общий дев-лог из Swift. level: 0 debug, 1 info, 2 warn, 3 error.
func devLog(_ level: UInt8, _ source: String, _ message: String) {
    source.withCString { s in
        message.withCString { m in
            dc_log_write(level, s, m)
        }
    }
}

/// Блокировка ориентации: редактор открывается только в альбомной, остальные экраны — как угодно.
enum OrientationLock {
    static var mask: UIInterfaceOrientationMask = .allButUpsideDown

    static func set(_ new: UIInterfaceOrientationMask, scene: UIWindowScene?) {
        mask = new
        let target = scene ?? UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first
        target?.keyWindow?.rootViewController?.setNeedsUpdateOfSupportedInterfaceOrientations()
        target?.requestGeometryUpdate(.iOS(interfaceOrientations: new)) { error in
            devLog(2, "app", "Смена ориентации не удалась: \(error.localizedDescription)")
        }
    }
}

final class AppDelegate: NSObject, UIApplicationDelegate {
    func application(_ application: UIApplication,
                     supportedInterfaceOrientationsFor window: UIWindow?) -> UIInterfaceOrientationMask {
        OrientationLock.mask
    }
}

@main
struct CartoonStudioApp: App {
    @UIApplicationDelegateAdaptor(AppDelegate.self) private var appDelegate

    init() {
        dc_init()
        // Файл журнала, перехват аварий, сведения об устройстве и памяти.
        Diagnostics.start()
        let version = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "?"
        devLog(1, "app", "Приложение запущено, версия \(version)")
    }

    var body: some Scene {
        WindowGroup {
            RootView()
        }
    }
}

struct RootView: View {
    var body: some View {
        TabView {
            StudioView()
                .tabItem { Label("Студия", systemImage: "film") }

            DevLogView()
                .tabItem { Label("Дев-лог", systemImage: "list.bullet.rectangle") }
        }
    }
}
