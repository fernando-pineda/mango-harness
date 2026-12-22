import SwiftUI

@main
struct MangoHarnessApp: App {
    @State private var app: AppModel
    private let frozenNow: Int?

    init() {
        #if DEBUG
            if let scene = DemoScene(arguments: CommandLine.arguments) {
                _app = State(initialValue: scene.app)
                frozenNow = scene.now
                return
            }
        #endif
        _app = State(initialValue: AppModel())
        frozenNow = nil
    }

    var body: some Scene {
        WindowGroup {
            RootView()
                .environment(app)
                .environment(\.frozenNow, frozenNow)
        }
    }
}
