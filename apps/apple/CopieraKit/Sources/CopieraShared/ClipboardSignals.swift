import CoreFoundation

/// Names the iOS app and its extensions share to coordinate across processes.
public enum ClipboardSignals {
    /// Pasteboard type Copiera adds to everything it copies, so its own copies are not saved again.
    public static let copieraItemType = "io.github.vovnit.copiera.item"

    /// Pasteboard type password managers add to secrets (nspasteboard.org convention).
    public static let concealedType = "org.nspasteboard.ConcealedType"

    /// Category and identifier of the sideload build's "Clipboard Changed" notification. The reader
    /// extension handles the category; one identifier means a new copy replaces the last notice.
    public static let changedCategory = "io.github.vovnit.copiera.clipboard-changed"
    public static let changedNotification = "io.github.vovnit.copiera.clipboard-changed"

    /// Darwin notification an extension posts after dropping an item into the inbox, so a running
    /// app imports it right away.
    public static let inboxChanged = "io.github.vovnit.copiera.inbox-changed"

    /// The keyboard posts this when it opens, so a running app refreshes the keyboard snapshot.
    public static let keyboardOpened = "io.github.vovnit.copiera.keyboard-opened"

    /// The app posts this after writing a new keyboard snapshot, so an open keyboard reloads it.
    public static let keyboardSnapshotChanged = "io.github.vovnit.copiera.keyboard-snapshot-changed"

    /// Posts a Darwin notification, which every process observing `name` receives.
    public static func post(_ name: String) {
        CFNotificationCenterPostNotification(
            CFNotificationCenterGetDarwinNotifyCenter(), CFNotificationName(name as CFString), nil, nil, true
        )
    }
}
