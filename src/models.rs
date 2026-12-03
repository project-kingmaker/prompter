use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    Idle,
    Running,
    Success,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommandOutput {
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub duration_ms: u128,
}

#[derive(Debug, Clone)]
pub struct PromptItem {
    pub text: String,
    pub status: RunStatus,
    pub last_output: Option<CommandOutput>,
}

impl PromptItem {
    pub fn new(text: String) -> Self {
        Self {
            text,
            status: RunStatus::Idle,
            last_output: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CommandTemplate {
    pub id: String,
    pub name: String,
    pub template: String,
}

impl CommandTemplate {
    pub fn new(name: impl Into<String>, template: impl Into<String>) -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        Self {
            id: format!("cmd_{nanos}"),
            name: name.into(),
            template: template.into(),
        }
    }
}
