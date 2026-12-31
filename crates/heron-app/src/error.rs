use std::fmt;

use heron_store::WorkspaceError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppError {
    Workspace(WorkspaceError),
    Io(String),
    Locked(String),
    Validation(String),
    StaleGeneration { expected: u64, current: u64 },
}

impl fmt::Display for AppError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Workspace(error) => write!(formatter, "{error}"),
            Self::Io(message) => write!(formatter, "{message}"),
            Self::Locked(message) => write!(formatter, "{message}"),
            Self::Validation(message) => write!(formatter, "{message}"),
            Self::StaleGeneration { expected, current } => write!(
                formatter,
                "background result from project generation {expected} was discarded (current {current})"
            ),
        }
    }
}

impl std::error::Error for AppError {}

impl From<WorkspaceError> for AppError {
    fn from(error: WorkspaceError) -> Self {
        Self::Workspace(error)
    }
}

impl From<std::io::Error> for AppError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error.to_string())
    }
}

/// 只接受当前会话代次：拿旧代次写回一律算过期。
pub(crate) fn accept_generation(held: u64, current: u64) -> Result<(), AppError> {
    if current == held {
        Ok(())
    } else {
        Err(AppError::StaleGeneration {
            expected: held,
            current,
        })
    }
}
