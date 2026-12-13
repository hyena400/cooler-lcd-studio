use thiserror::Error;

/// Unified application error returned across the Tauri IPC boundary.
#[derive(Debug, Error)]
pub enum AppError {
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Serialization error: {0}")]
    Serde(#[from] serde_json::Error),

    #[error("Protocol error: {0}")]
    Protocol(String),

    #[error("USB device error: {0}")]
    Device(String),

    #[error("Media error: {0}")]
    Media(String),

    #[error("Render error: {0}")]
    Render(String),

    #[error("Theme error: {0}")]
    Theme(String),

    #[error("Not found: {0}")]
    NotFound(String),
}

impl serde::Serialize for AppError {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::ser::Serializer,
    {
        serializer.serialize_str(&self.to_string())
    }
}

pub type AppResult<T> = Result<T, AppError>;
