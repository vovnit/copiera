import AppKit
import Carbon.HIToolbox
import CopieraCore
import SwiftUI

/// System-wide shortcut through Carbon's `RegisterEventHotKey` — still the supported way to get a
/// global hotkey without Accessibility or Input Monitoring permissions.
///
/// Letters are mapped through the *current keyboard layout*, so ⇧⌘V means the key labelled V
/// on AZERTY, QWERTZ or Dvorak too. Non-Latin layouts (Russian, Greek…) fall back to the ANSI
/// position, which is what macOS does for ⌘ shortcuts.
@MainActor
final class HotKey {
    private var hotKeyRef: EventHotKeyRef?
    private var handlerRef: EventHandlerRef?
    private let action: () -> Void
    private static let signature: OSType = 0x4350_5241 // 'CPRA'

    init(action: @escaping () -> Void) {
        self.action = action
        var spec = EventTypeSpec(eventClass: OSType(kEventClassKeyboard), eventKind: UInt32(kEventHotKeyPressed))
        let context = Unmanaged.passUnretained(self).toOpaque()
        InstallEventHandler(GetApplicationEventTarget(), { _, _, context in
            guard let context else { return OSStatus(eventNotHandledErr) }
            let hotKey = Unmanaged<HotKey>.fromOpaque(context).takeUnretainedValue()
            // Carbon delivers application events on the main thread.
            MainActor.assumeIsolated { hotKey.action() }
            return noErr
        }, 1, &spec, context, &handlerRef)
    }

    /// Returns false when another app already owns the combination.
    func register(_ shortcut: Shortcut) -> Bool {
        unregister()
        guard let code = Self.keyCode(for: shortcut.key) else { return false }
        var modifiers: UInt32 = 0
        if shortcut.primary { modifiers |= UInt32(cmdKey) }
        if shortcut.shift { modifiers |= UInt32(shiftKey) }
        if shortcut.alt { modifiers |= UInt32(optionKey) }
        if shortcut.control { modifiers |= UInt32(controlKey) }
        let id = EventHotKeyID(signature: Self.signature, id: 1)
        let status = RegisterEventHotKey(UInt32(code), modifiers, id, GetApplicationEventTarget(), 0, &hotKeyRef)
        return status == noErr
    }

    func unregister() {
        if let hotKeyRef { UnregisterEventHotKey(hotKeyRef) }
        hotKeyRef = nil
    }

    // MARK: Key tables

    private static let named: [String: Int] = [
        "Space": kVK_Space, "Tab": kVK_Tab, "Insert": kVK_Help, "Home": kVK_Home, "End": kVK_End,
        "PageUp": kVK_PageUp, "PageDown": kVK_PageDown, "Grave": kVK_ANSI_Grave, "Comma": kVK_ANSI_Comma,
        "Period": kVK_ANSI_Period, "Slash": kVK_ANSI_Slash, "Semicolon": kVK_ANSI_Semicolon,
        "F1": kVK_F1, "F2": kVK_F2, "F3": kVK_F3, "F4": kVK_F4, "F5": kVK_F5, "F6": kVK_F6, "F7": kVK_F7,
        "F8": kVK_F8, "F9": kVK_F9, "F10": kVK_F10, "F11": kVK_F11, "F12": kVK_F12, "F13": kVK_F13,
        "F14": kVK_F14, "F15": kVK_F15, "F16": kVK_F16, "F17": kVK_F17, "F18": kVK_F18, "F19": kVK_F19,
        "F20": kVK_F20,
    ]

    private static let ansi: [Character: Int] = [
        "a": kVK_ANSI_A, "b": kVK_ANSI_B, "c": kVK_ANSI_C, "d": kVK_ANSI_D, "e": kVK_ANSI_E, "f": kVK_ANSI_F,
        "g": kVK_ANSI_G, "h": kVK_ANSI_H, "i": kVK_ANSI_I, "j": kVK_ANSI_J, "k": kVK_ANSI_K, "l": kVK_ANSI_L,
        "m": kVK_ANSI_M, "n": kVK_ANSI_N, "o": kVK_ANSI_O, "p": kVK_ANSI_P, "q": kVK_ANSI_Q, "r": kVK_ANSI_R,
        "s": kVK_ANSI_S, "t": kVK_ANSI_T, "u": kVK_ANSI_U, "v": kVK_ANSI_V, "w": kVK_ANSI_W, "x": kVK_ANSI_X,
        "y": kVK_ANSI_Y, "z": kVK_ANSI_Z, "0": kVK_ANSI_0, "1": kVK_ANSI_1, "2": kVK_ANSI_2, "3": kVK_ANSI_3,
        "4": kVK_ANSI_4, "5": kVK_ANSI_5, "6": kVK_ANSI_6, "7": kVK_ANSI_7, "8": kVK_ANSI_8, "9": kVK_ANSI_9,
    ]

    static func keyCode(for key: String) -> UInt16? {
        if let code = named[key] { return UInt16(code) }
        guard key.count == 1, let c = key.lowercased().first else { return nil }
        return keyCode(forCharacter: c)
    }

    /// The key that types `c` in the current layout, else its ANSI position.
    static func keyCode(forCharacter c: Character) -> UInt16? {
        layoutTable()[c] ?? ansi[c].map(UInt16.init)
    }

    /// Reverse lookup for the shortcut recorder.
    static func keyName(for event: NSEvent) -> String? {
        let code = Int(event.keyCode)
        if let name = named.first(where: { $0.value == code })?.key { return name }
        if let c = layoutTable().first(where: { Int($0.value) == code })?.key ?? ansi.first(where: { $0.value == code })?.key,
           c.isLetter || c.isNumber {
            return String(c).uppercased()
        }
        return nil
    }

    static func keyEquivalent(for key: String) -> KeyEquivalent? {
        switch key {
        case "Space": .space
        case "Tab": .tab
        case "Home": .home
        case "End": .end
        case "PageUp": .pageUp
        case "PageDown": .pageDown
        case "Grave": "`"
        case "Comma": ","
        case "Period": "."
        case "Slash": "/"
        case "Semicolon": ";"
        default: key.count == 1 ? key.lowercased().first.map { KeyEquivalent($0) } : nil
        }
    }

    /// Digit 1…9 for ⌘1…⌘9 / ⇧⌘1…⇧⌘9 across keyboard layouts (Shift changes `charactersIgnoringModifiers`).
    static func digit(for event: NSEvent) -> Int? {
        switch Int(event.keyCode) {
        case kVK_ANSI_1, kVK_ANSI_Keypad1: return 1
        case kVK_ANSI_2, kVK_ANSI_Keypad2: return 2
        case kVK_ANSI_3, kVK_ANSI_Keypad3: return 3
        case kVK_ANSI_4, kVK_ANSI_Keypad4: return 4
        case kVK_ANSI_5, kVK_ANSI_Keypad5: return 5
        case kVK_ANSI_6, kVK_ANSI_Keypad6: return 6
        case kVK_ANSI_7, kVK_ANSI_Keypad7: return 7
        case kVK_ANSI_8, kVK_ANSI_Keypad8: return 8
        case kVK_ANSI_9, kVK_ANSI_Keypad9: return 9
        default:
            if let chars = event.charactersIgnoringModifiers, let d = Int(chars), (1...9).contains(d) {
                return d
            }
            return nil
        }
    }

    /// Characters produced by each key code (no modifiers) in the current keyboard layout.
    private static func layoutTable() -> [Character: UInt16] {
        guard let source = TISCopyCurrentKeyboardLayoutInputSource()?.takeRetainedValue(),
              let raw = TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData)
        else { return [:] }
        let data = Unmanaged<CFData>.fromOpaque(raw).takeUnretainedValue() as Data
        var table: [Character: UInt16] = [:]
        data.withUnsafeBytes { buffer in
            guard let layout = buffer.baseAddress?.assumingMemoryBound(to: UCKeyboardLayout.self) else { return }
            for code in UInt16(0)..<128 {
                var deadKeys: UInt32 = 0
                var length = 0
                var chars = [UniChar](repeating: 0, count: 4)
                let status = UCKeyTranslate(
                    layout, code, UInt16(kUCKeyActionDisplay), 0, UInt32(LMGetKbdType()),
                    OptionBits(kUCKeyTranslateNoDeadKeysMask), &deadKeys, chars.count, &length, &chars
                )
                guard status == noErr, length == 1, let scalar = Unicode.Scalar(chars[0]) else { continue }
                let lower = Character(String(scalar).lowercased())
                if lower.isLetter || lower.isNumber, table[lower] == nil, lower.isASCII { table[lower] = code }
            }
        }
        return table
    }
}
