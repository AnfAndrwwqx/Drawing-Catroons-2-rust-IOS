import SwiftUI

/// Запись в общий дев-лог из Swift. level: 0 debug, 1 info, 2 warn, 3 error.
func devLog(_ level: UInt8, _ source: String, _ message: String) {
    source.withCString { s in
        message.withCString { m in
            dc_log_write(level, s, m)
        }
    }
}

@main
struct CartoonStudioApp: App {
    init() {
        dc_init()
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
