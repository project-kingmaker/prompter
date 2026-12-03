use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::Instant;

use crate::models::CommandOutput;

#[derive(Debug, Clone)]
pub enum RunnerEvent {
    Started(usize),
    Finished(usize, CommandOutput),
    AllDone,
}

/// Escape a string for POSIX single-quoted shell arguments: `'...'` with `'` -> `'\''`.
fn shell_escape_single(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('\'');
    for ch in s.chars() {
        if ch == '\'' {
            out.push_str("'\\''");
        } else {
            out.push(ch);
        }
    }
    out.push('\'');
    out
}

/// Escape a string for inclusion inside double quotes in `sh -c`: escapes `\`, `"`, `$`, and `` ` ``.
fn shell_escape_double_inner(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' | '"' | '$' | '`' => {
                out.push('\\');
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    out
}

/// Interpolate `{{prompt}}` into a shell command template safely.
///
/// - `"{{prompt}}"` is replaced with `"<double-quote-escaped>"`.
/// - `'{{prompt}}'` or bare `{{prompt}}` is replaced with `'<single-quote-escaped>'`.
pub fn interpolate_command(template: &str, prompt: &str) -> String {
    let double_escaped = format!("\"{}\"", shell_escape_double_inner(prompt));
    let single_escaped = shell_escape_single(prompt);

    template
        .replace("\"{{prompt}}\"", &double_escaped)
        .replace("'{{prompt}}'", &single_escaped)
        .replace("{{prompt}}", &single_escaped)
}

pub fn execute_single(template: &str, prompt: &str) -> CommandOutput {
    let cmd_str = interpolate_command(template, prompt);
    let start = Instant::now();

    let output = Command::new("sh")
        .arg("-c")
        .arg(&cmd_str)
        .env("PROMPTER_PROMPT", prompt)
        .output();

    let duration_ms = start.elapsed().as_millis();

    match output {
        Ok(out) => CommandOutput {
            exit_code: out.status.code(),
            stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
            duration_ms,
        },
        Err(e) => CommandOutput {
            exit_code: None,
            stdout: String::new(),
            stderr: format!("Failed to spawn shell command: {e}"),
            duration_ms,
        },
    }
}

pub fn spawn_batch_run(
    jobs: Vec<(usize, String)>,
    template: String,
    concurrency: usize,
    cancel_flag: Arc<AtomicBool>,
    tx: mpsc::Sender<RunnerEvent>,
    repaint_ctx: Option<eframe::egui::Context>,
) {
    let worker_count = concurrency.max(1).min(jobs.len().max(1));
    let jobs = Arc::new(jobs);
    let next_idx = Arc::new(AtomicUsize::new(0));

    thread::spawn(move || {
        let mut handles = Vec::with_capacity(worker_count);

        for _ in 0..worker_count {
            let jobs = Arc::clone(&jobs);
            let next_idx = Arc::clone(&next_idx);
            let cancel_flag = Arc::clone(&cancel_flag);
            let template = template.clone();
            let tx = tx.clone();
            let repaint_ctx = repaint_ctx.clone();

            handles.push(thread::spawn(move || loop {
                if cancel_flag.load(Ordering::Relaxed) {
                    break;
                }
                let pos = next_idx.fetch_add(1, Ordering::Relaxed);
                if pos >= jobs.len() {
                    break;
                }
                let (prompt_idx, ref prompt_text) = jobs[pos];
                let _ = tx.send(RunnerEvent::Started(prompt_idx));
                if let Some(ctx) = &repaint_ctx {
                    ctx.request_repaint();
                }

                let result = execute_single(&template, prompt_text);
                let _ = tx.send(RunnerEvent::Finished(prompt_idx, result));
                if let Some(ctx) = &repaint_ctx {
                    ctx.request_repaint();
                }
            }));
        }

        for h in handles {
            let _ = h.join();
        }
        let _ = tx.send(RunnerEvent::AllDone);
        if let Some(ctx) = &repaint_ctx {
            ctx.request_repaint();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interpolate_bare_prompt_with_quotes_and_dollars() {
        let out = interpolate_command("echo {{prompt}}", "it's $HOME\nline2");
        assert_eq!(out, "echo 'it'\\''s $HOME\nline2'");
    }

    #[test]
    fn interpolate_double_quoted_prompt() {
        let out = interpolate_command("claude -p \"{{prompt}}\"", "say \"hi\" $USER");
        assert_eq!(out, "claude -p \"say \\\"hi\\\" \\$USER\"");
    }

    #[test]
    fn execute_echo_succeeds() {
        let res = execute_single("echo {{prompt}}", "hello world");
        assert_eq!(res.exit_code, Some(0));
        assert_eq!(res.stdout.trim(), "hello world");
    }
}
