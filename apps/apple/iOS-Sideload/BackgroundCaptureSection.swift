import CopieraKit
import SwiftUI
import UIKit

/// Settings › Background Saving, in the sideload build only.
struct BackgroundCaptureSection: View {
    @Environment(ClipboardWatcher.self) private var watcher
    @Environment(\.openURL) private var openURL
    private let capture = BackgroundCapture.shared

    var body: some View {
        Section {
            Toggle("Save Copies in the Background", isOn: Binding(
                get: { capture.isEnabled },
                set: { on in
                    // Tapping a notification opens Copiera, which then saves the copy itself.
                    if on { watcher.autoSaveOnOpen = true }
                    Task { await capture.setEnabled(on) }
                }
            ))
            if capture.isEnabled {
                LabeledContent("Status") { Text(statusTitle) }
                if let problem {
                    Text(problem)
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                    Button("Open Settings") {
                        if let url = URL(string: UIApplication.openSettingsURLString) { openURL(url) }
                    }
                }
            }
        } header: {
            Text("Background Saving")
        } footer: {
            Text("Copiera keeps running with low-precision location updates and shows a notification when you copy something. Swipe it down to save the item without opening Copiera. Your location is never stored or sent. This uses private iOS interfaces, so it is only in the sideloaded build.")
        }
    }

    private var statusTitle: LocalizedStringResource {
        switch capture.status {
        case .off: "Off"
        case .waitingForPermission: "Waiting for permission"
        case .on, .onWhileUsing: "On"
        case .locationDenied: "Location access is off"
        case .notificationsDenied: "Notifications are off"
        }
    }

    private var problem: LocalizedStringResource? {
        switch capture.status {
        case .onWhileUsing:
            "Set Location to Always so Copiera keeps watching after it is closed or the device restarts."
        case .locationDenied:
            "Copiera needs location access to keep running in the background."
        case .notificationsDenied:
            "Copiera saves background copies from its notifications. Allow notifications for Copiera."
        case .off, .waitingForPermission, .on:
            nil
        }
    }
}
