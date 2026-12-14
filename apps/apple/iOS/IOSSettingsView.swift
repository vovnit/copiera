import CopieraCore
import CopieraKit
import SwiftUI

struct IOSSettingsView: View {
    @Environment(ClipboardWatcher.self) private var watcher
    @Environment(\.openURL) private var openURL

    var body: some View {
        @Bindable var watcher = watcher
        NavigationStack {
            Form {
                Section {
                    Toggle("Save New Copies When Opening Copiera", isOn: $watcher.autoSaveOnOpen)
                    Button("Allow Pasting in iOS Settings") {
                        if let url = URL(string: UIApplication.openSettingsURLString) { openURL(url) }
                    }
                } header: {
                    Text("Saving")
                } footer: {
                    Text("iOS lets apps read the clipboard only while open. Set Settings › Copiera › Paste from Other Apps to Allow so Copiera can save new copies without asking. You can also share anything to Copiera, or use the “Save to Copiera” shortcut with Back Tap.")
                }
                #if COPIERA_SIDELOAD
                BackgroundCaptureSection()
                #endif
                KeyboardSettingsSection()
                HistorySettingsSection()
                PrivacySettingsSection()
                #if COPIERA_SIDELOAD
                SyncSettingsSection(supportsICloud: false)
                #else
                SyncSettingsSection()
                #endif
                Section("About") {
                    LabeledContent("Version", value: Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "")
                    LabeledContent("Core", value: coreVersion())
                }
            }
            .navigationTitle("Settings")
        }
    }
}
