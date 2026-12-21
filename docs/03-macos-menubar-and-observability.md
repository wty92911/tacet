# TACET-03 · 菜单栏应用、通知与历史账本契约

## 历史与事件存储（`tacet-store`）

- 数据库路径：`~/Library/Application Support/Tacet/history.db`（SQLite WAL 模式，自动建表）。
- `egress_history` 表：记录每次出口快照（时间戳、IPv4/IPv6、国家/地区/城市、ASN、ISP、传输模式、判定状态、原因）。
- `guard_events` 表：记录结构化事件（`ip_changed`、`isp_changed`、`blocked`、`recovered`、`wake_recheck`、`route_changed`、`tunnels_revoked`、`app_frozen`、`manual_unlock`）。
- 隐私不变量：仅存储网络出口元数据与受保护应用名，不记录 URL 路径、Header、Token 或正文。

## 原生 macOS 菜单栏应用（`Tacet.app`）

- **技术栈**：Swift 6 + SwiftUI + AppKit（`LSUIElement = true`，无 Dock 图标，无 Electron）。
- **五态菜单栏图标**：🟢 正常 · 🟡 IP 变化/风险 · 🔴 已阻断 · ⚪ 正在检查 · ⚫ 保护已关闭。
- **事件驱动钩子**：
  - 订阅 `NSWorkspace.willSleepNotification` 与 `NSWorkspace.didWakeNotification`；
  - 订阅 `Network.NWPathMonitor` 监测 Wi-Fi / 有线 / TUN 接口切换；
  - 触发后立即通过 Unix Socket IPC 调用守护进程 `trigger_recheck(reason)`，进入 `Checking`（Fail-Closed）并完成重检。
- **通知中心**：由 `Tacet.app` 通过原生 `UNUserNotificationCenter`（带 Tacet 自定义 `AppIcon.icns`）推送去重后的 IP 变化、高优运营商变更、阻断与恢复通知，点击通知直接弹出 Tacet 菜单栏状态面板（不再默认调用 `osascript` 唤起 Script Editor；无头命令行模式仅在显式设置 `TACET_HEADLESS_OSASCRIPT=1` 时启用）。
- **打包与自启**：`make build-macos` 将 Rust `tacet` 二进制嵌入 `Tacet.app/Contents/MacOS/tacet`，执行 `plutil -lint` 与 `codesign --verify --strict`；支持 `LaunchAgent` 登录自启与一键完整卸载。
