import AppIntents
import CopieraKit

/// "Save to Copiera" for Shortcuts. Pair with the built-in "Get Clipboard" action — for example
/// as a Back Tap shortcut — to save what you copied without opening the app.
struct SaveToCopieraIntent: AppIntent {
    static let title: LocalizedStringResource = "Save to Copiera"
    static let description = IntentDescription("Saves text to your Copiera history.")

    @Parameter(title: "Text", inputOptions: String.IntentInputOptions(multiline: true))
    var text: String

    static var parameterSummary: some ParameterSummary {
        Summary("Save \(\.$text) to Copiera")
    }

    func perform() async throws -> some IntentResult & ProvidesDialog {
        // Hand-off through the inbox: the app imports it on its next launch or background refresh.
        try Inbox.drop(Inbox.Item(text: text, sourceApp: "Shortcuts"))
        ClipboardSignals.post(ClipboardSignals.inboxChanged)
        return .result(dialog: "Saved to Copiera")
    }
}

struct OpenCopieraIntent: AppIntent {
    static let title: LocalizedStringResource = "Open Clipboard History"
    static let openAppWhenRun = true

    func perform() async throws -> some IntentResult { .result() }
}

struct CopieraShortcuts: AppShortcutsProvider {
    static var appShortcuts: [AppShortcut] {
        AppShortcut(
            intent: SaveToCopieraIntent(),
            phrases: ["Save to \(.applicationName)", "Save clipboard to \(.applicationName)"],
            shortTitle: "Save to Copiera",
            systemImageName: "list.clipboard"
        )
        AppShortcut(
            intent: OpenCopieraIntent(),
            phrases: ["Show my \(.applicationName) history", "Open \(.applicationName)"],
            shortTitle: "Clipboard History",
            systemImageName: "clock"
        )
    }
}
