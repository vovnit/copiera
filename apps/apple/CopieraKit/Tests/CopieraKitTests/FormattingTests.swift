import CopieraKit
import SwiftUI
import Testing

@Suite struct FormattingTests {
    @Test func parsesCoreColors() {
        #expect(Color(hex: "#3584E4") != nil)
        #expect(Color(hex: "#3584E480") != nil)
        #expect(Color(hex: "3584E4") == nil)
        #expect(Color(hex: "#XYZ") == nil)
    }

    @Test func everyCategoryHasAnIcon() {
        let all: [CopieraCore.Category] = [.text, .link, .code, .color, .email, .phone, .image, .file]
        for category in all { #expect(!category.systemImage.isEmpty) }
    }

    @Test func coreIsLinked() {
        #expect(!coreVersion().isEmpty)
        #expect(defaultSettings().shortcut.key == "V")
    }
}
