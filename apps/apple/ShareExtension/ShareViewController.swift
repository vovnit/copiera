import CopieraShared
import UIKit
import UniformTypeIdentifiers

/// "Copiera" in the share sheet: saves text, links and images to the history.
///
/// The extension never opens the database; it drops items into the App Group inbox and the app
/// imports them. That keeps it within the share extension memory limit and avoids file-lock
/// terminations.
final class ShareViewController: UIViewController {
    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .clear
        Task { await handle() }
    }

    private func handle() async {
        let providers = (extensionContext?.inputItems as? [NSExtensionItem] ?? [])
            .flatMap { $0.attachments ?? [] }
        var saved = 0
        for provider in providers {
            if await save(provider) { saved += 1 }
        }
        if saved > 0 { ClipboardSignals.post(ClipboardSignals.inboxChanged) } // a running app imports now
        await showDone(saved > 0)
        extensionContext?.completeRequest(returningItems: nil)
    }

    private func save(_ provider: NSItemProvider) async -> Bool {
        do {
            if provider.hasItemConformingToTypeIdentifier(UTType.image.identifier) {
                let data = try await loadData(provider, type: .image)
                guard let png = ImageTools.pngData(data) else { return false }
                try Inbox.drop(Inbox.Item(), image: png)
                return true
            }
            if provider.hasItemConformingToTypeIdentifier(UTType.url.identifier) {
                let item = try await provider.loadItem(forTypeIdentifier: UTType.url.identifier)
                guard let url = item as? URL else { return false }
                try Inbox.drop(Inbox.Item(url: url.absoluteString))
                return true
            }
            if provider.hasItemConformingToTypeIdentifier(UTType.plainText.identifier) {
                let item = try await provider.loadItem(forTypeIdentifier: UTType.plainText.identifier)
                guard let text = item as? String else { return false }
                try Inbox.drop(Inbox.Item(text: text))
                return true
            }
        } catch {
            return false
        }
        return false
    }

    private func loadData(_ provider: NSItemProvider, type: UTType) async throws -> Data {
        try await withCheckedThrowingContinuation { continuation in
            _ = provider.loadDataRepresentation(for: type) { data, error in
                if let data { continuation.resume(returning: data) } else {
                    continuation.resume(throwing: error ?? CocoaError(.fileReadUnknown))
                }
            }
        }
    }

    @MainActor
    private func showDone(_ success: Bool) async {
        let label = UILabel()
        label.text = success ? String(localized: "Saved to Copiera") : String(localized: "Nothing to save")
        label.font = .preferredFont(forTextStyle: .headline)
        label.textAlignment = .center
        label.backgroundColor = .secondarySystemBackground
        label.layer.cornerRadius = 16
        label.layer.masksToBounds = true
        label.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(label)
        NSLayoutConstraint.activate([
            label.centerXAnchor.constraint(equalTo: view.centerXAnchor),
            label.centerYAnchor.constraint(equalTo: view.centerYAnchor),
            label.widthAnchor.constraint(equalToConstant: 220),
            label.heightAnchor.constraint(equalToConstant: 56),
        ])
        UIAccessibility.post(notification: .announcement, argument: label.text)
        try? await Task.sleep(for: .milliseconds(700))
    }
}
