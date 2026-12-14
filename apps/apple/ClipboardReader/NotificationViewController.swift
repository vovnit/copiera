import CopieraShared
import UIKit
import UniformTypeIdentifiers
import UserNotifications
import UserNotificationsUI

/// Runs when the user expands Copiera's "Clipboard Changed" notification (sideload build). A
/// visible notification extension counts as foreground, so it may read the clipboard, which the
/// app in the background may not. It drops the item into the App Group inbox, tells the app, and
/// closes. Like the share extension it never opens the database.
///
/// It shows no preview of what it saved: notifications can be expanded on the Lock Screen.
final class NotificationViewController: UIViewController, UNNotificationContentExtension {
    private enum Outcome {
        case saved, alreadySaved, empty, failed

        var message: String {
            switch self {
            case .saved: String(localized: "Saved to Copiera")
            case .alreadySaved: String(localized: "Already in Copiera")
            case .empty: String(localized: "Nothing to save")
            case .failed: String(localized: "Copiera couldn’t save the clipboard")
            }
        }
    }

    private let label = UILabel()

    override func viewDidLoad() {
        super.viewDidLoad()
        label.font = .preferredFont(forTextStyle: .headline)
        label.adjustsFontForContentSizeCategory = true
        label.textAlignment = .center
        label.numberOfLines = 0
        label.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(label)
        NSLayoutConstraint.activate([
            label.leadingAnchor.constraint(equalTo: view.layoutMarginsGuide.leadingAnchor),
            label.trailingAnchor.constraint(equalTo: view.layoutMarginsGuide.trailingAnchor),
            label.centerYAnchor.constraint(equalTo: view.centerYAnchor),
        ])
    }

    func didReceive(_ notification: UNNotification) {
        // Read before dismissing: a dismissed extension can no longer read the clipboard.
        let outcome = Self.saveClipboard()
        label.text = outcome.message
        UIAccessibility.post(notification: .announcement, argument: outcome.message)
        if outcome == .saved { ClipboardSignals.post(ClipboardSignals.inboxChanged) }
        Task {
            try? await Task.sleep(for: .milliseconds(outcome == .failed ? 2000 : 700))
            extensionContext?.dismissNotificationContentExtension()
            // Keep a failed notice so the user can try again.
            if outcome != .failed {
                UNUserNotificationCenter.current().removeDeliveredNotifications(withIdentifiers: [ClipboardSignals.changedNotification])
            }
        }
    }

    /// Reads the clipboard the way the app does (`ClipboardWatcher.read`). Without "Allow" for Paste
    /// from Other Apps, iOS asks first.
    private static func saveClipboard() -> Outcome {
        let pasteboard = UIPasteboard.general
        let types = pasteboard.types
        if types.contains(ClipboardSignals.copieraItemType) { return .alreadySaved }
        let concealed = types.contains(ClipboardSignals.concealedType)
        do {
            if let url = pasteboard.url, !pasteboard.hasStrings {
                try Inbox.drop(Inbox.Item(url: url.absoluteString, concealed: concealed))
            } else if let text = pasteboard.string {
                try Inbox.drop(Inbox.Item(text: text, concealed: concealed))
            } else if pasteboard.hasImages, let data = imageData(pasteboard), let png = ImageTools.pngData(data) {
                try Inbox.drop(Inbox.Item(concealed: concealed), image: png)
            } else {
                return .empty
            }
            return .saved
        } catch {
            return .failed
        }
    }

    /// The original bytes when possible: decoding into a UIImage first costs memory extensions
    /// don't have for large photos.
    private static func imageData(_ pasteboard: UIPasteboard) -> Data? {
        for type in [UTType.png, .heic, .jpeg, .tiff, .gif] {
            if let data = pasteboard.data(forPasteboardType: type.identifier) { return data }
        }
        return pasteboard.image?.pngData()
    }
}
