import Foundation

/// Swift twin of the core's snippet expansion (`crates/core/src/snippet.rs`) for the keyboard,
/// which doesn't link the core. Same rules, byte for byte:
///
/// * `{{date}}`, `{{time}}`, `{{datetime}}`, and `{{date:%d/%m/%Y}}` with `%Y %y %m %d %H %M %S %%`
/// * `{{clipboard}}`: the clipboard text, empty when there is none
/// * `{{cursor}}`: removed; where the caret should end up
/// * names are case-insensitive; unknown placeholders and an unclosed `{{` stay as they are
///
/// `SnippetTemplateTests` checks it against the core.
public enum SnippetTemplate {
    public struct Expansion: Equatable, Sendable {
        public var text: String
        /// Caret position in UTF-16 code units, like the core's `cursor_utf16`.
        public var cursorUTF16: Int?
    }

    /// Expands with the device's clock and time zone.
    public static func expand(_ body: String, clipboard: String?, now: Date = .now, timeZone: TimeZone = .current) -> Expansion {
        expand(
            body, clipboard: clipboard, nowMs: Int64((now.timeIntervalSince1970 * 1000).rounded(.down)),
            utcOffsetMinutes: timeZone.secondsFromGMT(for: now) / 60
        )
    }

    public static func expand(_ body: String, clipboard: String?, nowMs: Int64, utcOffsetMinutes: Int) -> Expansion {
        // Works on UTF-8 bytes like the Rust code, so a combining mark after `{{` can't hide it.
        let bytes = Array(body.utf8)
        var out: [UInt8] = []
        out.reserveCapacity(bytes.count)
        var cursor: Int?
        let local = nowMs + Int64(utcOffsetMinutes) * 60_000
        var i = 0
        while let start = find(open, in: bytes, from: i) {
            out += bytes[i..<start]
            guard let end = find(close, in: bytes, from: start + 2) else {
                out += bytes[start...]
                i = bytes.count
                break
            }
            let token = trim(String(decoding: bytes[(start + 2)..<end], as: UTF8.self))
            let name: String
            let argument: String?
            let scalars = token.unicodeScalars
            if let colon = scalars.firstIndex(of: ":") {
                name = asciiLowercased(trim(String(scalars[..<colon])))
                argument = String(scalars[scalars.index(after: colon)...])
            } else {
                name = asciiLowercased(token)
                argument = nil
            }
            switch (name, argument) {
            case ("date", nil): out += format(local, "%Y-%m-%d").utf8
            case ("time", nil): out += format(local, "%H:%M").utf8
            case ("datetime", nil): out += format(local, "%Y-%m-%d %H:%M").utf8
            case ("date", let pattern?), ("time", let pattern?), ("datetime", let pattern?):
                out += format(local, pattern).utf8
            case ("clipboard", nil): out += (clipboard ?? "").utf8
            case ("cursor", nil) where cursor == nil:
                cursor = String(decoding: out, as: UTF8.self).utf16.count
            default:
                out += bytes[start..<(end + 2)]
            }
            i = end + 2
        }
        if i < bytes.count { out += bytes[i...] }
        return Expansion(text: String(decoding: out, as: UTF8.self), cursorUTF16: cursor)
    }

    private static let open: [UInt8] = Array("{{".utf8)
    private static let close: [UInt8] = Array("}}".utf8)

    private static func find(_ needle: [UInt8], in bytes: [UInt8], from: Int) -> Int? {
        guard from + needle.count <= bytes.count else { return nil }
        for i in from...(bytes.count - needle.count) where bytes[i] == needle[0] && bytes[i + 1] == needle[1] {
            return i
        }
        return nil
    }

    /// Rust's `str::trim`: Unicode White_Space at both ends.
    private static func trim(_ text: String) -> String {
        let scalars = text.unicodeScalars
        guard let first = scalars.firstIndex(where: { !$0.properties.isWhitespace }),
              let last = scalars.lastIndex(where: { !$0.properties.isWhitespace }) else { return "" }
        return String(scalars[first...last])
    }

    /// Rust's `to_ascii_lowercase`: other letters stay as they are.
    private static func asciiLowercased(_ text: String) -> String {
        var out = ""
        for scalar in text.unicodeScalars {
            let isUpper = scalar.value >= 0x41 && scalar.value <= 0x5A
            out.unicodeScalars.append(isUpper ? Unicode.Scalar(UInt8(scalar.value + 0x20)) : scalar)
        }
        return out
    }

    /// Local epoch milliseconds with the strftime subset; other `%x` pairs are kept as written.
    private static func format(_ localMs: Int64, _ pattern: String) -> String {
        let secs = floorDiv(localMs, 1000)
        let days = floorDiv(secs, 86_400)
        let secondOfDay = secs - days * 86_400
        let (y, m, d) = civil(fromDays: days)
        let (hh, mm, ss) = (secondOfDay / 3600, secondOfDay % 3600 / 60, secondOfDay % 60)
        var out = ""
        var scalars = pattern.unicodeScalars.makeIterator()
        while let c = scalars.next() {
            guard c == "%" else {
                out.unicodeScalars.append(c)
                continue
            }
            guard let next = scalars.next() else {
                out += "%"
                break
            }
            switch next {
            case "Y": out += pad(y, 4)
            case "y": out += pad(y - floorDiv(y, 100) * 100, 2)
            case "m": out += pad(m, 2)
            case "d": out += pad(d, 2)
            case "H": out += pad(hh, 2)
            case "M": out += pad(mm, 2)
            case "S": out += pad(ss, 2)
            case "%": out += "%"
            default:
                out += "%"
                out.unicodeScalars.append(next)
            }
        }
        return out
    }

    private static func floorDiv(_ a: Int64, _ b: Int64) -> Int64 {
        let q = a / b
        return (a % b != 0 && (a < 0) != (b < 0)) ? q - 1 : q
    }

    /// Howard Hinnant's `civil_from_days`, as in the core.
    private static func civil(fromDays z: Int64) -> (Int64, Int64, Int64) {
        let z = z + 719_468
        let era = floorDiv(z, 146_097)
        let doe = z - era * 146_097
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365
        let y = yoe + era * 400
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100)
        let mp = (5 * doy + 2) / 153
        let d = doy - (153 * mp + 2) / 5 + 1
        let m = mp < 10 ? mp + 3 : mp - 9
        return (m <= 2 ? y + 1 : y, m, d)
    }

    /// Zero-padded like Rust's `{:0N}`; the sign counts towards the width.
    private static func pad(_ value: Int64, _ width: Int) -> String {
        let digits = String(value.magnitude)
        let sign = value < 0 ? "-" : ""
        let zeros = max(0, width - sign.count - digits.count)
        return sign + String(repeating: "0", count: zeros) + digits
    }
}
