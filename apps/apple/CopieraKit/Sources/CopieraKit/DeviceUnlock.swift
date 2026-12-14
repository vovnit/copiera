import CopieraCore
import CopieraShared
import Foundation
import LocalAuthentication
import Security

/// Face ID / Touch ID / Optic ID unlock for the vault.
///
/// The engine hands out a random device key that can unwrap the vault. It is stored in the
/// Keychain behind a biometry access control (`biometryCurrentSet`): enrolling a new finger or
/// face invalidates it, and the user falls back to the passcode.
public enum DeviceUnlock {
    private static let account = "vault.device-key"

    public static var biometryName: String? {
        let context = LAContext()
        guard context.canEvaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, error: nil) else { return nil }
        switch context.biometryType {
        case .faceID: return "Face ID"
        case .touchID: return "Touch ID"
        case .opticID: return "Optic ID"
        default: return nil
        }
    }

    private static func query() -> [String: Any] {
        [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: AppGroup.keychainService,
            kSecAttrAccount as String: account,
            kSecUseDataProtectionKeychain as String: true,
        ]
    }

    /// Asks the engine for a device key and stores it behind biometrics.
    public static func enable(engine: CopieraEngine) throws {
        let key = try engine.vaultEnableDeviceUnlock()
        var error: Unmanaged<CFError>?
        guard let access = SecAccessControlCreateWithFlags(
            nil, kSecAttrAccessibleWhenPasscodeSetThisDeviceOnly, .biometryCurrentSet, &error
        ) else { throw error!.takeRetainedValue() as Error }
        SecItemDelete(query() as CFDictionary)
        var add = query()
        add[kSecValueData as String] = key
        add[kSecAttrAccessControl as String] = access
        let status = SecItemAdd(add as CFDictionary, nil)
        guard status == errSecSuccess else {
            try? engine.vaultDisableDeviceUnlock()
            throw NSError(domain: NSOSStatusErrorDomain, code: Int(status))
        }
    }

    public static func disable(engine: CopieraEngine) {
        SecItemDelete(query() as CFDictionary)
        try? engine.vaultDisableDeviceUnlock()
    }

    /// Shows the biometric prompt and unlocks the vault. Returns false when the user cancelled
    /// or the key is gone (then the passcode is needed).
    public static func unlock(engine: CopieraEngine, reason: String) async -> Bool {
        let context = LAContext()
        context.localizedFallbackTitle = String(localized: "Use Passcode")
        do {
            guard try await context.evaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, localizedReason: reason)
            else { return false }
        } catch {
            return false
        }
        var q = query()
        q[kSecReturnData as String] = true
        q[kSecUseAuthenticationContext as String] = context
        var out: CFTypeRef?
        guard SecItemCopyMatching(q as CFDictionary, &out) == errSecSuccess, let key = out as? Data else {
            return false
        }
        do {
            try engine.vaultUnlockWithDeviceKey(deviceKey: key)
            return true
        } catch CopieraError.DeviceKeyInvalid {
            disable(engine: engine)
            return false
        } catch {
            return false
        }
    }
}
