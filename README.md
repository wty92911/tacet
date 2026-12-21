<div align="center">

<img src="assets/logo.svg" alt="Tacet logo" width="88" height="88" />

# Tacet

**Fail-closed macOS network egress guard for Claude.**  
Verifies your true end-to-end Claude exit IP **before** protected requests leave your Mac — decoupled from any proxy client.

[![Platform: macOS 14+](https://img.shields.io/badge/macOS-14%2B-1C1B19?logo=apple&logoColor=white)](https://github.com/wty92911/tacet)
[![Stack: Rust + Swift 6](https://img.shields.io/badge/stack-Rust%20%2B%20Swift%206-B86D52)](https://github.com/wty92911/tacet)
[![License: MIT](https://img.shields.io/badge/license-MIT-4E8F71)](LICENSE-MIT)
[![CI](https://github.com/wty92911/tacet/actions/workflows/ci.yml/badge.svg)](https://github.com/wty92911/tacet/actions/workflows/ci.yml)

<br />

<img src="assets/preview.png" alt="Tacet macOS Menu Bar UI — Light (Verified) and Dark (Fail-Closed Blocked)" width="780" />

</div>

> **Why "Tacet"?**  
> In musical notation, *tacet* (Latin: "it is silent") instructs an instrument to remain completely silent until its verified cue. In network security, that is **Fail-Closed**: zero protected packets leave your machine until end-to-end egress compliance is confirmed.

---

## Why Tacet?

Using Claude Code, Claude Desktop, web browsers, or local relays (such as Magpie) behind proxies (Clash Verge, Surge, Sing-box, Tailscale, or corporate sandboxes) has two structural blind spots:

1. **Proxy liveness ≠ safe egress**: Even when your local proxy port and `utun` interface are up, upstream nodes or transparent sandboxes can silently rotate exit IPs, fall back to a disallowed region, or stall.
2. **Post-hoc polling leaks packets**: Polling every 30 seconds and killing apps afterward leaves a window where real-IP TLS handshakes have already reached Anthropic.

**Tacet** enforces **pre-request, application-layer verification**:

- **Zero-cache pre-connect check (default)**: Before opening any new protected TCP tunnel (`*.anthropic.com`, `*.claude.ai`), Tacet synchronously verifies the real IP seen by Claude's edge (`claude.ai/cdn-cgi/trace`, coalesced via singleflight; zero added latency on reused HTTP/2 streams).
- **Split-route aware**: Enriches the *exact* Claude exit IP's Country / Region / ISP / ASN so rule-based proxies (e.g., general traffic on HK, Claude traffic on US) never false-alarm.
- **Zero TLS MITM**: Pure TCP `CONNECT` / `SOCKS5` pass-through. Never decrypts HTTPS, never reads credentials, cookies, or request bodies.
- **Defense in depth**: Pre-request Guard Proxy + Claude Code pre-prompt Hook + optional isolated macOS `pf` anchor (`com.tacet.guard`, never edits `/etc/pf.conf`) + `SIGSTOP` process freeze fallback.

---

## Installation

### Option A · Pre-built Release (No Toolchain Required)

1. Download `Tacet-macos-arm64.zip` from [GitHub Releases](https://github.com/wty92911/tacet/releases).
2. Unzip and move **`Tacet.app`** to `/Applications`.
3. *(Optional CLI on `PATH`)*: `ln -sf /Applications/Tacet.app/Contents/MacOS/tacet ~/.local/bin/tacet`
4. Launch **`Tacet.app`** and run `tacet setup`.

### Option B · One-Line Source Installer (macOS 14+, Rust + Xcode CLT)

```bash
curl -fsSL https://raw.githubusercontent.com/wty92911/tacet/main/scripts/install.sh | bash
```

### Option C · Build from Source

```bash
git clone git@github.com:wty92911/tacet.git
cd tacet
make install-macos          # builds & signs /Applications/Tacet.app + ~/.local/bin/tacet
open /Applications/Tacet.app
tacet setup                 # inspects your Mac and prints a 3-option guide
```

---

## Quick Setup — Pick One Mode

Running **`Tacet.app`** alone monitors your real Claude exit IP, delivers native macOS notifications, and freezes (`SIGSTOP`) leaking Claude processes as a fallback.  
To guarantee **0-byte pre-request blocking** (stopping requests *before* they are sent), pick **one** mode below:

| Mode | Best For | 1-Step Command | Modifies System Proxy? |
|---|---|---|---|
| **1. Claude Code Hook** *(Easiest)* | Claude Code CLI (direct or via local relay like Magpie) | `tacet hook install` | No |
| **2. Single-App Launch** *(Isolated)* | Claude Desktop, Magpie, or CLI without affecting other apps | `tacet launch claude-desktop`<br>`tacet launch magpie`<br>`tacet wrap -- claude` | No |
| **3. System Proxy Chain** *(All Apps)* | Browser (`claude.ai`) + Claude Desktop + Magpie together | Set `upstream_proxy = "http://127.0.0.1:7890"` in `config.toml`; point macOS System Proxy or SwitchyOmega to `127.0.0.1:18443` | Yes *(non-Claude domains pass through transparently)* |

Run `tacet setup` anytime for an environment-aware recommendation tailored to your Mac.

---

## Machine & AI Agent Reference

Structured runtime contract for coding agents (Claude Code, Codex, Cursor, T3 Code) and automation scripts:

```yaml
name: tacet
platform: macos-14+ (arm64 / x86_64)
binary: ~/.local/bin/tacet  # also bundled at /Applications/Tacet.app/Contents/MacOS/tacet
guard_proxy: http://127.0.0.1:18443  # mixed HTTP CONNECT + SOCKS5, zero TLS MITM
ipc_socket: ~/Library/Application Support/Tacet/tacet.sock  # line-delimited JSON, chmod 0600
config_file: ~/Library/Application Support/Tacet/config.toml
history_db: ~/Library/Application Support/Tacet/history.db  # SQLite WAL
pf_anchor: com.tacet.guard  # optional, isolated, never edits /etc/pf.conf
exit_codes:
  0: compliant / command succeeded
  2: blocked by `tacet hook-check` (Claude Code pre-prompt hook protocol)
  75: fail-closed blocked (`EX_TEMPFAIL` — `status`, `check`, `recheck`, `wrap`, `launch`)
  1: invocation or runtime error
```

### AI-Native JSON CLI Commands

All query and control subcommands emit deterministic JSON with `--json`:

```bash
tacet status --json              # Live verdict, Claude exit IP, country/ISP/ASN, active tunnels, block count
tacet check [--fast] --json      # Trigger live end-to-end Claude egress probe
tacet policy --json              # Read active policy configuration
tacet apps --json                # Per-app real outbound paths (GuardProxy / SystemProxy / Tun / DirectPhysical)
tacet history --limit 20 --json  # Recent egress IP snapshots
tacet events --limit 20 --json   # Recent IP drift, block, and recovery events
tacet lock [IP] --json           # Lock current verified exit IP (or explicit IP)
tacet unlock --json              # Release locked IP
tacet recheck --json             # Force Checking (Fail-Closed) and re-verify
tacet enable --json              # Enable protection
tacet disable --json             # Pause protection
tacet recover --json             # Manual recovery when auto_recover = false
tacet hook status --json         # Check Claude Code hook installation status
```

### Operational Commands

```bash
tacet setup                      # Inspect local apps/proxy & print 3-option guide
tacet hook install / uninstall   # Idempotently manage ~/.claude/settings.json hooks (auto-backups)
tacet launch claude-desktop      # Verify egress first, then launch Claude Desktop via Guard Proxy
tacet launch magpie              # Verify egress first, then launch Magpie via Guard Proxy
tacet wrap -- <cmd...>           # Verify egress first, then exec command via Guard Proxy
tacet pf render                  # Print auditable macOS PF rules without applying
sudo tacet pf enable / disable   # Load or offline-flush isolated anchor com.tacet.guard
tacet install-agent              # Register macOS LaunchAgent for login auto-start
tacet uninstall                  # Unload LaunchAgent, clean sockets & best-effort flush PF anchor
```

---

## Architecture

```text
  Claude Code / Claude Desktop / Magpie / Browser
                        │
        ┌───────────────┴───────────────┐
        ▼                               ▼
  [Layer 1 · Guard Proxy]        [Layer 3 · Pre-Prompt & Process Guard]
  127.0.0.1:18443 (HTTP+SOCKS5)  • tacet hook install (Claude Code Hook)
  • Zero-cache pre-connect check • tacet launch / tacet wrap (exit 75)
  • 3s Keep-Alive active probe   • SIGSTOP/SIGCONT process freeze fallback
  • Instant tunnel revocation    • lsof per-app outbound path inspector
  • Crash -> ECONNREFUSED
                        │
                        ▼
        Upstream Proxy / TUN / Sandbox (proxy-agnostic)
                        │
                        ▼
  [Layer 2 · Optional PF Anchor `com.tacet.guard`]
  • Drops physical-interface direct leaks to Anthropic CIDRs
  • Persists Fail-Closed even if daemon exits; 1-command offline flush
```

### Workspace Layout (Governed by [`cantus.toml`](cantus.toml))

| Path | Role | Invariant |
|---|---|---|
| [`crates/tacet-core`](crates/tacet-core) | Pure policy engine, Fail-Closed state machine, CIDR/IP lock, dedup, IPC, PF renderer | `#![forbid(unsafe_code)]`, zero network/IO/SQLite |
| [`crates/tacet-probe`](crates/tacet-probe) | Claude-first egress probe, Keep-Alive heartbeat, GeoIP/ASN cache, IPv6 check, `route -n monitor`, self-loop guard | Proxy-agnostic; no private proxy APIs |
| [`crates/tacet-proxy`](crates/tacet-proxy) | Mixed HTTP CONNECT + SOCKS5 Guard Proxy, singleflight pre-connect verifier, tunnel revocation | Zero TLS MITM; Fail-Closed on stale/unverified |
| [`crates/tacet-store`](crates/tacet-store) | SQLite WAL history & event timeline | Exclusive owner of `rusqlite`; metadata only |
| [`crates/tacet-cli`](crates/tacet-cli) | Single `tacet` binary (daemon, IPC, CLI, hooks, launcher, PF controller) | Unified truth for CLI, Hook & GUI |
| [`macos/`](macos) | Native Swift 6 + SwiftUI menu bar host (`Tacet.app`) | Instant floating `NSPanel`, native `UNUserNotificationCenter` |

### Verification Gates

```bash
make fmt-check lint test   # cargo fmt --check · clippy -D warnings · cargo test --workspace
make build-macos           # build & ad-hoc sign dist/Tacet.app (codesign --verify --deep --strict)
```

---

## Uninstall

```bash
tacet hook uninstall
tacet uninstall
rm -rf /Applications/Tacet.app ~/.local/bin/tacet
# Optional: remove local config & SQLite history
rm -rf ~/Library/Application\ Support/Tacet
```

---

## Security & Compliance Notes

- Tacet prevents accidental direct connections, proxy dropouts, and silent exit IP drift. It **does not** replace any service provider's regional eligibility requirements or Terms of Service.
- Tacet never decrypts HTTPS traffic, inspects credentials/cookies/request bodies, or modifies client fingerprints.
- Apps that bypass both Guard Proxy (`127.0.0.1:18443`) and `tacet hook-check` fall back to post-detection `SIGSTOP` containment rather than zero-byte pre-request blocking.

## License

MIT — see [`LICENSE-MIT`](LICENSE-MIT).
