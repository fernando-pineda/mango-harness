import SwiftUI

@main
struct MangoHarnessApp: App {
    @UIApplicationDelegateAdaptor private var delegate: AppDelegate

    var body: some Scene {
        WindowGroup {
            #if DEBUG
                if let gallery = debugGalleryMode {
                    BoardGalleryView(mode: gallery)
                        .environment(\.frozenNow, 1_798_368_360_000)
                        .environment(\.locale, debugLocale)
                        .preferredColorScheme(debugColorScheme)
                } else {
                    RootView()
                        .environment(delegate.app)
                        .environment(\.frozenNow, delegate.frozenNow)
                }
            #else
                RootView()
                    .environment(delegate.app)
                    .environment(\.frozenNow, delegate.frozenNow)
            #endif
        }
    }

    #if DEBUG
        private var debugGalleryMode: BoardGalleryView.Mode? {
            let args = CommandLine.arguments
            guard let index = args.firstIndex(of: "-gallery"),
                args.indices.contains(index + 1)
            else { return nil }
            return BoardGalleryView.Mode(rawValue: args[index + 1])
        }

        private var debugColorScheme: ColorScheme? {
            let args = CommandLine.arguments
            guard let index = args.firstIndex(of: "-theme"),
                args.indices.contains(index + 1)
            else { return .dark }
            return args[index + 1] == "light" ? .light : .dark
        }

        private var debugLocale: Locale {
            let args = CommandLine.arguments
            guard let index = args.firstIndex(of: "-lang"),
                args.indices.contains(index + 1)
            else { return Locale(identifier: "en_US") }
            return Locale(identifier: args[index + 1] == "es" ? "es_MX" : "en_US")
        }
    #endif
}
