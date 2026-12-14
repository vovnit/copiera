import CopieraCore
import CopieraKit
import SwiftUI
import UIKit
import UniformTypeIdentifiers

/// iOS lets apps read the clipboard only while in the foreground, and asks the user each time
/// unless they chose "Allow" in Settings › Copiera › Paste from Other Apps. So:
///
/// * Detecting *that* something new was copied is free (`changeCount`, `hasStrings` never prompt).
/// * With "Save on open" on, Copiera reads it right away (the user has allowed pasting).
/// * Otherwise a banner offers the system Paste button, which never prompts.
@MainActor
@Observable
final class ClipboardWatcher {
    private(set) var hasNewContent = false
    @ObservationIgnored private var observer: NSObjectProtocol?
    @ObservationIgnored private let defaults = UserDefaults.standard

    /// Read new clipboard content automatically when Copiera opens (needs "Allow" for
    /// Paste from Other Apps, or iOS asks every time).
    var autoSaveOnOpen: Bool {
        get {
            access(keyPath: \.autoSaveOnOpen)
            return defaults.bool(forKey: "autoSaveOnOpen")
        }
        set {
            withMutation(keyPath: \.autoSaveOnOpen) { defaults.set(newValue, forKey: "autoSaveOnOpen") }
        }
    }

    private var lastChangeCount: Int {
        get { defaults.object(forKey: "lastChangeCount") as? Int ?? -1 }
        set { defaults.set(newValue, forKey: "lastChangeCount") }
    }

    static let supportedTypes: [UTType] = [.plainText, .url, .image]

    func check(model: AppModel) {
        if observer == nil {
            observer = NotificationCenter.default.addObserver(
                forName: UIPasteboard.changedNotification, object: nil, queue: .main
            ) { [weak self, weak model] _ in
                MainActor.assumeIsolated {
                    if let model { self?.check(model: model) }
                }
            }
        }
        let pasteboard = UIPasteboard.general
        guard pasteboard.changeCount != lastChangeCount else { return }
        // Reading `types` never prompts. Copiera's own copies (also when they come back through
        // Universal Clipboard) are already in the history.
        guard pasteboard.hasStrings || pasteboard.hasURLs || pasteboard.hasImages,
              !pasteboard.types.contains(ClipboardSignals.copieraItemType) else {
            lastChangeCount = pasteboard.changeCount
            return
        }
        if autoSaveOnOpen, let request = Self.read(pasteboard) {
            model.capture(request)
            markSeen()
        } else {
            hasNewContent = true
        }
    }

    func markSeen() {
        lastChangeCount = UIPasteboard.general.changeCount
        hasNewContent = false
    }

    /// Our own copies must not reappear as "new".
    func didWrite() { markSeen() }

    /// Direct read (may show the system "Allow Paste" prompt).
    static func read(_ pasteboard: UIPasteboard) -> CaptureRequest? {
        var request = CaptureRequest()
        request.concealed = pasteboard.types.contains(ClipboardSignals.concealedType)
        if let url = pasteboard.url, !pasteboard.hasStrings {
            request.text = url.absoluteString
        } else if let text = pasteboard.string {
            request.text = text
        } else if let image = pasteboard.image, let png = image.pngData() {
            fill(&request, png: png)
        } else {
            return nil
        }
        return request
    }

    /// From the system Paste button (never prompts).
    static func read(_ providers: [NSItemProvider]) async -> CaptureRequest? {
        guard let provider = providers.first else { return nil }
        var request = CaptureRequest()
        if provider.hasItemConformingToTypeIdentifier(UTType.url.identifier),
           let url = await load(URL.self, from: provider) {
            request.text = url.absoluteString
        } else if provider.hasItemConformingToTypeIdentifier(UTType.plainText.identifier),
                  let text = await load(String.self, from: provider) {
            request.text = text
        } else if provider.hasItemConformingToTypeIdentifier(UTType.image.identifier),
                  let data = await loadData(type: .image, from: provider),
                  let png = ImageTools.pngData(data) {
            fill(&request, png: png)
        } else {
            return nil
        }
        return request
    }

    private static func load<T: Transferable & Sendable>(_ type: T.Type, from provider: NSItemProvider) async -> T? {
        await withCheckedContinuation { continuation in
            _ = provider.loadTransferable(type: type) { result in
                continuation.resume(returning: try? result.get())
            }
        }
    }

    private static func loadData(type: UTType, from provider: NSItemProvider) async -> Data? {
        await withCheckedContinuation { continuation in
            _ = provider.loadDataRepresentation(for: type) { data, _ in
                continuation.resume(returning: data)
            }
        }
    }

    private static func fill(_ request: inout CaptureRequest, png: Data) {
        guard let size = ImageTools.pixelSize(png) else { return }
        request.imagePng = png
        request.imageThumbnailPng = ImageTools.thumbnailPNG(png)
        request.imageWidth = size.width
        request.imageHeight = size.height
    }

    /// Puts an item back on the clipboard, marked as Copiera's own. Sensitive items stay on this
    /// device and expire.
    func write(_ content: ClipContent) {
        var item: [String: Any] = [ClipboardSignals.copieraItemType: Data()]
        if let text = content.text { item[UTType.utf8PlainText.identifier] = text }
        if let html = content.html { item[UTType.html.identifier] = html }
        if let path = content.imagePath, content.text == nil,
           let png = (try? Data(contentsOf: URL(filePath: path))) ?? UIImage(contentsOfFile: path)?.pngData() {
            item[UTType.png.identifier] = png
        }
        var options: [UIPasteboard.OptionsKey: Any] = [:]
        if content.sensitive {
            item[ClipboardSignals.concealedType] = Data()
            options[.localOnly] = true
            options[.expirationDate] = Date.now.addingTimeInterval(120)
        }
        UIPasteboard.general.setItems([item], options: options)
        didWrite()
    }
}
