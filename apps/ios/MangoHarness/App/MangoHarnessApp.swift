import SwiftUI

@main
struct MangoHarnessApp: App {
    @UIApplicationDelegateAdaptor private var delegate: AppDelegate

    var body: some Scene {
        WindowGroup {
            RootView()
                .environment(delegate.app)
                .environment(\.frozenNow, delegate.frozenNow)
        }
    }
}
