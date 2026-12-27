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
        _ center: UNUserNotificationCenter,
        willPresent notification: UNNotification,
        withCompletionHandler completionHandler: @escaping (UNNotificationPresentationOptions) ->
            Void
    ) {
        let userInfo = notification.request.content.userInfo
        let target = Push.Target(notification: userInfo)
        let gateRef = Push.GateRef(notification: userInfo)
        let identifier = notification.request.identifier
        nonisolated(unsafe) let present = completionHandler
        Self.onMain {
            guard let target else {
                present([.banner, .sound])
                return
            }
            let shouldShow = self.app.shouldPresent(target: target, gateRef: gateRef)
            if !shouldShow {
                UNUserNotificationCenter.current().removeDeliveredNotifications(
                    withIdentifiers: [identifier])
                present([])
            } else {
                present([.banner, .sound])
            }
        }
    }

    nonisolated func userNotificationCenter(
        _ center: UNUserNotificationCenter,
        didReceive response: UNNotificationResponse,
        withCompletionHandler completionHandler: @escaping () -> Void
    ) {
        let target = Push.Target(notification: response.notification.request.content.userInfo)
        nonisolated(unsafe) let done = completionHandler
        Self.onMain {
            if let target { self.app.show(target) }
            done()
        }
    }

    private nonisolated static func onMain(_ work: @escaping @MainActor () -> Void) {
        if Thread.isMainThread {
            MainActor.assumeIsolated(work)
        } else {
            DispatchQueue.main.async {
                MainActor.assumeIsolated(work)
            }
        }
    }
}
