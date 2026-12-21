use crate::ProxyError;
use crate::gate::UpstreamTarget;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;

/// Opens a TCP tunnel to `(target_host, target_port)` via the configured upstream
/// (direct TUN, upstream HTTP CONNECT proxy, or upstream SOCKS5 proxy).
pub async fn connect_upstream(
    upstream: &UpstreamTarget,
    target_host: &str,
    target_port: u16,
) -> Result<TcpStream, ProxyError> {
    match upstream {
        UpstreamTarget::Direct => TcpStream::connect((target_host, target_port))
            .await
            .map_err(|e| ProxyError::Upstream(format!("direct connect failed: {e}"))),

        UpstreamTarget::HttpProxy { host, port } => {
            let mut stream = TcpStream::connect((host.as_str(), *port))
                .await
                .map_err(|e| ProxyError::Upstream(format!("http proxy {host}:{port}: {e}")))?;

            let req = format!(
                "CONNECT {target_host}:{target_port} HTTP/1.1\r\nHost: {target_host}:{target_port}\r\nProxy-Connection: keep-alive\r\n\r\n"
            );
            stream.write_all(req.as_bytes()).await?;

            let mut reader = BufReader::new(stream);
            let mut status_line = String::new();
            let n = reader.read_line(&mut status_line).await?;
            if n == 0 {
                return Err(ProxyError::Upstream(
                    "upstream proxy closed during CONNECT".into(),
                ));
            }
            if !status_line.contains(" 200") {
                return Err(ProxyError::Upstream(format!(
                    "upstream proxy rejected CONNECT: {}",
                    status_line.trim()
                )));
            }
            loop {
                let mut hdr = String::new();
                let m = reader.read_line(&mut hdr).await?;
                if m == 0 || hdr == "\r\n" || hdr == "\n" {
                    break;
                }
            }
            Ok(reader.into_inner())
        }

        UpstreamTarget::Socks5Proxy { host, port } => {
            let mut stream = TcpStream::connect((host.as_str(), *port))
                .await
                .map_err(|e| ProxyError::Upstream(format!("socks5 proxy {host}:{port}: {e}")))?;

            // Greeting: VER=5, NMETHODS=1, METHOD=NO_AUTH(0)
            stream.write_all(&[0x05, 0x01, 0x00]).await?;
            let mut greeting_resp = [0u8; 2];
            stream.read_exact(&mut greeting_resp).await?;
            if greeting_resp != [0x05, 0x00] {
                return Err(ProxyError::Upstream(
                    "upstream socks5 rejected NO_AUTH".into(),
                ));
            }

            // Request: VER=5, CMD=CONNECT(1), RSV=0, ATYP=DOMAIN(3)
            let domain_bytes = target_host.as_bytes();
            if domain_bytes.len() > 255 {
                return Err(ProxyError::Protocol("target hostname > 255 bytes".into()));
            }
            let mut req = Vec::with_capacity(7 + domain_bytes.len());
            req.extend_from_slice(&[0x05, 0x01, 0x00, 0x03, domain_bytes.len() as u8]);
            req.extend_from_slice(domain_bytes);
            req.extend_from_slice(&target_port.to_be_bytes());
            stream.write_all(&req).await?;

            let mut head = [0u8; 4];
            stream.read_exact(&mut head).await?;
            if head[0] != 0x05 || head[1] != 0x00 {
                return Err(ProxyError::Upstream(format!(
                    "upstream socks5 connect failed (rep={})",
                    head[1]
                )));
            }
            match head[3] {
                0x01 => {
                    let mut rest = [0u8; 6];
                    stream.read_exact(&mut rest).await?;
                }
                0x03 => {
                    let mut len = [0u8; 1];
                    stream.read_exact(&mut len).await?;
                    let mut rest = vec![0u8; len[0] as usize + 2];
                    stream.read_exact(&mut rest).await?;
                }
                0x04 => {
                    let mut rest = [0u8; 18];
                    stream.read_exact(&mut rest).await?;
                }
                other => {
                    return Err(ProxyError::Upstream(format!(
                        "unexpected upstream socks5 atyp {other}"
                    )));
                }
            }
            Ok(stream)
        }
    }
}
