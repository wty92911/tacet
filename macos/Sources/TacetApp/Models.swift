import Foundation

enum GuardStatus: String, Codable, Sendable {
    case allowed
    case allowedWithRisk = "allowed_with_risk"
    case blocked
    case checking
    case disabled

    var emoji: String {
        switch self {
        case .allowed: return "🟢"
        case .allowedWithRisk: return "🟡"
        case .blocked: return "🔴"
        case .checking: return "⚪"
        case .disabled: return "⚫"
        }
    }

    var label: String {
        switch self {
        case .allowed: return "正常"
        case .allowedWithRisk: return "有变化"
        case .blocked: return "已阻断"
        case .checking: return "检测中"
        case .disabled: return "已关闭"
        }
    }
}

struct TransportMode: Codable, Sendable, Equatable {
    let kind: String
    let tunIface: String?
    let proxyAddr: String?
    let iface: String?

    enum CodingKeys: String, CodingKey {
        case kind
        case tunIface = "tun_iface"
        case proxyAddr = "proxy_addr"
        case iface
    }

    var displayLabel: String {
        switch kind {
        case "tun_and_proxy":
            let port = proxyAddr?.split(separator: ":").last.map { ":\($0)" } ?? ""
            return "\(tunIface ?? "tun") · \(port.isEmpty ? "代理" : port)"
        case "pure_tun":
            return "TUN · \(tunIface ?? "?")"
        case "system_proxy":
            let port = proxyAddr?.split(separator: ":").last.map { ":\($0)" } ?? (proxyAddr ?? "?")
            return "代理 · \(port)"
        case "explicit_proxy":
            return "指定代理 · \(proxyAddr ?? "?")"
        case "direct_physical":
            return "物理直连 · \(iface ?? "?")"
        default:
            return "未知"
        }
    }
}

struct Ipv6Egress: Codable, Sendable, Equatable {
    let ip: String
    let country: String?
    let asn: String?
    let isp: String?
}

struct EgressSnapshot: Codable, Sendable, Identifiable, Equatable {
    var id: String { "\(checkedAt)-\(exitIp)" }
    let checkedAt: String
    let exitIp: String
    let country: String
    let region: String?
    let city: String?
    let asn: String?
    let isp: String?
    let colo: String?
    let ipv6: Ipv6Egress?
    let transport: TransportMode
    let generalExitIp: String?
    let generalCountry: String?
    let probeLatencyMs: UInt64

    enum CodingKeys: String, CodingKey {
        case checkedAt = "checked_at"
        case exitIp = "exit_ip"
        case country, region, city, asn, isp, colo, ipv6, transport
        case generalExitIp = "general_exit_ip"
        case generalCountry = "general_country"
        case probeLatencyMs = "probe_latency_ms"
    }

    var locationLabel: String {
        switch (city, region) {
        case let (c?, r?) where !c.isEmpty && !r.isEmpty:
            return "\(country) · \(c), \(r)"
        case let (_, r?) where !r.isEmpty:
            return "\(country) · \(r)"
        default:
            return country
        }
    }
}

struct NotificationPayload: Codable, Sendable, Equatable {
    let dedupKey: String
    let priority: String
    let title: String
    let body: String

    enum CodingKeys: String, CodingKey {
        case dedupKey = "dedup_key"
        case priority, title, body
    }
}

struct NotificationRecord: Codable, Sendable, Equatable {
    let seq: UInt64
    let payload: NotificationPayload
}

struct DaemonStatusSnapshot: Codable, Sendable, Equatable {
    let status: GuardStatus
    let blockReasonText: String?
    let currentEgress: EgressSnapshot?
    let lastIpChangeAt: String?
    let lastCheckAt: String?
    let activeTunnels: Int
    let blockedRequestsTotal: UInt64
    let pfAnchorActive: Bool
    let proxyListenAddr: String
    let lockedIp: String?
    let awaitingManualRecovery: Bool
    let protectionEnabled: Bool
    let latestNotification: NotificationRecord?

    enum CodingKeys: String, CodingKey {
        case status
        case blockReasonText = "block_reason_text"
        case currentEgress = "current_egress"
        case lastIpChangeAt = "last_ip_change_at"
        case lastCheckAt = "last_check_at"
        case activeTunnels = "active_tunnels"
        case blockedRequestsTotal = "blocked_requests_total"
        case pfAnchorActive = "pf_anchor_active"
        case proxyListenAddr = "proxy_listen_addr"
        case lockedIp = "locked_ip"
        case awaitingManualRecovery = "awaiting_manual_recovery"
        case protectionEnabled = "protection_enabled"
        case latestNotification = "latest_notification"
    }
}

struct AppConnectionReport: Codable, Sendable, Identifiable, Equatable {
    var id: String { appName }
    let appName: String
    let pids: [UInt32]
    let pathKind: String
    let remoteEndpoints: [String]
    let isDirectLeak: Bool
    let configuredAction: String
    let isFrozen: Bool

    enum CodingKeys: String, CodingKey {
        case appName = "app_name"
        case pids
        case pathKind = "path_kind"
        case remoteEndpoints = "remote_endpoints"
        case isDirectLeak = "is_direct_leak"
        case configuredAction = "configured_action"
        case isFrozen = "is_frozen"
    }

    var pathLabel: String {
        switch pathKind {
        case "guard_proxy": return "Guard Proxy"
        case "system_proxy": return "系统代理"
        case "local_relay": return "本机中转"
        case "tun": return "TUN 隧道"
        case "direct_physical": return "物理直连!"
        default: return "空闲"
        }
    }
}

struct GuardEvent: Codable, Sendable, Identifiable, Equatable {
    let id: Int64
    let timestamp: String
    let kind: String
    let severity: String
    let title: String
    let detail: String
    let affectedApps: [String]

    enum CodingKeys: String, CodingKey {
        case id, timestamp, kind, severity, title, detail
        case affectedApps = "affected_apps"
    }
}

struct AppRule: Codable, Sendable, Identifiable, Equatable {
    var id: String { name }
    var name: String
    var processPatterns: [String]
    var action: String
    var enabled: Bool

    enum CodingKeys: String, CodingKey {
        case name
        case processPatterns = "process_patterns"
        case action, enabled
    }
}

struct ProxyConfig: Codable, Sendable, Equatable {
    var listenAddr: String
    var upstreamProxy: String?
    var nonProtectedAction: String
    var maxStaleSecs: UInt64
    var verifyFreshnessSecs: UInt64

    enum CodingKeys: String, CodingKey {
        case listenAddr = "listen_addr"
        case upstreamProxy = "upstream_proxy"
        case nonProtectedAction = "non_protected_action"
        case maxStaleSecs = "max_stale_secs"
        case verifyFreshnessSecs = "verify_freshness_secs"
    }
}

struct PolicyConfig: Codable, Sendable, Equatable {
    var protectionEnabled: Bool
    var allowedCountries: [String]
    var allowedIps: [String]
    var allowedCidrs: [String]
    var lockedIp: String?
    var requireProxyOrTun: Bool
    var blockOnIpChange: Bool
    var blockOnIspChange: Bool
    var ipv6Consistency: String
    var autoRecover: Bool
    var pollIntervalSecs: UInt64
    var activeProbeIntervalSecs: UInt64
    var fastRetrySecs: UInt64
    var notificationDedupSecs: UInt64
    var serviceProfiles: [String]
    var extraProtectedDomains: [String]
    var apps: [AppRule]
    var proxy: ProxyConfig

    enum CodingKeys: String, CodingKey {
        case protectionEnabled = "protection_enabled"
        case allowedCountries = "allowed_countries"
        case allowedIps = "allowed_ips"
        case allowedCidrs = "allowed_cidrs"
        case lockedIp = "locked_ip"
        case requireProxyOrTun = "require_proxy_or_tun"
        case blockOnIpChange = "block_on_ip_change"
        case blockOnIspChange = "block_on_isp_change"
        case ipv6Consistency = "ipv6_consistency"
        case autoRecover = "auto_recover"
        case pollIntervalSecs = "poll_interval_secs"
        case activeProbeIntervalSecs = "active_probe_interval_secs"
        case fastRetrySecs = "fast_retry_secs"
        case notificationDedupSecs = "notification_dedup_secs"
        case serviceProfiles = "service_profiles"
        case extraProtectedDomains = "extra_protected_domains"
        case apps, proxy
    }
}
