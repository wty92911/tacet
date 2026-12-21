#![forbid(unsafe_code)]

pub mod gate;
pub mod server;
pub mod upstream;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum ProxyError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("protocol error: {0}")]
    Protocol(String),
    #[error("upstream connect failed: {0}")]
    Upstream(String),
}
