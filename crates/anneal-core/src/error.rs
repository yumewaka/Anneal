use thiserror::Error;

pub type Result<T> = std::result::Result<T, AppTestError>;

#[derive(Debug, Error)]
pub enum AppTestError {
    #[error("Test failed: {message}")]
    TestFailure { message: String },

    #[error("Assertion failed: expected {expected}, got {actual}")]
    AssertionFailure { expected: String, actual: String },

    #[error("Timeout after {duration_ms}ms: {message}")]
    Timeout { duration_ms: u64, message: String },

    #[error("Screenshot error: {0}")]
    Screenshot(String),

    #[error("Browser error: {0}")]
    Browser(String),

    #[error("HTTP error: {0}")]
    Http(String),

    #[error("Parse error: {0}")]
    Parse(String),

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Process launch error: {0}")]
    ProcessLaunch(String),

    #[error("Configuration error: {0}")]
    Config(String),

    #[error(transparent)]
    Other(#[from] anyhow::Error),
}
