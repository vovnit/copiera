import AppKit
import ApplicationServices
import Carbon.HIToolbox
import CopieraCore
import CopieraKit

/// Writes items back to the pasteboard and sends ⌘V to the frontmost app.
///
/// The panel never activates Copiera (it is a non-activating panel), so the app the user was
/// typing in is still frontmost and receives the keystroke. Synthetic keystrokes need the
/// Accessibility permission, which is requested the first time it is needed — not at launch.
@MainActor
enum Paster {
    static func write(_ content: ClipContent, plainText: Bool, monitor: PasteboardMonitor) {
        let pasteboard = NSPasteboard.general
        pasteboard.clearContents()
        let source = Bundle.main.bundleIdentifier ?? "io.github.vovnit.copiera"
        if !content.files.isEmpty {
            let urls = content.files.compactMap { URL(string: $0) as NSURL? }
            if !urls.isEmpty {
                pasteboard.writeObjects(urls)
                var markerTypes = [PasteboardMonitor.sourceType]
                if content.sensitive { markerTypes.append(PasteboardMonitor.concealedType) }
                pasteboard.addTypes(markerTypes, owner: nil)
                if content.sensitive { pasteboard.setData(Data(), forType: PasteboardMonitor.concealedType) }
                pasteboard.setString(source, forType: PasteboardMonitor.sourceType)
                monitor.markOwnWrite()
                return
            }
        }
        let item = NSPasteboardItem()
        if let text = content.text {
            item.setString(text, forType: .string)
            if !plainText, let html = content.html { item.setString(html, forType: .html) }
        } else if let path = content.imagePath {
            if let png = try? Data(contentsOf: URL(filePath: path)) {
                item.setData(png, forType: .png)
                if let tiff = NSImage(data: png)?.tiffRepresentation {
                    item.setData(tiff, forType: .tiff)
                }
            } else if let tiff = NSImage(contentsOfFile: path)?.tiffRepresentation {
                item.setData(tiff, forType: .tiff)
            }
        }
        if content.sensitive {
            // Tell other clipboard managers (and macOS Universal Clipboard) to leave it alone.
            item.setData(Data(), forType: PasteboardMonitor.concealedType)
        }
        item.setString(source, forType: PasteboardMonitor.sourceType)
        pasteboard.writeObjects([item])
        monitor.markOwnWrite()
    }

    static var canPostKeystrokes: Bool { AXIsProcessTrusted() }

    /// Shows the system prompt that leads to Privacy & Security › Accessibility.
    static func requestAccessibility() {
        let options = ["AXTrustedCheckOptionPrompt": true] as CFDictionary
        _ = AXIsProcessTrustedWithOptions(options)
    }

    static func openAccessibilitySettings() {
        if let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility") {
            NSWorkspace.shared.open(url)
        }
    }

    static func pasteIntoFrontApp() {
        guard canPostKeystrokes else {
            requestAccessibility() // the item stays on the clipboard; ⌘V works meanwhile
            return
        }
        // Give the target app a moment to regain key focus after the panel hides.
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.05) {
            let key = CGKeyCode(HotKey.keyCode(forCharacter: "v") ?? UInt16(kVK_ANSI_V))
            let source = CGEventSource(stateID: .combinedSessionState)
            let down = CGEvent(keyboardEventSource: source, virtualKey: key, keyDown: true)
            let up = CGEvent(keyboardEventSource: source, virtualKey: key, keyDown: false)
            down?.flags = .maskCommand
            up?.flags = .maskCommand
            down?.post(tap: .cgAnnotatedSessionEventTap)
            up?.post(tap: .cgAnnotatedSessionEventTap)
        }
    }
}
