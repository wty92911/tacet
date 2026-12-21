# Tacet

**Fail-closed macOS network egress guard for Claude — application-layer zero-trust backstop, pre-request Guard Proxy, optional PF kernel anchor, and native Swift 6 menu bar app.**

> **为什么叫 Tacet？**
> 名字取自乐理与声学记号 ***tacet***（拉丁语：“静默”）——在乐谱中指示某一声部在未获明确准许前保持完全静默。对应到网络安全即是 **Fail-Closed（默认拒绝）**：在未确认抵达 Claude 边缘的真实出口合规前，绝不发出一个业务请求。代码、CLI 子命令与文档内部一律采用直白的工程术语。

---

## 解决什么问题？

通过代理（Clash Verge、Sing-box、Surge、iOA 沙箱、Tailscale 等）使用 Claude Code、Claude Desktop、浏览器或 Magpie 时，仅检查“代理进程活着”或“TUN 网卡在线”远远不够：

- **底层代理可能静默出故障**：例如本机走 `Clash (Rule + TUN)` → `Linux iOA Sandbox`，即使本地 `utun` 与 `7890` 端口全部在线，沙箱内的策略或上游节点仍可能静默切换出口 IP（如落回香港/直连）或卡死在 `AuditMode`。
- **事后轮询存在泄露窗口**：单纯定时查 IP 再杀进程，会在异常发生到发现之间把真实 IP 的握手包发到目标服务器。
- **分流导致通用 IP 探测误报**：规则分流下 `ipinfo.io` 可能走 HK 节点，而 `claude.ai` 实际走 US 节点；必须以 **Claude 目标真实出口** 为权威真值。

**Tacet** 站在**应用层**做端到端零信任兜底，与底层代理实现完全解耦。

---

## 三层纵深防御架构

```text
  Claude Code / Claude Desktop / Magpie / Browser
                        │
        ┌───────────────┴───────────────┐
        ▼                               ▼
  [Layer 1 · 应用层 Guard Proxy]  [Layer 3 · 启动门禁与进程防护]
  127.0.0.1:18443 (HTTP+SOCKS5)   • tacet wrap -- claude
  • 零 TLS 解密、不读凭证/正文     • Claude Code Hook (tacet hook-check)
  • 建连前现验 claude.ai 真实出口   • 异常时温和挂起 SIGSTOP / 恢复 SIGCONT
  • 活跃隧道 3s Keep-Alive 心跳    • lsof 实时区分各应用真实出口路径
  • 异常毫秒级掐断所有存量隧道
  • 进程崩溃时端口拒连 (Fail-Closed)
                        │
                        ▼
        Upstream Proxy / TUN / iOA Sandbox
                        │
        ┌───────────────┘
        ▼
  [Layer 2 · 可选内核 PF 独立锚点 `com.tacet.guard`]
  • 永不修改 `/etc/pf.conf`，仅约束 Anthropic/Claude 目标网段
  • 健康态：阻断物理网卡直连泄露；阻断态：全量丢弃并 `pfctl -k` 清状态
  • 即使守护进程退出，内核层依然 Fail-Closed；支持离线一键 `pf disable` 清除
```

---

## 核心特性

- **端到端分流感知探测**：直接探测 `claude.ai/cdn-cgi/trace` 获取抵达 Claude 边缘的真实出口 IP 与 PoP，再对该 IP 单独做 GeoIP / ASN / 运营商富化（内存缓存，稳态心跳约 `150–300ms`），同时对比通用出口以透明呈现分流差异。
- **应用层零信任秒断**：
  - **建连前同步核验（`verify_freshness_secs`）**：默认 5 秒刷新窗口，可设为 `0` 开启每次建连零缓存现验（内置 singleflight 合并并发请求）。
  - **活跃隧道快心跳（`active_probe_interval_secs`，默认 3s）**：有受保护长连接时自动切入高频心跳，代理静默切 IP 或挂死时毫秒级切断全部存量隧道。
  - **全场景 Fail-Closed**：初始启动、探测超时、休眠唤醒（`NSWorkspace` + 时钟漂移双检测）、Wi-Fi/有线切换（`NWPathMonitor` + macOS `route -n monitor`），一律先锁再检，确认合规后放行。
- **灵活策略控制**：
  - 允许的国家列表、IP / CIDR 白名单、一键锁定当前出口 IP；
  - 零容忍 IP 漂移秒断（`block_on_ip_change`）、运营商变化高优告警或直接阻断（`block_on_isp_change`）；
  - IPv4 / IPv6 出口一致性校验（`strict` / `warn` / `ignore`）；
  - 支持自动恢复或人工确认后手动解除阻断（`auto_recover`）；
  - 逐应用独立策略（`Claude Code`、`Claude Desktop`、`Magpie`、`Browser`）与可扩展 AI 服务域名组（`claude`、`openai`、`gemini`）。
- **原生 Swift 6 菜单栏应用 (`Tacet.app`)**：五态图标（🟢正常 · 🟡变化/风险 · 🔴已阻断 · ⚪检查中 · ⚫已关闭），零 Electron，低内存占用，支持原生去重通知与本地 SQLite WAL 出口历史时间线。

---

## 快速开始

### 1. 构建与测试（需要 Rust stable 与 Xcode Command Line Tools / Swift 6）

```bash
make lint test       # cargo fmt --check · clippy -D warnings · cargo test --workspace
make build-macos     # 编译 Release CLI 与 Swift 6 菜单栏应用 -> dist/Tacet.app（已签名校验）
make install-macos   # 安装到 /Applications/Tacet.app
```

### 2. 启动防护

```bash
# 方式 A：启动原生菜单栏应用（自动拉起内嵌 tacet daemon）
open /Applications/Tacet.app

# 方式 B：命令行常驻或安装 LaunchAgent 登录自启
./target/release/tacet daemon
./target/release/tacet install-agent
```

### 3. 接入受保护应用（与 Clash Verge / iOA Sandbox / Magpie 协同）

Tacet 默认在 `127.0.0.1:18443` 提供混合 HTTP CONNECT + SOCKS5 Guard Proxy，并自动级联到当前 macOS 系统代理（如 `127.0.0.1:7890`）或纯 TUN。

- **Claude Code CLI（启动门禁 + Guard Proxy，自动保留 Magpie 本机回环 `127.0.0.1:3425`）**：
  ```bash
  tacet wrap -- claude
  ```
- **Claude Code Hook（每次会话启动与发消息前同步 Fail-Closed 门禁）**：
  在 `~/.claude/settings.json` 中挂载 `tacet hook-check`（不通过返回退出码 `2` 拦截发送）：
  ```json
  {
    "hooks": {
      "SessionStart": [{ "hooks": [{ "type": "command", "command": "/Applications/Tacet.app/Contents/MacOS/tacet hook-check" }] }],
      "UserPromptSubmit": [{ "hooks": [{ "type": "command", "command": "/Applications/Tacet.app/Contents/MacOS/tacet hook-check" }] }]
    }
  }
  ```
- **浏览器 / Claude Desktop / Magpie**：将对应应用的代理或 SwitchyOmega 规则指向 `http://127.0.0.1:18443`（或 `socks5://127.0.0.1:18443`）。
- **可选内核级 PF 锚点（拦截一切绕过代理端口的物理网卡直连包）**：
  ```bash
  tacet pf render           # 先离线审计生成的全部 pf 规则
  sudo tacet pf enable      # 仅向独立锚点 com.tacet.guard 加载防泄露规则（不改 /etc/pf.conf）
  sudo tacet pf disable     # 离线一键清空锚点，零残留
  ```

---

## 常用 CLI 命令

```bash
tacet check                  # 执行一次完整端到端 Claude 出口校验
tacet status [--json]        # 查看守护状态、Claude 出口、运营商/ASN、活跃隧道与拦截计数
tacet recheck                # 强制立即进入 Fail-Closed Checking 并重检
tacet lock [IP]              # 一键锁定当前已验证出口 IP（或指定 IP）
tacet unlock                 # 解除 IP 锁定
tacet apps                   # 实时查看 Claude Code / Desktop / Magpie / 浏览器的实际出站链路
tacet history --limit 20     # 查看出口 IP 历史时间线
tacet events --limit 20      # 查看最近异常、阻断与恢复记录
tacet disable / enable       # 一键关闭或恢复保护
tacet uninstall              # 完整卸载 LaunchAgent、清理 Socket 并尝试清空 PF 锚点
```

配置文件位置：`~/Library/Application Support/Tacet/config.toml`  
本地历史库：`~/Library/Application Support/Tacet/history.db`（SQLite WAL）

---

## 模块结构（由 Cantus 静态锁边）

| 路径 | 职责 |
|---|---|
| [`crates/tacet-core`](crates/tacet-core) | 纯内存、零 IO、`#![forbid(unsafe_code)]` 策略引擎、五态状态机、CIDR/IP 锁定、通知去重、IPC 协议与 PF 规则生成器 |
| [`crates/tacet-probe`](crates/tacet-probe) | 代理无关的 Claude 端到端探测、Keep-Alive 快心跳、GeoIP/ASN 缓存富化、IPv6 一致性、`route -n monitor` 与逐应用链路观测 |
| [`crates/tacet-proxy`](crates/tacet-proxy) | 本地混合 HTTP CONNECT + SOCKS5 Guard Proxy、建连前同步核验（singleflight）与活跃隧道毫秒级掐断 |
| [`crates/tacet-store`](crates/tacet-store) | SQLite WAL 出口历史与异常事件账本 |
| [`crates/tacet-cli`](crates/tacet-cli) | 单二进制守护进程与全部 CLI 子命令（`daemon` / `wrap` / `hook-check` / `pf` 等） |
| [`macos/`](macos) | 原生 Swift 6 + SwiftUI 菜单栏应用 `Tacet.app`（`NWPathMonitor` + `NSWorkspace` 休眠唤醒钩子） |
| [`cantus.toml`](cantus.toml) & [`docs/`](docs) | Cantus 活契约树、模块依赖拓扑与实测 Spike 证据 |

---

## 合规说明与已知边界

- Tacet 仅用于防止意外直连、代理断线或出口 IP 静默漂移带来的非预期网络访问，**不能替代**服务商的地区资格要求与服务条款。
- 不做任何 TLS 中间人解密、请求改写、凭证读取或指纹伪装。
- 若应用既未配置 Guard Proxy（`127.0.0.1:18443`）也未启用内核 PF 锚点（`sudo tacet pf enable`），则在异常瞬间的进程级 `SIGSTOP` 冻结属于事后兜底而非零字节事前拦截；**追求严格零泄露请同时启用 Guard Proxy 与（可选）PF 锚点**。

## License

MIT ([`LICENSE-MIT`](LICENSE-MIT))
