#![forbid(unsafe_code)]

pub mod egress;
pub mod events;
pub mod notify;
pub mod process;
pub mod system;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum ProbeError {
    #[error("http request error: {0}")]
    Http(String),
    #[error("unexpected probe response: {0}")]
    Parse(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}
