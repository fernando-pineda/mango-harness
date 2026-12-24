import AVFoundation
import SwiftUI
import VisionKit

struct ScannerView: View {
    let onResult: (String?) -> Void
    @State private var access = AVCaptureDevice.authorizationStatus(for: .video)

    var body: some View {
        ZStack {
            Color.black.ignoresSafeArea()
            switch access {
            case .authorized:
                CodeScanner { onResult($0) }.ignoresSafeArea()
            case .notDetermined:
                Color.clear.task {
                    _ = await AVCaptureDevice.requestAccess(for: .video)
                    access = AVCaptureDevice.authorizationStatus(for: .video)
                }
            default:
                VStack(spacing: 18) {
                    Text("Mango Harness is not allowed to use the camera.")
                        .type(16)
                        .foregroundStyle(.white)
                        .multilineTextAlignment(.center)
                    if let settingsURL = URL(string: UIApplication.openSettingsURLString) {
                        Link("Open Settings", destination: settingsURL)
                            .type(16, .semibold)
                    }
                }
                .padding(32)
            }
        }
        .overlay(alignment: .topLeading) {
            Button {
                onResult(nil)
            } label: {
                Icon("close", 20).foregroundStyle(.white).frame(width: 52, height: 52)
                    .background(.black.opacity(0.5), in: .circle)
            }
            .padding(12)
            .accessibilityLabel("Cancel")
        }
        .overlay(alignment: .bottom) {
            if access == .authorized {
                Text("Point at the Connect phone code")
                    .type(15, .medium)
                    .foregroundStyle(.white)
                    .padding(.horizontal, 16)
                    .padding(.vertical, 11)
                    .background(.black.opacity(0.6), in: .capsule)
                    .padding(.bottom, 32)
            }
        }
    }
}

private struct CodeScanner: UIViewControllerRepresentable {
    let onCode: (String) -> Void

    func makeCoordinator() -> Coordinator { Coordinator(onCode: onCode) }

    func makeUIViewController(context: Context) -> DataScannerViewController {
        let scanner = DataScannerViewController(
            recognizedDataTypes: [.barcode(symbologies: [.qr])], isHighlightingEnabled: true)
        scanner.delegate = context.coordinator
        return scanner
    }

    func updateUIViewController(_ scanner: DataScannerViewController, context: Context) {
        guard !scanner.isScanning, !context.coordinator.isDone else { return }
        try? scanner.startScanning()
    }

    static func dismantleUIViewController(
        _ scanner: DataScannerViewController, coordinator: Coordinator
    ) {
        scanner.stopScanning()
    }

    final class Coordinator: DataScannerViewControllerDelegate {
        private let onCode: (String) -> Void
        private(set) var isDone = false

        init(onCode: @escaping (String) -> Void) { self.onCode = onCode }

        func dataScanner(
            _ dataScanner: DataScannerViewController, didAdd addedItems: [RecognizedItem],
            allItems: [RecognizedItem]
        ) {
            for case .barcode(let code) in addedItems where !isDone {
                guard let text = code.payloadStringValue, text.hasPrefix("mangoharness://") else {
                    continue
                }
                isDone = true
                onCode(text)
            }
        }
    }
}
