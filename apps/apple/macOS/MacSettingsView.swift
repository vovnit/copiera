import CopieraCore
import CopieraKit
import SwiftUI
import UniformTypeIdentifiers

struct MacSettingsView: View {
    @Environment(AppModel.self) private var model
    @Environment(AppController.self) private var controller
    @State private var isWindowVisible = false

    var body: some View {
        TabView {
            Tab("General", systemImage: "gearshape") { Form { GeneralSection() }.formStyle(.grouped) }
            Tab("History", systemImage: "clock") { Form { HistorySettingsSection() }.formStyle(.grouped) }
            Tab("Privacy", systemImage: "lock") {
                Form {
                    PrivacySettingsSection()
                    ExcludedAppsSection()
                }
                .formStyle(.grouped)
            }
            Tab("Sync", systemImage: "arrow.triangle.2.circlepath") { Form { SyncSettingsSection() }.formStyle(.grouped) }
            Tab("Snippets", systemImage: "text.badge.plus") {
                NavigationStack { SnippetListView() }
            }
        }
        .frame(width: 560, height: 520)
        .onAppear { isWindowVisible = true }
        .onDisappear { isWindowVisible = false }
        .alert("Copiera", isPresented: Binding(
            get: { isWindowVisible && !controller.isPanelVisible && model.message != nil },
            set: { if !$0 { model.message = nil } }
        )) {
            Button("OK") { model.message = nil }
        } message: {
            Text(model.message ?? "")
        }
    }
}

private struct GeneralSection: View {
    @Environment(AppModel.self) private var model
    @Environment(AppController.self) private var controller
    @State private var trusted = Paster.canPostKeystrokes

    var body: some View {
        @Bindable var controller = controller
        Section {
            LabeledContent("Show Clipboard History") {
                ShortcutRecorder()
            }
            if let error = controller.hotKeyError {
                Text(error).font(.callout).foregroundStyle(.red)
            }
        } footer: {
            Text("⇧⌘V is also “Paste and Match Style” in many apps. If you use that, choose ⌥⌘V instead.")
        }
        Section("Pasting") {
            Toggle("Paste Directly Into the Current App", isOn: model.binding(\.pasteDirectly))
            if model.settings.pasteDirectly && !trusted {
                LabeledContent {
                    Button("Open Accessibility Settings") { Paster.openAccessibilitySettings() }
                } label: {
                    Text("Needs Accessibility permission to press ⌘V for you. Until then, items are copied and you press ⌘V.")
                        .font(.callout).foregroundStyle(.secondary)
                }
            }
            Toggle("Paste as Plain Text by Default", isOn: model.binding(\.pastePlainText))
        }
        Section("Startup") {
            Toggle("Launch at Login", isOn: $controller.launchAtLogin)
        }
        Section {
            LabeledContent("Version", value: Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "")
            LabeledContent("Core", value: coreVersion())
        }
        .onAppear { trusted = Paster.canPostKeystrokes }
    }
}

/// Click, then press the new combination. Esc cancels.
private struct ShortcutRecorder: View {
    @Environment(AppModel.self) private var model
    @Environment(AppController.self) private var controller
    @State private var recording = false
    @State private var monitor: Any?

    var body: some View {
        Button {
            recording ? stop() : start()
        } label: {
            Text(recording ? String(localized: "Type Shortcut…") : model.engine.shortcutLabel(shortcut: model.settings.shortcut))
                .monospaced()
                .frame(minWidth: 110)
        }
        .onDisappear(perform: stop)
    }

    private func start() {
        recording = true
        controller.suspendHotKey()
        monitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { event in
            if event.keyCode == 53 { // Esc
                stop()
                return nil
            }
            let flags = event.modifierFlags.intersection(.deviceIndependentFlagsMask)
            guard let key = HotKey.keyName(for: event) else { return nil }
            let shortcut = Shortcut(
                key: key,
                primary: flags.contains(.command),
                shift: flags.contains(.shift),
                alt: flags.contains(.option),
                control: flags.contains(.control),
                meta: false
            )
            guard shortcut.primary || shortcut.alt || shortcut.control else { return nil } // needs a modifier
            controller.changeShortcut(shortcut)
            stop(reRegister: false)
            return nil
        }
    }

    private func stop() { stop(reRegister: true) }

    private func stop(reRegister: Bool) {
        if let monitor { NSEvent.removeMonitor(monitor) }
        monitor = nil
        if recording && reRegister { controller.registerHotKey(model.settings.shortcut) }
        recording = false
    }
}

/// Apps whose copies are never saved (password managers are excluded by default).
private struct ExcludedAppsSection: View {
    @Environment(AppModel.self) private var model
    @State private var picking = false

    var body: some View {
        Section {
            ForEach(model.settings.excludedApps, id: \.self) { bundleID in
                HStack {
                    if let url = NSWorkspace.shared.urlForApplication(withBundleIdentifier: bundleID) {
                        Image(nsImage: NSWorkspace.shared.icon(forFile: url.path(percentEncoded: false)))
                            .resizable().frame(width: 18, height: 18)
                        Text(FileManager.default.displayName(atPath: url.path(percentEncoded: false)))
                    } else {
                        Text(bundleID).foregroundStyle(.secondary)
                    }
                    Spacer()
                    Button("Remove", systemImage: "minus.circle") {
                        model.updateSettings { $0.excludedApps.removeAll { $0 == bundleID } }
                    }
                    .labelStyle(.iconOnly)
                    .buttonStyle(.borderless)
                }
            }
            Button("Add App…") { picking = true }
                .fileImporter(isPresented: $picking, allowedContentTypes: [.application]) { result in
                    guard let url = try? result.get() else { return }
                    let accessed = url.startAccessingSecurityScopedResource()
                    defer { if accessed { url.stopAccessingSecurityScopedResource() } }
                    guard let id = Bundle(url: url)?.bundleIdentifier else { return }
                    model.updateSettings { if !$0.excludedApps.contains(id) { $0.excludedApps.append(id) } }
                }
        } header: {
            Text("Ignored Apps")
        } footer: {
            Text("Nothing copied in these apps is saved.")
        }
    }
}
