import Foundation

/// Identifiers shared by every Apple target. Keep in sync with `project.yml` and the entitlements.
public enum AppGroup {
    /// AltStore and SideStore give each sideloaded app its own App Group ID when they re-sign it
    /// and list the new ID under `ALTAppGroups` in every bundle's Info.plist.
    public static let identifier =
        (Bundle.main.object(forInfoDictionaryKey: "ALTAppGroups") as? [String])?.first ?? "group.io.github.vovnit.copiera"
    public static let iCloudContainer = "iCloud.io.github.vovnit.copiera"
    public static let keychainService = "io.github.vovnit.copiera"

    /// The engine's data directory: the app's own Application Support folder. Deliberately *not*
    /// the App Group container: SQLite in WAL mode holds a file lock while the database is open,
    /// and iOS terminates suspended apps that hold locks in shared containers (0xdead10cc).
    public static var dataDirectory: URL {
        let dir = URL.applicationSupportDirectory.appending(path: "Copiera", directoryHint: .isDirectory)
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir
    }

    /// Drop folder shared with the share extension and App Intents running out of process.
    public static var inboxDirectory: URL { sharedDirectory("Inbox") }

    /// What the app publishes for the keyboard extension (`KeyboardSnapshot`).
    public static var keyboardDirectory: URL { sharedDirectory("Keyboard") }

    private static func sharedDirectory(_ name: String) -> URL {
        let base = FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: identifier)
            ?? URL.applicationSupportDirectory
        let dir = base.appending(path: name, directoryHint: .isDirectory)
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir
    }
}
