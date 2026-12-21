import AppKit
import Foundation
import Network
import Observation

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

    private let client = IpcClient()
    private var pollTask: Task<Void, Never>?
    private let pathMonitor = NWPathMonitor()
    private let monitorQueue = DispatchQueue(label: "io.github.wty92911.tacet.nwpath")
    private var lastPathSignature: String?
    private var wakeObserver: NSObjectProtocol?
    private var sleepObserver: NSObjectProtocol?
    private var lastDeliveredNotifSeq: UInt64 = 0
    var onStatusChange: ((GuardStatus) -> Void)?

    var currentGuardStatus: GuardStatus {
        status?.status ?? .checking
    }

    init() {
        startLifecycleHooks()
        startPolling()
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
                let ok = await self.refreshAll()
                if !ok && !attemptedAutostart {
                    attemptedAutostart = true
                    DaemonLauncher.startBundledDaemonIfNeeded()
                    try? await Task.sleep(for: .milliseconds(900))
                    continue
                }
                try? await Task.sleep(for: .seconds(2))
            }
        }
    }

    @discardableResult
    func refreshAll() async -> Bool {
        let ipc = client
        let result = await Task.detached(priority: .utility) { () -> Result<
            (DaemonStatusSnapshot, [AppConnectionReport], [GuardEvent], [EgressSnapshot], PolicyConfig?),
            Error
        > in
            do {
                let st = try ipc.fetchStatus()
                let apps = (try? ipc.fetchApps()) ?? []
                let evs = (try? ipc.fetchEvents(limit: 20)) ?? []
                let hist = (try? ipc.fetchHistory(limit: 20)) ?? []
                let pol = try? ipc.fetchPolicy()
                return .success((st, apps, evs, hist, pol))
            } catch {
                return .failure(error)
            }
        }.value

        switch result {
        case let .success((st, apps, evs, hist, pol)):
            let prevStatus = self.status?.status
            self.status = st
            self.apps = apps
            self.events = evs
            self.history = hist
            if self.policy == nil, let pol {
                self.policy = pol
            }
            self.errorMessage = nil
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
            return true
        case let .failure(err):
            self.errorMessage = err.localizedDescription
            return false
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
                    self.status = st
                    self.errorMessage = nil
                case let .failure(e):
                    self.errorMessage = e.localizedDescription
                }
            }
            await refreshAll()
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
                    self.status = st
                    self.showToast(next ? "已开启保护" : "已暂停保护")
                case let .failure(e):
                    self.errorMessage = e.localizedDescription
                }
            }
            await refreshAll()
        }
    }

    func toggleLockCurrentIp() {
        let isLocked = status?.lockedIp != nil
        let ipc = client
        isBusy = true
        Task {
            let res = await Task.detached {
                if isLocked {
                    try ipc.unlockIp()
                } else {
                    try ipc.lockCurrentIp()
                }
            }.result
            await MainActor.run {
                self.isBusy = false
                switch res {
                case .success:
                    self.showToast(isLocked ? "已解除 IP 锁定" : "已锁定当前出口 IP")
                case let .failure(e):
                    self.errorMessage = e.localizedDescription
                }
            }
            await refreshAll()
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
                    self.status = st
                    self.showToast("已解除网络阻断")
                }
            }
            await refreshAll()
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
                    self.status = st
                    self.policy = updated
                    self.showToast("策略已保存并触发重检")
                case let .failure(e):
                    self.errorMessage = e.localizedDescription
                }
            }
            await refreshAll()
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
            try? await Task.sleep(for: .seconds(2.5))
            if self.toastMessage == msg {
                self.toastMessage = nil
            }
        }
    }
}
