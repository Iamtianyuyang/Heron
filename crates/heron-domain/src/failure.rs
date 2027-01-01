//! 各层共用的失败形态。
//!
//! 这些是"一次操作为什么没成"的通用答案：校验没过、读写失败、数据库出错、
//! 版本冲突、记录不存在。存储层、应用层和界面层都要按同一种形态判断，
//! 所以类型落在领域层，各自再包上自己的错误类型。
//!
//! 放在这里的另一个原因：原来这套形态定义在 `heron-store` 里，应用层的错误类型
//! 直接引用它，于是应用层被绑在具体存储实现上。现在存储层往外转换，
//! 上层只认领域类型。

use std::fmt;

/// 乐观并发冲突：文件或注册表在编辑期间被别处改过。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conflict {
    pub code: &'static str,
    pub message: String,
    pub expected_hash: Option<String>,
    pub actual_hash: Option<String>,
}

/// 一次操作失败的通用形态。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    Validation(String),
    Io(String),
    Database(String),
    Conflict(Conflict),
    StaleRevision { expected: u64, actual: u64 },
    NotFound(String),
}

impl fmt::Display for Failure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Validation(message) => write!(formatter, "{message}"),
            Self::Io(message) => write!(formatter, "{message}"),
            Self::Database(message) => write!(formatter, "{message}"),
            Self::Conflict(conflict) => write!(formatter, "{}", conflict.message),
            Self::StaleRevision { expected, actual } => write!(
                formatter,
                "workspace registry changed outside this edit (expected revision {expected}, found {actual})"
            ),
            Self::NotFound(message) => write!(formatter, "{message}"),
        }
    }
}

impl std::error::Error for Failure {}

#[cfg(test)]
mod tests {
    use super::{Conflict, Failure};

    #[test]
    fn stale_revision_says_both_numbers() {
        let failure = Failure::StaleRevision {
            expected: 4,
            actual: 7,
        };
        assert_eq!(
            failure.to_string(),
            "workspace registry changed outside this edit (expected revision 4, found 7)"
        );
    }

    #[test]
    fn conflict_shows_its_message_not_the_code() {
        let failure = Failure::Conflict(Conflict {
            code: "hash-mismatch",
            message: "文件在编辑期间被改过".to_string(),
            expected_hash: Some("a".to_string()),
            actual_hash: Some("b".to_string()),
        });
        assert_eq!(failure.to_string(), "文件在编辑期间被改过");
    }
}

/// 一次操作在应用层的失败原因。
///
/// 界面、用例和存储都要处理同一种失败，所以类型放在领域层，存储层负责把自己的错误
/// 转成 [`Failure`]。这样基础设施层的文件（设置、搜索、写作）引用它不会构成跨层上行。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppError {
    Workspace(Failure),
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

impl From<Failure> for AppError {
    fn from(failure: Failure) -> Self {
        Self::Workspace(failure)
    }
}

impl From<std::io::Error> for AppError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error.to_string())
    }
}

/// 只接受当前会话代次：拿旧代次写回一律算过期。
pub fn accept_generation(held: u64, current: u64) -> Result<(), AppError> {
    if current == held {
        Ok(())
    } else {
        Err(AppError::StaleGeneration {
            expected: held,
            current,
        })
    }
}
