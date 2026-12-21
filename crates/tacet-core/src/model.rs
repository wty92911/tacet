use crate::config::AppAction;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::net::IpAddr;

/// Five mutually exclusive protection states mirrored 1:1 by the macOS menu bar icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GuardStatus {
    /// 🟢 Egress verified, IP stable and compliant.
    Allowed,
    /// 🟡 Egress within allowed policy, but IP or ISP recently changed.
    AllowedWithRisk,
    /// 🔴 Protection triggered — fail-closed blocking active.
    Blocked,
    /// ⚪ Boot, wake from sleep, or network switch re-check in progress (fail-closed).
    Checking,
    /// ⚫ Protection explicitly paused by the user.
    Disabled,
}

impl GuardStatus {
    /// Returns true only when protected traffic is permitted to pass.
    pub fn is_passing(self) -> bool {
        matches!(self, Self::Allowed | Self::AllowedWithRisk | Self::Disabled)
    }

    pub fn indicator_emoji(self) -> &'static str {
        match self {
            Self::Allowed => "🟢",
            Self::AllowedWithRisk => "🟡",
            Self::Blocked => "🔴",
            Self::Checking => "⚪",
            Self::Disabled => "⚫",
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::Allowed => "网络正常",
            Self::AllowedWithRisk => "IP 变化或存在风险",
            Self::Blocked => "已触发网络阻断",
            Self::Checking => "正在检查",
            Self::Disabled => "保护已关闭",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum BlockReason {
    ProbeFailed {
        detail: String,
    },
    UnexpectedDirect {
        interface: String,
    },
    Ipv6Mismatch {
        ipv4_country: String,
        ipv6_country: String,
        ipv6_ip: IpAddr,
    },
    LockedIpMismatch {
        expected: IpAddr,
        observed: IpAddr,
    },
    DisallowedRegion {
        country: String,
        ip: IpAddr,
    },
    IspChanged {
        previous_isp: String,
        new_isp: String,
    },
    IpDriftBlocked {
        previous_ip: IpAddr,
        new_ip: IpAddr,
    },
    ProxyDisconnected {
        detail: String,
    },
    AwaitingManualRecovery,
    StaleVerification {
        age_secs: u64,
    },
    CheckingInProgress {
        trigger: String,
    },
}

impl BlockReason {
    pub fn summary_zh(&self) -> String {
        match self {
            Self::ProbeFailed { detail } => format!("无法确认出口状态（{detail}）"),
            Self::UnexpectedDirect { interface } => {
                format!("检测到物理网卡 {interface} 意外直连")
            }
            Self::Ipv6Mismatch {
                ipv4_country,
                ipv6_country,
                ipv6_ip,
            } => format!("IPv4({ipv4_country}) 与 IPv6({ipv6_country}, {ipv6_ip}) 出口不一致"),
            Self::LockedIpMismatch { expected, observed } => {
                format!("出口 IP ({observed}) 与锁定 IP ({expected}) 不一致")
            }
            Self::DisallowedRegion { country, ip } => {
                format!("出口不符合允许策略（{country} / {ip}）")
            }
            Self::IspChanged {
                previous_isp,
                new_isp,
            } => format!("运营商发生变化（{previous_isp} → {new_isp}）"),
            Self::IpDriftBlocked {
                previous_ip,
                new_ip,
            } => format!("目标真实出口 IP 漂移（{previous_ip} → {new_ip}），已触发秒断"),
            Self::ProxyDisconnected { detail } => format!("代理已断开（{detail}）"),
            Self::AwaitingManualRecovery => "出口已恢复正常，等待手动解除阻断".into(),
            Self::StaleVerification { age_secs } => {
                format!("出口校验已过期（{age_secs}s 未更新）")
            }
            Self::CheckingInProgress { trigger } => format!("正在重新确认网络出口（{trigger}）"),
        }
    }

    pub fn dedup_key(&self) -> String {
        match self {
            Self::ProbeFailed { .. } => "block:probe_failed".into(),
            Self::UnexpectedDirect { interface } => format!("block:direct:{interface}"),
            Self::Ipv6Mismatch {
                ipv4_country,
                ipv6_country,
                ..
            } => format!("block:ipv6_mismatch:{ipv4_country}:{ipv6_country}"),
            Self::LockedIpMismatch { observed, .. } => format!("block:locked:{observed}"),
            Self::DisallowedRegion { country, ip } => format!("block:region:{country}:{ip}"),
            Self::IspChanged { new_isp, .. } => format!("block:isp:{new_isp}"),
            Self::IpDriftBlocked { new_ip, .. } => format!("block:ip_drift:{new_ip}"),
            Self::ProxyDisconnected { .. } => "block:proxy_down".into(),
            Self::AwaitingManualRecovery => "block:manual_recovery".into(),
            Self::StaleVerification { .. } => "block:stale".into(),
            Self::CheckingInProgress { trigger } => format!("checking:{trigger}"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TransportMode {
    TunAndProxy {
        tun_iface: String,
        proxy_addr: String,
    },
    PureTun {
        tun_iface: String,
    },
    SystemProxy {
        proxy_addr: String,
    },
    ExplicitProxy {
        proxy_addr: String,
    },
    DirectPhysical {
        iface: String,
    },
    Unknown,
}

impl TransportMode {
    pub fn is_direct_physical(&self) -> bool {
        matches!(self, Self::DirectPhysical { .. })
    }

    pub fn display_label(&self) -> String {
        match self {
            Self::TunAndProxy {
                tun_iface,
                proxy_addr,
            } => format!("TUN ({tun_iface}) + Proxy ({proxy_addr})"),
            Self::PureTun { tun_iface } => format!("Pure TUN ({tun_iface})"),
            Self::SystemProxy { proxy_addr } => format!("System Proxy ({proxy_addr})"),
            Self::ExplicitProxy { proxy_addr } => format!("Explicit Proxy ({proxy_addr})"),
            Self::DirectPhysical { iface } => format!("Direct Physical ({iface})"),
            Self::Unknown => "Unknown".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ipv6Egress {
    pub ip: IpAddr,
    pub country: Option<String>,
    pub asn: Option<String>,
    pub isp: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EgressSnapshot {
    pub checked_at: DateTime<Utc>,
    /// Authoritative exit IP seen by Claude's edge (`claude.ai/cdn-cgi/trace`).
    pub exit_ip: IpAddr,
    pub country: String,
    pub region: Option<String>,
    pub city: Option<String>,
    pub asn: Option<String>,
    pub isp: Option<String>,
    pub colo: Option<String>,
    pub ipv6: Option<Ipv6Egress>,
    pub transport: TransportMode,
    /// Optional non-Claude general exit IP (highlights split-routing when different).
    pub general_exit_ip: Option<IpAddr>,
    pub general_country: Option<String>,
    pub probe_latency_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppPathKind {
    GuardProxy,
    SystemProxy,
    LocalRelay,
    Tun,
    DirectPhysical,
    Idle,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppConnectionReport {
    pub app_name: String,
    pub pids: Vec<u32>,
    pub path_kind: AppPathKind,
    pub remote_endpoints: Vec<String>,
    pub is_direct_leak: bool,
    pub configured_action: AppAction,
    pub is_frozen: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventSeverity {
    Info,
    Warning,
    Critical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    IpChanged,
    IspChanged,
    Blocked,
    Recovered,
    RecheckTriggered,
    TunnelsRevoked,
    AppFrozen,
    AppResumed,
    ProtectionToggled,
    IpLocked,
    IpUnlocked,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuardEvent {
    pub id: i64,
    pub timestamp: DateTime<Utc>,
    pub kind: EventKind,
    pub severity: EventSeverity,
    pub title: String,
    pub detail: String,
    pub affected_apps: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotificationPriority {
    Normal,
    High,
    Critical,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotificationPayload {
    pub dedup_key: String,
    pub priority: NotificationPriority,
    pub title: String,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotificationRecord {
    pub seq: u64,
    pub payload: NotificationPayload,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DaemonStatusSnapshot {
    pub status: GuardStatus,
    pub block_reason: Option<BlockReason>,
    pub block_reason_text: Option<String>,
    pub current_egress: Option<EgressSnapshot>,
    pub last_ip_change_at: Option<DateTime<Utc>>,
    pub last_check_at: Option<DateTime<Utc>>,
    pub active_tunnels: usize,
    pub blocked_requests_total: u64,
    pub pf_anchor_active: bool,
    pub proxy_listen_addr: String,
    pub locked_ip: Option<IpAddr>,
    pub awaiting_manual_recovery: bool,
    pub protection_enabled: bool,
    #[serde(default)]
    pub latest_notification: Option<NotificationRecord>,
}
