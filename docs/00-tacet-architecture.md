# TACET-00 · 总体架构与 Fail-Closed 边界

## 设计定位

**Tacet**（源自乐谱记号 *tacet*，意为“静默”）是面向 macOS 的轻量级 Claude 端到端网络出口防护工具，与底层代理客户端实现解耦。

## 三层纵深防御（事前强制约束 vs 事后兜底）

| 层级 | 机制 | 解决的核心问题 | 守护进程崩溃后的安全性 |
|---|---|---|---|
| **Layer 1 · 本地 Guard Proxy** | `127.0.0.1:18443` 混合 HTTP CONNECT + SOCKS5 代理 | 在 TLS ClientHello 发出前同步校验 `GateState`；异常时毫秒级断开所有存量活跃隧道 | 端口停止监听，客户端立即收到 `ECONNREFUSED`（Fail-Closed） |
| **Layer 2 · 内核 PF 锚点** | 独立锚点 `com.tacet.guard`（可选 `sudo` 安装） | 拦截不走代理端口的进程（浏览器、Electron 子进程、后台 OAuth 刷新）以及 TUN 瞬断时的物理网卡直连包 | 内核规则继续保留，物理网卡直连 Anthropic 网段仍被丢弃 |
| **Layer 3 · 进程与启动门禁** | `tacet wrap` + Claude Code Hook + 运行中应用策略（`freeze`/`notify`/`quit`） | 启动前拒绝异常网络会话；运行中对可疑直连进程执行温和挂起（`SIGSTOP`）并保留现场 | 启动器发现守护未运行则同步执行独立 Fail-Closed 探测 |

## 非显然取舍

1. **单二进制 Rust 守护 + 本机 Unix Socket JSON IPC（`0600`）**：`Tacet.app`（Swift 6）、`tacet` CLI、`tacet wrap` 与 Claude Code Hook 共享同一守护进程真值，避免多进程重复探测或状态漂移；UI 退出不影响后台防护。
2. **保护面最小化**：Guard Proxy 默认对非受保护域名执行透明直通（`passthrough`），PF 锚点仅约束 Anthropic/Claude 网段（及用户显式启用的其他 AI 服务），确保本机其余业务与内网工具正常联网。
3. **本机中转兼容（如 Magpie `127.0.0.1:3425`）**：`tacet wrap` 注入代理变量时自动保留 `NO_PROXY=127.0.0.1,localhost,::1`，并支持观测 Magpie 自身出站链路，避免破坏本地路由组。

## 核心验收判据

1. **出口变化第一时间感知**：`AF_ROUTE` 路由事件 + `NWPathMonitor` + 休眠唤醒事件触发即时探测，出口 IP 或运营商变化触发去重原生通知。
2. **请求发出前阻断**：异常状态下 Guard Proxy 在建连前返回 `503` / SOCKS5 拒绝码且主动切断存量隧道；开启 PF 锚点时物理网卡直连包在内核层丢弃。
3. **自身异常仍 Fail-Closed**：探针超时/失败进入 `Blocked`；守护退出时 Guard Proxy 拒绝连接，PF 锚点保持阻断。
