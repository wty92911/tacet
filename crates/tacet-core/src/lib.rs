#![forbid(unsafe_code)]

pub mod config;
pub mod engine;
pub mod ipc;
pub mod model;
pub mod pf;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("configuration parse error: {0}")]
    ConfigParse(String),
    #[error("configuration validation error: {0}")]
    ConfigInvalid(String),
    #[error("no verified exit IP available to lock")]
    NoExitIpToLock,
}
