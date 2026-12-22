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
    func userNotificationCenter(
        _ center: UNUserNotificationCenter, willPresent notification: UNNotification,
        withCompletionHandler present: @escaping (UNNotificationPresentationOptions) -> Void
    ) {
        let target = Push.Target(notification: notification.request.content.userInfo)
        present(target == .chat ? [] : [.banner, .sound])
    }

    func userNotificationCenter(
        _ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse,
        withCompletionHandler done: @escaping () -> Void
    ) {
        let content = response.notification.request.content
        if let target = Push.Target(notification: content.userInfo) { app.show(target) }
        done()
    }
}
