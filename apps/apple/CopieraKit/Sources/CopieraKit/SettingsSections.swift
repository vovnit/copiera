import CopieraCore
import SwiftUI

extension AppModel {
    /// Two-way binding to one settings field; writes through to the engine immediately.
    public func binding<T>(_ keyPath: WritableKeyPath<CopieraCore.Settings, T>) -> Binding<T> {
        Binding(
            get: { self.settings[keyPath: keyPath] },
            set: { value in self.updateSettings { $0[keyPath: keyPath] = value } }
        )
    }
}

extension Retention: CaseIterable {
    public static var allCases: [Retention] { [.day, .week, .month, .threeMonths, .year, .forever] }

    public var title: LocalizedStringResource {
        switch self {
        case .day: "1 Day"
        case .week: "1 Week"
        case .month: "1 Month"
        case .threeMonths: "3 Months"
        case .year: "1 Year"
        case .forever: "Forever"
        }
    }
}

// MARK: - History

public struct HistorySettingsSection: View {
    @Environment(AppModel.self) private var model
    @State private var confirmClear = false

    public init() {}

    public var body: some View {
        Section {
            Toggle("Save Clipboard History", isOn: model.binding(\.captureEnabled))
            Picker("Keep Items For", selection: model.binding(\.retention)) {
                ForEach(Retention.allCases, id: \.self) { Text($0.title).tag($0) }
            }
            Stepper(value: model.binding(\.maxItems), in: 100...100_000, step: 500) {
                LabeledContent("Maximum Items", value: model.settings.maxItems.formatted())
            }
        } header: {
            Text("History")
        } footer: {
            Text("Pinned items are kept forever.")
        }
        Section {
            Button("Clear History…", role: .destructive) { confirmClear = true }
                .confirmationDialog("Clear History?", isPresented: $confirmClear) {
                    Button("Delete Unpinned Items", role: .destructive) { model.clearHistory() }
                } message: {
                    Text("Unpinned items will be deleted on every synced device.")
                }
        }
    }
}

// MARK: - Privacy

public struct PrivacySettingsSection: View {
    @Environment(AppModel.self) private var model
    @State private var passcodeSheet: PasscodeSheet.Mode?
    @State private var confirmReset = false

    public init() {}

    public var body: some View {
        Section {
            Toggle("Skip Passwords From Password Managers", isOn: model.binding(\.ignoreConcealed))
            Toggle("Skip Temporary Items", isOn: model.binding(\.ignoreTransient))
            Toggle("Detect Sensitive Content", isOn: model.binding(\.detectSensitive))
        } header: {
            Text("Sensitive Content")
        } footer: {
            Text("Passwords, keys, tokens, card and bank numbers are recognised and hidden. Without a passcode they are deleted after \(Int(model.settings.unprotectedSensitiveTtlMinutes)) minutes.")
        }

        Section {
            switch model.vault.state {
            case .notSetUp:
                Button("Set Up Passcode…") { passcodeSheet = .setUp }
            case .locked, .unlocked:
                LabeledContent("Status") {
                    Label(model.isLocked ? "Locked" : "Unlocked", systemImage: model.isLocked ? "lock.fill" : "lock.open")
                }
                if !model.isLocked {
                    Button("Lock Now") { model.lock() }
                }
                if let biometry = DeviceUnlock.biometryName {
                    Toggle("Unlock With \(biometry)", isOn: Binding(
                        get: { model.vault.deviceUnlockEnabled },
                        set: { model.setBiometricUnlock($0) }
                    ))
                    .disabled(model.isLocked)
                }
                Picker("Lock Automatically", selection: model.binding(\.autoLockMinutes)) {
                    ForEach([1, 5, 15, 60, 240] as [UInt32], id: \.self) { minutes in
                        Text(Duration.seconds(Int(minutes) * 60), format: .units(allowed: [.hours, .minutes], width: .wide))
                            .tag(minutes)
                    }
                }
                Button("Change Passcode…") { passcodeSheet = .change }
                Button("Forgot Passcode…", role: .destructive) { confirmReset = true }
            }
        } header: {
            Text("Passcode")
        } footer: {
            Text("Protected items are encrypted with your passcode. It cannot be recovered; if you forget it, protected items must be deleted.")
        }
        .sheet(item: $passcodeSheet) { mode in PasscodeSheet(mode: mode) }
        .confirmationDialog("Delete Protected Items?", isPresented: $confirmReset) {
            Button("Delete and Reset Passcode", role: .destructive) { model.resetVault() }
        } message: {
            Text("Every protected item is deleted on all synced devices. This cannot be undone.")
        }
    }
}

public struct PasscodeSheet: View {
    public enum Mode: String, Identifiable, Sendable {
        case setUp, change
        public var id: String { rawValue }
    }

    let mode: Mode
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var current = ""
    @State private var new = ""
    @State private var repeated = ""
    @State private var error: String?
    @State private var working = false

    private var valid: Bool { new.count >= 6 && new == repeated && (mode == .setUp || !current.isEmpty) }

    public init(mode: Mode) { self.mode = mode }

    public var body: some View {
        NavigationStack {
            Form {
                if mode == .change {
                    SecureField("Current Passcode", text: $current).fieldKind(.password)
                }
                Section {
                    SecureField("New Passcode", text: $new).fieldKind(.newPassword)
                    SecureField("Repeat New Passcode", text: $repeated).fieldKind(.newPassword)
                } footer: {
                    if let error { Text(error).foregroundStyle(.red) } else { Text("At least 6 characters.") }
                }
            }
            .formStyle(.grouped)
            .navigationTitle(mode == .setUp ? "Set Up Passcode" : "Change Passcode")
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Save", action: save).disabled(!valid || working)
                }
            }
        }
        #if os(macOS)
        .frame(minWidth: 380, minHeight: 260)
        #endif
    }

    private func save() {
        working = true
        Task {
            defer { working = false }
            do {
                switch mode {
                case .setUp: try await model.setUpPasscode(new)
                case .change: try await model.changePasscode(current: current, new: new)
                }
                dismiss()
            } catch {
                self.error = AppModel.describe(error)
            }
        }
    }
}

// MARK: - Sync

public struct SyncSettingsSection: View {
    @Environment(AppModel.self) private var model
    @State private var webdavPassword = ""
    @State private var passphrasePrompt: RemoteState?
    @State private var confirmDisconnect = false
    @State private var syncing = false

    private let supportsICloud: Bool

    public init(supportsICloud: Bool = true) {
        self.supportsICloud = supportsICloud
    }

    public var body: some View {
        Section {
            Picker("Sync With", selection: model.binding(\.sync.provider)) {
                Text("Off").tag(SyncProvider.none)
                if supportsICloud || model.settings.sync.provider == .iCloud {
                    Text("iCloud").tag(SyncProvider.iCloud)
                }
                Text("WebDAV").tag(SyncProvider.webDav)
            }
        } header: {
            Text("Sync")
        } footer: {
            Text("Everything is end-to-end encrypted before it leaves this device.")
        }

        if model.settings.sync.provider == .webDav {
            Section("WebDAV Server") {
                TextField("Server Address", text: optionalBinding(\.sync.webdavUrl), prompt: Text(verbatim: "https://cloud.example.com/remote.php/dav/files/me"))
                    .fieldKind(.url)
                TextField("Username", text: optionalBinding(\.sync.webdavUsername))
                    .fieldKind(.username)
                SecureField("App Password", text: $webdavPassword)
                    .onSubmit(saveWebDAVPassword)
                if !webdavPassword.isEmpty {
                    Button("Save Password", action: saveWebDAVPassword)
                }
            }
        }

        if model.settings.sync.provider != .none {
            Section {
                Toggle("Sync Images", isOn: model.binding(\.sync.syncImages))
                Toggle("Sync Sensitive Items", isOn: model.binding(\.sync.syncSensitive))
                LabeledContent("Status", value: statusText)
                Button(syncing ? "Syncing…" : "Sync Now") { Task { await syncNow() } }
                    .disabled(syncing)
                Button("Disconnect This Device", role: .destructive) { confirmDisconnect = true }
            } footer: {
                Text("Sensitive items stay encrypted with your passcode on every device.")
            }
            .sheet(item: $passphrasePrompt) { remote in SyncPassphraseSheet(remote: remote) }
            .confirmationDialog("Disconnect This Device?", isPresented: $confirmDisconnect) {
                Button("Disconnect", role: .destructive) { model.disconnectSync() }
            } message: {
                Text("You will need the sync passphrase to connect again.")
            }
        }
    }

    private var statusText: String {
        switch model.sync.phase {
        case .disabled: String(localized: "Off")
        case .syncing: String(localized: "Syncing…")
        case .needsPassphrase: String(localized: "Passphrase needed")
        case .error: model.sync.lastError ?? String(localized: "Failed")
        case .idle:
            if let t = model.sync.lastSuccessAt {
                String(localized: "Synced \(Date(timeIntervalSince1970: TimeInterval(t) / 1000).formatted(.relative(presentation: .named)))")
            } else {
                String(localized: "Ready")
            }
        }
    }

    private func optionalBinding(_ keyPath: WritableKeyPath<CopieraCore.Settings, String?>) -> Binding<String> {
        Binding(
            get: { model.settings[keyPath: keyPath] ?? "" },
            set: { value in
                model.updateSettings { $0[keyPath: keyPath] = value.isEmpty ? nil : value }
            }
        )
    }

    private func saveWebDAVPassword() {
        guard !webdavPassword.isEmpty else { return }
        if model.setWebDAVPassword(webdavPassword) {
            webdavPassword = ""
        }
    }

    private func syncNow() async {
        syncing = true
        defer { syncing = false }
        if !model.hasSyncPassphrase {
            do {
                passphrasePrompt = try await model.remoteState()
            } catch {
                model.report(error)
            }
            return
        }
        await model.syncNow()
    }
}

extension RemoteState: Identifiable {
    public var id: Self { self }
}

struct SyncPassphraseSheet: View {
    let remote: RemoteState
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var passphrase = ""
    @State private var error: String?
    @State private var working = false

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    SecureField("Sync Passphrase", text: $passphrase)
                        .fieldKind(remote == .empty ? .newPassword : .password)
                } footer: {
                    if let error {
                        Text(error).foregroundStyle(.red)
                    } else if remote == .empty {
                        Text("It encrypts your history before upload. You enter it once per device; with iCloud Keychain your other Apple devices get it automatically. At least 8 characters. It cannot be recovered.")
                    } else {
                        Text("This storage already has Copiera data. Enter the passphrase you chose on your other device.")
                    }
                }
            }
            .formStyle(.grouped)
            .navigationTitle(remote == .empty ? "Create Sync Passphrase" : "Enter Sync Passphrase")
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button(remote == .empty ? "Create" : "Connect", action: save)
                        .disabled(passphrase.count < 8 || working)
                }
            }
        }
        #if os(macOS)
        .frame(minWidth: 400, minHeight: 240)
        #endif
    }

    private func save() {
        working = true
        Task {
            defer { working = false }
            do {
                try await model.setSyncPassphrase(passphrase)
                dismiss()
            } catch {
                self.error = AppModel.describe(error)
            }
        }
    }
}
