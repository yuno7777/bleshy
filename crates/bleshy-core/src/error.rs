//! Structured error codes and actionable errors suitable for human and AI agent callers.

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Stable machine-readable error codes returned across engine crates and commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ErrorCode {
    InvalidParameter,
    InvalidGeometry,
    NonManifoldTopology,
    DegenerateInput,
    NumericalFailure,
    BudgetExceeded,
    Cancelled,
    NotFound,
    AlreadyExists,
    HierarchyCycle,
    InvalidGraph,
    GraphCycle,
    ShaderCompilationFailed,
    GpuUnavailable,
    GpuExecutionFailed,
    IoError,
    SecurityViolation,
    SerializationError,
    UnsupportedFormat,
    TransactionError,
    InternalError,
}

/// Primary engine error type with actionable remediation guidance.
#[derive(Debug, Clone, Error, Serialize, Deserialize)]
#[error("[{code:?}] {message}")]
pub struct BleshyError {
    pub code: ErrorCode,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remediation: Option<String>,
}

impl BleshyError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            field: None,
            remediation: None,
        }
    }

    pub fn with_field(mut self, field: impl Into<String>) -> Self {
        self.field = Some(field.into());
        self
    }

    pub fn with_remediation(mut self, remediation: impl Into<String>) -> Self {
        self.remediation = Some(remediation.into());
        self
    }

    pub fn invalid_param(field: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(ErrorCode::InvalidParameter, message).with_field(field)
    }

    pub fn budget_exceeded(message: impl Into<String>, remediation: impl Into<String>) -> Self {
        Self::new(ErrorCode::BudgetExceeded, message).with_remediation(remediation)
    }

    pub fn not_found(kind: &str, id: impl fmt_display::Display) -> Self {
        Self::new(ErrorCode::NotFound, format!("{kind} '{id}' not found"))
    }

    pub fn cancelled() -> Self {
        Self::new(ErrorCode::Cancelled, "operation cancelled by caller")
    }

    pub fn security(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::SecurityViolation, message)
    }
}

mod fmt_display {
    pub use std::fmt::Display;
}

impl From<std::io::Error> for BleshyError {
    fn from(err: std::io::Error) -> Self {
        Self::new(ErrorCode::IoError, err.to_string())
    }
}

impl From<serde_json::Error> for BleshyError {
    fn from(err: serde_json::Error) -> Self {
        Self::new(ErrorCode::SerializationError, err.to_string())
    }
}

/// Standard Result alias for Bleshy operations.
pub type BleshyResult<T> = Result<T, BleshyError>;
