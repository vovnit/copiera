import CopieraCore
import CopieraShared
import Foundation

extension Inbox {
    /// Imports pending items (oldest first). Returns how many were saved.
    @discardableResult
    public static func drain(into engine: CopieraEngine) -> Int {
        let dir = AppGroup.inboxDirectory
        let fm = FileManager.default
        var saved = 0
        for file in pendingFiles() {
            defer { try? fm.removeItem(at: file) }
            guard let data = try? Data(contentsOf: file), let item = try? JSONDecoder().decode(Item.self, from: data)
            else { continue }
            var request = CaptureRequest(text: item.text ?? item.url, sourceAppName: item.sourceApp)
            request.concealed = item.concealed ?? false
            if let name = item.imageFile {
                let imageURL = dir.appending(path: name)
                defer { try? fm.removeItem(at: imageURL) }
                if let png = try? Data(contentsOf: imageURL), let size = ImageTools.pixelSize(png) {
                    request.imagePng = png
                    request.imageThumbnailPng = ImageTools.thumbnailPNG(png)
                    request.imageWidth = size.width
                    request.imageHeight = size.height
                }
            }
            if case .saved = (try? engine.capture(request: request)) { saved += 1 }
        }
        return saved
    }
}
