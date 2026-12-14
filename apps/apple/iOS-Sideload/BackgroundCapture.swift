import CopieraKit
import CoreLocation
import UIKit
import UserNotifications

/// Background clipboard capture for the sideload build, after AltStore's Clip
/// (docs/research/ios-clip.md):
///
/// 1. **Noticing copies.** `PrivatePasteboard` makes iOS tell Copiera about clipboard changes in
///    the background. Without it (simulator, a future iOS) Copiera polls `changeCount` instead.
/// 2. **Staying alive.** Location updates at reduced accuracy with the largest distance filter
///    keep the process running at little battery cost; significant-change monitoring relaunches
///    it after iOS ends it. Copiera ignores the locations: nothing is stored or sent.
/// 3. **Reading.** A background app still can't read the clipboard, so each change posts a
///    "Clipboard Changed" notification. Expanding it runs the reader extension, which may read
///    the clipboard, drops the item into the App Group inbox and signals the app to import it.
/// 4. **Watchdog.** A notification stays scheduled 6 s ahead and is pushed back every 5 s. If iOS
///    or the user ends Copiera, it fires and asks to open Copiera again.
///
/// Copies made while Copiera is in the foreground are left to `ClipboardWatcher`.
@MainActor
@Observable
final class BackgroundCapture: NSObject {
    static let shared = BackgroundCapture()

    enum Status: Equatable {
        case off
        case waitingForPermission
        /// Location "Always": keeps running and comes back after restarts.
        case on
        /// Location "While Using": runs once started from the app, stops when Copiera is closed.
        case onWhileUsing
        case locationDenied
        case notificationsDenied
    }

    private(set) var status: Status = .off

    var isEnabled: Bool {
        get {
            access(keyPath: \.isEnabled)
            return defaults.bool(forKey: "backgroundCapture")
        }
        set {
            withMutation(keyPath: \.isEnabled) { defaults.set(newValue, forKey: "backgroundCapture") }
        }
    }

    @ObservationIgnored private let defaults = UserDefaults.standard
    @ObservationIgnored private let location = CLLocationManager()
    @ObservationIgnored private weak var model: AppModel?
    @ObservationIgnored private var running = false
    @ObservationIgnored private var tasks: [Task<Void, Never>] = []
    @ObservationIgnored private var changeObserver: NSObjectProtocol?
    @ObservationIgnored private var notificationsAllowed = true

    private static let watchdogID = "io.github.vovnit.copiera.stopped"
    // AltStore asks apps whether they are running before it refreshes (re-signs) them, and skips
    // an app that answers while it is open, so a refresh never closes Copiera in your hands.
    private static let altStoreRequest = "com.altstore.RequestAppState.io.github.vovnit.copiera"
    private static let altStoreRunning = "com.altstore.AppState.Running.io.github.vovnit.copiera"

    private override init() {
        super.init()
        location.delegate = self
        location.desiredAccuracy = kCLLocationAccuracyReduced
        location.distanceFilter = CLLocationDistanceMax
        location.pausesLocationUpdatesAutomatically = false
        location.allowsBackgroundLocationUpdates = true
        location.showsBackgroundLocationIndicator = false

        let center = CFNotificationCenterGetDarwinNotifyCenter()
        for name in [ClipboardSignals.inboxChanged, Self.altStoreRequest] {
            CFNotificationCenterAddObserver(center, nil, darwinNotificationReceived, name as CFString, nil, .deliverImmediately)
        }
    }

    /// The model items from the extensions are imported into.
    func attach(_ model: AppModel) {
        self.model = model
    }

    /// Called at every launch, including the background relaunches location events cause.
    func resumeIfEnabled() {
        if isEnabled { start() }
    }

    func setEnabled(_ on: Bool) async {
        isEnabled = on
        guard on else {
            stop()
            return
        }
        let center = UNUserNotificationCenter.current()
        notificationsAllowed = (try? await center.requestAuthorization(options: [.alert, .sound])) ?? false
        start()
    }

    /// Re-reads the permissions, which can change in Settings while Copiera is away.
    func refresh() async {
        guard isEnabled else { return }
        let settings = await UNUserNotificationCenter.current().notificationSettings()
        notificationsAllowed = [.authorized, .provisional, .ephemeral].contains(settings.authorizationStatus)
        updateStatus()
    }

    // MARK: - Running

    private func start() {
        if !running {
            running = true
            let center = UNUserNotificationCenter.current()
            center.setNotificationCategories([
                UNNotificationCategory(identifier: ClipboardSignals.changedCategory, actions: [], intentIdentifiers: [], options: []),
            ])
            center.removeDeliveredNotifications(withIdentifiers: [Self.watchdogID])
            if PrivatePasteboard.beginListening() {
                changeObserver = NotificationCenter.default.addObserver(
                    forName: PrivatePasteboard.changedNotification, object: nil, queue: .main
                ) { [weak self] _ in
                    MainActor.assumeIsolated { self?.clipboardChanged() }
                }
            } else {
                tasks.append(Task { await self.pollChangeCount() })
            }
            tasks.append(Task { await self.keepWatchdogAhead() })
        }
        startLocation()
        updateStatus()
    }

    private func stop() {
        running = false
        tasks.forEach { $0.cancel() }
        tasks = []
        if let changeObserver { NotificationCenter.default.removeObserver(changeObserver) }
        changeObserver = nil
        location.stopUpdatingLocation()
        location.stopMonitoringSignificantLocationChanges()
        let center = UNUserNotificationCenter.current()
        center.removePendingNotificationRequests(withIdentifiers: [Self.watchdogID])
        center.removeDeliveredNotifications(withIdentifiers: [Self.watchdogID, ClipboardSignals.changedNotification])
        updateStatus()
    }

    private func startLocation() {
        switch location.authorizationStatus {
        case .notDetermined:
            // iOS offers "While Using" first and asks about "Always" later, after background use.
            location.requestAlwaysAuthorization()
        case .authorizedWhenInUse:
            location.requestAlwaysAuthorization() // iOS shows this upgrade prompt only once
            location.startUpdatingLocation()
        case .authorizedAlways:
            location.startUpdatingLocation()
            location.startMonitoringSignificantLocationChanges()
        default:
            break
        }
    }

    private func updateStatus() {
        guard isEnabled else {
            status = .off
            return
        }
        if !notificationsAllowed {
            status = .notificationsDenied
            return
        }
        status = switch location.authorizationStatus {
        case .authorizedAlways: .on
        case .authorizedWhenInUse: .onWhileUsing
        case .notDetermined: .waitingForPermission
        default: .locationDenied
        }
    }

    // MARK: - Clipboard

    private func clipboardChanged() {
        guard isEnabled, UIApplication.shared.applicationState == .background else { return }
        let content = UNMutableNotificationContent()
        content.title = String(localized: "Clipboard Changed")
        content.body = String(localized: "Swipe down or touch and hold to save it to Copiera.")
        content.categoryIdentifier = ClipboardSignals.changedCategory
        content.threadIdentifier = ClipboardSignals.changedCategory
        let request = UNNotificationRequest(identifier: ClipboardSignals.changedNotification, content: content, trigger: nil)
        UNUserNotificationCenter.current().add(request)
    }

    /// Fallback when the private notification is unavailable.
    private func pollChangeCount() async {
        var last = UIPasteboard.general.changeCount
        while !Task.isCancelled {
            try? await Task.sleep(for: .seconds(2))
            let count = UIPasteboard.general.changeCount
            if count != last {
                last = count
                clipboardChanged()
            }
        }
    }

    private func keepWatchdogAhead() async {
        let content = UNMutableNotificationContent()
        content.title = String(localized: "Copiera Stopped Watching the Clipboard")
        content.body = String(localized: "Tap to open Copiera and continue.")
        while !Task.isCancelled {
            // Replacing the pending request restarts its countdown.
            let trigger = UNTimeIntervalNotificationTrigger(timeInterval: 6, repeats: false)
            let request = UNNotificationRequest(identifier: Self.watchdogID, content: content, trigger: trigger)
            try? await UNUserNotificationCenter.current().add(request)
            try? await Task.sleep(for: .seconds(5))
        }
    }

    fileprivate func received(darwin name: String) {
        switch name {
        case ClipboardSignals.inboxChanged:
            guard let model else { return }
            if Inbox.drain(into: model.engine) > 0 {
                model.reload()
                // Right away rather than debounced: the keyboard may be waiting for this copy.
                KeyboardFeed.shared.publish()
            }
            UNUserNotificationCenter.current().removeDeliveredNotifications(withIdentifiers: [ClipboardSignals.changedNotification])
        case Self.altStoreRequest:
            if UIApplication.shared.applicationState != .background { ClipboardSignals.post(Self.altStoreRunning) }
        default:
            break
        }
    }
}

extension BackgroundCapture: CLLocationManagerDelegate {
    // The manager was created on the main thread, so it calls its delegate there.
    nonisolated func locationManagerDidChangeAuthorization(_ manager: CLLocationManager) {
        MainActor.assumeIsolated {
            if isEnabled { startLocation() }
            updateStatus()
        }
    }
}

/// Darwin notifications carry no context, so this C callback forwards them to the shared monitor.
nonisolated private func darwinNotificationReceived(
    _ center: CFNotificationCenter?, _ observer: UnsafeMutableRawPointer?, _ name: CFNotificationName?,
    _ object: UnsafeRawPointer?, _ userInfo: CFDictionary?
) {
    guard let rawName = name?.rawValue else { return }
    let name = rawName as String
    Task { @MainActor in BackgroundCapture.shared.received(darwin: name) }
}
