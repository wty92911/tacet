use ipnet::IpNet;
use serde::{Deserialize, Serialize};
use std::net::IpAddr;

pub const DEFAULT_PF_ANCHOR: &str = "com.tacet.guard";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PfMode {
    /// Healthy state: allow protected destinations only through TUN interfaces;
    /// drop any accidental direct leak over physical interfaces (`en0`, `en1`, etc.).
    AllowViaTunnelOnly,
    /// Blocked / Checking state: drop all outbound packets to protected destinations everywhere.
    BlockAllProtected,
    /// Protection disabled: empty anchor (flush all rules).
    Disabled,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PfRenderInput {
    pub anchor_name: String,
    pub mode: PfMode,
    pub protected_v4: Vec<IpNet>,
    pub protected_v6: Vec<IpNet>,
    pub tunnel_interfaces: Vec<String>,
    pub allow_ipv6_via_tunnel: bool,
}

impl PfRenderInput {
    pub fn is_safe_public_target(net: &IpNet) -> bool {
        match net.addr() {
            IpAddr::V4(v4) => {
                // Never block loopback, RFC1918 private, link-local, CGNAT/Tailscale, or Clash fake-ip 198.18.0.0/15.
                let oct = v4.octets();
                if v4.is_loopback() || v4.is_private() || v4.is_link_local() || v4.is_unspecified()
                {
                    return false;
                }
                if oct[0] == 100 && (64..=127).contains(&oct[1]) {
                    return false;
                }
                if oct[0] == 198 && (oct[1] == 18 || oct[1] == 19) {
                    return false;
                }
                true
            }
            IpAddr::V6(v6) => {
                let seg0 = v6.segments()[0];
                // Exclude loopback, unspecified, link-local (fe80::/10), ULA (fc00::/7).
                !(v6.is_loopback()
                    || v6.is_unspecified()
                    || (seg0 & 0xffc0) == 0xfe80
                    || (seg0 & 0xfe00) == 0xfc00)
            }
        }
    }
}

/// Renders deterministic macOS `pf` rules scoped strictly to the isolated anchor `com.tacet.guard`.
/// Never modifies `/etc/pf.conf`.
pub fn render_anchor_rules(input: &PfRenderInput) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "# Tacet managed PF anchor: {}\n# Mode: {:?}\n# Do NOT edit /etc/pf.conf; flush with: sudo pfctl -a {} -F all\n\n",
        input.anchor_name, input.mode, input.anchor_name
    ));

    if input.mode == PfMode::Disabled {
        out.push_str("# Protection disabled — no active block rules.\n");
        return out;
    }

    let v4_list: Vec<String> = input
        .protected_v4
        .iter()
        .filter(|n| matches!(n, IpNet::V4(_)) && PfRenderInput::is_safe_public_target(n))
        .map(ToString::to_string)
        .collect();
    let v6_list: Vec<String> = input
        .protected_v6
        .iter()
        .filter(|n| matches!(n, IpNet::V6(_)) && PfRenderInput::is_safe_public_target(n))
        .map(ToString::to_string)
        .collect();

    if !v4_list.is_empty() {
        out.push_str(&format!(
            "table <tacet_protected_v4> const {{ {} }}\n",
            v4_list.join(", ")
        ));
    }
    if !v6_list.is_empty() {
        out.push_str(&format!(
            "table <tacet_protected_v6> const {{ {} }}\n",
            v6_list.join(", ")
        ));
    }
    out.push('\n');

    match input.mode {
        PfMode::Disabled => {}
        PfMode::BlockAllProtected => {
            if !v4_list.is_empty() {
                out.push_str(
                    "block drop out quick inet proto { tcp, udp } to <tacet_protected_v4>\n",
                );
            }
            if !v6_list.is_empty() {
                out.push_str(
                    "block drop out quick inet6 proto { tcp, udp } to <tacet_protected_v6>\n",
                );
            }
        }
        PfMode::AllowViaTunnelOnly => {
            let safe_tuns: Vec<&str> = input
                .tunnel_interfaces
                .iter()
                .map(String::as_str)
                .filter(|iface| {
                    iface.starts_with("utun")
                        && iface.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                })
                .collect();

            if !v4_list.is_empty() {
                for tun in &safe_tuns {
                    out.push_str(&format!(
                        "pass out quick on {tun} inet proto {{ tcp, udp }} to <tacet_protected_v4> keep state\n"
                    ));
                }
                // Block direct physical leaks on all non-loopback interfaces.
                out.push_str(
                    "block drop out quick on ! lo0 inet proto { tcp, udp } to <tacet_protected_v4>\n",
                );
            }

            if !v6_list.is_empty() {
                if input.allow_ipv6_via_tunnel {
                    for tun in &safe_tuns {
                        out.push_str(&format!(
                            "pass out quick on {tun} inet6 proto {{ tcp, udp }} to <tacet_protected_v6> keep state\n"
                        ));
                    }
                }
                out.push_str(
                    "block drop out quick on ! lo0 inet6 proto { tcp, udp } to <tacet_protected_v6>\n",
                );
            }
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_out_fake_ip_and_private_ranges() {
        let fake_ip: IpNet = "198.18.0.1/32".parse().unwrap_or_default();
        let private_ip: IpNet = "10.78.142.1/32".parse().unwrap_or_default();
        let tailscale_ip: IpNet = "100.86.34.60/32".parse().unwrap_or_default();
        let anthropic_v4: IpNet = "160.79.104.0/23".parse().unwrap_or_default();
        let anthropic_v6: IpNet = "2607:6bc0::/32".parse().unwrap_or_default();

        assert!(!PfRenderInput::is_safe_public_target(&fake_ip));
        assert!(!PfRenderInput::is_safe_public_target(&private_ip));
        assert!(!PfRenderInput::is_safe_public_target(&tailscale_ip));
        assert!(PfRenderInput::is_safe_public_target(&anthropic_v4));
        assert!(PfRenderInput::is_safe_public_target(&anthropic_v6));
    }

    #[test]
    fn renders_tunnel_only_and_full_block_rules() {
        let anthropic_v4: IpNet = "160.79.104.0/23".parse().unwrap_or_default();
        let anthropic_v6: IpNet = "2607:6bc0::/32".parse().unwrap_or_default();

        let healthy = render_anchor_rules(&PfRenderInput {
            anchor_name: DEFAULT_PF_ANCHOR.into(),
            mode: PfMode::AllowViaTunnelOnly,
            protected_v4: vec![anthropic_v4],
            protected_v6: vec![anthropic_v6],
            tunnel_interfaces: vec!["utun4".into()],
            allow_ipv6_via_tunnel: false,
        });
        assert!(healthy.contains("pass out quick on utun4 inet"));
        assert!(healthy.contains("block drop out quick on ! lo0 inet"));
        assert!(!healthy.contains("pass out quick on utun4 inet6"));

        let blocked = render_anchor_rules(&PfRenderInput {
            anchor_name: DEFAULT_PF_ANCHOR.into(),
            mode: PfMode::BlockAllProtected,
            protected_v4: vec![anthropic_v4],
            protected_v6: vec![anthropic_v6],
            tunnel_interfaces: vec!["utun4".into()],
            allow_ipv6_via_tunnel: false,
        });
        assert!(
            blocked
                .contains("block drop out quick inet proto { tcp, udp } to <tacet_protected_v4>")
        );
        assert!(!blocked.contains("pass out quick"));
    }
}
