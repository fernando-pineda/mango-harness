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
            ScrollView {
                VStack(alignment: .leading, spacing: 24) {
                    switch mode {
                    case .components:
                        componentsGallery
                    case .providers:
                        providersGallery
                    }
                }
                .padding(.horizontal, 16)
                .padding(.top, 16)
                .padding(.bottom, 32)
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .background(Board.backgroundFull)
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
    }
#endif
