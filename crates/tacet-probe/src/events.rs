use std::process::Stdio;
use std::time::{Duration, Instant, SystemTime};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::mpsc;
use tracing::{debug, warn};

/// Watches macOS kernel routing & interface changes in real time via `/sbin/route -n monitor`
/// (which reads BSD `PF_ROUTE` unprivileged). Coalesces rapid bursts into a single recheck signal.
pub fn spawn_route_monitor(tx: mpsc::Sender<String>) {
    tokio::spawn(async move {
        loop {
            let child = Command::new("/sbin/route")
                .args(["-n", "monitor"])
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .kill_on_drop(true)
                .spawn();

            let mut child = match child {
                Ok(c) => c,
                Err(e) => {
                    warn!("failed to spawn route monitor: {e}");
                    tokio::time::sleep(Duration::from_secs(10)).await;
                    continue;
                }
            };

            let Some(stdout) = child.stdout.take() else {
                tokio::time::sleep(Duration::from_secs(5)).await;
                continue;
            };

            let mut lines = BufReader::new(stdout).lines();
            let mut last_emit = Instant::now()
                .checked_sub(Duration::from_secs(10))
                .unwrap_or_else(Instant::now);

            while let Ok(Some(line)) = lines.next_line().await {
                let is_route_event = line.starts_with("RTM_NEWADDR:")
                    || line.starts_with("RTM_DELADDR:")
                    || line.starts_with("RTM_IFINFO:")
                    || line.starts_with("RTM_ADD:")
                    || line.starts_with("RTM_DELETE:")
                    || line.starts_with("RTM_CHANGE:");
                if is_route_event && last_emit.elapsed() >= Duration::from_millis(1500) {
                    last_emit = Instant::now();
                    debug!(event = %line, "kernel route change observed");
                    if tx.send("route_change".into()).await.is_err() {
                        return;
                    }
                }
            }

            let _ = child.wait().await;
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    });
}

/// Detects macOS sleep/wake cycles even when running headless without `Tacet.app`
/// by comparing wall-clock jump against monotonic timer interval.
pub fn spawn_sleep_wake_monitor(tx: mpsc::Sender<String>) {
    tokio::spawn(async move {
        let tick = Duration::from_secs(2);
        let mut last_wall = SystemTime::now();
        let mut last_mono = Instant::now();

        loop {
            tokio::time::sleep(tick).await;
            let now_wall = SystemTime::now();
            let now_mono = Instant::now();

            let wall_delta = now_wall.duration_since(last_wall).unwrap_or(Duration::ZERO);
            let mono_delta = now_mono.duration_since(last_mono);

            if (wall_delta > Duration::from_secs(8) || mono_delta > Duration::from_secs(8))
                && tx.send("sleep_wake".into()).await.is_err()
            {
                return;
            }

            last_wall = now_wall;
            last_mono = now_mono;
        }
    });
}
