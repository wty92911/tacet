import AppKit
import SwiftUI

@main
struct TacetApp: App {
    @NSApplicationDelegateAdaptor(AppDelegate.self) var appDelegate

    var body: some Scene {
        Settings {
            EmptyView()
        }
    }
}

@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate {
    private var statusItem: NSStatusItem?
    private let popover = NSPopover()
    private let viewModel = TacetViewModel()

    func applicationDidFinishLaunching(_ notification: Notification) {
        NSApp.setActivationPolicy(.accessory)

        NotificationManager.shared.setup()
        NotificationManager.shared.onNotificationClicked = { [weak self] in
            self?.showPopover()
        }

        let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.squareLength)
        if let button = item.button {
            button.action = #selector(handleStatusBarClick(_:))
            button.target = self
            button.sendAction(on: [.leftMouseUp, .rightMouseUp])
            button.imagePosition = .imageOnly
            button.title = ""
            updateStatusIcon(for: viewModel.currentGuardStatus, button: button)
        }
        statusItem = item

        popover.contentSize = NSSize(width: 396, height: 540)
        popover.behavior = .transient
        popover.animates = true
        popover.contentViewController = NSHostingController(rootView: MenuBarView(vm: viewModel))

        viewModel.onStatusChange = { [weak self] newStatus in
            guard let self, let button = self.statusItem?.button else { return }
            self.updateStatusIcon(for: newStatus, button: button)
        }
    }

    @objc private func handleStatusBarClick(_ sender: Any?) {
        guard let event = NSApp.currentEvent else {
            togglePopover(sender)
            return
        }
        if event.type == .rightMouseUp || event.modifierFlags.contains(.control) {
            showContextMenu()
        } else {
            togglePopover(sender)
        }
    }

    private func togglePopover(_ sender: Any?) {
        if popover.isShown {
            popover.performClose(sender)
        } else {
            showPopover()
        }
    }

    func showPopover() {
        guard let button = statusItem?.button else { return }
        NSApp.activate(ignoringOtherApps: true)
        if !popover.isShown {
            popover.show(relativeTo: button.bounds, of: button, preferredEdge: .minY)
        }
        popover.contentViewController?.view.window?.makeKey()
    }

    private func showContextMenu() {
        popover.performClose(nil)
        let menu = NSMenu()

        let statusTitle = "Tacet · \(viewModel.currentGuardStatus.label)"
        let headerItem = NSMenuItem(title: statusTitle, action: nil, keyEquivalent: "")
        headerItem.isEnabled = false
        menu.addItem(headerItem)

        if let ip = viewModel.status?.currentEgress?.exitIp,
           let country = viewModel.status?.currentEgress?.country
        {
            let ipItem = NSMenuItem(title: "出口：\(ip) (\(country))", action: nil, keyEquivalent: "")
            ipItem.isEnabled = false
            menu.addItem(ipItem)
        }

        menu.addItem(.separator())

        let recheck = NSMenuItem(title: "立即重新检测", action: #selector(menuRecheck), keyEquivalent: "r")
        recheck.target = self
        menu.addItem(recheck)

        let lockTitle = viewModel.status?.lockedIp == nil ? "锁定当前出口 IP" : "解除 IP 锁定"
        let lockItem = NSMenuItem(title: lockTitle, action: #selector(menuToggleLock), keyEquivalent: "l")
        lockItem.target = self
        menu.addItem(lockItem)

        let copyItem = NSMenuItem(title: "复制 Guard Proxy 环境变量", action: #selector(menuCopyProxy), keyEquivalent: "c")
        copyItem.target = self
        menu.addItem(copyItem)

        let toggleTitle = viewModel.status?.protectionEnabled == true ? "暂停网络保护" : "开启网络保护"
        let toggleItem = NSMenuItem(title: toggleTitle, action: #selector(menuToggleProtection), keyEquivalent: "")
        toggleItem.target = self
        menu.addItem(toggleItem)

        menu.addItem(.separator())

        let quitItem = NSMenuItem(title: "退出 Tacet", action: #selector(menuQuit), keyEquivalent: "q")
        quitItem.target = self
        menu.addItem(quitItem)

        statusItem?.menu = menu
        statusItem?.button?.performClick(nil)
        statusItem?.menu = nil
    }

    @objc private func menuRecheck() { viewModel.triggerRecheck(trigger: "menubar_context") }
    @objc private func menuToggleLock() { viewModel.toggleLockCurrentIp() }
    @objc private func menuCopyProxy() { viewModel.copyGuardProxyEnv() }
    @objc private func menuToggleProtection() { viewModel.toggleProtection() }
    @objc private func menuQuit() { NSApplication.shared.terminate(nil) }

    /// Renders a crisp, pure-icon macOS menu bar emblem:
    /// - 4 minimalist acoustic waveform bars that adapt automatically to light/dark menu bars;
    /// - A clean mute slash when Blocked (echoing *tacet*);
    /// - A bottom-right semantic status dot with a subtle cutout halo.
    private func updateStatusIcon(for status: GuardStatus, button: NSStatusBarButton) {
        let dotColor = TacetTheme.nsColor(for: status)
        let isBlocked = status == .blocked
        let isDisabled = status == .disabled
        let isChecking = status == .checking

        let size = NSSize(width: 20, height: 18)
        let img = NSImage(size: size, flipped: false) { _ in
            guard let cg = NSGraphicsContext.current?.cgContext else { return false }

            // Adaptive monochrome glyph color matching the native macOS menu bar appearance.
            let baseInk: NSColor = isDisabled
                ? NSColor.labelColor.withAlphaComponent(0.38)
                : NSColor.labelColor.withAlphaComponent(0.92)

            let barWidths: CGFloat = 1.9
            let gap: CGFloat = 1.7
            let heights: [CGFloat] = [5.2, 10.6, 12.4, 7.2]
            let startX: CGFloat = 2.6
            let centerY: CGFloat = 9.2

            cg.saveGState()
            baseInk.setFill()
            for (idx, h) in heights.enumerated() {
                let x = startX + CGFloat(idx) * (barWidths + gap)
                let y = centerY - h / 2.0
                let rect = CGRect(x: x, y: y, width: barWidths, height: h)
                let barPath = NSBezierPath(roundedRect: rect, xRadius: barWidths / 2.0, yRadius: barWidths / 2.0)
                barPath.fill()
            }

            // Mute slash when Blocked ("tacet" = silent).
            if isBlocked {
                let slash = NSBezierPath()
                slash.move(to: NSPoint(x: 2.2, y: 3.4))
                slash.line(to: NSPoint(x: 15.6, y: 14.8))
                slash.lineCapStyle = .round

                // Cutout underlay for crisp separation over the waveform bars
                cg.setBlendMode(.clear)
                slash.lineWidth = 3.2
                slash.stroke()

                cg.setBlendMode(.normal)
                dotColor.setStroke()
                slash.lineWidth = 1.55
                slash.stroke()
            }
            cg.restoreGState()

            // Bottom-right semantic status badge with clean cutout separation.
            let dotCenter = NSPoint(x: 16.0, y: 4.0)
            let cutoutRadius: CGFloat = 3.6
            let dotRadius: CGFloat = 2.55

            cg.saveGState()
            cg.setBlendMode(.clear)
            let cutoutRect = CGRect(
                x: dotCenter.x - cutoutRadius,
                y: dotCenter.y - cutoutRadius,
                width: cutoutRadius * 2,
                height: cutoutRadius * 2
            )
            NSBezierPath(ovalIn: cutoutRect).fill()
            cg.restoreGState()

            let dotRect = CGRect(
                x: dotCenter.x - dotRadius,
                y: dotCenter.y - dotRadius,
                width: dotRadius * 2,
                height: dotRadius * 2
            )
            if isChecking {
                // Hollow ring while actively probing
                dotColor.setStroke()
                let ring = NSBezierPath(ovalIn: dotRect.insetBy(dx: 0.5, dy: 0.5))
                ring.lineWidth = 1.25
                ring.stroke()
            } else {
                dotColor.setFill()
                NSBezierPath(ovalIn: dotRect).fill()
            }

            return true
        }
        img.isTemplate = false
        button.image = img
        button.title = ""
        button.toolTip = "Tacet — \(status.label)"
    }
}
