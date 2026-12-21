# TACET-01 · 策略引擎与出口探测契约

## 状态机与不变量

`tacet-core` 定义五个互斥状态：

- `Allowed`（🟢）：出口通过全部策略校验且在 TTL 内。
- `AllowedWithRisk`（🟡）：出口仍在允许范围，但发生 IP 漂移或运营商/ASN 变更（未开启严格阻断时）。
- `Blocked`（🔴）：出口越界、直连物理网卡、IPv4/IPv6 不一致、代理断开或探测失败（Fail-Closed）。
- `Checking`（⚪）：启动初始化、休眠唤醒、网络切换后的重检窗口；**门禁语义等同于拒绝**。
- `Disabled`（⚫）：用户显式一键暂停保护；放行流量并清空 PF 阻断。

## 策略评估优先级（不可颠倒）

1. 若保护已关闭 -> `Disabled`。
2. 若探测失败/无有效出口 IP -> `Blocked(ProbeFailed)`（Fail-Closed）。
3. 若 `require_proxy_or_tun = true` 且探测到物理网卡直连（无代理且非 TUN） -> `Blocked(UnexpectedDirect)`。
4. 若 `ipv6_consistency = Strict` 且 IPv6 出口可达但国家或 ASN 与 IPv4 不一致 -> `Blocked(Ipv6Mismatch)`。
5. 若配置了 `locked_ip` 且出口 IP 不等于 `locked_ip` -> `Blocked(LockedIpMismatch)`。
6. 若配置了 `allowed_ips` 或 `allowed_cidrs` 且出口 IP 命中白名单 -> 进入变化检查；否则若配置了 `allowed_countries` 且国家不在允许列表（或白名单非空且未命中） -> `Blocked(DisallowedRegion)`。
7. 若与上次已验证出口相比发生 IP 变化：
   - 运营商/ASN 变化且 `block_on_isp_change = true` -> `Blocked(IspChanged)`；
   - 运营商/ASN 变化且 `block_on_isp_change = false` -> `AllowedWithRisk` + 高优告警；
   - 同地区同运营商 IP 变化 -> `AllowedWithRisk`（或展示变化提醒）+ 普通系统通知。
8. 若此前处于 `Blocked` 且本次通过校验：`auto_recover = true` 则自动转入 `Allowed` 并发送恢复通知；否则保持 `Blocked(AwaitingManualRecovery)` 直到用户手动解锁。

## 分流感知探测原则

- **主探测源**：`https://claude.ai/cdn-cgi/trace`，提取真实抵达 Claude 边缘的 `ip`、`loc`、`colo`。
- **精确富化**：按该 `ip` 查询 GeoIP/ASN（`ipinfo.io/<ip>/json` 主源 + `ipwho.is/<ip>` 备源），并按 IP 做内存缓存，避免分流规则把通用 IP 查询路由到不同地区导致误报。
- **IPv6 一致性**：并发探测纯 IPv6 端点（`api6.ipify.org` / `v6.ident.me`）；不可达视为安全无 IPv6 泄露，可达时比对国家与 ASN。
- **逐应用路径观测**：通过 `lsof` 与系统代理/路由信息将受保护进程归类为 `GuardProxy`、`SystemProxy`、`LocalRelay`、`Tun` 或 `DirectPhysical`（告警）。
