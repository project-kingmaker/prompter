use std::fs;
use std::path::{Path, PathBuf};

use crate::models::CommandTemplate;

pub fn load_prompts(path: &Path) -> Result<Vec<String>, String> {
    let raw = fs::read_to_string(path)
        .map_err(|e| format!("Failed to read {}: {e}", path.display()))?;
    serde_json::from_str::<Vec<String>>(&raw)
        .map_err(|e| format!("Failed to parse {} as JSON array of strings: {e}", path.display()))
}

pub fn save_prompts(path: &Path, prompts: &[String]) -> Result<(), String> {
    let json = serde_json::to_string_pretty(prompts)
        .map_err(|e| format!("Failed to serialize prompts: {e}"))?;
    fs::write(path, format!("{json}\n"))
        .map_err(|e| format!("Failed to write {}: {e}", path.display()))
}

pub fn commands_config_path() -> PathBuf {
    let base = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
    base.join("prompter").join("commands.json")
}

pub fn default_commands() -> Vec<CommandTemplate> {
    vec![
        CommandTemplate {
            id: "default_echo".to_string(),
            name: "Echo Prompt".to_string(),
            template: "echo {{prompt}}".to_string(),
        },
        CommandTemplate {
            id: "default_claude".to_string(),
            name: "Claude CLI".to_string(),
            template: "claude -p {{prompt}}".to_string(),
        },
    ]
}

pub fn load_commands() -> Vec<CommandTemplate> {
    let path = commands_config_path();
    if !path.exists() {
        let defaults = default_commands();
        let _ = save_commands(&defaults);
        return defaults;
    }

    match fs::read_to_string(&path) {
        Ok(raw) => serde_json::from_str::<Vec<CommandTemplate>>(&raw).unwrap_or_else(|_| default_commands()),
        Err(_) => default_commands(),
    }
}

pub fn save_commands(commands: &[CommandTemplate]) -> Result<(), String> {
    let path = commands_config_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create config dir {}: {e}", parent.display()))?;
    }
    let json = serde_json::to_string_pretty(commands)
        .map_err(|e| format!("Failed to serialize commands: {e}"))?;
    fs::write(&path, format!("{json}\n"))
        .map_err(|e| format!("Failed to write {}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompts_round_trip() {
        let dir = std::env::temp_dir();
        let path = dir.join("prompter_test_prompts.json");
        let input = vec!["first prompt".to_string(), "second \"quoted\" prompt".to_string()];

        save_prompts(&path, &input).expect("save should succeed");
        let loaded = load_prompts(&path).expect("load should succeed");
        assert_eq!(loaded, input);

        let _ = fs::remove_file(&path);
    }
}
