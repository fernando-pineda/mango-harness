import HarnessProtocol
import SwiftUI
import UIKit

enum ChiefArt {
    struct Paint: Identifiable {
        let id: String
        let label: LocalizedStringKey
        let base: UInt32
        let edge: UInt32
        var ring: UInt32?

        var isRainbow: Bool { id == "custom" }
    }

    struct Choice: Identifiable {
        let id: String
        let label: LocalizedStringKey
    }

    static let shapes = [
        Choice(id: "diamante", label: "Diamond"), Choice(id: "escudo", label: "Shield"),
        Choice(id: "bean", label: "Bean"), Choice(id: "squircle", label: "Squircle"),
        Choice(id: "pebble", label: "Pebble"),
    ]

    static let expressions = [
        Choice(id: "neutral", label: "Neutral"), Choice(id: "feliz", label: "Happy"),
        Choice(id: "enojado", label: "Angry"), Choice(id: "esceptico", label: "Skeptical"),
        Choice(id: "sorprendido", label: "Surprised"), Choice(id: "curioso", label: "Curious"),
        Choice(id: "dudoso", label: "Doubtful"), Choice(id: "sospecha", label: "Suspicious"),
        Choice(id: "preocupado", label: "Worried"), Choice(id: "triste", label: "Sad"),
        Choice(id: "guino", label: "Wink"), Choice(id: "serio", label: "Serious"),
        Choice(id: "calma", label: "Calm"), Choice(id: "inclinado", label: "Tilted"),
        Choice(id: "confundido", label: "Confused"),
    ]

    static let paints = [
        Paint(id: "azul", label: "Periwinkle blue", base: 0x8fa8f0, edge: 0x5e78c4),
        Paint(id: "menta", label: "Mint", base: 0xa8dcd7, edge: 0x6fb3ac),
        Paint(id: "lavanda", label: "Lavender", base: 0xb3a2ee, edge: 0x7c69c4),
        Paint(id: "rosa", label: "Pastel pink", base: 0xe9a3cf, edge: 0xbd6fa0),
        Paint(id: "coral", label: "Coral red", base: 0xeb9492, edge: 0xbf6462),
        Paint(id: "durazno", label: "Peach", base: 0xf2c68e, edge: 0xc98f3a, ring: 0xd97724),
        Paint(id: "celeste", label: "Sky blue", base: 0xa6d8f5, edge: 0x6fa6c9),
        Paint(id: "lima", label: "Soft lime", base: 0xd7e8a3, edge: 0xa3b96a),
        Paint(id: "salvia", label: "Sage green", base: 0xa9d8ba, edge: 0x72ab88),
        Paint(id: "custom", label: "Multicolor", base: 0xc58fd8, edge: 0x8a5aa8),
    ]

    static let ink = Color(hex: 0x161616)

    static let rainbow = LinearGradient(
        stops: [
            .init(color: Color(hex: 0xa8dcd7), location: 0),
            .init(color: Color(hex: 0xb3a2ee), location: 0.34),
            .init(color: Color(hex: 0xe9a3cf), location: 0.66),
            .init(color: Color(hex: 0xf2c68e), location: 1),
        ], startPoint: .topLeading, endPoint: .bottomTrailing)

    static let wheel = AngularGradient(
        colors: [0x8fa8f0, 0xb3a2ee, 0xe9a3cf, 0xf2c68e, 0xd7e8a3, 0xa8dcd7, 0x8fa8f0]
            .map { Color(hex: $0) }, center: .center, angle: .degrees(120))

    static func shape(_ id: String) -> String { known(id, in: shapes, or: "bean") }

    static func expression(_ id: String) -> String { known(id, in: expressions, or: "neutral") }

    static func paint(_ id: String) -> Paint {
        paints.first { $0.id == id } ?? paints[5]
    }

    private static func known(_ id: String, in choices: [Choice], or fallback: String) -> String {
        choices.contains { $0.id == id } ? id : fallback
    }
}

struct ChiefSilhouette: View {
    let shape: String
    let color: String
    let size: CGFloat

    var body: some View {
        let shape = ChiefArt.shape(shape)
        let paint = ChiefArt.paint(color)
        ZStack {
            Image(decorative: "chief-side-\(shape)").resizable().foregroundStyle(
                Color(hex: paint.edge))
            if paint.isRainbow {
                Image(decorative: "chief-front-\(shape)").resizable().foregroundStyle(
                    ChiefArt.rainbow)
            } else {
                Image(decorative: "chief-front-\(shape)").resizable().foregroundStyle(
                    Color(hex: paint.base))
            }
        }
        .frame(width: size, height: size)
        .accessibilityHidden(true)
    }
}

struct ChiefAvatar: View {
    let avatar: Settings.Avatar
    let size: CGFloat

    var body: some View {
        let unit = size / 46
        ChiefSilhouette(shape: avatar.shape, color: avatar.color, size: size)
            .overlay(alignment: .topLeading) {
                Image(decorative: "chief-face-\(ChiefArt.expression(avatar.expression))")
                    .resizable()
                    .foregroundStyle(ChiefArt.ink)
                    .frame(width: 44 * unit, height: 44 * unit)
                    .offset(x: -5 * unit, y: 0.8 * unit)
            }
            .accessibilityHidden(true)
    }
}

struct AgentAvatar: View {
    static let fallback = "tito"

    let shape: String
    let size: CGFloat

    var body: some View {
        Image(UIImage(named: "agent-\(shape)") ?? UIImage(named: "agent-\(Self.fallback)")!)
            .resizable()
            .frame(width: size, height: size)
            .accessibilityHidden(true)
    }
}

struct DeployedAvatar: View {
    let agent: Agents.Agent
    let profiles: [Settings.AgentProfile]
    let size: CGFloat

    private var profile: Settings.AgentProfile? {
        if let profileId = agent.profileId,
            let found = profiles.first(where: { $0.id == profileId })
        {
            return found
        }
        return profiles.first {
            $0.name.compare(agent.name, options: .caseInsensitive) == .orderedSame
        }
    }

    var body: some View {
        if let profile {
            ChiefAvatar(avatar: profile.avatar, size: size)
        } else {
            AgentAvatar(shape: agent.avatar.shape, size: size)
        }
    }
}

extension Image {
    init(_ image: UIImage) { self.init(uiImage: image) }
}
