import HarnessPresentation
import HarnessProtocol
import HarnessSync
import SwiftUI

struct JourneysView: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    @State private var query = ""

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                Button {
                    app.pages = []
                } label: {
                    HStack(spacing: 5) {
                        Icon("back", 19)
                        Text("Chat").type(16)
                    }
                    .foregroundStyle(Theme.text2)
                    .padding(.leading, 8)
                    .padding(.trailing, 10)
                    .frame(minHeight: 44)
                    .contentShape(.rect)
                }
                .buttonStyle(.plain)
                Spacer()
            }
            .padding(.horizontal, 6)
            .frame(minHeight: 50)
            ScrollView {
                VStack(alignment: .leading, spacing: 0) {
                    Text("Journeys").type(26, .bold).foregroundStyle(Theme.text)
                        .accessibilityAddTraits(.isHeader)
                    SearchField(prompt: "Search journeys...", text: $query).padding(.top, 10)
                    ForEach(shown) { journey in
                        JourneyRow(journey: journey) { app.pages.append(.journey(journey.id)) }
                    }
                    if shown.isEmpty {
                        Text(query.isEmpty ? "No journeys yet." : "No matches")
                            .type(15)
                            .foregroundStyle(Theme.text3)
                            .padding(.top, 24)
                    }
                }
                .padding(.horizontal, 16)
                .padding(.bottom, 24)
            }
            .scrollIndicators(.hidden)
        }
        .background(Theme.canvas)
        .toolbarVisibility(.hidden, for: .navigationBar)
    }

    private var shown: [Journeys.Journey] {
        let query = query.trimmingCharacters(in: .whitespaces)
        let journeys = client.workspace.journeys.journeys.sorted { $0.updatedAt > $1.updatedAt }
        guard !query.isEmpty else { return journeys }
        return journeys.filter { $0.title.localizedCaseInsensitiveContains(query) }
    }
}

private struct JourneyRow: View {
    @Environment(\.colorScheme) private var scheme
    let journey: Journeys.Journey
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            VStack(alignment: .leading, spacing: 0) {
                HStack(spacing: 0) {
                    ForEach(Array(journey.screens.prefix(3).enumerated()), id: \.offset) {
                        index, screen in
                        if index > 0 { Link() }
                        CaptureImage(path: screen.capture(for: scheme))
                            .frame(width: 106, height: 78)
                            .clipShape(.rect(cornerRadius: 8))
                            .overlay { RoundedRectangle(cornerRadius: 8).strokeBorder(Theme.line) }
                            .shadow(color: .black.opacity(0.14), radius: 7, y: 5)
                    }
                }
                .frame(maxWidth: .infinity)
                .frame(height: 118)
                .background(Theme.panel)
                .clipShape(.rect(cornerRadius: 16))
                Text(journey.title).type(16, .semibold).foregroundStyle(Theme.text)
                    .padding(.top, 10)
                HStack(spacing: 7) {
                    Dot(color: journey.status.color)
                    journey.summary.minimumScaleFactor(0.85)
                }
                .type(13.5)
                .foregroundStyle(Theme.muted)
                .padding(.top, 1)
            }
            .lineLimit(1)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .padding(.top, 18)
        .accessibilityElement(children: .combine)
    }

    private struct Link: View {
        var body: some View {
            Rectangle().fill(Theme.lineStrong).frame(width: 26, height: 1)
                .overlay(alignment: .trailing) {
                    Path { path in
                        path.move(to: CGPoint(x: 0, y: 0))
                        path.addLine(to: CGPoint(x: 4, y: 4))
                        path.addLine(to: CGPoint(x: 0, y: 8))
                    }
                    .stroke(Theme.lineStrong, lineWidth: 1.5)
                    .frame(width: 4, height: 8)
                }
        }
    }
}

struct CaptureImage: View {
    let path: String?
    var detail: Int?
    var onLoad: (CGSize) -> Void = { _ in }

    var body: some View {
        if let path {
            RemoteImage(path: path, detail: detail, onLoad: onLoad).background(Theme.drawerCode)
        } else {
            Theme.drawerCode
        }
    }
}

extension Journeys.Screen {
    func capture(for scheme: ColorScheme) -> String? {
        scheme == .dark ? dark ?? light : light ?? dark
    }
}

extension Journeys.Journey {
    var openComments: Int { comments.count { !$0.resolved } }

    var summary: Text {
        let open =
            openComments == 0
            ? Text("No open comments") : Text("\(openComments) open comments")
        return Text("\(Text(status.label)) · \(Text("\(screens.count) screens")) · \(open)")
    }
}

extension Journeys.Status {
    var label: LocalizedStringKey {
        switch self {
        case .published: "Published"
        case .review: "In review"
        case .approved: "Approved"
        case .changes: "Changes requested"
        }
    }

    var color: Color {
        switch self {
        case .published: Theme.muted
        case .review: Theme.blue
        case .approved: Theme.green
        case .changes: Theme.amber
        }
    }
}
