import HarnessPresentation
import Testing

struct BoardSpecTests {
    private func assertColor(_ name: String, _ color: BoardRGBA, matches expected: UInt32) {
        let got = color.rgbaHex
        for shift in [24, 16, 8, 0] {
            let actualChannel = Int((got >> shift) & 0xff)
            let expectedChannel = Int((expected >> shift) & 0xff)
            #expect(
                abs(actualChannel - expectedChannel) <= 1,
                "\(name): got 0x\(String(got, radix: 16)) != expected 0x\(String(expected, radix: 16))"
            )
        }
    }

    @Test func tokensMatchDesktopBrowserComputedColors() {
        let light = BoardTokens.light
        let dark = BoardTokens.dark

        let pairs: [(String, BoardRGBA, UInt32, BoardRGBA, UInt32)] = [
            ("accent400", light.accent400, 0x3392_ffff, dark.accent400, 0x3392_ffff),
            ("accent500", light.accent500, 0x2b7f_ffff, dark.accent500, 0x2b7f_ffff),
            ("accent600", light.accent600, 0x155d_fcff, dark.accent600, 0x155d_fcff),
            ("accent900", light.accent900, 0x1c39_8eff, dark.accent900, 0x1c39_8eff),
            ("textPrimary", light.textPrimary, 0x0a0a_0aff, dark.textPrimary, 0xfafa_faff),
            ("textSecondary", light.textSecondary, 0x7373_73ff, dark.textSecondary, 0x7373_73ff),
            ("textTertiary", light.textTertiary, 0xa1a1_a1ff, dark.textTertiary, 0x5252_52ff),
            (
                "textDestructive", light.textDestructive, 0xab04_16ff,
                dark.textDestructive, 0xdf3a_43ff
            ),
            ("backgroundFull", light.backgroundFull, 0xffff_ffff, dark.backgroundFull, 0x1212_12ff),
            (
                "backgroundPrimaryDefault", light.backgroundPrimaryDefault, 0xffff_ffff,
                dark.backgroundPrimaryDefault, 0x2626_26ff
            ),
            (
                "backgroundPrimaryHover", light.backgroundPrimaryHover, 0xf7f7_f7ff,
                dark.backgroundPrimaryHover, 0x4040_4099
            ),
            (
                "backgroundPrimaryActive", light.backgroundPrimaryActive, 0xebeb_ebff,
                dark.backgroundPrimaryActive, 0x2626_26ff
            ),
            (
                "backgroundTertiaryDefault", light.backgroundTertiaryDefault, 0xebeb_ebff,
                dark.backgroundTertiaryDefault, 0x2626_26ff
            ),
            (
                "borderButtonDefault", light.borderButtonDefault, 0xebeb_ebff,
                dark.borderButtonDefault, 0x4040_40ff
            ),
            (
                "borderButtonHover", light.borderButtonHover, 0xd4d4_d4ff,
                dark.borderButtonHover, 0x7373_73ff
            ),
            (
                "borderButtonActive", light.borderButtonActive, 0xa1a1_a1ff,
                dark.borderButtonActive, 0x5252_52ff
            ),
            (
                "borderButtonWhite", light.borderButtonWhite, 0xffff_ffff,
                dark.borderButtonWhite, 0x2727_2aff
            ),
            (
                "buttonGhostBackground", light.buttonGhostBackground, 0xdbea_feff,
                dark.buttonGhostBackground, 0x1c39_8eff
            ),
            (
                "buttonGhostHover", light.buttonGhostHover, 0xbedb_ffff,
                dark.buttonGhostHover, 0x193c_b8ff
            ),
            (
                "buttonGhostForeground", light.buttonGhostForeground, 0x1447_e6ff,
                dark.buttonGhostForeground, 0x8ec5_ffff
            ),
            (
                "switchOnChipStart", light.switchOnChipStart, 0x2273_ffff,
                dark.switchOnChipStart, 0x2273_ffff
            ),
            (
                "switchOnChipEnd", light.switchOnChipEnd, 0x144b_e9ff,
                dark.switchOnChipEnd, 0x144b_e9ff
            ),
            (
                "notificationErrorBackground", light.notificationErrorBackground, 0xffe4_e6ff,
                dark.notificationErrorBackground, 0xa500_3680
            ),
            ("statusLimeText", light.statusLimeText, 0x3c63_00ff, dark.statusLimeText, 0x7ccf_00ff),
            ("statusDotGreen", light.statusDotGreen, 0x00c9_50ff, dark.statusDotGreen, 0x00c9_50ff),
            (
                "statusDotYellow", light.statusDotYellow, 0xf0b1_00ff,
                dark.statusDotYellow, 0xf0b1_00ff
            ),
            ("statusDotRed", light.statusDotRed, 0xff20_56ff, dark.statusDotRed, 0xff20_56ff),
            ("skeletonSheen", light.skeletonSheen, 0xffff_ffbf, dark.skeletonSheen, 0xffff_ff13),
        ]

        for (name, lightValue, expectedLight, darkValue, expectedDark) in pairs {
            assertColor("\(name).light", lightValue, matches: expectedLight)
            assertColor("\(name).dark", darkValue, matches: expectedDark)
        }
    }

    @Test func componentMetricsMatchRunePort() {
        #expect(BoardButtonSize.medium.height == 36)
        #expect(BoardButtonSize.medium.radius == 10)
        #expect(BoardButtonSize.medium.iconSize == 20)
        #expect(BoardButtonSize.small.height == 32)
        #expect(BoardButtonSize.small.radius == 8)
        #expect(BoardButtonSize.small.iconSize == 18)
        #expect(BoardButtonSize.xs.height == 24)
        #expect(BoardButtonSize.xs.radius == 4)
        #expect(BoardButtonSize.xs.iconSize == 14)

        #expect(BoardCloseSize.xxs.side == 16)
        #expect(BoardCloseSize.xs.side == 20)
        #expect(BoardCloseSize.sm.side == 24)
        #expect(BoardCloseSize.md.side == 32)

        #expect(BoardFieldSize.medium.height == 36)
        #expect(BoardFieldSize.small.height == 32)
        #expect(BoardTokens.light.shadowCard.count == 1)
        #expect(BoardTokens.dark.shadowCard.count == 1)
        #expect(BoardTokens.light.shadowSidebar.count == 3)
        #expect(BoardTokens.dark.shadowSidebar.count == 3)

        #expect(BoardRingSize.md.diameter == 24)
        #expect(BoardRingSize.md.logoSize == 11)
        #expect(BoardRingSize.lg.diameter == 32)
        #expect(BoardRingSize.lg.logoSize == 15)
    }

    @Test func typeScaleMatchesDesktop() {
        let expected: [(BoardTypeStyle, Double, Double, Double, BoardTypeWeight)] = [
            (.title1Medium, 24, 34, 0, .medium),
            (.title2Medium, 20, 26, 0, .medium),
            (.title3Medium, 18, 26, 0, .medium),
            (.headlineMedium, 16, 22, 0, .medium),
            (.bodyRegular, 14, 20, 0, .regular),
            (.bodyMedium, 14, 20, 0, .medium),
            (.body2Regular, 13, 18, 0, .regular),
            (.body2Medium, 13, 18, 0, .medium),
            (.caption1Regular, 12, 16, 0.15, .regular),
            (.caption1Medium, 12, 16, 0.15, .medium),
            (.caption1Semibold, 12, 16, 0.15, .semibold),
        ]
        #expect(expected.count == BoardTypeStyle.allCases.count)
        for (style, size, lineHeight, tracking, weight) in expected {
            #expect(style.size == size)
            #expect(style.lineHeight == lineHeight)
            #expect(style.tracking == tracking)
            #expect(style.weight == weight)
        }
    }

    @Test func buttonGradientsAndShadowsAreDistinctAcrossModes() {
        #expect(BoardTokens.light.buttonPrimary.disabled != BoardTokens.dark.buttonPrimary.disabled)
        #expect(BoardTokens.light.buttonDanger.disabled != BoardTokens.dark.buttonDanger.disabled)
        #expect(BoardTokens.light.shadowDropdown.count == 2)
        #expect(BoardTokens.dark.shadowDropdown.count == 2)
        let allInset = BoardTokens.light.shadowCheckboxSelected.allSatisfy(\.inset)
        #expect(allInset)
    }
}
