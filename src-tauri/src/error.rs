use serde::Serialize;
use thiserror::Error;

/// Unified application error type.
///
/// Serializes to a sanitized, human-readable message string over Tauri IPC
/// and the dev HTTP bridge, while internal diagnostic causes are logged via
/// `tracing` so host paths and internal schema details are not leaked.
#[derive(Debug, Error)]
pub enum AppError {
    /// Invalid or malformed user input (GeoJSON, base64, SQL, coordinates...).
    #[error("Invalid input: {0}")]
    Parse(String),

    /// Parameter validation failure.
    #[error("Validation error: {0}")]
    Validation(String),

    /// A geoprocessing or raster operation failed.
    #[error("Geoprocessing failed: {0}")]
    Analysis(String),

    /// Requested entity does not exist.
    #[error("Not found: {0}")]
    NotFound(String),

    /// Operation blocked by security policy (e.g. write in read-only SQL console).
    #[error("Operation forbidden: {0}")]
    Forbidden(String),

    /// Operation exceeded time budget.
    #[error("Operation timed out: {0}")]
    Timeout(String),

    /// Persistence layer failure (sanitized message).
    #[error("Database error: {0}")]
    Database(String),

    /// Filesystem / storage failure (sanitized message).
    #[error("Storage error: {0}")]
    Storage(String),
}

impl AppError {
    /// Appropriate HTTP status code when served through the optional dev bridge.
    pub fn http_status_code(&self) -> u16 {
        match self {
            AppError::Parse(_) | AppError::Validation(_) | AppError::Analysis(_) => 400,
            AppError::Forbidden(_) => 403,
            AppError::NotFound(_) => 404,
            AppError::Timeout(_) => 408,
            AppError::Database(_) | AppError::Storage(_) => 500,
        }
    }
}

impl Serialize for AppError {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

pub type AppResult<T> = Result<T, AppError>;

impl From<sqlx::Error> for AppError {
    fn from(e: sqlx::Error) -> Self {
        tracing::error!(error = %e, "SQLite database operation failed");
        match e {
            sqlx::Error::RowNotFound => Self::NotFound("requested record not found".into()),
            sqlx::Error::Database(db_err) => {
                // Expose concise SQLite constraint/syntax hint without internal file paths.
                let msg = db_err.message();
                if msg.contains("FOREIGN KEY") {
                    Self::Validation("referenced dataset or parent record does not exist".into())
                } else if msg.contains("UNIQUE") {
                    Self::Validation("a record with that identifier already exists".into())
                } else if msg.contains("readonly") || msg.contains("read-only") {
                    Self::Forbidden(
                        "write operations are not permitted on a read-only connection".into(),
                    )
                } else if msg.contains("no such table")
                    || msg.contains("no such column")
                    || msg.contains("syntax error")
                {
                    Self::Parse(msg.to_string())
                } else {
                    Self::Database("database operation failed".into())
                }
            }
            sqlx::Error::PoolTimedOut => Self::Timeout("database connection pool timed out".into()),
            _ => Self::Database("database operation failed".into()),
        }
    }
}

impl From<serde_json::Error> for AppError {
    fn from(e: serde_json::Error) -> Self {
        Self::Parse(format!(
            "JSON error at line {}, col {}",
            e.line(),
            e.column()
        ))
    }
}

impl From<std::io::Error> for AppError {
    fn from(e: std::io::Error) -> Self {
        tracing::error!(error = %e, kind = ?e.kind(), "Storage I/O error");
        Self::Storage(format!("I/O operation failed ({:?})", e.kind()))
    }
}

impl From<base64::DecodeError> for AppError {
    fn from(e: base64::DecodeError) -> Self {
        Self::Parse(format!("base64 decoding failed: {e}"))
    }
}

impl From<tokio::task::JoinError> for AppError {
    fn from(e: tokio::task::JoinError) -> Self {
        tracing::error!(error = %e, "Background compute worker failed");
        Self::Analysis("background processing task terminated unexpectedly".into())
    }
}
