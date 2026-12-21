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

        let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
        if let button = item.button {
            button.action = #selector(togglePopover(_:))
            button.target = self
            button.imagePosition = .imageLeading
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

    @objc private func togglePopover(_ sender: Any?) {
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

    private func updateStatusIcon(for status: GuardStatus, button: NSStatusBarButton) {
        let dotColor = TacetTheme.nsColor(for: status)

        let size = NSSize(width: 18, height: 18)
        let img = NSImage(size: size, flipped: false) { rect in
            let ringRect = rect.insetBy(dx: 3.5, dy: 3.5)
            let ring = NSBezierPath(ovalIn: ringRect)
            dotColor.withAlphaComponent(0.24).setFill()
            ring.fill()

            let coreRect = rect.insetBy(dx: 5.5, dy: 5.5)
            let core = NSBezierPath(ovalIn: coreRect)
            dotColor.setFill()
            core.fill()
            return true
        }
        img.isTemplate = false
        button.image = img
        button.title = " Tacet"
        button.toolTip = "Tacet — \(status.label)"
    }
}
