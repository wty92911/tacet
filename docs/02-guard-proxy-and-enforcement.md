# TACET-02 · Guard Proxy 与内核 PF 强制执行契约

## Layer 1 · 本地 Guard Proxy（`tacet-proxy`）

- 监听 `127.0.0.1:<port>`（默认 `18443`），单端口按首字节自动识别协议：
  - 首字节 `0x05` -> **SOCKS5**（仅支持 `NO AUTH`，`CONNECT` 指令，支持 IPv4 / Domain / IPv6）。
  - 其余 ASCII HTTP 方法 -> **HTTP/1.1 `CONNECT`**（HTTPS 隧道）及明文 HTTP 代理转发。
- **域名判定与门禁（应用层零信任兜底）**：
  - 匹配受保护服务域名列表（默认 Anthropic / Claude 全套域名，支持用户扩展 OpenAI / Gemini 等）时，绝不只信底层代理或 TUN 是否在线：
    - 若上次真实出口校验距今超过 `proxy.verify_freshness_secs`（默认 5s，设 `0` 为每次建连零缓存现验），在建立上游 TCP 连接之前同步触发一次合并的端到端 `claude.ai/cdn-cgi/trace` 真实出口校验（singleflight）；
    - 仅当 `verdict.is_passing()` 且新鲜度有效时才放行，否则在首个 TLS ClientHello 发出前直接返回 `503` / SOCKS5 `0x02`；
    - 当存在活跃受保护隧道时，守护进程自动切入高频心跳（`active_probe_interval_secs`，默认 3s，复用 Keep-Alive 连接），一旦底层代理（如 Clash / iOA 沙箱）静默切出口或故障，毫秒级触发秒断。
  - 非受保护域名按 `non_protected_action`（默认 `passthrough`）透明转发。
- **活跃隧道即时掐断**：每个放行的受保护隧道在 `ActiveTunnelRegistry` 注册一个取消令牌（`tokio_util` 或 `watch::Receiver<u64>` epoch 计数器）；当状态切换为 `Blocked` 或 `Checking` 时递增 epoch，所有活跃受保护隧道在毫秒级终止双向 `copy_bidirectional` 并关闭 socket。
- **上游模式**：自动适配 `ExplicitProxy`（如 `127.0.0.1:7890`）、`SystemProxy`（动态读取 `scutil --proxy`）或 `DirectTun`（纯 TUN 模式直连）。

## Layer 2 · 内核 PF 锚点（`com.tacet.guard`）

- 规则由纯函数 `tacet_core::pf::render_anchor_rules` 生成，支持 `tacet pf render` 离线审计。
- 严格隔离在命名锚点 `com.tacet.guard` 内，通过 `/etc/pf.anchors/com.tacet.guard`（或 `pfctl -a com.tacet.guard -f -`）动态加载，绝不覆写 `/etc/pf.conf` 主规则集。
- **两种强制状态**：
  - `AllowViaTunnelOnly`（健康态）：阻止经由非回环、非 `utun*` 物理接口发往 `<tacet_protected_v4>` / `<tacet_protected_v6>` 的所有 TCP/UDP 流量（并在 IPv6 未验证时阻止所有 IPv6 受保护流量）。
  - `BlockAllProtected`（阻断/重检态）：阻止发往 `<tacet_protected_v4>` / `<tacet_protected_v6>` 的全部出站流量，并执行 `pfctl -k` 清理存量连接状态表。
- **一键恢复**：`tacet pf disable` 仅需 `pfctl -a com.tacet.guard -F all`，无需联网即可完整清除。
