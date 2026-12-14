import Foundation

/// A lock-free hand-off between the extensions / App Intents and the app: an extension writes one JSON
/// file per shared item into the App Group container, the app imports and deletes them when it
/// becomes active. Nothing here opens the database, so the extension stays tiny and safe.
public enum Inbox {
    public struct Item: Codable, Sendable {
        public var text: String?
        public var url: String?
        public var imageFile: String?
        public var sourceApp: String?
        /// Marked as private by a password manager; the engine skips it if the user chose so.
        public var concealed: Bool?

        public init(
            text: String? = nil, url: String? = nil, imageFile: String? = nil, sourceApp: String? = nil,
            concealed: Bool? = nil
        ) {
            self.text = text
            self.url = url
            self.imageFile = imageFile
            self.sourceApp = sourceApp
            self.concealed = concealed
        }
    }

    /// Called from the extensions.
    public static func drop(_ item: Item, image: Data? = nil) throws {
        let dir = AppGroup.inboxDirectory
        let id = UUID().uuidString
        var item = item
        if let image {
            let name = "\(id).png"
            try image.write(to: dir.appending(path: name), options: .atomic)
            item.imageFile = name
        }
        let data = try JSONEncoder().encode(item)
        // Write under a temporary name, then rename, so the app never sees half a file.
        let tmp = dir.appending(path: ".\(id).json")
        try data.write(to: tmp, options: .atomic)
        try FileManager.default.moveItem(at: tmp, to: dir.appending(path: "\(id).json"))
    }

    /// Pending item files, oldest first.
    public static func pendingFiles() -> [URL] {
        let files = (try? FileManager.default.contentsOfDirectory(
            at: AppGroup.inboxDirectory, includingPropertiesForKeys: [.creationDateKey]
        )) ?? []
        return files
            .filter { $0.pathExtension == "json" && !$0.lastPathComponent.hasPrefix(".") }
            .sorted { ($0.creationDate ?? .distantPast) < ($1.creationDate ?? .distantPast) }
    }
}

private extension URL {
    var creationDate: Date? { (try? resourceValues(forKeys: [.creationDateKey]))?.creationDate }
}
