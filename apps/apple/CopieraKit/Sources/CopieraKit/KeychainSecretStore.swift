import CopieraCore
import CopieraShared
import Foundation
import Security

/// `SecretStore` backed by the Keychain.
///
/// The sync key is stored as a *synchronizable* item, so iCloud Keychain hands it to the user's
/// other Apple devices and they join sync without typing the passphrase. Everything else stays
/// on this device (`ThisDeviceOnly`).
public final class KeychainSecretStore: SecretStore, @unchecked Sendable {
    private let service: String
    private let accessGroup: String?

    public init(service: String = AppGroup.keychainService, accessGroup: String? = nil) {
        self.service = service
        self.accessGroup = accessGroup
    }

    private static let synchronizableKeys: Set<String> = ["sync.key"]

    private func baseQuery(_ key: String) -> [String: Any] {
        var q: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: key,
            kSecUseDataProtectionKeychain as String: true,
            kSecAttrSynchronizable as String: Self.synchronizableKeys.contains(key),
        ]
        if let accessGroup { q[kSecAttrAccessGroup as String] = accessGroup }
        return q
    }

    #if os(macOS)
    /// File-based macOS login Keychain fallback for unsigned, ad-hoc, or Developer ID builds
    /// without a provisioning profile (where `kSecUseDataProtectionKeychain` fails with
    /// `errSecMissingEntitlement`).
    private func legacyQuery(_ key: String) -> [String: Any] {
        [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: key,
        ]
    }
    #endif

    public func get(key: String) -> Data? {
        var q = baseQuery(key)
        q[kSecReturnData as String] = true
        q[kSecMatchLimit as String] = kSecMatchLimitOne
        var out: CFTypeRef?
        let status = SecItemCopyMatching(q as CFDictionary, &out)
        if status == errSecSuccess, let data = out as? Data { return data }
        #if os(macOS)
        if status == errSecItemNotFound || status == errSecMissingEntitlement || status == errSecNotAvailable {
            var legacy = legacyQuery(key)
            legacy[kSecReturnData as String] = true
            legacy[kSecMatchLimit as String] = kSecMatchLimitOne
            var legacyOut: CFTypeRef?
            if SecItemCopyMatching(legacy as CFDictionary, &legacyOut) == errSecSuccess {
                return legacyOut as? Data
            }
        }
        #endif
        return nil
    }

    public func set(key: String, value: Data) -> Bool {
        let q = baseQuery(key)
        let synced = Self.synchronizableKeys.contains(key)
        let attrs: [String: Any] = [
            kSecValueData as String: value,
            kSecAttrAccessible as String: synced
                ? kSecAttrAccessibleAfterFirstUnlock
                : kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
        ]
        var status = SecItemUpdate(q as CFDictionary, attrs as CFDictionary)
        if status == errSecItemNotFound {
            status = SecItemAdd(q.merging(attrs) { $1 } as CFDictionary, nil)
        }
        if status == errSecSuccess { return true }
        #if os(macOS)
        if status == errSecMissingEntitlement || status == errSecNotAvailable {
            let legacy = legacyQuery(key)
            let legacyAttrs: [String: Any] = [kSecValueData as String: value]
            var legacyStatus = SecItemUpdate(legacy as CFDictionary, legacyAttrs as CFDictionary)
            if legacyStatus == errSecItemNotFound {
                legacyStatus = SecItemAdd(legacy.merging(legacyAttrs) { $1 } as CFDictionary, nil)
            }
            return legacyStatus == errSecSuccess
        }
        #endif
        return false
    }

    public func delete(key: String) {
        SecItemDelete(baseQuery(key) as CFDictionary)
        #if os(macOS)
        SecItemDelete(legacyQuery(key) as CFDictionary)
        #endif
    }
}
