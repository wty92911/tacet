use tacet_core::model::{NotificationPayload, NotificationPriority};
use tokio::process::Command;
use tracing::warn;

/// Delivers a native macOS Notification Center alert via `osascript`
/// (used by the headless daemon; `Tacet.app` can also mirror status natively).
pub async fn send_macos_notification(payload: &NotificationPayload) {
    let title = escape_applescript(&payload.title);
    let body = escape_applescript(&payload.body);
    let sound = match payload.priority {
        NotificationPriority::Critical => " sound name \"Basso\"",
        NotificationPriority::High => " sound name \"Ping\"",
        NotificationPriority::Normal => "",
    };
    let script = format!("display notification \"{body}\" with title \"{title}\"{sound}");
    if let Err(e) = Command::new("/usr/bin/osascript")
        .args(["-e", &script])
        .output()
        .await
    {
        warn!("failed to send macOS notification: {e}");
    }
}

fn escape_applescript(input: &str) -> String {
    input
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
}
