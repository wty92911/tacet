import Darwin
import Foundation

enum IpcError: Error, LocalizedError {
    case socketFailed(String)
    case responseError(String)

    var errorDescription: String? {
        switch self {
        case let .socketFailed(msg): return msg
        case let .responseError(msg): return msg
        }
    }
}

private struct IpcEnvelope<U: Decodable>: Decodable {
    let type: String
    let data: U
}

private struct IpcMsgData: Decodable {
    let message: String
}

/// Lightweight POSIX AF_UNIX JSON-line IPC client talking to `tacet daemon`.
final class IpcClient: Sendable {
    let socketPath: String

    init() {
        let envHome = ProcessInfo.processInfo.environment["TACET_HOME"]
        let baseDir: String
        if let envHome, !envHome.isEmpty {
            baseDir = envHome
        } else {
            let home = FileManager.default.homeDirectoryForCurrentUser.path
            baseDir = "\(home)/Library/Application Support/Tacet"
        }
        self.socketPath = "\(baseDir)/tacet.sock"
    }

    func sendRaw(_ jsonObject: [String: Any]) throws -> Data {
        let payload = try JSONSerialization.data(withJSONObject: jsonObject)
        return try sendBytes(payload)
    }

    func sendEncodable<T: Encodable>(_ value: T) throws -> Data {
        let payload = try JSONEncoder().encode(value)
        return try sendBytes(payload)
    }

    private func sendBytes(_ payload: Data) throws -> Data {
        let fd = Darwin.socket(AF_UNIX, SOCK_STREAM, 0)
        guard fd >= 0 else {
            throw IpcError.socketFailed("Failed to create AF_UNIX socket")
        }
        defer { Darwin.close(fd) }

        var tv = timeval(tv_sec: 8, tv_usec: 0)
        setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &tv, socklen_t(MemoryLayout<timeval>.size))
        setsockopt(fd, SOL_SOCKET, SO_SNDTIMEO, &tv, socklen_t(MemoryLayout<timeval>.size))

        var addr = sockaddr_un()
        addr.sun_family = sa_family_t(AF_UNIX)
        let maxPathLen = MemoryLayout.size(ofValue: addr.sun_path)
        let pathBytes = Array(socketPath.utf8)
        guard pathBytes.count < maxPathLen else {
            throw IpcError.socketFailed("Socket path too long")
        }
        withUnsafeMutableBytes(of: &addr.sun_path) { raw in
            for (idx, b) in pathBytes.enumerated() {
                raw[idx] = b
            }
            raw[pathBytes.count] = 0
        }

        let connectRes = withUnsafePointer(to: &addr) { ptr in
            ptr.withMemoryRebound(to: sockaddr.self, capacity: 1) { sockPtr in
                Darwin.connect(fd, sockPtr, socklen_t(MemoryLayout<sockaddr_un>.size))
            }
        }
        guard connectRes == 0 else {
            throw IpcError.socketFailed("守护进程未运行（\(socketPath)）")
        }

        var line = payload
        line.append(0x0A)
        let written = line.withUnsafeBytes { buf -> Int in
            guard let base = buf.baseAddress else { return -1 }
            return Darwin.write(fd, base, buf.count)
        }
        guard written == line.count else {
            throw IpcError.socketFailed("IPC write failed")
        }

        var result = Data()
        var chunk = [UInt8](repeating: 0, count: 4096)
        while true {
            let n = Darwin.read(fd, &chunk, chunk.count)
            if n > 0 {
                result.append(contentsOf: chunk[0..<n])
                if chunk[0..<n].contains(0x0A) {
                    break
                }
            } else {
                break
            }
        }
        guard !result.isEmpty else {
            throw IpcError.socketFailed("Empty IPC response")
        }
        return result
    }

    func fetchStatus() throws -> DaemonStatusSnapshot {
        let data = try sendRaw(["cmd": "get_status"])
        return try decodeEnvelope(data, expectedType: "status")
    }

    func fetchPolicy() throws -> PolicyConfig {
        let data = try sendRaw(["cmd": "get_policy"])
        return try decodeEnvelope(data, expectedType: "policy")
    }

    func fetchApps() throws -> [AppConnectionReport] {
        let data = try sendRaw(["cmd": "get_apps"])
        return try decodeEnvelope(data, expectedType: "apps")
    }

    func fetchEvents(limit: Int = 20) throws -> [GuardEvent] {
        let data = try sendRaw(["cmd": "get_events", "limit": limit])
        return try decodeEnvelope(data, expectedType: "events")
    }

    func fetchHistory(limit: Int = 20) throws -> [EgressSnapshot] {
        let data = try sendRaw(["cmd": "get_history", "limit": limit])
        return try decodeEnvelope(data, expectedType: "history")
    }

    func triggerRecheck(trigger: String) throws -> DaemonStatusSnapshot {
        let data = try sendRaw(["cmd": "trigger_recheck", "trigger": trigger])
        return try decodeEnvelope(data, expectedType: "status")
    }

    func setProtection(enabled: Bool) throws -> DaemonStatusSnapshot {
        let data = try sendRaw(["cmd": "set_protection", "enabled": enabled])
        return try decodeEnvelope(data, expectedType: "status")
    }

    func lockCurrentIp() throws {
        let data = try sendRaw(["cmd": "lock_current_ip"])
        try checkOkOrError(data)
    }

    func unlockIp() throws {
        let data = try sendRaw(["cmd": "unlock_ip"])
        try checkOkOrError(data)
    }

    func manualRecover() throws -> DaemonStatusSnapshot {
        let data = try sendRaw(["cmd": "manual_recover"])
        return try decodeEnvelope(data, expectedType: "status")
    }

    func updatePolicy(_ config: PolicyConfig) throws -> DaemonStatusSnapshot {
        struct UpdatePolicyReq: Encodable {
            let cmd = "update_policy"
            let config: PolicyConfig
        }
        let data = try sendEncodable(UpdatePolicyReq(config: config))
        return try decodeEnvelope(data, expectedType: "status")
    }

    private func decodeEnvelope<T: Decodable>(_ data: Data, expectedType: String) throws -> T {
        if let errEnv = try? JSONDecoder().decode(IpcEnvelope<IpcMsgData>.self, from: data),
           errEnv.type == "error"
        {
            throw IpcError.responseError(errEnv.data.message)
        }
        let env = try JSONDecoder().decode(IpcEnvelope<T>.self, from: data)
        guard env.type == expectedType else {
            throw IpcError.responseError("Unexpected IPC response type: \(env.type)")
        }
        return env.data
    }

    private func checkOkOrError(_ data: Data) throws {
        let env = try JSONDecoder().decode(IpcEnvelope<IpcMsgData>.self, from: data)
        if env.type == "error" {
            throw IpcError.responseError(env.data.message)
        }
    }
}

/// Ensures bundled `tacet daemon` is running when `Tacet.app` launches.
enum DaemonLauncher {
    static func startBundledDaemonIfNeeded() {
        let bundleDir = Bundle.main.bundleURL.appendingPathComponent("Contents/MacOS/tacet")
        guard FileManager.default.isExecutableFile(atPath: bundleDir.path) else {
            return
        }
        let proc = Process()
        proc.executableURL = bundleDir
        proc.arguments = ["daemon"]
        proc.standardOutput = FileHandle.nullDevice
        proc.standardError = FileHandle.nullDevice
        try? proc.run()
    }
}
