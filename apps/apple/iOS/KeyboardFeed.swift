import CopieraKit
import Foundation
import Observation

/// Keeps the keyboard's snapshot (`KeyboardSnapshot`) up to date: shortly after the history or the
/// snippets change, when Copiera goes to the background, after background refreshes, and when the
/// keyboard opens while Copiera is running. While the keyboard isn't in use it removes the
/// snapshot instead, so no second copy of the history sits in the App Group for nothing.
@MainActor
@Observable
final class KeyboardFeed {
    static let shared = KeyboardFeed()

    /// List recent copies in the keyboard. Snippets are always there.
    var showsHistory: Bool {
        get {
            access(keyPath: \.showsHistory)
            return defaults.object(forKey: "keyboardShowsHistory") as? Bool ?? true
        }
        set {
            withMutation(keyPath: \.showsHistory) { defaults.set(newValue, forKey: "keyboardShowsHistory") }
            publish()
        }
    }

    /// The keyboard saves the clipboard when it opens, if it changed.
    var savesNewCopies: Bool {
        get {
            access(keyPath: \.savesNewCopies)
            return defaults.bool(forKey: "keyboardSavesNewCopies")
        }
        set {
            withMutation(keyPath: \.savesNewCopies) { defaults.set(newValue, forKey: "keyboardSavesNewCopies") }
            publish()
        }
    }

    @ObservationIgnored private let defaults = UserDefaults.standard
    @ObservationIgnored private weak var model: AppModel?
    @ObservationIgnored private var pending: Task<Void, Never>?

    private init() {
        CFNotificationCenterAddObserver(
            CFNotificationCenterGetDarwinNotifyCenter(), nil, keyboardOpened,
            ClipboardSignals.keyboardOpened as CFString, nil, .deliverImmediately
        )
    }

    func attach(_ model: AppModel) {
        self.model = model
        model.onContentChange = { [weak self] in self?.schedule() }
    }

    /// Publishes in a moment, once a burst of changes (an import, a sync) is over.
    func schedule() {
        pending?.cancel()
        pending = Task { [weak self] in
            try? await Task.sleep(for: .seconds(2))
            guard !Task.isCancelled else { return }
            self?.publish()
        }
    }

    func publish() {
        guard let model else { return }
        publish(from: model.engine)
    }

    /// Writes the snapshot if it changed and tells an open keyboard to reload it.
    func publish(from engine: CopieraEngine) {
        pending?.cancel()
        pending = nil
        guard KeyboardSnapshot.keyboardInUse else {
            KeyboardSnapshot.remove()
            return
        }
        let snapshot = KeyboardSnapshot.make(from: engine, showsHistory: showsHistory, savesNewCopies: savesNewCopies)
        guard !snapshot.hasSameContent(as: KeyboardSnapshot.load()) else { return }
        do {
            try snapshot.save()
            ClipboardSignals.post(ClipboardSignals.keyboardSnapshotChanged)
        } catch {
            // The keyboard keeps showing the previous snapshot; the next change tries again.
        }
    }
}

nonisolated private func keyboardOpened(
    _ center: CFNotificationCenter?, _ observer: UnsafeMutableRawPointer?, _ name: CFNotificationName?,
    _ object: UnsafeRawPointer?, _ userInfo: CFDictionary?
) {
    Task { @MainActor in KeyboardFeed.shared.publish() }
}
