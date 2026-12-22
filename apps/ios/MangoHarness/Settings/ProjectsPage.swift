import HarnessPresentation
import HarnessProtocol
import HarnessSync
import SwiftUI

struct ProjectsPage: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client

    var body: some View {
        SettingsScaffold(
            title: Text("Projects"), subtitle: "Registered folders and plain text instructions."
        ) {
            Button("+ Add") { app.settingsPath.append(.project(nil)) }
                .buttonStyle(SaveButtonStyle())
                .accessibilityLabel("Add project")
        } content: {
            VStack(spacing: 0) {
                ForEach(client.workspace.settings.projects) { project in
                    NavigationRow(page: .project(project.id), value: Text(project.name)) {
                        Icon("folder", 20).foregroundStyle(Theme.text3)
                        Text(project.id).mono(14).foregroundStyle(Theme.text)
                    }
                }
                Hairline()
            }
            .padding(.top, 12)
        }
    }
}

struct ProjectPage: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    @State private var draft: Settings.Project?
    @State private var isRemoving = false
    let id: String?

    var body: some View {
        let saved = client.workspace.settings.projects.first { $0.id == id }
        let blank = Settings.Project(id: "", name: "", path: "", instructions: "")
        let project = Binding {
            draft ?? saved ?? blank
        } set: {
            draft = $0
        }
        SettingsScaffold(
            title: saved.map { Text($0.name) } ?? Text("New project"), back: "Projects"
        ) {
            Button("Save") { save(project.wrappedValue) }.buttonStyle(SaveButtonStyle())
        } content: {
            VStack(alignment: .leading, spacing: 16) {
                LineField(label: "Name", text: project.name)
                LineField(label: "Path", text: project.path, isCode: true)
                VStack(alignment: .leading, spacing: 7) {
                    AreaField(
                        label: "Project instructions", text: project.instructions,
                        isCode: true)
                    Help(text: "Plain text · applies to every agent of the project.")
                }
                if let saved {
                    Button("Remove project") { isRemoving = true }
                        .buttonStyle(.plain)
                        .type(15, .medium)
                        .foregroundStyle(Theme.red)
                        .frame(minHeight: 44)
                        .confirmationDialog(
                            "Remove \(saved.name)?", isPresented: $isRemoving,
                            titleVisibility: .visible
                        ) {
                            Button("Remove project", role: .destructive) { remove(saved.id) }
                        } message: {
                            Text("The folder is not deleted from the disk.")
                        }
                }
            }
            .padding(.top, 22)
        }
    }

    private func save(_ project: Settings.Project) {
        var project = project
        project.path = project.path.trimmingCharacters(in: .whitespacesAndNewlines)
        if project.id.isEmpty {
            let projects = client.workspace.settings.projects
            guard !projects.contains(where: { $0.path == project.path }) else {
                app.notify("That folder is already a project.")
                return
            }
            project.id = ProjectTag.unusedId(for: project.path, in: projects)
        }
        guard !project.id.isEmpty else {
            app.notify("Enter the folder path.")
            return
        }
        if project.name.isEmpty { project.name = project.id }
        Task {
            if await app.attempt(.settings(.upsertProject(project)), done: "Changes saved") {
                draft = nil
                if id == nil { app.leave(.project(nil)) }
            }
        }
    }

    private func remove(_ id: String) {
        Task {
            if await app.attempt(.settings(.removeProject(id: id)), done: "Project removed") {
                app.leave(.project(id))
            }
        }
    }
}
