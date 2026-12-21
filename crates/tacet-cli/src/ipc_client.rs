use std::path::Path;
use std::time::Duration;
use tacet_core::ipc::{IpcRequest, IpcResponse};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;

pub async fn send_request(socket_path: &Path, req: &IpcRequest) -> Result<IpcResponse, String> {
    let stream = tokio::time::timeout(Duration::from_secs(2), UnixStream::connect(socket_path))
        .await
        .map_err(|_| "IPC connect timed out".to_string())?
        .map_err(|e| format!("daemon not reachable at {}: {e}", socket_path.display()))?;

    let (read_half, mut write_half) = stream.into_split();
    let mut line = serde_json::to_string(req).map_err(|e| e.to_string())?;
    line.push('\n');
    write_half
        .write_all(line.as_bytes())
        .await
        .map_err(|e| format!("IPC write error: {e}"))?;

    let mut reader = BufReader::new(read_half);
    let mut resp_line = String::new();
    let n = tokio::time::timeout(Duration::from_secs(12), reader.read_line(&mut resp_line))
        .await
        .map_err(|_| "IPC response timed out".to_string())?
        .map_err(|e| format!("IPC read error: {e}"))?;

    if n == 0 {
        return Err("IPC daemon closed connection".into());
    }
    serde_json::from_str(&resp_line).map_err(|e| format!("invalid IPC JSON: {e}"))
}
