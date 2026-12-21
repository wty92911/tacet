# Spike · macos-egress-and-route-events

## Hypothesis

- Concrete technical assumption to prove or falsify: On macOS (Darwin 25.5 / Apple Silicon) with rule-based proxies (e.g., Clash Verge TUN + System Proxy + Tailscale), Tacet can (1) probe Claude's true split-routed egress IP via `claude.ai/cdn-cgi/trace` + per-IP GeoIP/ASN enrichment in `< 2 s`, (2) detect Anthropic's outgoing interface (`utun*` vs physical `en0`) via `route -n get`, (3) open an unprivileged `AF_ROUTE` raw routing socket for sub-millisecond network change notifications, and (4) inspect per-app outbound paths (`Magpie`, `Claude`, browsers) via `lsof`.
- Success threshold: Claude trace `< 1.5 s`, IP enrichment `< 1.0 s`, `route -n get 160.79.104.10` identifies `utun*`, `AF_ROUTE` opens without root (`fd >= 0`), and `lsof` resolves `magpie` / proxy sockets cleanly.

## Runnable Proof

- Command / script executed:
  ```bash
  route -n get 160.79.104.10
  route -n get -inet6 2607:6bc0::10
  curl -sS --max-time 5 --proxy http://127.0.0.1:7890 https://claude.ai/cdn-cgi/trace
  curl -sS --max-time 5 --proxy http://127.0.0.1:7890 https://ipinfo.io/209.95.132.243/json
  curl -sS --max-time 4 --proxy http://127.0.0.1:7890 https://api6.ipify.org
  python3 -c 'import socket; s=socket.socket(socket.AF_ROUTE, socket.SOCK_RAW, 0); print(s.fileno()); s.close()'
  lsof -nP -iTCP -sTCP:ESTABLISHED | grep -iE 'claude|magpie'
  ```
- Environment & inputs: Apple Silicon macOS (`darwin 25.5.0`, `arm64`), Clash Verge Rev (`utun4` `198.18.0.1` + system proxy `127.0.0.1:7890`), Tailscale (`utun5`), Magpie (`127.0.0.1:3425`), corporate Wi-Fi (`en0` `10.78.142.148`).

## Measured Numbers

| Metric | Target | Observed |
|---|---:|---:|
| `claude.ai/cdn-cgi/trace` latency (3 runs) | `< 1.50 s` | `0.83 s / 0.74 s / 0.75 s` (`209.95.132.243`, `US`, `SJC`) |
| `ipinfo.io/<exit_ip>/json` enrichment (3 runs) | `< 1.00 s` | `0.34 s / 0.36 s / 0.37 s` (`AS1299 Arelion Sweden AB`) |
| Split-route divergence detected (`ipinfo.io` vs `claude.ai`) | Must probe Claude path directly | `ipinfo.io` = `103.7.29.8` (`HK`), `claude.ai` = `209.95.132.243` (`US`) |
| `route -n get 160.79.104.10` interface | `utun*` | `utun4` (`gateway 198.18.0.1`, `mtu 9000`) |
| `route -n get -inet6 2607:6bc0::10` & `api6.ipify.org` | Detect IPv6 disabled cleanly | `not in table` / `26 ms` connect fail (`IPv6 unreachable`) |
| Unprivileged `AF_ROUTE` raw socket open | `fd >= 0` without `sudo` | `PASS` (`fd = 5`) |
| Per-app socket path inspection (`lsof`) | Distinguish proxy vs direct | `PASS` (`magpie` -> `127.0.0.1:7890`, CLI -> `127.0.0.1:3425`) |

## Verdict (GO | NO-GO)

- Decision: GO
- Evidence-backed rationale: Probing `claude.ai/cdn-cgi/trace` first and enriching that exact exit IP avoids split-routing false alarms (`HK` vs `US`), stays around `0.75 s` (cached enrichment) / `1.1 s` (cold), and unprivileged `AF_ROUTE` + `route -n get` + `lsof` provide proxy-agnostic event-driven route detection on macOS without requiring Clash-specific APIs or root privileges.
- Next action: Build `tacet-probe` around Claude-first trace probing + per-IP GeoIP caching + IPv6-only endpoint consistency check, paired with Layer 1 local Guard Proxy and Layer 2 optional `pf` anchor for pre-request fail-closed enforcement.
