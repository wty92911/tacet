use std::process::Stdio;
use tacet_core::config::PolicyConfig;
use tacet_core::pf::{DEFAULT_PF_ANCHOR, PfMode, PfRenderInput, render_anchor_rules};
use tacet_probe::system::{query_anthropic_routes, resolve_protected_nets};
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

pub async fn build_render_input(cfg: &PolicyConfig, mode: PfMode) -> PfRenderInput {
    let domains = cfg.protected_domains();
    let (v4, v6) = resolve_protected_nets(&domains).await;
    let route = query_anthropic_routes().await;
    let tuns = route
        .tun_interface()
        .map(|t| vec![t.to_string()])
        .unwrap_or_default();

    PfRenderInput {
        anchor_name: DEFAULT_PF_ANCHOR.into(),
        mode,
        protected_v4: v4,
        protected_v6: v6,
        tunnel_interfaces: tuns,
        allow_ipv6_via_tunnel: false,
    }
}

pub async fn render_rules_for_config(cfg: &PolicyConfig, mode: PfMode) -> String {
    let input = build_render_input(cfg, mode).await;
    render_anchor_rules(&input)
}

/// Applies rules strictly to the isolated anchor `com.tacet.guard` via `pfctl`.
/// Never touches `/etc/pf.conf`. Requires root (`sudo tacet pf enable`).
pub async fn apply_anchor(cfg: &PolicyConfig, mode: PfMode) -> Result<String, String> {
    if mode == PfMode::Disabled {
        return flush_anchor().await;
    }

    let rules = render_rules_for_config(cfg, mode).await;

    // Ensure PF is enabled (ignore error if already enabled).
    let _ = Command::new("/sbin/pfctl")
        .arg("-e")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await;

    let mut child = Command::new("/sbin/pfctl")
        .args(["-a", DEFAULT_PF_ANCHOR, "-f", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("failed to spawn pfctl: {e}"))?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(rules.as_bytes())
            .await
            .map_err(|e| format!("failed to write pf rules: {e}"))?;
    }

    let out = child
        .wait_with_output()
        .await
        .map_err(|e| format!("pfctl wait failed: {e}"))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(format!(
            "pfctl failed (run with sudo for kernel PF anchor): {}",
            stderr.trim()
        ));
    }

    if mode == PfMode::BlockAllProtected {
        // Kill existing kernel states to Anthropic CIDRs immediately.
        let (v4, _) = resolve_protected_nets(&cfg.protected_domains()).await;
        for net in v4 {
            let _ = Command::new("/sbin/pfctl")
                .args(["-k", &net.to_string()])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .await;
        }
    }

    Ok(rules)
}

pub async fn flush_anchor() -> Result<String, String> {
    let out = Command::new("/sbin/pfctl")
        .args(["-a", DEFAULT_PF_ANCHOR, "-F", "all"])
        .output()
        .await
        .map_err(|e| format!("failed to execute pfctl: {e}"))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(format!(
            "pfctl flush failed (try with sudo): {}",
            stderr.trim()
        ));
    }
    Ok(format!("Flushed PF anchor {DEFAULT_PF_ANCHOR}"))
}

pub async fn anchor_status() -> Result<String, String> {
    let out = Command::new("/sbin/pfctl")
        .args(["-a", DEFAULT_PF_ANCHOR, "-sr"])
        .output()
        .await
        .map_err(|e| format!("failed to execute pfctl: {e}"))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(format!(
            "unable to query PF anchor (requires sudo): {}",
            stderr.trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}
