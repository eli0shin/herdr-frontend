import SwiftUI
import UIKit

/// Eli's arctic theme (`assets/themes/arctic.json`) and the Agents list's own colors
/// (`crates/app/src/view/sidebar.rs`). Only the terminal and the Agents list use these; every
/// other screen uses the system's colors.
enum Arctic {
    static let canvas = Color(hex: 0x1E1E1E)
    static let foreground = Color(hex: 0xD4D4D4)
    static let dim = Color(hex: 0x8F8F8F)
    static let working = Color(hex: 0x3794FF)
    static let blocked = Color(hex: 0xCCA700)
    static let done = Color(hex: 0x89D185)
    static let selection = Color(hex: 0x04395E)
    static let hover = Color(hex: 0x2D2D2D)
    /// The list's live titles: a touch under white (`LIVE_TITLE`).
    static let liveTitle = Color(hex: 0xF2F2F2)
    /// A chip's fill: white at 5% (`CHIP`).
    static let chip = Color.white.opacity(0x0D / 255)
    static let pi = Color(hex: 0xA78BFA)

    /// The terminal's 16 colors (Eli's Ghostty palette, the same as arctic's).
    static let ansi: [Color] = [
        0x1E1E1E, 0xF44747, 0x6A9955, 0xD7BA7D, 0x569CD6, 0xC586C0, 0x4DC9B0, 0xDDDDDD,
        0x808080, 0xF55757, 0x80AD6B, 0xE1CB9E, 0x6FABDC, 0xD6A9D2, 0x70D3BF, 0xFFFFFF,
    ].map { Color(hex: $0) }

    static func tone(_ status: Status) -> Color {
        switch status {
        case .working: working
        case .blocked: blocked
        case .done: done
        case .idle: dim
        }
    }
}

extension Color {
    init(hex: UInt32, alpha: Double = 1) {
        self.init(
            .sRGB,
            red: Double((hex >> 16) & 0xFF) / 255,
            green: Double((hex >> 8) & 0xFF) / 255,
            blue: Double(hex & 0xFF) / 255,
            opacity: alpha
        )
    }
}

/// One of the desktop's glyphs (`assets/icons`, Lucide, and the chrome's own monitor and
/// server), from the asset catalog as a template image.
struct Glyph: View {
    let name: String
    var size: CGFloat = 20
    init(_ name: String, size: CGFloat = 20) {
        self.name = name
        self.size = size
    }
    var body: some View {
        Image("glyph-\(name)")
            .resizable()
            .renderingMode(.template)
            .frame(width: size, height: size)
            .accessibilityHidden(true)
    }
}

extension Label where Title == Text, Icon == Image {
    /// A label whose icon is one of the desktop's glyphs.
    init(_ title: String, glyph: String) {
        self.init(title, image: "glyph-\(glyph)")
    }
}

extension View {
    /// Inline titles in the iPad's columns, large titles on the iPhone, as Mail does.
    func columnTitleStyle() -> some View {
        navigationBarTitleDisplayMode(UIDevice.current.userInterfaceIdiom == .pad ? .inline : .automatic)
    }
}
