use crate::config::PolicyConfig;
use crate::model::{AppConnectionReport, DaemonStatusSnapshot, EgressSnapshot, GuardEvent};
use serde::{Deserialize, Serialize};
use std::net::IpAddr;

/// Line-delimited JSON requests sent over `tacet.sock` by `tacet` CLI, hooks, and `Tacet.app`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum IpcRequest {
    Ping,
    GetStatus,
    GetPolicy,
    UpdatePolicy { config: Box<PolicyConfig> },
    TriggerRecheck { trigger: String },
    SetProtection { enabled: bool },
    LockCurrentIp,
    LockIp { ip: IpAddr },
    UnlockIp,
    ManualRecover,
    GetHistory { limit: usize },
    GetEvents { limit: usize },
    GetApps,
}

/// Adjacently tagged JSON response envelope (`{"type":"...", "data": ...}`) so both struct and
/// vector variants serialize uniformly for Rust CLI and Swift `Codable` clients.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum IpcResponse {
    Pong { version: String },
    Status(Box<DaemonStatusSnapshot>),
    Policy(Box<PolicyConfig>),
    History(Vec<EgressSnapshot>),
    Events(Vec<GuardEvent>),
    Apps(Vec<AppConnectionReport>),
    Ok { message: String },
    Error { message: String },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ipc_response_variants_serialize_cleanly() {
        let variants = vec![
            IpcResponse::Pong {
                version: "0.1.0".into(),
            },
            IpcResponse::Policy(Box::default()),
            IpcResponse::History(Vec::new()),
            IpcResponse::Events(Vec::new()),
            IpcResponse::Apps(Vec::new()),
            IpcResponse::Ok {
                message: "ok".into(),
            },
            IpcResponse::Error {
                message: "err".into(),
            },
        ];
        for v in variants {
            let encoded = serde_json::to_string(&v);
            assert!(encoded.is_ok(), "failed to serialize variant: {v:?}");
            if let Ok(json) = encoded {
                assert!(json.contains("\"type\":"));
                let decoded: Result<IpcResponse, _> = serde_json::from_str(&json);
                assert!(decoded.is_ok(), "failed to deserialize: {json}");
            }
        }
    }
}
