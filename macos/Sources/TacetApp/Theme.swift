import AppKit
import SwiftUI

/// Anthropic / Claude-inspired Warm Editorial Minimalism — low-saturation,
/// zero-fluff tokens tailored for a persistent macOS menu bar utility.
enum TacetTheme {
    // MARK: - Surfaces
    static let canvas = Color(nsColor: adaptive(
        light: NSColor(red: 0.980, green: 0.976, blue: 0.965, alpha: 1.0), // #FAF9F6
        dark:  NSColor(red: 0.102, green: 0.102, blue: 0.098, alpha: 1.0)  // #1A1A19
    ))

    static let surface = Color(nsColor: adaptive(
        light: NSColor(red: 1.000, green: 1.000, blue: 0.996, alpha: 1.0), // #FFFFFE
        dark:  NSColor(red: 0.133, green: 0.133, blue: 0.125, alpha: 1.0)  // #222220
    ))

    static let surfaceMuted = Color(nsColor: adaptive(
        light: NSColor(red: 0.949, green: 0.941, blue: 0.918, alpha: 1.0), // #F2F0EA
        dark:  NSColor(red: 0.165, green: 0.161, blue: 0.153, alpha: 1.0)  // #2A2927
    ))

    static let border = Color(nsColor: adaptive(
        light: NSColor(red: 0.902, green: 0.890, blue: 0.855, alpha: 1.0), // #E6E3DA
        dark:  NSColor(red: 0.200, green: 0.196, blue: 0.180, alpha: 1.0)  // #33322E
    ))

    // MARK: - Ink
    static let inkPrimary = Color(nsColor: adaptive(
        light: NSColor(red: 0.110, green: 0.106, blue: 0.098, alpha: 1.0), // #1C1B19
        dark:  NSColor(red: 0.933, green: 0.929, blue: 0.910, alpha: 1.0)  // #EEEDE8
    ))

    static let inkSecondary = Color(nsColor: adaptive(
        light: NSColor(red: 0.431, green: 0.420, blue: 0.392, alpha: 1.0), // #6E6B64
        dark:  NSColor(red: 0.596, green: 0.584, blue: 0.553, alpha: 1.0)  // #98958D
    ))

    static let inkTertiary = Color(nsColor: adaptive(
        light: NSColor(red: 0.584, green: 0.573, blue: 0.541, alpha: 1.0), // #95928A
        dark:  NSColor(red: 0.443, green: 0.435, blue: 0.412, alpha: 1.0)  // #716F69
    ))

    // MARK: - Restrained Primary Action & Desaturated Semantic Tones
    static let primaryButtonBg = Color(nsColor: adaptive(
        light: NSColor(red: 0.149, green: 0.145, blue: 0.133, alpha: 1.0), // #262522 warm charcoal
        dark:  NSColor(red: 0.910, green: 0.902, blue: 0.875, alpha: 1.0)  // #E8E6DF warm parchment
    ))

    static let primaryButtonBgPressed = Color(nsColor: adaptive(
        light: NSColor(red: 0.220, green: 0.212, blue: 0.196, alpha: 1.0),
        dark:  NSColor(red: 0.835, green: 0.824, blue: 0.792, alpha: 1.0)
    ))

    static let primaryButtonFg = Color(nsColor: adaptive(
        light: NSColor(red: 0.980, green: 0.976, blue: 0.965, alpha: 1.0),
        dark:  NSColor(red: 0.110, green: 0.106, blue: 0.098, alpha: 1.0)
    ))

    /// Desaturated clay accent reserved sparingly for focus / lock indicators.
    static let accent = Color(red: 0.722, green: 0.427, blue: 0.322)        // #B86D52 muted clay

    static let statusAllowed = Color(red: 0.306, green: 0.561, blue: 0.443) // #4E8F71 muted sage
    static let statusRisk = Color(red: 0.722, green: 0.545, blue: 0.290)    // #B88B4A muted ochre
    static let statusBlocked = Color(red: 0.710, green: 0.345, blue: 0.278) // #B55847 muted brick
    static let statusChecking = Color(red: 0.557, green: 0.549, blue: 0.525)// #8E8C86 warm stone
    static let statusDisabled = Color(red: 0.431, green: 0.424, blue: 0.404)// #6E6C67 muted gray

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
        case .allowed: return NSColor(red: 0.306, green: 0.561, blue: 0.443, alpha: 1.0)
        case .allowedWithRisk: return NSColor(red: 0.722, green: 0.545, blue: 0.290, alpha: 1.0)
        case .blocked: return NSColor(red: 0.710, green: 0.345, blue: 0.278, alpha: 1.0)
        case .checking: return NSColor(red: 0.557, green: 0.549, blue: 0.525, alpha: 1.0)
        case .disabled: return NSColor(red: 0.455, green: 0.447, blue: 0.424, alpha: 1.0)
        }
    }

    // MARK: - Typography
    static let brandFont = Font.system(size: 16.5, weight: .semibold, design: .serif)
    static let heroIpFont = Font.system(size: 18.5, weight: .medium, design: .monospaced)
    static let sectionTitleFont = Font.system(size: 10.5, weight: .semibold, design: .default)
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
            .padding(13)
            .background(TacetTheme.surface)
            .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: 10, style: .continuous)
                    .strokeBorder(TacetTheme.border, lineWidth: 1)
            )
    }
}

struct PrimaryEditorialButtonStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.system(size: 12, weight: .medium))
            .foregroundStyle(TacetTheme.primaryButtonFg)
            .padding(.horizontal, 12)
            .padding(.vertical, 6.5)
            .background(
                configuration.isPressed
                    ? TacetTheme.primaryButtonBgPressed
                    : TacetTheme.primaryButtonBg,
                in: RoundedRectangle(cornerRadius: 7, style: .continuous)
            )
    }
}

struct WarmOutlineButtonStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.system(size: 12, weight: .medium))
            .foregroundStyle(TacetTheme.inkPrimary)
            .padding(.horizontal, 11)
            .padding(.vertical, 6.5)
            .background(
                configuration.isPressed ? TacetTheme.surfaceMuted : TacetTheme.surface,
                in: RoundedRectangle(cornerRadius: 7, style: .continuous)
            )
            .overlay(
                RoundedRectangle(cornerRadius: 7, style: .continuous)
                    .strokeBorder(TacetTheme.border, lineWidth: 1)
            )
    }
}

struct StatusPill: View {
    let text: String
    let tint: Color

    var body: some View {
        HStack(spacing: 5) {
            Circle()
                .fill(tint)
                .frame(width: 5.5, height: 5.5)
            Text(text)
                .font(.system(size: 11, weight: .medium))
                .foregroundStyle(tint)
        }
        .padding(.horizontal, 8)
        .padding(.vertical, 3)
        .background(tint.opacity(0.08), in: Capsule())
        .overlay(
            Capsule().strokeBorder(tint.opacity(0.18), lineWidth: 0.75)
        )
    }
}
