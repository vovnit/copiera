import CopieraKit
import SwiftUI

/// Menu bar utility: no Dock icon (`LSUIElement`), a bottom panel on ⇧⌘V and a Settings window.
@main
struct CopieraMacApp: App {
    @NSApplicationDelegateAdaptor(AppDelegate.self) private var app

    var body: some Scene {
        MenuBarExtra {
            MenuContent()
                .environment(app.model)
                .environment(app.controller)
        } label: {
            Image(systemName: app.model.settings.captureEnabled ? "list.clipboard" : "list.clipboard.fill")
                .accessibilityLabel("Copiera")
        }
        Settings {
            MacSettingsView()
                .environment(app.model)
                .environment(app.controller)
        }
        .commands {
            CommandGroup(replacing: .appTermination) {
                Button("Quit Copiera") { app.controller.quit() }
                    .keyboardShortcut("q")
            }
        }
    }
}

private struct MenuContent: View {
    @Environment(AppModel.self) private var model
    @Environment(AppController.self) private var controller

    var body: some View {
        Button("Show Clipboard History") { controller.togglePanel() }
            .keyboardShortcut(controller.menuShortcut)
        Divider()
        Toggle("Pause Saving", isOn: Binding(
            get: { !model.settings.captureEnabled },
            set: { paused in model.updateSettings { $0.captureEnabled = !paused } }
        ))
        if model.vault.state == .unlocked {
            Button("Lock Sensitive Items") { model.lock() }
        }
        Divider()
        SettingsLink { Text("Settings…") }
            .keyboardShortcut(",")
        Button("Quit Copiera") { controller.quit() }
            .keyboardShortcut("q")
    }
}
