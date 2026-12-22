use crate::CoreError;
use ipnet::IpNet;
use serde::{Deserialize, Serialize};
use std::net::IpAddr;

/// Default local Guard Proxy listen address (HTTP CONNECT + SOCKS5 mixed).
pub const DEFAULT_PROXY_LISTEN: &str = "127.0.0.1:18443";

/// Built-in Anthropic / Claude domain suffixes protected by default.
pub const DEFAULT_CLAUDE_DOMAINS: &[&str] = &[
    "anthropic.com",
    "claude.ai",
    "claude.com",
    "claudeusercontent.com",
];

/// Built-in official Anthropic IPv4 / IPv6 prefixes (supplemented by live DNS resolution).
pub const DEFAULT_CLAUDE_V4_CIDRS: &[&str] = &["160.79.104.0/23"];
pub const DEFAULT_CLAUDE_V6_CIDRS: &[&str] = &["2607:6bc0::/32"];

/// Optional additional AI service domain profiles (P2).
pub const OPENAI_DOMAINS: &[&str] = &["openai.com", "chatgpt.com", "oaistatic.com"];
pub const GEMINI_DOMAINS: &[&str] = &[
    "generativelanguage.googleapis.com",
    "gemini.google.com",
    "aistudio.google.com",
    "antigravity.google.com",
    "antigravity.google",
    "antigravity.dev",
    "aicode.googleapis.com",
    "daily-cloudcode-pa.googleapis.com",
    "cloudcode-pa.googleapis.com",
    "jetski-webchannel.googleapis.com",
    "deepmind.google",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Ipv6Policy {
    #[default]
    Strict,
    Warn,
    Ignore,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum NonProtectedAction {
    #[default]
    Passthrough,
    Block,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AppAction {
    #[default]
    Notify,
    Freeze,
    Quit,
    Ignore,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppRule {
    pub name: String,
    pub process_patterns: Vec<String>,
    #[serde(default)]
    pub action: AppAction,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProxyConfig {
    #[serde(default = "default_proxy_listen")]
    pub listen_addr: String,
    /// Optional explicit upstream proxy URL (e.g. `http://127.0.0.1:7890`).
    /// When `None`, auto-discovers from macOS `scutil --proxy` or falls back to direct-via-TUN.
    #[serde(default)]
    pub upstream_proxy: Option<String>,
    #[serde(default)]
    pub non_protected_action: NonProtectedAction,
    /// Maximum age of a verified egress snapshot before the Guard Proxy fails closed.
    #[serde(default = "default_max_stale_secs")]
    pub max_stale_secs: u64,
    /// Pre-connect synchronous verification freshness window in seconds.
    /// If the last verified probe is older than this value (or `0` for strict 0-cache every connection),
    /// Guard Proxy runs a live end-to-end Claude egress check BEFORE dialing upstream.
    #[serde(default = "default_verify_freshness_secs")]
    pub verify_freshness_secs: u64,
}

impl Default for ProxyConfig {
    fn default() -> Self {
        Self {
            listen_addr: default_proxy_listen(),
            upstream_proxy: None,
            non_protected_action: NonProtectedAction::Passthrough,
            max_stale_secs: default_max_stale_secs(),
            verify_freshness_secs: default_verify_freshness_secs(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyConfig {
    #[serde(default = "default_true")]
    pub protection_enabled: bool,
    /// ISO 3166-1 alpha-2 country codes (uppercase), e.g. `["US", "JP", "SG"]`.
    #[serde(default = "default_allowed_countries")]
    pub allowed_countries: Vec<String>,
    /// Explicit allowed exit IPs.
    #[serde(default)]
    pub allowed_ips: Vec<IpAddr>,
    /// Explicit allowed CIDR ranges (IPv4 or IPv6).
    #[serde(default)]
    pub allowed_cidrs: Vec<IpNet>,
    /// Optional single locked exit IP; when set, any other IP is immediately blocked.
    #[serde(default)]
    pub locked_ip: Option<IpAddr>,
    /// Require traffic to Claude to traverse a proxy or TUN interface (blocks physical `en0` direct).
    #[serde(default = "default_true")]
    pub require_proxy_or_tun: bool,
    /// Immediately block on ANY exit IP change (zero-tolerance drift mode; false = notify per 2.2).
    #[serde(default)]
    pub block_on_ip_change: bool,
    /// Whether an ISP / ASN change within an allowed country triggers immediate blocking
    /// (false = high-priority alert per requirement 2.2; true = strict block).
    #[serde(default)]
    pub block_on_isp_change: bool,
    /// Policy for IPv4 vs IPv6 egress consistency.
    #[serde(default)]
    pub ipv6_consistency: Ipv6Policy,
    /// Automatically restore `Allowed` when egress passes again after a block.
    #[serde(default = "default_true")]
    pub auto_recover: bool,
    /// Periodic probe interval in seconds while idle & healthy.
    #[serde(default = "default_poll_interval_secs")]
    pub poll_interval_secs: u64,
    /// High-frequency heartbeat interval in seconds while guarded tunnels or Claude apps are active.
    #[serde(default = "default_active_probe_interval_secs")]
    pub active_probe_interval_secs: u64,
    /// Fast re-check interval in seconds while blocked or checking.
    #[serde(default = "default_fast_retry_secs")]
    pub fast_retry_secs: u64,
    /// Notification deduplication window in seconds.
    #[serde(default = "default_dedup_window_secs")]
    pub notification_dedup_secs: u64,
    /// Enabled built-in service profiles (`claude`, optionally `openai`, `gemini`).
    #[serde(default = "default_service_profiles")]
    pub service_profiles: Vec<String>,
    /// Extra user-defined protected domain suffixes.
    #[serde(default)]
    pub extra_protected_domains: Vec<String>,
    /// Per-application protection rules.
    #[serde(default = "default_app_rules")]
    pub apps: Vec<AppRule>,
    /// Local Guard Proxy configuration.
    #[serde(default)]
    pub proxy: ProxyConfig,
}

impl Default for PolicyConfig {
    fn default() -> Self {
        Self {
            protection_enabled: true,
            allowed_countries: default_allowed_countries(),
            allowed_ips: Vec::new(),
            allowed_cidrs: Vec::new(),
            locked_ip: None,
            require_proxy_or_tun: true,
            block_on_ip_change: false,
            block_on_isp_change: false,
            ipv6_consistency: Ipv6Policy::Strict,
            auto_recover: true,
            poll_interval_secs: default_poll_interval_secs(),
            active_probe_interval_secs: default_active_probe_interval_secs(),
            fast_retry_secs: default_fast_retry_secs(),
            notification_dedup_secs: default_dedup_window_secs(),
            service_profiles: default_service_profiles(),
            extra_protected_domains: Vec::new(),
            apps: default_app_rules(),
            proxy: ProxyConfig::default(),
        }
    }
}

impl PolicyConfig {
    pub fn from_toml_str(raw: &str) -> Result<Self, CoreError> {
        let mut cfg: Self =
            toml::from_str(raw).map_err(|e| CoreError::ConfigParse(e.to_string()))?;
        cfg.normalize();
        cfg.validate()?;
        Ok(cfg)
    }

    pub fn to_toml_string(&self) -> Result<String, CoreError> {
        toml::to_string_pretty(self).map_err(|e| CoreError::ConfigParse(e.to_string()))
    }

    pub fn normalize(&mut self) {
        self.allowed_countries = self
            .allowed_countries
            .iter()
            .map(|c| c.trim().to_ascii_uppercase())
            .filter(|c| !c.is_empty())
            .collect();
        self.service_profiles = self
            .service_profiles
            .iter()
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect();
        self.extra_protected_domains = self
            .extra_protected_domains
            .iter()
            .map(|d| d.trim().trim_start_matches('.').to_ascii_lowercase())
            .filter(|d| !d.is_empty())
            .collect();
    }

    pub fn validate(&self) -> Result<(), CoreError> {
        for code in &self.allowed_countries {
            if code.len() != 2 || !code.chars().all(|c| c.is_ascii_alphabetic()) {
                return Err(CoreError::ConfigInvalid(format!(
                    "invalid ISO country code: '{code}'"
                )));
            }
        }
        if self.poll_interval_secs < 3 || self.poll_interval_secs > 3600 {
            return Err(CoreError::ConfigInvalid(
                "poll_interval_secs must be in 3..=3600".into(),
            ));
        }
        if self.fast_retry_secs < 1 || self.fast_retry_secs > 300 {
            return Err(CoreError::ConfigInvalid(
                "fast_retry_secs must be in 1..=300".into(),
            ));
        }
        if self.active_probe_interval_secs < 1 || self.active_probe_interval_secs > 120 {
            return Err(CoreError::ConfigInvalid(
                "active_probe_interval_secs must be in 1..=120".into(),
            ));
        }
        if self.proxy.max_stale_secs < 10 {
            return Err(CoreError::ConfigInvalid(
                "proxy.max_stale_secs must be >= 10".into(),
            ));
        }
        if self.proxy.listen_addr.trim().is_empty() {
            return Err(CoreError::ConfigInvalid(
                "proxy.listen_addr cannot be empty".into(),
            ));
        }
        Ok(())
    }

    /// Returns all active protected domain suffixes based on enabled service profiles and custom entries.
    pub fn protected_domains(&self) -> Vec<String> {
        let mut domains = Vec::new();
        for profile in &self.service_profiles {
            match profile.as_str() {
                "claude" => domains.extend(DEFAULT_CLAUDE_DOMAINS.iter().map(|s| (*s).to_string())),
                "openai" => domains.extend(OPENAI_DOMAINS.iter().map(|s| (*s).to_string())),
                "gemini" => domains.extend(GEMINI_DOMAINS.iter().map(|s| (*s).to_string())),
                _ => {}
            }
        }
        for d in &self.extra_protected_domains {
            if !domains.contains(d) {
                domains.push(d.clone());
            }
        }
        domains
    }

    /// Checks whether a host (without port) belongs to the protected domain set.
    pub fn is_protected_host(&self, host: &str) -> bool {
        let normalized = host.trim().trim_end_matches('.').to_ascii_lowercase();
        if normalized.is_empty() {
            return false;
        }
        // Check direct Anthropic official IP literals too.
        if let Ok(ip) = normalized.parse::<IpAddr>()
            && self.is_protected_official_ip(ip)
        {
            return true;
        }
        for suffix in self.protected_domains() {
            if normalized == suffix || normalized.ends_with(&format!(".{suffix}")) {
                return true;
            }
        }
        false
    }

    pub fn is_protected_official_ip(&self, ip: IpAddr) -> bool {
        for raw in DEFAULT_CLAUDE_V4_CIDRS
            .iter()
            .chain(DEFAULT_CLAUDE_V6_CIDRS.iter())
        {
            if let Ok(net) = raw.parse::<IpNet>()
                && net.contains(&ip)
            {
                return true;
            }
        }
        false
    }

    pub fn matches_ip_whitelist(&self, ip: IpAddr) -> bool {
        if self.allowed_ips.contains(&ip) {
            return true;
        }
        self.allowed_cidrs.iter().any(|net| net.contains(&ip))
    }
}

fn default_true() -> bool {
    true
}

fn default_proxy_listen() -> String {
    DEFAULT_PROXY_LISTEN.to_string()
}

fn default_max_stale_secs() -> u64 {
    60
}

fn default_verify_freshness_secs() -> u64 {
    0
}

fn default_poll_interval_secs() -> u64 {
    15
}

fn default_active_probe_interval_secs() -> u64 {
    3
}

fn default_fast_retry_secs() -> u64 {
    3
}

fn default_dedup_window_secs() -> u64 {
    120
}

fn default_allowed_countries() -> Vec<String> {
    vec![
        "US".into(),
        "JP".into(),
        "SG".into(),
        "GB".into(),
        "CA".into(),
        "DE".into(),
        "AU".into(),
    ]
}

fn default_service_profiles() -> Vec<String> {
    vec!["claude".into()]
}

fn default_app_rules() -> Vec<AppRule> {
    vec![
        AppRule {
            name: "Claude Code".into(),
            process_patterns: vec!["claude".into()],
            action: AppAction::Freeze,
            enabled: true,
        },
        AppRule {
            name: "Claude Desktop".into(),
            process_patterns: vec![
                "Claude.app/Contents/MacOS/Claude".into(),
                "Claude Helper".into(),
            ],
            action: AppAction::Freeze,
            enabled: true,
        },
        AppRule {
            name: "Antigravity".into(),
            process_patterns: vec!["agy".into(), "antigravity".into()],
            action: AppAction::Freeze,
            enabled: true,
        },
        AppRule {
            name: "Magpie".into(),
            process_patterns: vec!["magpie".into(), "magpie-bun".into()],
            action: AppAction::Notify,
            enabled: true,
        },
        AppRule {
            name: "Browser".into(),
            process_patterns: vec![
                "Google Chrome".into(),
                "Arc".into(),
                "Safari".into(),
                "Firefox".into(),
                "Dia".into(),
            ],
            action: AppAction::Notify,
            enabled: true,
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gemini_profile_covers_gemini_and_antigravity_domains() {
        let mut cfg = PolicyConfig::default();
        assert!(cfg.is_protected_host("api.anthropic.com"));
        assert!(!cfg.is_protected_host("antigravity.google.com"));

        cfg.service_profiles.push("gemini".into());
        assert!(cfg.is_protected_host("gemini.google.com"));
        assert!(cfg.is_protected_host("antigravity.google.com"));
        assert!(cfg.is_protected_host("aicode.googleapis.com"));
        assert!(cfg.is_protected_host("daily-cloudcode-pa.googleapis.com"));
        assert!(cfg.is_protected_host("jetski-webchannel.googleapis.com"));
        assert!(!cfg.is_protected_host("github.com"));
    }
}
