import AppKit
import SwiftUI

enum PanelTab: String, CaseIterable, Identifiable {
    case overview = "状态"
    case timeline = "历史"
    case policy = "策略"
    var id: String { rawValue }
}

struct MenuBarView: View {
    @Bindable var vm: TacetViewModel
    @State private var tab: PanelTab = .overview

    var body: some View {
        VStack(spacing: 0) {
            headerBar
            Divider()

            Picker("", selection: $tab) {
                ForEach(PanelTab.allCases) { item in
                    Text(item.rawValue).tag(item)
                }
            }
            .pickerStyle(.segmented)
            .padding(.horizontal, 12)
            .padding(.vertical, 8)

            Group {
                switch tab {
                case .overview:
                    OverviewTab(vm: vm)
                case .timeline:
                    TimelineTab(vm: vm)
                case .policy:
                    PolicyTab(vm: vm)
                }
            }
            .frame(maxHeight: 420)

            Divider()
            footerBar
        }
        .frame(width: 380)
    }

    private var headerBar: some View {
        HStack(spacing: 10) {
            Circle()
                .fill(statusColor(vm.currentGuardStatus))
                .frame(width: 11, height: 11)
            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 6) {
                    Text("Tacet")
                        .font(.headline)
                    Text(vm.currentGuardStatus.label)
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                }
                if let reason = vm.status?.blockReasonText {
                    Text(reason)
                        .font(.caption)
                        .foregroundStyle(.red)
                        .lineLimit(2)
                } else if let err = vm.errorMessage {
                    Text(err)
                        .font(.caption)
                        .foregroundStyle(.orange)
                        .lineLimit(2)
                }
            }
            Spacer()
            if vm.isBusy {
                ProgressView()
                    .controlSize(.small)
            }
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 10)
    }

    private var footerBar: some View {
        HStack(spacing: 8) {
            if let toast = vm.toastMessage {
                Text(toast)
                    .font(.caption)
                    .foregroundStyle(.secondary)
            } else {
                Text("Guard Proxy: \(vm.status?.proxyListenAddr ?? "127.0.0.1:18443")")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            Spacer()
            Button("复制代理") {
                vm.copyGuardProxyEnv()
            }
            .buttonStyle(.borderless)
            .font(.caption)

            Button("退出") {
                NSApplication.shared.terminate(nil)
            }
            .buttonStyle(.borderless)
            .font(.caption)
            .foregroundStyle(.secondary)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
    }

    private func statusColor(_ st: GuardStatus) -> Color {
        switch st {
        case .allowed: return .green
        case .allowedWithRisk: return .yellow
        case .blocked: return .red
        case .checking: return .gray
        case .disabled: return .primary.opacity(0.45)
        }
    }
}

private struct OverviewTab: View {
    @Bindable var vm: TacetViewModel

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 10) {
                if let st = vm.status, st.awaitingManualRecovery {
                    HStack {
                        Text("出口已通过校验，等待手动解除阻断")
                            .font(.caption)
                        Spacer()
                        Button("立即恢复") {
                            vm.manualRecover()
                        }
                        .buttonStyle(.borderedProminent)
                        .controlSize(.small)
                    }
                    .padding(8)
                    .background(.green.opacity(0.12), in: RoundedRectangle(cornerRadius: 8))
                }

                // Egress details card
                VStack(alignment: .leading, spacing: 6) {
                    Text("Claude 真实出口")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(.secondary)

                    if let egress = vm.status?.currentEgress {
                        InfoRow(label: "出口 IP", value: egress.exitIp + (egress.colo.map { " (\($0))" } ?? ""))
                        InfoRow(label: "地区", value: egress.locationLabel)
                        InfoRow(
                            label: "运营商 / ASN",
                            value: "\(egress.isp ?? "未知") (\(egress.asn ?? "-"))"
                        )
                        InfoRow(label: "链路", value: egress.transport.displayLabel)
                        if let v6 = egress.ipv6 {
                            InfoRow(
                                label: "IPv6 出口",
                                value: "\(v6.ip) (\(v6.country ?? "?"))"
                            )
                        } else {
                            InfoRow(label: "IPv6 出口", value: "已关闭 / 不可达（安全）")
                        }
                        if let genIp = egress.generalExitIp, genIp != egress.exitIp {
                            InfoRow(
                                label: "通用出口",
                                value: "\(genIp) (\(egress.generalCountry ?? "?")) · 分流差异"
                            )
                        }
                        InfoRow(label: "探测耗时", value: "\(egress.probeLatencyMs) ms")
                    } else {
                        Text("正在等待首次端到端出口校验...")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }

                    if let locked = vm.status?.lockedIp {
                        InfoRow(label: "锁定 IP", value: locked)
                    }
                    if let changed = vm.status?.lastIpChangeAt {
                        InfoRow(label: "上次变 IP", value: formatIso(changed))
                    }
                    InfoRow(
                        label: "隧道与拦截",
                        value: "活跃 \(vm.status?.activeTunnels ?? 0) · 累计拦截 \(vm.status?.blockedRequestsTotal ?? 0)"
                    )
                }
                .padding(10)
                .background(.quaternary.opacity(0.45), in: RoundedRectangle(cornerRadius: 8))

                // Quick actions
                HStack(spacing: 8) {
                    Button("重新检测") {
                        vm.triggerRecheck(trigger: "manual_ui")
                    }
                    .buttonStyle(.borderedProminent)
                    .controlSize(.small)

                    Button(vm.status?.lockedIp == nil ? "锁定当前 IP" : "解除锁定") {
                        vm.toggleLockCurrentIp()
                    }
                    .buttonStyle(.bordered)
                    .controlSize(.small)

                    Spacer()

                    Button(vm.status?.protectionEnabled == true ? "暂停保护" : "开启保护") {
                        vm.toggleProtection()
                    }
                    .buttonStyle(.bordered)
                    .controlSize(.small)
                }

                // Per-app network path inspection
                VStack(alignment: .leading, spacing: 6) {
                    Text("受保护应用实时链路")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(.secondary)

                    if vm.apps.isEmpty {
                        Text("暂无活跃受保护应用")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    } else {
                        ForEach(vm.apps) { app in
                            HStack {
                                Text(app.appName)
                                    .font(.caption.weight(.medium))
                                Spacer()
                                if app.isFrozen {
                                    Text("已挂起")
                                        .font(.caption2)
                                        .padding(.horizontal, 5)
                                        .padding(.vertical, 2)
                                        .background(.orange.opacity(0.2), in: Capsule())
                                }
                                Text(app.pathLabel)
                                    .font(.caption2)
                                    .foregroundStyle(app.isDirectLeak ? .red : .secondary)
                            }
                        }
                    }
                }
                .padding(10)
                .background(.quaternary.opacity(0.45), in: RoundedRectangle(cornerRadius: 8))
            }
            .padding(.horizontal, 12)
            .padding(.bottom, 10)
        }
    }
}

private struct TimelineTab: View {
    @Bindable var vm: TacetViewModel

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 10) {
                Text("最近事件")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.secondary)

                if vm.events.isEmpty {
                    Text("暂无异常或状态变更事件")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                } else {
                    ForEach(vm.events.prefix(12)) { ev in
                        VStack(alignment: .leading, spacing: 2) {
                            HStack {
                                Text(ev.title)
                                    .font(.caption.weight(.semibold))
                                Spacer()
                                Text(formatIso(ev.timestamp))
                                    .font(.caption2)
                                    .foregroundStyle(.secondary)
                            }
                            Text(ev.detail)
                                .font(.caption2)
                                .foregroundStyle(.secondary)
                        }
                        .padding(8)
                        .background(.quaternary.opacity(0.35), in: RoundedRectangle(cornerRadius: 6))
                    }
                }

                Text("出口历史")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.secondary)
                    .padding(.top, 4)

                ForEach(vm.history.prefix(10)) { item in
                    HStack {
                        Text(item.exitIp)
                            .font(.caption.monospaced())
                        Text(item.country)
                            .font(.caption2)
                            .padding(.horizontal, 4)
                            .background(.secondary.opacity(0.15), in: RoundedRectangle(cornerRadius: 4))
                        Spacer()
                        Text(formatIso(item.checkedAt))
                            .font(.caption2)
                            .foregroundStyle(.secondary)
                    }
                }
            }
            .padding(.horizontal, 12)
            .padding(.bottom, 10)
        }
    }
}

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
                VStack(alignment: .leading, spacing: 4) {
                    Text("允许的国家代码（逗号分隔，如 US,JP,SG）")
                        .font(.caption)
                    TextField("US,JP,SG", text: $countriesText)
                        .textFieldStyle(.roundedBorder)
                        .font(.caption.monospaced())
                }

                VStack(alignment: .leading, spacing: 4) {
                    Text("允许的 CIDR 白名单（留空则按国家校验）")
                        .font(.caption)
                    TextField("209.95.132.0/24", text: $cidrsText)
                        .textFieldStyle(.roundedBorder)
                        .font(.caption.monospaced())
                }

                VStack(alignment: .leading, spacing: 4) {
                    Text("锁定出口 IP（可选）")
                        .font(.caption)
                    TextField("留空表示不锁定", text: $lockedIpText)
                        .textFieldStyle(.roundedBorder)
                        .font(.caption.monospaced())
                }

                Toggle("禁止物理网卡直连（要求代理或 TUN）", isOn: $requireProxyOrTun)
                    .font(.caption)
                Toggle("零容忍 IP 漂移（出口变化即秒断）", isOn: $blockOnIpChange)
                    .font(.caption)
                Toggle("运营商变化时直接阻断", isOn: $blockOnIspChange)
                    .font(.caption)
                Toggle("网络恢复正常后自动放行", isOn: $autoRecover)
                    .font(.caption)

                HStack {
                    Text("IPv6 一致性")
                        .font(.caption)
                    Spacer()
                    Picker("", selection: $ipv6Consistency) {
                        Text("严格阻断").tag("strict")
                        Text("仅告警").tag("warn")
                        Text("忽略").tag("ignore")
                    }
                    .labelsHidden()
                    .frame(width: 110)
                }

                HStack {
                    Text("建连前现验窗口（0 = 每次建连现验）")
                        .font(.caption)
                    Spacer()
                    Stepper("\(verifyFreshnessSecs)s", value: $verifyFreshnessSecs, in: 0...60)
                        .font(.caption.monospaced())
                }

                Button("保存策略并立即重检") {
                    applyChanges()
                }
                .buttonStyle(.borderedProminent)
                .controlSize(.small)
                .frame(maxWidth: .infinity)
            }
            .padding(.horizontal, 12)
            .padding(.bottom, 10)
            .onAppear {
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

private struct InfoRow: View {
    let label: String
    let value: String

    var body: some View {
        HStack(alignment: .firstTextBaseline) {
            Text(label)
                .font(.caption)
                .foregroundStyle(.secondary)
                .frame(width: 78, alignment: .leading)
            Text(value)
                .font(.caption.monospaced())
                .textSelection(.enabled)
            Spacer(minLength: 0)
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
