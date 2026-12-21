import AppKit
import Foundation
import Network
import Observation

enum PanelTab: String, CaseIterable, Identifiable, Sendable {
    case overview = "状态"
    case timeline = "时间线"
    case policy = "策略"
    var id: String { rawValue }
}

@MainActor
@Observable
final class TacetViewModel {
    var status: DaemonStatusSnapshot?
    var policy: PolicyConfig?
    var apps: [AppConnectionReport] = []
    var events: [GuardEvent] = []
    var history: [EgressSnapshot] = []
    var errorMessage: String?
    var isBusy: Bool = false
    var toastMessage: String?
    var activeTab: PanelTab = .overview
    var claudeHookInstalled: Bool = false
    var setupHintDismissed: Bool = false

    private let client = IpcClient()
    private var pollTask: Task<Void, Never>?
    private let pathMonitor = NWPathMonitor()
    private let monitorQueue = DispatchQueue(label: "io.github.wty92911.tacet.nwpath")
    private var lastPathSignature: String?
    private var wakeObserver: NSObjectProtocol?
    private var sleepObserver: NSObjectProtocol?
    private var lastDeliveredNotifSeq: UInt64 = 0
    private var isPanelVisible: Bool = false
    private var tickCount: Int = 0
    var onStatusChange: ((GuardStatus) -> Void)?

    var currentGuardStatus: GuardStatus {
        status?.status ?? .checking
    }

    init() {
        startLifecycleHooks()
        startPolling()
    }

    func setPanelVisible(_ visible: Bool) {
        isPanelVisible = visible
        if visible {
            refreshHookInstalledFlag()
            Task {
                await refreshStatusOnly()
                await refreshForTab(activeTab)
            }
        }
    }

    func refreshHookInstalledFlag() {
        let home = FileManager.default.homeDirectoryForCurrentUser.path
        let path = "\(home)/.claude/settings.json"
        if let raw = try? String(contentsOfFile: path, encoding: .utf8) {
            claudeHookInstalled = raw.contains("tacet") && raw.contains("hook-check")
        } else {
            claudeHookInstalled = false
        }
    }

    func installClaudeHook() {
        isBusy = true
        Task {
            let ok = await Task.detached { () -> Bool in
                Self.runBundledCli(["hook", "install"])
            }.value
            await MainActor.run {
                self.isBusy = false
                self.refreshHookInstalledFlag()
                self.showToast(ok ? "已安装 Claude Code 事前门禁 Hook" : "安装 Hook 失败，请运行 tacet hook install")
            }
        }
    }

    func launchProtectedClaudeDesktop() {
        isBusy = true
        Task {
            let ok = await Task.detached { () -> Bool in
                Self.runBundledCli(["launch", "claude-desktop"])
            }.value
            await MainActor.run {
                self.isBusy = false
                self.showToast(ok ? "已通过 Guard Proxy 启动 Claude Desktop" : "未找到 Claude Desktop 或出口未通过校验")
            }
        }
    }

    private nonisolated static func runBundledCli(_ args: [String]) -> Bool {
        let bundleBin = Bundle.main.bundleURL.appendingPathComponent("Contents/MacOS/tacet").path
        let homeBin = "\(FileManager.default.homeDirectoryForCurrentUser.path)/.local/bin/tacet"
        let exePath = FileManager.default.isExecutableFile(atPath: bundleBin) ? bundleBin : homeBin
        guard FileManager.default.isExecutableFile(atPath: exePath) else { return false }
        let proc = Process()
        proc.executableURL = URL(fileURLWithPath: exePath)
        proc.arguments = args
        proc.standardOutput = FileHandle.nullDevice
        proc.standardError = FileHandle.nullDevice
        do {
            try proc.run()
            proc.waitUntilExit()
            return proc.terminationStatus == 0
        } catch {
            return false
        }
    }

    func selectTab(_ tab: PanelTab) {
        guard activeTab != tab else { return }
        activeTab = tab
        Task {
            await refreshForTab(tab)
        }
    }

    private func startLifecycleHooks() {
        let nc = NSWorkspace.shared.notificationCenter
        sleepObserver = nc.addObserver(
            forName: NSWorkspace.willSleepNotification,
            object: nil,
            queue: .main
        ) { [weak self] _ in
            Task { @MainActor [weak self] in
                self?.triggerRecheck(trigger: "macos_will_sleep")
            }
        }
        wakeObserver = nc.addObserver(
            forName: NSWorkspace.didWakeNotification,
            object: nil,
            queue: .main
        ) { [weak self] _ in
            Task { @MainActor [weak self] in
                self?.triggerRecheck(trigger: "macos_did_wake")
            }
        }

        pathMonitor.pathUpdateHandler = { [weak self] path in
            let ifaces = path.availableInterfaces.map { "\($0.name):\($0.type)" }.sorted().joined(separator: ",")
            let sig = "\(path.status)|\(ifaces)"
            Task { @MainActor [weak self] in
                guard let self else { return }
                if let prev = self.lastPathSignature, prev != sig {
                    self.triggerRecheck(trigger: "nw_path_change")
                }
                self.lastPathSignature = sig
            }
        }
        pathMonitor.start(queue: monitorQueue)
    }

    private func startPolling() {
        pollTask = Task { [weak self] in
            guard let self else { return }
            var attemptedAutostart = false
            while !Task.isCancelled {
                let ok = await self.refreshStatusOnly()
                if !ok && !attemptedAutostart {
                    attemptedAutostart = true
                    DaemonLauncher.startBundledDaemonIfNeeded()
                    try? await Task.sleep(for: .milliseconds(900))
                    continue
                }
                self.tickCount &+= 1
                // Only run heavier secondary IPC queries (like lsof / SQLite) when panel is open,
                // and throttle them so UI clicks remain 100% instant.
                if ok && self.isPanelVisible && self.tickCount % 3 == 0 {
                    await self.refreshForTab(self.activeTab)
                }
                let sleepSecs: Int = self.isPanelVisible ? 2 : 3
                try? await Task.sleep(for: .seconds(sleepSecs))
            }
        }
    }

    /// Ultra-lightweight pure-memory status poll (microseconds on daemon side, zero lsof).
    @discardableResult
    func refreshStatusOnly() async -> Bool {
        let ipc = client
        let result = await Task.detached(priority: .utility) { () -> Result<DaemonStatusSnapshot, Error> in
            do {
                return .success(try ipc.fetchStatus())
            } catch {
                return .failure(error)
            }
        }.value

        switch result {
        case let .success(st):
            applyStatus(st)
            return true
        case let .failure(err):
            if self.errorMessage != err.localizedDescription {
                self.errorMessage = err.localizedDescription
            }
            return false
        }
    }

    /// Refreshes only the secondary data needed by the currently selected tab.
    func refreshForTab(_ tab: PanelTab) async {
        let ipc = client
        switch tab {
        case .overview:
            let fetched = await Task.detached(priority: .utility) {
                try? ipc.fetchApps()
            }.value
            if let fetched, self.apps != fetched {
                self.apps = fetched
            }
        case .timeline:
            let fetched = await Task.detached(priority: .utility) {
                let evs = try? ipc.fetchEvents(limit: 80)
                let hist = try? ipc.fetchHistory(limit: 200)
                return (evs, hist)
            }.value
            if let evs = fetched.0, self.events != evs {
                self.events = evs
            }
            if let hist = fetched.1, self.history != hist {
                self.history = hist
            }
        case .policy:
            if self.policy == nil {
                let pol = await Task.detached(priority: .utility) {
                    try? ipc.fetchPolicy()
                }.value
                if let pol, self.policy != pol {
                    self.policy = pol
                }
            }
        }
    }

    private func applyStatus(_ st: DaemonStatusSnapshot) {
        let prevStatus = self.status?.status
        if self.status != st {
            self.status = st
        }
        if self.errorMessage != nil {
            self.errorMessage = nil
        }
        if prevStatus != st.status {
            self.onStatusChange?(st.status)
        }
        if let notif = st.latestNotification, notif.seq > self.lastDeliveredNotifSeq {
            self.lastDeliveredNotifSeq = notif.seq
            NotificationManager.shared.post(
                title: notif.payload.title,
                body: notif.payload.body,
                priority: notif.payload.priority,
                identifier: "tacet-\(notif.seq)"
            )
        }
    }

    func triggerRecheck(trigger: String = "manual_ui") {
        let ipc = client
        isBusy = true
        Task {
            let res = await Task.detached {
                try ipc.triggerRecheck(trigger: trigger)
            }.result
            await MainActor.run {
                self.isBusy = false
                switch res {
                case let .success(st):
                    self.applyStatus(st)
                case let .failure(e):
                    self.errorMessage = e.localizedDescription
                }
            }
        }
    }

    func toggleProtection() {
        let next = !(status?.protectionEnabled ?? true)
        let ipc = client
        isBusy = true
        Task {
            let res = await Task.detached {
                try ipc.setProtection(enabled: next)
            }.result
            await MainActor.run {
                self.isBusy = false
                switch res {
                case let .success(st):
                    self.applyStatus(st)
                    self.showToast(next ? "已开启保护" : "已暂停保护")
                case let .failure(e):
                    self.errorMessage = e.localizedDescription
                }
            }
        }
    }

    func toggleLockCurrentIp() {
        let isLocked = status?.lockedIp != nil
        let ipc = client
        isBusy = true
        Task {
            let res = await Task.detached { () -> Result<DaemonStatusSnapshot, Error> in
                do {
                    if isLocked {
                        try ipc.unlockIp()
                    } else {
                        try ipc.lockCurrentIp()
                    }
                    return .success(try ipc.fetchStatus())
                } catch {
                    return .failure(error)
                }
            }.value
            await MainActor.run {
                self.isBusy = false
                switch res {
                case let .success(st):
                    self.applyStatus(st)
                    self.policy = nil
                    self.showToast(isLocked ? "已解除 IP 锁定" : "已锁定当前出口 IP")
                case let .failure(e):
                    self.errorMessage = e.localizedDescription
                }
            }
        }
    }

    func manualRecover() {
        let ipc = client
        isBusy = true
        Task {
            let res = await Task.detached {
                try ipc.manualRecover()
            }.result
            await MainActor.run {
                self.isBusy = false
                if case let .success(st) = res {
                    self.applyStatus(st)
                    self.showToast("已解除网络阻断")
                }
            }
        }
    }

    func savePolicy(_ updated: PolicyConfig) {
        let ipc = client
        isBusy = true
        Task {
            let res = await Task.detached {
                try ipc.updatePolicy(updated)
            }.result
            await MainActor.run {
                self.isBusy = false
                switch res {
                case let .success(st):
                    self.applyStatus(st)
                    self.policy = updated
                    self.showToast("策略已保存并触发重检")
                case let .failure(e):
                    self.errorMessage = e.localizedDescription
                }
            }
        }
    }

    func copyGuardProxyEnv() {
        let addr = status?.proxyListenAddr ?? "127.0.0.1:18443"
        let cmd = "export HTTPS_PROXY=http://\(addr) HTTP_PROXY=http://\(addr) ALL_PROXY=http://\(addr) NO_PROXY=127.0.0.1,localhost,::1"
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(cmd, forType: .string)
        showToast("已复制 Guard Proxy 环境变量")
    }

    private func showToast(_ msg: String) {
        toastMessage = msg
        Task {
            try? await Task.sleep(for: .seconds(2.2))
            if self.toastMessage == msg {
                self.toastMessage = nil
            }
        }
    }
}
