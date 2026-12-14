import CopieraCore
import CopieraShared
import Foundation

/// Sync storage in the app's iCloud Drive container (`iCloud.io.github.vovnit.copiera`).
///
/// The core only needs a dumb file store: per-device append-only segments mean two devices never
/// write the same file, so iCloud's conflict handling never comes into play. Every access is
/// coordinated, which also makes iCloud download files that are not on this device yet.
/// The core calls this from a background thread; it must never run on the main thread.
public final class ICloudDriveTransport: SyncTransport, @unchecked Sendable {
    private let containerIdentifier: String
    private let lock = NSLock()
    private var cachedRoot: URL?

    public init(containerIdentifier: String = AppGroup.iCloudContainer) {
        self.containerIdentifier = containerIdentifier
    }

    /// Resolved lazily: Apple asks not to look up the ubiquity container on the main thread.
    private func root() throws -> URL {
        lock.lock()
        defer { lock.unlock() }
        if let cachedRoot { return cachedRoot }
        guard let container = FileManager.default.url(forUbiquityContainerIdentifier: containerIdentifier) else {
            throw TransportError.Failed(reason: String(localized: "iCloud Drive is off, or you aren’t signed in to iCloud."))
        }
        let root = container.appending(path: "Sync", directoryHint: .isDirectory)
        cachedRoot = root
        return root
    }

    private func url(_ path: String) throws -> URL {
        let parts = path.split(separator: "/")
        guard !parts.contains(where: { $0 == ".." || $0 == "." }) else {
            throw TransportError.Failed(reason: "invalid path \(path)")
        }
        return try parts.reduce(root()) { $0.appending(path: String($1)) }
    }

    private func coordinate<T>(_ url: URL, writing: Bool, _ body: (URL) throws -> T) throws -> T {
        var coordinationError: NSError?
        var result: Result<T, Error> = .failure(TransportError.Failed(reason: "coordination failed"))
        let coordinator = NSFileCoordinator(filePresenter: nil)
        if writing {
            coordinator.coordinate(writingItemAt: url, options: .forReplacing, error: &coordinationError) { u in
                result = Result { try body(u) }
            }
        } else {
            coordinator.coordinate(readingItemAt: url, options: [], error: &coordinationError) { u in
                result = Result { try body(u) }
            }
        }
        if let coordinationError { throw TransportError.Failed(reason: coordinationError.localizedDescription) }
        return try result.get()
    }

    public func list(dir: String) throws -> [String] {
        let dirURL = try url(dir)
        let path = dirURL.path(percentEncoded: false)
        guard FileManager.default.fileExists(atPath: path) else { return [] }
        let names: [String]
        do {
            names = try FileManager.default.contentsOfDirectory(atPath: path)
        } catch {
            throw TransportError.Failed(reason: error.localizedDescription)
        }
        // Files not downloaded yet appear as ".name.icloud" placeholders.
        return names.compactMap { name in
            if name.hasPrefix("."), name.hasSuffix(".icloud") {
                return String(name.dropFirst().dropLast(".icloud".count))
            }
            return name.hasPrefix(".") ? nil : name
        }.sorted()
    }

    public func read(path: String) throws -> Data? {
        let fileURL = try url(path)
        let placeholder = fileURL.deletingLastPathComponent().appending(path: ".\(fileURL.lastPathComponent).icloud")
        let fm = FileManager.default
        guard fm.fileExists(atPath: fileURL.path(percentEncoded: false))
            || fm.fileExists(atPath: placeholder.path(percentEncoded: false))
        else { return nil }
        try? fm.startDownloadingUbiquitousItem(at: fileURL)
        do {
            return try coordinate(fileURL, writing: false) { try Data(contentsOf: $0) }
        } catch {
            throw TransportError.Failed(reason: error.localizedDescription)
        }
    }

    public func write(path: String, data: Data) throws {
        let fileURL = try url(path)
        do {
            try FileManager.default.createDirectory(at: fileURL.deletingLastPathComponent(), withIntermediateDirectories: true)
            try coordinate(fileURL, writing: true) { try data.write(to: $0, options: .atomic) }
        } catch {
            throw TransportError.Failed(reason: error.localizedDescription)
        }
    }

    public func delete(path: String) throws {
        let fileURL = try url(path)
        guard FileManager.default.fileExists(atPath: fileURL.path(percentEncoded: false)) else { return }
        do {
            try coordinate(fileURL, writing: true) { try FileManager.default.removeItem(at: $0) }
        } catch {
            throw TransportError.Failed(reason: error.localizedDescription)
        }
    }
}
