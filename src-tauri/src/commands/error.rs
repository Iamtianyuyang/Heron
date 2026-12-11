#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct CommandErrorDetails {
    pub environment: crate::commands::experiment_env::ExperimentEnvironmentView,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct CommandError {
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<Box<CommandErrorDetails>>,
}

impl CommandError {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            details: None,
        }
    }

    pub fn with_details(mut self, details: CommandErrorDetails) -> Self {
        self.details = Some(Box::new(details));
        self
    }
}

impl From<String> for CommandError {
    fn from(message: String) -> Self {
        Self::new("command_failed", message)
    }
}

impl From<&str> for CommandError {
    fn from(message: &str) -> Self {
        Self::from(message.to_string())
    }
}

pub type CommandResult<T> = Result<T, CommandError>;
