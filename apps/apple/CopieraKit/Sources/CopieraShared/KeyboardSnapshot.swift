import Foundation

/// What the keyboard extension shows: a small read-only copy of the history and the snippets that
/// the iOS app writes into the App Group.
///
/// The keyboard can't open the database, which lives in the app's own container (see
/// `AppGroup.dataDirectory`), and a keyboard has too little memory for the core anyway. So the
/// app publishes recent text items that aren't sensitive, plus every snippet, whenever they change
/// and when it goes to the background. It does so only while the keyboard is in use: the keyboard
/// touches a marker each time it opens, and the app removes the snapshot when the keyboard hasn't
/// opened for `KeyboardSnapshot.unusedAfter`.
public struct KeyboardSnapshot: Codable, Sendable, Equatable {
    public struct Clip: Codable, Sendable, Equatable, Identifiable {
        /// Text categories only: the keyboard types text.
        public enum Kind: String, Codable, Sendable {
            case text, link, code, color, email, phone
        }

        public var id: String
        public var kind: Kind
        public var text: String
        /// The name the user gave the item, if any.
        public var title: String?
        public var pinned: Bool

        public init(id: String, kind: Kind, text: String, title: String? = nil, pinned: Bool = false) {
            self.id = id
            self.kind = kind
            self.text = text
            self.title = title
            self.pinned = pinned
        }
    }

    public struct Snippet: Codable, Sendable, Equatable, Identifiable {
        public var id: String
        public var title: String
        public var keyword: String?
        /// The template, expanded by `SnippetTemplate` when the keyboard types it.
        public var body: String

        public init(id: String, title: String, keyword: String? = nil, body: String) {
            self.id = id
            self.title = title
            self.keyword = keyword
            self.body = body
        }
    }

    /// Off when the user hid the history from the keyboard; snippets are always included.
    public var showsHistory: Bool
    /// The keyboard saves new copies when it opens (Settings › Keyboard in the app).
    public var savesNewCopies: Bool
    public var clips: [Clip]
    public var snippets: [Snippet]
    public var updatedAt: Date

    public init(showsHistory: Bool, savesNewCopies: Bool, clips: [Clip], snippets: [Snippet], updatedAt: Date = .now) {
        self.showsHistory = showsHistory
        self.savesNewCopies = savesNewCopies
        self.clips = clips
        self.snippets = snippets
        self.updatedAt = updatedAt
    }

    /// Most items the keyboard lists.
    public static let maxClips = 60
    /// Longer items are left out: they are rarely typed, and the keyboard's memory is small.
    public static let maxClipLength = 10_000
    /// The app stops publishing when the keyboard hasn't opened for this long.
    public static let unusedAfter: TimeInterval = 30 * 24 * 60 * 60

    /// Same items and options, whenever it was written.
    public func hasSameContent(as other: KeyboardSnapshot?) -> Bool {
        guard let other else { return false }
        return showsHistory == other.showsHistory && savesNewCopies == other.savesNewCopies
            && clips == other.clips && snippets == other.snippets
    }
}

// MARK: - Storage

extension KeyboardSnapshot {
    private static var fileURL: URL { AppGroup.keyboardDirectory.appending(path: "snapshot.json") }
    private static var markerURL: URL { AppGroup.keyboardDirectory.appending(path: "opened") }

    /// The published snapshot, or nil if there is none or the keyboard can't read the App Group
    /// (no Full Access).
    public static func load() -> KeyboardSnapshot? {
        guard let data = try? Data(contentsOf: fileURL) else { return nil }
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .millisecondsSince1970
        return try? decoder.decode(KeyboardSnapshot.self, from: data)
    }

    /// Called by the app. Atomic, so the keyboard never reads half a file.
    public func save() throws {
        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .millisecondsSince1970
        let data = try encoder.encode(self)
        try data.write(to: Self.fileURL, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
    }

    public static func remove() {
        try? FileManager.default.removeItem(at: fileURL)
    }

    /// Called by the keyboard each time it opens.
    public static func markKeyboardOpened() {
        try? Data().write(to: markerURL, options: .atomic)
    }

    /// When the keyboard last opened with Full Access, if ever.
    public static var keyboardLastOpened: Date? {
        (try? markerURL.resourceValues(forKeys: [.contentModificationDateKey]))?.contentModificationDate
    }

    /// Whether the app should keep publishing.
    public static var keyboardInUse: Bool {
        guard let opened = keyboardLastOpened else { return false }
        return opened.timeIntervalSinceNow > -unusedAfter
    }
}
