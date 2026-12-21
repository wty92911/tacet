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

/// Borderless, zero-animation floating panel anchored cleanly below the menu bar icon
/// (modern macOS Control Center / Magpie style).
private final class MenuBarPanel: NSPanel {
    override var canBecomeKey: Bool { true }
    override var canBecomeMain: Bool { false }

    override func cancelOperation(_ sender: Any?) {
        orderOut(nil)
    }
}

@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate, NSWindowDelegate {
    private var statusItem: NSStatusItem?
    private var panel: MenuBarPanel?
    private let viewModel = TacetViewModel()
    private var globalClickMonitor: Any?

    func applicationDidFinishLaunching(_ notification: Notification) {
        NSApp.setActivationPolicy(.accessory)

        NotificationManager.shared.setup()
        NotificationManager.shared.onNotificationClicked = { [weak self] in
            self?.showPanel()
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

        setupPanel()

        viewModel.onStatusChange = { [weak self] newStatus in
            guard let self, let button = self.statusItem?.button else { return }
            self.updateStatusIcon(for: newStatus, button: button)
        }
    }

    private func setupPanel() {
        let hosting = NSHostingController(rootView: MenuBarView(vm: viewModel))
        let fitting = hosting.view.fittingSize
        let size = NSSize(width: 388, height: max(480, min(fitting.height, 560)))

        let p = MenuBarPanel(
            contentRect: NSRect(origin: .zero, size: size),
            styleMask: [.borderless, .nonactivatingPanel],
            backing: .buffered,
            defer: true
        )
        p.isFloatingPanel = true
        p.level = .statusBar
        p.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .transient]
        p.isOpaque = false
        p.backgroundColor = .clear
        p.hasShadow = true
        p.animationBehavior = .none
        p.hidesOnDeactivate = false
        p.contentViewController = hosting
        p.delegate = self
        panel = p
    }

    @objc private func handleStatusBarClick(_ sender: Any?) {
        guard let event = NSApp.currentEvent else {
            togglePanel()
            return
        }
        if event.type == .rightMouseUp || event.modifierFlags.contains(.control) {
            showContextMenu()
        } else {
            togglePanel()
        }
    }

    private func togglePanel() {
        if let panel, panel.isVisible {
            hidePanel()
        } else {
            showPanel()
        }
    }

    func showPanel() {
        guard let panel, let button = statusItem?.button, let buttonWin = button.window else {
            return
        }

        // Size cleanly to fit current content without jitter.
        if let contentView = panel.contentViewController?.view {
            let h = max(460, min(contentView.fittingSize.height, 560))
            panel.setContentSize(NSSize(width: 388, height: h))
        }

        let buttonFrame = buttonWin.convertToScreen(button.convert(button.bounds, to: nil))
        let panelSize = panel.frame.size
        let screen = buttonWin.screen ?? NSScreen.main
        let visible = screen?.visibleFrame ?? NSRect(x: 0, y: 0, width: 1440, height: 900)

        var x = buttonFrame.midX - panelSize.width / 2.0
        x = max(visible.minX + 8, min(x, visible.maxX - panelSize.width - 8))
        let y = buttonFrame.minY - panelSize.height - 6.0

        panel.setFrameOrigin(NSPoint(x: round(x), y: round(y)))
        NSApp.activate(ignoringOtherApps: true)
        panel.makeKeyAndOrderFront(nil)

        installOutsideClickMonitor()
    }

    func hidePanel() {
        panel?.orderOut(nil)
        removeOutsideClickMonitor()
    }

    func windowDidResignKey(_ notification: Notification) {
        hidePanel()
    }

    private func installOutsideClickMonitor() {
        removeOutsideClickMonitor()
        globalClickMonitor = NSEvent.addGlobalMonitorForEvents(
            matching: [.leftMouseDown, .rightMouseDown]
        ) { [weak self] _ in
            Task { @MainActor [weak self] in
                self?.hidePanel()
            }
        }
    }

    private func removeOutsideClickMonitor() {
        if let monitor = globalClickMonitor {
            NSEvent.removeMonitor(monitor)
            globalClickMonitor = nil
        }
    }

    private func showContextMenu() {
        hidePanel()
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

    /// Renders a restrained, low-saturation macOS menu bar emblem:
    /// - 4 minimalist acoustic waveform bars adapted to light/dark menu bar appearance;
    /// - Clean mute slash when Blocked (*tacet*);
    /// - Small low-saturation semantic status dot in the lower-right corner.
    private func updateStatusIcon(for status: GuardStatus, button: NSStatusBarButton) {
        let dotColor = TacetTheme.nsColor(for: status)
        let isBlocked = status == .blocked
        let isDisabled = status == .disabled
        let isChecking = status == .checking

        let size = NSSize(width: 20, height: 18)
        let img = NSImage(size: size, flipped: false) { _ in
            guard let cg = NSGraphicsContext.current?.cgContext else { return false }

            let baseInk: NSColor = isDisabled
                ? NSColor.labelColor.withAlphaComponent(0.35)
                : NSColor.labelColor.withAlphaComponent(0.84)

            let barWidth: CGFloat = 1.85
            let gap: CGFloat = 1.7
            let heights: [CGFloat] = [4.8, 9.8, 11.6, 6.8]
            let startX: CGFloat = 2.8
            let centerY: CGFloat = 9.2

            cg.saveGState()
            baseInk.setFill()
            for (idx, h) in heights.enumerated() {
                let x = startX + CGFloat(idx) * (barWidth + gap)
                let y = centerY - h / 2.0
                let rect = CGRect(x: x, y: y, width: barWidth, height: h)
                NSBezierPath(roundedRect: rect, xRadius: barWidth / 2.0, yRadius: barWidth / 2.0).fill()
            }

            if isBlocked {
                let slash = NSBezierPath()
                slash.move(to: NSPoint(x: 2.4, y: 3.6))
                slash.line(to: NSPoint(x: 15.2, y: 14.4))
                slash.lineCapStyle = .round

                cg.setBlendMode(.clear)
                slash.lineWidth = 3.0
                slash.stroke()

                cg.setBlendMode(.normal)
                dotColor.setStroke()
                slash.lineWidth = 1.45
                slash.stroke()
            }
            cg.restoreGState()

            let dotCenter = NSPoint(x: 15.8, y: 4.1)
            let cutoutRadius: CGFloat = 3.2
            let dotRadius: CGFloat = 2.2

            cg.saveGState()
            cg.setBlendMode(.clear)
            NSBezierPath(ovalIn: CGRect(
                x: dotCenter.x - cutoutRadius,
                y: dotCenter.y - cutoutRadius,
                width: cutoutRadius * 2,
                height: cutoutRadius * 2
            )).fill()
            cg.restoreGState()

            let dotRect = CGRect(
                x: dotCenter.x - dotRadius,
                y: dotCenter.y - dotRadius,
                width: dotRadius * 2,
                height: dotRadius * 2
            )
            if isChecking {
                dotColor.setStroke()
                let ring = NSBezierPath(ovalIn: dotRect.insetBy(dx: 0.45, dy: 0.45))
                ring.lineWidth = 1.15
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
