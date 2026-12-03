use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};

use eframe::egui;

use crate::models::{CommandTemplate, PromptItem, RunStatus};
use crate::runner::{interpolate_command, spawn_batch_run, RunnerEvent};
use crate::storage::{load_commands, load_prompts, save_commands, save_prompts};

pub struct PrompterApp {
    prompts_path: Option<PathBuf>,
    prompts: Vec<PromptItem>,
    selected_idx: Option<usize>,
    dirty: bool,

    commands: Vec<CommandTemplate>,
    selected_cmd_idx: usize,
    concurrency: usize,

    is_running: bool,
    cancel_flag: Arc<AtomicBool>,
    rx: Option<mpsc::Receiver<RunnerEvent>>,
    status_banner: Option<String>,
}

impl PrompterApp {
    pub fn new(initial_file: Option<PathBuf>) -> Self {
        let mut app = Self {
            prompts_path: None,
            prompts: Vec::new(),
            selected_idx: None,
            dirty: false,
            commands: load_commands(),
            selected_cmd_idx: 0,
            concurrency: 1,
            is_running: false,
            cancel_flag: Arc::new(AtomicBool::new(false)),
            rx: None,
            status_banner: None,
        };

        if let Some(path) = initial_file {
            app.open_file(path);
        }

        app
    }

    fn open_file(&mut self, path: PathBuf) {
        match load_prompts(&path) {
            Ok(list) => {
                self.prompts = list.into_iter().map(PromptItem::new).collect();
                self.selected_idx = if self.prompts.is_empty() { None } else { Some(0) };
                self.prompts_path = Some(path.clone());
                self.dirty = false;
                self.status_banner = Some(format!("Loaded {} prompts from {}", self.prompts.len(), path.display()));
            }
            Err(err) => {
                self.status_banner = Some(err);
            }
        }
    }

    fn save_current_file(&mut self) {
        let target = if let Some(path) = &self.prompts_path {
            Some(path.clone())
        } else {
            rfd::FileDialog::new()
                .add_filter("JSON", &["json"])
                .set_file_name("prompts.json")
                .save_file()
        };

        if let Some(path) = target {
            let raw: Vec<String> = self.prompts.iter().map(|p| p.text.clone()).collect();
            match save_prompts(&path, &raw) {
                Ok(()) => {
                    self.prompts_path = Some(path.clone());
                    self.dirty = false;
                    self.status_banner = Some(format!("Saved {} prompts to {}", raw.len(), path.display()));
                }
                Err(err) => {
                    self.status_banner = Some(err);
                }
            }
        }
    }

    fn active_command(&self) -> Option<&CommandTemplate> {
        self.commands.get(self.selected_cmd_idx)
    }

    fn start_run(&mut self, ctx: &egui::Context, indices: Vec<usize>) {
        if self.is_running || indices.is_empty() {
            return;
        }
        let Some(cmd) = self.active_command().cloned() else {
            self.status_banner = Some("No command template selected.".to_string());
            return;
        };

        let jobs: Vec<(usize, String)> = indices
            .into_iter()
            .filter_map(|idx| self.prompts.get(idx).map(|p| (idx, p.text.clone())))
            .collect();

        if jobs.is_empty() {
            return;
        }

        for (idx, _) in &jobs {
            if let Some(p) = self.prompts.get_mut(*idx) {
                p.status = RunStatus::Idle;
            }
        }

        let (tx, rx) = mpsc::channel();
        self.cancel_flag = Arc::new(AtomicBool::new(false));
        self.rx = Some(rx);
        self.is_running = true;
        self.status_banner = Some(format!("Running {} prompt(s)...", jobs.len()));

        spawn_batch_run(
            jobs,
            cmd.template,
            self.concurrency,
            Arc::clone(&self.cancel_flag),
            tx,
            Some(ctx.clone()),
        );
    }

    fn poll_runner_events(&mut self) {
        let mut done = false;
        if let Some(rx) = &self.rx {
            while let Ok(ev) = rx.try_recv() {
                match ev {
                    RunnerEvent::Started(idx) => {
                        if let Some(p) = self.prompts.get_mut(idx) {
                            p.status = RunStatus::Running;
                        }
                    }
                    RunnerEvent::Finished(idx, out) => {
                        if let Some(p) = self.prompts.get_mut(idx) {
                            p.status = if out.exit_code == Some(0) {
                                RunStatus::Success
                            } else {
                                RunStatus::Failed
                            };
                            p.last_output = Some(out);
                        }
                    }
                    RunnerEvent::AllDone => {
                        done = true;
                    }
                }
            }
        }
        if done {
            self.is_running = false;
            self.rx = None;
            let ok_count = self.prompts.iter().filter(|p| p.status == RunStatus::Success).count();
            let fail_count = self.prompts.iter().filter(|p| p.status == RunStatus::Failed).count();
            self.status_banner = Some(format!("Run complete: {ok_count} succeeded, {fail_count} failed."));
        }
    }
}

impl eframe::App for PrompterApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        ctx.set_visuals(egui::Visuals::light());
        self.poll_runner_events();

        // Top Panel: File bar + Aggregated Commands Section
        egui::TopBottomPanel::top("top_panel").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if ui.button("Open JSON...").clicked() {
                    if let Some(path) = rfd::FileDialog::new().add_filter("JSON", &["json"]).pick_file() {
                        self.open_file(path);
                    }
                }

                let save_label = if self.dirty { "Save JSON *" } else { "Save JSON" };
                if ui.button(save_label).clicked() {
                    self.save_current_file();
                }

                if ui.button("+ New Prompt").clicked() {
                    self.prompts.push(PromptItem::new("New prompt".to_string()));
                    self.selected_idx = Some(self.prompts.len() - 1);
                    self.dirty = true;
                }

                ui.separator();
                let file_label = self
                    .prompts_path
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| "(No file loaded)".to_string());
                ui.label(egui::RichText::new(file_label).weak());
            });

            ui.separator();

            // Commands Section
            ui.horizontal(|ui| {
                ui.strong("Commands");
                if self.commands.is_empty() {
                    self.commands.push(CommandTemplate::new("Echo", "echo {{prompt}}"));
                    self.selected_cmd_idx = 0;
                }
                if self.selected_cmd_idx >= self.commands.len() {
                    self.selected_cmd_idx = 0;
                }

                let selected_name = self.commands[self.selected_cmd_idx].name.clone();
                egui::ComboBox::from_id_salt("cmd_selector")
                    .selected_text(selected_name)
                    .show_ui(ui, |ui| {
                        for (i, cmd) in self.commands.iter().enumerate() {
                            ui.selectable_value(&mut self.selected_cmd_idx, i, &cmd.name);
                        }
                    });

                if ui.button("+ Add").clicked() {
                    self.commands.push(CommandTemplate::new("New Command", "echo {{prompt}}"));
                    self.selected_cmd_idx = self.commands.len() - 1;
                    let _ = save_commands(&self.commands);
                }

                if self.commands.len() > 1 && ui.button("Delete").clicked() {
                    self.commands.remove(self.selected_cmd_idx);
                    self.selected_cmd_idx = self.selected_cmd_idx.saturating_sub(1);
                    let _ = save_commands(&self.commands);
                }

                if ui.button("Save Commands").clicked() {
                    match save_commands(&self.commands) {
                        Ok(()) => self.status_banner = Some("Saved commands config.".to_string()),
                        Err(e) => self.status_banner = Some(e),
                    }
                }
            });

            if let Some(cmd) = self.commands.get_mut(self.selected_cmd_idx) {
                ui.horizontal(|ui| {
                    ui.label("Name:");
                    ui.add(egui::TextEdit::singleline(&mut cmd.name).desired_width(140.0));
                    ui.label("Template:");
                    ui.add(
                        egui::TextEdit::singleline(&mut cmd.template)
                            .desired_width(ui.available_width() - 10.0)
                            .hint_text("e.g. claude -p {{prompt}}"),
                    );
                });
            }

            ui.horizontal(|ui| {
                ui.label("Concurrency:");
                ui.add(egui::DragValue::new(&mut self.concurrency).range(1..=16));

                ui.separator();

                let can_run_selected = !self.is_running && self.selected_idx.is_some();
                if ui.add_enabled(can_run_selected, egui::Button::new("Run Selected")).clicked() {
                    if let Some(idx) = self.selected_idx {
                        self.start_run(ctx, vec![idx]);
                    }
                }

                let can_run_all = !self.is_running && !self.prompts.is_empty();
                if ui.add_enabled(can_run_all, egui::Button::new("Run All")).clicked() {
                    let all: Vec<usize> = (0..self.prompts.len()).collect();
                    self.start_run(ctx, all);
                }

                if ui.add_enabled(self.is_running, egui::Button::new("Stop")).clicked() {
                    self.cancel_flag.store(true, Ordering::Relaxed);
                    self.status_banner = Some("Stopping after active tasks finish...".to_string());
                }

                if let Some(msg) = &self.status_banner {
                    ui.separator();
                    ui.label(egui::RichText::new(msg).small());
                }
            });
            ui.add_space(4.0);
        });

        // Right Side Panel: Selected Prompt Editor & Output
        egui::SidePanel::right("detail_panel")
            .default_width(380.0)
            .resizable(true)
            .show(ctx, |ui| {
                ui.add_space(4.0);
                if let Some(idx) = self.selected_idx {
                    if idx < self.prompts.len() {
                        ui.horizontal(|ui| {
                            ui.heading(format!("Prompt #{}", idx + 1));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.button("Delete").clicked() {
                                    self.prompts.remove(idx);
                                    self.dirty = true;
                                    self.selected_idx = if self.prompts.is_empty() {
                                        None
                                    } else {
                                        Some(idx.min(self.prompts.len() - 1))
                                    };
                                }
                                if ui.button("Duplicate").clicked() {
                                    let copy = self.prompts[idx].text.clone();
                                    self.prompts.insert(idx + 1, PromptItem::new(copy));
                                    self.selected_idx = Some(idx + 1);
                                    self.dirty = true;
                                }
                            });
                        });

                        if let Some(item) = self.prompts.get_mut(idx) {
                            ui.label("Prompt Text:");
                            let resp = ui.add(
                                egui::TextEdit::multiline(&mut item.text)
                                    .desired_rows(6)
                                    .desired_width(f32::INFINITY),
                            );
                            if resp.changed() {
                                self.dirty = true;
                            }
                        }

                        if let (Some(item), Some(cmd)) = (self.prompts.get(idx), self.active_command()) {
                            ui.add_space(6.0);
                            ui.label(egui::RichText::new("Interpolated Command Preview:").strong());
                            let preview = interpolate_command(&cmd.template, &item.text);
                            ui.monospace(preview);
                        }

                        ui.separator();
                        ui.label(egui::RichText::new("Last Output:").strong());
                        if let Some(item) = self.prompts.get(idx) {
                            if let Some(out) = &item.last_output {
                                ui.horizontal(|ui| {
                                    let code_str = out
                                        .exit_code
                                        .map(|c| c.to_string())
                                        .unwrap_or_else(|| "N/A".to_string());
                                    ui.label(format!("Exit: {code_str}"));
                                    ui.label(format!("Duration: {} ms", out.duration_ms));
                                });
                                egui::ScrollArea::vertical().id_salt("output_scroll").show(ui, |ui| {
                                    if !out.stdout.is_empty() {
                                        ui.label(egui::RichText::new("stdout:").small().strong());
                                        ui.monospace(&out.stdout);
                                    }
                                    if !out.stderr.is_empty() {
                                        ui.label(egui::RichText::new("stderr:").small().strong().color(egui::Color32::LIGHT_RED));
                                        ui.monospace(&out.stderr);
                                    }
                                });
                            } else {
                                ui.label(egui::RichText::new("No output yet. Click Run Selected or Run All.").weak());
                            }
                        }
                    }
                } else {
                    ui.centered_and_justified(|ui| {
                        ui.label("Select a prompt card to view, edit, or inspect output.");
                    });
                }
            });

        // Center Panel: Scrollable Grid of Prompt Cards
        egui::CentralPanel::default().show(ctx, |ui| {
            if self.prompts.is_empty() {
                ui.centered_and_justified(|ui| {
                    ui.label("No prompts loaded. Click 'Open JSON...' or '+ New Prompt' to begin.");
                });
                return;
            }

            egui::ScrollArea::vertical().show(ui, |ui| {
                let card_width = 240.0;
                let spacing = 10.0;
                let avail = ui.available_width();
                let cols = ((avail + spacing) / (card_width + spacing)).floor().max(1.0) as usize;

                egui::Grid::new("prompt_cards_grid")
                    .spacing([spacing, spacing])
                    .show(ui, |ui| {
                        for (i, item) in self.prompts.iter().enumerate() {
                            let is_selected = self.selected_idx == Some(i);
                            let (badge_text, badge_color) = match item.status {
                                RunStatus::Idle => ("Idle", egui::Color32::from_gray(110)),
                                RunStatus::Running => ("Running", egui::Color32::from_rgb(180, 110, 0)),
                                RunStatus::Success => ("OK", egui::Color32::from_rgb(22, 130, 60)),
                                RunStatus::Failed => ("Error", egui::Color32::from_rgb(190, 40, 40)),
                            };

                            let stroke = if is_selected {
                                egui::Stroke::new(2.0_f32, egui::Color32::from_rgb(59, 130, 246))
                            } else {
                                egui::Stroke::new(1.0_f32, egui::Color32::from_gray(210))
                            };

                            let frame = egui::Frame::none()
                                .fill(if is_selected {
                                    egui::Color32::from_rgb(235, 243, 255)
                                } else {
                                    egui::Color32::from_rgb(248, 249, 251)
                                })
                                .stroke(stroke)
                                .rounding(6.0)
                                .inner_margin(10.0);

                            let resp = frame
                                .show(ui, |ui| {
                                    ui.set_width(card_width - 20.0);
                                    ui.set_min_height(90.0);
                                    ui.vertical(|ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                egui::RichText::new(format!("#{}", i + 1))
                                                    .color(egui::Color32::from_gray(25))
                                                    .strong(),
                                            );
                                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                ui.label(egui::RichText::new(badge_text).color(badge_color).small().strong());
                                            });
                                        });
                                        ui.add_space(6.0);
                                        let preview: String = item.text.chars().take(110).collect();
                                        let display = if item.text.chars().count() > 110 {
                                            format!("{preview}...")
                                        } else {
                                            preview
                                        };
                                        ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(display).color(egui::Color32::from_gray(30)),
                                            )
                                            .wrap(),
                                        );
                                    });
                                })
                                .response
                                .interact(egui::Sense::click());

                            if resp.clicked() {
                                self.selected_idx = Some(i);
                            }

                            if (i + 1) % cols == 0 {
                                ui.end_row();
                            }
                        }
                    });
            });
        });
    }
}
