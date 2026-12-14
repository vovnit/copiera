import CopieraShared
import Foundation
import Observation
import UIKit

/// State and actions of the keyboard. It reads the snapshot the app publishes
/// (`KeyboardSnapshot`) plus items still waiting in the inbox, and types into the host app
/// through `textDocumentProxy`. It never opens the database.
///
/// Without Full Access iOS gives the keyboard no App Group and no clipboard, so it can only type
/// the date and time and explain how to turn Full Access on.
@MainActor
@Observable
final class KeyboardModel {
    enum Tab: String {
        case history, snippets
    }

    enum Content {
        case needsFullAccess
        /// The app hasn't published a snapshot yet.
        case needsApp
        case ready
    }

    var tab: Tab = .history {
        didSet { defaults.set(tab.rawValue, forKey: "tab") }
    }

    private(set) var hasFullAccess = false
    private(set) var needsGlobeKey = true
    private(set) var showsHistory = true
    /// Items waiting in the inbox first (newest first), then the snapshot's.
    private(set) var clips: [KeyboardSnapshot.Clip] = []
    private(set) var snippets: [KeyboardSnapshot.Snippet] = []
    /// A short confirmation shown in place of the tabs.
    private(set) var notice: LocalizedStringResource?
    private(set) var content: Content = .needsFullAccess

    @ObservationIgnored weak var controller: UIInputViewController?
    @ObservationIgnored private var snapshot: KeyboardSnapshot?
    @ObservationIgnored private var noticeTask: Task<Void, Never>?
    /// The keyboard's own defaults (its container), not the App Group's.
    @ObservationIgnored private let defaults = UserDefaults.standard

    /// The visible keyboard, for Darwin notifications.
    private static weak var visible: KeyboardModel?
    private static var observing = false

    init() {
        tab = defaults.string(forKey: "tab").flatMap(Tab.init(rawValue:)) ?? .history
    }

    // MARK: Lifecycle

    func appear() {
        guard let controller else { return }
        hasFullAccess = controller.hasFullAccess
        needsGlobeKey = controller.needsInputModeSwitchKey
        Self.visible = self
        guard hasFullAccess else {
            content = .needsFullAccess
            return
        }
        Self.observeSnapshotChanges()
        KeyboardSnapshot.markKeyboardOpened()
        ClipboardSignals.post(ClipboardSignals.keyboardOpened)
        reload()
        if snapshot?.savesNewCopies == true { saveClipboard(automatically: true) }
    }

    func disappear() {
        if Self.visible === self { Self.visible = nil }
        noticeTask?.cancel()
        notice = nil
    }

    /// Reads the snapshot and the pending inbox items again.
    func reload() {
        guard hasFullAccess else { return }
        snapshot = KeyboardSnapshot.load()
        showsHistory = snapshot?.showsHistory ?? true
        snippets = snapshot?.snippets ?? []
        let published = snapshot?.clips ?? []
        let publishedTexts = Set(published.map(\.text))
        let pending = showsHistory ? Self.pendingClips().filter { !publishedTexts.contains($0.text) } : []
        clips = pending + published
        content = snapshot == nil && pending.isEmpty ? .needsApp : .ready
    }

    // MARK: Typing

    func insert(_ clip: KeyboardSnapshot.Clip) {
        controller?.textDocumentProxy.insertText(clip.text)
    }

    func insert(_ snippet: KeyboardSnapshot.Snippet) {
        guard let proxy = controller?.textDocumentProxy else { return }
        // Read the clipboard only when the snippet uses it: iOS may show a paste notice.
        let usesClipboard = snippet.body.range(of: "clipboard", options: .caseInsensitive) != nil
        let clipboard = usesClipboard && hasFullAccess ? UIPasteboard.general.string : nil
        let expansion = SnippetTemplate.expand(snippet.body, clipboard: clipboard)
        proxy.insertText(expansion.text)
        // Text positions count UTF-16 code units, like the expansion's cursor.
        if let cursor = expansion.cursorUTF16 {
            let back = expansion.text.utf16.count - cursor
            if back > 0 { proxy.adjustTextPosition(byCharacterOffset: -back) }
        }
    }

    func insertDate() {
        controller?.textDocumentProxy.insertText(Date.now.formatted(date: .long, time: .omitted))
    }

    func insertTime() {
        controller?.textDocumentProxy.insertText(Date.now.formatted(date: .omitted, time: .shortened))
    }

    func insertSpace() { controller?.textDocumentProxy.insertText(" ") }
    func insertReturn() { controller?.textDocumentProxy.insertText("\n") }
    func deleteBackward() { controller?.textDocumentProxy.deleteBackward() }

    // MARK: Saving

    /// Drops the clipboard's text into the inbox, like the share extension. `automatically` is the
    /// "save new copies when the keyboard opens" option: it skips what was already seen and stays
    /// quiet unless it saved something.
    func saveClipboard(automatically: Bool = false) {
        guard hasFullAccess else { return }
        let pasteboard = UIPasteboard.general
        if automatically, defaults.object(forKey: "lastChangeCount") as? Int == pasteboard.changeCount { return }
        defaults.set(pasteboard.changeCount, forKey: "lastChangeCount")

        let types = pasteboard.types
        if types.contains(ClipboardSignals.copieraItemType) {
            if !automatically { show("Already in Copiera") }
            return
        }
        let concealed = types.contains(ClipboardSignals.concealedType)
        let item: Inbox.Item
        if let url = pasteboard.url, !pasteboard.hasStrings {
            item = Inbox.Item(url: url.absoluteString, concealed: concealed)
        } else if let text = pasteboard.string, !text.isEmpty {
            item = Inbox.Item(text: text, concealed: concealed)
        } else {
            // Images are left to the share sheet: decoding photos needs more memory than a
            // keyboard has.
            if !automatically { show("Nothing to save") }
            return
        }
        do {
            try Inbox.drop(item)
        } catch {
            show("Copiera couldn’t save the clipboard")
            return
        }
        ClipboardSignals.post(ClipboardSignals.inboxChanged)
        reload()
        show("Saved to Copiera")
    }

    private func show(_ message: LocalizedStringResource) {
        noticeTask?.cancel()
        notice = message
        UIAccessibility.post(notification: .announcement, argument: String(localized: message))
        noticeTask = Task { [weak self] in
            try? await Task.sleep(for: .seconds(1.6))
            guard !Task.isCancelled else { return }
            self?.notice = nil
        }
    }

    // MARK: Sources

    /// Text items extensions saved that the app hasn't imported yet, newest first. Items marked
    /// as private are left out.
    private static func pendingClips() -> [KeyboardSnapshot.Clip] {
        let decoder = JSONDecoder()
        return Inbox.pendingFiles().reversed().compactMap { file in
            guard let data = try? Data(contentsOf: file), let item = try? decoder.decode(Inbox.Item.self, from: data),
                  item.concealed != true, let text = item.text ?? item.url, !text.isEmpty,
                  text.count <= KeyboardSnapshot.maxClipLength
            else { return nil }
            let kind: KeyboardSnapshot.Clip.Kind = item.text == nil ? .link : .text
            return KeyboardSnapshot.Clip(id: file.lastPathComponent, kind: kind, text: text)
        }
    }

    /// The app posts `keyboardSnapshotChanged` after publishing, for instance when the sideload
    /// build imports a copy while the keyboard is open.
    private static func observeSnapshotChanges() {
        guard !observing else { return }
        observing = true
        CFNotificationCenterAddObserver(
            CFNotificationCenterGetDarwinNotifyCenter(), nil, snapshotChanged,
            ClipboardSignals.keyboardSnapshotChanged as CFString, nil, .deliverImmediately
        )
    }

    fileprivate static func snapshotDidChange() {
        visible?.reload()
    }
}

nonisolated private func snapshotChanged(
    _ center: CFNotificationCenter?, _ observer: UnsafeMutableRawPointer?, _ name: CFNotificationName?,
    _ object: UnsafeRawPointer?, _ userInfo: CFDictionary?
) {
    Task { @MainActor in KeyboardModel.snapshotDidChange() }
}
