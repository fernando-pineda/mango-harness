import HarnessProtocol
import HarnessSync
import OSLog
import UIKit
import UserNotifications

extension Push.Environment {
    fileprivate static var current: Self {
        let profile = Bundle.main.url(forResource: "embedded", withExtension: "mobileprovision")
        if let found = profile.flatMap({ try? Data(contentsOf: $0) }).flatMap(Self.init(profile:)) {
            return found
        }
        #if DEBUG
            return .sandbox
        #else
            return .production
        #endif
    }
}

extension AppModel {
    static let log = Logger(subsystem: "app.mango.harness.ios", category: "notifications")

    func askToNotify() async {
        guard let client else { return }
        do {
            guard try await client.endpoint.canNotify() else { return }
            let center = UNUserNotificationCenter.current()
            guard try await center.requestAuthorization(options: [.alert, .sound]) else { return }
            UIApplication.shared.registerForRemoteNotifications()
        } catch {
            Self.log.error("cannot ask for notifications: \(error)")
        }
    }

    func registerToNotify() async {
        guard let client, let device = client.endpoint.deviceID, let pushToken else { return }
        await tell(
            client, .register(device: device, token: pushToken, environment: .current))
    }

    func stopNotifying(from client: SyncClient) async {
        guard let device = client.endpoint.deviceID else { return }
        let limit = Task {
            try await Task.sleep(for: .seconds(3))
            client.stop()
        }
        await tell(client, .unregister(device: device))
        limit.cancel()
    }

    func show(_ target: Push.Target) {
        restore()
        guard client != nil else { return }
        browser = nil
        switch target {
        case .agent(let id): show(agent: id)
        case .chat: (sheet, pages) = (nil, [])
        }
    }

    private func tell(_ client: SyncClient, _ command: Push.Command) async {
        do {
            try await client.perform(.push(command))
        } catch {
            Self.log.notice("the daemon did not take the notification settings: \(error)")
        }
    }
}
