import AppKit
import SwiftUI

/// Anthropic / Claude-inspired Warm Editorial Minimalism design tokens.
/// Adapts seamlessly between Warm Parchment (Light) and Warm Charcoal (Dark).
enum TacetTheme {
    // MARK: - Surfaces
    static let canvas = Color(nsColor: adaptive(
        light: NSColor(red: 0.980, green: 0.976, blue: 0.961, alpha: 1.0), // #FAF9F5
        dark:  NSColor(red: 0.098, green: 0.098, blue: 0.094, alpha: 1.0)  // #191918
    ))

    static let surface = Color(nsColor: adaptive(
        light: NSColor(red: 1.000, green: 1.000, blue: 0.996, alpha: 1.0), // #FFFFFE
        dark:  NSColor(red: 0.133, green: 0.133, blue: 0.125, alpha: 1.0)  // #222220
    ))

    static let surfaceMuted = Color(nsColor: adaptive(
        light: NSColor(red: 0.953, green: 0.945, blue: 0.918, alpha: 1.0), // #F3F1EA
        dark:  NSColor(red: 0.165, green: 0.162, blue: 0.153, alpha: 1.0)  // #2A2927
    ))

    static let border = Color(nsColor: adaptive(
        light: NSColor(red: 0.898, green: 0.886, blue: 0.851, alpha: 1.0), // #E5E2D9
        dark:  NSColor(red: 0.208, green: 0.204, blue: 0.188, alpha: 1.0)  // #353430
    ))

    // MARK: - Ink
    static let inkPrimary = Color(nsColor: adaptive(
        light: NSColor(red: 0.078, green: 0.078, blue: 0.075, alpha: 1.0), // #141413
        dark:  NSColor(red: 0.957, green: 0.953, blue: 0.933, alpha: 1.0)  // #F4F3EE
    ))

    static let inkSecondary = Color(nsColor: adaptive(
        light: NSColor(red: 0.420, green: 0.408, blue: 0.376, alpha: 1.0), // #6B6860
        dark:  NSColor(red: 0.612, green: 0.604, blue: 0.573, alpha: 1.0)  // #9C9A92
    ))

    static let inkTertiary = Color(nsColor: adaptive(
        light: NSColor(red: 0.580, green: 0.565, blue: 0.529, alpha: 1.0), // #949087
        dark:  NSColor(red: 0.455, green: 0.447, blue: 0.420, alpha: 1.0)  // #74726B
    ))

    // MARK: - Accent & Semantic Status (restrained editorial tones)
    static let accent = Color(red: 0.851, green: 0.467, blue: 0.341)        // #D97757 Claude Terracotta
    static let accentPressed = Color(red: 0.776, green: 0.380, blue: 0.247) // #C6613F

    static let statusAllowed = Color(red: 0.220, green: 0.631, blue: 0.451) // #38A173 Sage Emerald
    static let statusRisk = Color(red: 0.831, green: 0.541, blue: 0.161)    // #D48A29 Warm Amber
    static let statusBlocked = Color(red: 0.784, green: 0.294, blue: 0.192) // #C84B31 Terracotta Red
    static let statusChecking = Color(red: 0.549, green: 0.537, blue: 0.502)// #8C8980 Warm Stone
    static let statusDisabled = Color(red: 0.380, green: 0.369, blue: 0.345)// #615E58 Charcoal Stone

    static func color(for status: GuardStatus) -> Color {
        switch status {
        case .allowed: return statusAllowed
        case .allowedWithRisk: return statusRisk
        case .blocked: return statusBlocked
        case .checking: return statusChecking
        case .disabled: return statusDisabled
        }
    }

    static func nsColor(for status: GuardStatus) -> NSColor {
        switch status {
        case .allowed: return NSColor(red: 0.220, green: 0.631, blue: 0.451, alpha: 1.0)
        case .allowedWithRisk: return NSColor(red: 0.831, green: 0.541, blue: 0.161, alpha: 1.0)
        case .blocked: return NSColor(red: 0.784, green: 0.294, blue: 0.192, alpha: 1.0)
        case .checking: return NSColor(red: 0.549, green: 0.537, blue: 0.502, alpha: 1.0)
        case .disabled: return NSColor(red: 0.420, green: 0.408, blue: 0.376, alpha: 1.0)
        }
    }

    // MARK: - Typography
    static let brandFont = Font.system(size: 17, weight: .semibold, design: .serif)
    static let heroIpFont = Font.system(size: 19, weight: .medium, design: .monospaced)
    static let sectionTitleFont = Font.system(size: 11, weight: .semibold, design: .default)
    static let bodyFont = Font.system(size: 12.5, weight: .regular, design: .default)
    static let monoSmallFont = Font.system(size: 11.5, weight: .regular, design: .monospaced)

    private static func adaptive(light: NSColor, dark: NSColor) -> NSColor {
        NSColor(name: nil) { appearance in
            let match = appearance.bestMatch(from: [.darkAqua, .aqua])
            return match == .darkAqua ? dark : light
        }
    }
}

struct EditorialCard<Content: View>: View {
    let content: Content

    init(@ViewBuilder content: () -> Content) {
        self.content = content()
    }

    var body: some View {
        content
            .padding(14)
            .background(TacetTheme.surface)
            .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: 12, style: .continuous)
                    .strokeBorder(TacetTheme.border, lineWidth: 1)
            )
    }
}

struct TerracottaButtonStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.system(size: 12, weight: .medium))
            .foregroundStyle(Color.white)
            .padding(.horizontal, 12)
            .padding(.vertical, 7)
            .background(
                configuration.isPressed ? TacetTheme.accentPressed : TacetTheme.accent,
                in: RoundedRectangle(cornerRadius: 8, style: .continuous)
            )
            .scaleEffect(configuration.isPressed ? 0.985 : 1.0)
            .animation(.easeOut(duration: 0.12), value: configuration.isPressed)
    }
}

struct WarmOutlineButtonStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.system(size: 12, weight: .medium))
            .foregroundStyle(TacetTheme.inkPrimary)
            .padding(.horizontal, 11)
            .padding(.vertical, 7)
            .background(
                configuration.isPressed ? TacetTheme.surfaceMuted : TacetTheme.surface,
                in: RoundedRectangle(cornerRadius: 8, style: .continuous)
            )
            .overlay(
                RoundedRectangle(cornerRadius: 8, style: .continuous)
                    .strokeBorder(TacetTheme.border, lineWidth: 1)
            )
            .scaleEffect(configuration.isPressed ? 0.985 : 1.0)
            .animation(.easeOut(duration: 0.12), value: configuration.isPressed)
    }
}

struct StatusPill: View {
    let text: String
    let tint: Color

    var body: some View {
        HStack(spacing: 5) {
            Circle()
                .fill(tint)
                .frame(width: 6, height: 6)
            Text(text)
                .font(.system(size: 11, weight: .medium))
                .foregroundStyle(tint)
        }
        .padding(.horizontal, 8)
        .padding(.vertical, 3.5)
        .background(tint.opacity(0.12), in: Capsule())
    }
}
