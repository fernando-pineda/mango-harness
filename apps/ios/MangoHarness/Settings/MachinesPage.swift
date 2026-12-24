import HarnessPresentation
import HarnessProtocol
import HarnessSync
import SwiftUI

struct MachinesPage: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    @State private var info: MachinesInfo?
    @State private var isLoading = false
    @State private var error: String?
    @State private var revoking: Settings.Device?

    var body: some View {
        let devices = client.workspace.settings.devices
        SettingsScaffold(
            title: Text("Machines"),
            subtitle: "Daemon host, active clients and paired devices."
        ) {
            Button("Refresh") { Task { await refresh() } }
                .buttonStyle(OutlineButtonStyle())
        } content: {
            VStack(alignment: .leading, spacing: 0) {
                if isLoading && info == nil {
                    VStack(alignment: .leading, spacing: 14) {
                        ForEach(0..<3, id: \.self) { _ in
                            VStack(alignment: .leading, spacing: 6) {
                                BoardSkeletonText(width: 160, height: 14)
                                BoardSkeletonText(width: 220, height: 12)
                            }
                            .padding(.vertical, 8)
                            Hairline()
                        }
                    }
                    .padding(.top, 16)
                } else if let info {
                    sectionTitle("Daemon host")
                    InfoRow(
                        title: Text(verbatim: info.daemon.hostname),
                        note: Text(verbatim: "\(info.daemon.os) · \(info.daemon.arch)")
                    ) {
                        Text(verbatim: "v\(info.daemon.build)").mono(12.5)
                    }
                    if !info.daemon.addrs.isEmpty {
                        InfoRow(
                            title: Text("Addresses"),
                            note: Text(verbatim: info.daemon.addrs.joined(separator: ", ")),
                            isLast: info.daemon.publicUrl == nil
                        ) { EmptyView() }
                    }
                    if let publicUrl = info.daemon.publicUrl, !publicUrl.isEmpty {
                        InfoRow(
                            title: Text("Public URL"),
                            note: Text(verbatim: publicUrl),
                            isLast: true
                        ) { EmptyView() }
                    }

                    if !info.clients.isEmpty {
                        sectionTitle("Connected clients")
                        ForEach(info.clients) { clientItem in
                            InfoRow(
                                title: Text(verbatim: clientItem.device ?? clientItem.kind),
                                note: Text(verbatim: clientItem.clientId),
                                isLast: clientItem.id == info.clients.last?.id
                            ) {
                                HStack(spacing: 6) {
                                    BoardStatusDot(tone: clientItem.active ? .green : .gray)
                                    Text(clientItem.active ? "Active" : "Idle")
                                }
                            }
                        }
                    }
                } else if let error {
                    Text(verbatim: error)
                        .type(14)
                        .foregroundStyle(Theme.muted)
                        .padding(.top, 16)
                } else if client.link != .online {
                    Text("Offline. Connect to the daemon to inspect host info.")
                        .type(14)
                        .foregroundStyle(Theme.muted)
                        .padding(.top, 16)
                }

                sectionTitle("Paired devices")
                if devices.isEmpty {
                    Text("No paired phones.")
                        .type(14.5)
                        .foregroundStyle(Theme.text3)
                        .padding(.vertical, 16)
                } else {
                    ForEach(devices) { device in
                        Ticking(every: 60) { now in
                            InfoRow(
                                title: Text(verbatim: device.name),
                                note: Text("Paired \(Moment.ago(device.pairedAt, now: now))"),
                                isLast: device.id == devices.last?.id
                            ) {
                                Button("Revoke") { revoking = device }
                                    .buttonStyle(BoardButtonStyle(kind: .danger, size: .small))
                            }
                        }
                    }
                }
            }
            .padding(.top, 8)
        }
        .task(id: client.link) { await refresh() }
        .alert(
            "Revoke \(revoking?.name ?? "")?",
            isPresented: Binding(
                get: { revoking != nil }, set: { if !$0 { revoking = nil } })
        ) {
            if let device = revoking {
                Button("Revoke", role: .destructive) {
                    app.perform(.settings(.revokeDevice(id: device.id)), done: "Device revoked")
                    revoking = nil
                }
            }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("That device will have to be paired again.")
        }
    }

    private func sectionTitle(_ title: LocalizedStringKey) -> some View {
        Text(title)
            .type(13.5, .semibold)
            .foregroundStyle(Theme.muted)
            .padding(.top, 20)
            .padding(.bottom, 6)
            .accessibilityAddTraits(.isHeader)
    }

    private func refresh() async {
        guard client.link == .online else { return }
        isLoading = true
        error = nil
        do {
            info = try await client.fetchMachines()
        } catch {
            self.error = error.localizedDescription
        }
        isLoading = false
    }
}
