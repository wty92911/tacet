use crate::paths::TacetPaths;
use chrono::Utc;
use std::os::unix::fs::PermissionsExt;
use std::sync::Arc;
use std::time::Duration;
use tacet_core::engine::PolicyEngine;
use tacet_core::ipc::{IpcRequest, IpcResponse};
use tacet_core::model::{
    DaemonStatusSnapshot, EventKind, EventSeverity, GuardStatus, NotificationPayload,
    NotificationRecord,
};
use tacet_probe::egress::EgressProber;
use tacet_probe::events::{spawn_route_monitor, spawn_sleep_wake_monitor};
use tacet_probe::notify::send_macos_notification;
use tacet_probe::process::ProcessGuard;
use tacet_probe::system::{inspect_apps, query_anthropic_routes, query_system_proxy};
use tacet_proxy::gate::{GateController, UpstreamTarget};
use tacet_proxy::server::bind_and_serve;
use tacet_store::Store;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::{Mutex, mpsc};
use tracing::{error, info, warn};

struct DaemonState {
    paths: TacetPaths,
    engine: Mutex<PolicyEngine>,
    store: Store,
    prober: EgressProber,
    gate: Arc<GateController>,
    process_guard: Mutex<ProcessGuard>,
    probe_mutex: Mutex<()>,
    latest_notification: Mutex<Option<NotificationRecord>>,
    last_recorded_egress: Mutex<Option<tacet_core::model::EgressSnapshot>>,
    proxy_listen_addr: String,
    proxy_port: u16,
}

impl DaemonState {
    async fn publish_notification(&self, payload: NotificationPayload) {
        {
            let mut latest = self.latest_notification.lock().await;
            let next_seq = latest.as_ref().map_or(1, |r| r.seq + 1);
            *latest = Some(NotificationRecord {
                seq: next_seq,
                payload: payload.clone(),
            });
        }
        // Only fall back to osascript when explicitly opted in for headless CLI mode;
        // otherwise `Tacet.app` delivers notifications natively via UNUserNotificationCenter
        // so macOS shows Tacet's own icon and clicking opens Tacet (never Script Editor).
        if std::env::var("TACET_HEADLESS_OSASCRIPT").as_deref() == Ok("1") {
            send_macos_notification(&payload).await;
        }
    }
    async fn resolve_upstream(&self, explicit: Option<&str>) -> UpstreamTarget {
        if let Some(url) = explicit.filter(|s| !s.trim().is_empty())
            && !tacet_probe::system::is_same_local_listener(url, &self.proxy_listen_addr)
            && let Some(target) = UpstreamTarget::parse_url(url)
        {
            return target;
        }
        let sys = query_system_proxy().await;
        if let Some(url) = sys.preferred_proxy_url_excluding(Some(&self.proxy_listen_addr))
            && let Some(target) = UpstreamTarget::parse_url(&url)
        {
            return target;
        }
        UpstreamTarget::Direct
    }

    async fn sync_gate(&self) {
        let (status, reason, last_check, cfg) = {
            let eng = self.engine.lock().await;
            (
                eng.status(),
                eng.block_reason().cloned(),
                eng.last_check_at(),
                eng.config().clone(),
            )
        };
        let upstream = self
            .resolve_upstream(cfg.proxy.upstream_proxy.as_deref())
            .await;
        self.gate
            .update_state(status, reason, last_check, cfg, upstream);
    }

    async fn status_snapshot(&self) -> DaemonStatusSnapshot {
        let eng = self.engine.lock().await;
        let reason = eng.block_reason().cloned();
        let reason_text = reason.as_ref().map(|r| r.summary_zh());
        let latest_notification = self.latest_notification.lock().await.clone();
        DaemonStatusSnapshot {
            status: eng.status(),
            block_reason: reason,
            block_reason_text: reason_text,
            current_egress: eng.current_egress().cloned(),
            last_ip_change_at: eng.last_ip_change_at(),
            last_check_at: eng.last_check_at(),
            active_tunnels: self.gate.active_tunnels(),
            blocked_requests_total: self.gate.blocked_requests_total(),
            pf_anchor_active: false,
            proxy_listen_addr: self.proxy_listen_addr.clone(),
            locked_ip: eng.config().locked_ip,
            awaiting_manual_recovery: eng.awaiting_manual_recovery(),
            protection_enabled: eng.config().protection_enabled,
            latest_notification,
        }
    }

    async fn inspect_current_apps(&self) -> Vec<tacet_core::model::AppConnectionReport> {
        let rules = {
            let eng = self.engine.lock().await;
            eng.config().apps.clone()
        };
        let (sys, route) = tokio::join!(query_system_proxy(), query_anthropic_routes());
        let frozen = {
            let pg = self.process_guard.lock().await;
            pg.frozen_pids().clone()
        };
        inspect_apps(
            &rules,
            self.proxy_port,
            sys.primary_port,
            route.is_ipv4_tun(),
            &frozen,
        )
        .await
    }

    /// Immediately puts Tacet into Fail-Closed `Checking`, revokes live tunnels,
    /// then performs a fresh end-to-end Claude egress verification.
    async fn trigger_recheck(&self, trigger: &str) {
        let outcome = {
            let mut eng = self.engine.lock().await;
            eng.begin_recheck(trigger, Utc::now())
        };
        self.sync_gate().await;

        if outcome.should_revoke_tunnels {
            let cut = self.gate.revoke_active_tunnels();
            if cut > 0 {
                let _ = self.store.record_event(
                    Utc::now(),
                    EventKind::TunnelsRevoked,
                    EventSeverity::Warning,
                    "已主动切断活跃受保护隧道",
                    &format!("触发源：{trigger}，切断连接数：{cut}"),
                    &[],
                );
            }
        }
        for ev in &outcome.events {
            // Skip routine recheck-trigger noise in user-facing timeline; only persist real transitions.
            if ev.kind == EventKind::RecheckTriggered {
                continue;
            }
            let _ = self.store.record_event(
                Utc::now(),
                ev.kind,
                ev.severity,
                &ev.title,
                &ev.detail,
                &[],
            );
        }

        self.run_probe(false).await;
    }

    /// Executes an end-to-end Claude egress probe, evaluates policy, updates the Guard Proxy gate,
    /// cuts live tunnels / freezes apps if blocked, persists history, and sends notifications.
    async fn run_probe(&self, fast: bool) {
        let _probe_guard = self.probe_mutex.lock().await;
        let (enabled, explicit_proxy) = {
            let eng = self.engine.lock().await;
            (
                eng.config().protection_enabled,
                eng.config().proxy.upstream_proxy.clone(),
            )
        };
        if !enabled {
            self.sync_gate().await;
            return;
        }

        let probe_res = if fast {
            self.prober
                .probe_fast(explicit_proxy.as_deref(), Some(&self.proxy_listen_addr))
                .await
        } else {
            self.prober
                .probe(explicit_proxy.as_deref(), Some(&self.proxy_listen_addr))
                .await
        };

        if let Ok(ref snap) = probe_res {
            let should_record = {
                let mut prev = self.last_recorded_egress.lock().await;
                let changed = match prev.as_ref() {
                    None => true,
                    Some(last) => {
                        last.exit_ip != snap.exit_ip
                            || last.country != snap.country
                            || last.asn != snap.asn
                            || last.transport != snap.transport
                            || snap
                                .checked_at
                                .signed_duration_since(last.checked_at)
                                .num_seconds()
                                >= 600
                    }
                };
                if changed {
                    *prev = Some(snap.clone());
                }
                changed
            };
            if should_record {
                let _ = self.store.record_egress(snap);
            }
        }

        let outcome = {
            let mut eng = self.engine.lock().await;
            eng.evaluate_probe(probe_res.map_err(|e| e.to_string()), Utc::now())
        };

        self.sync_gate().await;

        let mut affected_apps = Vec::new();
        if outcome.should_revoke_tunnels {
            let cut = self.gate.revoke_active_tunnels();
            if cut > 0 {
                warn!(
                    cut,
                    "revoked active guarded tunnels due to egress violation"
                );
            }
            let app_reports = self.inspect_current_apps().await;
            let mut pg = self.process_guard.lock().await;
            affected_apps = pg.enforce_block(&app_reports).await;
            if !affected_apps.is_empty() {
                let _ = self.store.record_event(
                    Utc::now(),
                    EventKind::AppFrozen,
                    EventSeverity::Critical,
                    "已对受保护应用执行隔离策略",
                    &format!("受影响应用：{}", affected_apps.join("、")),
                    &affected_apps,
                );
            }
        } else if outcome.status.is_passing() {
            let mut pg = self.process_guard.lock().await;
            let resumed = pg.resume_all().await;
            if resumed > 0 {
                let _ = self.store.record_event(
                    Utc::now(),
                    EventKind::AppResumed,
                    EventSeverity::Info,
                    "已恢复挂起的受保护应用",
                    &format!("恢复进程数：{resumed}"),
                    &[],
                );
            }
        }

        for ev in &outcome.events {
            let _ = self.store.record_event(
                Utc::now(),
                ev.kind,
                ev.severity,
                &ev.title,
                &ev.detail,
                &affected_apps,
            );
        }

        if let Some(notif) = outcome.notification {
            self.publish_notification(notif).await;
        }
    }
}

pub async fn run_daemon(paths: TacetPaths) -> Result<(), String> {
    let config = paths.load_or_create_config()?;
    let store = Store::open(&paths.db_file)
        .map_err(|e| format!("failed to open {}: {e}", paths.db_file.display()))?;
    let _ = store.prune_older_than_days(30);

    let initial_upstream = {
        if let Some(ref u) = config.proxy.upstream_proxy
            && !tacet_probe::system::is_same_local_listener(u, &config.proxy.listen_addr)
            && let Some(t) = UpstreamTarget::parse_url(u)
        {
            t
        } else {
            let sys = query_system_proxy().await;
            sys.preferred_proxy_url_excluding(Some(&config.proxy.listen_addr))
                .and_then(|u| UpstreamTarget::parse_url(&u))
                .unwrap_or(UpstreamTarget::Direct)
        }
    };

    let gate = Arc::new(GateController::new(config.clone(), initial_upstream));
    let listen_addr_cfg = config.proxy.listen_addr.clone();
    let bound_addr = bind_and_serve(&listen_addr_cfg, Arc::clone(&gate))
        .await
        .map_err(|e| format!("failed to bind Guard Proxy at {listen_addr_cfg}: {e}"))?;

    let state = Arc::new(DaemonState {
        paths: paths.clone(),
        engine: Mutex::new(PolicyEngine::new(config)),
        store,
        prober: EgressProber::new(),
        gate: Arc::clone(&gate),
        process_guard: Mutex::new(ProcessGuard::default()),
        probe_mutex: Mutex::new(()),
        latest_notification: Mutex::new(None),
        last_recorded_egress: Mutex::new(None),
        proxy_listen_addr: bound_addr.to_string(),
        proxy_port: bound_addr.port(),
    });

    // Wire application-layer zero-trust PreConnectVerifier into Guard Proxy!
    let verifier_state = Arc::clone(&state);
    gate.set_verifier(Arc::new(move || {
        let s = Arc::clone(&verifier_state);
        Box::pin(async move {
            s.run_probe(true).await;
        })
    }));

    // Write PID file and bind local Unix Socket IPC (`0600`).
    let _ = std::fs::write(&paths.pid_file, std::process::id().to_string());
    if paths.socket_file.exists() {
        let _ = std::fs::remove_file(&paths.socket_file);
    }
    let ipc_listener = UnixListener::bind(&paths.socket_file).map_err(|e| {
        format!(
            "failed to bind IPC socket {}: {e}",
            paths.socket_file.display()
        )
    })?;
    let _ = std::fs::set_permissions(&paths.socket_file, std::fs::Permissions::from_mode(0o600));

    info!(
        proxy = %bound_addr,
        socket = %paths.socket_file.display(),
        "Tacet daemon started (fail-closed)"
    );

    // Spawn IPC accept loop.
    let ipc_state = Arc::clone(&state);
    tokio::spawn(async move {
        loop {
            match ipc_listener.accept().await {
                Ok((stream, _)) => {
                    let st = Arc::clone(&ipc_state);
                    tokio::spawn(async move {
                        handle_ipc_client(stream, st).await;
                    });
                }
                Err(e) => {
                    error!("IPC accept error: {e}");
                    tokio::time::sleep(Duration::from_millis(200)).await;
                }
            }
        }
    });

    // Spawn event-driven monitors: macOS kernel routing changes & sleep/wake jumps.
    let (event_tx, mut event_rx) = mpsc::channel::<String>(32);
    spawn_route_monitor(event_tx.clone());
    spawn_sleep_wake_monitor(event_tx);

    // Perform initial full egress verification immediately.
    state.run_probe(false).await;

    let mut fast_ticks_since_full: u32 = 0;

    loop {
        let (interval_secs, use_fast) = {
            let eng = state.engine.lock().await;
            let cfg = eng.config();
            let status = eng.status();
            let active = state.gate.active_tunnels() > 0;
            if status == GuardStatus::Disabled {
                (cfg.poll_interval_secs, false)
            } else if status == GuardStatus::Blocked || status == GuardStatus::Checking {
                (cfg.fast_retry_secs, false)
            } else if active {
                fast_ticks_since_full = fast_ticks_since_full.wrapping_add(1);
                let do_full = fast_ticks_since_full.is_multiple_of(10);
                (cfg.active_probe_interval_secs, !do_full)
            } else {
                fast_ticks_since_full = 0;
                (cfg.poll_interval_secs, false)
            }
        };

        tokio::select! {
            _ = tokio::signal::ctrl_c() => {
                info!("received shutdown signal, resuming any frozen processes and exiting");
                break;
            }
            Some(trigger) = event_rx.recv() => {
                info!(trigger = %trigger, "network/power event received -> fail-closed recheck");
                state.trigger_recheck(&trigger).await;
            }
            _ = tokio::time::sleep(Duration::from_secs(interval_secs)) => {
                state.run_probe(use_fast).await;
            }
        }
    }

    // Cleanup: always resume frozen apps so user is never left with hung Claude sessions.
    {
        let mut pg = state.process_guard.lock().await;
        pg.resume_all().await;
    }
    let _ = std::fs::remove_file(&paths.socket_file);
    let _ = std::fs::remove_file(&paths.pid_file);
    Ok(())
}

async fn handle_ipc_client(stream: UnixStream, state: Arc<DaemonState>) {
    let (read_half, mut write_half) = stream.into_split();
    let mut reader = BufReader::new(read_half);
    let mut line = String::new();
    let Ok(n) = reader.read_line(&mut line).await else {
        return;
    };
    if n == 0 {
        return;
    }

    let response = match serde_json::from_str::<IpcRequest>(&line) {
        Ok(req) => dispatch_ipc(req, &state).await,
        Err(e) => IpcResponse::Error {
            message: format!("invalid request JSON: {e}"),
        },
    };

    if let Ok(mut out) = serde_json::to_string(&response) {
        out.push('\n');
        let _ = write_half.write_all(out.as_bytes()).await;
    }
}

async fn dispatch_ipc(req: IpcRequest, state: &DaemonState) -> IpcResponse {
    match req {
        IpcRequest::Ping => IpcResponse::Pong {
            version: env!("CARGO_PKG_VERSION").into(),
        },
        IpcRequest::GetStatus => IpcResponse::Status(Box::new(state.status_snapshot().await)),
        IpcRequest::GetPolicy => {
            let eng = state.engine.lock().await;
            IpcResponse::Policy(Box::new(eng.config().clone()))
        }
        IpcRequest::UpdatePolicy { config } => {
            let cfg = *config;
            let res = {
                let mut eng = state.engine.lock().await;
                eng.update_config(cfg.clone())
            };
            match res {
                Ok(()) => {
                    if let Err(e) = state.paths.save_config(&cfg) {
                        return IpcResponse::Error { message: e };
                    }
                    state.sync_gate().await;
                    state.run_probe(false).await;
                    IpcResponse::Status(Box::new(state.status_snapshot().await))
                }
                Err(e) => IpcResponse::Error {
                    message: e.to_string(),
                },
            }
        }
        IpcRequest::TriggerRecheck { trigger } => {
            if trigger == "claude_hook" || trigger == "pre_launch" {
                // Synchronous pre-request verification without cutting healthy concurrent streams;
                // if egress fails or drifts, `run_probe` immediately transitions to Blocked and revokes all tunnels.
                state.run_probe(true).await;
            } else {
                state.trigger_recheck(&trigger).await;
            }
            IpcResponse::Status(Box::new(state.status_snapshot().await))
        }
        IpcRequest::SetProtection { enabled } => {
            let (outcome, cfg) = {
                let mut eng = state.engine.lock().await;
                let o = eng.set_enabled(enabled);
                (o, eng.config().clone())
            };
            let _ = state.paths.save_config(&cfg);
            state.sync_gate().await;
            for ev in &outcome.events {
                let _ = state.store.record_event(
                    Utc::now(),
                    ev.kind,
                    ev.severity,
                    &ev.title,
                    &ev.detail,
                    &[],
                );
            }
            if enabled {
                state.run_probe(false).await;
            } else {
                let mut pg = state.process_guard.lock().await;
                pg.resume_all().await;
            }
            IpcResponse::Status(Box::new(state.status_snapshot().await))
        }
        IpcRequest::LockCurrentIp => {
            let res = {
                let mut eng = state.engine.lock().await;
                let r = eng.lock_current_ip();
                let cfg = eng.config().clone();
                (r, cfg)
            };
            match res {
                (Ok(ip), cfg) => {
                    let _ = state.paths.save_config(&cfg);
                    state.sync_gate().await;
                    let _ = state.store.record_event(
                        Utc::now(),
                        EventKind::IpLocked,
                        EventSeverity::Info,
                        "已锁定出口 IP",
                        &format!("锁定出口 IP：{ip}"),
                        &[],
                    );
                    IpcResponse::Ok {
                        message: format!("Locked egress IP to {ip}"),
                    }
                }
                (Err(e), _) => IpcResponse::Error {
                    message: e.to_string(),
                },
            }
        }
        IpcRequest::LockIp { ip } => {
            let cfg = {
                let mut eng = state.engine.lock().await;
                eng.lock_ip(ip);
                eng.config().clone()
            };
            let _ = state.paths.save_config(&cfg);
            state.sync_gate().await;
            state.run_probe(false).await;
            IpcResponse::Ok {
                message: format!("Locked egress IP to {ip}"),
            }
        }
        IpcRequest::UnlockIp => {
            let cfg = {
                let mut eng = state.engine.lock().await;
                eng.unlock_ip();
                eng.config().clone()
            };
            let _ = state.paths.save_config(&cfg);
            state.sync_gate().await;
            let _ = state.store.record_event(
                Utc::now(),
                EventKind::IpUnlocked,
                EventSeverity::Info,
                "已解除出口 IP 锁定",
                "恢复按国家/CIDR 策略校验",
                &[],
            );
            state.run_probe(false).await;
            IpcResponse::Ok {
                message: "Unlocked egress IP".into(),
            }
        }
        IpcRequest::ManualRecover => {
            let outcome = {
                let mut eng = state.engine.lock().await;
                eng.manual_recover(Utc::now())
            };
            state.sync_gate().await;
            if outcome.status.is_passing() {
                let mut pg = state.process_guard.lock().await;
                pg.resume_all().await;
            }
            if let Some(notif) = outcome.notification {
                state.publish_notification(notif).await;
            }
            IpcResponse::Status(Box::new(state.status_snapshot().await))
        }
        IpcRequest::GetHistory { limit } => match state.store.recent_egress(limit) {
            Ok(h) => IpcResponse::History(h),
            Err(e) => IpcResponse::Error {
                message: e.to_string(),
            },
        },
        IpcRequest::GetEvents { limit } => match state.store.recent_events(limit) {
            Ok(ev) => IpcResponse::Events(ev),
            Err(e) => IpcResponse::Error {
                message: e.to_string(),
            },
        },
        IpcRequest::GetApps => IpcResponse::Apps(state.inspect_current_apps().await),
    }
}
