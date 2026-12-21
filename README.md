# Tacet

**Fail-closed macOS network egress guard for Claude.**  
Verifies your true end-to-end Claude exit IP **before** protected requests leave your Mac — decoupled from any specific proxy client.

[![Platform: macOS 14+](https://img.shields.io/badge/platform-macOS%2014%2B-1C1B19?logo=apple)](https://github.com/wty92911/tacet)
[![Rust + Swift 6](https://img.shields.io/badge/stack-Rust%20%2B%20Swift%206-B86D52)](https://github.com/wty92911/tacet)
[![License: MIT](https://img.shields.io/badge/license-MIT-4E8F71)](LICENSE-MIT)
[![CI](https://github.com/wty92911/tacet/actions/workflows/ci.yml/badge.svg)](https://github.com/wty92911/tacet/actions/workflows/ci.yml)

> **Why "Tacet"?**  
> In musical notation, *tacet* (Latin: "it is silent") instructs an instrument to remain completely silent until its verified cue. In network security, that is **Fail-Closed**: zero protected packets leave your machine until end-to-end egress compliance is confirmed.

---

## Why Tacet?

Using Claude Code, Claude Desktop, web browsers, or local relays (such as Magpie) behind proxies (Clash Verge, Surge, Sing-box, Tailscale, or corporate sandboxes) has two classic blind spots:

1. **Proxy liveness ≠ safe egress**: Even when your local proxy port and `utun` interface are up, upstream nodes or transparent sandboxes can silently rotate exit IPs, fall back to a disallowed region, or hang.
2. **Post-hoc polling leaks packets**: Checking IP every 30 seconds and killing apps afterward leaves a window where real-IP TLS handshakes have already reached Anthropic.

**Tacet** enforces **pre-request, application-layer verification**:
- **Zero-cache pre-connect check (default)**: Before opening any new protected TCP tunnel (`*.anthropic.com`, `*.claude.ai`), Tacet synchronously verifies the real IP seen by Claude's edge (`claude.ai/cdn-cgi/trace`, coalesced via singleflight; zero added latency on reused HTTP/2 streams).
- **Split-route aware**: Enriches the *exact* Claude exit IP's Country / Region / ISP / ASN so rule-based proxies (e.g., general traffic on HK, Claude traffic on US) never false-alarm.
- **Zero TLS MITM**: Pure TCP `CONNECT` / `SOCKS5` pass-through. Never decrypts HTTPS, never reads credentials, cookies, or prompt bodies.
- **Defense in depth**: Pre-request Guard Proxy + Claude Code pre-prompt Hook + optional isolated macOS `pf` anchor (`com.tacet.guard`, never edits `/etc/pf.conf`) + `SIGSTOP` process freeze fallback.

---

## Installation

### Option A · Download Pre-built Release (Fastest)
1. Download `Tacet-macos-arm64.zip` from [GitHub Releases](https://github.com/wty92911/tacet/releases).
2. Unzip and drag **`Tacet.app`** into `/Applications`.
3. (Optional CLI symlink) `ln -sf /Applications/Tacet.app/Contents/MacOS/tacet ~/.local/bin/tacet`
4. Open **`Tacet.app`** and run `tacet setup`.

### Option B · One-Line Source Installer (macOS 14+, Rust + Xcode CLT)
```bash
curl -fsSL https://raw.githubusercontent.com/wty92911/tacet/main/scripts/install.sh | bash
```

### Option C · Build from Source
```bash
git clone https://github.com/wty92911/tacet.git
cd tacet
make install-macos      # builds & signs /Applications/Tacet.app + installs ~/.local/bin/tacet
open /Applications/Tacet.app
tacet setup             # inspect your environment and pick a protection mode
```

---

## Quick Setup — Pick One Mode (Simple 3-Way Choice)

Running **`Tacet.app`** alone monitors your real Claude exit IP, sends native notifications, and freezes (`SIGSTOP`) leaking Claude processes as a fallback.  
To guarantee **0-byte pre-request blocking** (stopping requests *before* they are sent), pick **one** of the three modes below based on how you use Claude:

| Mode | Best For | 1-Step Setup | Touches System Proxy? |
|---|---|---|---|
| **1. Claude Code Hook** *(Easiest)* | Claude Code CLI (direct or via local relay like Magpie) | `tacet hook install` | No |
| **2. Single-App Launch** *(Cleanest Isolation)* | Claude Desktop, Magpie, or CLI without affecting other apps | `tacet launch claude-desktop`<br>`tacet launch magpie`<br>`tacet wrap -- claude` | No |
| **3. System Proxy Chain** *(Covers Everything)* | Browser (`claude.ai`) + Claude Desktop + Magpie together | Set `upstream_proxy = "http://127.0.0.1:7890"` in `config.toml`, point macOS System Proxy (or browser SwitchyOmega) to `127.0.0.1:18443` | Yes (non-Claude traffic passes through transparently) |

Run `tacet setup` anytime — Tacet inspects your installed apps and proxy settings and prints the exact copy-paste command for your Mac.

---

## Features at a Glance

- **Native macOS Menu Bar App (`Tacet.app`, Swift 6 + SwiftUI)**
  - Pure vector acoustic-waveform menu bar icon with desaturated 5-state indicator (Allowed / IP Drift / Blocked with mute slash / Checking / Disabled)
  - Instant borderless floating panel (zero bouncy animations), Warm Editorial Light & Dark themes
  - Native `UNUserNotificationCenter` alerts (deduplicated; clicking a notification opens Tacet directly)
  - Event-driven re-verification on Mac sleep/wake (`NSWorkspace` + clock-drift detector) and Wi-Fi/Ethernet/TUN switching (`NWPathMonitor` + `route -n monitor`)
- **Policy Controls**
  - Allowed countries, IP & CIDR whitelists, 1-click **Lock Current IP**
  - Optional zero-tolerance IP drift block (`block_on_ip_change`) & ISP/ASN change alert or block (`block_on_isp_change`)
  - IPv4 / IPv6 egress consistency check (`strict` / `warn` / `ignore`)
  - Auto-recover or manual-unlock recovery (`auto_recover`)
  - Per-app outbound path inspector (`lsof`) & independent app policies (`freeze` / `notify` / `quit`)
  - Extensible service profiles (`claude` default, optional `openai`, `gemini`, custom domains)
- **AI-Native JSON CLI (`tacet`)**
  - Every query and action supports `--json` with deterministic exit codes (`0` = passing/ok, `75` = fail-closed blocked, `2` = Claude hook blocked)

---

## CLI Reference

```bash
tacet setup                    # Auto-detect environment & print 3-option onboarding guide
tacet status [--json]          # Live status, Claude exit IP, ISP/ASN, active tunnels, block count
tacet check [--fast] [--json]  # Run live end-to-end Claude egress verification
tacet policy [--json]          # Show active policy configuration
tacet lock [IP] [--json]       # Lock to current verified exit IP (or explicit IP)
tacet unlock [--json]          # Clear locked IP
tacet recheck [--json]         # Immediately enter Checking (Fail-Closed) and re-verify
tacet apps [--json]            # Inspect per-app real outbound path & direct leak status
tacet history [--limit 20] [--json]
tacet events [--limit 20] [--json]

tacet hook install             # Safely install Claude Code pre-prompt hooks (backs up settings.json)
tacet hook uninstall           # Cleanly remove Tacet hooks
tacet launch claude-desktop    # Verify egress first, then launch Claude Desktop via Guard Proxy
tacet launch magpie            # Verify egress first, then launch Magpie via Guard Proxy
tacet wrap -- claude           # Verify egress first, then exec any CLI via Guard Proxy

tacet pf render                # Audit optional kernel PF anchor rules before applying
sudo tacet pf enable           # Load tunnel-only anti-leak rules into com.tacet.guard
sudo tacet pf disable          # Offline 1-command flush (zero residual rules)

tacet install-agent            # Install LaunchAgent for automatic startup at login
tacet uninstall                # Unload LaunchAgent, clean runtime sockets & flush PF anchor
```

**Paths**:
- Config: `~/Library/Application Support/Tacet/config.toml`
- History & Events DB (SQLite WAL): `~/Library/Application Support/Tacet/history.db`
- Local IPC Socket (`0600`): `~/Library/Application Support/Tacet/tacet.sock`

---

## Architecture & Development

Tacet uses a strict acyclic multi-crate Rust workspace (`#![forbid(unsafe_code)]`, `unwrap`/`expect`/`panic` denied by Clippy) + native Swift 6 macOS host, governed by [`cantus.toml`](cantus.toml):

| Component | Responsibility |
|---|---|
| [`crates/tacet-core`](crates/tacet-core) | Pure zero-IO policy engine, Fail-Closed state machine, CIDR/IP matching, notification dedup, IPC schema, PF rule generator |
| [`crates/tacet-probe`](crates/tacet-probe) | Claude-first egress probe, Keep-Alive heartbeat, cached GeoIP/ASN enrichment, IPv6 check, `route -n monitor`, per-app inspector, self-loop guard |
| [`crates/tacet-proxy`](crates/tacet-proxy) | Mixed HTTP CONNECT + SOCKS5 Guard Proxy, singleflight pre-connect verification, instant active-tunnel revocation |
| [`crates/tacet-store`](crates/tacet-store) | SQLite WAL egress history and event timeline |
| [`crates/tacet-cli`](crates/tacet-cli) | Single `tacet` binary (daemon + CLI + hook manager + launcher + PF controller) |
| [`macos/`](macos) | Native Swift 6 + SwiftUI menu bar app (`Tacet.app`) |

```bash
make fmt-check lint test   # Rust fmt, clippy -D warnings, unit + integration tests
make build-macos           # Build & ad-hoc sign dist/Tacet.app
```

---

## Uninstall

```bash
make uninstall-macos
# Or directly:
tacet hook uninstall
tacet uninstall
rm -rf /Applications/Tacet.app ~/.local/bin/tacet
# Optional: remove local config & history
rm -rf ~/Library/Application\ Support/Tacet
```

---

## Security & Compliance Notes

- Tacet is a personal network safety tool to prevent accidental direct connections, proxy disconnects, or silent exit IP drift. It **does not** substitute for any service provider's regional eligibility requirements or Terms of Service.
- Tacet never performs TLS MITM decryption, credential extraction, request rewriting, or fingerprint spoofing.
- If an app bypasses both Guard Proxy (`127.0.0.1:18443`) and `tacet hook-check`, `SIGSTOP` process freezing acts only as a post-detection containment fallback rather than zero-byte pre-request blocking.

## License

MIT — see [`LICENSE-MIT`](LICENSE-MIT).
