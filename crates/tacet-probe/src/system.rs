use ipnet::IpNet;
use std::collections::{HashMap, HashSet};
use tacet_core::config::{AppRule, DEFAULT_CLAUDE_V4_CIDRS, DEFAULT_CLAUDE_V6_CIDRS};
use tacet_core::model::{AppConnectionReport, AppPathKind, TransportMode};
use tacet_core::pf::PfRenderInput;
use tokio::process::Command;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SystemProxyInfo {
    pub http_proxy: Option<String>,
    pub https_proxy: Option<String>,
    pub socks_proxy: Option<String>,
    pub primary_port: Option<u16>,
}

impl SystemProxyInfo {
    pub fn preferred_proxy_url(&self) -> Option<String> {
        self.preferred_proxy_url_excluding(None)
    }

    /// Returns the preferred macOS system proxy URL while skipping any address that points back
    /// to Tacet's own Guard Proxy listener (prevents self-loop when chaining system proxy).
    pub fn preferred_proxy_url_excluding(&self, self_listen_addr: Option<&str>) -> Option<String> {
        let candidates = [
            self.https_proxy.as_deref(),
            self.http_proxy.as_deref(),
            self.socks_proxy.as_deref(),
        ];
        for url in candidates.into_iter().flatten() {
            if let Some(listen) = self_listen_addr
                && is_same_local_listener(url, listen)
            {
                continue;
            }
            return Some(url.to_string());
        }
        None
    }
}

pub fn is_same_local_listener(proxy_url: &str, listen_addr: &str) -> bool {
    let url_host_port = proxy_url
        .trim()
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(proxy_url.trim())
        .split('/')
        .next()
        .unwrap_or("");
    let listen = listen_addr.trim();
    if url_host_port.eq_ignore_ascii_case(listen) {
        return true;
    }
    // Treat 127.0.0.1:<port> and localhost:<port> as equivalent local listeners.
    let norm = |s: &str| s.to_ascii_lowercase().replace("localhost:", "127.0.0.1:");
    norm(url_host_port) == norm(listen)
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RouteInfo {
    pub ipv4_interface: Option<String>,
    pub ipv4_gateway: Option<String>,
    pub ipv6_interface: Option<String>,
}

impl RouteInfo {
    pub fn is_ipv4_tun(&self) -> bool {
        self.ipv4_interface.as_deref().is_some_and(is_tunnel_iface)
    }

    pub fn tun_interface(&self) -> Option<&str> {
        self.ipv4_interface
            .as_deref()
            .filter(|iface| is_tunnel_iface(iface))
    }
}

pub fn is_tunnel_iface(iface: &str) -> bool {
    iface.starts_with("utun")
        || iface.starts_with("tun")
        || iface.starts_with("wg")
        || iface.starts_with("ppp")
        || iface.starts_with("ipsec")
}

/// Parses `scutil --proxy` output into structured proxy URLs.
pub fn parse_scutil_proxy(raw: &str) -> SystemProxyInfo {
    let mut kv: HashMap<&str, &str> = HashMap::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if let Some((k, v)) = trimmed.split_once(" : ") {
            kv.insert(k.trim(), v.trim());
        }
    }

    let mut info = SystemProxyInfo::default();
    if kv.get("HTTPEnable") == Some(&"1")
        && let (Some(host), Some(port)) = (kv.get("HTTPProxy"), kv.get("HTTPPort"))
    {
        info.http_proxy = Some(format!("http://{host}:{port}"));
        if info.primary_port.is_none() {
            info.primary_port = port.parse().ok();
        }
    }
    if kv.get("HTTPSEnable") == Some(&"1")
        && let (Some(host), Some(port)) = (kv.get("HTTPSProxy"), kv.get("HTTPSPort"))
    {
        info.https_proxy = Some(format!("http://{host}:{port}"));
        info.primary_port = port.parse().ok().or(info.primary_port);
    }
    if kv.get("SOCKSEnable") == Some(&"1")
        && let (Some(host), Some(port)) = (kv.get("SOCKSProxy"), kv.get("SOCKSPort"))
    {
        info.socks_proxy = Some(format!("socks5h://{host}:{port}"));
        if info.primary_port.is_none() {
            info.primary_port = port.parse().ok();
        }
    }
    info
}

pub fn parse_route_get(raw: &str) -> (Option<String>, Option<String>) {
    let mut iface = None;
    let mut gateway = None;
    for line in raw.lines() {
        let trimmed = line.trim();
        if let Some(v) = trimmed.strip_prefix("interface:") {
            iface = Some(v.trim().to_string());
        } else if let Some(v) = trimmed.strip_prefix("gateway:") {
            gateway = Some(v.trim().to_string());
        }
    }
    (iface, gateway)
}

pub async fn query_system_proxy() -> SystemProxyInfo {
    let output = Command::new("/usr/sbin/scutil")
        .arg("--proxy")
        .output()
        .await;
    match output {
        Ok(out) if out.status.success() => {
            parse_scutil_proxy(&String::from_utf8_lossy(&out.stdout))
        }
        _ => SystemProxyInfo::default(),
    }
}

pub async fn query_anthropic_routes() -> RouteInfo {
    let v4_fut = Command::new("/sbin/route")
        .args(["-n", "get", "160.79.104.10"])
        .output();
    let v6_fut = Command::new("/sbin/route")
        .args(["-n", "get", "-inet6", "2607:6bc0::10"])
        .output();
    let (v4_res, v6_res) = tokio::join!(v4_fut, v6_fut);

    let (ipv4_interface, ipv4_gateway) = match v4_res {
        Ok(out) if out.status.success() => parse_route_get(&String::from_utf8_lossy(&out.stdout)),
        _ => (None, None),
    };
    let (ipv6_interface, _) = match v6_res {
        Ok(out) if out.status.success() => parse_route_get(&String::from_utf8_lossy(&out.stdout)),
        _ => (None, None),
    };

    RouteInfo {
        ipv4_interface,
        ipv4_gateway,
        ipv6_interface,
    }
}

pub fn detect_transport(
    explicit_proxy: Option<&str>,
    sys_proxy: &SystemProxyInfo,
    route: &RouteInfo,
) -> TransportMode {
    if let Some(url) = explicit_proxy.filter(|s| !s.trim().is_empty()) {
        return TransportMode::ExplicitProxy {
            proxy_addr: url.trim().to_string(),
        };
    }

    let proxy_url = sys_proxy.preferred_proxy_url();
    let tun = route.tun_interface().map(ToString::to_string);

    match (tun, proxy_url) {
        (Some(tun_iface), Some(proxy_addr)) => TransportMode::TunAndProxy {
            tun_iface,
            proxy_addr,
        },
        (Some(tun_iface), None) => TransportMode::PureTun { tun_iface },
        (None, Some(proxy_addr)) => TransportMode::SystemProxy { proxy_addr },
        (None, None) => match &route.ipv4_interface {
            Some(iface) => TransportMode::DirectPhysical {
                iface: iface.clone(),
            },
            None => TransportMode::Unknown,
        },
    }
}

/// Resolves official Anthropic CIDRs plus live DNS records for protected domains.
pub async fn resolve_protected_nets(domains: &[String]) -> (Vec<IpNet>, Vec<IpNet>) {
    let mut v4_set: HashSet<IpNet> = HashSet::new();
    let mut v6_set: HashSet<IpNet> = HashSet::new();

    for raw in DEFAULT_CLAUDE_V4_CIDRS {
        if let Ok(net) = raw.parse::<IpNet>() {
            v4_set.insert(net);
        }
    }
    for raw in DEFAULT_CLAUDE_V6_CIDRS {
        if let Ok(net) = raw.parse::<IpNet>() {
            v6_set.insert(net);
        }
    }

    let key_hosts: Vec<String> = domains
        .iter()
        .flat_map(|suffix| {
            let mut hosts = vec![suffix.clone()];
            if suffix == "anthropic.com" {
                hosts.push("api.anthropic.com".into());
                hosts.push("console.anthropic.com".into());
                hosts.push("auth.anthropic.com".into());
                hosts.push("statsig.anthropic.com".into());
            }
            hosts
        })
        .collect();

    for host in key_hosts {
        if let Ok(addrs) = tokio::net::lookup_host((host.as_str(), 443)).await {
            for sock in addrs {
                let net = IpNet::from(sock.ip());
                if PfRenderInput::is_safe_public_target(&net) {
                    match net {
                        IpNet::V4(_) => {
                            v4_set.insert(net);
                        }
                        IpNet::V6(_) => {
                            v6_set.insert(net);
                        }
                    }
                }
            }
        }
    }

    let mut v4: Vec<IpNet> = v4_set.into_iter().collect();
    let mut v6: Vec<IpNet> = v6_set.into_iter().collect();
    v4.sort();
    v6.sort();
    (v4, v6)
}

/// Inspects active TCP connections per configured application so the user can see each app's real path.
pub async fn inspect_apps(
    rules: &[AppRule],
    guard_proxy_port: u16,
    system_proxy_port: Option<u16>,
    has_tun: bool,
    frozen_pids: &HashSet<u32>,
) -> Vec<AppConnectionReport> {
    let ps_out = Command::new("/bin/ps")
        .args(["-axo", "pid=,comm="])
        .output()
        .await;
    let lsof_out = Command::new("/usr/sbin/lsof")
        .args(["-nP", "-iTCP", "-sTCP:ESTABLISHED"])
        .output()
        .await;

    let mut pid_to_path: HashMap<u32, String> = HashMap::new();
    if let Ok(out) = ps_out
        && out.status.success()
    {
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            let trimmed = line.trim();
            let mut parts = trimmed.splitn(2, char::is_whitespace);
            if let (Some(pid_str), Some(comm)) = (parts.next(), parts.next())
                && let Ok(pid) = pid_str.trim().parse::<u32>()
            {
                pid_to_path.insert(pid, comm.trim().to_string());
            }
        }
    }

    let mut pid_remotes: HashMap<u32, Vec<String>> = HashMap::new();
    if let Ok(out) = lsof_out
        && out.status.success()
    {
        for line in String::from_utf8_lossy(&out.stdout).lines().skip(1) {
            let cols: Vec<&str> = line.split_whitespace().collect();
            if cols.len() < 9 {
                continue;
            }
            let Ok(pid) = cols[1].parse::<u32>() else {
                continue;
            };
            // Name column looks like `127.0.0.1:58935->127.0.0.1:7890`.
            if let Some(name_col) = cols.iter().find(|c| c.contains("->"))
                && let Some((_, remote)) = name_col.split_once("->")
            {
                pid_remotes.entry(pid).or_default().push(remote.to_string());
            }
        }
    }

    let mut reports = Vec::new();
    for rule in rules {
        if !rule.enabled {
            continue;
        }
        let mut matched_pids = Vec::new();
        let mut endpoints = Vec::new();

        for (pid, full_path) in &pid_to_path {
            if matches_app_rule(rule, full_path) {
                matched_pids.push(*pid);
                if let Some(rems) = pid_remotes.get(pid) {
                    for r in rems {
                        if !endpoints.contains(r) {
                            endpoints.push(r.clone());
                        }
                    }
                }
            }
        }
        matched_pids.sort_unstable();
        endpoints.truncate(12);

        let (path_kind, is_direct_leak) =
            classify_app_path(&endpoints, guard_proxy_port, system_proxy_port, has_tun);
        let is_frozen = matched_pids.iter().any(|pid| frozen_pids.contains(pid));

        reports.push(AppConnectionReport {
            app_name: rule.name.clone(),
            pids: matched_pids,
            path_kind,
            remote_endpoints: endpoints,
            is_direct_leak,
            configured_action: rule.action,
            is_frozen,
        });
    }
    reports
}

fn matches_app_rule(rule: &AppRule, full_path: &str) -> bool {
    let path_lower = full_path.trim().to_ascii_lowercase();
    let base_lower = path_lower.rsplit('/').next().unwrap_or(&path_lower);
    let is_app_bundle = path_lower.contains(".app/");

    // Disambiguate macOS GUI `Claude.app` from CLI `claude` even on legacy configs
    // where `Claude Desktop` used bare pattern `"Claude"`.
    if rule.name.eq_ignore_ascii_case("Claude Desktop") && !is_app_bundle {
        return false;
    }
    if rule.name.eq_ignore_ascii_case("Claude Code") && is_app_bundle {
        return false;
    }

    rule.process_patterns.iter().any(|pat| {
        let p = pat.trim().to_ascii_lowercase();
        if p.contains('/') || p.contains(".app") {
            path_lower.contains(&p)
        } else {
            base_lower == p
                || base_lower.starts_with(&format!("{p} "))
                || base_lower.starts_with(&format!("{p}-"))
        }
    })
}

fn classify_app_path(
    endpoints: &[String],
    guard_proxy_port: u16,
    system_proxy_port: Option<u16>,
    has_tun: bool,
) -> (AppPathKind, bool) {
    if endpoints.is_empty() {
        return (AppPathKind::Idle, false);
    }

    let guard_suffix = format!(":{guard_proxy_port}");
    let sys_suffix = system_proxy_port.map(|p| format!(":{p}"));

    let mut saw_guard = false;
    let mut saw_sys = false;
    let mut saw_local_relay = false;
    let mut saw_public = false;

    for ep in endpoints {
        let is_loopback = ep.starts_with("127.0.0.1:")
            || ep.starts_with("[::1]:")
            || ep.starts_with("localhost:");
        if is_loopback && ep.ends_with(&guard_suffix) {
            saw_guard = true;
        } else if is_loopback
            && sys_suffix
                .as_deref()
                .is_some_and(|suffix| ep.ends_with(suffix))
        {
            saw_sys = true;
        } else if is_loopback {
            saw_local_relay = true;
        } else {
            saw_public = true;
        }
    }

    if saw_public && !has_tun {
        return (AppPathKind::DirectPhysical, true);
    }
    if saw_guard {
        return (AppPathKind::GuardProxy, false);
    }
    if saw_sys {
        return (AppPathKind::SystemProxy, false);
    }
    if saw_public && has_tun {
        return (AppPathKind::Tun, false);
    }
    if saw_local_relay {
        return (AppPathKind::LocalRelay, false);
    }
    (AppPathKind::Idle, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_macos_scutil_proxy_output() {
        let sample = r#"
<dictionary> {
  HTTPEnable : 1
  HTTPPort : 7890
  HTTPProxy : 127.0.0.1
  HTTPSEnable : 1
  HTTPSPort : 7890
  HTTPSProxy : 127.0.0.1
  SOCKSEnable : 1
  SOCKSPort : 7890
  SOCKSProxy : 127.0.0.1
}
"#;
        let info = parse_scutil_proxy(sample);
        assert_eq!(info.https_proxy.as_deref(), Some("http://127.0.0.1:7890"));
        assert_eq!(
            info.socks_proxy.as_deref(),
            Some("socks5h://127.0.0.1:7890")
        );
        assert_eq!(info.primary_port, Some(7890));
        assert_eq!(
            info.preferred_proxy_url_excluding(Some("127.0.0.1:7890")),
            None
        );
        assert_eq!(
            info.preferred_proxy_url_excluding(Some("127.0.0.1:18443"))
                .as_deref(),
            Some("http://127.0.0.1:7890")
        );
    }

    #[test]
    fn parses_route_get_and_detects_direct_leak() {
        let sample = "   route to: 160.79.104.10\n    gateway: 198.18.0.1\n  interface: utun4\n";
        let (iface, gw) = parse_route_get(sample);
        assert_eq!(iface.as_deref(), Some("utun4"));
        assert_eq!(gw.as_deref(), Some("198.18.0.1"));

        let (kind, leak) =
            classify_app_path(&["160.79.104.10:443".into()], 18443, Some(7890), false);
        assert_eq!(kind, AppPathKind::DirectPhysical);
        assert!(leak);

        let (kind2, leak2) =
            classify_app_path(&["127.0.0.1:18443".into()], 18443, Some(7890), false);
        assert_eq!(kind2, AppPathKind::GuardProxy);
        assert!(!leak2);
    }

    #[test]
    fn distinguishes_claude_code_cli_from_claude_desktop_bundle() {
        let cli_rule = AppRule {
            name: "Claude Code".into(),
            process_patterns: vec!["claude".into()],
            action: tacet_core::config::AppAction::Freeze,
            enabled: true,
        };
        let desktop_rule = AppRule {
            name: "Claude Desktop".into(),
            process_patterns: vec!["Claude".into(), "Claude Helper".into()],
            action: tacet_core::config::AppAction::Freeze,
            enabled: true,
        };

        assert!(matches_app_rule(&cli_rule, "/Users/me/.local/bin/claude"));
        assert!(matches_app_rule(&cli_rule, "claude"));
        assert!(!matches_app_rule(
            &cli_rule,
            "/Applications/Claude.app/Contents/MacOS/Claude"
        ));

        assert!(!matches_app_rule(
            &desktop_rule,
            "/Users/me/.local/bin/claude"
        ));
        assert!(!matches_app_rule(&desktop_rule, "claude"));
        assert!(matches_app_rule(
            &desktop_rule,
            "/Applications/Claude.app/Contents/MacOS/Claude"
        ));
        assert!(matches_app_rule(
            &desktop_rule,
            "/Applications/Claude.app/Contents/Frameworks/Claude Helper.app/Contents/MacOS/Claude Helper"
        ));
    }
}
