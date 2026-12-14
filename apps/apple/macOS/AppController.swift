import AppKit
import CopieraCore
import CopieraKit
import Observation
import ServiceManagement
import SwiftUI

/// Wires the platform services together: pasteboard monitor → engine, hotkey → panel,
/// panel → paster. Owns timers for maintenance and background sync.
@MainActor
@Observable
final class AppController {
    let model: AppModel
    @ObservationIgnored private(set) var monitor: PasteboardMonitor!
    @ObservationIgnored private var panel: PanelController!
    @ObservationIgnored private var hotKey: HotKey!
    @ObservationIgnored private var timer: Timer?
    @ObservationIgnored private var minutes = 0

    /// Pasteboard privacy setting (macOS 15.4+): when reading is not allowed we explain how to fix it.
    private(set) var pasteboardAccessDenied = false
    private(set) var hotKeyError: String?

    init(model: AppModel) {
        self.model = model
        monitor = PasteboardMonitor(
            ignoring: { [weak model] in (model?.settings.ignoreConcealed ?? true, model?.settings.ignoreTransient ?? true) },
            onCapture: { [weak self] request in self?.capture(request) },
            onAccessChanged: { [weak self] denied in self?.pasteboardAccessDenied = denied }
        )
        panel = PanelController(model: model, controller: self)
        hotKey = HotKey { [weak self] in self?.togglePanel() }
    }

    func start() {
        Inbox.drain(into: model.engine)
        monitor.start()
        registerHotKey(model.settings.shortcut)
        timer = Timer.scheduledTimer(withTimeInterval: 60, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated { self?.tick() }
        }
        NSWorkspace.shared.notificationCenter.addObserver(
            forName: NSWorkspace.didWakeNotification, object: nil, queue: .main
        ) { [weak self] _ in
            MainActor.assumeIsolated { self?.syncIfEnabled() }
        }
        syncIfEnabled()
    }

    private func tick() {
        minutes += 1
        model.runMaintenance()
        pasteboardAccessDenied = monitor.accessDenied
        let interval = Int(max(model.settings.sync.intervalMinutes, 1))
        if minutes % interval == 0 { syncIfEnabled() }
    }

    private func syncIfEnabled() {
        guard model.settings.sync.provider != .none, model.sync.phase != .needsPassphrase else { return }
        Task { await model.syncNow(reportErrors: false) }
    }

    private func capture(_ request: CaptureRequest) {
        model.capture(request)
        pasteboardAccessDenied = false
    }

    // MARK: Panel

    var isPanelVisible: Bool { panel.state.isVisible }

    func togglePanel() {
        panel.toggle()
    }

    /// The menu item mirrors the global shortcut so users can discover it.
    var menuShortcut: KeyboardShortcut? {
        KeyboardShortcut(model.settings.shortcut)
    }

    // MARK: Shortcut

    @discardableResult
    func registerHotKey(_ shortcut: Shortcut) -> Bool {
        let ok = hotKey.register(shortcut)
        hotKeyError = ok ? nil : String(localized: "This shortcut is used by another app. Choose a different one.")
        return ok
    }

    func suspendHotKey() { hotKey.unregister() }

    func changeShortcut(_ shortcut: Shortcut) {
        let previous = model.settings.shortcut
        if registerHotKey(shortcut) {
            model.updateSettings { $0.shortcut = shortcut }
        } else {
            registerHotKey(previous)
            hotKeyError = String(localized: "This shortcut is used by another app. Choose a different one.")
        }
    }

    // MARK: Launch at login

    var launchAtLogin: Bool {
        get {
            access(keyPath: \.launchAtLogin)
            return SMAppService.mainApp.status == .enabled
        }
        set {
            withMutation(keyPath: \.launchAtLogin) {
                do {
                    if newValue { try SMAppService.mainApp.register() } else { try SMAppService.mainApp.unregister() }
                    model.updateSettings { $0.launchAtLogin = newValue }
                } catch {
                    model.report(error)
                }
            }
        }
    }

    // MARK: Pasting

    func paste(_ content: ClipContent, plainText: Bool) {
        Paster.write(content, plainText: plainText, monitor: monitor)
        panel.hide()
        if model.settings.pasteDirectly {
            Paster.pasteIntoFrontApp()
        }
    }

    // MARK: Lifecycle

    func prepareForTermination() {
        timer?.invalidate()
        timer = nil
        monitor.stop()
        hotKey.unregister()
        panel.hide()
    }

    /// Reliably quits even if a window (Settings or the panel) has an attached sheet or alert,
    /// which would otherwise cause `NSApp.terminate(nil)` to silently cancel.
    func quit() {
        prepareForTermination()
        for window in NSApp.windows {
            if let sheet = window.attachedSheet {
                window.endSheet(sheet)
                sheet.orderOut(nil)
            }
            window.orderOut(nil)
        }
        if NSApp.modalWindow != nil {
            NSApp.abortModal()
        }
        DispatchQueue.main.async {
            NSApp.terminate(nil)
        }
    }
}

extension KeyboardShortcut {
    /// SwiftUI shortcut for a core shortcut, when the key has a SwiftUI equivalent.
    init?(_ s: Shortcut) {
        guard let key = HotKey.keyEquivalent(for: s.key) else { return nil }
        var modifiers: EventModifiers = []
        if s.primary { modifiers.insert(.command) }
        if s.shift { modifiers.insert(.shift) }
        if s.alt { modifiers.insert(.option) }
        if s.control { modifiers.insert(.control) }
        self.init(key, modifiers: modifiers)
    }
}
