#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod appearance;
mod captions;
mod engine;
mod gemini;
mod key_store;
mod settings;

use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver},
    Arc,
};

use appearance::{Palette, Theme};
use eframe::egui::{self, Frame, RichText};
use engine::{Engine, Event};
use gemini::Gemini;
use settings::Settings;

const CREDIT: &str = "https://github.com/thurahex";

fn main() -> eframe::Result {
    let window = egui::ViewportBuilder::default()
        .with_inner_size([660.0, 520.0])
        .with_min_inner_size([400.0, 380.0])
        .with_drag_and_drop(true);
    eframe::run_native(
        "Myanmar SRT",
        eframe::NativeOptions {
            viewport: window,
            ..Default::default()
        },
        Box::new(|cc| {
            let app = App::default();
            appearance::apply(&cc.egui_ctx, app.settings.theme);
            cc.egui_ctx.set_zoom_factor(app.settings.zoom);
            Ok(Box::new(app))
        }),
    )
}

struct Job {
    events: Receiver<Event>,
    cancel: Arc<AtomicBool>,
    fraction: Option<f32>,
}

#[derive(Default)]
struct App {
    input: Option<PathBuf>,
    saved: Option<PathBuf>,
    status: String,
    error: bool,
    job: Option<Job>,
    worker: Option<mpsc::Sender<Request>>,
    settings: Settings,
    settings_panel: Option<SettingsPanel>,
}

#[derive(Clone, Copy)]
enum SettingsPanel {
    General,
    Customize,
    Api,
}

enum Task {
    Transcribe {
        input: PathBuf,
        output: PathBuf,
        correction: Option<Gemini>,
    },
    Correct {
        input: PathBuf,
        output: PathBuf,
        options: Gemini,
    },
    Test(Gemini),
}

struct Request {
    task: Task,
    cancel: Arc<AtomicBool>,
    events: mpsc::Sender<Event>,
    context: egui::Context,
}

impl App {
    fn select(&mut self, path: PathBuf) {
        let supported = path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("mp3") || ext.eq_ignore_ascii_case("mp4"));
        if supported && path.is_file() {
            self.input = Some(path);
            self.saved = None;
            self.status.clear();
            self.error = false;
        } else {
            self.status = "Choose an existing MP3 or MP4 file.".into();
            self.error = true;
        }
    }

    fn start(&mut self, context: &egui::Context) {
        let Some(input) = self.input.clone() else {
            return;
        };
        let correction = if self.settings.auto_correct {
            let Some(options) = self.api_options() else {
                return;
            };
            Some(options)
        } else {
            None
        };
        let Some(output) = self.save_destination(&input, false) else {
            return;
        };
        self.submit(
            context,
            Task::Transcribe {
                input,
                output,
                correction,
            },
        );
    }

    fn api_options(&mut self) -> Option<Gemini> {
        match self.settings.gemini() {
            Ok(options) => Some(options),
            Err(error) => {
                self.status = error.to_string();
                self.error = true;
                self.settings_panel = Some(SettingsPanel::Api);
                None
            }
        }
    }

    fn correct_existing(&mut self, context: &egui::Context) {
        let Some(options) = self.api_options() else {
            return;
        };
        let Some(input) = rfd::FileDialog::new()
            .set_title("Choose subtitles to correct")
            .add_filter("SubRip subtitles", &["srt"])
            .pick_file()
        else {
            return;
        };
        let Some(output) = self.save_destination(&input, true) else {
            return;
        };
        self.submit(
            context,
            Task::Correct {
                input,
                output,
                options,
            },
        );
    }

    fn browse(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("Media", &["mp3", "mp4"])
            .pick_file()
        {
            self.select(path);
        }
    }

    fn save_destination(&mut self, input: &Path, correction: bool) -> Option<PathBuf> {
        let name = input.file_stem().unwrap_or_default().to_string_lossy();
        let suffix = if correction { ".corrected.srt" } else { ".srt" };
        let mut dialog = rfd::FileDialog::new()
            .set_title("Save Burmese subtitles")
            .add_filter("SubRip subtitles", &["srt"])
            .set_file_name(format!("{name}{suffix}"));
        if let Some(folder) = input.parent() {
            dialog = dialog.set_directory(folder);
        }
        let output = dialog.save_file()?;
        if !output
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("srt"))
        {
            self.error = true;
            self.status = "Use the .srt extension for the subtitle file.".into();
            return None;
        }
        Some(output)
    }

    fn submit(&mut self, context: &egui::Context, task: Task) {
        let status = match &task {
            Task::Transcribe { .. } => "Starting transcription…",
            Task::Correct { .. } => "Starting Gemini correction…",
            Task::Test(_) => "Testing Gemini with a sample spelling correction…",
        };
        let (events, receiver) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let worker = self.worker.get_or_insert_with(|| {
            let (sender, requests) = mpsc::channel::<Request>();
            std::thread::spawn(move || {
                let runtime = std::env::current_exe().ok()
                    .and_then(|exe| exe.parent().map(Path::to_owned))
                    .unwrap_or_default().join("runtime");
                let mut engine = Engine::new(runtime);
                while let Ok(request) = requests.recv() {
                    let publish = |event| {
                        let _ = request.events.send(event);
                        request.context.request_repaint();
                    };
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match request.task {
                        Task::Transcribe { input, output, correction } =>
                            engine.transcribe(&input, &output, &request.cancel, correction.as_ref(), &publish),
                        Task::Correct { input, output, options } =>
                            Engine::correct(&input, &output, &request.cancel, &options, &publish),
                        Task::Test(options) => options.test(&request.cancel).map(|_| Event::ApiTestPassed),
                    }));
                    match result {
                        Ok(Ok(event)) => publish(event),
                        Ok(Err(_)) if request.cancel.load(Ordering::Relaxed) => publish(Event::Cancelled),
                        Ok(Err(error)) => publish(Event::Failed(format!("{error:#}"))),
                        Err(_) => {
                            publish(Event::Failed("The speech runtime stopped unexpectedly. Check the runtime files and restart the app.".into()));
                            break;
                        }
                    }
                }
            });
            sender
        });
        self.saved = None;
        self.error = false;
        self.status = status.into();
        if worker
            .send(Request {
                task,
                cancel: cancel.clone(),
                events,
                context: context.clone(),
            })
            .is_err()
        {
            self.worker = None;
            self.status =
                "The transcription worker stopped. Select Generate SRT to try again.".into();
            self.error = true;
            return;
        }
        self.job = Some(Job {
            events: receiver,
            cancel,
            fraction: None,
        });
    }

    fn poll(&mut self) {
        let Some(job) = &mut self.job else { return };
        loop {
            let event = match job.events.try_recv() {
                Ok(event) => event,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => {
                    Event::Failed("The transcription worker disconnected.".into())
                }
            };
            match event {
                Event::Working(message) => self.status = message,
                Event::Progress { seconds, total } => {
                    job.fraction =
                        total.map(|duration| (seconds / duration).clamp(0.0, 0.99) as f32);
                    self.status = format!(
                        "Transcribing · {}:{:02} processed",
                        seconds as u64 / 60,
                        seconds as u64 % 60
                    );
                }
                Event::Correcting { done, total } => {
                    job.fraction = Some(done as f32 / total as f32);
                    self.status = format!("Gemini correction · {done}/{total} cues");
                }
                Event::ApiTestPassed => {
                    self.status = "Gemini passed the Burmese spelling test.".into();
                    break;
                }
                Event::Saved { path, cues } => {
                    let unit = if cues == 1 { "cue" } else { "cues" };
                    self.status = format!("Saved {cues} subtitle {unit}.");
                    self.saved = Some(path);
                    break;
                }
                Event::Cancelled => {
                    self.status = "Job cancelled.".into();
                    break;
                }
                Event::Failed(message) => {
                    self.status = message;
                    self.error = true;
                    break;
                }
            }
        }
        self.job = None;
    }

    fn show_menu(&mut self, context: &egui::Context) {
        let palette = self.settings.theme.palette();
        egui::TopBottomPanel::top("menu")
            .frame(
                Frame::new()
                    .fill(palette.surface)
                    .inner_margin(egui::Margin::symmetric(14, 4)),
            )
            .show(context, |ui| {
                egui::menu::bar(ui, |ui| {
                    ui.menu_button("File", |ui| {
                        if ui
                            .add_enabled(self.job.is_none(), egui::Button::new("Open media…"))
                            .clicked()
                        {
                            ui.close_menu();
                            self.browse();
                        }
                        if ui
                            .add_enabled(
                                self.job.is_none(),
                                egui::Button::new("Correct existing SRT…"),
                            )
                            .clicked()
                        {
                            ui.close_menu();
                            self.correct_existing(context);
                        }
                    });
                    ui.menu_button("Settings", |ui| {
                        for (label, panel) in [
                            ("General", SettingsPanel::General),
                            ("Customize", SettingsPanel::Customize),
                            ("API Settings", SettingsPanel::Api),
                        ] {
                            if ui.button(label).clicked() {
                                self.settings_panel = Some(panel);
                                ui.close_menu();
                            }
                        }
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        self.theme_buttons(ui, context, true);
                    });
                });
            });
    }

    fn theme_buttons(&mut self, ui: &mut egui::Ui, context: &egui::Context, reverse: bool) {
        let mut themes = [(Theme::Light, "Light"), (Theme::Dark, "Dark")];
        if reverse {
            themes.reverse();
        }
        for (theme, label) in themes {
            if ui
                .selectable_label(self.settings.theme == theme, label)
                .clicked()
                && self.settings.theme != theme
            {
                self.settings.theme = theme;
                appearance::apply(context, theme);
                self.save_current_preferences();
            }
        }
    }

    fn save_current_preferences(&mut self) {
        if let Err(error) = self.settings.save() {
            self.status = format!("{error:#}");
            self.error = true;
        }
    }

    fn gemini_switch(&mut self, ui: &mut egui::Ui) {
        ui.add_enabled_ui(self.job.is_none(), |ui| {
            ui.horizontal(|ui| {
                for (state, label) in [(false, "Off"), (true, "On")] {
                    if ui
                        .selectable_label(self.settings.auto_correct == state, label)
                        .on_hover_text(if state {
                            "Enable Gemini Fix"
                        } else {
                            "Disable Gemini Fix"
                        })
                        .clicked()
                        && self.settings.auto_correct != state
                    {
                        self.settings.auto_correct = state;
                        if self.job.is_none() && self.error {
                            self.error = false;
                            self.status.clear();
                        }
                        self.save_current_preferences();
                    }
                }
            });
        });
    }

    fn show_settings(&mut self, context: &egui::Context) {
        let Some(panel) = self.settings_panel else {
            return;
        };
        let title = match panel {
            SettingsPanel::General => "General Settings",
            SettingsPanel::Customize => "Customize",
            SettingsPanel::Api => "Gemini API Settings",
        };
        let mut open = true;
        let mut test = false;
        let mut save = false;
        egui::Window::new(title)
            .collapsible(false)
            .open(&mut open)
            .default_width(360.0)
            .default_height(260.0)
            .max_width(440.0)
            .max_height((context.screen_rect().height() - 96.0).clamp(130.0, 335.0))
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .vscroll(true)
            .show(context, |ui| {
                match panel {
                    SettingsPanel::General => {
                        ui.label(RichText::new("Gemini Fix for new exports").strong());
                        self.gemini_switch(ui);
                        ui.label("When enabled, the app sends each subtitle’s text to Google for correction. Audio and video stay on your PC.");
                        if ui.button("Open API Settings").clicked() {
                            self.settings_panel = Some(SettingsPanel::Api);
                        }
                    }
                    SettingsPanel::Customize => {
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Appearance");
                            self.theme_buttons(ui, context, false);
                        });
                        if ui.add(egui::Slider::new(&mut self.settings.zoom, 0.85..=1.35)
                            .step_by(0.05).text("Interface scale")).changed() {
                            context.set_zoom_factor(self.settings.zoom);
                        }
                        ui.label("Gemini correction instructions (optional)");
                        ui.add(egui::TextEdit::multiline(&mut self.settings.instructions)
                            .hint_text("Names, preferred spellings, or vocabulary")
                            .char_limit(1500).desired_rows(3).desired_width(f32::INFINITY));
                    }
                    SettingsPanel::Api => {
                        ui.label("Gemini API key");
                        ui.add_sized([ui.available_width(), 28.0],
                            egui::TextEdit::singleline(&mut self.settings.key).password(true));
                        ui.label("Save the key to encrypt it for your Windows account. Unsaved keys last for this session.");
                        ui.horizontal_wrapped(|ui| {
                            if ui.add_enabled(self.job.is_none() && !self.settings.key.trim().is_empty(), egui::Button::new("Save key locally")).clicked() {
                                if let Err(error) = self.settings.save_key() {
                                    self.settings.key_notice = format!("{error:#}");
                                }
                            }
                            if ui.add_enabled(self.job.is_none(), egui::Button::new("Forget key")).clicked() {
                                if let Err(error) = self.settings.forget_key() {
                                    self.settings.key_notice = format!("{error:#}");
                                }
                            }
                        });
                        if !self.settings.key_notice.is_empty() {
                            ui.label(&self.settings.key_notice);
                        }
                        ui.label("Gemini model");
                        ui.add_sized([ui.available_width(), 28.0],
                            egui::TextEdit::singleline(&mut self.settings.model));
                        test = ui.add_enabled(self.job.is_none(), egui::Button::new("Test Burmese correction")).clicked();
                    }
                }
                save = ui.button("Save preferences").clicked();
            });
        if save {
            match self.settings.save() {
                Ok(()) => {
                    self.status = "Preferences saved.".into();
                    self.error = false;
                    open = false;
                }
                Err(error) => {
                    self.status = format!("{error:#}");
                    self.error = true;
                }
            }
        }
        if test {
            if let Some(options) = self.api_options() {
                self.submit(context, Task::Test(options));
                open = false;
            }
        }
        if !open {
            self.settings_panel = None;
        }
    }
}

impl App {
    fn show_workspace(&mut self, ui: &mut egui::Ui, context: &egui::Context, palette: &Palette) {
        ui.label(
            RichText::new("Myanmar SRT")
                .size(33.0)
                .strong()
                .color(palette.text),
        );
        ui.label(RichText::new("Turn Burmese speech into subtitles.").color(palette.secondary));
        ui.add_space(10.0);

        let hovering =
            self.job.is_none() && context.input(|input| !input.raw.hovered_files.is_empty());
        let selected = self.input.as_ref().map(|path| {
            (
                path.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                path.display().to_string(),
            )
        });
        Frame::new()
            .fill(if hovering {
                palette.soft_accent
            } else {
                palette.surface
            })
            .stroke(egui::Stroke::new(
                1.0_f32,
                if hovering {
                    palette.accent
                } else {
                    palette.border
                },
            ))
            .corner_radius(12)
            .inner_margin(18)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    let title = if hovering {
                        "Drop to select media"
                    } else if selected.is_some() {
                        "Selected media"
                    } else {
                        "Drop an MP3 or MP4 here"
                    };
                    ui.label(RichText::new(title).size(18.0).strong().color(palette.text));
                    if let Some((name, path)) = &selected {
                        ui.label(RichText::new(name).color(palette.secondary))
                            .on_hover_text(path);
                    }
                    if ui
                        .add_enabled(self.job.is_none(), egui::Button::new("Browse files…"))
                        .clicked()
                    {
                        self.browse();
                    }
                });
            });

        ui.add_space(5.0);
        Frame::new()
            .fill(palette.surface)
            .stroke(egui::Stroke::new(1.0_f32, palette.border))
            .corner_radius(12)
            .inner_margin(14)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Gemini Fix").strong().color(palette.text));
                    self.gemini_switch(ui);
                    if ui.button("API settings").clicked() {
                        self.settings_panel = Some(SettingsPanel::Api);
                    }
                });
                let note = match (
                    self.settings.auto_correct,
                    self.settings.key.trim().is_empty(),
                ) {
                    (false, _) => "Off · Export using offline transcription.",
                    (true, true) => "On · Add your Gemini API key before exporting.",
                    (true, false) => "On · Send subtitle text to Gemini for proofreading.",
                };
                ui.label(RichText::new(note).color(palette.secondary));
            });

        ui.add_space(5.0);
        ui.horizontal_wrapped(|ui| {
            let can_start = self.input.is_some() && self.job.is_none();
            let generate = if can_start {
                egui::Button::new(
                    RichText::new("Generate SRT")
                        .strong()
                        .color(palette.accent_text),
                )
                .fill(palette.accent)
            } else {
                egui::Button::new("Generate SRT")
            };
            if ui
                .add_enabled(can_start, generate.min_size(egui::vec2(132.0, 34.0)))
                .clicked()
            {
                self.start(context);
            }
            if let Some(job) = &self.job {
                let stopping = job.cancel.load(Ordering::Relaxed);
                if ui
                    .add_enabled(!stopping, egui::Button::new("Cancel"))
                    .clicked()
                {
                    job.cancel.store(true, Ordering::Relaxed);
                }
            }
            if self.saved.is_some() && ui.button("Open output folder").clicked() {
                self.open_output();
            }
        });

        if let Some(job) = &self.job {
            if let Some(fraction) = job.fraction {
                ui.add(egui::ProgressBar::new(fraction).show_percentage());
            } else {
                ui.spinner();
            }
        }
        if !self.status.is_empty() {
            let color = if self.error {
                palette.error
            } else {
                palette.text
            };
            let stopping = self
                .job
                .as_ref()
                .is_some_and(|job| job.cancel.load(Ordering::Relaxed));
            ui.label(
                RichText::new(if stopping {
                    "Cancelling…"
                } else {
                    &self.status
                })
                .color(color),
            );
            if self.error && ui.button("Copy error details").clicked() {
                context.copy_text(self.status.clone());
            }
        }
        if let Some(path) = &self.saved {
            ui.label(RichText::new(path.display().to_string()).color(palette.secondary));
        }

        ui.add_space(10.0);
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new("Created by")
                    .size(14.0)
                    .color(palette.secondary),
            );
            ui.hyperlink_to(RichText::new("thurahex on GitHub").size(14.0), CREDIT);
        });
    }

    fn open_output(&mut self) {
        if let Some(folder) = self.saved.as_deref().and_then(Path::parent) {
            if let Err(error) = std::process::Command::new("explorer.exe")
                .env_remove("GEMINI_API_KEY")
                .arg(folder)
                .spawn()
            {
                self.status = format!("Could not open the output folder. {error}");
                self.error = true;
            }
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, context: &egui::Context, _: &mut eframe::Frame) {
        self.poll();
        self.show_menu(context);
        if self.job.is_none() {
            if let Some(path) = context.input(|input| {
                input
                    .raw
                    .dropped_files
                    .first()
                    .and_then(|file| file.path.clone())
            }) {
                self.select(path);
            }
        }

        let palette = self.settings.theme.palette();
        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(palette.background)
                    .inner_margin(egui::Margin::symmetric(20, 22)),
            )
            .show(context, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let width = ui.available_width().min(530.0);
                        ui.vertical_centered(|ui| {
                            ui.allocate_ui_with_layout(
                                egui::vec2(width, 0.0),
                                egui::Layout::top_down(egui::Align::Min),
                                |ui| {
                                    ui.set_width(width);
                                    self.show_workspace(ui, context, &palette);
                                },
                            );
                        });
                    });
            });
        self.show_settings(context);
    }
}

impl Drop for App {
    fn drop(&mut self) {
        if let Some(job) = &self.job {
            job.cancel.store(true, Ordering::Relaxed);
        }
    }
}
