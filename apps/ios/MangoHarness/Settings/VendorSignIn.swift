import HarnessProtocol
import HarnessSync
import SafariServices
import SwiftUI

struct AuthorizeButton: View {
    @Environment(AppModel.self) private var app
    @Environment(\.openURL) private var openURL
    let server: Connectors.Server
    let page: URL
    @State private var isSigningIn = false

    var body: some View {
        let vendor = VendorReturn(authorization: page)
        Button("Authorize") {
            if vendor == nil { openURL(page) } else { isSigningIn = true }
        }
        .buttonStyle(OutlineButtonStyle(height: 36, ink: Theme.text))
        .accessibilityLabel("Authorize \(server.name)")
        .fullScreenCover(isPresented: $isSigningIn) {
            if let vendor {
                VendorSignIn(name: server.name, page: page, vendor: vendor) { answer in
                    isSigningIn = false
                    finish(answer)
                }
            }
        }
    }

    private func finish(_ answer: Result<String, any Error>) {
        switch answer {
        case .success(let callback):
            app.perform(
                .connectors(.completeAuthorization(callbackUrl: callback)),
                done: "\(server.name) connected")
        case .failure: app.notify("Could not receive the answer from \(server.name).")
        }
    }
}

private struct VendorSignIn: View {
    @Environment(\.scenePhase) private var phase
    let name: String
    let page: URL
    let vendor: VendorReturn
    let onAnswer: (Result<String, any Error>) -> Void
    @State private var visit = 0
    @State private var listening = 0
    @State private var wasPaused = false
    @State private var isTelling = false
    @State private var grace = UIBackgroundTaskIdentifier.invalid

    var body: some View {
        SafariPage(url: page)
            .id(visit)
            .ignoresSafeArea()
            .task(id: listening) {
                do {
                    onAnswer(.success(try await vendor.wait()))
                } catch is CancellationError {
                } catch {
                    onAnswer(.failure(error))
                }
            }
            .onChange(of: phase) { _, phase in
                switch phase {
                case .background: stayAwake()
                case .active: comeBack()
                default: break
                }
            }
            .alert("iOS paused the app", isPresented: $isTelling) {
                Button("Start again") { visit += 1 }
                Button("Stay here", role: .cancel) {}
            } message: {
                Text(
                    "The answer from \(name) may have been lost while you were away. If the page does not move on, start again."
                )
            }
    }

    private func stayAwake() {
        grace = UIApplication.shared.beginBackgroundTask {
            wasPaused = true
            release()
        }
    }

    private func comeBack() {
        release()
        guard wasPaused else { return }
        wasPaused = false
        listening += 1
        isTelling = true
    }

    private func release() {
        UIApplication.shared.endBackgroundTask(grace)
        grace = .invalid
    }
}

private struct SafariPage: UIViewControllerRepresentable {
    let url: URL

    func makeUIViewController(context: Context) -> SFSafariViewController {
        SFSafariViewController(url: url)
    }

    func updateUIViewController(_ controller: SFSafariViewController, context: Context) {}
}
