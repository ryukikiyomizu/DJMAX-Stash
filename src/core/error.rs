use std::fmt;

#[derive(Debug, Clone)]
pub enum StashError {
    Auth(String),
    NotFound(String),
    Network(String),
    Cancelled,
    CloudflareAccess(String),
    Config(String),
    Other(String),
}

impl fmt::Display for StashError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StashError::Auth(msg) => write!(f, "{msg}"),
            StashError::NotFound(msg) => write!(f, "{msg}"),
            StashError::Network(msg) => write!(f, "{msg}"),
            StashError::Cancelled => write!(f, "Operation cancelled"),
            StashError::CloudflareAccess(msg) => write!(f, "{msg}"),
            StashError::Config(msg) => write!(f, "{msg}"),
            StashError::Other(msg) => write!(f, "{msg}"),
        }
    }
}

impl std::error::Error for StashError {}

impl From<std::io::Error> for StashError {
    fn from(err: std::io::Error) -> Self {
        StashError::Other(err.to_string())
    }
}

pub type StashResult<T> = Result<T, StashError>;
