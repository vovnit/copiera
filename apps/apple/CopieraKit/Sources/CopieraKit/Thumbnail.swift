import SwiftUI
#if os(macOS)
import AppKit
typealias PlatformImage = NSImage
#else
import UIKit
typealias PlatformImage = UIImage
#endif

/// Decodes thumbnails off the main thread and keeps them in memory while scrolling.
@MainActor
final class ThumbnailCache {
    static let shared = ThumbnailCache()
    private let cache = NSCache<NSString, PlatformImage>()

    private init() { cache.countLimit = 300 }

    func cached(_ path: String) -> PlatformImage? { cache.object(forKey: path as NSString) }

    func load(_ path: String) async -> PlatformImage? {
        if let hit = cached(path) { return hit }
        let image = await Task.detached(priority: .userInitiated) { () -> PlatformImage? in
            #if os(macOS)
            return NSImage(contentsOfFile: path)
            #else
            return UIImage(contentsOfFile: path)?.preparingForDisplay()
            #endif
        }.value
        if let image { cache.setObject(image, forKey: path as NSString) }
        return image
    }
}

struct ThumbnailView: View {
    let path: String
    @State private var image: PlatformImage?

    var body: some View {
        Group {
            if let image {
                #if os(macOS)
                Image(nsImage: image).resizable().scaledToFill()
                #else
                Image(uiImage: image).resizable().scaledToFill()
                #endif
            } else {
                Rectangle().fill(.quaternary)
            }
        }
        .task(id: path) { image = await ThumbnailCache.shared.load(path) }
    }
}
