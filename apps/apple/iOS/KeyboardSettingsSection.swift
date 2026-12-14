import SwiftUI
import UIKit

/// Options for the Copiera keyboard. iOS lists the keyboard on Copiera's own page in Settings,
/// so the button goes there.
struct KeyboardSettingsSection: View {
    @Environment(\.openURL) private var openURL

    var body: some View {
        @Bindable var feed = KeyboardFeed.shared
        Section {
            Toggle("Show History in Keyboard", isOn: $feed.showsHistory)
            Toggle("Save New Copies When the Keyboard Opens", isOn: $feed.savesNewCopies)
            Button("Add the Keyboard in iOS Settings") {
                if let url = URL(string: UIApplication.openSettingsURLString) { openURL(url) }
            }
        } header: {
            Text("Keyboard")
        } footer: {
            Text("Under Keyboards, turn on Copiera and Allow Full Access, then switch to it with the globe key to type your snippets and recent copies. Sensitive items are never shown, and Copiera never sends what you type.")
        }
    }
}
