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
        .frame(width: 388, height: 576)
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

                VStack(alignment: .leading, spacing: 1) {
                    Text("Tacet")
                        .font(TacetTheme.brandFont)
                        .foregroundStyle(TacetTheme.inkPrimary)
                    Text("Claude Network Guard")
                        .font(.system(size: 10.5, weight: .regular))
                        .foregroundStyle(TacetTheme.inkTertiary)
                }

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
                .padding(.vertical, 7.5)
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
                .padding(.vertical, 7)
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
                }
                .buttonStyle(.plain)
                .help("点击复制 Guard Proxy 环境变量")
            }

            Spacer()

            Button {
                NSApplication.shared.terminate(nil)
            } label: {
                Text("退出")
                    .font(.system(size: 11.5))
                    .foregroundStyle(TacetTheme.inkTertiary)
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
                    VStack(alignment: .leading, spacing: 8) {
                        HStack(spacing: 6) {
                            Image(systemName: "info.circle")
                                .font(.system(size: 11))
                                .foregroundStyle(TacetTheme.inkSecondary)
                            Text("当前为监测模式 · 1 步开启发包前 0 字节拦截")
                                .font(.system(size: 11.5, weight: .medium))
                                .foregroundStyle(TacetTheme.inkPrimary)
                            Spacer()
                            Button(showSetupGuide ? "收起" : "展开") {
                                showSetupGuide.toggle()
                            }
                            .font(.system(size: 11, weight: .medium))
                            .foregroundStyle(TacetTheme.accent)
                            .buttonStyle(.plain)
                        }

                        if showSetupGuide {
                            Text("任选其一即可在请求发出前拦截，避免异常流量先发出去：")
                                .font(.system(size: 11))
                                .foregroundStyle(TacetTheme.inkSecondary)

                            HStack(spacing: 6) {
                                Button("安装 Claude Code Hook") {
                                    vm.installClaudeHook()
                                }
                                .buttonStyle(WarmOutlineButtonStyle())

                                Button("受保护启动 Desktop") {
                                    vm.launchProtectedClaudeDesktop()
                                }
                                .buttonStyle(WarmOutlineButtonStyle())
                            }

                            Text("或将系统代理/浏览器指向 127.0.0.1:18443（终端运行 `tacet setup` 查看完整三选一）")
                                .font(.system(size: 10.5))
                                .foregroundStyle(TacetTheme.inkTertiary)
                        }
                    }
                    .padding(10)
                    .background(
                        TacetTheme.surfaceMuted.opacity(0.8),
                        in: RoundedRectangle(cornerRadius: 9, style: .continuous)
                    )
                    .overlay(
                        RoundedRectangle(cornerRadius: 9, style: .continuous)
                            .strokeBorder(TacetTheme.border, lineWidth: 1)
                    )
                }

                if let st = vm.status, st.awaitingManualRecovery {
                    HStack(spacing: 10) {
                        VStack(alignment: .leading, spacing: 2) {
                            Text("出口已恢复合规")
                                .font(.system(size: 12, weight: .semibold))
                                .foregroundStyle(TacetTheme.statusAllowed)
                            Text("当前为手动恢复模式，确认后解除阻断。")
                                .font(.system(size: 11))
                                .foregroundStyle(TacetTheme.inkSecondary)
                        }
                        Spacer()
                        Button("解除阻断") {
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
                    VStack(alignment: .leading, spacing: 11) {
                        HStack(alignment: .firstTextBaseline) {
                            Text("CLAUDE 真实出口")
                                .font(TacetTheme.sectionTitleFont)
                                .tracking(0.5)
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
                                }
                                .buttonStyle(.plain)
                                .help("复制出口 IP")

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

                            VStack(spacing: 6.5) {
                                MetaRow(label: "地区", value: egress.locationLabel)
                                MetaRow(
                                    label: "运营商",
                                    value: "\(egress.isp ?? "未知")\(egress.asn.map { " (\($0))" } ?? "")"
                                )
                                MetaRow(label: "传输链路", value: egress.transport.displayLabel)
                                if let v6 = egress.ipv6 {
                                    MetaRow(
                                        label: "IPv6 出口",
                                        value: "\(v6.ip) (\(v6.country ?? "?"))"
                                    )
                                } else {
                                    MetaRow(label: "IPv6 出口", value: "已关闭 / 不可达")
                                }
                                if let genIp = egress.generalExitIp, genIp != egress.exitIp {
                                    MetaRow(
                                        label: "分流对比",
                                        value: "通用出口 \(genIp) (\(egress.generalCountry ?? "?"))",
                                        highlight: TacetTheme.statusRisk
                                    )
                                }
                                if let locked = vm.status?.lockedIp {
                                    MetaRow(
                                        label: "锁定 IP",
                                        value: locked,
                                        highlight: TacetTheme.accent
                                    )
                                }
                                if let changed = vm.status?.lastIpChangeAt {
                                    MetaRow(label: "上次漂移", value: formatIso(changed))
                                }
                            }
                        } else {
                            HStack(spacing: 8) {
                                ProgressView().controlSize(.small)
                                Text("正在确认 Claude 端到端真实出口...")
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
                            Text("立即重检")
                        }
                    }
                    .buttonStyle(PrimaryEditorialButtonStyle())

                    Button {
                        vm.toggleLockCurrentIp()
                    } label: {
                        HStack(spacing: 5) {
                            Image(systemName: vm.status?.lockedIp == nil ? "lock" : "lock.open")
                                .font(.system(size: 10.5))
                            Text(vm.status?.lockedIp == nil ? "锁定 IP" : "解锁 IP")
                        }
                    }
                    .buttonStyle(WarmOutlineButtonStyle())

                    Spacer()

                    Button {
                        vm.toggleProtection()
                    } label: {
                        Text(vm.status?.protectionEnabled == true ? "暂停保护" : "开启保护")
                    }
                    .buttonStyle(WarmOutlineButtonStyle())
                }

                // Live Metrics Strip
                HStack(spacing: 10) {
                    StatTile(
                        title: "活跃受保护隧道",
                        value: "\(vm.status?.activeTunnels ?? 0)"
                    )
                    StatTile(
                        title: "累计拦截请求",
                        value: "\(vm.status?.blockedRequestsTotal ?? 0)",
                        accent: (vm.status?.blockedRequestsTotal ?? 0) > 0 ? TacetTheme.statusBlocked : nil
                    )
                }

                // Per-App Outbound Path Card
                EditorialCard {
                    VStack(alignment: .leading, spacing: 9) {
                        Text("受保护应用实时链路")
                            .font(TacetTheme.sectionTitleFont)
                            .tracking(0.5)
                            .foregroundStyle(TacetTheme.inkTertiary)

                        if vm.apps.isEmpty {
                            Text("暂未检测到运行中的受保护应用")
                                .font(.system(size: 12))
                                .foregroundStyle(TacetTheme.inkSecondary)
                        } else {
                            VStack(spacing: 7.5) {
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
                                            Text("已挂起")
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

// MARK: - Timeline Tab

private struct TimelineTab: View {
    @Bindable var vm: TacetViewModel

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 10) {
                EditorialCard {
                    VStack(alignment: .leading, spacing: 9) {
                        Text("异常与防护事件")
                            .font(TacetTheme.sectionTitleFont)
                            .tracking(0.5)
                            .foregroundStyle(TacetTheme.inkTertiary)

                        if vm.events.isEmpty {
                            Text("当前暂无异常或状态变更事件")
                                .font(.system(size: 12))
                                .foregroundStyle(TacetTheme.inkSecondary)
                        } else {
                            VStack(spacing: 7) {
                                ForEach(vm.events.prefix(12)) { ev in
                                    VStack(alignment: .leading, spacing: 3) {
                                        HStack(alignment: .firstTextBaseline) {
                                            Circle()
                                                .fill(eventColor(ev.severity))
                                                .frame(width: 5.5, height: 5.5)
                                            Text(ev.title)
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
                                    }
                                    .padding(8.5)
                                    .frame(maxWidth: .infinity, alignment: .leading)
                                    .background(
                                        TacetTheme.surfaceMuted.opacity(0.65),
                                        in: RoundedRectangle(cornerRadius: 7.5, style: .continuous)
                                    )
                                }
                            }
                        }
                    }
                }

                EditorialCard {
                    VStack(alignment: .leading, spacing: 9) {
                        Text("出口 IP 历史记录")
                            .font(TacetTheme.sectionTitleFont)
                            .tracking(0.5)
                            .foregroundStyle(TacetTheme.inkTertiary)

                        if vm.history.isEmpty {
                            Text("尚无出口探测记录")
                                .font(.system(size: 12))
                                .foregroundStyle(TacetTheme.inkSecondary)
                        } else {
                            VStack(spacing: 6.5) {
                                ForEach(vm.history.prefix(10)) { item in
                                    HStack(spacing: 8) {
                                        Text(item.exitIp)
                                            .font(TacetTheme.monoSmallFont)
                                            .monospacedDigit()
                                            .foregroundStyle(TacetTheme.inkPrimary)
                                        Text(item.country)
                                            .font(.system(size: 10.5, weight: .medium, design: .monospaced))
                                            .foregroundStyle(TacetTheme.inkSecondary)
                                            .padding(.horizontal, 6)
                                            .padding(.vertical, 1.5)
                                            .background(TacetTheme.surfaceMuted, in: Capsule())
                                        Spacer()
                                        Text(formatIso(item.checkedAt))
                                            .font(.system(size: 10.5, design: .monospaced))
                                            .foregroundStyle(TacetTheme.inkTertiary)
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

    private func eventColor(_ severity: String) -> Color {
        switch severity {
        case "critical": return TacetTheme.statusBlocked
        case "warning": return TacetTheme.statusRisk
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
    @State private var ipv6Consistency: String = "strict"
    @State private var verifyFreshnessSecs: Int = 5
    @State private var loaded: Bool = false

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 10) {
                EditorialCard {
                    VStack(alignment: .leading, spacing: 9) {
                        Text("出口白名单")
                            .font(TacetTheme.sectionTitleFont)
                            .tracking(0.5)
                            .foregroundStyle(TacetTheme.inkTertiary)

                        PolicyField(title: "允许的国家代码（逗号分隔）", placeholder: "US,JP,SG", text: $countriesText)
                        PolicyField(title: "CIDR 白名单（留空按国家校验）", placeholder: "209.95.132.0/24", text: $cidrsText)
                        PolicyField(title: "锁定指定出口 IP（可选）", placeholder: "留空表示不锁定", text: $lockedIpText)
                    }
                }

                EditorialCard {
                    VStack(alignment: .leading, spacing: 9) {
                        Text("应用层兜底与秒断策略")
                            .font(TacetTheme.sectionTitleFont)
                            .tracking(0.5)
                            .foregroundStyle(TacetTheme.inkTertiary)

                        Toggle("禁止物理网卡直连（要求代理或 TUN）", isOn: $requireProxyOrTun)
                            .font(.system(size: 12))
                        Toggle("零容忍 IP 漂移（出口变化立即秒断）", isOn: $blockOnIpChange)
                            .font(.system(size: 12))
                        Toggle("运营商 / ASN 变更时直接阻断", isOn: $blockOnIspChange)
                            .font(.system(size: 12))
                        Toggle("出口恢复合规后自动放行", isOn: $autoRecover)
                            .font(.system(size: 12))

                        Rectangle()
                            .fill(TacetTheme.border)
                            .frame(height: 1)

                        HStack {
                            Text("IPv6 出口一致性")
                                .font(.system(size: 12))
                            Spacer()
                            Picker("", selection: $ipv6Consistency) {
                                Text("严格阻断").tag("strict")
                                Text("仅告警").tag("warn")
                                Text("忽略").tag("ignore")
                            }
                            .labelsHidden()
                            .frame(width: 108)
                        }

                        HStack {
                            VStack(alignment: .leading, spacing: 1) {
                                Text("建连前现验窗口")
                                    .font(.system(size: 12))
                                Text("设为 0s 即每次新建连接零缓存现验")
                                    .font(.system(size: 10.5))
                                    .foregroundStyle(TacetTheme.inkTertiary)
                            }
                            Spacer()
                            Stepper("\(verifyFreshnessSecs)s", value: $verifyFreshnessSecs, in: 0...60)
                                .font(.system(size: 12, design: .monospaced))
                        }
                    }
                }

                Button {
                    applyChanges()
                } label: {
                    Text("保存策略并立即重检")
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
                .frame(width: 60, alignment: .leading)
            Text(value)
                .font(.system(size: 12, weight: highlight != nil ? .medium : .regular))
                .foregroundStyle(highlight ?? TacetTheme.inkPrimary)
                .textSelection(.enabled)
                .lineLimit(2)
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
                .font(.system(size: 15.5, weight: .semibold, design: .monospaced))
                .monospacedDigit()
                .foregroundStyle(accent ?? TacetTheme.inkPrimary)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, 12)
        .padding(.vertical, 8.5)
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
        VStack(alignment: .leading, spacing: 4) {
            Text(title)
                .font(.system(size: 11.5))
                .foregroundStyle(TacetTheme.inkSecondary)
            TextField(placeholder, text: $text)
                .textFieldStyle(.plain)
                .font(TacetTheme.monoSmallFont)
                .padding(.horizontal, 9)
                .padding(.vertical, 6)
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

private func formatIso(_ iso: String) -> String {
    let fmt = ISO8601DateFormatter()
    fmt.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
    let date = fmt.date(from: iso) ?? ISO8601DateFormatter().date(from: iso)
    guard let date else { return String(iso.prefix(19)) }
    let out = DateFormatter()
    out.dateFormat = "HH:mm:ss"
    return out.string(from: date)
}
