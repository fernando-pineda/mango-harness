#if DEBUG
    import HarnessPresentation
    import HarnessProtocol
    import SwiftUI

    /// Debug-only gallery showcasing the SwiftUI BoardUI component port and provider logos
    /// for side-by-side verification against desktop (`apps/desktop/src/ui/gallery.rs`).
    struct BoardGalleryView: View {
        enum Mode: String {
            case components = "board"
            case providers = "providers"
            case imageZoomFit = "image-zoom-fit"
            case imageZoomIn = "image-zoom-in"
            case imageZoomPanned = "image-zoom-panned"
        }

        let mode: Mode
        @State private var switchOn = true
        @State private var switchOff = false
        @State private var segment = 0
        @State private var selectedTab = 0
        @State private var searchFilled = "models"
        @State private var searchEmpty = ""
        @State private var effort = "high"

        var body: some View {
            switch mode {
            case .components, .providers:
                ScrollView {
                    VStack(alignment: .leading, spacing: 24) {
                        switch mode {
                        case .components:
                            componentsGallery
                        case .providers:
                            providersGallery
                        default:
                            EmptyView()
                        }
                    }
                    .padding(.horizontal, 16)
                    .padding(.top, 16)
                    .padding(.bottom, 32)
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                .background(Board.backgroundFull)
            case .imageZoomFit:
                imageZoomGallery(zoom: nil, focus: nil)
            case .imageZoomIn:
                imageZoomGallery(zoom: 2.5, focus: CGPoint(x: 0.5, y: 0.5))
            case .imageZoomPanned:
                imageZoomGallery(zoom: 3.0, focus: CGPoint(x: 0.85, y: 0.18))
            }
        }

        @ViewBuilder
        private var componentsGallery: some View {
            Text(verbatim: "BoardUI · SwiftUI")
                .boardFont(.title1Medium)
                .foregroundStyle(Board.textPrimary)

            gallerySection("Buttons") {
                VStack(alignment: .leading, spacing: 10) {
                    ForEach(BoardButtonKind.allCases, id: \.self) { kind in
                        HStack(spacing: 8) {
                            Button {} label: { Text(verbatim: kind.rawValue.capitalized) }
                                .buttonStyle(BoardButtonStyle(kind: kind, size: .medium))
                            Button {} label: { Text(verbatim: "Small") }
                                .buttonStyle(BoardButtonStyle(kind: kind, size: .small))
                            Button {} label: { Text(verbatim: "Xs") }
                                .buttonStyle(BoardButtonStyle(kind: kind, size: .xs))
                            Button {} label: { Text(verbatim: "Off") }
                                .buttonStyle(BoardButtonStyle(kind: kind, size: .small))
                                .disabled(true)
                        }
                    }
                    HStack(spacing: 14) {
                        Button {} label: { Text(verbatim: "Link Primary") }
                            .buttonStyle(BoardLinkButtonStyle(kind: .primary))
                        Button {} label: { Text(verbatim: "Link Secondary") }
                            .buttonStyle(BoardLinkButtonStyle(kind: .secondary))
                        Spacer()
                        BoardCloseButton(size: .xxs, label: "Close") {}
                        BoardCloseButton(size: .xs, label: "Close") {}
                        BoardCloseButton(size: .sm, label: "Close") {}
                        BoardCloseButton(size: .md, label: "Close") {}
                    }
                }
            }

            gallerySection("Switch & Segmented Control") {
                VStack(alignment: .leading, spacing: 12) {
                    HStack(spacing: 16) {
                        BoardSwitch(label: "Active", isOn: $switchOn)
                        BoardSwitch(label: "Idle", isOn: $switchOff)
                        BoardSwitch(label: "Active", isOn: .constant(true), locked: true)
                        BoardSwitch(label: "Idle", isOn: .constant(false), locked: true)
                        Spacer()
                    }
                    BoardSegmentedControl(
                        label: "Theme",
                        options: [0, 1, 2],
                        selection: segment,
                        icon: { $0 == 0 ? "moon" : ($0 == 1 ? "sun" : nil) },
                        title: { Text(verbatim: $0 == 0 ? "Dark" : ($0 == 1 ? "Light" : "System")) }
                    ) { segment = $0 }
                }
            }

            gallerySection("Tabs, Chips, Dots & Kbd") {
                VStack(alignment: .leading, spacing: 12) {
                    BoardTabList(
                        options: [0, 1],
                        selection: selectedTab,
                        title: { $0 == 0 ? "Servers" : "Watchers" }
                    ) { selectedTab = $0 }

                    Flow(spacing: 8) {
                        BoardChip(text: "neutral", color: .neutral, isMono: true)
                        BoardChip(text: "active", color: .lime)
                        BoardChip(text: "pending", color: .yellow)
                        BoardChip(text: "error", color: .rose)
                        BoardChip(text: "running", color: .blue)
                    }

                    HStack(spacing: 12) {
                        BoardStatusDot(tone: .gray)
                        BoardStatusDot(tone: .green)
                        BoardStatusDot(tone: .yellow)
                        BoardStatusDot(tone: .blue)
                        BoardStatusDot(tone: .red)
                        Spacer()
                        BoardKbd(keys: "#")
                        BoardKbd(keys: "Enter")
                        BoardKbd(keys: "Esc")
                    }
                }
            }

            gallerySection("Search & Effort Slider") {
                VStack(alignment: .leading, spacing: 10) {
                    BoardSearchField(prompt: "Search", text: $searchFilled, size: .medium)
                    BoardSearchField(prompt: "Search", text: $searchEmpty, size: .small)
                    BoardEffortSlider(
                        levels: ["low", "medium", "high", "xhigh"],
                        selected: effort
                    ) { effort = $0 }
                }
            }

            gallerySection("Menu & Radio Dots") {
                BoardMenuSurface {
                    BoardMenuLabel(title: "Provider")
                    BoardMenuItem(
                        label: Text(verbatim: "Anthropic"),
                        isSelected: true,
                        selectionStyle: .radio,
                        leading: { ProviderBadge(providerId: "anthropic", size: 16) }
                    ) {}
                    BoardMenuItem(
                        label: Text(verbatim: "Google"),
                        isSelected: false,
                        selectionStyle: .radio,
                        leading: { ProviderBadge(providerId: "google", size: 16) }
                    ) {}
                    BoardMenuDivider()
                    BoardMenuItem(
                        label: Text(verbatim: "Active"),
                        detail: Text(verbatim: "5"),
                        isSelected: true,
                        selectionStyle: .checkmark,
                        leading: { BoardStatusDot(tone: .blue) }
                    ) {}
                }
            }

            gallerySection("Toasts & Composer") {
                VStack(spacing: 10) {
                    BoardToastCard(
                        message: "Changes saved", status: .success, showCountdown: false
                    ) {}
                    BoardToastCard(
                        message: "Could not complete request",
                        description: "Check connection and try again.",
                        status: .error,
                        showCountdown: false
                    ) {}
                    BoardComposerCard(isActive: false) {
                        Text(verbatim: "Talk to Mango Harness or type #")
                            .boardFont(.bodyRegular)
                            .foregroundStyle(Board.textTertiary)
                        HStack(spacing: 6) {
                            Icon("plus", 18)
                                .foregroundStyle(Board.foregroundIconSecondary)
                                .frame(width: 36, height: 36)
                            ProviderTriggerButton(
                                providerId: "anthropic", modelName: "Claude Sonnet",
                                effort: "high"
                            ) {}
                            Spacer()
                            BoardComposerStopButton {}
                            BoardComposerSendButton {}
                        }
                    }
                }
            }

            gallerySection("Skeleton") {
                HStack(spacing: 12) {
                    BoardSkeletonCircle(size: 36)
                    VStack(alignment: .leading, spacing: 6) {
                        BoardSkeletonText(width: 140, height: 14)
                        BoardSkeletonText(width: 96, height: 12)
                    }
                    Spacer()
                }
            }
        }

        @ViewBuilder
        private var providersGallery: some View {
            let entries: [(String, String, Int)] = [
                ("anthropic", "Anthropic", 68),
                ("google", "Google", 42),
                ("openai", "OpenAI", 92),
                ("opencode", "OpenCode", 24),
                ("zcode", "ZCode", 35),
                ("fireworks", "Legacy fireworks -> OpenCode", 55),
                ("custom-vendor", "Unknown fallback", 15),
            ]

            Text(verbatim: "Provider Logos & Rings")
                .boardFont(.title1Medium)
                .foregroundStyle(Board.textPrimary)

            gallerySection("All Sizes (12 · 14 · 16 · 18 · 32pt Tile)") {
                VStack(alignment: .leading, spacing: 12) {
                    ForEach(entries, id: \.0) { id, title, _ in
                        HStack(spacing: 12) {
                            ProviderIconTile(providerId: id)
                            VStack(alignment: .leading, spacing: 4) {
                                Text(verbatim: title)
                                    .boardFont(.bodyMedium)
                                    .foregroundStyle(Board.textPrimary)
                                HStack(spacing: 10) {
                                    ProviderBadge(providerId: id, size: 12)
                                    ProviderBadge(providerId: id, size: 14)
                                    ProviderBadge(providerId: id, size: 16)
                                    ProviderBadge(providerId: id, size: 18)
                                }
                            }
                            Spacer()
                        }
                    }
                }
            }

            gallerySection("Usage Rings (Md 24pt · Lg 32pt)") {
                VStack(alignment: .leading, spacing: 12) {
                    HStack(spacing: 14) {
                        ForEach(entries.prefix(5), id: \.0) { id, title, pct in
                            UsageRing(
                                provider: sampleProvider(id: id, label: title, usedPct: pct),
                                size: 24
                            )
                        }
                    }
                    HStack(spacing: 14) {
                        ForEach(entries.prefix(5), id: \.0) { id, title, pct in
                            UsageRing(
                                provider: sampleProvider(id: id, label: title, usedPct: pct),
                                size: 32
                            )
                        }
                    }
                }
            }

            gallerySection("Usage Window Bars") {
                VStack(spacing: 12) {
                    BoardUsageWindowBar(
                        providerId: "anthropic",
                        label: Text(verbatim: "5 h window"),
                        reset: Text(verbatim: "2h 14m"),
                        usedPct: 42
                    )
                    BoardUsageWindowBar(
                        providerId: "google",
                        label: Text(verbatim: "Weekly window"),
                        reset: Text(verbatim: "3d 4h"),
                        usedPct: 76
                    )
                    BoardUsageWindowBar(
                        providerId: "openai",
                        label: Text(verbatim: "Monthly window"),
                        reset: Text(verbatim: "12h 00m"),
                        usedPct: 94
                    )
                }
            }
        }

        private func sampleProvider(id: String, label: String, usedPct: Int) -> Providers.Provider {
            let json = """
                {"id":"\(id)","label":"\(label)","available":true,"usage":{"used_pct":\(usedPct),"window":"5h"}}
                """
            return try! Wire.decoder().decode(Providers.Provider.self, from: Data(json.utf8))
        }

        private func gallerySection<Content: View>(
            _ title: String, @ViewBuilder content: () -> Content
        ) -> some View {
            VStack(alignment: .leading, spacing: 10) {
                Text(verbatim: title)
                    .boardFont(.headlineMedium)
                    .foregroundStyle(Board.textPrimary)
                content()
            }
        }

        private func imageZoomGallery(zoom: CGFloat?, focus: CGPoint?) -> some View {
            NavigationStack {
                RemoteZoomableImage(
                    image: Self.sampleChartImage(),
                    label: "architecture-overview.png",
                    debugInitialZoom: zoom,
                    debugInitialFocus: focus
                )
                .background(Color.black)
                .ignoresSafeArea(edges: .bottom)
                .navigationTitle("architecture-overview.png")
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItemGroup(placement: .topBarLeading) {
                        Link(
                            "Open link",
                            destination: URL(string: "https://example.com/overview.png")!
                        )
                        Button("Copy") {}
                    }
                    ToolbarItem(placement: .topBarTrailing) {
                        Button("Close") {}
                    }
                }
            }
            .preferredColorScheme(.dark)
        }

        private static func sampleChartImage() -> UIImage {
            let size = CGSize(width: 1600, height: 1100)
            let format = UIGraphicsImageRendererFormat()
            format.scale = 1
            let renderer = UIGraphicsImageRenderer(size: size, format: format)
            return renderer.image { ctx in
                let cg = ctx.cgContext
                UIColor(red: 0.08, green: 0.09, blue: 0.12, alpha: 1).setFill()
                cg.fill(CGRect(origin: .zero, size: size))

                // Subtle grid
                UIColor.white.withAlphaComponent(0.08).setStroke()
                cg.setLineWidth(1.5)
                for x in stride(from: 80.0, to: size.width, by: 80.0) {
                    cg.move(to: CGPoint(x: x, y: 0))
                    cg.addLine(to: CGPoint(x: x, y: size.height))
                }
                for y in stride(from: 80.0, to: size.height, by: 80.0) {
                    cg.move(to: CGPoint(x: 0, y: y))
                    cg.addLine(to: CGPoint(x: size.width, y: y))
                }
                cg.strokePath()

                // Crisp geometric cards & labels in all four quadrants for easy zoom/pan verification
                let boxes: [(CGRect, UIColor, String, String)] = [
                    (
                        CGRect(x: 90, y: 90, width: 640, height: 420),
                        UIColor(red: 0.16, green: 0.45, blue: 0.96, alpha: 1),
                        "TOP-LEFT · INGRESS",
                        "120 fps · 4.2 ms p95"
                    ),
                    (
                        CGRect(x: 870, y: 90, width: 640, height: 420),
                        UIColor(red: 0.12, green: 0.72, blue: 0.50, alpha: 1),
                        "TOP-RIGHT · DETAIL",
                        "Pinch up to 600% · Crisp vector"
                    ),
                    (
                        CGRect(x: 90, y: 590, width: 640, height: 420),
                        UIColor(red: 0.93, green: 0.60, blue: 0.16, alpha: 1),
                        "BOTTOM-LEFT · CACHE",
                        "Zero idle redraws · Clamped pan"
                    ),
                    (
                        CGRect(x: 870, y: 590, width: 640, height: 420),
                        UIColor(red: 0.67, green: 0.36, blue: 0.95, alpha: 1),
                        "BOTTOM-RIGHT · SYNC",
                        "EN / ES Parity · Accessible"
                    ),
                ]

                for (rect, accent, title, subtitle) in boxes {
                    let path = UIBezierPath(roundedRect: rect, cornerRadius: 28)
                    UIColor(red: 0.13, green: 0.15, blue: 0.20, alpha: 1).setFill()
                    path.fill()
                    accent.withAlphaComponent(0.75).setStroke()
                    path.lineWidth = 4
                    path.stroke()

                    let pill = UIBezierPath(
                        roundedRect: CGRect(
                            x: rect.minX + 36, y: rect.minY + 36, width: 22, height: 22),
                        cornerRadius: 11
                    )
                    accent.setFill()
                    pill.fill()

                    let titleAttrs: [NSAttributedString.Key: Any] = [
                        .font: UIFont.monospacedSystemFont(ofSize: 32, weight: .bold),
                        .foregroundColor: UIColor.white,
                    ]
                    (title as NSString).draw(
                        at: CGPoint(x: rect.minX + 76, y: rect.minY + 28),
                        withAttributes: titleAttrs
                    )

                    let subAttrs: [NSAttributedString.Key: Any] = [
                        .font: UIFont.systemFont(ofSize: 28, weight: .medium),
                        .foregroundColor: UIColor.white.withAlphaComponent(0.78),
                    ]
                    (subtitle as NSString).draw(
                        at: CGPoint(x: rect.minX + 36, y: rect.minY + 112),
                        withAttributes: subAttrs
                    )

                    // Mini bar chart inside each box
                    for idx in 0..<8 {
                        let barH = CGFloat(60 + ((idx * 37 + Int(rect.minX)) % 170))
                        let barRect = CGRect(
                            x: rect.minX + 40 + CGFloat(idx) * 70,
                            y: rect.maxY - 40 - barH,
                            width: 44,
                            height: barH
                        )
                        accent.withAlphaComponent(0.85).setFill()
                        UIBezierPath(roundedRect: barRect, cornerRadius: 8).fill()
                    }
                }
            }
        }
    }
#endif
