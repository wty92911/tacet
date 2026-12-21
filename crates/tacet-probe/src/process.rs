use std::collections::HashSet;
use tacet_core::config::AppAction;
use tacet_core::model::AppConnectionReport;
use tokio::process::Command;
use tracing::{info, warn};

/// Applies per-app containment policies (`freeze` via `SIGSTOP`/`SIGCONT`, `quit` via `SIGTERM`,
/// or `notify`-only) while tracking frozen PIDs so they are always resumed on recovery or exit.
#[derive(Debug, Default)]
pub struct ProcessGuard {
    frozen_pids: HashSet<u32>,
}

impl ProcessGuard {
    pub fn frozen_pids(&self) -> &HashSet<u32> {
        &self.frozen_pids
    }

    pub async fn enforce_block(&mut self, reports: &[AppConnectionReport]) -> Vec<String> {
        let mut affected = Vec::new();
        for app in reports {
            if app.pids.is_empty() {
                continue;
            }
            match app.configured_action {
                AppAction::Freeze => {
                    for &pid in &app.pids {
                        if self.frozen_pids.contains(&pid) {
                            continue;
                        }
                        if send_signal(pid, "-STOP").await {
                            self.frozen_pids.insert(pid);
                            if !affected.contains(&app.app_name) {
                                affected.push(app.app_name.clone());
                            }
                        }
                    }
                }
                AppAction::Quit => {
                    for &pid in &app.pids {
                        if send_signal(pid, "-TERM").await && !affected.contains(&app.app_name) {
                            affected.push(app.app_name.clone());
                        }
                    }
                }
                AppAction::Notify | AppAction::Ignore => {}
            }
        }
        affected
    }

    pub async fn resume_all(&mut self) -> usize {
        let pids: Vec<u32> = self.frozen_pids.drain().collect();
        let mut resumed = 0;
        for pid in pids {
            if send_signal(pid, "-CONT").await {
                resumed += 1;
            }
        }
        if resumed > 0 {
            info!(resumed, "resumed previously frozen protected processes");
        }
        resumed
    }
}

async fn send_signal(pid: u32, signal: &str) -> bool {
    match Command::new("/bin/kill")
        .args([signal, &pid.to_string()])
        .output()
        .await
    {
        Ok(out) => out.status.success(),
        Err(e) => {
            warn!(pid, signal, "failed to signal process: {e}");
            false
        }
    }
}
