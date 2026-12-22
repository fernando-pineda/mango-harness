import HarnessProtocol
import SwiftUI
import VisionKit

struct ConnectView: View {
    @Environment(AppModel.self) private var app
    @State private var isScanning = false
    @State private var isPairing = false
    @State private var problem: LocalizedStringResource?

    var body: some View {
        GeometryReader { screen in
            ScrollView {
                content.frame(minHeight: screen.size.height)
            }
            .scrollBounceBehavior(.basedOnSize)
        }
        .background(Theme.canvas)
        .fullScreenCover(isPresented: $isScanning) {
            ScannerView { text in
                isScanning = false
                if let text { pair(text) }
            }
        }
    }

    private var content: some View {
        VStack(spacing: 0) {
            ChiefAvatar(avatar: .defaultValue, size: 128).padding(.top, 72)
            Text("Connect your phone")
                .type(28, .bold)
                .foregroundStyle(Theme.text)
                .padding(.top, 30)
                .accessibilityAddTraits(.isHeader)
            Text(
                "On your desktop open \(Text("Settings, General, Connect phone").font(.geist(16, .medium)).foregroundStyle(Theme.text)) and scan the code."
            )
            .type(16)
            .lineSpacing(4)
            .foregroundStyle(Theme.text3)
            .padding(.top, 10)
            VStack(spacing: 10) {
                Button {
                    if DataScannerViewController.isSupported {
                        isScanning = true
                    } else {
                        problem = "This device cannot scan. Paste the link."
                    }
                } label: {
                    HStack(spacing: 8) {
                        Icon("scan", 18)
                        Text("Scan code")
                    }
                }
                .buttonStyle(ActionButtonStyle(kind: .go, height: 52))
                PasteLinkButton { pair($0) }
            }
            .padding(.top, 34)
            .disabled(isPairing)
            if isPairing {
                ProgressView().padding(.top, 22).accessibilityLabel("Connecting")
            } else if let problem = problem ?? app.failure {
                Text(problem)
                    .type(14.5)
                    .foregroundStyle(Theme.red)
                    .padding(.top, 20)
            }
            Spacer(minLength: 24)
            VStack(spacing: 6) {
                Text("First time here?").type(15, .semibold).foregroundStyle(Theme.text2)
                Text(
                    "Mango Harness lets you talk to your coding agents and approve their work from your phone. It connects to your own Mango Harness daemon, the program that runs them on your computer or server. Install it there first. You do not need an account."
                )
                .type(14)
                .lineSpacing(3)
                .foregroundStyle(Theme.text3)
            }
            .padding(.bottom, 22)
            .accessibilityElement(children: .combine)
        }
        .multilineTextAlignment(.center)
        .padding(.horizontal, 24)
        .frame(maxWidth: .infinity)
    }

    private func pair(_ text: String) {
        isPairing = true
        problem = nil
        Task {
            problem = await app.pair(text)
            isPairing = false
        }
    }
}

private struct PasteLinkButton: View {
    let onPaste: (String) -> Void
    @State private var isAsking = false
    @State private var text = ""

    var body: some View {
        Button("Paste link") { isAsking = true }
            .buttonStyle(ActionButtonStyle(height: 52))
            .alert("Paste link", isPresented: $isAsking) {
                TextField(text: $text) { Text(verbatim: "mangoharness://connect…") }
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                Button("Cancel", role: .cancel) { text = "" }
                Button("Connect") {
                    onPaste(text)
                    text = ""
                }
            } message: {
                Text("Copy it from Settings, General, Connect phone on your desktop.")
            }
    }
}
