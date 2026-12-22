use crate::CoreError;
use crate::config::{Ipv6Policy, PolicyConfig};
use crate::model::{
    BlockReason, EgressSnapshot, EventKind, EventSeverity, GuardStatus, NotificationPayload,
    NotificationPriority,
};
use chrono::{DateTime, Duration, Utc};
use std::collections::HashMap;
use std::net::IpAddr;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingEvent {
    pub kind: EventKind,
    pub severity: EventSeverity,
    pub title: String,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvaluationOutcome {
    pub status: GuardStatus,
    pub block_reason: Option<BlockReason>,
    pub should_revoke_tunnels: bool,
    pub notification: Option<NotificationPayload>,
    pub events: Vec<PendingEvent>,
}

/// Deduplicates repeated notifications within a sliding window so prolonged outages do not spam.
#[derive(Debug, Default)]
pub struct NotificationDedup {
    last_sent: HashMap<String, DateTime<Utc>>,
}

impl NotificationDedup {
    pub fn should_emit(&mut self, key: &str, now: DateTime<Utc>, window_secs: u64) -> bool {
        if let Some(prev) = self.last_sent.get(key)
            && now.signed_duration_since(*prev) < Duration::seconds(window_secs as i64)
        {
            return false;
        }
        self.last_sent.insert(key.to_string(), now);
        true
    }

    pub fn clear(&mut self) {
        self.last_sent.clear();
    }
}

/// Pure, zero-IO Fail-Closed policy state machine.
#[derive(Debug)]
pub struct PolicyEngine {
    config: PolicyConfig,
    status: GuardStatus,
    block_reason: Option<BlockReason>,
    last_verified: Option<EgressSnapshot>,
    last_observed: Option<EgressSnapshot>,
    last_ip_change_at: Option<DateTime<Utc>>,
    last_check_at: Option<DateTime<Utc>>,
    awaiting_manual_recovery: bool,
    /// Remains true across transient `Checking` rechecks while an active block episode has not yet recovered.
    in_block_episode: bool,
    /// Deduplicates repeated identical `Blocked` events in the SQLite timeline during a prolonged outage.
    last_recorded_block_key: Option<String>,
    dedup: NotificationDedup,
}

impl PolicyEngine {
    pub fn new(config: PolicyConfig) -> Self {
        let initial_status = if config.protection_enabled {
            GuardStatus::Checking
        } else {
            GuardStatus::Disabled
        };
        let initial_reason = if config.protection_enabled {
            Some(BlockReason::CheckingInProgress {
                trigger: "startup".into(),
            })
        } else {
            None
        };
        Self {
            config,
            status: initial_status,
            block_reason: initial_reason,
            last_verified: None,
            last_observed: None,
            last_ip_change_at: None,
            last_check_at: None,
            awaiting_manual_recovery: false,
            in_block_episode: false,
            last_recorded_block_key: None,
            dedup: NotificationDedup::default(),
        }
    }

    pub fn config(&self) -> &PolicyConfig {
        &self.config
    }

    pub fn update_config(&mut self, config: PolicyConfig) -> Result<(), CoreError> {
        config.validate()?;
        let was_enabled = self.config.protection_enabled;
        self.config = config;
        if !self.config.protection_enabled {
            self.status = GuardStatus::Disabled;
            self.block_reason = None;
            self.awaiting_manual_recovery = false;
        } else if !was_enabled {
            self.status = GuardStatus::Checking;
            self.block_reason = Some(BlockReason::CheckingInProgress {
                trigger: "re-enabled".into(),
            });
        }
        Ok(())
    }

    pub fn status(&self) -> GuardStatus {
        self.status
    }

    pub fn block_reason(&self) -> Option<&BlockReason> {
        self.block_reason.as_ref()
    }

    pub fn current_egress(&self) -> Option<&EgressSnapshot> {
        self.last_observed.as_ref()
    }

    pub fn last_verified(&self) -> Option<&EgressSnapshot> {
        self.last_verified.as_ref()
    }

    pub fn last_ip_change_at(&self) -> Option<DateTime<Utc>> {
        self.last_ip_change_at
    }

    pub fn last_check_at(&self) -> Option<DateTime<Utc>> {
        self.last_check_at
    }

    pub fn awaiting_manual_recovery(&self) -> bool {
        self.awaiting_manual_recovery
    }

    /// Fast-path gate decision used by Guard Proxy before opening any protected connection.
    pub fn check_gate(&self, now: DateTime<Utc>) -> Result<(), BlockReason> {
        if self.status == GuardStatus::Disabled {
            return Ok(());
        }
        if !self.status.is_passing() {
            return Err(self
                .block_reason
                .clone()
                .unwrap_or(BlockReason::CheckingInProgress {
                    trigger: "unverified".into(),
                }));
        }
        if let Some(last_check) = self.last_check_at {
            let age = now.signed_duration_since(last_check).num_seconds().max(0) as u64;
            if age > self.config.proxy.max_stale_secs {
                return Err(BlockReason::StaleVerification { age_secs: age });
            }
        } else {
            return Err(BlockReason::CheckingInProgress {
                trigger: "no_probe_yet".into(),
            });
        }
        Ok(())
    }

    /// Transitions immediately to Fail-Closed `Checking` upon wake, route change, or manual trigger.
    pub fn begin_recheck(&mut self, trigger: &str, now: DateTime<Utc>) -> EvaluationOutcome {
        if !self.config.protection_enabled {
            return EvaluationOutcome {
                status: GuardStatus::Disabled,
                block_reason: None,
                should_revoke_tunnels: false,
                notification: None,
                events: Vec::new(),
            };
        }
        let reason = BlockReason::CheckingInProgress {
            trigger: trigger.to_string(),
        };
        self.status = GuardStatus::Checking;
        self.block_reason = Some(reason.clone());
        let _ = now;
        EvaluationOutcome {
            status: self.status,
            block_reason: Some(reason),
            should_revoke_tunnels: true,
            notification: None,
            events: vec![PendingEvent {
                kind: EventKind::RecheckTriggered,
                severity: EventSeverity::Info,
                title: "触发网络出口重检".into(),
                detail: format!("原因：{trigger}，已临时暂停受保护请求等待确认"),
            }],
        }
    }

    pub fn set_enabled(&mut self, enabled: bool) -> EvaluationOutcome {
        self.config.protection_enabled = enabled;
        self.dedup.clear();
        if enabled {
            let reason = BlockReason::CheckingInProgress {
                trigger: "protection_enabled".into(),
            };
            self.status = GuardStatus::Checking;
            self.block_reason = Some(reason.clone());
            EvaluationOutcome {
                status: self.status,
                block_reason: Some(reason),
                should_revoke_tunnels: false,
                notification: None,
                events: vec![PendingEvent {
                    kind: EventKind::ProtectionToggled,
                    severity: EventSeverity::Info,
                    title: "已开启 Claude 网络保护".into(),
                    detail: "进入初始出口校验（Fail-Closed）".into(),
                }],
            }
        } else {
            self.status = GuardStatus::Disabled;
            self.block_reason = None;
            self.awaiting_manual_recovery = false;
            self.in_block_episode = false;
            self.last_recorded_block_key = None;
            EvaluationOutcome {
                status: self.status,
                block_reason: None,
                should_revoke_tunnels: false,
                notification: None,
                events: vec![PendingEvent {
                    kind: EventKind::ProtectionToggled,
                    severity: EventSeverity::Warning,
                    title: "已关闭 Claude 网络保护".into(),
                    detail: "受保护流量当前放行，PF 阻断规则已清空".into(),
                }],
            }
        }
    }

    pub fn lock_current_ip(&mut self) -> Result<IpAddr, CoreError> {
        let ip = self
            .last_verified
            .as_ref()
            .or(self.last_observed.as_ref())
            .map(|s| s.exit_ip)
            .ok_or(CoreError::NoExitIpToLock)?;
        self.config.locked_ip = Some(ip);
        Ok(ip)
    }

    pub fn lock_ip(&mut self, ip: IpAddr) {
        self.config.locked_ip = Some(ip);
    }

    pub fn unlock_ip(&mut self) {
        self.config.locked_ip = None;
    }

    pub fn manual_recover(&mut self, now: DateTime<Utc>) -> EvaluationOutcome {
        if !self.config.protection_enabled {
            return EvaluationOutcome {
                status: GuardStatus::Disabled,
                block_reason: None,
                should_revoke_tunnels: false,
                notification: None,
                events: Vec::new(),
            };
        }
        if self.awaiting_manual_recovery {
            self.awaiting_manual_recovery = false;
            self.in_block_episode = false;
            self.last_recorded_block_key = None;
            self.status = GuardStatus::Allowed;
            self.block_reason = None;
            let notif = self.maybe_emit(
                NotificationPayload {
                    dedup_key: "recovered".into(),
                    priority: NotificationPriority::Normal,
                    title: "🟢 Claude 网络环境已恢复".into(),
                    body: "出口检查通过，网络保护已手动解除。".into(),
                },
                now,
            );
            return EvaluationOutcome {
                status: self.status,
                block_reason: None,
                should_revoke_tunnels: false,
                notification: notif,
                events: vec![PendingEvent {
                    kind: EventKind::Recovered,
                    severity: EventSeverity::Info,
                    title: "网络保护已手动解除".into(),
                    detail: "出口状态正常，已恢复放行".into(),
                }],
            };
        }
        EvaluationOutcome {
            status: self.status,
            block_reason: self.block_reason.clone(),
            should_revoke_tunnels: false,
            notification: None,
            events: Vec::new(),
        }
    }

    /// Evaluates a fresh probe result against all configured policies.
    pub fn evaluate_probe(
        &mut self,
        probe: Result<EgressSnapshot, String>,
        now: DateTime<Utc>,
    ) -> EvaluationOutcome {
        if !self.config.protection_enabled {
            return EvaluationOutcome {
                status: GuardStatus::Disabled,
                block_reason: None,
                should_revoke_tunnels: false,
                notification: None,
                events: Vec::new(),
            };
        }

        let was_blocked = self.in_block_episode || self.status == GuardStatus::Blocked;

        let snapshot = match probe {
            Ok(s) => s,
            Err(err) => {
                return self.enter_blocked(BlockReason::ProbeFailed { detail: err }, now);
            }
        };

        self.last_check_at = Some(now);
        self.last_observed = Some(snapshot.clone());

        // 1. Direct physical interface check (proxy disconnected / unexpected direct).
        if self.config.require_proxy_or_tun
            && let crate::model::TransportMode::DirectPhysical { iface } = &snapshot.transport
        {
            return self.enter_blocked(
                BlockReason::UnexpectedDirect {
                    interface: iface.clone(),
                },
                now,
            );
        }

        // 2. IPv4 / IPv6 egress consistency check.
        if let Some(v6) = &snapshot.ipv6 {
            let v6_country = v6.country.as_deref().unwrap_or("UNKNOWN");
            let country_mismatch = !v6_country.eq_ignore_ascii_case(&snapshot.country);
            let asn_mismatch = match (&snapshot.asn, &v6.asn) {
                (Some(a4), Some(a6)) => !a4.eq_ignore_ascii_case(a6),
                _ => false,
            };
            if country_mismatch || asn_mismatch {
                match self.config.ipv6_consistency {
                    Ipv6Policy::Strict => {
                        return self.enter_blocked(
                            BlockReason::Ipv6Mismatch {
                                ipv4_country: snapshot.country.clone(),
                                ipv6_country: v6_country.to_string(),
                                ipv6_ip: v6.ip,
                            },
                            now,
                        );
                    }
                    Ipv6Policy::Warn | Ipv6Policy::Ignore => {}
                }
            }
        }

        // 3. Locked IP check.
        if let Some(expected) = self.config.locked_ip
            && snapshot.exit_ip != expected
        {
            return self.enter_blocked(
                BlockReason::LockedIpMismatch {
                    expected,
                    observed: snapshot.exit_ip,
                },
                now,
            );
        }

        // 4. Allowed IP / CIDR / Country policy check.
        let has_explicit_ip_rules =
            !self.config.allowed_ips.is_empty() || !self.config.allowed_cidrs.is_empty();
        let ip_whitelisted = self.config.matches_ip_whitelist(snapshot.exit_ip);
        let country_allowed = self.config.allowed_countries.is_empty()
            || self
                .config
                .allowed_countries
                .iter()
                .any(|c| c.eq_ignore_ascii_case(&snapshot.country));

        let region_compliant = if has_explicit_ip_rules {
            ip_whitelisted
        } else {
            country_allowed
        };
        // Note: if explicit IP/CIDR whitelist is configured, exit IP must match it;
        // otherwise allowed_countries governs.
        if !region_compliant {
            return self.enter_blocked(
                BlockReason::DisallowedRegion {
                    country: snapshot.country.clone(),
                    ip: snapshot.exit_ip,
                },
                now,
            );
        }

        // 5. Compare with previous verified snapshot to detect IP / ISP drift.
        let mut events = Vec::new();
        let mut notification = None;
        let mut next_status = GuardStatus::Allowed;

        if let Some(prev) = self.last_verified.clone()
            && prev.exit_ip != snapshot.exit_ip
        {
            self.last_ip_change_at = Some(now);
            let region_changed = prev.country != snapshot.country || prev.region != snapshot.region;
            let isp_changed = prev.asn != snapshot.asn || prev.isp != snapshot.isp;

            let prev_isp_label = prev
                .isp
                .as_deref()
                .or(prev.asn.as_deref())
                .unwrap_or("未知");
            let new_isp_label = snapshot
                .isp
                .as_deref()
                .or(snapshot.asn.as_deref())
                .unwrap_or("未知");

            if self.config.block_on_ip_change {
                return self.enter_blocked(
                    BlockReason::IpDriftBlocked {
                        previous_ip: prev.exit_ip,
                        new_ip: snapshot.exit_ip,
                    },
                    now,
                );
            }

            if isp_changed && self.config.block_on_isp_change {
                return self.enter_blocked(
                    BlockReason::IspChanged {
                        previous_isp: prev_isp_label.to_string(),
                        new_isp: new_isp_label.to_string(),
                    },
                    now,
                );
            }

            next_status = GuardStatus::AllowedWithRisk;

            let region_line = if region_changed {
                format!("{} → {}", prev.country, snapshot.country)
            } else {
                "未变化".to_string()
            };
            let isp_line = if isp_changed {
                format!("{prev_isp_label} → {new_isp_label}")
            } else {
                "未变化".to_string()
            };

            let (priority, event_kind, severity, title) = if isp_changed {
                (
                    NotificationPriority::High,
                    EventKind::IspChanged,
                    EventSeverity::Warning,
                    "🟡 Claude 网络出口与运营商发生变化",
                )
            } else {
                (
                    NotificationPriority::Normal,
                    EventKind::IpChanged,
                    EventSeverity::Info,
                    "🟡 Claude 网络出口发生变化",
                )
            };

            let body = format!(
                "原 IP：{}\n新 IP：{}\n地区：{region_line}\n运营商：{isp_line}\n当前状态：已放行",
                prev.exit_ip, snapshot.exit_ip
            );
            events.push(PendingEvent {
                kind: event_kind,
                severity,
                title: title.into(),
                detail: format!(
                    "{} -> {} (country={}, isp={new_isp_label})",
                    prev.exit_ip, snapshot.exit_ip, snapshot.country
                ),
            });
            notification = self.maybe_emit(
                NotificationPayload {
                    dedup_key: format!("ip_change:{}:{}", prev.exit_ip, snapshot.exit_ip),
                    priority,
                    title: title.into(),
                    body,
                },
                now,
            );
        }

        // 6. Recovery handling when coming back from Blocked.
        if was_blocked {
            if !self.config.auto_recover {
                self.awaiting_manual_recovery = true;
                self.status = GuardStatus::Blocked;
                self.block_reason = Some(BlockReason::AwaitingManualRecovery);
                self.last_verified = Some(snapshot);
                let notif = self.maybe_emit(
                    NotificationPayload {
                        dedup_key: "awaiting_manual_recovery".into(),
                        priority: NotificationPriority::Normal,
                        title: "🟢 Claude 网络环境已恢复（待手动解除）".into(),
                        body: "出口检查已通过，点击菜单栏或运行 `tacet recover` 解除阻断。".into(),
                    },
                    now,
                );
                return EvaluationOutcome {
                    status: self.status,
                    block_reason: self.block_reason.clone(),
                    should_revoke_tunnels: false,
                    notification: notif,
                    events,
                };
            }

            self.awaiting_manual_recovery = false;
            self.in_block_episode = false;
            self.last_recorded_block_key = None;
            self.status = next_status;
            self.block_reason = None;
            self.last_verified = Some(snapshot);
            events.push(PendingEvent {
                kind: EventKind::Recovered,
                severity: EventSeverity::Info,
                title: "Claude 网络环境已恢复".into(),
                detail: "出口检查通过，网络保护已自动解除".into(),
            });
            let notif = self.maybe_emit(
                NotificationPayload {
                    dedup_key: "recovered".into(),
                    priority: NotificationPriority::Normal,
                    title: "🟢 Claude 网络环境已恢复".into(),
                    body: "出口检查通过，网络保护已解除。".into(),
                },
                now,
            );
            return EvaluationOutcome {
                status: self.status,
                block_reason: None,
                should_revoke_tunnels: false,
                notification: notif.or(notification),
                events,
            };
        }

        self.awaiting_manual_recovery = false;
        self.status = next_status;
        self.block_reason = None;
        self.last_verified = Some(snapshot);

        EvaluationOutcome {
            status: self.status,
            block_reason: None,
            should_revoke_tunnels: false,
            notification,
            events,
        }
    }

    fn enter_blocked(&mut self, reason: BlockReason, now: DateTime<Utc>) -> EvaluationOutcome {
        let affected: Vec<String> = self
            .config
            .apps
            .iter()
            .filter(|a| a.enabled)
            .map(|a| a.name.clone())
            .collect();
        let affected_line = if affected.is_empty() {
            "受保护应用".to_string()
        } else {
            affected.join("、")
        };

        let summary = reason.summary_zh();
        let dedup_key = reason.dedup_key();

        self.status = GuardStatus::Blocked;
        self.block_reason = Some(reason.clone());
        self.awaiting_manual_recovery = false;
        self.in_block_episode = true;

        let notification = self.maybe_emit(
            NotificationPayload {
                dedup_key: dedup_key.clone(),
                priority: NotificationPriority::Critical,
                title: "🔴 Claude 网络保护已触发".into(),
                body: format!("原因：{summary}\n当前状态：已阻断\n受影响的应用：{affected_line}"),
            },
            now,
        );

        // Edge-triggered event recording: only append a Blocked event when entering a new
        // block episode or when the block reason changes (prevents retry spam in timeline).
        let events = if self.last_recorded_block_key.as_deref() != Some(dedup_key.as_str()) {
            self.last_recorded_block_key = Some(dedup_key);
            vec![PendingEvent {
                kind: EventKind::Blocked,
                severity: EventSeverity::Critical,
                title: "Claude 网络保护已触发".into(),
                detail: summary,
            }]
        } else {
            Vec::new()
        };

        EvaluationOutcome {
            status: GuardStatus::Blocked,
            block_reason: Some(reason),
            should_revoke_tunnels: true,
            notification,
            events,
        }
    }

    fn maybe_emit(
        &mut self,
        payload: NotificationPayload,
        now: DateTime<Utc>,
    ) -> Option<NotificationPayload> {
        if self
            .dedup
            .should_emit(&payload.dedup_key, now, self.config.notification_dedup_secs)
        {
            Some(payload)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Ipv6Egress, TransportMode};
    use ipnet::IpNet;

    fn sample_snapshot(ip: &str, country: &str, asn: &str, isp: &str) -> EgressSnapshot {
        EgressSnapshot {
            checked_at: Utc::now(),
            exit_ip: ip.parse().unwrap_or(IpAddr::from([209, 95, 132, 243])),
            country: country.into(),
            region: Some("California".into()),
            city: Some("San Jose".into()),
            asn: Some(asn.into()),
            isp: Some(isp.into()),
            colo: Some("SJC".into()),
            ipv6: None,
            transport: TransportMode::TunAndProxy {
                tun_iface: "utun4".into(),
                proxy_addr: "127.0.0.1:7890".into(),
            },
            general_exit_ip: None,
            general_country: None,
            probe_latency_ms: 420,
        }
    }

    #[test]
    fn starts_fail_closed_in_checking_state() {
        let engine = PolicyEngine::new(PolicyConfig::default());
        assert_eq!(engine.status(), GuardStatus::Checking);
        assert!(engine.check_gate(Utc::now()).is_err());
    }

    #[test]
    fn allows_compliant_egress_and_notifies_on_ip_and_isp_change() {
        let now = Utc::now();
        let mut engine = PolicyEngine::new(PolicyConfig::default());

        let first = engine.evaluate_probe(
            Ok(sample_snapshot("209.95.132.243", "US", "AS1299", "Arelion")),
            now,
        );
        assert_eq!(first.status, GuardStatus::Allowed);
        assert!(first.notification.is_none());
        assert!(engine.check_gate(now).is_ok());

        // Same country, same ISP -> normal IP change notification.
        let second = engine.evaluate_probe(
            Ok(sample_snapshot("209.95.132.250", "US", "AS1299", "Arelion")),
            now + Duration::seconds(10),
        );
        assert_eq!(second.status, GuardStatus::AllowedWithRisk);
        assert_eq!(
            second.notification.as_ref().map(|n| n.priority),
            Some(NotificationPriority::Normal)
        );

        // Same country, ISP changed -> high priority alert.
        let third = engine.evaluate_probe(
            Ok(sample_snapshot("104.28.1.5", "US", "AS13335", "Cloudflare")),
            now + Duration::seconds(20),
        );
        assert_eq!(third.status, GuardStatus::AllowedWithRisk);
        assert_eq!(
            third.notification.as_ref().map(|n| n.priority),
            Some(NotificationPriority::High)
        );
    }

    #[test]
    fn blocks_disallowed_region_direct_physical_and_probe_failure() {
        let now = Utc::now();
        let mut engine = PolicyEngine::new(PolicyConfig::default());

        // Disallowed country (HK not in default allowed list).
        let r1 = engine.evaluate_probe(
            Ok(sample_snapshot("103.7.29.8", "HK", "AS132203", "Tencent")),
            now,
        );
        assert_eq!(r1.status, GuardStatus::Blocked);
        assert!(r1.should_revoke_tunnels);
        assert!(matches!(
            r1.block_reason,
            Some(BlockReason::DisallowedRegion { .. })
        ));

        // Direct physical interface (en0) even if IP is US.
        let mut direct_snap = sample_snapshot("209.95.132.243", "US", "AS1299", "Arelion");
        direct_snap.transport = TransportMode::DirectPhysical {
            iface: "en0".into(),
        };
        let r2 = engine.evaluate_probe(Ok(direct_snap), now + Duration::seconds(5));
        assert_eq!(r2.status, GuardStatus::Blocked);
        assert!(matches!(
            r2.block_reason,
            Some(BlockReason::UnexpectedDirect { .. })
        ));

        // Probe failure -> fail closed.
        let r3 = engine.evaluate_probe(Err("timeout".into()), now + Duration::seconds(10));
        assert_eq!(r3.status, GuardStatus::Blocked);
        assert!(matches!(
            r3.block_reason,
            Some(BlockReason::ProbeFailed { .. })
        ));
    }

    #[test]
    fn enforces_ipv6_consistency_locked_ip_and_cidr_whitelist() {
        let now = Utc::now();
        let mut cfg = PolicyConfig::default();
        let cidr: IpNet = "209.95.132.0/24".parse().unwrap_or_default();
        cfg.allowed_cidrs.push(cidr);
        let mut engine = PolicyEngine::new(cfg);

        // IPv6 country mismatch -> blocked.
        let mut snap = sample_snapshot("209.95.132.243", "US", "AS1299", "Arelion");
        snap.ipv6 = Some(Ipv6Egress {
            ip: "240e::1".parse().unwrap_or(IpAddr::from([0u8; 16])),
            country: Some("CN".into()),
            asn: Some("AS4134".into()),
            isp: Some("ChinaNet".into()),
        });
        let r = engine.evaluate_probe(Ok(snap), now);
        assert_eq!(r.status, GuardStatus::Blocked);
        assert!(matches!(
            r.block_reason,
            Some(BlockReason::Ipv6Mismatch { .. })
        ));

        // Outside CIDR whitelist -> blocked.
        let r2 = engine.evaluate_probe(
            Ok(sample_snapshot("104.28.1.5", "US", "AS13335", "Cloudflare")),
            now + Duration::seconds(5),
        );
        assert_eq!(r2.status, GuardStatus::Blocked);

        // Inside CIDR whitelist -> allowed, then lock IP.
        let r3 = engine.evaluate_probe(
            Ok(sample_snapshot("209.95.132.243", "US", "AS1299", "Arelion")),
            now + Duration::seconds(10),
        );
        assert_eq!(r3.status, GuardStatus::Allowed);
        assert!(engine.lock_current_ip().is_ok());

        // Different IP inside same CIDR -> blocked because IP is locked.
        let r4 = engine.evaluate_probe(
            Ok(sample_snapshot("209.95.132.244", "US", "AS1299", "Arelion")),
            now + Duration::seconds(15),
        );
        assert_eq!(r4.status, GuardStatus::Blocked);
        assert!(matches!(
            r4.block_reason,
            Some(BlockReason::LockedIpMismatch { .. })
        ));
    }

    #[test]
    fn deduplicates_repeated_block_notifications_and_supports_manual_recovery() {
        let now = Utc::now();
        let cfg = PolicyConfig {
            auto_recover: false,
            notification_dedup_secs: 120,
            ..Default::default()
        };
        let mut engine = PolicyEngine::new(cfg);

        let r1 = engine.evaluate_probe(Err("timeout".into()), now);
        assert!(r1.notification.is_some());
        let r2 = engine.evaluate_probe(Err("timeout".into()), now + Duration::seconds(30));
        assert!(r2.notification.is_none());

        // Egress recovers -> stays Blocked awaiting manual unlock.
        let r3 = engine.evaluate_probe(
            Ok(sample_snapshot("209.95.132.243", "US", "AS1299", "Arelion")),
            now + Duration::seconds(40),
        );
        assert_eq!(r3.status, GuardStatus::Blocked);
        assert!(engine.awaiting_manual_recovery());

        let r4 = engine.manual_recover(now + Duration::seconds(45));
        assert_eq!(r4.status, GuardStatus::Allowed);
        assert!(!engine.awaiting_manual_recovery());
    }

    #[test]
    fn wake_recheck_revokes_tunnels_and_stale_snapshot_fails_closed() {
        let now = Utc::now();
        let mut engine = PolicyEngine::new(PolicyConfig::default());
        let _ = engine.evaluate_probe(
            Ok(sample_snapshot("209.95.132.243", "US", "AS1299", "Arelion")),
            now,
        );
        assert!(engine.check_gate(now + Duration::seconds(10)).is_ok());
        // Beyond max_stale_secs (120s) -> fails closed!
        assert!(matches!(
            engine.check_gate(now + Duration::seconds(200)),
            Err(BlockReason::StaleVerification { .. })
        ));

        let wake = engine.begin_recheck("system_wake", now + Duration::seconds(20));
        assert_eq!(wake.status, GuardStatus::Checking);
        assert!(wake.should_revoke_tunnels);
        assert!(engine.check_gate(now + Duration::seconds(21)).is_err());
    }

    #[test]
    fn edge_dedups_repeated_block_events_and_recovers_after_interleaved_recheck() {
        let now = Utc::now();
        let mut engine = PolicyEngine::new(PolicyConfig::default());

        // First probe failure emits 1 Blocked event.
        let b1 = engine.evaluate_probe(Err("ioa down".into()), now);
        assert_eq!(b1.status, GuardStatus::Blocked);
        assert_eq!(b1.events.len(), 1);
        assert_eq!(b1.events[0].kind, EventKind::Blocked);

        // Consecutive identical probe failures during the same outage must NOT spam events.
        let b2 = engine.evaluate_probe(Err("ioa down".into()), now + Duration::seconds(8));
        assert_eq!(b2.status, GuardStatus::Blocked);
        assert!(b2.events.is_empty());

        // A route_change flips status to Checking mid-outage, then egress recovers.
        let recheck = engine.begin_recheck("route_change", now + Duration::seconds(12));
        assert_eq!(recheck.status, GuardStatus::Checking);

        let rec = engine.evaluate_probe(
            Ok(sample_snapshot("209.95.132.243", "US", "AS1299", "Arelion")),
            now + Duration::seconds(15),
        );
        assert_eq!(rec.status, GuardStatus::Allowed);
        assert!(
            rec.events.iter().any(|e| e.kind == EventKind::Recovered),
            "must still emit Recovered event even when Checking interleaved during block episode"
        );
    }
}
