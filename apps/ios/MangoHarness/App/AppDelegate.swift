import HarnessProtocol
import OSLog
import UIKit
import UserNotifications

final class AppDelegate: NSObject, UIApplicationDelegate {
    let app: AppModel
    let frozenNow: Int?

    override init() {
        #if DEBUG
            if let scene = DemoScene(arguments: CommandLine.arguments) {
                (app, frozenNow) = (scene.app, scene.now)
                super.init()
                return
            }
        #endif
        (app, frozenNow) = (AppModel(), nil)
        super.init()
    }

    func application(
        _ application: UIApplication,
        didFinishLaunchingWithOptions options: [UIApplication.LaunchOptionsKey: Any]? = nil
    ) -> Bool {
        CrashReporting.start(skipDemo: frozenNow != nil)
        UNUserNotificationCenter.current().delegate = self
        return true
    }

    func application(
        _ application: UIApplication, didRegisterForRemoteNotificationsWithDeviceToken token: Data
    ) {
        app.pushToken = token.map { String(format: "%02x", $0) }.joined()
    }

    func application(
        _ application: UIApplication,
        didFailToRegisterForRemoteNotificationsWithError error: any Error
    ) {
        AppModel.log.error("Apple gave no token for notifications: \(error)")
    }
}

extension AppDelegate: UNUserNotificationCenterDelegate {
    nonisolated func userNotificationCenter(
        _ center: UNUserNotificationCenter, willPresent notification: UNNotification
    ) async -> UNNotificationPresentationOptions {
        let userInfo = notification.request.content.userInfo
        let target = Push.Target(notification: userInfo)
        let gateRef = Push.GateRef(notification: userInfo)
        let identifier = notification.request.identifier
        guard let target else { return [.banner, .sound] }
        let shouldShow = await MainActor.run {
            self.app.shouldPresent(target: target, gateRef: gateRef)
        }
        if !shouldShow {
            center.removeDeliveredNotifications(withIdentifiers: [identifier])
            return []
        }
        return [.banner, .sound]
    }

    nonisolated func userNotificationCenter(
        _ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse
    ) async {
        let target = Push.Target(notification: response.notification.request.content.userInfo)
        if let target {
            await MainActor.run { self.app.show(target) }
        }
    }
}
