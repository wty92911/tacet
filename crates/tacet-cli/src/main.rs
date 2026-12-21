#![forbid(unsafe_code)]

mod daemon;
mod hooks;
mod ipc_client;
mod paths;
mod pf_ctl;

use crate::ipc_client::send_request;
use crate::paths::{LAUNCH_AGENT_LABEL, TacetPaths};
use chrono::Utc;
use clap::{Parser, Subcommand};
use std::collections::HashSet;
use std::net::IpAddr;
use std::process::ExitCode;
use tacet_core::engine::PolicyEngine;
use tacet_core::ipc::{IpcRequest, IpcResponse};
use tacet_core::model::{DaemonStatusSnapshot, GuardStatus};
use tacet_core::pf::PfMode;
use tacet_probe::egress::EgressProber;
use tacet_probe::system::{inspect_apps, query_anthropic_routes, query_system_proxy};
use tacet_store::Store;
use tokio::process::Command;

#[derive(Parser)]
#[command(
    name = "tacet",
    version,
    about = "Fail-closed macOS network egress guard for Claude (Guard Proxy + PF anchor + menu bar)"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Run the background Fail-Closed Guard Proxy, egress monitor, and Unix IPC daemon.
    Daemon,
    /// Show current protection status, exit IP, region, ISP/ASN, and active tunnels.
    Status {
        #[arg(long)]
        json: bool,
    },
    /// Run a live end-to-end Claude egress check (fails closed with non-zero exit if non-compliant).
    Check {
        #[arg(long)]
        fast: bool,
        #[arg(long)]
        json: bool,
    },
    /// Force the running daemon into Fail-Closed Checking and re-verify immediately.
    Recheck {
        #[arg(long, default_value = "manual")]
        trigger: String,
        #[arg(long)]
        json: bool,
    },
    /// Print active policy configuration (from running daemon or config.toml).
    Policy {
        #[arg(long)]
        json: bool,
    },
    /// Lock egress to the current verified exit IP (or an explicit IP).
    Lock {
        ip: Option<IpAddr>,
        #[arg(long)]
        json: bool,
    },
    /// Clear the locked exit IP.
    Unlock {
        #[arg(long)]
        json: bool,
    },
    /// Enable Claude network protection.
    Enable {
        #[arg(long)]
        json: bool,
    },
    /// Pause Claude network protection (allows traffic through).
    Disable {
        #[arg(long)]
        json: bool,
    },
    /// Manually release a block when `auto_recover = false`.
    Recover {
        #[arg(long)]
        json: bool,
    },
    /// Show per-application actual outbound paths (Claude Code, Desktop, Magpie, Browser).
    Apps {
        #[arg(long)]
        json: bool,
    },
    /// Show recent egress IP timeline from local SQLite history.
    History {
        #[arg(long, default_value_t = 20)]
        limit: usize,
        #[arg(long)]
        json: bool,
    },
    /// Show recent anomaly, block, and recovery events.
    Events {
        #[arg(long, default_value_t = 20)]
        limit: usize,
        #[arg(long)]
        json: bool,
    },
    /// Pre-launch Fail-Closed wrapper: verifies Claude egress before exec'ing command via Guard Proxy.
    Wrap {
        #[arg(required = true, trailing_var_arg = true)]
        cmd: Vec<String>,
    },
    /// Launch a supported app (`claude-desktop`, `magpie`, `claude`) through Tacet Guard Proxy after live verification.
    Launch {
        #[arg(value_enum)]
        target: LaunchTarget,
    },
    /// Manage Claude Code pre-prompt Fail-Closed hooks (`install`, `uninstall`, `status`).
    Hook {
        #[command(subcommand)]
        action: HookAction,
    },
    /// Inspect your environment and print a simple 3-option onboarding guide.
    Setup,
    /// Claude Code SessionStart / UserPromptSubmit Fail-Closed hook (exits 2 if blocked).
    HookCheck,
    /// Manage the isolated macOS PF kernel anchor (`com.tacet.guard`).
    Pf {
        #[command(subcommand)]
        action: PfAction,
    },
    /// Install a macOS LaunchAgent so `tacet daemon` starts automatically at login.
    InstallAgent,
    /// Remove LaunchAgent, flush PF anchor if active, and clean up runtime sockets.
    Uninstall,
}

#[derive(clap::ValueEnum, Clone, Copy, Debug)]
enum LaunchTarget {
    ClaudeDesktop,
    Magpie,
    Claude,
}

#[derive(Subcommand)]
enum HookAction {
    /// Install Fail-Closed SessionStart & UserPromptSubmit hooks into ~/.claude/settings.json.
    Install {
        #[arg(long)]
        json: bool,
    },
    /// Remove Tacet hooks from ~/.claude/settings.json cleanly.
    Uninstall {
        #[arg(long)]
        json: bool,
    },
    /// Check whether Tacet Claude Code hooks are installed.
    Status {
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
enum PfAction {
    /// Print auditable PF anchor rules without applying them.
    Render {
        #[arg(long)]
        block_all: bool,
    },
    /// Load tunnel-only anti-leak PF rules into `com.tacet.guard` (requires sudo).
    Enable,
    /// Load full block rules for protected Claude CIDRs into `com.tacet.guard` (requires sudo).
    Block,
    /// Flush `com.tacet.guard` completely (offline emergency recovery; requires sudo).
    Disable,
    /// Show active rules in `com.tacet.guard` (requires sudo).
    Status,
}

#[tokio::main]
async fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_target(false)
        .init();

    let cli = Cli::parse();
    let paths = TacetPaths::resolve();

    match run(cli.command, paths).await {
        Ok(code) => code,
        Err(msg) => {
            eprintln!("tacet error: {msg}");
            ExitCode::from(1)
        }
    }
}

async fn run(cmd: Commands, paths: TacetPaths) -> Result<ExitCode, String> {
    match cmd {
        Commands::Daemon => {
            daemon::run_daemon(paths).await?;
            Ok(ExitCode::SUCCESS)
        }

        Commands::Status { json } => {
            let resp = send_request(&paths.socket_file, &IpcRequest::GetStatus).await?;
            match resp {
                IpcResponse::Status(s) => {
                    if json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&s).map_err(|e| e.to_string())?
                        );
                    } else {
                        print_status(&s);
                    }
                    Ok(if s.status.is_passing() {
                        ExitCode::SUCCESS
                    } else {
                        ExitCode::from(75)
                    })
                }
                IpcResponse::Error { message } => Err(message),
                _ => Err("unexpected IPC response".into()),
            }
        }

        Commands::Check { fast, json } => {
            // Try running daemon first; otherwise execute standalone Fail-Closed check.
            if let Ok(IpcResponse::Status(s)) = send_request(
                &paths.socket_file,
                &IpcRequest::TriggerRecheck {
                    trigger: "cli_check".into(),
                },
            )
            .await
            {
                if json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&s).map_err(|e| e.to_string())?
                    );
                } else {
                    print_status(&s);
                }
                return Ok(if s.status.is_passing() {
                    ExitCode::SUCCESS
                } else {
                    ExitCode::from(75)
                });
            }

            let cfg = paths.load_or_create_config()?;
            let prober = EgressProber::new();
            let res = if fast {
                prober
                    .probe_fast(
                        cfg.proxy.upstream_proxy.as_deref(),
                        Some(&cfg.proxy.listen_addr),
                    )
                    .await
            } else {
                prober
                    .probe(
                        cfg.proxy.upstream_proxy.as_deref(),
                        Some(&cfg.proxy.listen_addr),
                    )
                    .await
            };

            let mut engine = PolicyEngine::new(cfg.clone());
            let outcome = engine.evaluate_probe(res.map_err(|e| e.to_string()), Utc::now());
            let snap = DaemonStatusSnapshot {
                status: outcome.status,
                block_reason_text: outcome.block_reason.as_ref().map(|r| r.summary_zh()),
                block_reason: outcome.block_reason,
                current_egress: engine.current_egress().cloned(),
                last_ip_change_at: engine.last_ip_change_at(),
                last_check_at: engine.last_check_at(),
                active_tunnels: 0,
                blocked_requests_total: 0,
                pf_anchor_active: false,
                proxy_listen_addr: cfg.proxy.listen_addr,
                locked_ip: cfg.locked_ip,
                awaiting_manual_recovery: engine.awaiting_manual_recovery(),
                protection_enabled: cfg.protection_enabled,
                latest_notification: None,
            };

            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&snap).map_err(|e| e.to_string())?
                );
            } else {
                print_status(&snap);
            }

            Ok(if snap.status.is_passing() {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(75)
            })
        }

        Commands::Recheck { trigger, json } => {
            let resp =
                send_request(&paths.socket_file, &IpcRequest::TriggerRecheck { trigger }).await?;
            match resp {
                IpcResponse::Status(s) => {
                    if json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&s).map_err(|e| e.to_string())?
                        );
                    } else {
                        print_status(&s);
                    }
                    Ok(if s.status.is_passing() {
                        ExitCode::SUCCESS
                    } else {
                        ExitCode::from(75)
                    })
                }
                IpcResponse::Error { message } => Err(message),
                _ => Err("unexpected IPC response".into()),
            }
        }

        Commands::Policy { json } => {
            let cfg = match send_request(&paths.socket_file, &IpcRequest::GetPolicy).await {
                Ok(IpcResponse::Policy(p)) => *p,
                _ => paths.load_or_create_config()?,
            };
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&cfg).map_err(|e| e.to_string())?
                );
            } else {
                println!("{}", cfg.to_toml_string().map_err(|e| e.to_string())?);
            }
            Ok(ExitCode::SUCCESS)
        }

        Commands::Lock { ip, json } => {
            let req = match ip {
                Some(addr) => IpcRequest::LockIp { ip: addr },
                None => IpcRequest::LockCurrentIp,
            };
            match send_request(&paths.socket_file, &req).await {
                Ok(IpcResponse::Ok { message }) => {
                    if json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&serde_json::json!({
                                "ok": true,
                                "message": message,
                            }))
                            .map_err(|e| e.to_string())?
                        );
                    } else {
                        println!("{message}");
                    }
                    Ok(ExitCode::SUCCESS)
                }
                Ok(IpcResponse::Error { message }) => Err(message),
                Err(_) => {
                    let Some(addr) = ip else {
                        return Err(
                            "daemon not running; pass an explicit IP or start `tacet daemon`"
                                .into(),
                        );
                    };
                    let mut cfg = paths.load_or_create_config()?;
                    cfg.locked_ip = Some(addr);
                    paths.save_config(&cfg)?;
                    let msg = format!(
                        "Locked egress IP to {addr} in {}",
                        paths.config_file.display()
                    );
                    if json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&serde_json::json!({
                                "ok": true,
                                "locked_ip": addr.to_string(),
                                "message": msg,
                            }))
                            .map_err(|e| e.to_string())?
                        );
                    } else {
                        println!("{msg}");
                    }
                    Ok(ExitCode::SUCCESS)
                }
                _ => Err("unexpected IPC response".into()),
            }
        }

        Commands::Unlock { json } => {
            match send_request(&paths.socket_file, &IpcRequest::UnlockIp).await {
                Ok(IpcResponse::Ok { message }) => {
                    if json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&serde_json::json!({
                                "ok": true,
                                "message": message,
                            }))
                            .map_err(|e| e.to_string())?
                        );
                    } else {
                        println!("{message}");
                    }
                    Ok(ExitCode::SUCCESS)
                }
                Ok(IpcResponse::Error { message }) => Err(message),
                Err(_) => {
                    let mut cfg = paths.load_or_create_config()?;
                    cfg.locked_ip = None;
                    paths.save_config(&cfg)?;
                    let msg = format!("Unlocked egress IP in {}", paths.config_file.display());
                    if json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&serde_json::json!({
                                "ok": true,
                                "message": msg,
                            }))
                            .map_err(|e| e.to_string())?
                        );
                    } else {
                        println!("{msg}");
                    }
                    Ok(ExitCode::SUCCESS)
                }
                _ => Err("unexpected IPC response".into()),
            }
        }

        Commands::Enable { json } | Commands::Disable { json } => {
            let enabled = matches!(cmd, Commands::Enable { .. });
            match send_request(&paths.socket_file, &IpcRequest::SetProtection { enabled }).await {
                Ok(IpcResponse::Status(s)) => {
                    if json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&s).map_err(|e| e.to_string())?
                        );
                    } else {
                        print_status(&s);
                    }
                    Ok(ExitCode::SUCCESS)
                }
                Ok(IpcResponse::Error { message }) => Err(message),
                Err(_) => {
                    let mut cfg = paths.load_or_create_config()?;
                    cfg.protection_enabled = enabled;
                    paths.save_config(&cfg)?;
                    let msg = format!(
                        "Protection {} in {}",
                        if enabled { "enabled" } else { "disabled" },
                        paths.config_file.display()
                    );
                    if json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&serde_json::json!({
                                "ok": true,
                                "protection_enabled": enabled,
                                "message": msg,
                            }))
                            .map_err(|e| e.to_string())?
                        );
                    } else {
                        println!("{msg}");
                    }
                    Ok(ExitCode::SUCCESS)
                }
                _ => Err("unexpected IPC response".into()),
            }
        }

        Commands::Recover { json } => {
            let resp = send_request(&paths.socket_file, &IpcRequest::ManualRecover).await?;
            match resp {
                IpcResponse::Status(s) => {
                    if json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&s).map_err(|e| e.to_string())?
                        );
                    } else {
                        print_status(&s);
                    }
                    Ok(ExitCode::SUCCESS)
                }
                IpcResponse::Error { message } => Err(message),
                _ => Err("unexpected IPC response".into()),
            }
        }

        Commands::Apps { json } => {
            let reports = match send_request(&paths.socket_file, &IpcRequest::GetApps).await {
                Ok(IpcResponse::Apps(a)) => a,
                _ => {
                    let cfg = paths.load_or_create_config()?;
                    let port = cfg
                        .proxy
                        .listen_addr
                        .rsplit_once(':')
                        .and_then(|(_, p)| p.parse::<u16>().ok())
                        .unwrap_or(18443);
                    let (sys, route) = tokio::join!(query_system_proxy(), query_anthropic_routes());
                    inspect_apps(
                        &cfg.apps,
                        port,
                        sys.primary_port,
                        route.is_ipv4_tun(),
                        &HashSet::new(),
                    )
                    .await
                }
            };
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&reports).map_err(|e| e.to_string())?
                );
            } else {
                for r in &reports {
                    let leak = if r.is_direct_leak {
                        " [DIRECT LEAK!]"
                    } else {
                        ""
                    };
                    let frozen = if r.is_frozen { " [FROZEN]" } else { "" };
                    println!(
                        "{:<16} path={:<14?} pids={:?} action={:?}{}{}",
                        r.app_name, r.path_kind, r.pids, r.configured_action, leak, frozen
                    );
                }
            }
            Ok(ExitCode::SUCCESS)
        }

        Commands::History { limit, json } => {
            let hist =
                match send_request(&paths.socket_file, &IpcRequest::GetHistory { limit }).await {
                    Ok(IpcResponse::History(h)) => h,
                    _ => {
                        let store = Store::open(&paths.db_file).map_err(|e| e.to_string())?;
                        store.recent_egress(limit).map_err(|e| e.to_string())?
                    }
                };
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&hist).map_err(|e| e.to_string())?
                );
            } else if hist.is_empty() {
                println!("No egress history recorded yet.");
            } else {
                for h in hist {
                    println!(
                        "{}  {:15}  {:4}  {} ({})  via {}",
                        h.checked_at.format("%Y-%m-%d %H:%M:%S UTC"),
                        h.exit_ip,
                        h.country,
                        h.isp.as_deref().unwrap_or("-"),
                        h.asn.as_deref().unwrap_or("-"),
                        h.transport.display_label()
                    );
                }
            }
            Ok(ExitCode::SUCCESS)
        }

        Commands::Events { limit, json } => {
            let events =
                match send_request(&paths.socket_file, &IpcRequest::GetEvents { limit }).await {
                    Ok(IpcResponse::Events(e)) => e,
                    _ => {
                        let store = Store::open(&paths.db_file).map_err(|e| e.to_string())?;
                        store.recent_events(limit).map_err(|e| e.to_string())?
                    }
                };
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&events).map_err(|e| e.to_string())?
                );
            } else if events.is_empty() {
                println!("No guard events recorded yet.");
            } else {
                for ev in events {
                    println!(
                        "{}  [{:?}] {} — {}",
                        ev.timestamp.format("%Y-%m-%d %H:%M:%S UTC"),
                        ev.severity,
                        ev.title,
                        ev.detail
                    );
                }
            }
            Ok(ExitCode::SUCCESS)
        }

        Commands::Wrap { cmd } => {
            let (program, args) = cmd
                .split_first()
                .ok_or_else(|| "missing command to wrap".to_string())?;

            let cfg = paths.load_or_create_config()?;
            let status = match send_request(&paths.socket_file, &IpcRequest::GetStatus).await {
                Ok(IpcResponse::Status(s)) => s,
                _ => {
                    // Daemon not running -> perform standalone Fail-Closed check!
                    let prober = EgressProber::new();
                    let res = prober
                        .probe_fast(
                            cfg.proxy.upstream_proxy.as_deref(),
                            Some(&cfg.proxy.listen_addr),
                        )
                        .await;
                    let mut eng = PolicyEngine::new(cfg.clone());
                    let out = eng.evaluate_probe(res.map_err(|e| e.to_string()), Utc::now());
                    if !out.status.is_passing() {
                        let reason = out
                            .block_reason
                            .map(|r| r.summary_zh())
                            .unwrap_or_else(|| "egress check failed".into());
                        eprintln!("🔴 [tacet wrap] 拒绝启动 `{program}`：{reason}");
                        return Ok(ExitCode::from(75));
                    }
                    // Safe to run standalone; keep existing proxy environment.
                    let st = Command::new(program)
                        .args(args)
                        .status()
                        .await
                        .map_err(|e| format!("failed to launch `{program}`: {e}"))?;
                    return Ok(ExitCode::from(st.code().unwrap_or(1) as u8));
                }
            };

            if !status.status.is_passing() {
                let reason = status
                    .block_reason_text
                    .unwrap_or_else(|| "当前出口未通过校验".into());
                eprintln!("🔴 [tacet wrap] 拒绝启动 `{program}`：{reason}");
                return Ok(ExitCode::from(75));
            }

            let guard_url = format!("http://{}", status.proxy_listen_addr);
            let existing_no_proxy = std::env::var("NO_PROXY").unwrap_or_default();
            let no_proxy = if existing_no_proxy.is_empty() {
                "127.0.0.1,localhost,::1".to_string()
            } else {
                format!("127.0.0.1,localhost,::1,{existing_no_proxy}")
            };

            let st = Command::new(program)
                .args(args)
                .env("HTTP_PROXY", &guard_url)
                .env("HTTPS_PROXY", &guard_url)
                .env("ALL_PROXY", &guard_url)
                .env("http_proxy", &guard_url)
                .env("https_proxy", &guard_url)
                .env("all_proxy", &guard_url)
                .env("NO_PROXY", &no_proxy)
                .env("no_proxy", &no_proxy)
                .status()
                .await
                .map_err(|e| format!("failed to launch `{program}`: {e}"))?;
            Ok(ExitCode::from(st.code().unwrap_or(1) as u8))
        }

        Commands::Launch { target } => {
            // Always run a fresh pre-launch end-to-end verification before opening the app.
            let snapshot = match send_request(
                &paths.socket_file,
                &IpcRequest::TriggerRecheck {
                    trigger: "pre_launch".into(),
                },
            )
            .await
            {
                Ok(IpcResponse::Status(s)) => *s,
                _ => {
                    return Err(
                        "Tacet daemon is not running. Open Tacet.app or run `tacet daemon` first so Guard Proxy (127.0.0.1:18443) is active."
                            .into(),
                    );
                }
            };

            if !snapshot.status.is_passing() {
                let reason = snapshot
                    .block_reason_text
                    .unwrap_or_else(|| "当前出口未通过校验".into());
                eprintln!("🔴 [tacet launch] 拒绝启动 {:?}：{reason}", target);
                return Ok(ExitCode::from(75));
            }

            let guard_url = format!("http://{}", snapshot.proxy_listen_addr);
            let no_proxy = "127.0.0.1,localhost,::1";

            match target {
                LaunchTarget::ClaudeDesktop => {
                    let st = Command::new("/usr/bin/open")
                        .args([
                            "-a",
                            "Claude",
                            "--args",
                            &format!("--proxy-server={guard_url}"),
                            "--proxy-bypass-list=127.0.0.1;localhost",
                        ])
                        .status()
                        .await
                        .map_err(|e| format!("failed to launch Claude Desktop: {e}"))?;
                    if st.success() {
                        println!(
                            "🟢 已通过 Guard Proxy ({guard_url}) 启动 Claude Desktop（事前核验通过）"
                        );
                        Ok(ExitCode::SUCCESS)
                    } else {
                        Err("Claude Desktop (/Applications/Claude.app) not found or failed to launch".into())
                    }
                }
                LaunchTarget::Magpie => {
                    let magpie_bin = "/Applications/magpie.app/Contents/MacOS/magpie";
                    if !std::path::Path::new(magpie_bin).exists() {
                        return Err("Magpie not found at /Applications/magpie.app".into());
                    }
                    let _ = Command::new(magpie_bin)
                        .arg("gui")
                        .env("HTTP_PROXY", &guard_url)
                        .env("HTTPS_PROXY", &guard_url)
                        .env("ALL_PROXY", &guard_url)
                        .env("http_proxy", &guard_url)
                        .env("https_proxy", &guard_url)
                        .env("all_proxy", &guard_url)
                        .env("NO_PROXY", no_proxy)
                        .env("no_proxy", no_proxy)
                        .spawn()
                        .map_err(|e| format!("failed to launch Magpie: {e}"))?;
                    println!("🟢 已通过 Guard Proxy ({guard_url}) 启动 Magpie（事前核验通过）");
                    Ok(ExitCode::SUCCESS)
                }
                LaunchTarget::Claude => {
                    let st = Command::new("claude")
                        .env("HTTP_PROXY", &guard_url)
                        .env("HTTPS_PROXY", &guard_url)
                        .env("ALL_PROXY", &guard_url)
                        .env("http_proxy", &guard_url)
                        .env("https_proxy", &guard_url)
                        .env("all_proxy", &guard_url)
                        .env("NO_PROXY", no_proxy)
                        .env("no_proxy", no_proxy)
                        .status()
                        .await
                        .map_err(|e| format!("failed to launch `claude`: {e}"))?;
                    Ok(ExitCode::from(st.code().unwrap_or(1) as u8))
                }
            }
        }

        Commands::Hook { action } => {
            let settings_path = hooks::default_claude_settings_path();
            match action {
                HookAction::Install { json } => {
                    let bin = std::env::current_exe()
                        .ok()
                        .and_then(|p| p.to_str().map(ToString::to_string))
                        .unwrap_or_else(|| "tacet".into());
                    let msg = hooks::install_claude_hooks(&settings_path, &bin)?;
                    if json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&serde_json::json!({
                                "ok": true,
                                "installed": true,
                                "settings_path": settings_path.display().to_string(),
                                "message": msg,
                            }))
                            .map_err(|e| e.to_string())?
                        );
                    } else {
                        println!("✓ {msg}");
                        println!("  备份已保存到 {}.tacet.bak", settings_path.display());
                    }
                    Ok(ExitCode::SUCCESS)
                }
                HookAction::Uninstall { json } => {
                    let msg = hooks::uninstall_claude_hooks(&settings_path)?;
                    if json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&serde_json::json!({
                                "ok": true,
                                "installed": false,
                                "message": msg,
                            }))
                            .map_err(|e| e.to_string())?
                        );
                    } else {
                        println!("✓ {msg}");
                    }
                    Ok(ExitCode::SUCCESS)
                }
                HookAction::Status { json } => {
                    let installed = hooks::is_hook_installed(&settings_path);
                    if json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&serde_json::json!({
                                "installed": installed,
                                "settings_path": settings_path.display().to_string(),
                            }))
                            .map_err(|e| e.to_string())?
                        );
                    } else {
                        println!(
                            "Claude Code pre-prompt hook: {} ({})",
                            if installed { "已安装" } else { "未安装" },
                            settings_path.display()
                        );
                    }
                    Ok(ExitCode::SUCCESS)
                }
            }
        }

        Commands::Setup => {
            print_setup_guide(&paths).await;
            Ok(ExitCode::SUCCESS)
        }

        Commands::HookCheck => {
            // Designed for Claude Code SessionStart / UserPromptSubmit hooks.
            // Exit 0 = allow; Exit 2 = fail-closed block with reason printed to stderr.
            let status_res = send_request(&paths.socket_file, &IpcRequest::GetStatus).await;
            let snapshot = match status_res {
                Ok(IpcResponse::Status(s)) => {
                    let cfg = paths.load_or_create_config().unwrap_or_default();
                    let stale = cfg.proxy.verify_freshness_secs == 0
                        || s.last_check_at.is_none_or(|ts| {
                            Utc::now().signed_duration_since(ts).num_seconds().max(0) as u64
                                >= cfg.proxy.verify_freshness_secs
                        });
                    if stale && s.protection_enabled {
                        match send_request(
                            &paths.socket_file,
                            &IpcRequest::TriggerRecheck {
                                trigger: "claude_hook".into(),
                            },
                        )
                        .await
                        {
                            Ok(IpcResponse::Status(fresh)) => fresh,
                            _ => s,
                        }
                    } else {
                        s
                    }
                }
                _ => {
                    // Daemon not running -> standalone Fail-Closed fast check!
                    let cfg = paths.load_or_create_config()?;
                    if !cfg.protection_enabled {
                        return Ok(ExitCode::SUCCESS);
                    }
                    let prober = EgressProber::new();
                    let res = prober
                        .probe_fast(
                            cfg.proxy.upstream_proxy.as_deref(),
                            Some(&cfg.proxy.listen_addr),
                        )
                        .await;
                    let mut eng = PolicyEngine::new(cfg.clone());
                    let out = eng.evaluate_probe(res.map_err(|e| e.to_string()), Utc::now());
                    if out.status.is_passing() {
                        return Ok(ExitCode::SUCCESS);
                    }
                    let reason = out
                        .block_reason
                        .map(|r| r.summary_zh())
                        .unwrap_or_else(|| "无法确认 Claude 出口安全".into());
                    eprintln!("🔴 [Tacet Guard] 已阻断 Claude 请求：{reason}");
                    return Ok(ExitCode::from(2));
                }
            };

            if snapshot.status.is_passing() {
                Ok(ExitCode::SUCCESS)
            } else {
                let reason = snapshot
                    .block_reason_text
                    .unwrap_or_else(|| "出口不符合允许策略".into());
                eprintln!("🔴 [Tacet Guard] 已阻断 Claude 请求：{reason}");
                Ok(ExitCode::from(2))
            }
        }

        Commands::Pf { action } => {
            let cfg = paths.load_or_create_config()?;
            match action {
                PfAction::Render { block_all } => {
                    let mode = if block_all {
                        PfMode::BlockAllProtected
                    } else {
                        PfMode::AllowViaTunnelOnly
                    };
                    let rules = pf_ctl::render_rules_for_config(&cfg, mode).await;
                    print!("{rules}");
                    Ok(ExitCode::SUCCESS)
                }
                PfAction::Enable => {
                    let rules = pf_ctl::apply_anchor(&cfg, PfMode::AllowViaTunnelOnly).await?;
                    println!("Loaded PF anchor com.tacet.guard (AllowViaTunnelOnly):\n{rules}");
                    Ok(ExitCode::SUCCESS)
                }
                PfAction::Block => {
                    let rules = pf_ctl::apply_anchor(&cfg, PfMode::BlockAllProtected).await?;
                    println!("Loaded PF anchor com.tacet.guard (BlockAllProtected):\n{rules}");
                    Ok(ExitCode::SUCCESS)
                }
                PfAction::Disable => {
                    let msg = pf_ctl::flush_anchor().await?;
                    println!("{msg}");
                    Ok(ExitCode::SUCCESS)
                }
                PfAction::Status => {
                    let out = pf_ctl::anchor_status().await?;
                    if out.trim().is_empty() {
                        println!("PF anchor com.tacet.guard has no active rules.");
                    } else {
                        print!("{out}");
                    }
                    Ok(ExitCode::SUCCESS)
                }
            }
        }

        Commands::InstallAgent => {
            let exe = std::env::current_exe()
                .map_err(|e| format!("failed to resolve current binary path: {e}"))?;
            if let Some(parent) = paths.launch_agent_plist.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            let log_dir = paths.data_dir.join("logs");
            std::fs::create_dir_all(&log_dir).map_err(|e| e.to_string())?;
            let plist = format!(
                r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>{LAUNCH_AGENT_LABEL}</string>
    <key>ProgramArguments</key>
    <array>
        <string>{}</string>
        <string>daemon</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
    <key>KeepAlive</key>
    <true/>
    <key>StandardOutPath</key>
    <string>{}</string>
    <key>StandardErrorPath</key>
    <string>{}</string>
</dict>
</plist>
"#,
                exe.display(),
                log_dir.join("daemon.out.log").display(),
                log_dir.join("daemon.err.log").display(),
            );
            std::fs::write(&paths.launch_agent_plist, plist).map_err(|e| e.to_string())?;
            let _ = Command::new("/bin/launchctl")
                .args(["unload", "-w"])
                .arg(&paths.launch_agent_plist)
                .status()
                .await;
            let status = Command::new("/bin/launchctl")
                .args(["load", "-w"])
                .arg(&paths.launch_agent_plist)
                .status()
                .await
                .map_err(|e| e.to_string())?;
            if status.success() {
                println!(
                    "Installed and started LaunchAgent at {}",
                    paths.launch_agent_plist.display()
                );
                Ok(ExitCode::SUCCESS)
            } else {
                Err("launchctl load failed".into())
            }
        }

        Commands::Uninstall => {
            if paths.launch_agent_plist.exists() {
                let _ = Command::new("/bin/launchctl")
                    .args(["unload", "-w"])
                    .arg(&paths.launch_agent_plist)
                    .status()
                    .await;
                let _ = std::fs::remove_file(&paths.launch_agent_plist);
            }
            // Best-effort flush of PF anchor (succeeds if run with sudo; harmless otherwise).
            let _ = pf_ctl::flush_anchor().await;
            let _ = std::fs::remove_file(&paths.socket_file);
            let _ = std::fs::remove_file(&paths.pid_file);
            println!(
                "Uninstalled LaunchAgent and cleaned runtime sockets.\nConfig and history preserved in {} (delete manually for full wipe).\nIf PF anchor was enabled with sudo, run: sudo pfctl -a com.tacet.guard -F all",
                paths.data_dir.display()
            );
            Ok(ExitCode::SUCCESS)
        }
    }
}

fn print_status(s: &DaemonStatusSnapshot) {
    println!(
        "{} Tacet — {} ({:?})",
        s.status.indicator_emoji(),
        s.status.label_zh(),
        s.status
    );
    if let Some(ref reason) = s.block_reason_text {
        println!("  阻断原因 : {reason}");
    }
    if let Some(ref e) = s.current_egress {
        let loc = match (&e.city, &e.region) {
            (Some(c), Some(r)) => format!("{} · {c}, {r}", e.country),
            (None, Some(r)) => format!("{} · {r}", e.country),
            _ => e.country.clone(),
        };
        let colo = e
            .colo
            .as_deref()
            .map(|c| format!(" (PoP: {c})"))
            .unwrap_or_default();
        println!("  Claude出口: {}  [{loc}]{colo}", e.exit_ip);
        println!(
            "  运营商/ASN: {} ({})",
            e.isp.as_deref().unwrap_or("未知"),
            e.asn.as_deref().unwrap_or("-")
        );
        println!("  链路形态  : {}", e.transport.display_label());
        if let Some(ref v6) = e.ipv6 {
            println!(
                "  IPv6 出口 : {} ({}, {})",
                v6.ip,
                v6.country.as_deref().unwrap_or("?"),
                v6.asn.as_deref().unwrap_or("-")
            );
        } else {
            println!("  IPv6 出口 : 不可达 / 已关闭（无泄露）");
        }
        if let Some(gen_ip) = e.general_exit_ip
            && gen_ip != e.exit_ip
        {
            println!(
                "  通用出口  : {} ({}) [分流与 Claude 不同]",
                gen_ip,
                e.general_country.as_deref().unwrap_or("?")
            );
        }
        println!("  探测耗时  : {} ms", e.probe_latency_ms);
    } else {
        println!("  Claude出口: 尚未获取到已验证出口");
    }
    if let Some(locked) = s.locked_ip {
        println!("  锁定 IP   : {locked}");
    }
    if let Some(changed) = s.last_ip_change_at {
        println!("  上次变 IP : {}", changed.format("%Y-%m-%d %H:%M:%S UTC"));
    }
    println!(
        "  GuardProxy: http://{}  (活跃受保护隧道: {}, 累计拦截: {})",
        s.proxy_listen_addr, s.active_tunnels, s.blocked_requests_total
    );
    if s.status == GuardStatus::Blocked && s.awaiting_manual_recovery {
        println!("  恢复提示  : 出口已通过检查，运行 `tacet recover` 解除阻断");
    }
}

async fn print_setup_guide(paths: &TacetPaths) {
    let cfg = paths.load_or_create_config().unwrap_or_default();
    let hook_ok = hooks::is_hook_installed(&hooks::default_claude_settings_path());
    let has_claude_desktop = std::path::Path::new("/Applications/Claude.app").exists();
    let has_magpie = std::path::Path::new("/Applications/magpie.app").exists();
    let sys_proxy = query_system_proxy().await;
    let upstream_hint = cfg
        .proxy
        .upstream_proxy
        .clone()
        .or_else(|| sys_proxy.preferred_proxy_url_excluding(Some(&cfg.proxy.listen_addr)))
        .unwrap_or_else(|| "http://127.0.0.1:7890".into());

    println!("Tacet 事前拦截接入向导（任选其一，无需全配）");
    println!("────────────────────────────────────────────");
    println!(
        "当前检测：Guard Proxy = http://{} | Claude Hook = {} | Claude Desktop = {} | Magpie = {}",
        cfg.proxy.listen_addr,
        if hook_ok { "已安装" } else { "未安装" },
        if has_claude_desktop {
            "已安装"
        } else {
            "未检测到"
        },
        if has_magpie {
            "已安装"
        } else {
            "未检测到"
        },
    );
    println!();
    println!("【方式 1 · 最省心】Claude Code 发消息前自动现验（零改代理）");
    println!("  tacet hook install");
    println!("  -> 每次会话启动与按回车前同步核验真出口，不合规直接拦在发送前。");
    println!();
    println!("【方式 2 · 单应用 0 字节事前拦截】不改系统代理，仅隔离指定应用");
    println!("  tacet launch claude-desktop    # 带 Guard Proxy 启动 Claude Desktop");
    println!("  tacet launch magpie            # 带 Guard Proxy 启动 Magpie");
    println!("  tacet wrap -- claude           # 带 Guard Proxy 启动 Claude CLI");
    println!();
    println!("【方式 3 · 全应用无缝串联】同时覆盖浏览器、Magpie、Claude Desktop");
    println!("  1) 在 {} 设置：", paths.config_file.display());
    println!("     upstream_proxy = \"{upstream_hint}\"");
    println!(
        "  2) 将 macOS 系统代理（或浏览器 SwitchyOmega）指向 http://{}",
        cfg.proxy.listen_addr
    );
    println!("  -> 非 Claude 域名透明直通上游，仅 Claude 域名执行事前现验与秒断。");
}
