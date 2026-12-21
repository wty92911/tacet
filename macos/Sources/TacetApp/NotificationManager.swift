import Foundation
import UserNotifications

/// Delivers native macOS UserNotifications owned by `Tacet.app` (never Script Editor)
/// and opens Tacet's menu bar popover immediately when the user clicks a notification.
@MainActor
final class NotificationManager: NSObject, UNUserNotificationCenterDelegate {
    static let shared = NotificationManager()
    var onNotificationClicked: (@MainActor () -> Void)?
    private var isAuthorized = false

    func setup() {
        // UNUserNotificationCenter requires a valid .app bundle; skip cleanly if run bare.
        guard Bundle.main.bundleURL.pathExtension == "app" else { return }
        let center = UNUserNotificationCenter.current()
        center.delegate = self
        center.requestAuthorization(options: [.alert, .sound, .badge]) { granted, _ in
            Task { @MainActor in
                self.isAuthorized = granted
            }
        }
    }

    func post(title: String, body: String, priority: String, identifier: String) {
        guard Bundle.main.bundleURL.pathExtension == "app" else { return }
        let content = UNMutableNotificationContent()
        content.title = title
        content.body = body
        if priority == "critical" {
            content.sound = .defaultCritical
            content.interruptionLevel = .timeSensitive
        } else if priority == "high" {
            content.sound = .default
            content.interruptionLevel = .timeSensitive
        } else {
            content.sound = .default
            content.interruptionLevel = .active
        }

        let req = UNNotificationRequest(
            identifier: identifier,
            content: content,
            trigger: nil
        )
        UNUserNotificationCenter.current().add(req)
    }

    nonisolated func userNotificationCenter(
        _ center: UNUserNotificationCenter,
        willPresent notification: UNNotification
    ) async -> UNNotificationPresentationOptions {
        [.banner, .sound, .list]
    }

    nonisolated func userNotificationCenter(
        _ center: UNUserNotificationCenter,
        didReceive response: UNNotificationResponse
    ) async {
        await MainActor.run {
            self.onNotificationClicked?()
        }
    }
}
