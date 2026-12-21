use crate::ProxyError;
use crate::gate::GateController;
use crate::upstream::connect_upstream;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tracing::{debug, info, warn};

/// Runs the mixed HTTP CONNECT + SOCKS5 Guard Proxy on `listener`.
pub async fn serve(listener: TcpListener, gate: Arc<GateController>) -> Result<(), ProxyError> {
    let local_addr = listener.local_addr()?;
    info!(addr = %local_addr, "Tacet Guard Proxy listening (HTTP CONNECT + SOCKS5)");

    loop {
        let (stream, peer) = listener.accept().await?;
        let gate_clone = Arc::clone(&gate);
        tokio::spawn(async move {
            if let Err(e) = handle_client(stream, gate_clone).await {
                debug!(peer = %peer, error = %e, "proxy client ended");
            }
        });
    }
}

pub async fn bind_and_serve(
    listen_addr: &str,
    gate: Arc<GateController>,
) -> Result<SocketAddr, ProxyError> {
    let listener = TcpListener::bind(listen_addr).await?;
    let addr = listener.local_addr()?;
    tokio::spawn(async move {
        if let Err(e) = serve(listener, gate).await {
            warn!("guard proxy server stopped: {e}");
        }
    });
    Ok(addr)
}

async fn handle_client(stream: TcpStream, gate: Arc<GateController>) -> Result<(), ProxyError> {
    let mut peek = [0u8; 1];
    let n = stream.peek(&mut peek).await?;
    if n == 0 {
        return Ok(());
    }
    if peek[0] == 0x05 {
        handle_socks5(stream, gate).await
    } else {
        handle_http(stream, gate).await
    }
}

async fn handle_http(stream: TcpStream, gate: Arc<GateController>) -> Result<(), ProxyError> {
    let mut reader = BufReader::new(stream);
    let mut request_line = String::new();
    let n = reader.read_line(&mut request_line).await?;
    if n == 0 {
        return Ok(());
    }

    let mut header_lines = Vec::new();
    let mut host_header: Option<String> = None;
    loop {
        let mut line = String::new();
        let m = reader.read_line(&mut line).await?;
        if m == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((k, v)) = line.split_once(':')
            && k.eq_ignore_ascii_case("host")
        {
            host_header = Some(v.trim().to_string());
        }
        header_lines.push(line);
        if header_lines.len() > 128 {
            return Err(ProxyError::Protocol("too many headers".into()));
        }
    }

    let parts: Vec<&str> = request_line.split_whitespace().collect();
    if parts.len() < 2 {
        return Err(ProxyError::Protocol("malformed HTTP request line".into()));
    }
    let method = parts[0];
    let target = parts[1];

    if method.eq_ignore_ascii_case("CONNECT") {
        let (host, port) = parse_authority(target, 443)?;
        let mut client = reader.into_inner();
        match gate.authorize_async(&host).await {
            Ok((is_protected, upstream)) => {
                let mut remote = match connect_upstream(&upstream, &host, port).await {
                    Ok(s) => s,
                    Err(e) => {
                        let resp = b"HTTP/1.1 502 Bad Gateway\r\nX-Tacet-Guard: upstream-error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                        let _ = client.write_all(resp).await;
                        return Err(e);
                    }
                };
                client
                    .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
                    .await?;
                relay_tunnel(&mut client, &mut remote, &gate, is_protected).await;
                Ok(())
            }
            Err(reason) => {
                let body = format!("Tacet Guard Blocked: {reason}\n");
                let resp = format!(
                    "HTTP/1.1 503 Service Unavailable\r\nX-Tacet-Guard: blocked\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = client.write_all(resp.as_bytes()).await;
                let _ = client.shutdown().await;
                Ok(())
            }
        }
    } else {
        // Plain HTTP proxy request (e.g., `GET http://example.com/path HTTP/1.1`).
        let authority = extract_http_url_authority(target)
            .or(host_header)
            .ok_or_else(|| ProxyError::Protocol("missing target host in HTTP request".into()))?;
        let (host, port) = parse_authority(&authority, 80)?;
        let mut client = reader.into_inner();

        match gate.authorize_async(&host).await {
            Ok((is_protected, upstream)) => {
                let mut remote = connect_upstream(&upstream, &host, port).await?;
                let path = extract_http_url_path(target);
                let version = parts.get(2).copied().unwrap_or("HTTP/1.1");
                let mut rebuilt = format!("{method} {path} {version}\r\n");
                for h in &header_lines {
                    if !h.to_ascii_lowercase().starts_with("proxy-connection:") {
                        rebuilt.push_str(h);
                    }
                }
                rebuilt.push_str("\r\n");
                remote.write_all(rebuilt.as_bytes()).await?;
                relay_tunnel(&mut client, &mut remote, &gate, is_protected).await;
                Ok(())
            }
            Err(reason) => {
                let body = format!("Tacet Guard Blocked: {reason}\n");
                let resp = format!(
                    "HTTP/1.1 503 Service Unavailable\r\nX-Tacet-Guard: blocked\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = client.write_all(resp.as_bytes()).await;
                let _ = client.shutdown().await;
                Ok(())
            }
        }
    }
}

async fn handle_socks5(mut client: TcpStream, gate: Arc<GateController>) -> Result<(), ProxyError> {
    let mut head = [0u8; 2];
    client.read_exact(&mut head).await?;
    if head[0] != 0x05 {
        return Err(ProxyError::Protocol("not socks5".into()));
    }
    let nmethods = head[1] as usize;
    let mut methods = vec![0u8; nmethods];
    client.read_exact(&mut methods).await?;
    if !methods.contains(&0x00) {
        let _ = client.write_all(&[0x05, 0xFF]).await;
        return Err(ProxyError::Protocol("socks5 NO_AUTH required".into()));
    }
    client.write_all(&[0x05, 0x00]).await?;

    let mut req_head = [0u8; 4];
    client.read_exact(&mut req_head).await?;
    if req_head[0] != 0x05 || req_head[1] != 0x01 {
        let _ = client
            .write_all(&[0x05, 0x07, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
            .await;
        return Err(ProxyError::Protocol(
            "only SOCKS5 CONNECT is supported".into(),
        ));
    }

    let host = match req_head[3] {
        0x01 => {
            let mut b = [0u8; 4];
            client.read_exact(&mut b).await?;
            Ipv4Addr::from(b).to_string()
        }
        0x03 => {
            let mut len = [0u8; 1];
            client.read_exact(&mut len).await?;
            let mut buf = vec![0u8; len[0] as usize];
            client.read_exact(&mut buf).await?;
            String::from_utf8(buf)
                .map_err(|_| ProxyError::Protocol("invalid UTF-8 domain in SOCKS5".into()))?
        }
        0x04 => {
            let mut b = [0u8; 16];
            client.read_exact(&mut b).await?;
            Ipv6Addr::from(b).to_string()
        }
        other => {
            return Err(ProxyError::Protocol(format!(
                "unsupported SOCKS5 ATYP {other}"
            )));
        }
    };
    let mut port_bytes = [0u8; 2];
    client.read_exact(&mut port_bytes).await?;
    let port = u16::from_be_bytes(port_bytes);

    match gate.authorize_async(&host).await {
        Ok((is_protected, upstream)) => {
            let mut remote = match connect_upstream(&upstream, &host, port).await {
                Ok(s) => s,
                Err(e) => {
                    let _ = client
                        .write_all(&[0x05, 0x05, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
                        .await;
                    return Err(e);
                }
            };
            client
                .write_all(&[0x05, 0x00, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
                .await?;
            relay_tunnel(&mut client, &mut remote, &gate, is_protected).await;
            Ok(())
        }
        Err(_reason) => {
            // 0x02 = Connection not allowed by ruleset (RFC 1928)
            let _ = client
                .write_all(&[0x05, 0x02, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
                .await;
            let _ = client.shutdown().await;
            Ok(())
        }
    }
}

async fn relay_tunnel(
    client: &mut TcpStream,
    remote: &mut TcpStream,
    gate: &GateController,
    is_protected: bool,
) {
    if !is_protected {
        let _ = tokio::io::copy_bidirectional(client, remote).await;
        return;
    }

    let _guard = gate.register_tunnel();
    let mut revoke_rx = gate.subscribe_revocations();
    let initial_epoch = *revoke_rx.borrow();

    tokio::select! {
        _ = tokio::io::copy_bidirectional(client, remote) => {}
        _ = async {
            while revoke_rx.changed().await.is_ok() {
                if *revoke_rx.borrow() != initial_epoch {
                    break;
                }
            }
        } => {
            let _ = client.shutdown().await;
            let _ = remote.shutdown().await;
        }
    }
}

fn parse_authority(authority: &str, default_port: u16) -> Result<(String, u16), ProxyError> {
    let trimmed = authority.trim();
    if let Some(rest) = trimmed.strip_prefix('[') {
        let (host, after) = rest
            .split_once(']')
            .ok_or_else(|| ProxyError::Protocol("unclosed IPv6 bracket".into()))?;
        let port = after
            .strip_prefix(':')
            .and_then(|p| p.parse().ok())
            .unwrap_or(default_port);
        return Ok((host.to_string(), port));
    }
    if let Some((host, port_str)) = trimmed.rsplit_once(':')
        && let Ok(port) = port_str.parse::<u16>()
    {
        return Ok((host.to_string(), port));
    }
    if trimmed.is_empty() {
        return Err(ProxyError::Protocol("empty authority".into()));
    }
    Ok((trimmed.to_string(), default_port))
}

fn extract_http_url_authority(target: &str) -> Option<String> {
    let rest = target
        .strip_prefix("http://")
        .or_else(|| target.strip_prefix("https://"))?;
    let auth = rest.split('/').next()?;
    if auth.is_empty() {
        None
    } else {
        Some(auth.to_string())
    }
}

fn extract_http_url_path(target: &str) -> String {
    if let Some(rest) = target
        .strip_prefix("http://")
        .or_else(|| target.strip_prefix("https://"))
    {
        if let Some((_, path)) = rest.split_once('/') {
            return format!("/{path}");
        }
        return "/".into();
    }
    target.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use tacet_core::config::PolicyConfig;
    use tacet_core::model::GuardStatus;

    #[tokio::test]
    async fn blocks_protected_hosts_when_checking_and_revokes_active_tunnels() {
        // 1. Mock upstream HTTP CONNECT proxy that echoes data back.
        let upstream_listener = match TcpListener::bind("127.0.0.1:0").await {
            Ok(l) => l,
            Err(e) => {
                assert_eq!(e.to_string(), "");
                return;
            }
        };
        let upstream_addr = match upstream_listener.local_addr() {
            Ok(a) => a,
            Err(_) => return,
        };
        tokio::spawn(async move {
            while let Ok((stream, _)) = upstream_listener.accept().await {
                tokio::spawn(async move {
                    let mut r = BufReader::new(stream);
                    let mut line = String::new();
                    let _ = r.read_line(&mut line).await;
                    loop {
                        let mut h = String::new();
                        let n = r.read_line(&mut h).await.unwrap_or(0);
                        if n == 0 || h == "\r\n" {
                            break;
                        }
                    }
                    let mut s = r.into_inner();
                    let _ = s
                        .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
                        .await;
                    let mut buf = [0u8; 256];
                    while let Ok(n) = s.read(&mut buf).await {
                        if n == 0 {
                            break;
                        }
                        if s.write_all(&buf[..n]).await.is_err() {
                            break;
                        }
                    }
                });
            }
        });

        let upstream = crate::gate::UpstreamTarget::HttpProxy {
            host: "127.0.0.1".into(),
            port: upstream_addr.port(),
        };
        let policy = PolicyConfig::default();
        let gate = Arc::new(GateController::new(policy.clone(), upstream.clone()));

        let proxy_addr = match bind_and_serve("127.0.0.1:0", Arc::clone(&gate)).await {
            Ok(a) => a,
            Err(_) => return,
        };

        // 2. Initially in Checking (Fail Closed) -> HTTP CONNECT to api.anthropic.com returns 503.
        if let Ok(mut c) = TcpStream::connect(proxy_addr).await {
            let _ = c
                .write_all(
                    b"CONNECT api.anthropic.com:443 HTTP/1.1\r\nHost: api.anthropic.com:443\r\n\r\n",
                )
                .await;
            let mut resp = String::new();
            let _ = c.read_to_string(&mut resp).await;
            assert!(resp.starts_with("HTTP/1.1 503 Service Unavailable"));
            assert!(resp.contains("X-Tacet-Guard: blocked"));
        }
        assert_eq!(gate.blocked_requests_total(), 1);

        // 3. SOCKS5 CONNECT to claude.ai while Checking -> rejected with 0x02.
        if let Ok(mut s5) = TcpStream::connect(proxy_addr).await {
            let _ = s5.write_all(&[0x05, 0x01, 0x00]).await;
            let mut g = [0u8; 2];
            let _ = s5.read_exact(&mut g).await;
            assert_eq!(g, [0x05, 0x00]);
            let domain = b"claude.ai";
            let mut req = vec![0x05, 0x01, 0x00, 0x03, domain.len() as u8];
            req.extend_from_slice(domain);
            req.extend_from_slice(&443u16.to_be_bytes());
            let _ = s5.write_all(&req).await;
            let mut rep = [0u8; 10];
            let _ = s5.read_exact(&mut rep).await;
            assert_eq!(rep[1], 0x02);
        }

        // 4. Transition to Allowed -> tunnel opens and echoes bytes, then revoke cuts it immediately.
        gate.update_state(
            GuardStatus::Allowed,
            None,
            Some(Utc::now()),
            policy,
            upstream,
        );

        if let Ok(mut c) = TcpStream::connect(proxy_addr).await {
            let _ = c
                .write_all(
                    b"CONNECT api.anthropic.com:443 HTTP/1.1\r\nHost: api.anthropic.com:443\r\n\r\n",
                )
                .await;
            let mut r = BufReader::new(c);
            let mut status = String::new();
            let _ = r.read_line(&mut status).await;
            let mut empty = String::new();
            let _ = r.read_line(&mut empty).await;
            assert!(status.contains("200 Connection Established"));

            let mut c = r.into_inner();
            let _ = c.write_all(b"ping-claude").await;
            let mut echoed = [0u8; 11];
            let _ = c.read_exact(&mut echoed).await;
            assert_eq!(&echoed, b"ping-claude");
            assert_eq!(gate.active_tunnels(), 1);

            // Revoke active tunnels (simulates IP drift / proxy drop).
            let revoked = gate.revoke_active_tunnels();
            assert_eq!(revoked, 1);

            // Tunnel must close promptly.
            let mut eof_buf = [0u8; 8];
            let read_res =
                tokio::time::timeout(std::time::Duration::from_secs(2), c.read(&mut eof_buf)).await;
            assert!(matches!(read_res, Ok(Ok(0)) | Ok(Err(_))));
        }
    }

    #[tokio::test]
    async fn pre_connect_verifier_blocks_silent_ip_drift_before_dialing_upstream() {
        let upstream_hits = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let upstream_listener = match TcpListener::bind("127.0.0.1:0").await {
            Ok(l) => l,
            Err(_) => return,
        };
        let upstream_addr = match upstream_listener.local_addr() {
            Ok(a) => a,
            Err(_) => return,
        };
        let hits_clone = Arc::clone(&upstream_hits);
        tokio::spawn(async move {
            while let Ok((_s, _)) = upstream_listener.accept().await {
                hits_clone.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
        });

        let upstream = crate::gate::UpstreamTarget::HttpProxy {
            host: "127.0.0.1".into(),
            port: upstream_addr.port(),
        };
        let mut policy = PolicyConfig::default();
        policy.proxy.verify_freshness_secs = 0; // Strict 0-cache verification on every new connection.
        let gate = Arc::new(GateController::new(policy.clone(), upstream.clone()));

        // Start in Allowed, simulating a healthy proxy before silent iOA drift.
        gate.update_state(
            GuardStatus::Allowed,
            None,
            Some(Utc::now()),
            policy.clone(),
            upstream.clone(),
        );

        // PreConnectVerifier detects silent IP drift and flips gate to Blocked BEFORE upstream dial.
        let gate_for_verifier = Arc::clone(&gate);
        let policy_for_verifier = policy.clone();
        let upstream_for_verifier = upstream.clone();
        gate.set_verifier(Arc::new(move || {
            let g = Arc::clone(&gate_for_verifier);
            let p = policy_for_verifier.clone();
            let u = upstream_for_verifier.clone();
            Box::pin(async move {
                g.update_state(
                    GuardStatus::Blocked,
                    Some(tacet_core::model::BlockReason::DisallowedRegion {
                        country: "HK".into(),
                        ip: std::net::IpAddr::from([103, 7, 29, 8]),
                    }),
                    Some(Utc::now()),
                    p,
                    u,
                );
                g.revoke_active_tunnels();
            })
        }));

        let proxy_addr = match bind_and_serve("127.0.0.1:0", Arc::clone(&gate)).await {
            Ok(a) => a,
            Err(_) => return,
        };

        if let Ok(mut c) = TcpStream::connect(proxy_addr).await {
            let _ = c
                .write_all(
                    b"CONNECT api.anthropic.com:443 HTTP/1.1\r\nHost: api.anthropic.com:443\r\n\r\n",
                )
                .await;
            let mut resp = String::new();
            let _ = c.read_to_string(&mut resp).await;
            assert!(resp.starts_with("HTTP/1.1 503 Service Unavailable"));
        }
        // Crucial assertion: zero packets ever reached upstream!
        assert_eq!(upstream_hits.load(std::sync::atomic::Ordering::Relaxed), 0);
    }
}
