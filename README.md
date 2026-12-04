# prompter

[![Rust](https://img.shields.io/badge/Rust-2021-orange.svg)](https://www.rust-lang.org/)
[![eframe](https://img.shields.io/badge/GUI-eframe%20%2F%20egui-blue.svg)](https://github.com/emilk/egui)
[![clap](https://img.shields.io/badge/CLI-clap%20v4-green.svg)](https://github.com/clap-rs/clap)

**A fast, native visual prompt card manager and headless CLI command runner for JSON prompt lists.**

`prompter` turns plain JSON arrays of prompts into an interactive desktop card deck—or a scriptable batch pipeline—so you can organize, test, and execute prompts against any CLI tool using customizable command templates.

![prompter GUI](docs/screenshot.png)

---

## Why `prompter`?

Working with AI CLIs, code generators, or shell scripts often means copy-pasting prompts from scattered notes or re-running the same command with slight variations. `prompter` keeps your prompts in a simple, version-controllable JSON file and gives you two ways to run them:

1. **Interactive GUI** — Browse prompts as visual cards, pick or edit command templates, and run them with a single click.
2. **Headless CLI** — Execute an entire prompt list non-interactively in scripts, CI/CD pipelines, or terminal workflows.

## Key Features

- **Visual Prompt Cards**: Clean, native desktop interface built with `eframe` / `egui` for browsing and running prompts.
- **Headless Batch Mode**: Pass `--headless` to run all prompts sequentially in the terminal with exit-code tracking and timing.
- **Command Templates**: Substitute `{{prompt}}` (or `{{raw_prompt}}` without outer single quotes, e.g. `'prefix {{raw_prompt}} suffix'`) into any shell command (`llm "{{prompt}}"`, `echo {{prompt}}`, or custom scripts).
- **Native File Picker & Persistent Presets**: Load JSON prompt files via `rfd` and save reusable command templates locally via `dirs`.
- **Single-Binary Native Performance**: Written in Rust with zero runtime dependencies.

## Workflow

```mermaid
flowchart LR
    A["prompts.json<br/>(JSON string array)"] --> B{prompter}
    B -->|Default| C["Visual Card Manager<br/>(eframe / egui GUI)"]
    B -->|"--headless"| D["Batch CLI Runner<br/>(stdout / stderr + exit codes)"]
    C --> E["Command Template<br/>({{prompt}} substitution)"]
    D --> E
    E --> F["Target CLI / Shell Command"]
```

## Installation on macOS

### Quick Install (One-Liner)

Download the pre-built Apple Silicon (`arm64`) binary for `v1.2.0` directly from GitHub Releases:

```bash
mkdir -p ~/.local/bin && \
curl -fsSL https://github.com/project-kingmaker/prompter/releases/download/v1.2.0/prompter -o ~/.local/bin/prompter && \
chmod +x ~/.local/bin/prompter
```

### PATH Setup

Ensure `~/.local/bin` is in your `$PATH` (for example, in `~/.zshrc`):

```bash
export PATH="$HOME/.local/bin:$PATH"
```

### macOS Gatekeeper Note

If macOS blocks execution of the unnotarized binary, clear the quarantine attribute:

```bash
xattr -d com.apple.quarantine ~/.local/bin/prompter
```

### Building from Source

Alternatively, build from source using Cargo (requires [Rust](https://www.rust-lang.org/tools/install) 2021 edition or newer):

```bash
cargo build --release
```

The compiled binary will be available at `target/release/prompter` (or install directly with `cargo install --path .`).

## Quickstart

### Run Without Installing

### Usage

#### 1. Visual Card Manager (GUI)

Launch the desktop app, optionally passing a prompt file:

```bash
prompter
# or
prompter prompts.json
```

#### 2. Headless CLI Runner

Run all prompts in `prompts.json` non-interactively using a command template:

```bash
prompter prompts.json --headless --cmd "echo {{prompt}}"
```

If `--cmd` is omitted in `--headless` mode, `prompter` uses your first saved command preset (or falls back to `echo {{prompt}}`).

## Prompt File Format

`prompter` reads a standard JSON array of strings:

```json
[
  "Summarize the key architectural decisions in this repository.",
  "List three edge cases for the current parser implementation.",
  "Generate unit test cases for the storage module."
]
```

## Architecture & Tech Stack

| Module | Responsibility |
| :--- | :--- |
| `src/main.rs` | CLI argument parsing (`clap`) and `--headless` batch execution |
| `src/app.rs` | Native GUI state, card layout, and user interactions (`eframe` / `egui`, `rfd`) |
| `src/runner.rs` | Command template substitution (`{{prompt}}`, `{{raw_prompt}}`) and process execution |
| `src/storage.rs` | Loading/saving JSON prompt lists and command presets (`serde`, `serde_json`, `dirs`) |
| `src/models.rs` | Core data structures for prompts, commands, and execution results |
