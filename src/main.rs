mod api;
mod app;
mod models;
mod runner;
mod storage;

use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;

use crate::app::PrompterApp;
use crate::runner::execute_single;
use crate::storage::{load_commands, load_prompts};

#[derive(Parser, Debug)]
#[command(name = "prompter", about = "Visual prompt card manager and CLI command runner")]
struct Cli {
    /// Path to a JSON file containing an array of prompt strings
    file: Option<PathBuf>,

    /// Command template with {{prompt}} or {{raw_prompt}} placeholder (used in --headless mode)
    #[arg(long)]
    cmd: Option<String>,

    /// Run all prompts non-interactively without opening the GUI
    #[arg(long)]
    headless: bool,

    /// Port for the embedded local HTTP API server (GUI mode)
    #[arg(long, env = "PROMPTER_PORT", default_value_t = crate::api::DEFAULT_PORT)]
    port: u16,
}

fn run_headless(file: Option<PathBuf>, cmd: Option<String>) -> ExitCode {
    let Some(path) = file else {
        eprintln!("Error: --headless requires a prompts JSON file path.");
        return ExitCode::FAILURE;
    };

    let prompts = match load_prompts(&path) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };

    let template = cmd.unwrap_or_else(|| {
        load_commands()
            .into_iter()
            .next()
            .map(|c| c.template)
            .unwrap_or_else(|| "echo {{prompt}}".to_string())
    });

    let mut any_failed = false;
    for (idx, prompt) in prompts.iter().enumerate() {
        let out = execute_single(&template, prompt, idx + 1);
        let code = out.exit_code.unwrap_or(-1);
        println!("=== Prompt #{} (exit {}, {} ms) ===", idx + 1, code, out.duration_ms);
        if !out.stdout.is_empty() {
            print!("{}", out.stdout);
        }
        if !out.stderr.is_empty() {
            eprint!("{}", out.stderr);
        }
        if out.exit_code != Some(0) {
            any_failed = true;
        }
    }

    if any_failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();

    if cli.headless {
        return run_headless(cli.file, cli.cmd);
    }

    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default().with_inner_size([1100.0, 720.0]),
        ..Default::default()
    };

    let initial_file = cli.file;
    let port = cli.port;
    if let Err(e) = eframe::run_native(
        "Prompter",
        options,
        Box::new(move |cc| {
            Ok(Box::new(PrompterApp::new(
                initial_file,
                port,
                Some(cc.egui_ctx.clone()),
            )))
        }),
    ) {
        eprintln!("Failed to launch GUI: {e}");
        return ExitCode::FAILURE;
    }

    ExitCode::SUCCESS
}
