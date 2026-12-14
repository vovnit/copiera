import CopieraCore
import Foundation
import SwiftUI

public extension CopieraCore.Category {
    var systemImage: String {
        switch self {
        case .text: "text.alignleft"
        case .link: "link"
        case .code: "chevron.left.forwardslash.chevron.right"
        case .color: "paintpalette"
        case .email: "envelope"
        case .phone: "phone"
        case .image: "photo"
        case .file: "doc"
        }
    }

    var title: LocalizedStringResource {
        switch self {
        case .text: "Text"
        case .link: "Link"
        case .code: "Code"
        case .color: "Color"
        case .email: "Email"
        case .phone: "Phone"
        case .image: "Image"
        case .file: "File"
        }
    }
}

public extension SensitiveKind {
    var title: LocalizedStringResource {
        switch self {
        case .concealed: "Password"
        case .password: "Possible password"
        case .paymentCard: "Payment card"
        case .iban: "Bank account"
        case .privateKey: "Private key"
        case .apiToken: "API token"
        case .jwt: "Access token"
        case .credentials: "Credentials"
        case .userMarked: "Sensitive"
        }
    }
}

public extension ClipCard {
    var lastUsedDate: Date { Date(timeIntervalSince1970: TimeInterval(lastUsedAt) / 1000) }

    var sourceLabel: String {
        title ?? sourceAppName ?? String(localized: category.title)
    }

    /// Size line shown in the card footer.
    var infoLine: String {
        switch category {
        case .image: return "\(imageWidth) × \(imageHeight)"
        case .file: return String(localized: "\(fileNames.count) files")
        default: return textLength > 0 ? String(localized: "\(Int(textLength)) characters") : ""
        }
    }

    /// VoiceOver label: what and where from, never the secret itself.
    var accessibilityDescription: String {
        let what: String
        if let sensitive {
            what = String(localized: "\(String(localized: sensitive.title)), hidden")
        } else {
            switch category {
            case .image: what = String(localized: "Image, \(Int(imageWidth)) by \(Int(imageHeight)) pixels")
            case .file: what = String(localized: "\(fileNames.count) files")
            default: what = "\(String(localized: category.title)): \(preview.prefix(120))"
            }
        }
        var parts = [what]
        if let app = sourceAppName { parts.append(String(localized: "from \(app)")) }
        if pinned { parts.append(String(localized: "pinned")) }
        parts.append(lastUsedDate.formatted(.relative(presentation: .named)))
        return parts.joined(separator: ", ")
    }
}

public extension Color {
    /// Parses the core's normalised `#RRGGBB` / `#RRGGBBAA`.
    init?(hex: String) {
        var s = hex
        guard s.hasPrefix("#") else { return nil }
        s.removeFirst()
        guard s.count == 6 || s.count == 8, let v = UInt64(s, radix: 16) else { return nil }
        let hasAlpha = s.count == 8
        let r = Double((v >> (hasAlpha ? 24 : 16)) & 0xFF) / 255
        let g = Double((v >> (hasAlpha ? 16 : 8)) & 0xFF) / 255
        let b = Double((v >> (hasAlpha ? 8 : 0)) & 0xFF) / 255
        let a = hasAlpha ? Double(v & 0xFF) / 255 : 1
        self.init(.sRGB, red: r, green: g, blue: b, opacity: a)
    }
}

public enum FieldKind {
    case password, newPassword, username, url
}

public extension View {
    /// AutoFill hints. Applied on iOS only: macOS text fields take a different, narrower set.
    @ViewBuilder
    func fieldKind(_ kind: FieldKind) -> some View {
        #if os(iOS)
        switch kind {
        case .password: textContentType(.password)
        case .newPassword: textContentType(.newPassword)
        case .username: textContentType(.username).textInputAutocapitalization(.never).autocorrectionDisabled()
        case .url: textContentType(.URL).keyboardType(.URL).textInputAutocapitalization(.never).autocorrectionDisabled()
        }
        #else
        self
        #endif
    }
}
