use chrono::{DateTime, Utc};
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, RwLock};
use tacet_core::config::{NonProtectedAction, PolicyConfig};
use tacet_core::model::{BlockReason, GuardStatus};
use tokio::sync::{Mutex, watch};

/// Async callback invoked by Guard Proxy BEFORE dialing a protected destination whenever
/// the last verified egress snapshot exceeds `proxy.verify_freshness_secs` (or is `0`).
/// Implementations MUST update the `GateController` state (and revoke active tunnels on block).
pub type PreConnectVerifier =
    Arc<dyn Fn() -> Pin<Box<dyn Future<Output = ()> + Send>> + Send + Sync>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpstreamTarget {
    /// Forward directly via OS routing table (ideal for Pure TUN mode).
    Direct,
    /// Chain through an upstream HTTP CONNECT proxy (e.g., `127.0.0.1:7890`).
    HttpProxy { host: String, port: u16 },
    /// Chain through an upstream SOCKS5 proxy (e.g., `127.0.0.1:7890`).
    Socks5Proxy { host: String, port: u16 },
}

impl UpstreamTarget {
    pub fn parse_url(url: &str) -> Option<Self> {
        let trimmed = url.trim();
        if let Some(rest) = trimmed
            .strip_prefix("http://")
            .or_else(|| trimmed.strip_prefix("https://"))
        {
            let host_port = rest.split('/').next()?;
            let (host, port) = split_host_port(host_port, 8080)?;
            return Some(Self::HttpProxy { host, port });
        }
        if let Some(rest) = trimmed
            .strip_prefix("socks5h://")
            .or_else(|| trimmed.strip_prefix("socks5://"))
        {
            let host_port = rest.split('/').next()?;
            let (host, port) = split_host_port(host_port, 1080)?;
            return Some(Self::Socks5Proxy { host, port });
        }
        None
    }
}

fn split_host_port(input: &str, default_port: u16) -> Option<(String, u16)> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(rest) = trimmed.strip_prefix('[') {
        let (host, after) = rest.split_once(']')?;
        let port = after
            .strip_prefix(':')
            .and_then(|p| p.parse().ok())
            .unwrap_or(default_port);
        return Some((host.to_string(), port));
    }
    if let Some((host, port_str)) = trimmed.rsplit_once(':')
        && let Ok(port) = port_str.parse::<u16>()
    {
        return Some((host.to_string(), port));
    }
    Some((trimmed.to_string(), default_port))
}

#[derive(Debug, Clone)]
pub struct GateSnapshot {
    pub status: GuardStatus,
    pub block_reason: Option<BlockReason>,
    pub last_verified_at: Option<DateTime<Utc>>,
    pub policy: PolicyConfig,
    pub upstream: UpstreamTarget,
}

/// Thread-safe, application-layer zero-trust gate shared between the daemon and Guard Proxy.
pub struct GateController {
    snapshot: RwLock<GateSnapshot>,
    revoke_tx: watch::Sender<u64>,
    active_tunnels: AtomicUsize,
    blocked_requests: AtomicU64,
    verifier: RwLock<Option<PreConnectVerifier>>,
    /// Coalesces concurrent pre-connect verifications so bursts share one live probe.
    verify_lock: Mutex<()>,
}

impl GateController {
    pub fn new(policy: PolicyConfig, upstream: UpstreamTarget) -> Self {
        let initial_status = if policy.protection_enabled {
            GuardStatus::Checking
        } else {
            GuardStatus::Disabled
        };
        let initial_reason = if policy.protection_enabled {
            Some(BlockReason::CheckingInProgress {
                trigger: "startup".into(),
            })
        } else {
            None
        };
        let (revoke_tx, _) = watch::channel(0u64);
        Self {
            snapshot: RwLock::new(GateSnapshot {
                status: initial_status,
                block_reason: initial_reason,
                last_verified_at: None,
                policy,
                upstream,
            }),
            revoke_tx,
            active_tunnels: AtomicUsize::new(0),
            blocked_requests: AtomicU64::new(0),
            verifier: RwLock::new(None),
            verify_lock: Mutex::new(()),
        }
    }

    pub fn set_verifier(&self, verifier: PreConnectVerifier) {
        if let Ok(mut guard) = self.verifier.write() {
            *guard = Some(verifier);
        }
    }

    pub fn update_state(
        &self,
        status: GuardStatus,
        block_reason: Option<BlockReason>,
        last_verified_at: Option<DateTime<Utc>>,
        policy: PolicyConfig,
        upstream: UpstreamTarget,
    ) {
        if let Ok(mut guard) = self.snapshot.write() {
            guard.status = status;
            guard.block_reason = block_reason;
            guard.last_verified_at = last_verified_at;
            guard.policy = policy;
            guard.upstream = upstream;
        }
    }

    /// Immediately severs all currently open guarded TCP tunnels by advancing the revocation epoch.
    pub fn revoke_active_tunnels(&self) -> usize {
        let before = self.active_tunnels();
        let next = self.revoke_tx.borrow().wrapping_add(1);
        let _ = self.revoke_tx.send(next);
        before
    }

    pub fn subscribe_revocations(&self) -> watch::Receiver<u64> {
        self.revoke_tx.subscribe()
    }

    pub fn active_tunnels(&self) -> usize {
        self.active_tunnels.load(Ordering::Relaxed)
    }

    pub fn blocked_requests_total(&self) -> u64 {
        self.blocked_requests.load(Ordering::Relaxed)
    }

    pub(crate) fn record_blocked_request(&self) {
        self.blocked_requests.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn register_tunnel(&self) -> TunnelGuard<'_> {
        self.active_tunnels.fetch_add(1, Ordering::Relaxed);
        TunnelGuard { gate: self }
    }

    /// Application-layer zero-trust pre-connect authorization:
    /// For protected hosts, if the last verified egress snapshot is older than
    /// `proxy.verify_freshness_secs` (or `0` for strict 0-cache per-connection check),
    /// triggers a coalesced synchronous end-to-end verification BEFORE dialing upstream.
    pub async fn authorize_async(&self, host: &str) -> Result<(bool, UpstreamTarget), String> {
        let needs_live_verify = {
            let snap = match self.snapshot.read() {
                Ok(g) => g.clone(),
                Err(_) => return Err("gate state lock poisoned (fail-closed)".into()),
            };
            let is_protected = snap.policy.is_protected_host(host);
            if !is_protected {
                return match snap.policy.proxy.non_protected_action {
                    NonProtectedAction::Passthrough => Ok((false, snap.upstream)),
                    NonProtectedAction::Block => {
                        self.record_blocked_request();
                        Err("non-protected host blocked by policy".into())
                    }
                };
            }
            if snap.status == GuardStatus::Disabled {
                return Ok((true, snap.upstream));
            }
            let freshness = snap.policy.proxy.verify_freshness_secs;
            if freshness == 0 {
                true
            } else {
                match snap.last_verified_at {
                    None => true,
                    Some(ts) => {
                        let age = Utc::now().signed_duration_since(ts).num_seconds().max(0) as u64;
                        age >= freshness
                    }
                }
            }
        };

        if needs_live_verify {
            let verifier_opt = self.verifier.read().ok().and_then(|g| g.clone());
            if let Some(verifier) = verifier_opt {
                let _singleflight = self.verify_lock.lock().await;
                // Re-check freshness after acquiring lock (another concurrent request may have just verified).
                let still_needed = self
                    .snapshot
                    .read()
                    .map(|s| {
                        let freshness = s.policy.proxy.verify_freshness_secs;
                        if freshness == 0 {
                            true
                        } else {
                            s.last_verified_at.is_none_or(|ts| {
                                Utc::now().signed_duration_since(ts).num_seconds().max(0) as u64
                                    >= freshness
                            })
                        }
                    })
                    .unwrap_or(true);

                if still_needed {
                    verifier().await;
                }
            }
        }

        self.authorize(host, Utc::now())
    }

    /// Synchronous gate decision against the current verified snapshot.
    pub fn authorize(
        &self,
        host: &str,
        now: DateTime<Utc>,
    ) -> Result<(bool, UpstreamTarget), String> {
        let snap = match self.snapshot.read() {
            Ok(g) => g.clone(),
            Err(_) => return Err("gate state lock poisoned (fail-closed)".into()),
        };

        let is_protected = snap.policy.is_protected_host(host);
        if !is_protected {
            return match snap.policy.proxy.non_protected_action {
                NonProtectedAction::Passthrough => Ok((false, snap.upstream)),
                NonProtectedAction::Block => {
                    self.record_blocked_request();
                    Err("non-protected host blocked by policy".into())
                }
            };
        }

        if snap.status == GuardStatus::Disabled {
            return Ok((true, snap.upstream));
        }

        if !snap.status.is_passing() {
            self.record_blocked_request();
            let reason = snap
                .block_reason
                .map(|r| r.summary_zh())
                .unwrap_or_else(|| "fail-closed: egress not verified".into());
            return Err(reason);
        }

        match snap.last_verified_at {
            Some(ts) => {
                let age = now.signed_duration_since(ts).num_seconds().max(0) as u64;
                if age > snap.policy.proxy.max_stale_secs {
                    self.record_blocked_request();
                    return Err(format!(
                        "egress verification stale ({age}s > {}s)",
                        snap.policy.proxy.max_stale_secs
                    ));
                }
            }
            None => {
                self.record_blocked_request();
                return Err("fail-closed: no verified egress snapshot yet".into());
            }
        }

        Ok((true, snap.upstream))
    }
}

pub(crate) struct TunnelGuard<'a> {
    gate: &'a GateController,
}

impl Drop for TunnelGuard<'_> {
    fn drop(&mut self) {
        self.gate.active_tunnels.fetch_sub(1, Ordering::Relaxed);
    }
}
