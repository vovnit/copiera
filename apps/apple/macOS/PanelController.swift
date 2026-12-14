import AppKit
import CopieraCore
import CopieraKit
import SwiftUI

/// Borderless, non-activating panel: it takes keyboard focus without activating Copiera, so the
/// app the user was typing in stays frontmost and receives the paste.
final class ClipboardPanel: NSPanel {
    var keyHandler: ((NSEvent) -> Bool)?
    var onHide: (() -> Void)?

    init() {
        super.init(
            contentRect: NSRect(x: 0, y: 0, width: 1000, height: 330),
            styleMask: [.borderless, .nonactivatingPanel, .fullSizeContentView],
            backing: .buffered,
            defer: true
        )
        isFloatingPanel = true
        level = .statusBar
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .transient, .ignoresCycle]
        hidesOnDeactivate = false
        isMovable = false
        backgroundColor = .clear
        isOpaque = false
        hasShadow = true
        animationBehavior = .utilityWindow
        isReleasedWhenClosed = false
    }

    override var canBecomeKey: Bool { true }
    override var canBecomeMain: Bool { false }

    /// Navigation keys are handled before the search field sees them.
    override func sendEvent(_ event: NSEvent) {
        if event.type == .keyDown, keyHandler?(event) == true { return }
        super.sendEvent(event)
    }

    override func cancelOperation(_ sender: Any?) {
        if let onHide { onHide() } else { orderOut(nil) }
    }
}

@MainActor
final class PanelController {
    private let panel = ClipboardPanel()
    let state: PanelState
    private var resignObserver: NSObjectProtocol?
    private var globalClickMonitor: Any?
    private var localClickMonitor: Any?

    init(model: AppModel, controller: AppController) {
        state = PanelState(model: model, controller: controller)
        let root = PanelView()
            .environment(model)
            .environment(controller)
            .environment(state)
        let hosting = NSHostingView(rootView: root)
        hosting.sizingOptions = []
        panel.contentView = hosting
        panel.keyHandler = { [weak state] event in state?.handleKey(event) ?? false }
        panel.onHide = { [weak self] in self?.hide() }
        resignObserver = NotificationCenter.default.addObserver(
            forName: NSWindow.didResignKeyNotification, object: panel, queue: .main
        ) { [weak self] _ in
            MainActor.assumeIsolated {
                // Light dismiss — but not while a sheet (unlock prompt) is attached.
                guard let self, self.panel.attachedSheet == nil, !self.state.showingUnlock else { return }
                self.hide()
            }
        }
        state.hide = { [weak self] in self?.hide() }
    }

    var isVisible: Bool { panel.isVisible }

    func toggle() {
        isVisible ? hide() : show()
    }

    func show() {
        state.willShow()
        let screen = screenWithMouse() ?? NSScreen.main
        guard let frame = screen?.visibleFrame else {
            state.didHide()
            return
        }
        let width = min(frame.width - 32, 1600)
        let height: CGFloat = 330
        let target = NSRect(x: frame.midX - width / 2, y: frame.minY + 12, width: width, height: height)
        let reduceMotion = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
        panel.setFrame(reduceMotion ? target : target.offsetBy(dx: 0, dy: -24), display: false)
        panel.alphaValue = reduceMotion ? 1 : 0
        panel.makeKeyAndOrderFront(nil)
        installClickMonitors()
        if !reduceMotion {
            NSAnimationContext.runAnimationGroup { context in
                context.duration = 0.18
                context.timingFunction = CAMediaTimingFunction(name: .easeOut)
                panel.animator().setFrame(target, display: true)
                panel.animator().alphaValue = 1
            }
        }
    }

    func hide() {
        removeClickMonitors()
        if panel.isVisible { panel.orderOut(nil) }
        state.didHide()
    }

    /// Ensures clicking outside the panel always dismisses it, even when the click hits the
    /// desktop, menu bar, or another app window that didn't trigger `didResignKey`.
    private func installClickMonitors() {
        removeClickMonitors()
        globalClickMonitor = NSEvent.addGlobalMonitorForEvents(matching: [.leftMouseDown, .rightMouseDown]) { [weak self] _ in
            MainActor.assumeIsolated { self?.dismissIfClickOutside() }
        }
        localClickMonitor = NSEvent.addLocalMonitorForEvents(matching: [.leftMouseDown, .rightMouseDown]) { [weak self] event in
            // Ignore clicks inside the panel itself or on Copiera's own menus/popovers.
            if let self, event.window !== self.panel, event.window?.level == .normal {
                self.dismissIfClickOutside()
            }
            return event
        }
    }

    private func removeClickMonitors() {
        if let globalClickMonitor { NSEvent.removeMonitor(globalClickMonitor) }
        if let localClickMonitor { NSEvent.removeMonitor(localClickMonitor) }
        globalClickMonitor = nil
        localClickMonitor = nil
    }

    private func dismissIfClickOutside() {
        guard panel.isVisible,
              panel.attachedSheet == nil,
              !state.showingUnlock,
              !panel.frame.contains(NSEvent.mouseLocation)
        else { return }
        hide()
    }

    private func screenWithMouse() -> NSScreen? {
        let mouse = NSEvent.mouseLocation
        return NSScreen.screens.first { NSMouseInRect(mouse, $0.frame, false) }
    }
}
