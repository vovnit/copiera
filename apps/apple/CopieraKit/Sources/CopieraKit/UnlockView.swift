import CopieraCore
import SwiftUI

/// Passcode prompt for protected items. Tries Face ID / Touch ID first when enabled.
public struct UnlockView: View {
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var passcode = ""
    @State private var error: String?
    @State private var working = false
    @FocusState private var focused: Bool
    let onUnlock: () -> Void

    public init(onUnlock: @escaping () -> Void = {}) {
        self.onUnlock = onUnlock
    }

    public var body: some View {
        VStack(spacing: 16) {
            Image(systemName: "lock.fill").font(.largeTitle).foregroundStyle(.tint)
            Text("Unlock Sensitive Items").font(.title2.bold())
            Text("Enter your Copiera passcode to view or paste protected items.")
                .multilineTextAlignment(.center).foregroundStyle(.secondary)
            SecureField("Passcode", text: $passcode)
                .fieldKind(.password)
                .focused($focused)
                .onSubmit(submit)
                #if os(iOS)
                .padding(12).background(.quaternary, in: .rect(cornerRadius: 12))
                #else
                .textFieldStyle(.roundedBorder)
                #endif
            if let error { Text(error).font(.callout).foregroundStyle(.red) }
            HStack {
                Button("Cancel", role: .cancel) { dismiss() }
                Spacer()
                if model.vault.deviceUnlockEnabled, let name = DeviceUnlock.biometryName {
                    Button("Use \(name)") { Task { await biometric() } }
                }
                Button("Unlock", action: submit)
                    .buttonStyle(.borderedProminent)
                    .keyboardShortcut(.defaultAction)
                    .disabled(passcode.isEmpty || working)
            }
        }
        .padding(24)
        .frame(maxWidth: 420)
        .task {
            if model.vault.deviceUnlockEnabled, await model.unlockWithBiometrics() {
                finish()
            } else {
                focused = true
            }
        }
    }

    private func submit() {
        guard !passcode.isEmpty, !working else { return }
        working = true
        Task {
            defer { working = false }
            do {
                try await model.unlock(passcode: passcode)
                finish()
            } catch {
                self.error = AppModel.describe(error)
                passcode = ""
            }
        }
    }

    private func biometric() async {
        if await model.unlockWithBiometrics() { finish() }
    }

    private func finish() {
        dismiss()
        onUnlock()
    }
}
