import UIKit

/// The one private API call of the sideload build, kept apart from everything else.
///
/// `UIPasteboard.changedNotification` only reaches apps in the foreground. The private
/// `PBServerConnection` class (Pasteboard framework, loaded by UIKit) has a class method,
/// `beginListeningToPasteboardChangeNotifications`, after which the pasteboard server posts
/// `com.apple.pasteboard.changed` to this process in the background too. Taken from AltStore's Clip
/// (`PasteboardMonitor.swift`). It is undocumented and may stop working in any iOS release, so
/// `BackgroundCapture` falls back to polling `changeCount` when it is missing.
enum PrivatePasteboard {
    static let changedNotification = Notification.Name("com.apple.pasteboard.changed")

    /// Starts the change notifications. Returns false when the call is unavailable (the
    /// simulator, or an iOS version without it).
    static func beginListening() -> Bool {
        #if targetEnvironment(simulator)
        return false
        #else
        _ = UIPasteboard.general.changeCount // makes sure UIKit has loaded the Pasteboard framework
        let selector = NSSelectorFromString("beginListeningToPasteboardChangeNotifications")
        guard let connectionClass = NSClassFromString("PBServerConnection") else { return false }
        let connection = connectionClass as AnyObject
        guard connection.responds(to: selector) else { return false }
        _ = connection.perform(selector)
        return true
        #endif
    }
}
