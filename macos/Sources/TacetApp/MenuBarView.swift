import AppKit
import SwiftUI

struct MenuBarView: View {
    @Bindable var vm: TacetViewModel

    var body: some View {
        VStack(spacing: 0) {
            headerSection
            tabStrip
                .padding(.horizontal, 15)
                .padding(.bottom, 10)

            Group {
                switch vm.activeTab {
                case .overview:
                    OverviewTab(vm: vm)
                case .timeline:
                    TimelineTab(vm: vm)
                case .policy:
                    PolicyTab(vm: vm)
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)

            Rectangle()
                .fill(TacetTheme.border)
                .frame(height: 1)

            footerSection
        }
        .frame(width: 388, height: 560)
        .background(TacetTheme.canvas)
        .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 12, style: .continuous)
                .strokeBorder(TacetTheme.border, lineWidth: 1)
        )
        .foregroundStyle(TacetTheme.inkPrimary)
        .tint(TacetTheme.accent)
    }

    private var headerSection: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(alignment: .center, spacing: 9) {
                Circle()
                    .fill(TacetTheme.color(for: vm.currentGuardStatus))
                    .frame(width: 8, height: 8)

                Text("Tacet")
                    .font(TacetTheme.brandFont)
                    .foregroundStyle(TacetTheme.inkPrimary)

                Spacer()

                if vm.isBusy {
                    ProgressView()
                        .controlSize(.small)
                        .padding(.trailing, 4)
                }

                StatusPill(
                    text: vm.currentGuardStatus.label,
                    tint: TacetTheme.color(for: vm.currentGuardStatus)
                )
            }

            if let reason = vm.status?.blockReasonText {
                HStack(alignment: .top, spacing: 7) {
                    Image(systemName: "shield.slash")
                        .font(.system(size: 11.5))
                        .foregroundStyle(TacetTheme.statusBlocked)
                        .padding(.top, 1)
                    Text(reason)
                        .font(.system(size: 11.5, weight: .medium))
                        .foregroundStyle(TacetTheme.statusBlocked)
                        .fixedSize(horizontal: false, vertical: true)
                }
                .padding(.horizontal, 10)
                .padding(.vertical, 7)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(
                    TacetTheme.statusBlocked.opacity(0.07),
                    in: RoundedRectangle(cornerRadius: 8, style: .continuous)
                )
                .overlay(
                    RoundedRectangle(cornerRadius: 8, style: .continuous)
                        .strokeBorder(TacetTheme.statusBlocked.opacity(0.20), lineWidth: 0.8)
                )
            } else if let err = vm.errorMessage {
                HStack(spacing: 6) {
                    Image(systemName: "exclamationmark.triangle")
                        .font(.system(size: 11))
                        .foregroundStyle(TacetTheme.statusRisk)
                    Text(err)
                        .font(.system(size: 11.5))
                        .foregroundStyle(TacetTheme.statusRisk)
                        .lineLimit(2)
                }
                .padding(.horizontal, 10)
                .padding(.vertical, 6.5)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(
                    TacetTheme.statusRisk.opacity(0.08),
                    in: RoundedRectangle(cornerRadius: 8, style: .continuous)
                )
            }
        }
        .padding(.horizontal, 15)
        .padding(.top, 14)
        .padding(.bottom, 10)
    }

    private var tabStrip: some View {
        HStack(spacing: 3) {
            ForEach(PanelTab.allCases) { item in
                let selected = vm.activeTab == item
                Button {
                    vm.selectTab(item)
                } label: {
                    Text(item.rawValue)
                        .font(.system(size: 12, weight: selected ? .semibold : .regular))
                        .foregroundStyle(selected ? TacetTheme.inkPrimary : TacetTheme.inkSecondary)
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, 6)
                        .background {
                            if selected {
                                RoundedRectangle(cornerRadius: 6.5, style: .continuous)
                                    .fill(TacetTheme.surface)
                                    .overlay(
                                        RoundedRectangle(cornerRadius: 6.5, style: .continuous)
                                            .strokeBorder(TacetTheme.border, lineWidth: 0.8)
                                    )
                            }
                        }
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
            }
        }
        .padding(3)
        .background(
            TacetTheme.surfaceMuted,
            in: RoundedRectangle(cornerRadius: 9, style: .continuous)
        )
    }

    private var footerSection: some View {
        HStack(spacing: 10) {
            if let toast = vm.toastMessage {
                HStack(spacing: 5) {
                    Circle()
                        .fill(TacetTheme.statusAllowed)
                        .frame(width: 5.5, height: 5.5)
                    Text(toast)
                        .font(.system(size: 11.5, weight: .medium))
                        .foregroundStyle(TacetTheme.inkPrimary)
                }
            } else {
                Button {
                    vm.copyGuardProxyEnv()
                } label: {
                    HStack(spacing: 5) {
                        Image(systemName: "network")
                            .font(.system(size: 10))
                        Text(vm.status?.proxyListenAddr ?? "127.0.0.1:18443")
                            .font(.system(size: 11, design: .monospaced))
                        Image(systemName: "doc.on.doc")
                            .font(.system(size: 9))
                            .foregroundStyle(TacetTheme.inkTertiary)
                    }
                    .foregroundStyle(TacetTheme.inkSecondary)
                    .padding(.horizontal, 8)
                    .padding(.vertical, 3.5)
                    .background(TacetTheme.surfaceMuted, in: Capsule())
                    .contentShape(Capsule())
                }
                .buttonStyle(.plain)
                .help("复制代理环境变量")
            }

            Spacer()

            Button {
                NSApplication.shared.terminate(nil)
            } label: {
                Text("退出")
                    .font(.system(size: 11.5))
                    .foregroundStyle(TacetTheme.inkTertiary)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
        }
        .padding(.horizontal, 15)
        .padding(.vertical, 9)
        .background(TacetTheme.canvas)
    }
}

// MARK: - Overview Tab

private struct OverviewTab: View {
    @Bindable var vm: TacetViewModel
    @State private var showSetupGuide: Bool = false

    private var needsInterceptHint: Bool {
        guard !vm.setupHintDismissed else { return false }
        let anyViaGuard = vm.apps.contains { $0.pathKind == "guard_proxy" }
        let tunnels = vm.status?.activeTunnels ?? 0
        return !anyViaGuard && tunnels == 0 && !vm.claudeHookInstalled
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 10) {
                if needsInterceptHint {
                    VStack(alignment: .leading, spacing: 7) {
                        HStack(spacing: 6) {
                            Text("监测模式 · 可接入事前拦截")
                                .font(.system(size: 11.5, weight: .medium))
                                .foregroundStyle(TacetTheme.inkSecondary)
                            Spacer()
                            Button(showSetupGuide ? "收起" : "接入") {
                                showSetupGuide.toggle()
                            }
                            .font(.system(size: 11, weight: .medium))
                            .foregroundStyle(TacetTheme.accent)
                            .buttonStyle(.plain)
                            .contentShape(Rectangle())
                        }

                        if showSetupGuide {
                            HStack(spacing: 6) {
                                Button("安装 Claude Hook") {
                                    vm.installClaudeHook()
                                }
                                .buttonStyle(WarmOutlineButtonStyle())

                                Button("启动 Desktop") {
                                    vm.launchProtectedClaudeDesktop()
                                }
                                .buttonStyle(WarmOutlineButtonStyle())
                            }
                            Text("或将系统代理指向 127.0.0.1:18443（终端运行 `tacet setup`）")
                                .font(.system(size: 10.5))
                                .foregroundStyle(TacetTheme.inkTertiary)
                        }
                    }
                    .padding(.horizontal, 11)
                    .padding(.vertical, 8.5)
                    .background(
                        TacetTheme.surfaceMuted.opacity(0.75),
                        in: RoundedRectangle(cornerRadius: 9, style: .continuous)
                    )
                    .overlay(
                        RoundedRectangle(cornerRadius: 9, style: .continuous)
                            .strokeBorder(TacetTheme.border, lineWidth: 1)
                    )
                }

                if let st = vm.status, st.awaitingManualRecovery {
                    HStack(spacing: 10) {
                        Text("出口已恢复，等待手动放行")
                            .font(.system(size: 12, weight: .medium))
                            .foregroundStyle(TacetTheme.statusAllowed)
                        Spacer()
                        Button("放行") {
                            vm.manualRecover()
                        }
                        .buttonStyle(PrimaryEditorialButtonStyle())
                    }
                    .padding(11)
                    .background(
                        TacetTheme.statusAllowed.opacity(0.07),
                        in: RoundedRectangle(cornerRadius: 10, style: .continuous)
                    )
                    .overlay(
                        RoundedRectangle(cornerRadius: 10, style: .continuous)
                            .strokeBorder(TacetTheme.statusAllowed.opacity(0.22), lineWidth: 1)
                    )
                }

                // Hero Egress Card
                EditorialCard {
                    VStack(alignment: .leading, spacing: 10) {
                        HStack(alignment: .firstTextBaseline) {
                            Text("当前出口")
                                .font(TacetTheme.sectionTitleFont)
                                .foregroundStyle(TacetTheme.inkTertiary)
                            Spacer()
                            if let egress = vm.status?.currentEgress {
                                Text("\(egress.probeLatencyMs) ms")
                                    .font(.system(size: 10.5, design: .monospaced))
                                    .foregroundStyle(TacetTheme.inkTertiary)
                            }
                        }

                        if let egress = vm.status?.currentEgress {
                            HStack(alignment: .center, spacing: 8) {
                                Text(egress.exitIp)
                                    .font(TacetTheme.heroIpFont)
                                    .monospacedDigit()
                                    .foregroundStyle(TacetTheme.inkPrimary)
                                    .textSelection(.enabled)

                                Button {
                                    NSPasteboard.general.clearContents()
                                    NSPasteboard.general.setString(egress.exitIp, forType: .string)
                                } label: {
                                    Image(systemName: "doc.on.doc")
                                        .font(.system(size: 10.5))
                                        .foregroundStyle(TacetTheme.inkTertiary)
                                        .contentShape(Rectangle())
                                }
                                .buttonStyle(.plain)
                                .help("复制 IP")

                                Spacer()

                                Text(egress.colo.map { "\(egress.country) · \($0)" } ?? egress.country)
                                    .font(.system(size: 11, weight: .medium, design: .monospaced))
                                    .foregroundStyle(TacetTheme.inkSecondary)
                                    .padding(.horizontal, 8)
                                    .padding(.vertical, 3)
                                    .background(TacetTheme.surfaceMuted, in: Capsule())
                            }

                            Rectangle()
                                .fill(TacetTheme.border)
                                .frame(height: 1)

                            VStack(spacing: 6) {
                                MetaRow(label: "地区", value: egress.locationLabel)
                                MetaRow(
                                    label: "线路",
                                    value: [egress.asn, egress.isp].compactMap { $0 }.joined(separator: " · ")
                                )
                                MetaRow(label: "通道", value: egress.transport.displayLabel)
                                if let v6 = egress.ipv6 {
                                    MetaRow(label: "IPv6", value: "\(v6.ip) (\(v6.country ?? "?"))")
                                }
                                if let genIp = egress.generalExitIp, genIp != egress.exitIp {
                                    MetaRow(
                                        label: "分流",
                                        value: "通用 \(genIp) (\(egress.generalCountry ?? "?"))",
                                        highlight: TacetTheme.statusRisk
                                    )
                                }
                                if let locked = vm.status?.lockedIp {
                                    MetaRow(label: "锁定", value: locked, highlight: TacetTheme.accent)
                                }
                            }
                        } else {
                            HStack(spacing: 8) {
                                ProgressView().controlSize(.small)
                                Text("正在校验出口...")
                                    .font(TacetTheme.bodyFont)
                                    .foregroundStyle(TacetTheme.inkSecondary)
                            }
                            .padding(.vertical, 6)
                        }
                    }
                }

                // Action Bar
                HStack(spacing: 8) {
                    Button {
                        vm.triggerRecheck(trigger: "manual_ui")
                    } label: {
                        HStack(spacing: 5) {
                            Image(systemName: "arrow.clockwise")
                                .font(.system(size: 10.5, weight: .medium))
                            Text("重检")
                        }
                    }
                    .buttonStyle(PrimaryEditorialButtonStyle())

                    Button {
                        vm.toggleLockCurrentIp()
                    } label: {
                        HStack(spacing: 5) {
                            Image(systemName: vm.status?.lockedIp == nil ? "lock" : "lock.open")
                                .font(.system(size: 10.5))
                            Text(vm.status?.lockedIp == nil ? "锁定" : "解锁")
                        }
                    }
                    .buttonStyle(WarmOutlineButtonStyle())

                    Spacer()

                    Button {
                        vm.toggleProtection()
                    } label: {
                        Text(vm.status?.protectionEnabled == true ? "暂停" : "开启")
                    }
                    .buttonStyle(WarmOutlineButtonStyle())
                }

                // Live Metrics Strip
                HStack(spacing: 10) {
                    StatTile(
                        title: "活跃隧道",
                        value: "\(vm.status?.activeTunnels ?? 0)"
                    )
                    StatTile(
                        title: "已拦截",
                        value: "\(vm.status?.blockedRequestsTotal ?? 0)",
                        accent: (vm.status?.blockedRequestsTotal ?? 0) > 0 ? TacetTheme.statusBlocked : nil
                    )
                }

                // Per-App Outbound Path Card
                EditorialCard {
                    VStack(alignment: .leading, spacing: 8) {
                        Text("应用链路")
                            .font(TacetTheme.sectionTitleFont)
                            .foregroundStyle(TacetTheme.inkTertiary)

                        if vm.apps.isEmpty {
                            Text("无运行中的受保护应用")
                                .font(.system(size: 12))
                                .foregroundStyle(TacetTheme.inkSecondary)
                        } else {
                            VStack(spacing: 7) {
                                ForEach(vm.apps) { app in
                                    HStack(spacing: 8) {
                                        Circle()
                                            .fill(appDotColor(app))
                                            .frame(width: 6, height: 6)
                                        Text(app.appName)
                                            .font(.system(size: 12, weight: .medium))
                                            .foregroundStyle(TacetTheme.inkPrimary)
                                        if !app.pids.isEmpty {
                                            Text("\(app.pids.count)")
                                                .font(.system(size: 10, design: .monospaced))
                                                .foregroundStyle(TacetTheme.inkTertiary)
                                                .padding(.horizontal, 5)
                                                .padding(.vertical, 1)
                                                .background(TacetTheme.surfaceMuted, in: Capsule())
                                        }
                                        Spacer()
                                        if app.isFrozen {
                                            Text("挂起")
                                                .font(.system(size: 10, weight: .medium))
                                                .foregroundStyle(TacetTheme.statusRisk)
                                                .padding(.horizontal, 6)
                                                .padding(.vertical, 1.5)
                                                .background(TacetTheme.statusRisk.opacity(0.10), in: Capsule())
                                        }
                                        Text(app.pathLabel)
                                            .font(.system(size: 11))
                                            .foregroundStyle(
                                                app.isDirectLeak
                                                    ? TacetTheme.statusBlocked
                                                    : TacetTheme.inkSecondary
                                            )
                                    }
                                }
                            }
                        }
                    }
                }
            }
            .padding(.horizontal, 15)
            .padding(.bottom, 12)
        }
    }

    private func appDotColor(_ app: AppConnectionReport) -> Color {
        if app.isDirectLeak { return TacetTheme.statusBlocked }
        if app.isFrozen { return TacetTheme.statusRisk }
        if app.pathKind == "idle" { return TacetTheme.inkTertiary.opacity(0.45) }
        return TacetTheme.statusAllowed
    }
}

// MARK: - Timeline Tab (Stability & Transitions — Zero Routine Noise)

private struct EgressSegment: Identifiable {
    let id: String
    let ip: String
    let country: String
    let isp: String?
    let startIso: String
    let endIso: String
    let isCurrent: Bool
    let sampleCount: Int
}

private struct TimelineTab: View {
    @Bindable var vm: TacetViewModel

    /// Only real network transitions (IP jump, ISP jump, block, recovery) — strips routine recheck noise.
    private var significantEvents: [GuardEvent] {
        vm.events.filter { ev in
            switch ev.kind {
            case "ip_changed", "isp_changed", "blocked", "recovered", "app_frozen":
                return true
            default:
                return false
            }
        }
    }

    /// Collapses consecutive identical `(exitIp, country)` records into clean time segments.
    private var segments: [EgressSegment] {
        // `vm.history` is newest-first.
        var result: [EgressSegment] = []
        for item in vm.history {
            if let last = result.last, last.ip == item.exitIp && last.country == item.country {
                let updated = EgressSegment(
                    id: last.id,
                    ip: last.ip,
                    country: last.country,
                    isp: last.isp ?? item.isp,
                    startIso: item.checkedAt,
                    endIso: last.endIso,
                    isCurrent: last.isCurrent,
                    sampleCount: last.sampleCount + 1
                )
                result[result.count - 1] = updated
            } else {
                result.append(EgressSegment(
                    id: "\(item.checkedAt)-\(item.exitIp)",
                    ip: item.exitIp,
                    country: item.country,
                    isp: item.isp,
                    startIso: item.checkedAt,
                    endIso: item.checkedAt,
                    isCurrent: result.isEmpty,
                    sampleCount: 1
                ))
            }
        }
        return result
    }

    private var ipJumpCount: Int {
        max(0, segments.count - 1)
    }

    private var blockCount: Int {
        significantEvents.filter { $0.kind == "blocked" }.count
    }

    private var stableDurationLabel: String {
        guard let current = segments.first,
              let start = parseIsoDate(current.startIso)
        else { return "—" }
        let secs = max(0, Int(Date().timeIntervalSince(start)))
        if secs < 60 { return "<1m" }
        let mins = secs / 60
        if mins < 60 { return "\(mins)m" }
        let hours = mins / 60
        let remMins = mins % 60
        return remMins == 0 ? "\(hours)h" : "\(hours)h \(remMins)m"
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 10) {
                // Stability Summary Strip
                HStack(spacing: 8) {
                    StatTile(title: "当前稳定", value: stableDurationLabel, accent: TacetTheme.statusAllowed)
                    StatTile(
                        title: "IP 跳变",
                        value: "\(ipJumpCount)",
                        accent: ipJumpCount > 0 ? TacetTheme.statusRisk : nil
                    )
                    StatTile(
                        title: "触发阻断",
                        value: "\(blockCount)",
                        accent: blockCount > 0 ? TacetTheme.statusBlocked : nil
                    )
                }

                // Collapsed Egress Segments
                EditorialCard {
                    VStack(alignment: .leading, spacing: 9) {
                        Text("出口区段")
                            .font(TacetTheme.sectionTitleFont)
                            .foregroundStyle(TacetTheme.inkTertiary)

                        if segments.isEmpty {
                            Text("尚无出口记录")
                                .font(.system(size: 12))
                                .foregroundStyle(TacetTheme.inkSecondary)
                        } else {
                            VStack(spacing: 8) {
                                ForEach(segments.prefix(8)) { seg in
                                    HStack(spacing: 8) {
                                        Circle()
                                            .fill(seg.isCurrent ? TacetTheme.statusAllowed : TacetTheme.inkTertiary.opacity(0.4))
                                            .frame(width: 6, height: 6)
                                        Text(seg.ip)
                                            .font(TacetTheme.monoSmallFont)
                                            .monospacedDigit()
                                            .foregroundStyle(TacetTheme.inkPrimary)
                                        Text(seg.country)
                                            .font(.system(size: 10, weight: .medium, design: .monospaced))
                                            .foregroundStyle(TacetTheme.inkSecondary)
                                            .padding(.horizontal, 5.5)
                                            .padding(.vertical, 1.5)
                                            .background(TacetTheme.surfaceMuted, in: Capsule())
                                        Spacer()
                                        Text(segmentRangeLabel(seg))
                                            .font(.system(size: 10.5, design: .monospaced))
                                            .foregroundStyle(TacetTheme.inkTertiary)
                                    }
                                }
                            }
                        }
                    }
                }

                // Significant Network Jumps & Blocks Only
                EditorialCard {
                    VStack(alignment: .leading, spacing: 9) {
                        Text("跳变与阻断")
                            .font(TacetTheme.sectionTitleFont)
                            .foregroundStyle(TacetTheme.inkTertiary)

                        if significantEvents.isEmpty {
                            HStack(spacing: 6) {
                                Circle()
                                    .fill(TacetTheme.statusAllowed)
                                    .frame(width: 6, height: 6)
                                Text("近期无跳变或异常，链路稳定")
                                    .font(.system(size: 12))
                                    .foregroundStyle(TacetTheme.inkSecondary)
                            }
                        } else {
                            VStack(spacing: 7) {
                                ForEach(significantEvents.prefix(12)) { ev in
                                    VStack(alignment: .leading, spacing: 2.5) {
                                        HStack(alignment: .firstTextBaseline) {
                                            Circle()
                                                .fill(eventColor(ev.kind))
                                                .frame(width: 5.5, height: 5.5)
                                            Text(shortEventTitle(ev.kind))
                                                .font(.system(size: 12, weight: .medium))
                                                .foregroundStyle(TacetTheme.inkPrimary)
                                            Spacer()
                                            Text(formatIso(ev.timestamp))
                                                .font(.system(size: 10.5, design: .monospaced))
                                                .foregroundStyle(TacetTheme.inkTertiary)
                                        }
                                        Text(ev.detail)
                                            .font(.system(size: 11))
                                            .foregroundStyle(TacetTheme.inkSecondary)
                                            .padding(.leading, 11)
                                            .lineLimit(2)
                                    }
                                    .padding(8)
                                    .frame(maxWidth: .infinity, alignment: .leading)
                                    .background(
                                        TacetTheme.surfaceMuted.opacity(0.6),
                                        in: RoundedRectangle(cornerRadius: 7, style: .continuous)
                                    )
                                }
                            }
                        }
                    }
                }
            }
            .padding(.horizontal, 15)
            .padding(.bottom, 12)
        }
    }

    private func segmentRangeLabel(_ seg: EgressSegment) -> String {
        let start = formatShortHm(seg.startIso)
        if seg.isCurrent {
            return "\(start) – 至今"
        }
        return "\(start) – \(formatShortHm(seg.endIso))"
    }

    private func shortEventTitle(_ kind: String) -> String {
        switch kind {
        case "ip_changed": return "IP 跳变"
        case "isp_changed": return "运营商变化"
        case "blocked": return "触发阻断"
        case "recovered": return "恢复放行"
        case "app_frozen": return "应用已挂起"
        default: return "状态变化"
        }
    }

    private func eventColor(_ kind: String) -> Color {
        switch kind {
        case "blocked": return TacetTheme.statusBlocked
        case "ip_changed", "isp_changed", "app_frozen": return TacetTheme.statusRisk
        default: return TacetTheme.statusAllowed
        }
    }
}

// MARK: - Policy Tab

private struct PolicyTab: View {
    @Bindable var vm: TacetViewModel
    @State private var countriesText: String = ""
    @State private var cidrsText: String = ""
    @State private var lockedIpText: String = ""
    @State private var requireProxyOrTun: Bool = true
    @State private var blockOnIpChange: Bool = false
    @State private var blockOnIspChange: Bool = false
    @State private var autoRecover: Bool = true
    @State private var protectGemini: Bool = false
    @State private var ipv6Consistency: String = "strict"
    @State private var verifyFreshnessSecs: Int = 0
    @State private var loaded: Bool = false

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 10) {
                EditorialCard {
                    VStack(alignment: .leading, spacing: 9) {
                        Text("允许范围")
                            .font(TacetTheme.sectionTitleFont)
                            .foregroundStyle(TacetTheme.inkTertiary)

                        PolicyField(title: "允许地区", placeholder: "US,JP,SG", text: $countriesText)
                        PolicyField(title: "CIDR 白名单", placeholder: "留空按地区校验", text: $cidrsText)
                        PolicyField(title: "锁定 IP", placeholder: "留空不锁定", text: $lockedIpText)
                    }
                }

                EditorialCard {
                    VStack(alignment: .leading, spacing: 9) {
                        Text("拦截规则")
                            .font(TacetTheme.sectionTitleFont)
                            .foregroundStyle(TacetTheme.inkTertiary)

                        Toggle("禁止物理直连", isOn: $requireProxyOrTun)
                            .font(.system(size: 12))
                        Toggle("IP 跳变即阻断", isOn: $blockOnIpChange)
                            .font(.system(size: 12))
                        Toggle("运营商变化阻断", isOn: $blockOnIspChange)
                            .font(.system(size: 12))
                        Toggle("恢复后自动放行", isOn: $autoRecover)
                            .font(.system(size: 12))
                        Toggle("同时保护 Gemini / Antigravity", isOn: $protectGemini)
                            .font(.system(size: 12))

                        Rectangle()
                            .fill(TacetTheme.border)
                            .frame(height: 1)

                        HStack {
                            Text("IPv6 校验")
                                .font(.system(size: 12))
                            Spacer()
                            Picker("", selection: $ipv6Consistency) {
                                Text("严格").tag("strict")
                                Text("告警").tag("warn")
                                Text("忽略").tag("ignore")
                            }
                            .labelsHidden()
                            .frame(width: 92)
                        }

                        HStack {
                            Text("建连现验")
                                .font(.system(size: 12))
                            Text(verifyFreshnessSecs == 0 ? "每次" : "\(verifyFreshnessSecs)s")
                                .font(.system(size: 10.5, design: .monospaced))
                                .foregroundStyle(TacetTheme.inkTertiary)
                            Spacer()
                            Stepper("", value: $verifyFreshnessSecs, in: 0...60)
                                .labelsHidden()
                        }
                    }
                }

                Button {
                    applyChanges()
                } label: {
                    Text("保存并重检")
                        .frame(maxWidth: .infinity)
                }
                .buttonStyle(PrimaryEditorialButtonStyle())
            }
            .padding(.horizontal, 15)
            .padding(.bottom, 12)
            .onAppear {
                syncFromPolicy()
            }
            .onChange(of: vm.policy) { _, _ in
                loaded = false
                syncFromPolicy()
            }
        }
    }

    private func syncFromPolicy() {
        guard !loaded, let pol = vm.policy else { return }
        loaded = true
        countriesText = pol.allowedCountries.joined(separator: ",")
        cidrsText = pol.allowedCidrs.joined(separator: ",")
        lockedIpText = pol.lockedIp ?? ""
        requireProxyOrTun = pol.requireProxyOrTun
        blockOnIpChange = pol.blockOnIpChange
        blockOnIspChange = pol.blockOnIspChange
        autoRecover = pol.autoRecover
        protectGemini = pol.serviceProfiles.contains("gemini")
        ipv6Consistency = pol.ipv6Consistency
        verifyFreshnessSecs = Int(pol.proxy.verifyFreshnessSecs)
    }

    private func applyChanges() {
        guard var pol = vm.policy else { return }
        pol.allowedCountries = countriesText
            .split(separator: ",")
            .map { $0.trimmingCharacters(in: .whitespacesAndNewlines).uppercased() }
            .filter { !$0.isEmpty }
        pol.allowedCidrs = cidrsText
            .split(separator: ",")
            .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
            .filter { !$0.isEmpty }
        let trimmedLock = lockedIpText.trimmingCharacters(in: .whitespacesAndNewlines)
        pol.lockedIp = trimmedLock.isEmpty ? nil : trimmedLock
        pol.requireProxyOrTun = requireProxyOrTun
        pol.blockOnIpChange = blockOnIpChange
        pol.blockOnIspChange = blockOnIspChange
        pol.autoRecover = autoRecover
        var profiles = pol.serviceProfiles.filter { $0 != "gemini" }
        if !profiles.contains("claude") { profiles.insert("claude", at: 0) }
        if protectGemini { profiles.append("gemini") }
        pol.serviceProfiles = profiles
        pol.ipv6Consistency = ipv6Consistency
        pol.proxy.verifyFreshnessSecs = UInt64(max(0, verifyFreshnessSecs))
        vm.savePolicy(pol)
    }
}

// MARK: - Small Reusable Editorial Views

private struct MetaRow: View {
    let label: String
    let value: String
    var highlight: Color? = nil

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Text(label)
                .font(.system(size: 11.5))
                .foregroundStyle(TacetTheme.inkTertiary)
                .frame(width: 40, alignment: .leading)
            Text(value)
                .font(.system(size: 12, weight: highlight != nil ? .medium : .regular))
                .foregroundStyle(highlight ?? TacetTheme.inkPrimary)
                .textSelection(.enabled)
                .lineLimit(1)
                .truncationMode(.tail)
            Spacer(minLength: 0)
        }
    }
}

private struct StatTile: View {
    let title: String
    let value: String
    var accent: Color? = nil

    var body: some View {
        VStack(alignment: .leading, spacing: 2.5) {
            Text(title)
                .font(.system(size: 10.5))
                .foregroundStyle(TacetTheme.inkTertiary)
            Text(value)
                .font(.system(size: 15, weight: .semibold, design: .monospaced))
                .monospacedDigit()
                .foregroundStyle(accent ?? TacetTheme.inkPrimary)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, 11)
        .padding(.vertical, 8)
        .background(TacetTheme.surface)
        .clipShape(RoundedRectangle(cornerRadius: 9, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 9, style: .continuous)
                .strokeBorder(TacetTheme.border, lineWidth: 1)
        )
    }
}

private struct PolicyField: View {
    let title: String
    let placeholder: String
    @Binding var text: String

    var body: some View {
        HStack(spacing: 10) {
            Text(title)
                .font(.system(size: 11.5))
                .foregroundStyle(TacetTheme.inkSecondary)
                .frame(width: 72, alignment: .leading)
            TextField(placeholder, text: $text)
                .textFieldStyle(.plain)
                .font(TacetTheme.monoSmallFont)
                .padding(.horizontal, 8)
                .padding(.vertical, 5.5)
                .background(
                    TacetTheme.surfaceMuted,
                    in: RoundedRectangle(cornerRadius: 6.5, style: .continuous)
                )
                .overlay(
                    RoundedRectangle(cornerRadius: 6.5, style: .continuous)
                        .strokeBorder(TacetTheme.border, lineWidth: 1)
                )
        }
    }
}

private func parseIsoDate(_ iso: String) -> Date? {
    let fmt = ISO8601DateFormatter()
    fmt.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
    return fmt.date(from: iso) ?? ISO8601DateFormatter().date(from: iso)
}

private func formatIso(_ iso: String) -> String {
    guard let date = parseIsoDate(iso) else { return String(iso.prefix(19)) }
    let out = DateFormatter()
    out.dateFormat = "HH:mm:ss"
    return out.string(from: date)
}

private func formatShortHm(_ iso: String) -> String {
    guard let date = parseIsoDate(iso) else { return String(iso.prefix(16)) }
    let out = DateFormatter()
    out.dateFormat = "HH:mm"
    return out.string(from: date)
}
