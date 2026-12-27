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
        viewingFile = nil
        isPaletteOpen = false
        switch target {
        case .agent(let id): show(agent: id)
        case .bot(let id): show(bot: id)
        case .botGroup(let id): show(botGroup: id)
        case .group(let id):
            if client?.workspace.agents.groups.first(where: { $0.id == id })?.isBotGroup == true {
                show(botGroup: id)
            } else {
                show(group: id)
            }
        case .chat:
            (sheet, pages) = (nil, [])
            chat.focused = nil
            chat.isUsageOpen = false
            chat.isLearningOpen = false
            chat.isWatchersOpen = false
        }
    }

    func shouldPresent(target: Push.Target, gateRef: Push.GateRef?) -> Bool {
        var viewingAgent: String?
        var viewingBot: String?
        var viewingBotGroup: String?
        var viewingGroup: String?
        if browser == nil, sheet == .agents, let current = agentPath.last {
            switch current {
            case .agent(let id): viewingAgent = id
            case .bot(let id): viewingBot = id
            case .botGroup(let id): viewingBotGroup = id
            case .group(let id): viewingGroup = id
            }
        }
        let agents = client?.workspace.agents ?? .defaultValue
        let hasState = client?.hasState ?? false
        return Push.shouldPresent(
            target: target,
            gateRef: gateRef,
            in: agents,
            hasState: hasState,
            viewingAgent: viewingAgent,
            viewingBot: viewingBot,
            viewingBotGroup: viewingBotGroup,
            viewingGroup: viewingGroup
        )
    }

    func pruneResolvedGateNotifications(in agents: Agents.State) async {
        let center = UNUserNotificationCenter.current()
        let delivered = await center.deliveredNotifications()
        let stale = delivered.compactMap { item -> String? in
            guard let ref = Push.GateRef(notification: item.request.content.userInfo),
                !Push.isGateOpen(ref, in: agents)
            else { return nil }
            return item.request.identifier
        }
        if !stale.isEmpty {
            center.removeDeliveredNotifications(withIdentifiers: stale)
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
